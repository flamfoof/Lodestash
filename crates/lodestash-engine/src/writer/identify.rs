//! Appraisal on the writer thread: the kicks, and the idle lane.
//!
//! Both build an [`AppraisePlan`] and hand it to [`crate::appraise::run`], which orders the
//! stages. They differ in who does the inference. A kick runs every stage inline — the user asked
//! and is watching a bar. The idle lane keeps the writer for the cheap ends only: it reads a
//! slice of each model stage's queue, hands the compute to a worker thread, and stores the result
//! when it comes back as a [`WriterMsg`] (ADR-0013).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use lodestash_ai::clap_tags::AudioZeroShot;
use lodestash_ai::image_tags::ImageZeroShot;
use lodestash_core::catalog::Catalog;
use lodestash_core::types::MediaType;

use super::{spawn_slice, Inflight, WriteResult, WriterCtx, WriterMsg};
use crate::appraise::{
    self, AppraisePlan, Appraised, Env, Offload, PassCtl, SharedEmbedder, Stage, TagProducers,
};

/// How often the idle lane takes a turn: one tick in four, each tick a second (ADR-0014).
///
/// Every tick used to do a slice, which is a 100% duty cycle dressed up as "idle work" — an
/// app showing a grid and being asked for nothing sat at 0.57 cores indefinitely. Four is the
/// tradeoff: the backlog converges ~4× slower in wall-clock terms, and the machine stays the
/// user's. Raise it to be politer, lower it to drain faster.
pub(super) const IDLE_DUTY_PERIOD: u32 = 4;

/// How many assets one off-writer slice takes, per model stage. Small: a slice is computed
/// against the catalog as it was when the slice was read, and one unit is seconds of inference.
const EMBED_SLICE: usize = 8;
const TAG_SLICE: usize = 4;

/// One pass on the writer thread, under the settings and focus of this moment.
fn appraise(
    catalog: &mut Catalog,
    ctx: &WriterCtx,
    plan: &AppraisePlan,
    embedder: Option<SharedEmbedder>,
    audio_embedder: Option<SharedEmbedder>,
    offload: Option<&mut dyn Offload>,
    job: Option<&crate::jobs::Job>,
) -> Appraised {
    // UI-SPEC §3: what the user is looking at goes first. Refreshed here rather than by each
    // caller because every pass — the idle slice, ✦ Identify all, a per-card kick — must read the
    // *current* focus: the one thing that makes the backlog follow the user is that it is re-read
    // after they have moved. A poisoned lock is not worth failing an appraisal over; the queue
    // then keeps whatever order it had.
    if let Ok(focus) = ctx.focus.lock() {
        catalog.set_appraise_focus(focus.clone());
    }
    // The B11d surface the Identify screen polls: reset when a pass starts, filled by the tag
    // stages as they work.
    let shared = ctx.appraise.as_ref();
    let progress = &shared.progress;
    progress.done.store(0, Ordering::Relaxed);
    progress.total.store(0, Ordering::Relaxed);
    progress.failed.store(0, Ordering::Relaxed);
    progress.cancelled.store(false, Ordering::Relaxed);
    // Read once: a pass is judged by the settings — the consent — it started with.
    let config = ctx.config.get();
    let env = Env {
        workspace_dir: ctx.workspace_dir.as_deref(),
        cache_dir: ctx.cache_dir.as_deref(),
        config: &config,
        embedder,
        audio_embedder,
        progress,
        graph_due: &ctx.graph_due,
        ctl: PassCtl {
            job,
            shared: Some(shared),
        },
    };
    tracing::debug!(scope = ?plan.scope, stages = ?plan.stages, origin = ?plan.origin, "appraise pass");
    let done = appraise::run(catalog, plan, &env, offload);
    // The rate meter: a pass under a job has fed it asset by asset as each left the pending
    // set; the idle lane's work lands between its turns, so it counts what it promoted.
    if job.is_none() {
        shared.identified(done.promoted.len());
    }
    done
}

