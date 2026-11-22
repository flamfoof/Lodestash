//! The metrics stage: technical facets, perceptual hashes, and a model's vector preview while
//! its mesh is parsed anyway (DATA-MODEL §14).
use std::path::Path;
use std::time::Instant;

use lodestash_core::catalog::{AssetFacts, AssetMetrics, Catalog, StageKey, VisualEmbedJob};

use super::audio::measure_audio;
use super::fault::{note, StageFault};
use super::plan::{past, Scope};
use super::preview::store_vector_preview;
use super::resolve::resolve_job_path;

/// Measure one file: every facet one look at it gives (DATA-MODEL §14). `Err` when the file
/// could not be read as what it is — which is not the same as a file with nothing to measure (a
/// font, a material, a clip whose length is not in its header): that is `Ok` with the facet
/// unknown.
fn measure(
    path: &Path,
    media_code: &str,
    cache_dir: Option<&Path>,
) -> Result<(AssetMetrics, AssetFacts), StageFault> {
    if media_code == "audio" {
        // The decoder that reads the clip's length reads its rate and channels with it.
        return measure_audio(path)
            .map(|a| {
                (
                    AssetMetrics {
                        duration_ms: a.duration_ms,
                        ..Default::default()
                    },
                    AssetFacts {
                        sample_rate_hz: Some(a.sample_rate_hz),
                        channels: Some(a.channels),
                        ..Default::default()
                    },
                )
            })
            .map_err(|e| StageFault::unreadable(format!("the clip could not be opened: {e}")));
    }
    // Passing cache_dir warms the parse-once mesh cache (TECH-STACK §7): a 3D asset's FBX parses
    // here on scan, so its browse-time thumbnail skips it.
    lodestash_ingest::metrics::try_measure(path, media_code, cache_dir)
        .map_err(StageFault::unreadable)
}

/// Extract technical facets (tri counts, dimensions, duration — since M35 materials, sample rate,
/// channels, pixel format, and since M39 bones and colour space) for the rows `record_crawl` marked `metrics_dirty`
/// (DATA-MODEL §14), within `scope`. Facets are plain measurements and do not depend on the AI
/// stack being installed.
///
/// A file that cannot be reached or read is **recorded as failed** and nothing about it is
/// written: the facets and the perceptual hash it had stay, its flag stays raised, and it leaves
/// this queue (ADR-0028). It used to store empty facets, clear its hash and count as measured —
/// which is what an unplugged drive did to a library (review B6).
///
/// With `remeasure`, and time left once that queue is empty, it also catches up on assets that
/// were measured before this build's facets existed
/// ([`Catalog::assets_needing_remeasure_within`]). Only the idle lane asks for that: it is
/// catching up after an upgrade, not work anyone is waiting on.
///
/// `deadline` is tested before every file: one unit is a full parse of a model, and this runs in
/// the idle lane's slice of the writer.
pub fn drain_metrics(
    cat: &mut Catalog,
    scope: &Scope,
    workspace_dir: Option<&std::path::Path>,
    cache_dir: Option<&std::path::Path>,
    proxy: lodestash_ingest::decimate::Budget,
    deadline: Option<Instant>,
    remeasure: bool,
) {
    const BATCH: usize = 64;
    let mut total = 0usize;
    let mut drained = false;
    'queue: loop {
        let jobs = match cat.assets_needing_metrics_within(BATCH, scope) {
            Ok(j) => j,
            Err(e) => {
                tracing::warn!(%e, "metrics queue query failed; retries next scan");
                break;
            }
        };
        if jobs.is_empty() {
            drained = true;
            break;
        }
        let n = jobs.len();
        for job in jobs {
            if past(deadline) {
                tracing::debug!(measured = total, "metrics pass hit its time budget");
                break 'queue;
            }
            match measure_job(cat, &job, workspace_dir, cache_dir, proxy) {
                Ok(true) => total += 1,
                Ok(false) => return, // the catalog refused a write; it logged
                Err(fault) => note(cat, job.asset_id, StageKey::Metrics, &fault),
            }
        }
        if n < BATCH {
            drained = true;
            break;
        }
    }
    if total > 0 {
        tracing::info!(measured = total, "technical facets extracted");
    }
    if remeasure && drained {
        drain_remeasure(cat, scope, workspace_dir, cache_dir, deadline);
    }
}

