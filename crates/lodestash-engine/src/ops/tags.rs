//! Tag writes from the agent surface (ENGINE-API §2 `add_tag`, §8.3 `write_tags`).
//!
//! Nothing an agent writes is credited to the person, and nothing an agent writes lands before the
//! person approves it: `write_tags`, and an agent's one-tag `add_tag` (ADR-0047), each park on the
//! approval gate and write as `ai:<the producer configured for this host>` — refused when none is
//! configured, rather than credited to a producer nobody chose. The person's own `add_tag` writes
//! at once, as `ai:legacy-agent`, as it always has.

use std::collections::HashSet;
use std::sync::Arc;

use lodestash_core::catalog::{
    ai_source, validate_assignments, HistoryOrigin, TagAssignment, TagBatch, TagBatchItem, TagMode,
    TagReceiptKey, VocabularyGuard, VocabularyPolicy, MAX_BATCH_ASSETS, MAX_DESCRIPTION_CHARS,
};
use lodestash_protocol::dto::{AddTagArgs, TagBatchAsset, TagBatchRequest, TagIn};
use lodestash_protocol::{ApiError, Caller};
use serde_json::{json, Value};

use super::{core_err, gate::Parked, invalid, is_person};
use crate::jobs::{Job, JobState};
use crate::writer::Op;
use crate::Engine;

/// Most bytes one `write_tags` request may carry (ENGINE-API §8.3), measured on its canonical
/// serialization — the bytes its receipt digest is taken over.
pub const MAX_TAG_BATCH_BYTES: usize = 1 << 20;

/// What a `write_tags` request decided.
pub enum TagBatchKickoff {
    /// A job: parked on the gate (an agent's), or already running (the person's).
    Started(Arc<Job>),
    /// The same request already committed: its recorded result.
    Replayed { request_id: String, result: Value },
}

impl TagBatchKickoff {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Started(job) => job.to_wire(),
            Self::Replayed { request_id, result } => json!({
                "request_id": request_id,
                "state": "done",
                "replayed": true,
                "result": result,
            }),
        }
    }
}

/// A legacy agent tag operation as a batch under `ai:legacy-agent` (v1 plan S05).
fn legacy_agent_batch(asset_id: i64, namespace: String, value: String, mode: TagMode) -> TagBatch {
    TagBatch {
        items: vec![TagBatchItem {
            asset_id,
            source: ai_source("legacy-agent"),
            model_id: None,
            mode,
            tags: vec![TagAssignment {
                namespace,
                value,
                confidence: None,
            }],
            description: None,
            expected_revision: None,
        }],
        completes_queue: false,
        history: Some(HistoryOrigin::Agent),
        receipt: None,
    }
}

/// The core batch an approved request becomes: every item under `ai:<producer>`, the revisions
/// the agent read, the agent's history, and the durable receipt.
fn to_core_batch(req: &TagBatchRequest, digest: &str) -> TagBatch {
    TagBatch {
        items: req
            .assets
            .iter()
            .map(|a| TagBatchItem {
                asset_id: a.asset_id,
                source: ai_source(&a.producer_id),
                model_id: a.model_id.clone(),
                mode: if a.mode == "replace_producer" {
                    TagMode::ReplaceSource
                } else {
                    TagMode::Append
                },
                tags: a
                    .tags
                    .iter()
                    .map(|t| TagAssignment {
                        namespace: t.namespace.clone(),
                        value: t.value.clone(),
                        confidence: t.confidence,
                    })
                    .collect(),
                description: a.description.clone(),
                expected_revision: Some(a.expected_revision.clone()),
            })
            .collect(),
        completes_queue: false,
        history: Some(HistoryOrigin::Agent),
        receipt: Some(TagReceiptKey {
            request_id: req.request_id.clone(),
            digest: digest.to_string(),
        }),
    }
}

/// The digest a committed request's receipt is keyed by: BLAKE3 over its serialization. The
/// protocol type serializes byte-for-byte as v1's did (field order, `None` as `null`), so a request
/// committed before v2 is still recognised on retry.
pub(crate) fn digest(req: &TagBatchRequest) -> (String, usize) {
    let text = serde_json::to_string(req).expect("a parsed request serializes");
    (
        blake3::hash(text.as_bytes()).to_hex().to_string(),
        text.len(),
    )
}