/// A kick (✦ Identify all, a per-card ✦, an agent's `identify_asset`): the whole plan inline.
///
/// The embedders are resolved here even when auto-identify is off — someone asked. With no local
/// model the pass still measures, scans and tags, and the model stages leave their assets queued
/// for a pass that has one.
///
/// `job` is the job the kick runs under: the pass counts its assets into it, and its cancel —
/// or the person's pause — stops the pass at its next asset.
pub(super) fn kick(
    catalog: &mut Catalog,
    ctx: &WriterCtx,
    plan: &AppraisePlan,
    job: &crate::jobs::Job,
) -> Result<WriteResult, String> {
    let (embedder, audio_embedder) = (ctx.models.visual(), ctx.models.audio());
    if embedder.is_none() && audio_embedder.is_none() {
        tracing::warn!(
            scope = ?plan.scope,
            "identify: no local embedder models — nothing can be embedded in this pass"
        );
    }
    let done = appraise(
        catalog,
        ctx,
        plan,
        embedder,
        audio_embedder,
        None,
        Some(job),
    );
    // changed = the appraised backlog the pass reconciled; when nothing was promoted report 1 so
    // the frontend toasts a real kick, not a silent no-op.
    Ok(WriteResult {
        changed: done
            .counts
            .map(|c| c.identified + c.unidentified)
            .unwrap_or(1),
        promoted: done.promoted,
        ..Default::default()
    })
}

/// The backlog lane: what the writer does with a second in which nothing was asked of it.
///
/// It always measures — metrics, dependencies, previews and the status lifecycle are not
/// identification and need no model (AI-PIPELINE §2). It identifies when `auto_identify` is on
/// and a model is installed, and then every model stage runs off this thread, one slice of each
/// in flight at a time.
pub(super) struct IdleLane {
    /// Resolved when the writer starts, and only if auto-identify is on: model files load only
    /// for a user who opted in, and are borrowed by every slice after that. A space with no model
    /// is resolved again after an install finishes in this process ([`Self::installs`]).
    embedder: Option<SharedEmbedder>,
    audio_embedder: Option<SharedEmbedder>,
    /// [`crate::models::installs`] when the embedders were last resolved.
    installs: u64,
    /// Built by the first audio tag slice, on its worker, and kept: the label vocabulary is one
    /// text pass per label and does not change.
    audio_zero_shot: Arc<OnceLock<Option<Arc<AudioZeroShot>>>>,
    /// Up while a slice of that stage is out with a worker; lowered when its result lands here,
    /// or by the slice itself if it never will ([`Inflight`]).
    in_flight: [Arc<AtomicBool>; 4],
    /// Up while an archive is being re-read for its entries' `.meta`s (M40's catch-up) — one at
    /// a time.
    entry_meta: Arc<AtomicBool>,
    /// Packs whose archive could not be re-read this session (missing, unreadable): not tried
    /// again until the next start, and never stamped, so a later start does.
    entry_meta_skip: HashSet<i64>,
    tick: u32,
}

/// One entry as an archive re-read says it.
pub(crate) type EntryMeta = lodestash_core::catalog::EntryMetaRead;

/// How many packs behind on their entries' reading one idle turn looks at. A pack without a
/// picture or sound entry is stamped on the spot (nothing in it is kept); the first with one is
/// re-read, off the writer — one archive in flight at a time.
const ENTRY_META_SCAN: usize = 64;

impl IdleLane {
    pub(super) fn new(ctx: &WriterCtx) -> Self {
        let installs = crate::models::installs();
        let (embedder, audio_embedder) = if ctx.config.read(|c| c.auto_identify) {
            (ctx.models.visual(), ctx.models.audio())
        } else {
            (None, None)
        };
        Self {
            embedder,
            audio_embedder,
            installs,
            audio_zero_shot: Arc::default(),
            in_flight: Default::default(),
            entry_meta: Arc::default(),
            entry_meta_skip: HashSet::new(),
            tick: 0,
        }
    }

