//! Unity projects, the import queue and staging (ENGINE-API §5, §6).
//!
//! An import parks on the approval gate (for an agent), then lands one of two ways (UI-SPEC
//! §16.3, ADR-0036). A project whose Unity plugin is polling (its heartbeat, [`PLUGIN_LIVE`]) has
//! it **queued** for the plugin, which polls it under a lease and acks what it imported — the ack
//! writes the durable `import_record`, with the path and GUID Unity really assigned. Any other
//! project has it **copied** by Lodestash itself (`file_copy.rs`, Level 1), which records what it
//! wrote the same way. The queue is in memory, like the job registry: a crash loses the queue,
//! never the catalog (§5 "Transient vs durable").

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lodestash_core::catalog::{AssetSummaryRow, ImportSpec, PipelineAdvisory};
use lodestash_protocol::dto::{
    AckAsset, ExistingChoice, ImportBridge, ImportRequest, RegisterProjectArgs,
};
use lodestash_protocol::{codes, ApiError, Caller};
use serde_json::{json, Value};

use super::{core_err, gate::Parked, lock, refusal};
use crate::jobs::Job;
use crate::writer::Op;
use crate::Engine;

/// How long a polled import stays invisible to further polls: long enough for a Unity import and
/// a domain reload, short enough that a crashed plugin's work is redelivered in the same session.
const IMPORT_LEASE: std::time::Duration = std::time::Duration::from_secs(60);

/// How recently a project's plugin must have polled its queue for an import to be handed to it
/// (ENGINE-API §5.1 heartbeat; ADR-0036): a long-poll answers within ~25 s, so a plugin that is
/// running has polled well inside a minute. Older than this, or never, the import is copied.
pub(crate) const PLUGIN_LIVE: std::time::Duration = std::time::Duration::from_secs(60);

/// One approved import: waiting for the plugin (ENGINE-API §5.3), or — never queued — what a
/// Level 1 copy writes (`file_copy.rs`).
pub(crate) struct QueueEntry {
    request_id: String,
    pub(super) job_id: String,
    pub(super) project_id: i64,
    /// The resolved dependency closure — what the plugin will actually import.
    pub(super) asset_ids: Vec<i64>,
    with_deps: bool,
    /// The request's, else the project's own (`dest_subfolder`, UI-SPEC §16.2).
    pub(super) dest_subfolder: Option<String>,
    /// The copies already in the project this request may write over (ENGINE-API §5.4
    /// `overwrite`), as `(asset_id, dest_path)`: each Lodestash's own recorded file, inside the
    /// project and outside every library root and the Asset Store cache, and still exactly as it
    /// was written (ADR-0046).
    pub(super) replace: Vec<(i64, String)>,
    /// Assets whose existing record the ack replaces rather than keeps: `replace`'s, and those
    /// whose recorded copy was gone from the project.
    rerecord: Vec<i64>,
    /// Staged picks that leave the project's tray once they are in the project: acked by this
    /// request, or already there and left alone (`kept`).
    unstage: Vec<i64>,
    /// Assets already in the project that this request leaves alone.
    kept: Vec<i64>,
    /// While in the future the entry is in flight and **not** handed out again: a plugin that
    /// polls twice before acking (a retry, a domain reload, a dropped response) would otherwise
    /// copy the files into `Assets/` twice — the dup-guard stops only the duplicate *record*.
    leased_until: Option<std::time::Instant>,
}

/// One file that landed in a project, with what was written there (M44, ADR-0046): a Level 1
/// copy's own bytes and carried `.meta`, or what the plugin left at the acked path.
pub(super) struct LandedFile {
    pub(super) ack: AckAsset,
    pub(super) written: Option<crate::written::Fingerprint>,
    pub(super) meta_written: Option<crate::written::Fingerprint>,
}