/// What an agent's write is held to: the vocabulary revision it carried (required — ENGINE-API
/// §8.5), under the policy in force.
///
/// `required`: `review_tags` must carry one. `write_tags` need not — it is recommended, and
/// optional because a `/v1` request valid before §8.5 shipped stays valid (CLAUDE.md, "the engine
/// surface is versioned"): without one, the terms are still held to the policy as the vocabulary
/// stands at the request and at the write; only the stale-revision protection is skipped. A
/// revision sent blank is refused either way.
pub(crate) fn vocabulary_guard(
    revision: Option<&str>,
    required: bool,
    policy: VocabularyPolicy,
) -> Result<VocabularyGuard, ApiError> {
    let revision =
        match revision.map(str::trim) {
            Some("") => return Err(invalid(
                "vocabulary_revision is empty — carry get_vocabulary's revision, or leave it out",
            )),
            None if required => {
                return Err(invalid(
                    "vocabulary_revision is required — read get_vocabulary and carry its revision",
                ))
            }
            other => other.map(str::to_string),
        };
    Ok(VocabularyGuard { revision, policy })
}

impl Engine {
    /// `add_tag` — one `(namespace, value)` on one asset.
    ///
    /// **An agent's waits for the person** (ADR-0047): it is a one-asset, one-tag `write_tags` —
    /// the configured producer required and credited, the term held to the vocabulary policy at
    /// the request and inside the write's transaction, parked as an `add_tag` job the approval
    /// prompt previews — so it is no way around the gate. The asset's annotation revision is read
    /// here and carried, so an approval of an asset that changed since the agent asked is refused
    /// rather than applied to something nobody looked at.
    ///
    /// **The person's own writes at once**, as it always has (ADR-0033): as `ai:legacy-agent`;
    /// under `open` any in-schema term, under `controlled` and `extend_with_approval` only a trait
    /// that applies to the asset — checked here, so the refusal is `vocabulary_term_unknown`, and
    /// again inside the write's transaction.
    pub(crate) fn legacy_add_tag(
        &self,
        caller: &Caller,
        input: AddTagArgs,
    ) -> Result<Value, ApiError> {
        if !is_person(caller) {
            return self.agent_add_tag(caller, input).map(|k| k.to_json());
        }
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let batch = legacy_agent_batch(
            input.asset_id,
            input.namespace,
            input.value,
            TagMode::Append,
        );
        let op = if policy == VocabularyPolicy::Open {
            Op::TagBatch { batch }
        } else {
            let guard = vocabulary_guard(None, false, policy)?;
            let tag = &batch.items[0].tags[0];
            self.with_reader(|cat| {
                cat.validate_vocabulary_assignments(
                    &guard,
                    &[(input.asset_id, tag.namespace.as_str(), tag.value.as_str())],
                )
                .map_err(core_err)
            })?;
            Op::GuardedTagBatch { batch, guard }
        };
        let r = self.write_as(caller, op, ("write_failed", "The tag write failed."))?;
        Ok(json!({ "changed": r.changed }))
    }

