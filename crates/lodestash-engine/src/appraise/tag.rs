//! The generic tag stage: read a slice of the queue, caption and tag it, store each producer's
//! tags under its own source (ADR-0017). Three phases, so the inference can run off the writer
//! (ADR-0013).
use lodestash_ai::image_tags::ImageZeroShot;
use lodestash_ai::ollama::OllamaTagger;
use lodestash_ai::openai::OpenAiTagger;
use lodestash_ai::tagger::{FilenameTagger, Tagger, TeachTrait};
use lodestash_core::catalog::{Catalog, StageKey, TeachRow};

use super::cloud::drain_api_tags;
use super::embed::still_current;
use super::fault::{note, StageFault};
use super::plan::{Budget, Env, PassCtl, Scope};
use super::resolve::resolve_job_path;
use crate::config::AppConfig;

/// The user's taught vocabulary (Traits screen, AI-PIPELINE §6) as the taggers take it: candidate
/// labels for the zero-shot pass, and words the captioning models are told to prefer.
pub fn teaching(rows: Vec<TeachRow>) -> Vec<TeachTrait> {
    rows.into_iter()
        .map(|(namespace, value, scope, usage_note)| TeachTrait {
            namespace,
            value,
            scope,
            usage_note,
        })
        .collect()
}

/// The local tagger settings name: the Ollama two-stage tagger when a model is configured, the
/// filename tagger when none is (AI-PIPELINE §2).
pub fn local_tagger(cfg: &AppConfig, teach: &[TeachTrait]) -> Box<dyn Tagger> {
    match cfg.tagger_model.clone() {
        Some(model) => {
            let mut tagger = OllamaTagger::new(model);
            if let Some(vision) = cfg.tagger_vision_model.clone() {
                tagger = tagger.with_vision(vision);
            }
            Box::new(tagger.with_teaching(teach.to_vec()))
        }
        None => Box::new(FilenameTagger),
    }
}

/// What may stand in for the endpoint on an asset it failed (AI-PIPELINE §5.1 *Local fallback on
/// failure*): the local Ollama VLM when one is configured, and nothing else. **Not the file-name
/// tagger** (KANBAN R18): it reads no pixels, so finishing a failed asset with it answers a request
/// for a vision model's tags with the asset's name — and, once the endpoint proved dead, did so for
/// every asset left in the run without calling anyone. With no Ollama model the failed asset stays
/// queued, its failure recorded. Not the SigLIP zero-shot either: its proposals ride along with a
/// tagger's result under their own producer; on their own they do not finish an asset the person
/// asked a cloud model about.
pub fn local_fallback(cfg: &AppConfig, teach: &[TeachTrait]) -> Option<Box<dyn Tagger>> {
    cfg.tagger_model.is_some().then(|| local_tagger(cfg, teach))
}

/// Is cloud tagging switched on, with a key and a model to call?
pub fn cloud_configured(cfg: &AppConfig) -> bool {
    cfg.api_tagging_enabled && !cfg.api_key.is_empty() && cfg.api_model.is_some()
}

/// The endpoint tagger, when cloud tagging is switched on **and** has a key and a model
/// (AI-PIPELINE §5). Whether its bytes may leave is the egress gate's question, asked by the
/// drain before its first request.
pub fn cloud_tagger(cfg: &AppConfig, teach: &[TeachTrait]) -> Option<OpenAiTagger> {
    let model = cfg.api_model.clone().filter(|_| cloud_configured(cfg))?;
    Some(
        OpenAiTagger::new(cfg.api_base_url.clone(), cfg.api_key.clone(), model)
            .with_teaching(teach.to_vec()),
    )
}

