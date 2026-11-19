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

fn read_err(e: crate::engine::ReadError) -> ApiError {
    ApiError::new(codes::UNAVAILABLE, e.to_string())
}

fn unprocessable(message: impl Into<String>) -> ApiError {
    ApiError::new(codes::INVALID, message)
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
        self.read()
            .map_err(read_err)?
            .status()
            .sources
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
    pub(crate) fn retarget_preview(&self, args: RetargetArgs) -> Result<MatchCount, ApiError> {
        self.known_package(args.package_id)?;
        let candidate = Self::archive(&args.path)?;
        let guids: Vec<String> = lodestash_ingest::unitypackage::read_manifest(&candidate)
            .map_err(|e| {
                unprocessable(format!("{} could not be read as a package: {e}", args.path))
            })?
            .into_iter()
            .map(|e| e.guid)
            .collect();
        let (matched, total) = self.with_reader(|cat| {
            cat.retarget_match(args.package_id, &guids)
                .map_err(core_err)
        })?;
        Ok(MatchCount { matched, total })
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

    /// `recent_imports`.
    pub(crate) fn recent_imports(&self, limit: Option<usize>) -> Result<ImportBatches, ApiError> {
        let limit = limit.unwrap_or(4).clamp(1, 50);
        let rows = self.with_reader(|cat| cat.recent_import_batches(limit).map_err(core_err))?;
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
                cat.recent_import_batches(usize::MAX >> 1)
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
