//! Approvals, the bridge, relink and retarget, and import / export history (v2 P7 API plan,
//! slice 6c) — `Ui` audience.
//!
//! **Approving is the person's alone.** The gate exists so that the person at the machine
//! confirms what something else asked for; a bearer holder that could approve would be approving
//! its own request. The router refuses a bearer caller every operation here before it runs.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, identify::job_status, job_not_found};
use crate::jobs::JobState;
use crate::writer::Op;
use crate::{Engine, Origin};

fn unprocessable(message: impl Into<String>) -> ApiError {
    ApiError::new(codes::INVALID, message)
}

/// How long `retarget_preview` waits for a candidate's manifest before answering `busy`. A
/// multi-GB `.unitypackage` is read end to end to list its entries; that is not a request
/// thread's work (v2 P8 Task 9).
pub(crate) const MANIFEST_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How many finished manifest reads are kept.
const MANIFESTS_KEPT: usize = 8;

/// One candidate archive's manifest — its entries' GUIDs, or why it could not be read — read on
/// a worker and kept by the file's path, size and mtime, so a request that timed out finds it
/// done when it asks again, and a changed file is read afresh.
#[derive(Default)]
pub(crate) struct ManifestReads {
    slots: std::sync::Mutex<Vec<(ManifestKey, std::sync::Arc<ManifestSlot>)>>,
    /// What reads a manifest instead of the archive reader — a test's.
    read: std::sync::Mutex<Option<std::sync::Arc<ManifestFn>>>,
}

/// Reads one archive's entry GUIDs.
pub(crate) type ManifestFn = dyn Fn(&std::path::Path) -> Result<Vec<String>, String> + Send + Sync;

fn read_guids(path: &std::path::Path) -> Result<Vec<String>, String> {
    lodestash_ingest::unitypackage::read_manifest(path)
        .map(|entries| entries.into_iter().map(|e| e.guid).collect())
        .map_err(|e| e.to_string())
}

type ManifestKey = (PathBuf, u64, Option<std::time::SystemTime>);

#[derive(Default)]
struct ManifestSlot {
    done: std::sync::Mutex<Option<Result<Vec<String>, String>>>,
    ready: std::sync::Condvar,
}

impl ManifestReads {
    /// The manifest of `path`, waiting at most `wait`: `None` while it is still being read.
    fn guids(
        &self,
        path: &std::path::Path,
        wait: std::time::Duration,
    ) -> Option<Result<Vec<String>, String>> {
        let meta = std::fs::metadata(path).ok();
        let key: ManifestKey = (
            path.to_path_buf(),
            meta.as_ref().map(|m| m.len()).unwrap_or(0),
            meta.and_then(|m| m.modified().ok()),
        );
        let slot = {
            let mut slots = super::lock(&self.slots);
            match slots.iter().find(|(k, _)| *k == key) {
                Some((_, slot)) => slot.clone(),
                None => {
                    let slot = std::sync::Arc::new(ManifestSlot::default());
                    let (worker, file) = (slot.clone(), key.0.clone());
                    let read = super::lock(&self.read).clone();
                    std::thread::spawn(move || {
                        let read = match read {
                            Some(read) => read(&file),
                            None => read_guids(&file),
                        };
                        *super::lock(&worker.done) = Some(read);
                        worker.ready.notify_all();
                    });
                    slots.push((key, slot.clone()));
                    // The oldest go first; one still being read finishes for nobody.
                    let over = slots.len().saturating_sub(MANIFESTS_KEPT);
                    slots.drain(..over);
                    slot
                }
            }
        };
        let done = super::lock(&slot.done);
        let (done, _) = slot
            .ready
            .wait_timeout_while(done, wait, |d| d.is_none())
            .unwrap_or_else(|p| p.into_inner());
        done.clone()
    }
}

/// The parent folder of an in-project path (`Assets/Wildlife/Beaver.fbx` → `Assets/Wildlife`).
fn dest_directory(dest_path: Option<&str>) -> String {
    let Some(p) = dest_path else {
        return String::new();
    };
    let p = p.trim_end_matches(['/', '\\']);
    match p.rfind(['/', '\\']) {
        Some(i) if i > 0 => p[..i].to_string(),
        _ => String::new(),
    }
}

impl Engine {
    /// The API adapter says which loopback port it bound (`bridge_status`).
    pub fn set_bridge_port(&self, port: u16) {
        self.agents()
            .bridge_port
            .store(u32::from(port), Ordering::Relaxed);
    }