/// A pending import the plugin drains on Unity's main thread (ENGINE-API §5.3).
pub struct ImportQueuePayload {
    pub request_id: String,
    pub job_id: String,
    pub dest_subfolder: Option<String>,
    pub assets: Vec<AssetSummaryRow>,
    /// The existing project files the plugin may write over, `(asset_id, dest_path)` — and no
    /// other: an asset not listed here whose file is already in the project is not replaced.
    pub replace: Vec<(i64, String)>,
}

/// What an import request decided (ENGINE-API §5.2, §5.4).
pub enum ImportKickoff {
    /// A job — parked on the gate for an agent, already queued for the person.
    Started {
        job: Arc<Job>,
        pipeline_mismatch: Vec<PipelineAdvisory>,
        /// Asked for, already in the project, left alone.
        skipped_existing: Vec<i64>,
        /// Asked for, already in the project, to be replaced.
        overwriting: Vec<i64>,
        /// How it lands: copied by Lodestash, or queued for the plugin (UI-SPEC §16.3).
        bridge: ImportBridge,
    },
    /// `existing: ask` and some asset is already in the project: nothing started.
    Conflict {
        existing: Vec<i64>,
        new: Vec<i64>,
        pipeline_mismatch: Vec<PipelineAdvisory>,
    },
    /// Every asset is already in the project (the dup-guard) and none is replaced: nothing to do.
    AllAlreadyImported {
        imported_existing: Vec<i64>,
        pipeline_mismatch: Vec<PipelineAdvisory>,
    },
}

impl ImportKickoff {
    /// The response body, one builder for every caller. The advisory key and the two lists of
    /// what was already there are **omitted when empty**, so a client that never sees them
    /// behaves as before they existed.
    pub fn to_json(&self) -> Value {
        let (mut body, advisories) = match self {
            ImportKickoff::Started {
                job,
                pipeline_mismatch,
                skipped_existing,
                overwriting,
                bridge,
            } => {
                let mut body = job.to_wire();
                if let Some(obj) = body.as_object_mut() {
                    obj.insert("bridge".into(), json!(bridge.as_str()));
                    if !skipped_existing.is_empty() {
                        obj.insert("skipped_existing".into(), json!(skipped_existing));
                    }
                    if !overwriting.is_empty() {
                        obj.insert("overwriting".into(), json!(overwriting));
                    }
                }
                (body, pipeline_mismatch)
            }
            ImportKickoff::Conflict {
                existing,
                new,
                pipeline_mismatch,
            } => (
                json!({ "job_id": null, "existing": existing, "new": new }),
                pipeline_mismatch,
            ),
            ImportKickoff::AllAlreadyImported {
                imported_existing,
                pipeline_mismatch,
            } => (
                json!({ "imported_existing": imported_existing, "job_id": null }),
                pipeline_mismatch,
            ),
        };
        if !advisories.is_empty() {
            if let Some(obj) = body.as_object_mut() {
                obj.insert(
                    "pipeline_mismatch".into(),
                    serde_json::to_value(advisories).unwrap_or(Value::Null),
                );
            }
        }
        body
    }
}

/// Where the assets an import asks for stand in its project (ENGINE-API §5.4), in the order asked.
#[derive(Debug, Default)]
pub(crate) struct Standing {
    /// Not in the project: no record, or a record whose copy is provably gone.
    pub(crate) new: Vec<i64>,
    /// Of `new`, those with a record whose copy is gone — the ack replaces that record.
    pub(crate) gone: Vec<i64>,
    /// In the project: a record whose copy is there, or cannot be shown not to be (the project
    /// folder does not resolve).
    pub(crate) existing: Vec<i64>,
    /// Of `existing`, the copies an `overwrite` may replace, `(asset_id, dest_path)`.
    pub(crate) replaceable: Vec<(i64, String)>,
}

/// Why an import could not even be queued.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    /// Nothing to import (`400 invalid_request`).
    Empty,
    /// `dest_subfolder` is not a plain relative folder under `Assets/` (`422 invalid`).
    BadFolder(String),
    /// No `project_id` and no editor registered (`409 project_not_registered`): the caller falls
    /// back to `export_asset` to a folder.
    NoProject,
    /// The catalog could not answer.
    Catalog(ApiError),
}

