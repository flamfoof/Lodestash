//! `export_asset` (ENGINE-API §2): copy chosen assets to a **sandboxed** folder, no editor
//! involved. Reads the catalog and writes files — it never touches the originals, and the catalog
//! only gains the export history (through the writer).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lodestash_core::catalog::AssetSummaryRow;
use lodestash_protocol::dto::ExportArgs;
use lodestash_protocol::{codes, ApiError, Caller};

use super::{core_err, discovery::source_path, gate::Parked, refusal};
use crate::jobs::{Job, JobState};
use crate::sandbox::{check_dest_against, SandboxError};
use crate::writer::Op;
use crate::Engine;

/// What an export actually did (UI-SPEC §16.2, ENGINE-API §2). The two skip counts are kept apart
/// because they have different fixes: an **in-pack** asset needs its pack extracted, an
/// **unreachable** one needs its drive plugged back in.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct ExportReport {
    /// Files written into the destination.
    pub written: u64,
    /// Picks whose bytes are still inside a `.unitypackage` (an export never unpacks one).
    pub in_pack: usize,
    /// Picks whose file the catalog knows about but the disk does not.
    pub unreachable: usize,
    /// Extra files the dependency closure pulled in.
    pub dependencies_added: usize,
    pub dest_path: String,
}

impl ExportReport {
    /// The job payload ENGINE-API §2 clients read. `missing` is kept beside the split halves for
    /// clients written before the split.
    pub fn to_json(&self, requested_dependencies: bool) -> serde_json::Value {
        serde_json::json!({
            "written": self.written,
            "missing": self.in_pack + self.unreachable,
            "in_pack": self.in_pack,
            "unreachable": self.unreachable,
            "dest_path": self.dest_path,
            "dependencies_included": requested_dependencies,
            "requested_dependencies": requested_dependencies,
            "dependencies_added": self.dependencies_added,
        })
    }
}

/// A sandbox refusal as ENGINE-API §2 codes it: `503 unavailable` when the roots could not be
/// read (the path was never judged), the sandbox's own code otherwise.
fn sandbox_err(e: SandboxError) -> ApiError {
    match e {
        SandboxError::RootsUnknown => refusal(
            codes::UNAVAILABLE,
            e.message(),
            "Retry once the library is readable.",
        ),
        other => refusal(other.code(), other.message(), ""),
    }
}

/// Copy `files` into `dest`, one unit of progress each, stopping (leaving what it wrote) when the
/// job is cancelled. Returns the names **actually written**, each with what was written (M44) —
/// the export history records what an undo would have to remove, and only while it is unchanged
/// (ADR-0046); a cancelled run wrote fewer than it was asked for.
pub(crate) fn copy_files(
    files: &[(PathBuf, String)],
    dest: &Path,
    job: &Job,
) -> std::io::Result<Vec<(String, Option<crate::written::Fingerprint>)>> {
    std::fs::create_dir_all(dest)?;
    job.set_total(files.len() as u64);
    let mut written = Vec::with_capacity(files.len());
    for (src, name) in files {
        if job.is_cancelled() {
            break;
        }
        // ponytail: name collisions overwrite; add a suffix if two same-named picks become common.
        let to = dest.join(name);
        std::fs::copy(src, &to)?;
        // Read back from where it landed: what is on disk is what undo will judge. A copy that
        // cannot be read back is recorded without one, and undo then keeps it.
        written.push((name.clone(), crate::written::of_regular_file(&to)));
        job.advance();
    }
    Ok(written)
}

/// The exported copy's name: the asset's, with the primary file's extension when it lacks one.
pub(super) fn file_name_for(r: &AssetSummaryRow) -> String {
    match &r.format {
        Some(ext) if !r.name.to_lowercase().ends_with(&format!(".{ext}")) => {
            format!("{}.{ext}", r.name)
        }
        _ => r.name.clone(),
    }
}

impl Engine {
    /// Check the destination against the sandbox **now** — a bad path is an error, not a job that
    /// fails later — refusing when the library roots cannot be read. Judged where it **resolves**
    /// too (V2-S1): an export overwrites a same-named file, so a folder reached through a link
    /// into a library root, or inside the Unity Asset Store cache, is refused like one spelt there
    /// — the refusal naming which of the two it is.
    fn checked_dest(&self, dest: &str) -> Result<PathBuf, ApiError> {
        let roots = self.with_reader(|cat| Ok(cat.source_roots()))?;
        let known = roots.as_ref().ok().cloned().unwrap_or_default();
        let path = check_dest_against(dest, roots).map_err(sandbox_err)?;
        let real = crate::sandbox::resolved(&path);
        if crate::sandbox::inside_any(&real, &crate::sandbox::originals(known, &[])) {
            return Err(sandbox_err(SandboxError::InsideLibrary));
        }
        if crate::sandbox::inside_any(&real, &self.unity_cache_roots()) {
            return Err(sandbox_err(SandboxError::InsideAssetStoreCache));
        }
        Ok(path)
    }