    /// An agent's `add_tag` as the `write_tags` request it stands for: the configured producer,
    /// `append`, the revision the asset has now and a fresh request id — then every rule
    /// [`Self::request_tag_batch`] holds a `write_tags` to, and the same gate, under its own job
    /// kind so the tray, the prompt and the allow-list name what was asked.
    fn agent_add_tag(
        &self,
        caller: &Caller,
        input: AddTagArgs,
    ) -> Result<TagBatchKickoff, ApiError> {
        let producer_id = self.configured_producer()?;
        let expected_revision = self.with_reader(|cat| {
            if cat
                .asset_summaries(&[input.asset_id])
                .map_err(core_err)?
                .is_empty()
            {
                return Err(ApiError::new(
                    "asset_not_found",
                    format!("asset {} does not exist", input.asset_id),
                ));
            }
            cat.annotation_revision(input.asset_id).map_err(core_err)
        })?;
        let req = TagBatchRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            vocabulary_revision: None,
            assets: vec![TagBatchAsset {
                asset_id: input.asset_id,
                expected_revision,
                producer_id,
                model_id: None,
                mode: "append".into(),
                tags: vec![TagIn {
                    namespace: input.namespace,
                    value: input.value,
                    confidence: None,
                }],
                description: None,
            }],
        };
        self.park_tag_batch(caller, req, "add_tag")
    }

    /// `write_tags` (ENGINE-API §8.3): validate the whole request, answer a replay from its
    /// durable receipt or its pending job, and otherwise gate it. Everything that can be refused is
    /// refused here — the person is never asked to approve something that could not be written.
    pub(crate) fn request_tag_batch(
        &self,
        caller: &Caller,
        req: TagBatchRequest,
    ) -> Result<TagBatchKickoff, ApiError> {
        self.park_tag_batch(caller, req, "write_tags")
    }

    /// [`Self::request_tag_batch`] for the tool `kind` — `write_tags`, or an agent's `add_tag` —
    /// which names the job, and is the allow-list entry checked again when it is approved.
    fn park_tag_batch(
        &self,
        caller: &Caller,
        req: TagBatchRequest,
        kind: &str,
    ) -> Result<TagBatchKickoff, ApiError> {
        let (digest, size) = digest(&req);
        if size > MAX_TAG_BATCH_BYTES {
            return Err(ApiError::new(
                "resource_too_large",
                format!("{size} bytes; a tag batch holds at most {MAX_TAG_BATCH_BYTES}"),
            ));
        }
        if uuid::Uuid::parse_str(&req.request_id).is_err() {
            return Err(invalid(format!(
                "request_id {:?} is not a UUID",
                req.request_id
            )));
        }
        let producer = self.configured_producer()?;
        if req.assets.is_empty() || req.assets.len() > MAX_BATCH_ASSETS {
            return Err(invalid(format!(
                "{} assets; a batch holds 1 to {MAX_BATCH_ASSETS}",
                req.assets.len()
            )));
        }
        let source = ai_source(&producer);
        let mut seen = HashSet::new();
        for a in &req.assets {
            if !seen.insert(a.asset_id) {
                return Err(invalid(format!("asset {} appears twice", a.asset_id)));
            }
            if a.producer_id != producer {
                return Err(ApiError::new(
                    "producer_mismatch",
                    format!(
                        "producer {:?} is not the one configured for this host",
                        a.producer_id
                    ),
                ));
            }
            if a.mode != "append" && a.mode != "replace_producer" {
                return Err(invalid(format!(
                    "mode {:?} is not append or replace_producer",
                    a.mode
                )));
            }
            if a.expected_revision.trim().is_empty() {
                return Err(invalid(
                    "expected_revision is required — read it from get_asset",
                ));
            }
            if let Some(d) = &a.description {
                let text = d.trim();
                if text.is_empty() || text.chars().count() > MAX_DESCRIPTION_CHARS {
                    return Err(invalid(format!(
                        "asset {}: a description is 1 to {MAX_DESCRIPTION_CHARS} characters",
                        a.asset_id
                    )));
                }
            }
            let tags: Vec<TagAssignment> = a
                .tags
                .iter()
                .map(|t| TagAssignment {
                    namespace: t.namespace.clone(),
                    value: t.value.clone(),
                    confidence: t.confidence,
                })
                .collect();
            validate_assignments(&source, &tags)
                .map_err(|e| invalid(format!("asset {}: {e}", a.asset_id)))?;
        }
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let (receipt, detail) = self.with_reader(|cat| {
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
            }
            let receipt = cat.tag_request_receipt(&req.request_id).map_err(core_err)?;
            // A committed request replays from its receipt whatever the vocabulary is now; only
            // a new one is held to it — here, and again inside the write's transaction.
            if receipt.is_none() {
                let guard = vocabulary_guard(req.vocabulary_revision.as_deref(), false, policy)?;
                let terms: Vec<(i64, &str, &str)> = req
                    .assets
                    .iter()
                    .flat_map(|a| {
                        a.tags
                            .iter()
                            .map(move |t| (a.asset_id, t.namespace.as_str(), t.value.as_str()))
                    })
                    .collect();
                cat.validate_vocabulary_assignments(&guard, &terms)
                    .map_err(core_err)?;
            }
            // What the approval prompt shows: per asset, this producer's current tags and the
            // proposal, and the proposed caption.
            let assets: Vec<Value> = req
                .assets
                .iter()
                .map(|a| {
                    let current: Vec<String> = cat
                        .asset_tag_rows(a.asset_id)
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|r| r.source == source)
                        .map(|r| format!("{}:{}", r.namespace, r.value))
                        .collect();
                    let proposed: Vec<String> = a
                        .tags
                        .iter()
                        .map(|t| format!("{}:{}", t.namespace, t.value))
                        .collect();
                    json!({
                        "asset_id": a.asset_id, "mode": a.mode, "current": current,
                        "proposed": proposed, "description": a.description,
                    })
                })
                .collect();
            Ok((receipt, json!({ "producer": source, "assets": assets })))
        })?;
        let conflict = |id: &str| {
            ApiError::new(
                "request_conflict",
                format!("request {id} was already used with a different body"),
            )
        };
        // A committed request answers from its receipt, however long ago it committed.
        if let Some(r) = receipt {
            return if r.digest == digest {
                Ok(TagBatchKickoff::Replayed {
                    request_id: req.request_id,
                    result: r.result,
                })
            } else {
                Err(conflict(&req.request_id))
            };
        }
        // A parked one answers with its job.
        let parked = self.parked(|gate| {
            gate.iter().find_map(|(job_id, p)| match p {
                Parked::TagBatch(p, d) if p.request_id == req.request_id => {
                    Some((job_id.clone(), *d == digest))
                }
                _ => None,
            })
        });
        if let Some((job_id, same)) = parked {
            if !same {
                return Err(conflict(&req.request_id));
            }
            return self
                .jobs()
                .get(&job_id)
                .map(TagBatchKickoff::Started)
                .ok_or_else(|| ApiError::new("job_failed", "the parked job is gone"));
        }
        let label = match (kind, req.assets[0].tags.first()) {
            ("add_tag", Some(t)) => format!(
                "Add tag {}:{} to asset {} as {source}",
                t.namespace, t.value, req.assets[0].asset_id
            ),
            _ => format!("Write tags on {} asset(s) as {source}", req.assets.len()),
        };
        let job = self.gate(
            caller,
            kind,
            label,
            Some(detail),
            Parked::TagBatch(req, digest),
        );
        Ok(TagBatchKickoff::Started(job))
    }

    /// Run an approved request through the writer, then answer from its receipt — the catalog's
    /// own record of what committed, not this process's memory of it.
    ///
    /// The worker claims the job first ([`Job::start`]): a cancel that came between the approval
    /// and here has already ended it `cancelled`, and nothing is written. A cancel after this is
    /// heard once, just before the write; once the write is under way the job ends as the write
    /// did — `done` with its receipt, not `cancelled` over a committed change.
    pub(crate) fn run_tag_batch(&self, job: Arc<Job>, req: TagBatchRequest, digest: String) {
        if !job.start() {
            return;
        }
        if job.is_cancelled() {
            return job.set_state(JobState::Cancelled);
        }
        // The tool switched off while the request waited: the person's later "no" wins. The job's
        // kind is the tool that asked — `write_tags`, or an agent's `add_tag`.
        if job.origin == crate::changes::Origin::Agent && !self.agent_tool_enabled(&job.kind) {
            return job.fail(format!(
                "tool_disabled: {} was switched off before it ran",
                job.kind
            ));
        }
        // The producer is checked again (ENGINE-API §8.3, "revalidate at execution time"): a person
        // who renamed or cleared it while the request waited did not mean the old name to be
        // credited with it.
        if job.origin == crate::changes::Origin::Agent {
            match self.configured_producer() {
                Ok(p) if req.assets.iter().all(|a| a.producer_id == p) => {}
                Ok(p) => {
                    return job.fail(format!(
                        "producer_mismatch: the agent producer is {p:?} now, not the one this \
                         request was made as"
                    ))
                }
                Err(e) => return job.fail(format!("{}: {}", e.code, e.message)),
            }
        }
        let request_id = req.request_id.clone();
        let policy = self.config_store().read(|c| c.vocabulary_policy());
        let guard = match vocabulary_guard(req.vocabulary_revision.as_deref(), false, policy) {
            Ok(guard) => guard,
            Err(e) => return job.fail(format!("{}: {}", e.code, e.message)),
        };
        let written = self.writer().run_as(
            Op::GuardedTagBatch {
                batch: to_core_batch(&req, &digest),
                guard,
            },
            job.origin,
        );
        if let Err(e) = written {
            return job.fail(e.to_string());
        }
        match self.with_reader(|cat| cat.tag_request_receipt(&request_id).map_err(core_err)) {
            Ok(Some(r)) => job.finish(r.result),
            Ok(None) => job.fail("the write reported success but left no receipt"),
            Err(e) => job.fail(e.message),
        }
    }
}
