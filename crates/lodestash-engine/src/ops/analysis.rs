//! The vocabulary an agent tags against, its review of AI tags and its proposals to grow the
//! vocabulary (ENGINE-API §8.5, MCP-ASSET-ANALYSIS, ADR-0031) — ported from v1's
//! `mcp-asset-analysis` branch onto the operation catalog.
//!
//! **Kept apart.** A trait is a promoted tag; a category is a node of a taxonomy; a namespace is
//! schema. `get_vocabulary` lists the first two and *says* which namespaces each author may write
//! (`writable_namespaces` — the one list the web's tag editor reads too); nothing here creates a
//! namespace.
//!
//! **Gated like `write_tags`.** `review_tags` and `propose_vocabulary_changes` are `Gated`: an
//! agent's request is checked whole, then parked `awaiting_approval` until the person approves it
//! in the app; the work then runs through the writer, checked again in its transaction, and the
//! job answers from the durable receipt (`tag_request`). A retried `request_id` with the same body
//! answers the original job or result; with another body it is `request_conflict`. Nothing an
//! agent reviews or proposes ever sets an asset's confirmation.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lodestash_core::catalog::{
    ai_source, is_ai_source, normalize_tag, TagReceiptKey, TagReviewAction, TagReviewBatch,
    TagReviewDecision, VocabularyChange, VocabularyProposal, AI_NAMESPACES, HUMAN_NAMESPACES,
    MAX_BATCH_ASSETS, MAX_DESCRIPTION_CHARS,
};
use lodestash_protocol::dto::{
    TagReviewRequest, Vocabulary, VocabularyAlias, VocabularyArgs, VocabularyCategory,
    VocabularyChangeIn, VocabularyProposalRequest, VocabularyRule, VocabularyTrait,
    WritableNamespaces,
};
use lodestash_protocol::{ApiError, Caller};
use serde_json::{json, Value};

use super::tags::{vocabulary_guard, TagBatchKickoff, MAX_TAG_BATCH_BYTES};
use super::{core_err, gate::Parked, invalid};
use crate::changes::Origin;
use crate::jobs::{Job, JobState};
use crate::writer::Op;
use crate::Engine;

/// The media types a trait may be scoped to (DATA-MODEL §2).
const MEDIA_TYPES: &[&str] = &[
    "model_3d", "texture", "audio", "image", "sprite", "material", "font",
];

/// `get_vocabulary`'s page size: default and most.
const PAGE_DEFAULT: usize = 25;
const PAGE_MAX: usize = 200;

/// A request body's digest and its size, over its canonical serialization (as `write_tags`').
fn digest_of<T: serde::Serialize>(req: &T) -> (String, usize) {
    let text = serde_json::to_string(req).expect("a parsed request serializes");
    (
        blake3::hash(text.as_bytes()).to_hex().to_string(),
        text.len(),
    )
}

fn too_large(size: usize) -> ApiError {
    ApiError::new(
        "resource_too_large",
        format!("{size} bytes; a request holds at most {MAX_TAG_BATCH_BYTES}"),
    )
}

fn request_conflict(id: &str) -> ApiError {
    ApiError::new(
        "request_conflict",
        format!("request {id} was already used with a different body"),
    )
}

fn uuid(id: &str) -> Result<(), ApiError> {
    uuid::Uuid::parse_str(id)
        .map(|_| ())
        .map_err(|_| invalid(format!("request_id {id:?} is not a UUID")))
}

/// The cursor that continues a `get_vocabulary` read: the offset into the read's combined list,
/// pinned to the revision and the filters it was issued for.
fn vocabulary_cursor(offset: usize, revision: &str, signature: &str) -> String {
    format!("vc1.{offset}.{revision}.{signature}")
}

fn parse_vocabulary_cursor(
    cursor: &str,
    revision: &str,
    signature: &str,
) -> Result<usize, ApiError> {
    let refused = || {
        ApiError::new(
            "invalid_cursor",
            "this cursor is not one this read issued, or the vocabulary changed since — read \
             get_vocabulary again from the start",
        )
    };
    let parts: Vec<&str> = cursor.split('.').collect();
    let ["vc1", offset, rev, sig] = parts.as_slice() else {
        return Err(refused());
    };
    if *rev != revision || *sig != signature {
        return Err(refused());
    }
    offset.parse().map_err(|_| refused())
}