    /// A model or the runtime finished installing since the embedders were resolved (Settings'
    /// downloads, R4): resolve the spaces that have none, so auto-identify starts without a
    /// restart. Once per install — a load costs seconds.
    fn pick_up_installs(&mut self, ctx: &WriterCtx) {
        let installs = crate::models::installs();
        if installs == self.installs {
            return;
        }
        self.installs = installs;
        if !ctx.config.read(|c| c.auto_identify) {
            return;
        }
        if self.embedder.is_none() {
            self.embedder = ctx.models.visual();
        }
        if self.audio_embedder.is_none() {
            self.audio_embedder = ctx.models.audio();
        }
    }

    /// Does this lane identify, or only measure?
    fn identifies(&self) -> bool {
        self.embedder.is_some() || self.audio_embedder.is_some()
    }

    fn flag(&self, stage: Stage) -> &Arc<AtomicBool> {
        &self.in_flight[match stage {
            Stage::VisualEmbed => 0,
            Stage::AudioEmbed => 1,
            Stage::Tags => 2,
            _ => 3,
        }]
    }

    /// A quiet second passed. The lane works one tick in [`IDLE_DUTY_PERIOD`]; a skipped tick
    /// costs nothing, and one counter throttles every stage at once — the off-writer slices are
    /// only ever started from a working turn.
    pub(super) fn tick(&mut self, catalog: &mut Catalog, ctx: &WriterCtx, pump: &AtomicBool) {
        self.tick = self.tick.wrapping_add(1);
        if self.tick.is_multiple_of(IDLE_DUTY_PERIOD) {
            self.work(catalog, ctx, pump);
        }
    }

    /// One working turn: a second of backfill on this thread, and a slice of each model stage
    /// sent to its worker.
    pub(super) fn work(&mut self, catalog: &mut Catalog, ctx: &WriterCtx, pump: &AtomicBool) {
        self.pick_up_installs(ctx);
        // Paused by the person: the lane measures, and identifies nothing (v2 P8 Task 7).
        let identifies = self.identifies() && !ctx.appraise.is_paused();
        let plan = AppraisePlan::idle(identifies);
        // The pump is "an identification pass is running" (B11d); measuring alone is not one.
        pump.store(identifies, Ordering::Relaxed);
        let (embedder, audio_embedder) = (self.embedder.clone(), self.audio_embedder.clone());
        let mut slices = Slices { lane: self, ctx };
        // Its outcome is the catalog's: the writer marks the turn by what it wrote.
        appraise(
            catalog,
            ctx,
            &plan,
            embedder,
            audio_embedder,
            Some(&mut slices),
            None,
        );
        pump.store(false, Ordering::Relaxed);
        self.catch_up_entry_meta(catalog, ctx);
    }

    /// M40's and M43's catch-up: a pack whose entries were recorded before this build kept each
    /// picture entry's `.meta` colour space and each picture's size and sound's length off its
    /// payload's header is re-read — **one archive at a time, off the writer**, the same bounded
    /// manifest read a Sync makes (64 KiB per `.meta` and per payload head, the entry-count
    /// bound), its cancel the engine's stop. Never during an extraction (one inflate at a time is
    /// enough), and never blocking: this turn only lists, stamps and spawns. A pack with no
    /// picture or sound entry has nothing to learn and is stamped without a read; one whose
    /// archive is not there is left for a later start. Incremental and resumable:
    /// `package.entry_meta_version` is the bookmark.
    fn catch_up_entry_meta(&mut self, catalog: &mut Catalog, ctx: &WriterCtx) {
        // One read in flight at a time, and none during an extraction; stamping costs nothing.
        let mut reading = self.entry_meta.load(Ordering::Relaxed) || ctx.jobs.has_active_extract();
        let Ok(behind) = catalog.packages_behind_entry_meta(ENTRY_META_SCAN) else {
            return;
        };
        for (package_id, path) in behind {
            if self.entry_meta_skip.contains(&package_id) {
                continue;
            }
            let pictures = catalog
                .package_entry_pathnames(package_id, None)
                .unwrap_or_default()
                .iter()
                .any(|p| {
                    matches!(
                        lodestash_ingest::detect::by_extension(std::path::Path::new(p)),
                        Some(
                            MediaType::Image
                                | MediaType::Texture
                                | MediaType::Sprite
                                | MediaType::Audio
                        )
                    )
                });
            if !pictures {
                let _ = catalog.stamp_entry_meta(package_id);
                continue;
            }
            if reading {
                continue;
            }
            let archive = std::path::PathBuf::from(&path);
            if !archive.is_file() {
                self.entry_meta_skip.insert(package_id);
                continue;
            }
            let stop = ctx.stop.clone();
            spawn_slice(
                Inflight::raise(&self.entry_meta),
                ctx.tx.clone(),
                move || {
                    let read = lodestash_ingest::unitypackage::read_manifest_with_progress(
                        &archive,
                        &|_, _| !stop.load(Ordering::Relaxed),
                    );
                    if stop.load(Ordering::Relaxed) {
                        return None; // stopping: the pack stays behind, and is read next start
                    }
                    let read = read
                        .map(|entries| {
                            entries
                                .into_iter()
                                .map(|e| EntryMeta {
                                    guid: e.guid,
                                    tar_offset: e.asset_offset.map(|o| o as i64),
                                    color_space: e.meta.color_space.map(|c| c.code().to_string()),
                                    measure: e.measure,
                                })
                                .collect()
                        })
                        .map_err(|e| e.to_string());
                    Some(WriterMsg::EntryMetaRead { package_id, read })
                },
            );
            reading = true;
        }
    }