/// The generic tag stage of a pass, inline: through the endpoint when one is configured, with
/// the local Ollama VLM as its fallback when there is one ([`local_fallback`]); otherwise the
/// local tagger alone.
///
/// Nothing queued → no tagger is built. Building one encodes the **whole** zero-shot label
/// vocabulary (67 labels, one SigLIP text pass each), and that used to happen on every pass —
/// which was free while no embedder would load, and the moment one did, a trivial user write went
/// from 25 ms to **16.6 s** because the single writer was re-encoding the same labels when the op
/// arrived. One `LIMIT 1` query is the whole fix.
///
/// `may_use_cloud`: the person's own pass ([`super::AppraisePlan::may_use_cloud`]). Any other —
/// an agent's `identify_asset` — **never calls the endpoint** (ADR-0047): with cloud tagging on it
/// leaves the generic tag stage, and the assets queued for it, to the person's own run, as the
/// idle lane does; with it off it tags locally as before. Not the file-name tagger in the
/// endpoint's place: that would finish, with a name's words, assets the person means a vision
/// model to see (KANBAN R18).
pub(super) fn tag_stage(
    cat: &mut Catalog,
    scope: &Scope,
    env: &Env<'_>,
    budget: Budget,
    may_use_cloud: bool,
) {
    if !may_use_cloud && cloud_configured(env.config) {
        return;
    }
    let zero_shot_on = env.embedder.as_ref().is_some_and(|e| e.supports_image());
    if tag_batch(cat, 1, scope, zero_shot_on).is_empty() {
        return;
    }
    let teach = teaching(cat.teaching_traits().unwrap_or_default());
    let zero_shot = env
        .embedder
        .clone()
        .and_then(|e| ImageZeroShot::new(e, &teach));
    match cloud_tagger(env.config, &teach) {
        // Cloud tagging goes through `drain_api_tags`, **not** `drain_tags`. `drain_tags` →
        // `compute_tags` passes `image: None` (the two-phase shape expects `caption()` to carry
        // the picture) and `OpenAiTagger` has no `caption()`, so that path made no HTTP request
        // at all and wrote an empty tag set that cleared `tags_dirty` — assets marked done, never
        // seen by any model. `drain_api_tags` passes the image, honours `Retry-After`, falls
        // back to a local VLM on a hard error when one is configured, else leaves the asset
        // queued and stops, and caps the run.
        Some(api) => drain_api_tags(
            cat,
            env.config,
            &api,
            local_fallback(env.config, &teach).as_deref(),
            zero_shot.as_ref(),
            env.config.api_max_per_run,
            env.workspace_dir,
            env.cache_dir,
            env.progress,
            scope,
            &env.ctl,
        ),
        None => drain_tags(
            cat,
            local_tagger(env.config, &teach).as_ref(),
            zero_shot.as_ref(),
            scope,
            env.workspace_dir,
            env.cache_dir,
            env.progress,
            budget.tagged,
            &env.ctl,
        ),
    }
}

/// Does the picture zero-shot tag this kind of asset — and so read its tags off the asset's own
/// stored vector (ADR-0043)? Pictures only: images, textures, sprites, whose vector is SigLIP's
/// encoding of their own pixels.
///
/// **Not `model_3d`.** A model's stored vector is a mean-pooled multiview embedding of an
/// untextured, flat-shaded orthographic render — far outside what SigLIP was trained on, and it
/// shows. Measured over 20 models (2026-08-30): only ~20% produced any label at all, and half of
/// those were wrong — `usage:tileable texture` on a wall *mesh*, `material:metal` and
/// `subject:icon` on a giant mushroom. The same pass over real texture pixels is confident and
/// right (`usage:tileable texture` 0.96, `material:brick` 0.69 on a Synty dungeon atlas).
///
/// So the labels ride on pixels the artist actually authored, never on our own render. A model
/// still gets tags — from the captioning tagger, which reads the same preview as prose and does
/// far better with it (`SM_Env_Pillar_Broken_02` → `subject:pillar, material:stone`). Silence
/// beats a guess is this module's own rule; a coin-flip tag is a guess. Not a material either: its
/// vector is our shader ball, and its tag preview never decoded, so it never had zero-shot tags.
pub fn zero_shot_reads_vector(media_code: &str) -> bool {
    matches!(media_code, "image" | "texture" | "sprite")
}

/// The current stored vectors a slice's zero-shot scores, by asset id — read with the slice, so
/// the compute phase needs no catalog.
pub type StoredVectors = std::collections::HashMap<i64, Vec<f32>>;

/// The current vectors `model_id` holds for `ids` ([`Catalog::current_vectors`]). A catalog that
/// cannot answer answers none: each asset is then encoded once by the tag stage, which costs a
/// pass through the model, never a wrong tag.
pub fn stored_vectors(cat: &Catalog, model_id: &str, ids: &[i64]) -> StoredVectors {
    cat.current_vectors(model_id, ids).unwrap_or_else(|e| {
        tracing::warn!(%e, "stored vectors unreadable; the tag stage encodes these itself");
        Default::default()
    })
}

