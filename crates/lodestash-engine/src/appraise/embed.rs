//! The visual embedding stage: read a slice of the queue, encode it (decode for 2D, multiview
//! render for 3D, a shader ball for a material), store the vectors. Three phases, so the encode
//! can run off the writer (ADR-0013).
use std::time::Instant;

use lodestash_core::catalog::{Catalog, StageKey};

use super::fault::{note, StageFault};
use super::plan::{past, PassCtl, Scope};
use super::resolve::{resolve_job_image, resolve_job_path};

/// Encode one 3D model by rendering it from a few orbit views and mean-pooling the per-view
/// SigLIP embeddings (IDENTIFICATION-AND-SEARCH §3 Tier 1, "SigLIP 2 image / 3D-multiview").
/// A fault when the mesh can't be loaded or carries no geometry.
pub fn embed_model_multiview(
    path: &std::path::Path,
    emb: &(dyn lodestash_ai::embedder::Embedder + Send + Sync),
    cache_dir: Option<&std::path::Path>,
) -> Result<Vec<f32>, StageFault> {
    // Untextured multiview, so it shares the parse-once mesh cache with thumbnails/metrics
    // (TECH-STACK §7): the FBX parses once across all three consumers. It embeds the same low-poly
    // proxy the grid thumbnails render — SigLIP reads silhouette, which decimation preserves, and
    // sharing the artifact keeps one cached mesh per file rather than two.
    let meshes = match cache_dir {
        Some(dir) => lodestash_ingest::mesh::load_preview_cached(
            path,
            dir,
            lodestash_ingest::decimate::PREVIEW_BUDGET,
        ),
        None => lodestash_ingest::mesh::load_any(path, &std::collections::BTreeMap::new()),
    }
    .map_err(model_fault)?;
    let views = lodestash_ingest::render3d::render_views(
        &meshes,
        RENDER_SIZE,
        lodestash_ingest::render3d::DEFAULT_VIEWS,
    );
    if views.is_empty() {
        return Err(StageFault::nothing_to_draw());
    }
    // Mean-pool then L2-normalise: the standard multiview aggregation, and it keeps the result
    // in the same unit-sphere space as the single-image and text vectors.
    let mut acc = vec![0.0f32; emb.dim()];
    for v in &views {
        for (a, x) in acc.iter_mut().zip(emb.embed_image(v)) {
            *a += x;
        }
    }
    let norm: f32 = acc.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm <= 0.0 {
        return Err(no_vector());
    }
    for a in &mut acc {
        *a /= norm;
    }
    Ok(acc)
}

/// Why a model could not be loaded to draw: nothing to draw (no mesh — an animation clip), or
/// a file that could not be read.
pub(super) fn model_fault(e: String) -> StageFault {
    if lodestash_ingest::mesh::is_no_meshes(&e) {
        StageFault::nothing_to_draw()
    } else {
        StageFault::unreadable(format!("the model could not be loaded: {e}"))
    }
}

/// The embedder answered a vector that says nothing.
fn no_vector() -> StageFault {
    StageFault::failed("the model produced no vector for it")
}

/// A vector is a result only when it has a direction. All zeros is what "unsupported" looks like
/// from an embedder, and what this stage used to store for a file it could not read — a row that
/// then scored `0.0` against every query (review B9).
pub(super) fn real_vector(v: Vec<f32>) -> Result<Vec<f32>, StageFault> {
    if v.iter().any(|x| *x != 0.0) {
        Ok(v)
    } else {
        Err(no_vector())
    }
}

/// Offscreen render resolution per view — SigLIP resizes to 256² anyway, so rendering larger
/// only costs rasterisation time.
pub const RENDER_SIZE: u32 = 256;

/// Render a **material** job as a shader ball for the encoder: the albedo painted on a sphere, or —
/// when the dependency graph resolved no texture — the flat base colour, which still encodes as a
/// material rather than leaving the row `embedding_dirty` forever. Same shape as
/// `thumb::generate_material`, minus the cache: the vector is the artifact here, not a PNG.
///
/// Opaque backdrop, unlike the thumbnail's transparent one — SigLIP reads RGB, so an alpha
/// background composites to black and eats the ball's silhouette.
pub fn render_job_material(albedo: Option<&std::path::Path>) -> Option<image::RgbaImage> {
    // A texture we can't decode is not a failure: the ball still shows the material's colour.
    let tex = albedo
        .and_then(|p| lodestash_ingest::raster::decode(p).ok())
        // Downscale first: a 4k atlas costs far more to sample per pixel than 256² is worth.
        .map(|img| img.thumbnail(512, 512).to_rgba8());
    lodestash_ingest::material::render_sphere(
        tex.as_ref(),
        [210, 210, 210, 255],
        RENDER_SIZE,
        [32, 32, 32, 255],
    )
}