/// One entry of the combined, stably ordered list a vocabulary read pages over.
enum Entry {
    Trait(VocabularyTrait),
    Category(VocabularyCategory),
    Alias(VocabularyAlias),
    Rule(VocabularyRule),
}

impl Engine {
    /// The producer this host's agent is configured as — the author of a tag write, the reviewer
    /// of a review, the proposer of vocabulary. Refused when none is set, and when the one stored
    /// is not a producer an agent may be (a `config.json` edited by hand to one of the app's own
    /// taggers' names): fail closed (ADR-0024), never credit an agent as Lodestash's own tagger.
    pub(crate) fn configured_producer(&self) -> Result<String, ApiError> {
        let id = self
            .config_store()
            .read(|c| c.agent_producer_id.clone())
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .ok_or_else(|| {
                ApiError::new(
                    "producer_not_configured",
                    "no agent producer is set in Lodestash, so there is no one to attribute this \
                     to — the person sets one in Settings → MODEL CONTEXT PROTOCOL (Agent \
                     producer)",
                )
            })?;
        if let Some(why) = lodestash_core::catalog::agent_producer_problem(&id) {
            return Err(ApiError::new(
                "producer_not_configured",
                format!(
                    "the agent producer stored in Lodestash cannot be used: {why} — the person \
                     sets another in Settings → MODEL CONTEXT PROTOCOL (Agent producer)"
                ),
            ));
        }
        Ok(id)
    }