/// [`stored_vectors`] for the pictures among `jobs`, in the picture zero-shot's space.
pub fn stored_picture_vectors(
    cat: &Catalog,
    zero_shot_model: &str,
    jobs: &[lodestash_core::catalog::VisualEmbedJob],
) -> StoredVectors {
    let ids: Vec<i64> = jobs
        .iter()
        .filter(|j| zero_shot_reads_vector(&j.media_code))
        .map(|j| j.asset_id)
        .collect();
    stored_vectors(cat, zero_shot_model, &ids)
}

/// A vector the tag stage had to make: there was no current one in its model's space and none was
/// coming — another model's vector was all there was (a model change), or none. Stored with the
/// tags read off it, so the search vector and the tags come from the one encode (ADR-0043).
#[derive(Debug, Clone)]
pub struct FreshVector {
    pub model_id: String,
    /// `image` or `audio`.
    pub modality: &'static str,
    pub media_type_id: i64,
    pub source_id: i64,
    pub vector: Vec<f32>,
}

/// A picture's zero-shot tags (AI-PIPELINE §2.1): scored off its stored vector when it has a
/// current one — no pass through the model — else off one encode of its own pixels, the input the
/// embed stage encodes, which is then kept ([`FreshVector`]). `source` is the file the job's bytes
/// are in (on disk, extracted, or a scratch pull); `None` when they could not be reached, and then
/// the pass has nothing to say. Not a picture: nothing.
pub fn picture_zero_shot(
    zs: &ImageZeroShot,
    job: &lodestash_core::catalog::VisualEmbedJob,
    stored: &StoredVectors,
    source: Option<&std::path::Path>,
) -> (
    Vec<lodestash_core::catalog::TagAssignment>,
    Option<FreshVector>,
) {
    if !zero_shot_reads_vector(&job.media_code) {
        return (Vec::new(), None);
    }
    if let Some(v) = stored.get(&job.asset_id) {
        return (zs.tag_vector(v), None);
    }
    let Some(img) = source.and_then(|p| lodestash_ingest::raster::decode(p).ok()) else {
        return (Vec::new(), None);
    };
    let vector = zs.encode(&img.to_rgba8());
    if !vector.iter().any(|x| *x != 0.0) {
        return (Vec::new(), None); // the model said nothing: no tags, and nothing to keep
    }
    (
        zs.tag_vector(&vector),
        Some(FreshVector {
            model_id: zs.base_model_id().to_string(),
            modality: "image",
            media_type_id: job.media_type_id,
            source_id: job.source_id,
            vector,
        }),
    )
}

/// One asset's finished tag proposal, computed away from the writer.
pub struct ComputedTags {
    pub asset_id: i64,
    /// The content stamp of the job this was computed from (`VisualEmbedJob::stamp`): the store
    /// phase writes nothing for an asset that no longer has it (review B7).
    pub stamp: String,
    pub caption: Option<String>,
    pub tags: Vec<lodestash_core::catalog::TagAssignment>,
    /// The zero-shot pass's proposals, kept apart: it is its own producer, and storing them under
    /// the VLM's model id is the attribution M26 had to mark unrecoverable.
    pub zero_shot: Vec<lodestash_core::catalog::TagAssignment>,
    /// Why this asset could not be tagged at all: its bytes could not be reached or read. The
    /// store phase records it and writes **nothing** for the asset — an empty set written here
    /// replaced the producer's earlier tags with none (review R8).
    pub fault: Option<StageFault>,
    /// The vector the zero-shot pass had to make for itself, stored with the tags (ADR-0043).
    pub vector: Option<FreshVector>,
}

/// Who wrote a slice's tags: `(producer id, model id)` of the tagger, and of the zero-shot pass
/// when one ran beside it.
#[derive(Debug, Clone)]
pub struct TagProducers {
    pub tagger: (String, String),
    pub zero_shot: Option<(String, String)>,
}