    /// An archive re-read for its entries' `.meta`s came back: its colour spaces are stored on
    /// the entries it confirms and the pack is stamped; a read that failed leaves the pack behind
    /// and skipped for this session.
    pub(super) fn entry_meta_landed(
        &mut self,
        catalog: &mut Catalog,
        package_id: i64,
        read: Result<Vec<EntryMeta>, String>,
    ) {
        self.entry_meta.store(false, Ordering::Relaxed);
        match read {
            Ok(entries) => match catalog.set_entry_meta(package_id, &entries) {
                Ok(n) => {
                    tracing::info!(
                        package_id,
                        entries = n,
                        "pack entries' colour spaces and measures read"
                    )
                }
                Err(e) => {
                    tracing::warn!(package_id, %e, "pack entries' colour spaces and measures not stored")
                }
            },
            Err(why) => {
                tracing::warn!(package_id, %why, "a pack's archive could not be re-read for its .meta files");
                self.entry_meta_skip.insert(package_id);
            }
        }
    }

    /// A slice of `stage` came back and was stored (or its store failed): the stage may send
    /// the next one.
    pub(super) fn landed(&self, stage: Stage) {
        self.flag(stage).store(false, Ordering::Relaxed);
    }
}

/// The idle lane as the plan's [`Offload`]: each model stage becomes one slice on a worker.
struct Slices<'a> {
    lane: &'a IdleLane,
    ctx: &'a WriterCtx,
}

