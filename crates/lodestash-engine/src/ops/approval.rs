//! `approval_preview` (UI-SPEC §11.6b; KANBAN R9) — `Ui` audience.
//!
//! What a request waiting on the person would do, so they approve what will actually be written:
//! per asset, the tags a write adds, removes or keeps of the one source it writes as, and the
//! caption it writes; a review's decisions; a proposal's vocabulary changes; an export's or
//! import's destination.
//!
//! **It applies nothing.** The parked request is copied out of the gate under its lock and the
//! lock let go; the rest is reads through a catalog reader — no writer command, no job state
//! change, no claim on the request. Approving and denying stay `approve_job` / `deny_job`. The
//! diff is worked out against what the catalog holds **now**, not what it held when the agent
//! asked, so a tag added since shows as kept rather than added; and an asset that changed since
//! the agent read it says so (`stale`): its write would be refused `revision_conflict`.

use std::collections::HashSet;
use std::path::PathBuf;

use lodestash_core::catalog::{ai_source, normalize_tag, AssetTagRow, CatalogReader};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, gate::Parked, job_not_found};
use crate::jobs::JobState;
use crate::Engine;

/// A parked request, copied out of the gate so the catalog is read without holding its lock.
enum Waiting {
    Tags(TagBatchRequest),
    Review(TagReviewRequest),
    Vocabulary(VocabularyProposalRequest),
    Export(ExportArgs, PathBuf),
    Import(ImportRequest, i64),
}

impl Waiting {
    fn of(parked: &Parked) -> Self {
        match parked {
            Parked::TagBatch(r, _) => Self::Tags(r.clone()),
            Parked::TagReview(r, _) => Self::Review(r.clone()),
            Parked::Vocabulary(r, _) => Self::Vocabulary(r.clone()),
            Parked::Export(r, dest) => Self::Export(r.clone(), dest.clone()),
            Parked::Import(r, project_id, _) => Self::Import(r.clone(), *project_id),
        }
    }
}

/// A namespace as the catalog files it: lowercased, `free` when blank.
fn namespace(raw: &str) -> String {
    let ns = raw.trim().to_lowercase();
    if ns.is_empty() {
        "free".to_string()
    } else {
        ns
    }
}

/// The key two spellings of one label share (`normalize_tag`'s).
fn key(ns: &str, value: &str) -> Option<String> {
    normalize_tag(ns, value).map(|(k, _)| k)
}

fn tag(row_ns: &str, value: &str, source: &str, change: &str) -> ApprovalTag {
    ApprovalTag {
        namespace: namespace(row_ns),
        value: value.to_string(),
        source: source.to_string(),
        change: change.to_string(),
        reason: None,
    }
}

/// One asset as the preview names it: its name and type, or neither when the catalog no longer
/// has it as a live asset.
fn named(cat: &CatalogReader, asset_id: i64) -> Result<ApprovalAsset, ApiError> {
    let row = cat
        .asset_summaries(&[asset_id])
        .map_err(core_err)?
        .into_iter()
        .next();
    Ok(ApprovalAsset {
        asset_id,
        stale: row.is_none(),
        name: row.as_ref().map(|r| r.name.clone()),
        media_type: row.map(|r| r.media_type),
        mode: None,
        tags: Vec::new(),
        description: None,
        other_tags: 0,
    })
}