    /// `get_vocabulary` (ENGINE-API §8.5): one page of the traits, then the taxonomy's
    /// categories, aliases and rules, in a stable order — at most `limit` entries across the four
    /// — with the whole vocabulary's revision, the policy and the writable namespaces.
    pub(crate) fn vocabulary(&self, args: VocabularyArgs) -> Result<Vocabulary, ApiError> {
        let limit = match args.limit {
            None => PAGE_DEFAULT,
            Some(n) if (1..=PAGE_MAX).contains(&n) => n,
            Some(n) => return Err(invalid(format!("limit {n} is not 1 to {PAGE_MAX}"))),
        };
        if let Some(mt) = args.media_type.as_deref() {
            if !MEDIA_TYPES.contains(&mt) {
                return Err(invalid(format!(
                    "unknown media_type {mt:?} — one of {}",
                    MEDIA_TYPES.join(", ")
                )));
            }
        }
        if args.taxonomy_id.is_some_and(|id| id <= 0) {
            return Err(invalid("taxonomy_id must be a positive id"));
        }
        let prefix = args.prefix.as_deref().unwrap_or("").trim().to_lowercase();
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let (revision, taxonomy_id, entries) = self.with_reader(|cat| {
            let taxonomy_id = match args.taxonomy_id {
                Some(id) => {
                    if cat.taxonomy_meta(id).map_err(core_err)?.is_none() {
                        return Err(invalid(format!("no taxonomy has id {id}")));
                    }
                    Some(id)
                }
                None => cat.active_taxonomy().map_err(core_err)?,
            };
            let mut traits: Vec<VocabularyTrait> = cat
                .list_vocabulary()
                .map_err(core_err)?
                .into_iter()
                .filter(|t| t.is_trait)
                .filter(|t| {
                    args.media_type
                        .as_deref()
                        .is_none_or(|mt| t.scope.as_deref().is_none_or(|s| s == mt))
                })
                .filter(|t| {
                    prefix.is_empty()
                        || t.namespace.to_lowercase().starts_with(&prefix)
                        || t.value.to_lowercase().starts_with(&prefix)
                })
                .map(|t| VocabularyTrait {
                    id: t.id,
                    namespace: t.namespace,
                    value: t.value,
                    scope: t.scope,
                    usage_note: t.usage_note,
                    teach: t.teach,
                })
                .collect();
            traits.sort_by_key(|t| t.id);
            let mut entries: Vec<Entry> = traits.into_iter().map(Entry::Trait).collect();
            if let Some(tax) = taxonomy_id {
                let rows = cat.list_categories(tax).map_err(core_err)?;
                let by_path: HashMap<&str, i64> = rows
                    .iter()
                    .map(|(id, _, path)| (path.as_str(), *id))
                    .collect();
                let mut categories: Vec<VocabularyCategory> = rows
                    .iter()
                    .map(|(id, label, path)| VocabularyCategory {
                        id: *id,
                        taxonomy_id: tax,
                        parent_id: path
                            .rsplit_once('/')
                            .and_then(|(parent, _)| by_path.get(parent).copied()),
                        path: path.clone(),
                        label: label.clone(),
                    })
                    .collect();
                categories.sort_by_key(|c| c.id);
                let mut aliases = Vec::new();
                for (category_id, _, _) in &rows {
                    for a in cat.list_category_aliases(*category_id).map_err(core_err)? {
                        aliases.push(VocabularyAlias {
                            id: a.id,
                            taxonomy_id: tax,
                            category_id: *category_id,
                            alias: a.alias,
                        });
                    }
                }
                aliases.sort_by_key(|a| a.id);
                let mut rules: Vec<VocabularyRule> = cat
                    .list_rules(tax)
                    .map_err(core_err)?
                    .into_iter()
                    .map(
                        |(
                            id,
                            category_id,
                            category_path,
                            match_type,
                            pattern,
                            priority,
                            enabled,
                        )| {
                            VocabularyRule {
                                id,
                                taxonomy_id: tax,
                                category_id,
                                category_path,
                                match_type,
                                pattern,
                                priority,
                                enabled,
                            }
                        },
                    )
                    .collect();
                rules.sort_by_key(|r| r.id);
                entries.extend(categories.into_iter().map(Entry::Category));
                entries.extend(aliases.into_iter().map(Entry::Alias));
                entries.extend(rules.into_iter().map(Entry::Rule));
            }
            let revision = cat.vocabulary_revision(policy).map_err(core_err)?;
            Ok((revision, taxonomy_id, entries))
        })?;
        let signature =
            blake3::hash(format!("{:?}|{:?}|{prefix}", args.media_type, taxonomy_id).as_bytes())
                .to_hex()[..16]
                .to_string();
        let start = match args.cursor.as_deref() {
            None => 0,
            Some(c) => parse_vocabulary_cursor(c, &revision, &signature)?,
        };
        let end = (start + limit).min(entries.len());
        let next_cursor =
            (end < entries.len()).then(|| vocabulary_cursor(end, &revision, &signature));
        let mut page = Vocabulary {
            revision,
            policy: policy.as_str().to_string(),
            writable_namespaces: WritableNamespaces {
                person: HUMAN_NAMESPACES.iter().map(|s| s.to_string()).collect(),
                agent: AI_NAMESPACES.iter().map(|s| s.to_string()).collect(),
            },
            taxonomy_id,
            traits: Vec::new(),
            categories: Vec::new(),
            aliases: Vec::new(),
            rules: Vec::new(),
            next_cursor,
        };
        for entry in entries
            .into_iter()
            .skip(start)
            .take(end.saturating_sub(start))
        {
            match entry {
                Entry::Trait(t) => page.traits.push(t),
                Entry::Category(c) => page.categories.push(c),
                Entry::Alias(a) => page.aliases.push(a),
                Entry::Rule(r) => page.rules.push(r),
            }
        }
        Ok(page)
    }

    /// The parked job of `request_id`, if one waits: `Some(Ok(job))` for the same body,
    /// `Some(Err(request_conflict))` for another.
    fn parked_request(
        &self,
        request_id: &str,
        digest: &str,
    ) -> Option<Result<TagBatchKickoff, ApiError>> {
        let found = self.parked(|gate| {
            gate.iter().find_map(|(job_id, p)| match p {
                Parked::TagReview(r, d) if r.request_id == request_id => {
                    Some((job_id.clone(), d == digest))
                }
                Parked::Vocabulary(r, d) if r.request_id == request_id => {
                    Some((job_id.clone(), d == digest))
                }
                _ => None,
            })
        })?;
        Some(match found {
            (_, false) => Err(request_conflict(request_id)),
            (job_id, true) => self
                .jobs()
                .get(&job_id)
                .map(TagBatchKickoff::Started)
                .ok_or_else(|| ApiError::new("job_failed", "the parked job is gone")),
        })
    }