/// One asset's result as one batch: each producer's tags under its own source, and the queue
/// cleared — a result, a fallback's result or "nothing to look at" all finish the asset. `false`
/// when the catalog refused it; the caller stops, and the asset stays queued.
pub(super) fn write_groups(
    cat: &mut Catalog,
    asset_id: i64,
    groups: Vec<(
        String,
        Option<String>,
        Vec<lodestash_core::catalog::TagAssignment>,
    )>,
) -> bool {
    use lodestash_core::catalog::{HistoryOrigin, TagBatch, TagBatchItem, TagMode};
    let items = groups
        .into_iter()
        .map(|(source, model_id, tags)| TagBatchItem {
            asset_id,
            source,
            model_id,
            mode: TagMode::ReplaceSource,
            tags,
            description: None,
            expected_revision: None,
        })
        .collect();
    match cat.apply_tag_batch(&TagBatch {
        items,
        completes_queue: true,
        history: Some(HistoryOrigin::Background),
        receipt: None,
    }) {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!(%e, asset_id, "tag batch refused; the asset stays queued");
            false
        }
    }
}

/// Phase 1 of tagging: **read** a slice of the queue. Same split, and for the same reason, as
/// [`visual_embed_batch`] — a caption is a whole VLM inference (~13 s here) and the writer must
/// not be inside it.
///
/// The queue never holds audio (review B5): a clip is the audio stage's, whichever tagger is
/// configured here.
///
/// `zero_shot_on`: a picture zero-shot runs in this stage, so a picture whose vector is still to
/// come waits for it ([`Catalog::tag_queue_after_vectors`], ADR-0043) — its tags are read off
/// that vector, and tagging it first would encode it twice.
pub fn tag_batch(
    cat: &Catalog,
    limit: usize,
    scope: &Scope,
    zero_shot_on: bool,
) -> Vec<lodestash_core::catalog::VisualEmbedJob> {
    let jobs = if zero_shot_on {
        cat.tag_queue_after_vectors(StageKey::Tags, limit, scope)
    } else {
        cat.assets_needing_tags_within(limit, scope)
    };
    jobs.unwrap_or_else(|e| {
        tracing::warn!(%e, "tag queue query failed; retries next run");
        Vec::new()
    })
}