/// A `write_tags` asset: this producer's associations now, against the proposal.
fn tag_write(cat: &CatalogReader, a: &TagBatchAsset) -> Result<ApprovalAsset, ApiError> {
    let mut out = named(cat, a.asset_id)?;
    out.mode = Some(a.mode.clone());
    if out.name.is_none() {
        return Ok(out);
    }
    let source = ai_source(&a.producer_id);
    let rows = cat.asset_tag_rows(a.asset_id).map_err(core_err)?;
    let (mine, others): (Vec<AssetTagRow>, Vec<AssetTagRow>) =
        rows.into_iter().partition(|r| r.source == source);
    out.other_tags = others.len();
    let stored = |k: &str| {
        mine.iter()
            .find(|r| key(&r.namespace, &r.value).as_deref() == Some(k))
    };
    let mut proposed = HashSet::new();
    for t in &a.tags {
        let ns = namespace(&t.namespace);
        let Some((k, display)) = normalize_tag(&ns, &t.value) else {
            continue;
        };
        if !proposed.insert(k.clone()) {
            continue; // the same label twice is one assignment
        }
        out.tags.push(match stored(&k) {
            Some(r) => tag(&r.namespace, &r.value, &source, "keep"),
            None => tag(&ns, &display, &source, "add"),
        });
    }
    if a.mode == "replace_producer" {
        for r in &mine {
            if key(&r.namespace, &r.value).is_none_or(|k| !proposed.contains(&k)) {
                out.tags
                    .push(tag(&r.namespace, &r.value, &source, "remove"));
            }
        }
    }
    if let Some(after) = a
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        let before = cat.asset_description(a.asset_id).map_err(core_err)?;
        if before.as_deref().map(str::trim) != Some(after) {
            out.description = Some(ApprovalDescription {
                before,
                after: after.to_string(),
            });
        }
    }
    out.stale = cat.annotation_revision(a.asset_id).map_err(core_err)? != a.expected_revision;
    Ok(out)
}

/// A `review_tags` asset: each decision on the association it names.
fn tag_review(cat: &CatalogReader, a: &TagReviewAsset) -> Result<ApprovalAsset, ApiError> {
    let mut out = named(cat, a.asset_id)?;
    if out.name.is_none() {
        return Ok(out);
    }
    let rows = cat.asset_tag_rows(a.asset_id).map_err(core_err)?;
    let mut named_rows = HashSet::new();
    let mut missing = false;
    for d in &a.decisions {
        let k = key(&d.namespace, &d.value);
        let at = rows
            .iter()
            .position(|r| r.source == d.source && key(&r.namespace, &r.value) == k);
        let (ns, value) = match at {
            Some(i) => {
                named_rows.insert(i);
                (rows[i].namespace.as_str(), rows[i].value.as_str())
            }
            None => {
                missing = true;
                (d.namespace.as_str(), d.value.as_str())
            }
        };
        let change = if d.action == "reject" {
            "remove"
        } else {
            "keep"
        };
        out.tags.push(ApprovalTag {
            reason: Some(d.reason.clone()),
            ..tag(ns, value, &d.source, change)
        });
    }
    out.other_tags = rows.len() - named_rows.len();
    out.stale =
        missing || cat.annotation_revision(a.asset_id).map_err(core_err)? != a.expected_revision;
    Ok(out)
}