    /// `review_tags` (ENGINE-API §8.5): check the whole review — everything that can be refused is
    /// refused here, so the person is never asked to approve what could not be written — then
    /// answer a replay from its receipt or its parked job, or gate it.
    pub(crate) fn request_tag_review(
        &self,
        caller: &Caller,
        req: TagReviewRequest,
    ) -> Result<TagBatchKickoff, ApiError> {
        let (digest, size) = digest_of(&req);
        if size > MAX_TAG_BATCH_BYTES {
            return Err(too_large(size));
        }
        uuid(&req.request_id)?;
        let reviewer = ai_source(&self.configured_producer()?);
        if req.assets.is_empty() || req.assets.len() > MAX_BATCH_ASSETS {
            return Err(invalid(format!(
                "{} assets; a review holds 1 to {MAX_BATCH_ASSETS}",
                req.assets.len()
            )));
        }
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let guard = vocabulary_guard(Some(&req.vocabulary_revision), true, policy)?;
        let batch = to_review_batch(&req, &reviewer, &digest)?;

        let (receipt, detail) = self.with_reader(|cat| {
            let receipt = cat.tag_request_receipt(&req.request_id).map_err(core_err)?;
            if receipt.is_some() {
                return Ok((receipt, Value::Null));
            }
            for a in &req.assets {
                if cat
                    .asset_summaries(&[a.asset_id])
                    .map_err(core_err)?
                    .is_empty()
                {
                    return Err(ApiError::new(
                        "asset_not_found",
                        format!("asset {} does not exist", a.asset_id),
                    ));
                }
                let current = cat.annotation_revision(a.asset_id).map_err(core_err)?;
                if current != a.expected_revision {
                    return Err(ApiError::new(
                        "revision_conflict",
                        format!(
                            "asset {} changed since revision {} (now {current}) — read it again",
                            a.asset_id, a.expected_revision
                        ),
                    ));
                }
                let rows = cat.asset_tag_rows(a.asset_id).map_err(core_err)?;
                for d in &a.decisions {
                    let key = normalize_tag(&d.namespace, &d.value).map(|(k, _)| k);
                    let there = rows.iter().any(|r| {
                        r.source == d.source
                            && normalize_tag(&r.namespace, &r.value).map(|(k, _)| k) == key
                    });
                    if !there {
                        return Err(ApiError::new(
                            "review_target_missing",
                            format!(
                                "asset {} has no {}:{} from {}",
                                a.asset_id, d.namespace, d.value, d.source
                            ),
                        ));
                    }
                }
            }
            let accepted: Vec<(i64, &str, &str)> = batch
                .decisions
                .iter()
                .filter(|d| d.action == TagReviewAction::Accept)
                .map(|d| (d.asset_id, d.namespace.as_str(), d.value.as_str()))
                .collect();
            cat.validate_vocabulary_assignments(&guard, &accepted)
                .map_err(core_err)?;
            // What the approval prompt shows: each decision, the producer it names, and who asks.
            let decisions: Vec<Value> = batch
                .decisions
                .iter()
                .map(|d| {
                    json!({
                        "asset_id": d.asset_id, "namespace": d.namespace, "value": d.value,
                        "source": d.source, "action": d.action.as_str(), "reason": d.reason,
                    })
                })
                .collect();
            Ok((
                None,
                json!({ "reviewer": reviewer, "policy": policy.as_str(), "decisions": decisions }),
            ))
        })?;
        if let Some(r) = receipt {
            return if r.digest == digest {
                Ok(TagBatchKickoff::Replayed {
                    request_id: req.request_id,
                    result: r.result,
                })
            } else {
                Err(request_conflict(&req.request_id))
            };
        }
        if let Some(parked) = self.parked_request(&req.request_id, &digest) {
            return parked;
        }
        let (rejects, accepts) = batch
            .decisions
            .iter()
            .partition::<Vec<_>, _>(|d| d.action == TagReviewAction::Reject);
        let label = format!(
            "Review AI tags on {} asset(s) as {reviewer}: keep {}, remove {}",
            req.assets.len(),
            accepts.len(),
            rejects.len()
        );
        let job = self.gate(
            caller,
            "review_tags",
            label,
            Some(detail),
            Parked::TagReview(req, digest),
        );
        Ok(TagBatchKickoff::Started(job))
    }

