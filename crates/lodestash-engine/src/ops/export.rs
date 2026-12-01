//! `export_asset` (ENGINE-API §2): copy chosen assets to a **sandboxed** folder, no editor
//! involved. Reads the catalog and writes files — it never touches the originals, and the catalog
//! only gains the export history (through the writer).
//!
//! **It never replaces anything in the folder either** (card R22, [ADR-0046]): a name already taken
//! — by a file, a folder or a link, or by another pick of the same export — gives the copy the next
//! free one (`Rock.png`, `Rock 1.png`, …), as a Level 1 import does (`file_copy::free_name`), and
//! each copy is written through a temp file and moved into place by a link that refuses an existing
//! name (`file_copy::write_atomically`). The name actually used, and what was written there, is what
//! the export history records — so undo removes that file and nothing else.
//!
//! [ADR-0046]: ../../../../docs/decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lodestash_core::catalog::AssetSummaryRow;
use lodestash_protocol::dto::ExportArgs;
use lodestash_protocol::{codes, ApiError, Caller};

use super::file_copy::{free_name, safe_name, write_atomically};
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
    /// Of those, files written under another name because theirs was taken (R22).
    pub renamed: usize,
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
            "renamed": self.renamed,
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

/// One file an export wrote: which pick (an index into what [`copy_files`] was given), the name it
/// was written under, whether that is not the name it asked for, and what was written (M44).
#[derive(Debug)]
pub(crate) struct ExportedFile {
    pub pick: usize,
    pub name: String,
    pub renamed: bool,
    pub written: crate::written::Fingerprint,
}

/// What [`copy_files`] did: the files written, in order, and — when a write failed — why it
/// stopped there. What was written before a failure is still to be recorded.
#[derive(Debug, Default)]
pub(crate) struct Copied {
    pub files: Vec<ExportedFile>,
    pub error: Option<String>,
}

/// Copy `files` (each a source and the name it asks for) into `dest`, one unit of progress each,
/// stopping (leaving what it wrote) when the job is cancelled. **Nothing in `dest` is replaced**
/// (R22): each name is made safe (`safe_name`), then the first free one is taken (`free_name`:
/// `Rock.png`, `Rock 1.png`, …, free of any file, folder, link or `.meta` of that name and of this
/// run's names, without case), and the copy is written through a temp file and linked into place
/// (`write_atomically`), which refuses a name taken in the meantime — then the next free name is
/// tried. Returns the files **actually written** under the names actually used, each with what was
/// written: the export history records exactly those, so undo removes only them, and only while
/// they are unchanged (ADR-0046).
pub(crate) fn copy_files(files: &[(PathBuf, String)], dest: &Path, job: &Job) -> Copied {
    let mut copied = Copied::default();
    if let Err(e) = std::fs::create_dir_all(dest) {
        copied.error = Some(format!("{} could not be made ({e})", dest.display()));
        return copied;
    }
    job.set_total(files.len() as u64);
    let mut taken: HashSet<String> = HashSet::new();
    for (pick, (src, asked)) in files.iter().enumerate() {
        if job.is_cancelled() {
            break;
        }
        let wanted = safe_name(asked);
        match write_free(src, dest, &wanted, &mut taken) {
            Ok((name, written)) => copied.files.push(ExportedFile {
                pick,
                renamed: name != wanted,
                name,
                written,
            }),
            Err(e) => {
                copied.error = Some(format!(
                    "{wanted} could not be written to {} ({e}); {} file(s) written before it are recorded",
                    dest.display(),
                    copied.files.len()
                ));
                break;
            }
        }
        job.advance();
    }
    copied
}

/// Write `src` into `dir` under the first free name for `wanted`, and answer that name and what was
/// written. A name taken between the look and the write (`write_atomically`'s link refuses it) is
/// left and the next free one tried; `free_name` remembers each name it gave, so this ends.
fn write_free(
    src: &Path,
    dir: &Path,
    wanted: &str,
    taken: &mut HashSet<String>,
) -> io::Result<(String, crate::written::Fingerprint)> {
    loop {
        let Some(name) = free_name(dir, wanted, taken) else {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "no free name for it in the folder",
            ));
        };
        let mut from = std::fs::File::open(src)?;
        match write_atomically(&mut from, &dir.join(&name), None) {
            Ok(Some(written)) => return Ok((name, written)),
            // Only an overwrite answers `None`, and an export never asks for one.
            Ok(None) => return Err(io::Error::other("the copy was not written")),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                tracing::info!(%name, "export: the name was taken while the copy was written; trying the next");
            }
            Err(e) => return Err(e),
        }
    }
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
    /// too (V2-S1): an export writes new files into the folder, so a folder reached through a link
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
        // Each pick's asset, beside `files`: two picks can ask for one name (R22).
        let mut owner: Vec<i64> = Vec::new();
        let (mut in_pack, mut unreachable) = (0usize, 0usize);
        for r in &rows {
            if let Some(p) = source_path(&workspace, r) {
                if p.exists() {
                    owner.push(r.id);
                    files.push((p, file_name_for(r)));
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

        let copied = copy_files(&files, dest, job);

        // Export history (FEATURES §7.6), from what was **written** — the names actually used —
        // for the agent plane too, and before a failure is reported, so what was written before it
        // can still be undone. A failure to record is not a failure to export: the files exist
        // either way.
        if !copied.files.is_empty() {
            let files: Vec<(Option<i64>, String, Option<crate::written::Fingerprint>)> = copied
                .files
                .iter()
                .map(|f| {
                    (
                        owner.get(f.pick).copied(),
                        f.name.clone(),
                        Some(f.written.clone()),
                    )
                })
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

        if let Some(why) = copied.error {
            return Err(why);
        }
        Ok(ExportReport {
            written: copied.files.len() as u64,
            renamed: copied.files.iter().filter(|f| f.renamed).count(),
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