    /// `export_asset`: an agent's export parks on the approval gate; the person's runs.
    pub(crate) fn request_export(
        &self,
        caller: &Caller,
        req: ExportArgs,
    ) -> Result<Arc<Job>, ApiError> {
        if req.asset_ids.is_empty() {
            return Err(refusal(
                "invalid_request",
                "asset_ids must not be empty.",
                "",
            ));
        }
        let dest = self.checked_dest(&req.dest_path)?;
        let label = format!(
            "Export {} asset(s) to {}",
            req.asset_ids.len(),
            dest.display()
        );
        Ok(self.gate(caller, "export", label, None, Parked::Export(req, dest)))
    }

    pub(crate) fn run_export(&self, job: Arc<Job>, req: ExportArgs, dest: PathBuf) {
        if !job.start() {
            return;
        }
        let report = match self.copy_export(&req, &dest, &job) {
            Ok(r) => r,
            Err(e) => return job.fail(e),
        };
        if job.is_cancelled() {
            job.set_state(JobState::Cancelled);
            tracing::info!(%job.id, written = report.written, "export cancelled part-way");
            return;
        }
        job.finish(report.to_json(req.with_dependencies));
    }

    /// The export itself: resolve the closure, resolve the files, copy them. One body for the
    /// gated path and [`Self::export_now`], so what an export copies cannot drift between them.
    fn copy_export(
        &self,
        req: &ExportArgs,
        dest: &Path,
        job: &Job,
    ) -> Result<ExportReport, String> {
        let (ids, rows) = self
            .with_reader(|cat| {
                // With dependencies: the transitive closure over resolved edges (a material
                // drags its textures).
                let ids = if req.with_dependencies {
                    cat.dependency_closure(&req.asset_ids).map_err(core_err)?
                } else {
                    req.asset_ids.clone()
                };
                let rows = cat.asset_summaries(&ids).map_err(core_err)?;
                Ok((ids, rows))
            })
            .map_err(|e| e.message)?;
        let workspace = self.config().workspace_dir.clone();
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        let mut owner: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
        let (mut in_pack, mut unreachable) = (0usize, 0usize);
        for r in &rows {
            if let Some(p) = source_path(&workspace, r) {
                if p.exists() {
                    let name = file_name_for(r);
                    owner.insert(name.clone(), r.id);
                    files.push((p, name));
                    continue;
                }
            }
            // `disk_path` is synthesised for an in-pack row too, so the path existing is not what
            // tells the two apart: a package row not yet extracted is in-pack.
            if r.package_id.is_some() && r.workspace_rel.is_none() {
                in_pack += 1;
            } else {
                unreachable += 1;
            }
        }
        // Ids the catalog could not describe at all count too, or the numbers would not add up.
        unreachable += ids.len().saturating_sub(rows.len());

        let names = copy_files(&files, dest, job).map_err(|e| e.to_string())?;

        // Export history (FEATURES §7.6), from what was **written**, for the agent plane too. A
        // failure to record is not a failure to export: the files exist either way.
        if !names.is_empty() {
            let files: Vec<(Option<i64>, String, Option<crate::written::Fingerprint>)> = names
                .iter()
                .map(|(n, fp)| (owner.get(n).copied(), n.clone(), fp.clone()))
                .collect();
            let recorded = self.writer().run_as(
                Op::RecordExports {
                    batch_id: job.id.clone(),
                    dest_path: dest.display().to_string(),
                    files,
                },
                job.origin,
            );
            if let Err(e) = recorded {
                tracing::warn!(%e, "export history not recorded; the files were still written");
            }
        }

        Ok(ExportReport {
            written: names.len() as u64,
            in_pack,
            unreachable,
            dependencies_added: ids.len().saturating_sub(req.asset_ids.len()),
            dest_path: dest.display().to_string(),
        })
    }

    /// Export **now**, without the approval gate (UI-SPEC §16.2): the person picked the
    /// destination in a native folder dialog, which is the approval. The **sandbox still applies
    /// in full** — it protects the non-destructive invariant, not the agent boundary.
    ///
    /// Synchronous: the caller reports what happened, and it cannot do that from a thread it never
    /// waited for.
    pub fn export_now(&self, req: ExportArgs) -> Result<ExportReport, String> {
        let dest = self.checked_dest(&req.dest_path).map_err(|e| e.message)?;
        let label = format!(
            "Export {} asset(s) to {}",
            req.asset_ids.len(),
            dest.display()
        );
        let job = self.jobs().create(
            "export",
            label,
            crate::changes::Origin::User,
            JobState::Running,
            true,
        );
        match self.copy_export(&req, &dest, &job) {
            Ok(report) => {
                job.finish(report.to_json(req.with_dependencies));
                Ok(report)
            }
            Err(e) => {
                job.fail(e.clone());
                Err(e)
            }
        }
    }
}