    /// `approve_job` / `deny_job` — only a job that is waiting on the person.
    pub(crate) fn decide(&self, job_id: &str, approve: bool) -> Result<JobStatus, ApiError> {
        let job = self.jobs().get(job_id).ok_or_else(job_not_found)?;
        if job.state() != JobState::AwaitingApproval {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "this job is not waiting for approval — it is {}",
                    job.state().as_str()
                ),
            ));
        }
        if approve {
            self.approve_job(job_id);
        } else {
            self.deny_job(job_id);
        }
        job_status(&job)
    }

    /// `bridge_status`.
    pub(crate) fn bridge_status(&self) -> BridgeStatus {
        let port = u16::try_from(self.agents().bridge_port.load(Ordering::Relaxed))
            .ok()
            .filter(|p| *p != 0);
        let total = crate::config::agent_tool_names().count();
        let (enabled, bytes_released, agent_producer) = self.config_store().read(|c| {
            (
                c.mcp_enabled_tools().map_or(total, |on| on.len()),
                c.mcp_bytes_enabled,
                c.agent_producer_id.clone(),
            )
        });
        BridgeStatus {
            live: port.is_some(),
            port,
            token_set: port.is_some(),
            tools_enabled: enabled,
            tools_total: total,
            bytes_released,
            agent_producer,
        }
    }

    /// `list_agent_tools` (UI-SPEC §11.5, ALLOWED ACTIONS): every agent tool in the catalog's
    /// order, each with the switch the gate reads.
    pub(crate) fn agent_tools(&self) -> AgentTools {
        let enabled = self.config_store().read(|c| c.mcp_enabled_tools());
        let tools = lodestash_protocol::OPERATIONS
            .iter()
            .filter(|op| op.audience == lodestash_protocol::Audience::Agent)
            .map(|op| AgentTool {
                name: op.name.to_string(),
                summary: op.summary.to_string(),
                effect: match op.effect {
                    lodestash_protocol::Effect::Read => AgentToolEffect::Read,
                    lodestash_protocol::Effect::Write => AgentToolEffect::Write,
                    lodestash_protocol::Effect::Job => AgentToolEffect::Job,
                    lodestash_protocol::Effect::Gated => AgentToolEffect::Gated,
                },
                enabled: enabled.as_ref().is_none_or(|on| on.contains(op.name)),
            })
            .collect();
        AgentTools { tools }
    }

    /// `set_agent_tool`: one switch, changed inside the config store's own update, so two
    /// switches flipped at once both land. Only a name the catalog lists as an agent tool —
    /// exactly as written — is a switch; anything else is `not_found` and nothing is saved.
    pub(crate) fn switch_agent_tool(&self, args: SetAgentToolArgs) -> Result<AgentTools, ApiError> {
        let Some(name) = crate::config::agent_tool_names().find(|t| *t == args.name) else {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("no agent tool is called {:?}", args.name),
            ));
        };
        self.config_store()
            .update(|c| {
                c.mcp_disabled_tools.retain(|t| t != name);
                if !args.enabled {
                    c.mcp_disabled_tools.push(name.to_string());
                }
            })
            .map_err(|e| {
                ApiError::new(
                    codes::UNAVAILABLE,
                    format!("the tool switch was not saved: {e}"),
                )
            })?;
        Ok(self.agent_tools())
    }

    /// An absolute folder that exists, or `422`.
    fn folder(path: &str) -> Result<PathBuf, ApiError> {
        let p = PathBuf::from(path);
        if path.trim().is_empty() || !p.is_absolute() || !p.is_dir() {
            return Err(unprocessable(format!(
                "{path:?} is not an absolute path to a folder"
            )));
        }
        Ok(p)
    }

    fn known_source(&self, id: i64) -> Result<(), ApiError> {
        self.source_infos()?
            .iter()
            .any(|s| s.id == id)
            .then_some(())
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no library has id {id}")))
    }

    /// `relink_preview` — how many of the library's files the folder has, by relative path.
    pub(crate) fn relink_preview(&self, args: RelinkArgs) -> Result<MatchCount, ApiError> {
        self.known_source(args.source_id)?;
        let root = Self::folder(&args.path)?;
        let p =
            self.with_reader(|cat| cat.relink_preview(args.source_id, &root).map_err(core_err))?;
        Ok(MatchCount {
            matched: p.matched.max(0) as usize,
            total: p.total.max(0) as usize,
        })
    }

    /// `relink_source` — the library's folder moved. A rename, not a rescan: every asset keeps
    /// its identity, tags and history.
    pub(crate) fn relink_source(&self, args: RelinkArgs) -> Result<WriteAnswer, ApiError> {
        self.known_source(args.source_id)?;
        let new_root = Self::folder(&args.path)?;
        let saved = self.person(
            Op::RelinkSource {
                source_id: args.source_id,
                new_root,
            },
            (codes::CONFLICT, "The library was not relinked."),
        )?;
        // Where it is now decides whether it is available.
        let refreshed = self.refresh_sources()?;
        Ok(WriteAnswer {
            gen: refreshed.gen,
            ..saved
        })
    }

    /// An absolute path to a `.unitypackage` that exists, or `422`.
    fn archive(path: &str) -> Result<PathBuf, ApiError> {
        let p = PathBuf::from(path);
        if path.trim().is_empty() || !p.is_absolute() || !p.is_file() {
            return Err(unprocessable(format!(
                "{path:?} is not an absolute path to a file"
            )));
        }
        Ok(p)
    }

    fn known_package(&self, id: i64) -> Result<(), ApiError> {
        self.with_reader(|cat| cat.list_packages().map_err(core_err))?
            .iter()
            .any(|p| p.id == id)
            .then_some(())
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no package has id {id}")))
    }

    /// `retarget_preview` — how many of the pack's entries the candidate archive has, by GUID.
    /// A publisher's update reshuffles GUIDs legitimately, so this reports and the person decides.
    ///
    /// The archive is read on a worker, not on the request's thread: the request waits at most
    /// [`MANIFEST_WAIT`] and answers `busy` ("still reading — ask again") if the read is not
    /// done; the finished read is kept, so asking again answers at once.
    pub(crate) fn retarget_preview(&self, args: RetargetArgs) -> Result<MatchCount, ApiError> {
        self.known_package(args.package_id)?;
        let candidate = Self::archive(&args.path)?;
        let wait = *super::lock(&self.agents().manifest_wait);
        let guids = self
            .agents()
            .manifests
            .guids(&candidate, wait)
            .ok_or_else(|| {
                ApiError::new(
                    codes::BUSY,
                    format!("{} is still being read — ask again in a moment.", args.path),
                )
            })?
            .map_err(|e| {
                unprocessable(format!("{} could not be read as a package: {e}", args.path))
            })?;
        let (matched, total) = self.with_reader(|cat| {
            cat.retarget_match(args.package_id, &guids)
                .map_err(core_err)
        })?;
        Ok(MatchCount { matched, total })
    }

    #[cfg(test)]
    pub(crate) fn set_manifest_wait(&self, wait: std::time::Duration) {
        *super::lock(&self.agents().manifest_wait) = wait;
    }

    #[cfg(test)]
    pub(crate) fn set_manifest_reader(&self, read: std::sync::Arc<ManifestFn>) {
        *super::lock(&self.agents().manifests.read) = Some(read);
    }

    /// `retarget_package` — the pack's archive is somewhere else now. Only the path moves.
    pub(crate) fn retarget_package(&self, args: RetargetArgs) -> Result<WriteAnswer, ApiError> {
        self.known_package(args.package_id)?;
        Self::archive(&args.path)?;
        self.person(
            Op::RetargetPackage {
                package_id: args.package_id,
                new_path: args.path,
            },
            (codes::CONFLICT, "The package was not retargeted."),
        )
    }

    /// `recent_imports` — every project's runs, or one project's when `project_id` names it.
    pub(crate) fn import_runs(
        &self,
        limit: Option<usize>,
        project_id: Option<i64>,
    ) -> Result<ImportBatches, ApiError> {
        let limit = limit.unwrap_or(4).clamp(1, 50);
        let rows = self.with_reader(|cat| {
            cat.recent_import_batches(limit, project_id)
                .map_err(core_err)
        })?;
        Ok(ImportBatches {
            batches: rows
                .into_iter()
                .map(|b| ImportBatch {
                    dest: dest_directory(b.sample_dest.as_deref()),
                    batch_id: b.batch_id,
                    project_id: b.project_id,
                    project_name: b.project_name,
                    file_count: b.file_count,
                    imported_at: b.imported_at,
                })
                .collect(),
        })
    }

    /// `recent_exports`.
    pub(crate) fn recent_exports(&self, limit: Option<usize>) -> Result<ExportBatches, ApiError> {
        let limit = limit.unwrap_or(4).clamp(1, 50);
        let rows = self.with_reader(|cat| cat.recent_export_batches(limit).map_err(core_err))?;
        Ok(ExportBatches {
            batches: rows
                .into_iter()
                .map(|b| ExportBatch {
                    batch_id: b.batch_id,
                    dest_path: b.dest_path,
                    files: b.files,
                    exported_at: b.exported_at,
                })
                .collect(),
        })
    }

    /// `undo_import` / `undo_export` — delete the files that run copied, and forget it. The
    /// writer fences each to the names and the folder the run recorded; originals are never in
    /// scope.
    pub(crate) fn undo_batch(
        &self,
        batch_id: String,
        import: bool,
    ) -> Result<UndoneBatch, ApiError> {
        if batch_id.trim().is_empty() {
            return Err(unprocessable("batch_id must not be empty"));
        }
        let known = self.with_reader(|cat| {
            Ok(if import {
                cat.recent_import_batches(usize::MAX >> 1, None)
                    .map_err(core_err)?
                    .iter()
                    .any(|b| b.batch_id == batch_id)
            } else {
                cat.recent_export_batches(usize::MAX >> 1)
                    .map_err(core_err)?
                    .iter()
                    .any(|b| b.batch_id == batch_id)
            })
        })?;
        if !known {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("no such run {batch_id:?}"),
            ));
        }
        let op = if import {
            Op::UndoImportBatch { batch_id }
        } else {
            Op::UndoExportBatch { batch_id }
        };
        let r = self
            .writer()
            .run_as(op, Origin::User)
            .map_err(|e| super::write_err(e, (codes::CONFLICT, "The run was not undone.")))?;
        Ok(UndoneBatch {
            op_id: None,
            changed: r.changed,
            gen: self.catalog_generation(),
            refused: r.refused,
            failed: r.failed,
        })
    }
}