impl Engine {
    /// `approval_preview`: only a job that is waiting on the person, and only reads.
    pub(crate) fn approval_preview(&self, job_id: &str) -> Result<ApprovalPreview, ApiError> {
        let job = self.jobs().get(job_id).ok_or_else(job_not_found)?;
        let waiting = self.parked(|gate| gate.get(job_id).map(Waiting::of));
        let Some(waiting) = waiting.filter(|_| job.state() == JobState::AwaitingApproval) else {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "this job is not waiting for approval — it is {}",
                    job.state().as_str()
                ),
            ));
        };
        let row = self
            .jobs_tray()
            .active
            .into_iter()
            .find(|j| j.job_id == job_id);
        let mut preview = ApprovalPreview {
            job_id: job.id.clone(),
            kind: job.kind.clone(),
            label: job.label.clone(),
            origin: row
                .as_ref()
                .map_or_else(|| "agent".to_string(), |r| r.origin.clone()),
            asked_at_ms: row.and_then(|r| r.started_at_ms),
            producer: None,
            assets: Vec::new(),
            assets_total: 0,
            vocabulary: Vec::new(),
            files: None,
        };
        let reviewer = self.configured_producer().ok().map(|p| ai_source(&p));
        self.with_reader(|cat| {
            match &waiting {
                Waiting::Tags(req) => {
                    preview.producer = req.assets.first().map(|a| ai_source(&a.producer_id));
                    preview.assets_total = req.assets.len();
                    for a in req.assets.iter().take(APPROVAL_PREVIEW_ASSETS) {
                        preview.assets.push(tag_write(cat, a)?);
                    }
                }
                Waiting::Review(req) => {
                    preview.producer = reviewer.clone();
                    preview.assets_total = req.assets.len();
                    for a in req.assets.iter().take(APPROVAL_PREVIEW_ASSETS) {
                        preview.assets.push(tag_review(cat, a)?);
                    }
                }
                Waiting::Vocabulary(req) => {
                    preview.producer = reviewer.clone();
                    for c in &req.changes {
                        preview.vocabulary.push(vocabulary_change(cat, c)?);
                    }
                }
                Waiting::Export(req, dest) => {
                    preview.files = Some(ApprovalFiles {
                        action: "export".into(),
                        destination: dest.display().to_string(),
                        with_dependencies: req.with_dependencies,
                    });
                    preview.assets_total = req.asset_ids.len();
                    for id in req.asset_ids.iter().take(APPROVAL_PREVIEW_ASSETS) {
                        preview.assets.push(named(cat, *id)?);
                    }
                }
                Waiting::Import(req, project_id) => {
                    let project = cat
                        .list_projects()
                        .map_err(core_err)?
                        .into_iter()
                        .find(|p| p.id == *project_id);
                    let folder = req
                        .dest_subfolder
                        .clone()
                        .or_else(|| project.as_ref().and_then(|p| p.dest_subfolder.clone()))
                        .unwrap_or_else(|| "Lodestash".to_string());
                    let name = project.map_or_else(|| format!("project {project_id}"), |p| p.name);
                    preview.files = Some(ApprovalFiles {
                        action: "import".into(),
                        destination: format!("{name} — Assets/{folder}"),
                        with_dependencies: req.with_dependencies,
                    });
                    preview.assets_total = req.asset_ids.len();
                    for id in req.asset_ids.iter().take(APPROVAL_PREVIEW_ASSETS) {
                        preview.assets.push(named(cat, *id)?);
                    }
                }
            }
            Ok(())
        })?;
        Ok(preview)
    }
}

/// One proposed vocabulary change, as the person reads it.
fn vocabulary_change(
    cat: &CatalogReader,
    change: &VocabularyChangeIn,
) -> Result<ApprovalVocabularyChange, ApiError> {
    Ok(match change {
        VocabularyChangeIn::Trait {
            namespace: ns,
            value,
            scope,
            usage_note,
            teach,
        } => ApprovalVocabularyChange {
            kind: "trait".into(),
            term: format!("{}:{}", namespace(ns), value.trim()),
            scope: scope.clone(),
            teach: *teach,
            note: usage_note.clone(),
            parent: None,
        },
        VocabularyChangeIn::Category {
            taxonomy_id,
            parent_id,
            label,
            reason,
        } => {
            let taxonomy = cat
                .taxonomy_meta(*taxonomy_id)
                .map_err(core_err)?
                .map_or_else(|| format!("taxonomy {taxonomy_id}"), |(name, _)| name);
            let parent = match parent_id {
                Some(id) => {
                    let path = cat
                        .list_categories(*taxonomy_id)
                        .map_err(core_err)?
                        .into_iter()
                        .find(|(cid, _, _)| cid == id)
                        .map_or_else(|| format!("category {id}"), |(_, _, path)| path);
                    format!("{taxonomy} / {path}")
                }
                None => taxonomy,
            };
            ApprovalVocabularyChange {
                kind: "category".into(),
                term: label.trim().to_string(),
                scope: None,
                teach: false,
                note: Some(reason.clone()),
                parent: Some(parent),
            }
        }
    })
}