/// Measure one queued asset and store what was found. `Ok(false)`: the catalog refused the write.
fn measure_job(
    cat: &Catalog,
    job: &VisualEmbedJob,
    workspace_dir: Option<&Path>,
    cache_dir: Option<&Path>,
    proxy: lodestash_ingest::decimate::Budget,
) -> Result<bool, StageFault> {
    // In-pack payloads pull to a scratch file; keep the guard alive while `path` is read.
    let (path, guard) = resolve_job_path(job, workspace_dir)?;
    let (metrics, facts) = measure(&path, &job.media_code, cache_dir)?;
    if let Err(e) = cat.set_measured(job.asset_id, metrics, &facts) {
        tracing::warn!(%e, "set_metrics failed; stopping metrics drain");
        return Ok(false);
    }
    // Perceptual hash (dHash, DATA-MODEL §5) for near-duplicate review: only raster media get
    // one, and it rides the same decode the metrics just did. In-pack scratch pulls are fine —
    // the hash is content-derived, not path-derived.
    if matches!(job.media_code.as_str(), "image" | "texture" | "sprite") {
        let ph = lodestash_ingest::metrics::perceptual_hash(&path);
        if let Err(e) = cat.set_perceptual_hash(job.asset_id, ph) {
            tracing::warn!(%e, "perceptual hash failed; retries next scan");
        }
    }
    // The mesh is parsed and cached right here, so this is the one place that can produce the
    // vector preview without a second parse — and it is already the writer thread, so the write
    // respects the single-writer rule (ARCHITECTURE §5).
    // An in-pack payload resolves to a *scratch* file with a random stem, so it has no stable
    // identity to key a preview on — see `store_vector_preview`.
    if let (Some(dir), None) = (cache_dir, &guard) {
        if let Err(fault) =
            store_vector_preview(cat, job.asset_id, &path, &job.media_code, dir, proxy)
        {
            // The preview stage would only find the same thing: say so once, here.
            note(cat, job.asset_id, StageKey::Preview, &fault);
        }
    }
    Ok(true)
}

/// Catch up on assets measured before this build's facets existed (M35, M39): measure each again —
/// the facets only, its hash and preview are as they were — in whatever is left of `deadline`.
/// The queue lists only files on this machine, so nothing is pulled out of an archive for it.
fn drain_remeasure(
    cat: &mut Catalog,
    scope: &Scope,
    workspace_dir: Option<&Path>,
    cache_dir: Option<&Path>,
    deadline: Option<Instant>,
) {
    const BATCH: usize = 32;
    let mut total = 0usize;
    'queue: loop {
        let jobs = match cat.assets_needing_remeasure_within(BATCH, scope) {
            Ok(j) => j,
            Err(e) => {
                tracing::warn!(%e, "re-measure queue query failed; retries next pass");
                break;
            }
        };
        let n = jobs.len();
        for job in jobs {
            if past(deadline) {
                break 'queue;
            }
            let measured = resolve_job_path(&job, workspace_dir)
                .and_then(|(path, _guard)| measure(&path, &job.media_code, cache_dir));
            match measured {
                Ok((metrics, facts)) => {
                    if let Err(e) = cat.set_measured(job.asset_id, metrics, &facts) {
                        tracing::warn!(%e, "re-measure store failed; stopping");
                        break 'queue;
                    }
                    total += 1;
                }
                // Recorded, so it leaves this queue; what it had measured stays.
                Err(fault) => note(cat, job.asset_id, StageKey::Metrics, &fault),
            }
        }
        if n < BATCH {
            break;
        }
    }
    if total > 0 {
        tracing::info!(
            remeasured = total,
            "facets re-measured for assets indexed earlier"
        );
    }
}