/// `asset_id` → albedo texture path, read once per batch (materials only).
pub type AlbedoPaths = std::collections::HashMap<i64, String>;

/// One asset's embedding, computed away from the catalog — or why there is none.
pub struct ComputedEmbedding {
    pub asset_id: i64,
    pub media_type_id: i64,
    pub source_id: i64,
    pub modality: &'static str,
    /// The content stamp of the job this was computed from (`VisualEmbedJob::stamp`).
    pub stamp: String,
    pub outcome: Result<Vec<f32>, StageFault>,
    /// The asset's zero-shot tags are read off this vector — a picture's or a clip's — so
    /// replacing a different one re-queues them ([`lodestash_core::catalog::EmbeddingRow::retags`]).
    pub retags: bool,
}

/// Is a result computed from content `stamp` still about `asset_id`? `false` — after a scan saw
/// the file change, or the asset left the library — means: write nothing, not even a failure.
/// The flag the scan raised stands, and the asset is read again (review B7).
///
/// The check and the write that follows are one turn of the one writer, so nothing can change
/// between them. A catalog that cannot answer is treated as "not current": the asset stays
/// queued, which costs a second look, where a wrong "current" stores stale work as done.
pub(super) fn still_current(cat: &Catalog, asset_id: i64, stamp: &str) -> bool {
    match cat.stamp_is_current(asset_id, stamp) {
        Ok(true) => true,
        Ok(false) => {
            tracing::debug!(
                asset_id,
                "a result for content that has since changed was dropped"
            );
            false
        }
        Err(e) => {
            tracing::warn!(%e, asset_id, "content stamp unreadable; the result was dropped");
            false
        }
    }
}

/// Phase 1 of the visual embed drain: **read** a slice of the queue. Fast, catalog-only.
///
/// The three phases exist because the compute is not fast and the catalog is single-writer
/// (ADR-0002). Interleaved read → encode → write meant the writer thread held the catalog for the
/// whole encode, and one unit is a four-view render plus four SigLIP passes — ~17 s for a 3D model
/// on this CPU. Every user write queued behind it: a `POST /v1/stage` measured 25 ms on an idle
/// app and ~18 s once an embedder was actually loaded. Splitting read / compute / write lets the
/// heavy middle run anywhere, and the writer only ever does the two cheap ends.
///
/// Confined to `scope`, so an `identify_asset` kick embeds the assets it was asked about rather
/// than the front of the global queue.
pub fn visual_embed_batch(
    cat: &Catalog,
    limit: usize,
    scope: &Scope,
) -> (Vec<lodestash_core::catalog::VisualEmbedJob>, AlbedoPaths) {
    let jobs = cat
        .visual_assets_needing_embedding_within(limit, scope)
        .unwrap_or_else(|e| {
            tracing::warn!(%e, "visual embed queue query failed; retries next pass");
            Vec::new()
        });
    if jobs.is_empty() {
        return (jobs, Default::default());
    }
    // A material's albedo lives on the `uses_texture` edges, not on the job row, so it is read
    // here — with the jobs — and carried into the compute phase, which never sees a catalog.
    let albedo = cat.material_albedo_paths().unwrap_or_else(|e| {
        tracing::warn!(%e, "material albedo lookup failed; shader balls render flat");
        Default::default()
    });
    (jobs, albedo)
}

/// Phase 2: **compute**. No catalog, so this can run on any thread — that is the whole point.
pub fn compute_visual_embeddings(
    jobs: Vec<lodestash_core::catalog::VisualEmbedJob>,
    albedo: &AlbedoPaths,
    emb: &(dyn lodestash_ai::embedder::Embedder + Send + Sync),
    workspace_dir: Option<&std::path::Path>,
    cache_dir: Option<&std::path::Path>,
) -> Vec<ComputedEmbedding> {
    jobs.into_iter()
        .map(|job| {
            let modality = if job.media_code == "model_3d" {
                "model_3d"
            } else {
                "image"
            };
            let outcome = if job.media_code == "model_3d" {
                // On-disk, workspace-extracted, or an in-pack model pulled to a scratch file — the
                // multiview renderer is geometry-only, so an isolated (untextured) temp .fbx/.glb
                // embeds by shape exactly as an on-disk one would.
                resolve_job_path(&job, workspace_dir)
                    .and_then(|(p, _guard)| embed_model_multiview(&p, emb, cache_dir))
            } else if job.media_code == "material" {
                // A `.mat` has no decodable pixels of its own — it encodes as the shader ball the
                // grid shows for it (UI-SPEC §13.1), so search matches on its look, not its name.
                render_job_material(albedo.get(&job.asset_id).map(std::path::Path::new))
                    .ok_or_else(|| StageFault::failed("its shader ball could not be drawn"))
                    .and_then(|img| real_vector(emb.embed_image(&img)))
            } else {
                resolve_job_image(&job, workspace_dir)
                    .and_then(|img| real_vector(emb.embed_image(&img.to_rgba8())))
            };
            // Unusable — unreachable, undecodable, undrawable — is a fault the store phase
            // records (ADR-0028). It used to be a zero vector that cleared the flag.
            ComputedEmbedding {
                asset_id: job.asset_id,
                media_type_id: job.media_type_id,
                source_id: job.source_id,
                modality,
                retags: super::tag::zero_shot_reads_vector(&job.media_code),
                stamp: job.stamp,
                outcome,
            }
        })
        .collect()
}