    /// Run an approved review: claim the job, write it — checked again inside the writer's
    /// transaction, against the vocabulary policy in force now — and answer from its receipt.
    pub(crate) fn run_tag_review(&self, job: Arc<Job>, req: TagReviewRequest, digest: String) {
        if !job.start() {
            return;
        }
        if job.is_cancelled() {
            return job.set_state(JobState::Cancelled);
        }
        if job.origin == Origin::Agent && !self.agent_tool_enabled("review_tags") {
            return job.fail("tool_disabled: review_tags was switched off before it ran");
        }
        let reviewer = match self.configured_producer() {
            Ok(p) => ai_source(&p),
            Err(e) => return job.fail(format!("{}: {}", e.code, e.message)),
        };
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let prepared = vocabulary_guard(Some(&req.vocabulary_revision), true, policy)
            .and_then(|guard| Ok((guard, to_review_batch(&req, &reviewer, &digest)?)));
        let (guard, batch) = match prepared {
            Ok(p) => p,
            Err(e) => return job.fail(format!("{}: {}", e.code, e.message)),
        };
        let written = self
            .writer()
            .run_as(Op::TagReview { batch, guard }, job.origin);
        if let Err(e) = written {
            return job.fail(e.to_string());
        }
        self.finish_from_receipt(&job, &req.request_id);
    }

    /// `propose_vocabulary_changes` (ENGINE-API §8.5): check the proposal whole, then answer a
    /// replay or gate it.
    pub(crate) fn request_vocabulary_proposal(
        &self,
        caller: &Caller,
        req: VocabularyProposalRequest,
    ) -> Result<TagBatchKickoff, ApiError> {
        let (digest, size) = digest_of(&req);
        if size > MAX_TAG_BATCH_BYTES {
            return Err(too_large(size));
        }
        uuid(&req.request_id)?;
        let producer = ai_source(&self.configured_producer()?);
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let proposal = to_proposal(&req);
        let receipt = self.with_reader(|cat| {
            let receipt = cat.tag_request_receipt(&req.request_id).map_err(core_err)?;
            if receipt.is_none() {
                cat.validate_vocabulary_proposal(&proposal, policy)
                    .map_err(core_err)?;
            }
            Ok(receipt)
        })?;
        if let Some(r) = receipt {
            return if r.digest == digest {
                Ok(TagBatchKickoff::Replayed {
                    request_id: req.request_id,
                    result: r.result,
                })
            } else {
                Err(request_conflict(&req.request_id))
            };
        }
        if let Some(parked) = self.parked_request(&req.request_id, &digest) {
            return parked;
        }
        // The prompt shows each change and what it would teach identification.
        let changes = serde_json::to_value(&req.changes).unwrap_or(Value::Null);
        let teaches = req
            .changes
            .iter()
            .filter(|c| matches!(c, VocabularyChangeIn::Trait { teach: true, .. }))
            .count();
        let detail = json!({
            "producer": producer,
            "policy": policy.as_str(),
            "expected_revision": req.expected_revision,
            "changes": changes,
            "teaches": teaches,
        });
        let label = format!(
            "Add {} vocabulary change(s) proposed by {producer}{}",
            req.changes.len(),
            if teaches > 0 {
                format!(" — {teaches} taught to identification")
            } else {
                String::new()
            }
        );
        let job = self.gate(
            caller,
            "propose_vocabulary_changes",
            label,
            Some(detail),
            Parked::Vocabulary(req, digest),
        );
        Ok(TagBatchKickoff::Started(job))
    }

    /// Run an approved proposal through the writer and answer from its receipt.
    pub(crate) fn run_vocabulary_proposal(
        &self,
        job: Arc<Job>,
        req: VocabularyProposalRequest,
        digest: String,
    ) {
        if !job.start() {
            return;
        }
        if job.is_cancelled() {
            return job.set_state(JobState::Cancelled);
        }
        if job.origin == Origin::Agent && !self.agent_tool_enabled("propose_vocabulary_changes") {
            return job
                .fail("tool_disabled: propose_vocabulary_changes was switched off before it ran");
        }
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let written = self.writer().run_as(
            Op::VocabularyProposal {
                proposal: to_proposal(&req),
                policy,
                digest,
            },
            job.origin,
        );
        if let Err(e) = written {
            return job.fail(e.to_string());
        }
        self.finish_from_receipt(&job, &req.request_id);
    }

