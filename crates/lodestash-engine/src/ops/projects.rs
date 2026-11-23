//! Unity projects, the import queue and staging (ENGINE-API §5, §6).
//!
//! An import is a request for the **open** editor: it parks on the approval gate (for an agent),
//! is then queued for the Unity plugin, which polls it under a lease and acks what it imported —
//! and only the ack writes the durable `import_record`, with the path and GUID Unity really
//! assigned. The queue is in memory, like the job registry: a crash loses the queue, never the
//! catalog (§5 "Transient vs durable").

use std::sync::Arc;

use lodestash_core::catalog::{AssetSummaryRow, ImportSpec, PipelineAdvisory};
use lodestash_protocol::dto::{AckAsset, ImportRequest, RegisterProjectArgs};
use lodestash_protocol::{codes, ApiError, Caller};
use serde_json::{json, Value};

use super::{core_err, gate::Parked, lock, refusal};
use crate::jobs::Job;
use crate::writer::Op;
use crate::Engine;

/// How long a polled import stays invisible to further polls: long enough for a Unity import and
/// a domain reload, short enough that a crashed plugin's work is redelivered in the same session.
const IMPORT_LEASE: std::time::Duration = std::time::Duration::from_secs(60);

/// One approved import waiting for the plugin (ENGINE-API §5.3).
pub(crate) struct QueueEntry {
    request_id: String,
    job_id: String,
    project_id: i64,
    /// The resolved dependency closure — what the plugin will actually import.
    asset_ids: Vec<i64>,
    with_deps: bool,
    dest_subfolder: Option<String>,
    /// While in the future the entry is in flight and **not** handed out again: a plugin that
    /// polls twice before acking (a retry, a domain reload, a dropped response) would otherwise
    /// copy the files into `Assets/` twice — the dup-guard stops only the duplicate *record*.
    leased_until: Option<std::time::Instant>,
}

/// A pending import the plugin drains on Unity's main thread (ENGINE-API §5.3).
pub struct ImportQueuePayload {
    pub request_id: String,
    pub job_id: String,
    pub dest_subfolder: Option<String>,
    pub assets: Vec<AssetSummaryRow>,
}

/// What an import request decided (ENGINE-API §5.2, §5.4).
pub enum ImportKickoff {
    /// A job — parked on the gate for an agent, already queued for the person.
    Started {
        job: Arc<Job>,
        pipeline_mismatch: Vec<PipelineAdvisory>,
    },
    /// Every asset is already in the project (the dup-guard): nothing to do.
    AllAlreadyImported {
        imported_existing: Vec<i64>,
        pipeline_mismatch: Vec<PipelineAdvisory>,
    },
}

impl ImportKickoff {
    /// The response body, one builder for every caller. The advisory key is **omitted when
    /// empty**, so a client that never sees it behaves as before it existed.
    pub fn to_json(&self) -> Value {
        let (mut body, advisories) = match self {
            ImportKickoff::Started {
                job,
                pipeline_mismatch,
            } => (job.to_wire(), pipeline_mismatch),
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

/// Why an import could not even be queued.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    /// Nothing to import (`400 invalid_request`).
    Empty,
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
        if req.asset_ids.is_empty() {
            return Err(ImportError::Empty);
        }
        let (project_id, already, pipeline_mismatch) = self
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
                // §5.4 dup-guard, and the pipeline advisory over what was *asked for* — a re-import
                // of an asset already there is still worth the warning.
                let already = cat
                    .already_imported(&req.asset_ids, project_id)
                    .unwrap_or_default();
                let mismatch = cat
                    .pipeline_mismatches(&req.asset_ids, project_id)
                    .unwrap_or_default();
                Ok(Some((project_id, already, mismatch)))
            })
            .map_err(ImportError::Catalog)?
            .ok_or(ImportError::NoProject)?;
        let fresh: Vec<i64> = req
            .asset_ids
            .iter()
            .copied()
            .filter(|id| !already.contains(id))
            .collect();
        if fresh.is_empty() {
            return Ok(ImportKickoff::AllAlreadyImported {
                imported_existing: already,
                pipeline_mismatch,
            });
        }
        let label = format!("Import {} asset(s) into project {project_id}", fresh.len());
        let mut stored = req;
        stored.asset_ids = fresh; // approval imports exactly what was advertised as new
        let job = self.gate(
            caller,
            "import",
            label,
            None,
            Parked::Import(stored, project_id),
        );
        Ok(ImportKickoff::Started {
            job,
            pipeline_mismatch,
        })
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