/// Phase 3: **write**. Fast, catalog-only. Returns how many were dealt with — a vector stored,
/// or a fault recorded against the asset (its flag stays raised; it leaves the queue). Serves
/// the audio stage too: a computed embedding names its own modality.
///
/// The vectors go in **one** transaction (`Catalog::upsert_embeddings`): all of them or, if the
/// write fails, none — those assets stay queued and the count says so. Each is checked against
/// its content stamp first, in the same turn of the writer, so nothing can change in between.
pub fn store_embeddings(cat: &mut Catalog, model_id: &str, done: &[ComputedEmbedding]) -> usize {
    let mut n = 0;
    let mut rows = Vec::with_capacity(done.len());
    for d in done {
        if !still_current(cat, d.asset_id, &d.stamp) {
            n += 1;
            continue;
        }
        match &d.outcome {
            Ok(vector) => rows.push(lodestash_core::catalog::EmbeddingRow {
                asset_id: d.asset_id,
                modality: d.modality,
                media_type_id: Some(d.media_type_id),
                source_id: Some(d.source_id),
                vector,
                retags: d.retags,
            }),
            Err(fault) => {
                let stage = if d.modality == "audio" {
                    StageKey::AudioEmbed
                } else {
                    StageKey::VisualEmbed
                };
                note(cat, d.asset_id, stage, fault);
                n += 1;
            }
        }
    }
    match cat.upsert_embeddings(model_id, &rows) {
        Ok(()) => n += rows.len(),
        Err(e) => {
            tracing::warn!(%e, vectors = rows.len(), "storing a slice of embeddings failed; they stay queued")
        }
    }
    if n > 0 {
        tracing::debug!(embedded = n, model = model_id, "embeddings written");
    }
    n
}

/// The three phases run back-to-back on one thread — the kick path, where the user asked for it
/// and expects the app to be busy. The idle path drives the phases separately so the compute
/// happens off the writer (see [`visual_embed_batch`]).
pub fn drain_image_embeddings(
    cat: &mut Catalog,
    emb: &(dyn lodestash_ai::embedder::Embedder + Send + Sync),
    scope: &Scope,
    workspace_dir: Option<&std::path::Path>,
    cache_dir: Option<&std::path::Path>,
    deadline: Option<Instant>,
    ctl: &PassCtl<'_>,
) {
    // **Slice size follows the budget.** One unit is a four-view render plus four SigLIP passes
    // (~17 s here), so a fixed batch of 64 overshoots a 20 s budget by minutes no matter where the
    // deadline is tested — a batch is atomic once started. Measured 2026-09-03: an `identify` kick
    // on 64 images finished its own tagging in 481 ms and then spent **>3 minutes** in here.
    // A pass with no deadline drains to empty and keeps the big batch. A pass under a job takes
    // one at a time: a slice is computed whole, so its size is how long a Stop or a Pause waits
    // (v2 P8 Task 7) — and the units are sequential either way, so nothing is lost by it.
    let batch = if ctl.job.is_some() {
        1
    } else if deadline.is_some() {
        4
    } else {
        64
    };
    loop {
        // Stop and Pause take effect here, between slices.
        if past(deadline) || ctl.stop() {
            break;
        }
        let (jobs, albedo) = visual_embed_batch(cat, batch, scope);
        let n = jobs.len();
        if n == 0 {
            break;
        }
        let ids: Vec<i64> = jobs.iter().map(|j| j.asset_id).collect();
        let done = compute_visual_embeddings(jobs, &albedo, emb, workspace_dir, cache_dir);
        if store_embeddings(cat, emb.model_id(), &done) < done.len() {
            break; // a write failed — it logged, and the queue is durable
        }
        ctl.unit_done(cat, &ids);
        if past(deadline) {
            tracing::debug!("visual embed pass hit its time budget");
            break;
        }
        if n < batch {
            break;
        }
    }
}