    /// End `job` with what the catalog recorded for `request_id` — its own record of what
    /// committed, not this process's memory of it.
    fn finish_from_receipt(&self, job: &Job, request_id: &str) {
        match self.with_reader(|cat| cat.tag_request_receipt(request_id).map_err(core_err)) {
            Ok(Some(r)) => job.finish(r.result),
            Ok(None) => job.fail("the write reported success but left no receipt"),
            Err(e) => job.fail(e.message),
        }
    }
}

/// A review request as the catalog's batch, every rule a request can break checked: actions,
/// reasons, AI sources only, no association twice, one expected revision per asset.
fn to_review_batch(
    req: &TagReviewRequest,
    reviewer: &str,
    digest: &str,
) -> Result<TagReviewBatch, ApiError> {
    let mut assets = HashSet::new();
    let mut seen = HashSet::new();
    let mut decisions = Vec::new();
    for a in &req.assets {
        if !assets.insert(a.asset_id) {
            return Err(invalid(format!("asset {} appears twice", a.asset_id)));
        }
        if a.expected_revision.trim().is_empty() {
            return Err(invalid(
                "expected_revision is required — read it from get_asset(s)",
            ));
        }
        if a.decisions.is_empty() {
            return Err(invalid(format!("asset {} has no decision", a.asset_id)));
        }
        for d in &a.decisions {
            let action = TagReviewAction::parse(&d.action)
                .ok_or_else(|| invalid(format!("action {:?} is not accept or reject", d.action)))?;
            if !is_ai_source(&d.source) {
                return Err(ApiError::new(
                    "protected_assignment",
                    format!(
                        "asset {}: {}:{} from {} is not an AI assignment — a person's and an \
                         importer's tags are not reviewable; flag them for the person instead",
                        a.asset_id, d.namespace, d.value, d.source
                    ),
                ));
            }
            if d.reason.trim().is_empty() || d.reason.chars().count() > MAX_DESCRIPTION_CHARS {
                return Err(invalid(format!(
                    "a review reason is 1 to {MAX_DESCRIPTION_CHARS} characters"
                )));
            }
            let Some((key, _)) = normalize_tag(&d.namespace, &d.value) else {
                return Err(invalid("a reviewed tag needs a value"));
            };
            if !seen.insert((a.asset_id, d.source.clone(), key.clone())) {
                return Err(invalid(format!(
                    "asset {} reviews {key} from {} twice",
                    a.asset_id, d.source
                )));
            }
            decisions.push(TagReviewDecision {
                asset_id: a.asset_id,
                expected_revision: a.expected_revision.clone(),
                namespace: d.namespace.clone(),
                value: d.value.clone(),
                source: d.source.clone(),
                action,
                reason: d.reason.clone(),
            });
        }
    }
    Ok(TagReviewBatch {
        reviewer: reviewer.to_string(),
        decisions,
        receipt: Some(TagReceiptKey {
            request_id: req.request_id.clone(),
            digest: digest.to_string(),
        }),
    })
}

fn to_proposal(req: &VocabularyProposalRequest) -> VocabularyProposal {
    VocabularyProposal {
        request_id: req.request_id.clone(),
        expected_revision: req.expected_revision.clone(),
        changes: req
            .changes
            .iter()
            .map(|c| match c.clone() {
                VocabularyChangeIn::Trait {
                    namespace,
                    value,
                    scope,
                    usage_note,
                    teach,
                } => VocabularyChange::Trait {
                    namespace,
                    value,
                    scope,
                    usage_note: usage_note.filter(|n| !n.trim().is_empty()),
                    teach,
                },
                VocabularyChangeIn::Category {
                    taxonomy_id,
                    parent_id,
                    label,
                    reason,
                } => VocabularyChange::Category {
                    taxonomy_id,
                    parent_id,
                    label,
                    reason,
                },
            })
            .collect(),
    }
}