    /// `import_staged` — the staged shortlist, through the same gate and queue.
    pub(crate) fn import_the_tray(&self, caller: &Caller) -> Result<ImportKickoff, ApiError> {
        let ids = self.staged_rows()?.into_iter().map(|a| a.id).collect();
        self.import_as(
            caller,
            ImportRequest {
                project_id: None,
                asset_ids: ids,
                dest_subfolder: None,
                with_dependencies: true,
            },
        )
        .map_err(|e| e.into_api("The staging tray is empty."))
    }

    /// The approved import is **enqueued** for the plugin, not recorded: the dependency closure is
    /// resolved (the same resolver as export) and the job stays `running` until the plugin acks.
    /// With no editor connected it simply stays in flight — pending, not failed.
    pub(crate) fn enqueue_import(&self, job: Arc<Job>, req: ImportRequest, project_id: i64) {
        if !job.start() {
            return;
        }
        let ids = if req.with_dependencies {
            match self.with_reader(|cat| cat.dependency_closure(&req.asset_ids).map_err(core_err)) {
                Ok(ids) => ids,
                Err(e) => return job.fail(e.message),
            }
        } else {
            req.asset_ids.clone()
        };
        lock(&self.agents().import_queue).push(QueueEntry {
            request_id: format!("req_{}", uuid::Uuid::new_v4().simple()),
            job_id: job.id.clone(),
            project_id,
            asset_ids: ids,
            with_deps: req.with_dependencies,
            dest_subfolder: req.dest_subfolder,
            leased_until: None,
        });
    }

    /// The plugin drains this project's pending imports (ENGINE-API §5.3 `GET /v1/import-queue`).
    /// Each one handed out is leased; a poll inside the lease does not see it again.
    ///
    /// ponytail: answers at once with whatever is pending; the spec's ~25 s long-poll is an
    /// optimisation, not a correctness requirement.
    pub fn poll_import_queue(&self, project_id: i64) -> Result<Vec<ImportQueuePayload>, ApiError> {
        let pending: Vec<(String, String, Option<String>, Vec<i64>)> = {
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
                    )
                })
                .collect()
        };
        self.with_reader(|cat| {
            pending
                .into_iter()
                .map(|(request_id, job_id, dest_subfolder, ids)| {
                    Ok(ImportQueuePayload {
                        request_id,
                        job_id,
                        dest_subfolder,
                        assets: cat.asset_summaries(&ids).map_err(core_err)?,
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
        let ids: Vec<i64> = imported.iter().map(|a| a.asset_id).collect();
        let rows = self.with_reader(|cat| cat.asset_summaries(&ids).map_err(core_err))?;
        let specs: Vec<ImportSpec> = imported
            .iter()
            .map(|a| ImportSpec {
                asset_id: a.asset_id,
                source_package_id: rows
                    .iter()
                    .find(|r| r.id == a.asset_id)
                    .and_then(|r| r.package_id),
                dest_path: a.dest_path.clone(),
                unity_guid: a.unity_guid.clone(),
                with_deps: entry.with_deps,
            })
            .collect();
        let batch_id = format!("imp-{}", entry.job_id);
        let requested = specs.len();
        let job = self.jobs().get(&entry.job_id);
        let origin = job
            .as_ref()
            .map_or(crate::changes::Origin::Agent, |j| j.origin);
        let recorded = self
            .writer()
            .run_as(
                Op::RecordImports {
                    project_id: entry.project_id,
                    specs,
                    batch_id: batch_id.clone(),
                },
                origin,
            )
            .map_err(|e| super::write_err(e, ("job_failed", "The import could not be recorded.")))?
            .changed;
        if let Some(job) = job {
            job.finish(json!({
                "project_id": entry.project_id,
                "recorded": recorded,
                "already_imported": requested.saturating_sub(recorded),
                "batch_id": batch_id,
            }));
        }
        Ok(())
    }
}