impl Offload for Slices<'_> {
    fn offload(&mut self, stage: Stage, catalog: &Catalog, plan: &AppraisePlan, env: &Env<'_>) {
        let flag = self.lane.flag(stage);
        if flag.load(Ordering::Relaxed) {
            return; // the last slice of this stage is still out
        }
        let ctx = self.ctx;
        let (ws, cache) = (ctx.workspace_dir.clone(), ctx.cache_dir.clone());
        match stage {
            Stage::VisualEmbed => {
                let Some(emb) = env.embedder.clone() else {
                    return;
                };
                let (jobs, albedo) =
                    appraise::visual_embed_batch(catalog, EMBED_SLICE, &plan.scope);
                if jobs.is_empty() {
                    return;
                }
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    let done = appraise::compute_visual_embeddings(
                        jobs,
                        &albedo,
                        emb.as_ref(),
                        ws.as_deref(),
                        cache.as_deref(),
                    );
                    Some(WriterMsg::EmbeddingsDone {
                        stage,
                        model_id: emb.model_id().to_string(),
                        done,
                    })
                });
            }
            Stage::AudioEmbed => {
                let Some(emb) = env.audio_embedder.clone() else {
                    return;
                };
                let jobs = appraise::audio_embed_batch(catalog, EMBED_SLICE, &plan.scope);
                if jobs.is_empty() {
                    return;
                }
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    let done =
                        appraise::compute_audio_embeddings(jobs, emb.as_ref(), ws.as_deref());
                    Some(WriterMsg::EmbeddingsDone {
                        stage,
                        model_id: emb.model_id().to_string(),
                        done,
                    })
                });
            }
            Stage::AudioTags => {
                let Some(emb) = env.audio_embedder.clone() else {
                    return;
                };
                let jobs = appraise::audio_tag_batch(catalog, TAG_SLICE, &plan.scope);
                if jobs.is_empty() {
                    return;
                }
                let zero_shot = self.lane.audio_zero_shot.clone();
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    let zero_shot = zero_shot
                        .get_or_init(|| AudioZeroShot::new(emb).map(Arc::new))
                        .clone()?;
                    Some(WriterMsg::TagsDone {
                        stage,
                        producers: appraise::audio_tag_producers(&zero_shot),
                        done: appraise::compute_audio_tags(jobs, &zero_shot, ws.as_deref()),
                    })
                });
            }
            Stage::Tags => {
                // **The idle lane never spends money.** A cloud pass is always an explicit,
                // scoped, capped kick (AI-PIPELINE §5.1): a background lane must not quietly
                // bill an API, and the endpoint drain writes through the catalog, which a
                // worker does not have.
                if appraise::cloud_configured(env.config) {
                    return;
                }
                let jobs = appraise::tag_batch(catalog, TAG_SLICE, &plan.scope);
                if jobs.is_empty() {
                    return;
                }
                let db = ctx.db_path.clone();
                let emb = env.embedder.clone();
                let config = env.config.clone();
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    tag_slice(&db, jobs, emb, ws, cache, &config)
                });
            }
            // Not model stages: the plan runs them inline and never offers them here.
            Stage::Metrics | Stage::Dependencies | Stage::Previews | Stage::Promote => {}
        }
    }
}

/// Compute one idle slice of the generic tag stage off the writer thread: the [`WriterMsg`] for
/// the writer, or `None` when there is nothing to store. [`spawn_slice`] sends it and keeps the
/// in-flight flag honest whichever it is — or if this panics.
fn tag_slice(
    db_path: &std::path::Path,
    jobs: Vec<lodestash_core::catalog::VisualEmbedJob>,
    embedder: Option<SharedEmbedder>,
    workspace_dir: Option<std::path::PathBuf>,
    cache_dir: Option<std::path::PathBuf>,
    config: &crate::config::AppConfig,
) -> Option<WriterMsg> {
    // A read connection, for the user's taught vocabulary and what each model wears — WAL admits
    // any number of readers, and every write still lands on the writer thread (ADR-0002).
    // Read-only by type: this used to be the migrating `Catalog::open` (review R5).
    let Ok(cat) = Catalog::open_reader(db_path) else {
        tracing::warn!("tag worker could not open a read connection; slice skipped");
        return None;
    };
    let teach = appraise::teaching(cat.teaching_traits().unwrap_or_default());
    let zero_shot = embedder.and_then(|e| ImageZeroShot::new(e, &teach));
    let tagger = appraise::local_tagger(config, &teach);
    // Resolved here, on the read connection: the compute phase runs with no catalog to ask what
    // a model wears (v1 plan S08).
    let slots = appraise::slot_textures_for(&jobs, |id| {
        cat.model_slot_texture_paths(id, workspace_dir.as_deref())
            .ok()
    });
    let done = appraise::compute_tags(
        jobs,
        tagger.as_ref(),
        zero_shot.as_ref(),
        workspace_dir.as_deref(),
        cache_dir.as_deref(),
        &slots,
    );
    Some(WriterMsg::TagsDone {
        stage: Stage::Tags,
        producers: TagProducers {
            tagger: (tagger.producer_id(), tagger.model_id().to_string()),
            zero_shot: zero_shot
                .as_ref()
                .map(|z| (z.producer_id().to_string(), z.model_id().to_string())),
        },
        done,
    })
}
