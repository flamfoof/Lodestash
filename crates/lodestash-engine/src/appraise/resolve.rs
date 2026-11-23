//! Where a queued job's bytes are (DATA-MODEL §7): a file on disk, a file extracted to the
//! workspace, or one payload pulled out of its `.unitypackage` — or **why they cannot be had**
//! ([`StageFault`], ADR-0028). These used to answer `None`, and every caller turned that into a
//! finished result.

use std::path::{Path, PathBuf};

use lodestash_core::catalog::VisualEmbedJob;

use super::fault::{check_file, StageFault};

/// Largest in-pack payload we will pull into memory. `read_payload_at` buffers the whole thing —
/// its own doc says the caller decides whether a payload is small enough — and nothing checked, so
/// a single multi-GB asset inside a `.unitypackage` allocated multi-GB in the identify drain.
///
/// Above the cap the asset simply isn't identified from inside the archive; extracting the pack
/// once materializes it on disk and every drain then reads it normally. That is the same trade the
/// in-pack *thumbnail* cap already makes, and gzip has no random access to make streaming cheaper
/// (HANDOFF §3).
pub(super) const IN_PACK_PULL_MAX_BYTES: i64 = 256 * 1024 * 1024;

pub(super) fn in_pack_pull_ok(size_bytes: i64, pack: &str) -> bool {
    if size_bytes > IN_PACK_PULL_MAX_BYTES {
        tracing::warn!(
            size_bytes,
            cap = IN_PACK_PULL_MAX_BYTES,
            pack,
            "in-pack payload too large to pull into memory; extract the pack to identify it"
        );
        return false;
    }
    true
}

/// One payload out of its archive, into memory.
fn pull(pack: &str, offset: i64, size: i64) -> Result<Vec<u8>, StageFault> {
    if !in_pack_pull_ok(size, pack) {
        return Err(StageFault::unreadable(format!(
            "too large to read from inside its package ({} MB) — extract the package",
            size / (1024 * 1024)
        )));
    }
    let archive = Path::new(pack);
    if !archive.is_file() {
        return Err(StageFault::unreachable(format!(
            "its package {} is not there",
            archive.display()
        )));
    }
    #[cfg(test)]
    pulls::record(pack);
    lodestash_ingest::unitypackage::read_payload_at(archive, offset as u64, size as u64)
        .map_err(|e| StageFault::unreadable(format!("could not be read out of its package: {e}")))
}

/// The file a job names on this machine — in its library folder, or extracted to the workspace.
/// `None`: its bytes are only inside a package.
fn local(job: &VisualEmbedJob, workspace_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = &job.disk_path {
        return Some(PathBuf::from(p));
    }
    Some(workspace_dir?.join(job.workspace_rel.as_ref()?))
}

/// What to say of a job with no file and no package locator.
fn nowhere(job: &VisualEmbedJob) -> StageFault {
    if job.workspace_rel.is_some() {
        StageFault::failed("it was extracted, and this engine has no workspace to find it in")
    } else {
        StageFault::failed("the catalog records no place its bytes can be read from")
    }
}

/// Decode a visual drain job's image from whichever of the three §7 byte-sources applies:
/// an on-disk file, a package-extracted workspace file, or — for an **in-pack** asset — one
/// payload pulled into memory and decoded from bytes (DATA-MODEL §7 / M14). The in-pack path
/// never writes to disk: identify surgically reads a single payload, one asset at a time.
pub fn resolve_job_image(
    job: &VisualEmbedJob,
    workspace_dir: Option<&Path>,
) -> Result<image::DynamicImage, StageFault> {
    let undecodable = |e: std::io::Error| StageFault::unreadable(format!("not a picture: {e}"));
    if let Some(path) = local(job, workspace_dir) {
        check_file(job, &path)?;
        return lodestash_ingest::raster::decode(&path).map_err(undecodable);
    }
    if let (Some(pack), Some(off), Some(sz)) = (&job.pack_path, job.pack_offset, job.pack_size) {
        let bytes = pull(pack, off, sz)?;
        return lodestash_ingest::raster::decode_bytes(&bytes, job.ext.as_deref())
            .map_err(undecodable);
    }
    Err(nowhere(job))
}

/// Where a job's file is on this machine — on disk, or extracted to the workspace — and `None`
/// for an asset whose bytes are still inside its package. Never reads anything: for a stage that
/// needs a file with a path of its own and has no use for a scratch copy.
pub fn local_job_path(job: &VisualEmbedJob, workspace_dir: Option<&Path>) -> Option<PathBuf> {
    local(job, workspace_dir)
}

/// Resolve a drain job to a readable on-disk path from whichever §7 byte-source applies. On-disk and
/// workspace-extracted files resolve to their real path with no guard — **checked to be there** —
/// and an **in-pack** asset has its one payload surgically pulled to an OS-temp scratch file
/// (DATA-MODEL §7 / M14), returned with a `TempPath` guard that deletes it on drop — so the
/// path-based metrics/audio/tag extractors can identify an in-pack asset without a workspace
/// extraction. Serial + manual by design (INGESTION §2), so the pull-per-file cost is fine. Keep
/// the returned guard alive for as long as the path is used.
pub fn resolve_job_path(
    job: &VisualEmbedJob,
    workspace_dir: Option<&Path>,
) -> Result<(PathBuf, Option<tempfile::TempPath>), StageFault> {
    if let Some(path) = local(job, workspace_dir) {
        check_file(job, &path)?;
        return Ok((path, None));
    }
    if let (Some(pack), Some(off), Some(sz)) = (&job.pack_path, job.pack_offset, job.pack_size) {
        let bytes = pull(pack, off, sz)?;
        // Keep the extension so the path-based decoders dispatch on it exactly as for a real file.
        let suffix = job
            .ext
            .as_deref()
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let scratch = |e: std::io::Error| StageFault::failed(format!("no scratch file: {e}"));
        let mut tmp = tempfile::Builder::new()
            .suffix(&suffix)
            .tempfile()
            .map_err(scratch)?;
        std::io::Write::write_all(&mut tmp, &bytes).map_err(scratch)?;
        let temp_path = tmp.into_temp_path();
        let pathbuf = temp_path.to_path_buf();
        return Ok((pathbuf, Some(temp_path)));
    }
    Err(nowhere(job))
}

/// How many times each archive has had a payload pulled out of it, so a test can tell a pull
/// from none. Keyed by archive path: every test has its own, so tests do not see each other's.
#[cfg(test)]
pub(crate) mod pulls {
    use std::collections::HashMap;
    use std::sync::Mutex;

    static PULLS: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);

    pub(super) fn record(pack: &str) {
        let mut pulls = PULLS.lock().unwrap_or_else(|p| p.into_inner());
        *pulls
            .get_or_insert_with(HashMap::new)
            .entry(pack.to_string())
            .or_default() += 1;
    }

    pub(crate) fn count(pack: &std::path::Path) -> usize {
        let pulls = PULLS.lock().unwrap_or_else(|p| p.into_inner());
        pulls
            .as_ref()
            .and_then(|m| m.get(pack.to_string_lossy().as_ref()).copied())
            .unwrap_or(0)
    }
}