/// Phase 2: **compute**. Needs no catalog at all — pixels, a tagger and a label set.
///
/// Two passes over the batch, not one pass doing both stages: interleaving the vision and text
/// models makes Ollama evict and reload multi-GB weights per asset (~50 s/asset, against a few
/// seconds when each model stays resident for a batch).
pub fn compute_tags(
    jobs: Vec<lodestash_core::catalog::VisualEmbedJob>,
    tagger: &dyn lodestash_ai::tagger::Tagger,
    zero_shot: Option<&lodestash_ai::image_tags::ImageZeroShot>,
    workspace_dir: Option<&std::path::Path>,
    cache_dir: Option<&std::path::Path>,
    // What each model wears, resolved by the read phase (v1 plan S08): this phase never sees a
    // catalog, which is the point of the split.
    slot_textures: &SlotTextures,
    // The pictures' current vectors in the zero-shot's space, read with the slice (ADR-0043).
    stored: &StoredVectors,
) -> Vec<ComputedTags> {
    /// Fixed preview size, independent of the user's grid-quality setting: tagging results should
    /// not change because someone moved a slider.
    const TAG_PX: u32 = 384;
    // This path never fills `TagInput::image` — the caption phase is what carries the picture. A
    // tagger that reads the pixels directly therefore sees nothing here and answers "no tags",
    // which the caller stores as a finished result, clearing `tags_dirty` on an asset no model ever
    // looked at. Refuse instead: an empty return writes nothing, so the assets stay queued for the
    // drain that can actually serve them.
    if tagger.needs_image() {
        tracing::warn!(
            model = %tagger.model_id(),
            "this tagger reads the image directly and cannot run on the batch path; assets stay queued"
        );
        return Vec::new();
    }
    let mut prepared = Vec::with_capacity(jobs.len());
    let mut faulted = Vec::new();
    for job in jobs {
        // In-pack payloads pull to a scratch file; keep the guard alive while `path` is read.
        let resolved = match resolve_job_path(&job, workspace_dir) {
            Ok(resolved) => Some(resolved),
            // Nothing to look at and no name worth trusting: a fault, not "no tags".
            Err(fault) => {
                faulted.push(ComputedTags {
                    asset_id: job.asset_id,
                    stamp: job.stamp.clone(),
                    caption: None,
                    tags: Vec::new(),
                    zero_shot: Vec::new(),
                    fault: Some(fault),
                    vector: None,
                });
                continue;
            }
        };
        let path = resolved.as_ref().map(|(p, _)| p.clone());
        // A scratch pull (in-pack) has a random temp stem — don't feed it as the asset name; the
        // caption carries the signal.
        let is_scratch = resolved.as_ref().is_some_and(|(_, g)| g.is_some());
        let name = if is_scratch {
            String::new()
        } else {
            path.as_deref()
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        // The preview is the caption's alone: the zero-shot reads the stored vector, so a tagger
        // that does not caption is not drawn one — it was a second decode of every picture.
        let img = if tagger.supports(&job.media_code) && tagger.captions() {
            let empty = std::collections::BTreeMap::new();
            let slots = slot_textures.get(&job.asset_id).unwrap_or(&empty);
            path.as_deref()
                .zip(cache_dir)
                .and_then(|(p, cache)| tag_preview_with(p, cache, TAG_PX, slots))
        } else {
            None
        };
        let caption = img.as_ref().and_then(|img| {
            tagger.caption(&lodestash_ai::tagger::TagInput {
                media_code: &job.media_code,
                name: &name,
                image: Some(img),
            })
        });
        let (zs_tags, vector) = zero_shot
            .map(|z| picture_zero_shot(z, &job, stored, path.as_deref()))
            .unwrap_or_default();
        prepared.push((job, name, caption, zs_tags, vector));
    }

    prepared
        .into_iter()
        .map(|(job, name, caption, zs_tags, vector)| {
            let result = if tagger.supports(&job.media_code) {
                tagger.tag(
                    &lodestash_ai::tagger::TagInput {
                        media_code: &job.media_code,
                        name: &name,
                        image: None,
                    },
                    caption.as_deref(),
                )
            } else {
                lodestash_ai::tagger::TagResult::default()
            };
            ComputedTags {
                asset_id: job.asset_id,
                stamp: job.stamp,
                caption: result.caption,
                tags: lodestash_ai::tagger::validate(result.tags),
                zero_shot: lodestash_ai::tagger::validate(zs_tags),
                fault: None,
                vector,
            }
        })
        .chain(faulted)
        .collect()
}

/// Phase 3: **write** — the whole slice as one atomic batch, each producer's tags under its own
/// source, the configured captioner's caption with them. `Some` with the number of tag rows
/// proposed when the slice was stored (an empty slice is stored trivially), `None` when the
/// catalog refused it — its assets stay queued, and a caller that loops must stop.
///
/// A result that carries a fault is recorded against `stage` and is not in the batch: nothing is
/// written for that asset, its flag stays raised, and it leaves the stage's queue (ADR-0028).
pub fn store_tags(
    cat: &mut Catalog,
    stage: StageKey,
    producers: &TagProducers,
    results: &[ComputedTags],
) -> Option<usize> {
    use lodestash_core::catalog::{
        ai_source, HistoryOrigin, TagBatch, TagBatchItem, TagMode, MAX_DESCRIPTION_CHARS,
    };
    if results.is_empty() {
        return Some(0);
    }
    let mut items = Vec::with_capacity(results.len() * 2);
    let mut fresh = Vec::new();
    let mut proposed = 0;
    for r in results {
        // Computed from bytes that have since changed, or for an asset that has since left:
        // nothing is written, and the flag the scan raised stands.
        if !still_current(cat, r.asset_id, &r.stamp) {
            continue;
        }
        if let Some(fault) = &r.fault {
            note(cat, r.asset_id, stage, fault);
            continue;
        }
        if let Some(v) = &r.vector {
            fresh.push((r.asset_id, v));
        }
        // The caption is the model's own words about the asset; it lands in `description`, which
        // FTS indexes, so it is searchable rather than decorative.
        let caption = r
            .caption
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(|c| c.chars().take(MAX_DESCRIPTION_CHARS).collect::<String>());
        proposed += r.tags.len() + r.zero_shot.len();
        items.push(TagBatchItem {
            asset_id: r.asset_id,
            source: ai_source(&producers.tagger.0),
            model_id: Some(producers.tagger.1.clone()),
            mode: TagMode::ReplaceSource,
            tags: r.tags.clone(),
            description: caption,
            expected_revision: None,
        });
        if let Some((producer, model)) = &producers.zero_shot {
            items.push(TagBatchItem {
                asset_id: r.asset_id,
                source: ai_source(producer),
                model_id: Some(model.clone()),
                mode: TagMode::ReplaceSource,
                tags: r.zero_shot.clone(),
                description: None,
                expected_revision: None,
            });
        }
    }
    if items.is_empty() {
        return Some(0);
    }
    store_fresh_vectors(cat, &fresh);
    match cat.apply_tag_batch(&TagBatch {
        items,
        completes_queue: true,
        history: Some(HistoryOrigin::Background),
        receipt: None,
    }) {
        Ok(_) => Some(proposed),
        Err(e) => {
            tracing::warn!(%e, "tag slice refused; its assets stay queued");
            None
        }
    }
}

/// The vectors a tag slice had to make, stored as the assets' search vectors (ADR-0043) — in the
/// same writer turn as the tags read off them, after the same content-stamp check. They do not
/// re-queue the tags (`retags: false`): those are the tags being written. A refused write is only
/// logged: the tags are still right, and the vector is made again by the next embed or re-tag.
pub(super) fn store_fresh_vectors(cat: &mut Catalog, fresh: &[(i64, &FreshVector)]) {
    let mut models: Vec<&str> = fresh.iter().map(|(_, v)| v.model_id.as_str()).collect();
    models.sort_unstable();
    models.dedup();
    for model in models {
        let rows: Vec<_> = fresh
            .iter()
            .filter(|(_, v)| v.model_id == model)
            .map(|(asset_id, v)| lodestash_core::catalog::EmbeddingRow {
                asset_id: *asset_id,
                modality: v.modality,
                media_type_id: Some(v.media_type_id),
                source_id: Some(v.source_id),
                vector: &v.vector,
                retags: false,
            })
            .collect();
        if let Err(e) = cat.upsert_embeddings(model, &rows) {
            tracing::warn!(%e, vectors = rows.len(), "the tag stage's own vectors were not stored");
        }
    }
}

/// Tag the `tags_dirty` backlog, one asset at a time, on the caller's sole-writer connection.
///
/// The preview handed to a vision model is the **thumbnail cache's own PNG** — the same pixels the
/// grid shows, produced by the same `thumb::generate` (decode for 2D, hero render for 3D), so the
/// model sees what the user sees and no second rendering path exists to drift.
///
/// The queue always advances, and not by pretending: an asset the tagger does not support, and
/// one the model answers nothing for, are finished by an empty write; an asset whose bytes could
/// not be reached is **recorded as failed** and leaves the queue that way (ADR-0028). It used to
/// get the empty write too.
///
/// The three phases back-to-back on one thread — the **kick** path, where the user asked for it
/// and is watching a progress bar. The idle path drives the phases separately so the inference
/// happens off the writer (see [`tag_batch`]).
pub fn drain_tags(
    cat: &mut Catalog,
    tagger: &dyn lodestash_ai::tagger::Tagger,
    zero_shot: Option<&lodestash_ai::image_tags::ImageZeroShot>,
    scope: &Scope,
    workspace_dir: Option<&std::path::Path>,
    cache_dir: Option<&std::path::Path>,
    progress: &crate::jobs::JobProgress,
    // `0` = no cap.
    max_assets: u32,
    ctl: &PassCtl<'_>,
) {
    use std::sync::atomic::Ordering;
    // A slice is computed whole before it is stored, so its size is how soon Stop and Pause
    // take effect: a pass under a job takes one asset at a time (v2 P8 Task 7).
    let batch = if ctl.job.is_some() { 1 } else { 16 };

    if let Ok(total) = cat.count_needing_tags() {
        progress.total.store(total as u64, Ordering::Relaxed);
    }
    let mut tagged = 0usize;
    let mut tagged_assets = 0usize;
    let model_id = tagger.model_id().to_string();
    let producers = TagProducers {
        tagger: (tagger.producer_id(), model_id.clone()),
        zero_shot: zero_shot.map(|z| (z.producer_id().to_string(), z.model_id().to_string())),
    };
    loop {
        if progress.is_cancelled() || ctl.stop() {
            break;
        }
        // Budget guard (AI-PIPELINE §5.1): stop after `max_assets` assets and leave the rest
        // queued. `0` = uncapped.
        let room = if max_assets == 0 {
            batch
        } else {
            batch.min((max_assets as usize).saturating_sub(tagged_assets))
        };
        if room == 0 {
            break;
        }
        let jobs = tag_batch(cat, room, scope, zero_shot.is_some());
        let n = jobs.len();
        if n == 0 {
            break;
        }
        let slots = slot_textures_for(&jobs, |id| {
            cat.model_slot_texture_paths(id, workspace_dir).ok()
        });
        let vectors = zero_shot
            .map(|z| stored_picture_vectors(cat, z.base_model_id(), &jobs))
            .unwrap_or_default();
        let ids: Vec<i64> = jobs.iter().map(|j| j.asset_id).collect();
        let done = compute_tags(
            jobs,
            tagger,
            zero_shot,
            workspace_dir,
            cache_dir,
            &slots,
            &vectors,
        );
        if progress.is_cancelled() {
            return;
        }
        // Nothing computed (a tagger this path cannot serve) or a slice the catalog refused:
        // the same rows would come straight back, so stop rather than spin on them.
        let Some(stored) = Some(&done)
            .filter(|d| !d.is_empty())
            .and_then(|d| store_tags(cat, StageKey::Tags, &producers, d))
        else {
            break;
        };
        tagged += stored;
        tagged_assets += done.len();
        progress
            .done
            .fetch_add(done.len() as u64, Ordering::Relaxed);
        ctl.unit_done(cat, &ids);
        if n < room {
            break;
        }
    }
    tracing::info!(tags = tagged, model = %model_id, "tagging pass finished");
}

/// The cached preview PNG for `source`, decoded. `None` when the file can't be previewed at all
/// (an audio clip, an unreadable model) — the caller then tags from the name alone.
pub fn tag_preview(
    source: &std::path::Path,
    cache_dir: &std::path::Path,
    px: u32,
) -> Option<image::RgbaImage> {
    tag_preview_with(source, cache_dir, px, &std::collections::BTreeMap::new())
}

/// [`tag_preview`] painted with what the model wears (v1 plan S08): the tagger is looking for
/// "rusty barrel", and the rust is in the texture. A model nothing paints, or one too big to
/// rasterise whole, falls back to the untextured render rather than losing its preview.
pub fn tag_preview_with(
    source: &std::path::Path,
    cache_dir: &std::path::Path,
    px: u32,
    slot_textures: &std::collections::BTreeMap<u32, std::path::PathBuf>,
) -> Option<image::RgbaImage> {
    let meta = std::fs::metadata(source).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let key = lodestash_ingest::thumb::meta_key(source, meta.len(), mtime);
    let params = lodestash_ingest::thumb::ThumbParams {
        width: px,
        height: px,
        ..Default::default()
    };
    let png = lodestash_ingest::thumb::generate_model_textured(
        source,
        cache_dir,
        &key,
        params,
        slot_textures,
    )
    .or_else(|_| lodestash_ingest::thumb::generate(source, cache_dir, &key, params))
    .ok()?;
    Some(image::open(png).ok()?.to_rgba8())
}

/// What each asset's model wears, by asset id: the read phase resolves it, the compute phase paints
/// with it (v1 plan S08).
pub type SlotTextures =
    std::collections::HashMap<i64, std::collections::BTreeMap<u32, std::path::PathBuf>>;

/// The textures the models in `jobs` wear, for the compute phase that has no catalog.
pub fn slot_textures_for(
    jobs: &[lodestash_core::catalog::VisualEmbedJob],
    slots_of: impl Fn(i64) -> Option<std::collections::BTreeMap<u32, std::path::PathBuf>>,
) -> SlotTextures {
    jobs.iter()
        .filter(|j| j.media_code == "model_3d")
        .filter_map(|j| {
            let slots = slots_of(j.asset_id).filter(|s| !s.is_empty())?;
            Some((j.asset_id, slots))
        })
        .collect()
}