impl ImportError {
    pub(crate) fn into_api(self, empty: &str) -> ApiError {
        match self {
            ImportError::Empty => refusal("invalid_request", empty, ""),
            ImportError::BadFolder(dest) => ApiError::new(
                codes::INVALID,
                format!("dest_subfolder {dest:?} is not a plain relative folder under Assets/"),
            ),
            ImportError::NoProject => refusal(
                "project_not_registered",
                "No Unity project is registered.",
                "Open the Lodestash panel in Unity, or export to a folder instead.",
            ),
            ImportError::Catalog(e) => e,
        }
    }
}

impl Engine {
    /// `register_project` (ENGINE-API §5.1): register or refresh the editor and make it the active
    /// project. Idempotent on `project_path`; the id is read back from the catalog, not trusted
    /// from the write.
    pub(crate) fn register(
        &self,
        caller: &Caller,
        req: &RegisterProjectArgs,
    ) -> Result<(i64, bool), ApiError> {
        if req.project_path.trim().is_empty() {
            return Err(refusal(
                "invalid_request",
                "project_path must not be empty.",
                "",
            ));
        }
        // A bad colour or destination is the caller's mistake, said before anything is written.
        lodestash_core::catalog::check_project_prefs(
            req.color.as_deref(),
            req.dest_subfolder.as_deref(),
        )
        .map_err(|e| super::invalid(e.to_string()))?;
        self.write_as(
            caller,
            Op::RegisterProject {
                project_path: req.project_path.clone(),
                unity_version: req.unity_version.clone(),
                pipeline: req.pipeline.clone(),
                color: req.color.clone(),
                dest_subfolder: req.dest_subfolder.clone(),
            },
            ("job_failed", "The project could not be registered."),
        )?;
        let id = self.with_reader(|cat| {
            cat.list_projects()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.project_path == req.project_path)
                .map(|p| p.id)
                .ok_or_else(|| {
                    ApiError::new(
                        "job_failed",
                        "the project was registered but cannot be read back",
                    )
                })
        })?;
        Ok((id, true))
    }

    /// Queue an import into a Unity project (ENGINE-API §5.2) the way an agent asks for one:
    /// resolve the target (given, else the active editor), apply the §5.4 dup-guard, and park
    /// what is new on the approval gate. The desktop's own "Add to project" asks this way too.
    pub fn request_import(&self, req: ImportRequest) -> Result<ImportKickoff, ImportError> {
        self.import_as(&Caller::Agent, req)
    }

    pub(crate) fn import_as(
        &self,
        caller: &Caller,
        req: ImportRequest,
    ) -> Result<ImportKickoff, ImportError> {
        self.import_with_tray(caller, req, Vec::new())
    }

    /// [`Self::import_as`], with the staged picks that leave the tray once they are in the
    /// project (`import_staged`'s; empty for any other import).
    fn import_with_tray(
        &self,
        caller: &Caller,
        req: ImportRequest,
        unstage: Vec<i64>,
    ) -> Result<ImportKickoff, ImportError> {
        if req.asset_ids.is_empty() {
            return Err(ImportError::Empty);
        }
        // The folder an import lands in is joined onto the project (Level 1 writes there, Level 2
        // hands it to the plugin): only a plain relative path, said before anything starts.
        if let Some(dest) = req.dest_subfolder.as_deref().filter(|d| !d.is_empty()) {
            if !lodestash_core::types::is_plain_relative_path(dest) {
                return Err(ImportError::BadFolder(dest.to_string()));
            }
        }
        let (project_id, pipeline_mismatch) = self
            .with_reader(|cat| {
                let project_id = match req.project_id {
                    Some(id) => Some(id),
                    None => cat
                        .list_projects()
                        .ok()
                        .and_then(|ps| ps.into_iter().find(|p| p.is_active).map(|p| p.id)),
                };
                let Some(project_id) = project_id else {
                    return Ok(None);
                };
                // The pipeline advisory over what was *asked for* — a re-import of an asset
                // already there is still worth the warning.
                let mismatch = cat
                    .pipeline_mismatches(&req.asset_ids, project_id)
                    .unwrap_or_default();
                Ok(Some((project_id, mismatch)))
            })
            .map_err(ImportError::Catalog)?
            .ok_or(ImportError::NoProject)?;
        // §5.4 dup-guard: which of these are in the project already.
        let standing = self
            .standing(project_id, &req.asset_ids)
            .map_err(ImportError::Catalog)?;
        if req.existing == ExistingChoice::Ask && !standing.existing.is_empty() {
            return Ok(ImportKickoff::Conflict {
                existing: standing.existing,
                new: standing.new,
                pipeline_mismatch,
            });
        }
        let overwriting: Vec<i64> = if req.existing == ExistingChoice::Overwrite {
            standing.replaceable.iter().map(|(id, _)| *id).collect()
        } else {
            Vec::new()
        };
        let skipped_existing: Vec<i64> = standing
            .existing
            .iter()
            .copied()
            .filter(|id| !overwriting.contains(id))
            .collect();
        let to_import: Vec<i64> = req
            .asset_ids
            .iter()
            .copied()
            .filter(|id| standing.new.contains(id) || overwriting.contains(id))
            .collect();
        if to_import.is_empty() {
            return Ok(ImportKickoff::AllAlreadyImported {
                imported_existing: standing.existing,
                pipeline_mismatch,
            });
        }
        let label = if overwriting.is_empty() {
            format!(
                "Import {} asset(s) into project {project_id}",
                to_import.len()
            )
        } else {
            format!(
                "Import {} asset(s) into project {project_id}, replacing {} already there",
                to_import.len(),
                overwriting.len()
            )
        };
        let mut stored = req;
        // Approval imports exactly what was advertised: the new assets, and the copies to replace.
        stored.asset_ids = to_import;
        if stored.existing == ExistingChoice::Ask {
            stored.existing = ExistingChoice::Skip; // nothing was there to ask about
        }
        let job = self.gate(
            caller,
            "import",
            label,
            None,
            Parked::Import(stored, project_id, unstage),
        );
        Ok(ImportKickoff::Started {
            job,
            pipeline_mismatch,
            skipped_existing,
            overwriting,
            // The person's import was set going inside `gate`, a moment ago; an agent's is
            // decided again when it is approved.
            bridge: self.bridge_for(project_id),
        })
    }

    /// Where `asset_ids` stand in `project_id` (ENGINE-API §5.4). A record alone does not make
    /// an asset present: its copy must still be on disk — a copy the person deleted from the
    /// project is imported again. When the project folder does not resolve nothing can be shown
    /// gone, so every record counts as present (and none as replaceable).
    ///
    /// **Replaceable** is the non-destructive fence for `overwrite`: the recorded `dest_path` —
    /// written by Lodestash's own import — resolves to a regular file inside the project (the
    /// fence batch undo uses), that file is not in any library source root or the Asset Store
    /// cache, and it is still exactly what the import wrote — its recorded length and BLAKE3 (M44,
    /// ADR-0046). A copy the person changed, or one recorded before M44, is in the project and
    /// never replaced. Roots that cannot be read make nothing replaceable.
    pub(crate) fn standing(
        &self,
        project_id: i64,
        asset_ids: &[i64],
    ) -> Result<Standing, ApiError> {
        let (records, project_path, roots) = self.with_reader(|cat| {
            let records = cat
                .project_import_written(asset_ids, project_id)
                .map_err(core_err)?;
            let path = cat
                .list_projects()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.id == project_id)
                .map(|p| p.project_path);
            Ok((records, path, cat.source_roots()))
        })?;
        let mut out = Standing::default();
        if records.is_empty() {
            out.new = asset_ids.to_vec();
            return Ok(out);
        }
        let root = project_path.and_then(|p| Path::new(&p).canonicalize().ok());
        let originals: Option<Vec<PathBuf>> = match roots {
            Ok(roots) => Some(crate::sandbox::originals(roots, &self.unity_cache_roots())),
            Err(e) => {
                tracing::warn!(%e, "import: the source roots could not be read; nothing is overwritten");
                None
            }
        };
        for &id in asset_ids {
            let Some((_, dest, written)) = records.iter().find(|(a, _, _)| *a == id) else {
                out.new.push(id);
                continue;
            };
            let Some(root) = &root else {
                out.existing.push(id);
                continue;
            };
            use crate::writer::ProjectFile;
            match crate::writer::project_file(root, dest) {
                ProjectFile::Gone => {
                    out.new.push(id);
                    out.gone.push(id);
                }
                ProjectFile::Refused => out.existing.push(id),
                ProjectFile::Delete(abs) => match std::fs::symlink_metadata(&abs) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        out.new.push(id);
                        out.gone.push(id);
                    }
                    Err(_) => out.existing.push(id),
                    Ok(meta) => {
                        out.existing.push(id);
                        let safe = meta.file_type().is_file()
                            && originals
                                .as_ref()
                                .is_some_and(|o| !crate::sandbox::inside_any(&abs, o))
                            // Read last: only a copy that passed every other fence is hashed.
                            && crate::written::judge(&abs, written.as_ref()).is_ok_and(|v| {
                                v == crate::written::Verdict::Unchanged
                            });
                        if safe {
                            out.replaceable.push((id, dest.clone()));
                        } else {
                            tracing::info!(asset_id = id, %dest, "import: a copy in the project that may not be overwritten");
                        }
                    }
                },
            }
        }
        Ok(out)
    }

    /// `import_to_project`.
    pub(crate) fn import(
        &self,
        caller: &Caller,
        req: ImportRequest,
    ) -> Result<ImportKickoff, ApiError> {
        self.import_as(caller, req)
            .map_err(|e| e.into_api("asset_ids must not be empty."))
    }

    /// `import_staged` — the staged shortlist, through the same gate and queue. What it lands
    /// leaves the tray when the editor acks it (UI-SPEC §16.2).
    pub(crate) fn import_the_tray(
        &self,
        caller: &Caller,
        existing: ExistingChoice,
    ) -> Result<ImportKickoff, ApiError> {
        let ids: Vec<i64> = self.staged_rows()?.into_iter().map(|a| a.id).collect();
        self.import_with_tray(
            caller,
            ImportRequest {
                project_id: None,
                asset_ids: ids.clone(),
                dest_subfolder: None,
                with_dependencies: true,
                existing,
            },
            ids,
        )
        .map_err(|e| e.into_api("The staging tray is empty."))
    }

    /// How an import into `project_id` lands now (UI-SPEC §16.3, ADR-0036): `plugin` while the
    /// project's plugin has polled its queue within [`PLUGIN_LIVE`], `copy` otherwise.
    pub(crate) fn bridge_for(&self, project_id: i64) -> ImportBridge {
        let live = lock(&self.agents().plugin_seen)
            .get(&project_id)
            .is_some_and(|seen| seen.elapsed() < PLUGIN_LIVE);
        if live {
            ImportBridge::Plugin
        } else {
            ImportBridge::Copy
        }
    }

    /// The approved import is set going: the dependency closure is resolved (the same resolver as
    /// export), the §5.4 choice applied, and then — decided here, once — it is **enqueued** for a
    /// plugin that is polling (the job stays `running` until the plugin acks), or **copied** into
    /// the project by Lodestash on a worker (Level 1, `file_copy.rs`). A queued import stays
    /// queued if the plugin then goes quiet; a copy already running is never handed to a plugin
    /// that appears during it — the copy is not in the queue.
    ///
    /// The §5.4 choice applies to the whole closure, not only the picks: a linked material already
    /// in the project is left alone by `skip` and replaced by `overwrite` (where that is safe),
    /// as the pick that links it would be.
    pub(crate) fn enqueue_import(
        &self,
        job: Arc<Job>,
        req: ImportRequest,
        project_id: i64,
        unstage: Vec<i64>,
    ) {
        if !job.start() {
            return;
        }
        let project = match self.with_reader(|cat| {
            Ok(cat
                .list_projects()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.id == project_id))
        }) {
            Ok(Some(p)) => p,
            Ok(None) => return job.fail(format!("project {project_id} is not registered")),
            Err(e) => return job.fail(e.message),
        };
        let ids = if req.with_dependencies {
            match self.with_reader(|cat| cat.dependency_closure(&req.asset_ids).map_err(core_err)) {
                Ok(ids) => ids,
                Err(e) => return job.fail(e.message),
            }
        } else {
            req.asset_ids.clone()
        };
        // The staged picks are looked at too: one already in the project was left out of the
        // request, yet is through and leaves the tray with the rest (`kept`).
        let mut look = ids.clone();
        look.extend(unstage.iter().copied().filter(|id| !ids.contains(id)));
        let standing = match self.standing(project_id, &look) {
            Ok(s) => s,
            Err(e) => return job.fail(e.message),
        };
        // Only what this request sends: a staged pick left out of it (skipped) is looked at to
        // clear the tray, never offered for writing over.
        let replace: Vec<(i64, String)> = if req.existing == ExistingChoice::Overwrite {
            standing
                .replaceable
                .into_iter()
                .filter(|(id, _)| ids.contains(id))
                .collect()
        } else {
            Vec::new()
        };
        let queued: Vec<i64> = ids
            .into_iter()
            .filter(|id| standing.new.contains(id) || replace.iter().any(|(r, _)| r == id))
            .collect();
        let bridge = self.bridge_for(project_id);
        if queued.is_empty() {
            // Everything arrived in the project between the answer and now.
            return job.finish(json!({
                "project_id": project_id,
                "recorded": 0,
                "replaced": 0,
                "already_imported": standing.existing.len(),
                "batch_id": null,
                "bridge": bridge.as_str(),
            }));
        }
        let kept: Vec<i64> = standing
            .existing
            .iter()
            .copied()
            .filter(|id| !replace.iter().any(|(r, _)| r == id))
            .collect();
        let mut rerecord = standing.gone;
        rerecord.extend(replace.iter().map(|(id, _)| *id));
        let entry = QueueEntry {
            request_id: format!("req_{}", uuid::Uuid::new_v4().simple()),
            job_id: job.id.clone(),
            project_id,
            asset_ids: queued,
            with_deps: req.with_dependencies,
            // Both bridges land in the same folder: the request's, else the project's own.
            dest_subfolder: req
                .dest_subfolder
                .filter(|d| !d.is_empty())
                .or(project.dest_subfolder),
            replace,
            rerecord,
            unstage,
            kept,
            leased_until: None,
        };
        match bridge {
            ImportBridge::Plugin => lock(&self.agents().import_queue).push(entry),
            ImportBridge::Copy => {
                let engine = self.clone();
                let path = project.project_path;
                std::thread::spawn(move || engine.copy_into_project(job, entry, path));
            }
        }
    }

    /// A stopped import (`cancel_job`) that the editor has not taken yet leaves the queue and ends
    /// `cancelled` — nothing was copied or recorded. One already handed out (leased) stays: the
    /// editor may be copying it, and its ack is what says what landed.
    pub(crate) fn drop_queued_import(&self, job: &Arc<Job>) {
        let now = std::time::Instant::now();
        let dropped = {
            let mut q = lock(&self.agents().import_queue);
            let before = q.len();
            q.retain(|e| e.job_id != job.id || e.leased_until.is_some_and(|t| t > now));
            q.len() < before
        };
        if dropped {
            job.set_state(crate::jobs::JobState::Cancelled);
        }
    }

    /// The plugin drains this project's pending imports (ENGINE-API §5.3 `GET /v1/import-queue`).
    /// Each one handed out is leased; a poll inside the lease does not see it again.
    ///
    /// ponytail: answers at once with whatever is pending; the spec's ~25 s long-poll is an
    /// optimisation, not a correctness requirement.
    pub fn poll_import_queue(&self, project_id: i64) -> Result<Vec<ImportQueuePayload>, ApiError> {
        // The plugin's heartbeat (ENGINE-API §5.1): from now on, for [`PLUGIN_LIVE`], imports
        // into this project go to its queue rather than being copied (ADR-0036).
        lock(&self.agents().plugin_seen).insert(project_id, std::time::Instant::now());
        #[allow(clippy::type_complexity)]
        let pending: Vec<(String, String, Option<String>, Vec<i64>, Vec<(i64, String)>)> = {
            let mut q = lock(&self.agents().import_queue);
            let now = std::time::Instant::now();
            q.iter_mut()
                .filter(|e| e.project_id == project_id && e.leased_until.is_none_or(|t| t <= now))
                .map(|e| {
                    e.leased_until = Some(now + IMPORT_LEASE);
                    (
                        e.request_id.clone(),
                        e.job_id.clone(),
                        e.dest_subfolder.clone(),
                        e.asset_ids.clone(),
                        e.replace.clone(),
                    )
                })
                .collect()
        };
        self.with_reader(|cat| {
            pending
                .into_iter()
                .map(|(request_id, job_id, dest_subfolder, ids, replace)| {
                    Ok(ImportQueuePayload {
                        request_id,
                        job_id,
                        dest_subfolder,
                        assets: cat.asset_summaries(&ids).map_err(core_err)?,
                        replace,
                    })
                })
                .collect()
        })
    }

    /// The plugin reports an import finished (ENGINE-API §5.3 ack): the queued request is removed,
    /// one durable `import_record` per acked asset is written with the real path and GUID (the
    /// dup-guard still applies), and the job is done.
    pub(crate) fn ack_import(
        &self,
        request_id: &str,
        imported: Vec<AckAsset>,
    ) -> Result<(), ApiError> {
        let unknown = || {
            refusal(
                codes::NOT_FOUND,
                "No such import request.",
                "It may have been acked already, or the session restarted.",
            )
        };
        let entry = {
            let mut q = lock(&self.agents().import_queue);
            let pos = q
                .iter()
                .position(|e| e.request_id == request_id)
                .ok_or_else(unknown)?;
            // The ack may claim only what this request queued: otherwise any holder of the token
            // could write durable records for arbitrary assets. A client acking ids it was never
            // given is malformed — refused whole, not filtered.
            if let Some(bad) = imported
                .iter()
                .find(|a| !q[pos].asset_ids.contains(&a.asset_id))
            {
                tracing::warn!(
                    request_id,
                    asset_id = bad.asset_id,
                    "ack claimed an asset that was not queued for this request"
                );
                return Err(unknown());
            }
            // `dest_path` is joined onto the project root and deleted by batch undo, so only a
            // plain project-relative path is recorded — refused before the entry is taken, so
            // the plugin can ack again with the real paths.
            if let Some(bad) = imported
                .iter()
                .find(|a| !lodestash_core::types::is_plain_relative_path(&a.dest_path))
            {
                return Err(ApiError::new(
                    codes::INVALID,
                    format!(
                        "dest_path {:?} for asset {} is not a path inside the project",
                        bad.dest_path, bad.asset_id
                    ),
                ));
            }
            q.remove(pos)
        };
        let job = self.jobs().get(&entry.job_id);
        let origin = job
            .as_ref()
            .map_or(crate::changes::Origin::Agent, |j| j.origin);
        let landed = self.as_landed(entry.project_id, imported);
        let result = self.record_landed(&entry, &landed, origin, ImportBridge::Plugin)?;
        if let Some(job) = job {
            job.finish(result);
        }
        Ok(())
    }

    /// What the plugin acked, each file fingerprinted where it landed (M44, ADR-0046): the plugin
    /// wrote it, so what is at `dest_path` now is what undo and Overwrite later judge. A file that
    /// cannot be read there — the project gone, a path that leaves it — is recorded without one,
    /// and is then never removed nor replaced.
    fn as_landed(&self, project_id: i64, imported: Vec<AckAsset>) -> Vec<LandedFile> {
        let root = self
            .with_reader(|cat| cat.list_projects().map_err(core_err))
            .ok()
            .and_then(|ps| ps.into_iter().find(|p| p.id == project_id))
            .and_then(|p| Path::new(&p.project_path).canonicalize().ok());
        imported
            .into_iter()
            .map(|ack| {
                let written = root.as_ref().and_then(|root| {
                    match crate::writer::project_file(root, &ack.dest_path) {
                        crate::writer::ProjectFile::Delete(abs) => {
                            crate::written::of_regular_file(&abs)
                        }
                        _ => None,
                    }
                });
                LandedFile {
                    ack,
                    written,
                    meta_written: None,
                }
            })
            .collect()
    }

    /// Write what landed in the project — the plugin's ack, or a Level 1 copy's files — as the
    /// durable `import_record`s of one batch (`imp-<job id>`), taking the tray's picks that are now
    /// in the project out of it in the same write (ENGINE-API §5.3–§5.4). Answers the import
    /// job's result: `{project_id, recorded, replaced, already_imported, batch_id, bridge}`.
    pub(super) fn record_landed(
        &self,
        entry: &QueueEntry,
        imported: &[LandedFile],
        origin: crate::changes::Origin,
        bridge: ImportBridge,
    ) -> Result<Value, ApiError> {
        let ids: Vec<i64> = imported.iter().map(|a| a.ack.asset_id).collect();
        let rows = self.with_reader(|cat| cat.asset_summaries(&ids).map_err(core_err))?;
        let specs: Vec<ImportSpec> = imported
            .iter()
            .map(|landed| {
                let a = &landed.ack;
                ImportSpec {
                    asset_id: a.asset_id,
                    source_package_id: rows
                        .iter()
                        .find(|r| r.id == a.asset_id)
                        .and_then(|r| r.package_id),
                    dest_path: a.dest_path.clone(),
                    unity_guid: a.unity_guid.clone(),
                    with_deps: entry.with_deps,
                    written: landed.written.clone(),
                    meta_written: landed.meta_written.clone(),
                }
            })
            .collect();
        let batch_id = format!("imp-{}", entry.job_id);
        let requested = specs.len();
        // Only what this ack reports takes over a record: a replace the editor did not do keeps
        // the old record, and with it the old batch's undo.
        let replace: Vec<i64> = ids
            .iter()
            .copied()
            .filter(|id| entry.rerecord.contains(id))
            .collect();
        let replaced = replace.len();
        let recorded = self
            .writer()
            .run_as(
                Op::RecordImports {
                    project_id: entry.project_id,
                    specs,
                    batch_id: batch_id.clone(),
                    replace,
                    // A pick is through once it is in the project: acked now, or already there
                    // and left alone. One queued but not acked stays staged.
                    unstage: entry
                        .unstage
                        .iter()
                        .copied()
                        .filter(|id| ids.contains(id) || entry.kept.contains(id))
                        .collect(),
                },
                origin,
            )
            .map_err(|e| super::write_err(e, ("job_failed", "The import could not be recorded.")))?
            .changed;
        Ok(json!({
            "project_id": entry.project_id,
            "recorded": recorded,
            "replaced": replaced,
            "already_imported": requested.saturating_sub(recorded),
            "batch_id": batch_id,
            "bridge": bridge.as_str(),
        }))
    }
}
