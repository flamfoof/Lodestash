//! Appraisal on the writer thread: the kicks, and the idle lane.
//!
//! Both build an [`AppraisePlan`] and hand it to [`crate::appraise::run`], which orders the
//! stages. They differ in who does the inference. A kick runs every stage inline — the user asked
//! and is watching a bar. The idle lane keeps the writer for the cheap ends only: it reads a
//! slice of each model stage's queue, hands the compute to a worker thread, and stores the result
//! when it comes back as a [`WriterMsg`] (ADR-0013).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use lodestash_ai::clap_tags::AudioZeroShot;
use lodestash_ai::image_tags::ImageZeroShot;
use lodestash_ai::tagger::TeachTrait;
use lodestash_core::catalog::{
    ai_source, Catalog, ModelSpace, SpaceModel, ZeroShotOf, REQUEUE_WINDOW,
};
use lodestash_core::types::MediaType;

use super::{spawn_slice, Inflight, WriteResult, WriterCtx, WriterMsg};
use crate::appraise::{
    self, AppraisePlan, Appraised, Env, Offload, PassCtl, SharedEmbedder, Stage, TagProducers,
};
use crate::pace::Pace;

/// How often the idle lane takes a turn **while someone is using the app**: one tick in four, each
/// tick a second (ADR-0014). Once nobody has asked anything for [`crate::pace::QUIET_AFTER`] it
/// works every [`crate::pace::BRISK_TICK`] instead (ADR-0042).
///
/// Every tick used to do a slice, which is a 100% duty cycle dressed up as "idle work" — an
/// app showing a grid and being asked for nothing sat at 0.57 cores indefinitely. Four is the
/// tradeoff: the backlog converges ~4× slower in wall-clock terms, and the machine stays the
/// user's. Raise it to be politer, lower it to drain faster.
pub(super) const IDLE_DUTY_PERIOD: u32 = 4;

/// How many assets one off-writer slice takes, per model stage, while someone is using the app.
/// Small: such a slice runs to its end, and one unit is up to seconds of inference.
const EMBED_SLICE: usize = 8;
const TAG_SLICE: usize = 4;

/// The same, while nobody is (ADR-0042). Larger, because a brisk slice gives up at its next asset
/// the moment someone asks anything — its size no longer decides how long they wait — and each
/// slice pays once for its queue read, its worker thread and, for tags, the label vocabulary.
const BRISK_SLICE: usize = 32;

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
    let counted = Mutex::default();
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
            counted: Some(&counted),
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
    // A model this library was not re-queued for (R15, ADR-0045): the whole walk, now — someone
    // asked. With auto-identify off this is the only place it runs, so a model update is picked
    // up by the next ✦ (whatever its scope: the walk is the library's, the pass the scope's).
    requeue_spaces(
        catalog,
        [embedder.clone(), audio_embedder.clone()],
        &mut Default::default(),
        true,
    );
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
    /// Resolved while auto-identify is on, and only then: model files load only for a user who
    /// opted in, and are borrowed by every slice after that. The switch is read at every working
    /// turn ([`Self::follow_settings`], KANBAN R18): turned off, the embedders are let go and the
    /// lane only measures from that turn; turned on, they are resolved at that turn. A space with
    /// no model is resolved again after an install finishes in this process ([`Self::installs`]).
    embedder: Option<SharedEmbedder>,
    audio_embedder: Option<SharedEmbedder>,
    /// The `auto_identify` the embedders were last resolved (or let go) under.
    auto_identify: bool,
    /// [`crate::models::installs`] when the embedders were last resolved.
    installs: u64,
    /// Built by the first audio tag slice, on its worker, and kept: the label vocabulary is one
    /// text pass per label and does not change.
    audio_zero_shot: Arc<OnceLock<Option<Arc<AudioZeroShot>>>>,
    /// The picture zero-shot of the last tag slice, with the model and the taught traits it was
    /// built for: one text pass per label (~70, and every taught trait), reused while neither
    /// changed. It used to be built again for every slice of four.
    image_zero_shot: ZeroShotCache,
    /// Up while a slice of that stage is out with a worker; lowered when its result lands here,
    /// or by the slice itself if it never will ([`Inflight`]).
    in_flight: [Arc<AtomicBool>; 4],
    /// Up while an archive is being re-read for its entries' `.meta`s (M40's catch-up) — one at
    /// a time.
    entry_meta: Arc<AtomicBool>,
    /// Packs whose archive could not be re-read this session (missing, unreadable): not tried
    /// again until the next start, and never stamped, so a later start does.
    entry_meta_skip: HashSet<i64>,
    /// Each space's re-queue for its model (KANBAN R15, ADR-0045): visual, then audio.
    requeue: [Requeue; 2],
    /// When the lane last asked whether a re-index is over.
    reindex_checked: Option<Instant>,
    tick: u32,
}

/// One space's re-queue for the model its embedder loads (KANBAN R15, ADR-0045): a walk over the
/// library, [`REQUEUE_WINDOW`] ids per working turn, that queues every asset whose vector or
/// zero-shot tags are not this model's. Once per model: the catalog remembers it.
#[derive(Default)]
struct Requeue {
    /// The model this space's walk is done for — read from the catalog, or finished here.
    done_for: Option<String>,
    /// The walk under way.
    walk: Option<Walk>,
}

/// A walk under way: for which model, the last id it took, and the id it ends at — the largest
/// there was when it began (an asset added since starts queued anyway).
struct Walk {
    model: String,
    after: i64,
    through: i64,
}

/// How often a re-index is asked whether it is over (an `EXISTS` over two partial indexes): at
/// most once a second rather than on every brisk turn.
const REINDEX_CHECK: std::time::Duration = std::time::Duration::from_secs(1);

/// Each space's re-queue for the model `embedders` (visual, audio) load: one window each
/// (`whole: false`, the lane's turn), or each walk to its end (`whole: true`, a kick — the person
/// asked, and the walk is a few milliseconds a window; IDENTIFICATION-AND-SEARCH §9). A space with
/// no model is skipped. A window that fails ends a whole walk there; the next pass goes on.
fn requeue_spaces(
    catalog: &mut Catalog,
    embedders: [Option<SharedEmbedder>; 2],
    states: &mut [Requeue; 2],
    whole: bool,
) {
    for ((space, embedder), state) in ModelSpace::ALL.into_iter().zip(embedders).zip(states) {
        let Some(embedder) = embedder else {
            continue;
        };
        let model = embedder.model_id().to_string();
        // The zero-shot that reads this space's vectors, when it runs: the source its tags are
        // stored under and the model id it records on them.
        let zero_shot = match space {
            ModelSpace::Visual => embedder.supports_image().then(|| {
                (
                    ai_source(ImageZeroShot::PRODUCER),
                    ImageZeroShot::model_id_for(&model),
                )
            }),
            ModelSpace::Audio => embedder.supports_audio().then(|| {
                (
                    ai_source(AudioZeroShot::PRODUCER),
                    AudioZeroShot::model_id_for(&model),
                )
            }),
        };
        let now = SpaceModel {
            space,
            model_id: &model,
            zero_shot: zero_shot
                .as_ref()
                .map(|(source, model_id)| ZeroShotOf { source, model_id }),
        };
        while state.step(catalog, &now, REQUEUE_WINDOW) == Step::More && whole {}
    }
}

/// What one [`Requeue::step`] left.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// The walk is done for this model (or was already).
    Done,
    /// More windows to go.
    More,
    /// The catalog refused; the same window is tried at the next turn.
    Failed,
}

impl Requeue {
    /// One working turn of this space's re-queue for `now`: start the walk (unless the catalog
    /// says it is done for this model), raise one `window` of ids, and record the walk done once
    /// it has passed the last id. A failure is logged and the same window is tried next turn.
    fn step(&mut self, catalog: &mut Catalog, now: &SpaceModel<'_>, window: i64) -> Step {
        let (space, model) = (now.space, now.model_id);
        if self.done_for.as_deref() == Some(model) {
            return Step::Done;
        }
        let mut walk = match self.walk.take().filter(|w| w.model == model) {
            Some(walk) => walk,
            None => {
                // `None`: done for this model already. Else where the walk ends.
                let started = match catalog.requeued_for(space) {
                    Ok(Some(done)) if done == model => Ok(None),
                    Ok(_) => catalog.last_asset_id().map(Some),
                    Err(e) => Err(e),
                };
                match started {
                    Ok(None) => {
                        self.done_for = Some(model.to_string());
                        return Step::Done;
                    }
                    Ok(Some(through)) => {
                        tracing::info!(
                            space = space.as_str(),
                            model,
                            through,
                            "re-queueing the library for this model (R15)"
                        );
                        Walk {
                            model: model.to_string(),
                            after: 0,
                            through,
                        }
                    }
                    Err(e) => {
                        tracing::warn!(%e, "the space's last re-queue is unreadable; it waits");
                        return Step::Failed;
                    }
                }
            }
        };
        if walk.after < walk.through {
            let through = walk.through.min(walk.after + window);
            match catalog.requeue_window(now, walk.after, through) {
                Ok(raised) => {
                    if raised.any() {
                        tracing::debug!(
                            space = space.as_str(),
                            vectors = raised.vectors,
                            tags = raised.tags,
                            through,
                            "re-queued a window for the model"
                        );
                    }
                    walk.after = through;
                }
                Err(e) => {
                    tracing::warn!(%e, "a re-queue window failed; it is tried again");
                    self.walk = Some(walk);
                    return Step::Failed;
                }
            }
        }
        if walk.after < walk.through {
            self.walk = Some(walk);
            return Step::More;
        }
        match catalog.finish_requeue(space, model) {
            Ok(()) => {
                self.done_for = Some(walk.model);
                Step::Done
            }
            Err(e) => {
                tracing::warn!(%e, "the finished re-queue was not recorded; it is tried again");
                self.walk = Some(walk);
                Step::Failed
            }
        }
    }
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
        let auto_identify = ctx.config.read(|c| c.auto_identify);
        let (embedder, audio_embedder) = if auto_identify {
            (ctx.models.visual(), ctx.models.audio())
        } else {
            (None, None)
        };
        Self {
            embedder,
            audio_embedder,
            auto_identify,
            installs,
            audio_zero_shot: Arc::default(),
            image_zero_shot: Arc::default(),
            in_flight: Default::default(),
            entry_meta: Arc::default(),
            entry_meta_skip: HashSet::new(),
            requeue: Default::default(),
            reindex_checked: None,
            tick: 0,
        }
    }

    /// KANBAN R15 (ADR-0045): one window of each space's re-queue for the model its embedder
    /// loads — at engine start, and after an install or the auto-identify switch brings a space its
    /// first model (the lane resolves it in [`Self::follow_settings`]). A space whose walk is done
    /// for this model, by this run or an earlier one (`catalog_meta`), costs nothing. Only while
    /// the lane identifies: a re-queue nothing will work through would only demote the library.
    fn requeue_for_models(&mut self, catalog: &mut Catalog) {
        requeue_spaces(
            catalog,
            [self.embedder.clone(), self.audio_embedder.clone()],
            &mut self.requeue,
            false,
        );
    }

    /// A re-index whose space owes nothing more is over: its mark goes, and Settings' model row
    /// stops saying it (ADR-0045). Asked at most once a [`REINDEX_CHECK`], and never while that
    /// space's walk is still raising flags.
    fn end_reindexes(&mut self, catalog: &mut Catalog) {
        if self
            .reindex_checked
            .is_some_and(|at| at.elapsed() < REINDEX_CHECK)
        {
            return;
        }
        self.reindex_checked = Some(Instant::now());
        for (i, space) in ModelSpace::ALL.into_iter().enumerate() {
            if self.requeue[i].walk.is_some() {
                continue;
            }
            match catalog.end_reindex_if_done(space) {
                Ok(true) => tracing::info!(space = space.as_str(), "the re-index is done (R15)"),
                Ok(false) => {}
                Err(e) => tracing::warn!(%e, "could not ask whether the re-index is done"),
            }
        }
    }

    /// Follow the settings and the installs, at the top of every working turn — never on a
    /// skipped tick, so this costs one config read a turn:
    ///
    /// - **Auto-identify switched off** since the last turn (KANBAN R18): let the embedders go.
    ///   The lane measures from this turn on and starts no model slice; a slice already out with
    ///   a worker finishes and is stored, as a pause leaves it.
    /// - **Switched on**: resolve each space that has no embedder, now — the person need not
    ///   restart. With no model installed that resolves nothing, once, until an install.
    /// - **A model or the runtime finished installing** (Settings' downloads, R4) while it is on:
    ///   resolve the spaces that have none, so auto-identify starts without a restart.
    ///
    /// A load costs seconds, so it happens once per switch or install, never every turn.
    fn follow_settings(&mut self, ctx: &WriterCtx) {
        let auto_identify = ctx.config.read(|c| c.auto_identify);
        let installs = crate::models::installs();
        let switched = auto_identify != self.auto_identify;
        if !switched && installs == self.installs {
            return;
        }
        self.auto_identify = auto_identify;
        self.installs = installs;
        if !auto_identify {
            if switched {
                tracing::info!("auto-identify switched off: the background lane only measures");
            }
            self.embedder = None;
            self.audio_embedder = None;
            return;
        }
        if switched {
            tracing::info!("auto-identify switched on: the background lane identifies");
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

    /// A quiet tick passed. While someone is using the app the lane works one tick in
    /// [`IDLE_DUTY_PERIOD`] (ADR-0014); while nobody is, every tick (ADR-0042). A skipped tick
    /// costs nothing, and one counter throttles every stage at once — the off-writer slices are
    /// only ever started from a working turn.
    pub(super) fn tick(&mut self, catalog: &mut Catalog, ctx: &WriterCtx, pump: &AtomicBool) {
        self.tick = self.tick.wrapping_add(1);
        if ctx.appraise.activity.pace() == Pace::Brisk || self.tick.is_multiple_of(IDLE_DUTY_PERIOD)
        {
            self.work(catalog, ctx, pump);
        }
    }

    /// One working turn: a second of backfill on this thread, and a slice of each model stage
    /// sent to its worker.
    pub(super) fn work(&mut self, catalog: &mut Catalog, ctx: &WriterCtx, pump: &AtomicBool) {
        self.follow_settings(ctx);
        // Paused by the person: the lane measures, and identifies nothing (v2 P8 Task 7).
        let identifies = self.identifies() && !ctx.appraise.is_paused();
        // A model this library was not identified with: queue what it must re-do, a window a
        // turn, before the pass reads the queues (R15).
        if identifies {
            self.requeue_for_models(catalog);
        }
        self.end_reindexes(catalog);
        let plan = AppraisePlan::idle(identifies);
        // The pump is "an identification pass is running" (B11d); measuring alone is not one.
        pump.store(identifies, Ordering::Relaxed);
        let (embedder, audio_embedder) = (self.embedder.clone(), self.audio_embedder.clone());
        let pace = ctx.appraise.activity.pace();
        let mut slices = Slices {
            lane: self,
            ctx,
            pace,
        };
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
                // Not stamped, the pack is looked at again next turn.
                if let Err(e) = catalog.stamp_entry_meta(package_id) {
                    tracing::debug!(package_id, error = %e, "a pack's entry meta was not stamped");
                }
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
    /// The pace this turn was taken at: how many assets each slice reads, and whether it gives
    /// up when someone asks something.
    pace: Pace,
}

impl Slices<'_> {
    fn sizes(&self) -> (usize, usize) {
        match self.pace {
            Pace::Polite => (EMBED_SLICE, TAG_SLICE),
            Pace::Brisk => (BRISK_SLICE, BRISK_SLICE),
        }
    }

    /// What a slice asks before each asset. Every slice stops for the person's pause and for the
    /// engine stopping; a brisk one also the moment anyone asks the app anything after it began
    /// (ADR-0042) — what it finished is stored, the rest stays queued.
    fn go(&self) -> Go {
        Go {
            shared: self.ctx.appraise.clone(),
            stop: self.ctx.stop.clone(),
            brisk_since: (self.pace == Pace::Brisk).then(Instant::now),
        }
    }
}

/// Should a slice take its next asset? See [`Slices::go`].
pub(crate) struct Go {
    shared: Arc<crate::throughput::IdentifyShared>,
    stop: Arc<AtomicBool>,
    brisk_since: Option<Instant>,
}

impl Go {
    pub(crate) fn next(&self) -> bool {
        let activity = &self.shared.activity;
        !self.shared.is_paused()
            && !self.stop.load(Ordering::Relaxed)
            // A brisk slice: nobody has asked anything since it began, and the lane is still
            // brisk (a slice sent the moment after a request is not).
            && !self
                .brisk_since
                .is_some_and(|t| activity.since(t) || activity.pace() != Pace::Brisk)
    }
}

/// Compute `jobs` one at a time with `f`, asking `go` before each, so a slice can be stopped
/// between two assets. The ones never reached are not in the answer: their queue flags were never
/// touched, and the next slice reads them again.
fn each<J, R>(jobs: Vec<J>, go: &Go, mut f: impl FnMut(Vec<J>) -> Vec<R>) -> Vec<R> {
    let mut out = Vec::with_capacity(jobs.len());
    for job in jobs {
        if !go.next() {
            break;
        }
        out.extend(f(vec![job]));
    }
    out
}

/// The picture zero-shot last built, and what for: the model, and the taught traits.
type ZeroShotCache = Arc<Mutex<Option<(String, Vec<TeachTrait>, Arc<ImageZeroShot>)>>>;

impl Offload for Slices<'_> {
    fn offload(&mut self, stage: Stage, catalog: &Catalog, plan: &AppraisePlan, env: &Env<'_>) {
        let flag = self.lane.flag(stage);
        if flag.load(Ordering::Relaxed) {
            return; // the last slice of this stage is still out
        }
        let ctx = self.ctx;
        let (ws, cache) = (ctx.workspace_dir.clone(), ctx.cache_dir.clone());
        let (embed_n, tag_n) = self.sizes();
        let go = self.go();
        match stage {
            Stage::VisualEmbed => {
                let Some(emb) = env.embedder.clone() else {
                    return;
                };
                let (jobs, albedo) = appraise::visual_embed_batch(catalog, embed_n, &plan.scope);
                if jobs.is_empty() {
                    return;
                }
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    let done = each(jobs, &go, |one| {
                        appraise::compute_visual_embeddings(
                            one,
                            &albedo,
                            emb.as_ref(),
                            ws.as_deref(),
                            cache.as_deref(),
                        )
                    });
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
                let jobs = appraise::audio_embed_batch(catalog, embed_n, &plan.scope);
                if jobs.is_empty() {
                    return;
                }
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    let done = each(jobs, &go, |one| {
                        appraise::compute_audio_embeddings(one, emb.as_ref(), ws.as_deref())
                    });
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
                let jobs = appraise::audio_tag_batch(catalog, tag_n, &plan.scope);
                if jobs.is_empty() {
                    return;
                }
                // Read with the slice, on this thread: the clips' vectors, which their tags are
                // scored off (ADR-0043). The CLAP zero-shot's space is this embedder's.
                let ids: Vec<i64> = jobs.iter().map(|j| j.asset_id).collect();
                let vectors = appraise::stored_vectors(catalog, emb.model_id(), &ids);
                let zero_shot = self.lane.audio_zero_shot.clone();
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    let zero_shot = zero_shot
                        .get_or_init(|| AudioZeroShot::new(emb).map(Arc::new))
                        .clone()?;
                    Some(WriterMsg::TagsDone {
                        stage,
                        producers: appraise::audio_tag_producers(&zero_shot),
                        done: each(jobs, &go, |one| {
                            appraise::compute_audio_tags(one, &zero_shot, &vectors, ws.as_deref())
                        }),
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
                // With a picture zero-shot, a picture waits for its vector and is scored off it
                // (ADR-0043): the vectors are read here, with the slice.
                let emb = env.embedder.clone().filter(|e| e.supports_image());
                let jobs = appraise::tag_batch(catalog, tag_n, &plan.scope, emb.is_some());
                if jobs.is_empty() {
                    return;
                }
                let vectors = emb
                    .as_ref()
                    .map(|e| appraise::stored_picture_vectors(catalog, e.model_id(), &jobs))
                    .unwrap_or_default();
                let db = ctx.db_path.clone();
                let config = env.config.clone();
                let zero_shots = self.lane.image_zero_shot.clone();
                spawn_slice(Inflight::raise(flag), ctx.tx.clone(), move || {
                    tag_slice(
                        &db,
                        jobs,
                        TagSliceEnv {
                            embedder: emb,
                            workspace_dir: ws,
                            cache_dir: cache,
                            config: &config,
                            zero_shots: &zero_shots,
                            vectors: &vectors,
                            go: &go,
                        },
                    )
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
/// What a tag slice computes with besides its jobs.
struct TagSliceEnv<'a> {
    embedder: Option<SharedEmbedder>,
    workspace_dir: Option<std::path::PathBuf>,
    cache_dir: Option<std::path::PathBuf>,
    config: &'a crate::config::AppConfig,
    zero_shots: &'a ZeroShotCache,
    /// The pictures' current vectors, read with the slice (ADR-0043).
    vectors: &'a appraise::StoredVectors,
    go: &'a Go,
}

/// The picture zero-shot for `embedder` and `teach`: the last one built, when it was built for
/// both; else a new one, kept for the next slice.
fn image_zero_shot(
    cache: &ZeroShotCache,
    embedder: SharedEmbedder,
    teach: &[TeachTrait],
) -> Option<Arc<ImageZeroShot>> {
    let model = embedder.model_id().to_string();
    if let Ok(held) = cache.lock() {
        if let Some((m, t, z)) = held.as_ref() {
            if *m == model && t.as_slice() == teach {
                return Some(z.clone());
            }
        }
    }
    let built = Arc::new(ImageZeroShot::new(embedder, teach)?);
    if let Ok(mut held) = cache.lock() {
        *held = Some((model, teach.to_vec(), built.clone()));
    }
    Some(built)
}

fn tag_slice(
    db_path: &std::path::Path,
    jobs: Vec<lodestash_core::catalog::VisualEmbedJob>,
    env: TagSliceEnv<'_>,
) -> Option<WriterMsg> {
    let TagSliceEnv {
        embedder,
        workspace_dir,
        cache_dir,
        config,
        zero_shots,
        vectors,
        go,
    } = env;
    // A read connection, for the user's taught vocabulary and what each model wears — WAL admits
    // any number of readers, and every write still lands on the writer thread (ADR-0002).
    // Read-only by type: this used to be the migrating `Catalog::open` (review R5).
    let Ok(cat) = Catalog::open_reader(db_path) else {
        tracing::warn!("tag worker could not open a read connection; slice skipped");
        return None;
    };
    let teach = appraise::teaching(cat.teaching_traits().unwrap_or_default());
    let zero_shot = embedder.and_then(|e| image_zero_shot(zero_shots, e, &teach));
    let tagger = appraise::local_tagger(config, &teach);
    // Resolved here, on the read connection: the compute phase runs with no catalog to ask what
    // a model wears (v1 plan S08).
    let slots = appraise::slot_textures_for(&jobs, |id| {
        cat.model_slot_texture_paths(id, workspace_dir.as_deref())
            .ok()
    });
    let done = each(jobs, go, |one| {
        appraise::compute_tags(
            one,
            tagger.as_ref(),
            zero_shot.as_deref(),
            workspace_dir.as_deref(),
            cache_dir.as_deref(),
            &slots,
            vectors,
        )
    });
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// KANBAN R15: the lane re-queues a window a turn — never the whole library in one
    /// transaction — records the walk done once it passes the last id, and then costs nothing:
    /// not this run (it remembers) and not the next (the catalog does).
    #[test]
    fn a_requeue_walks_the_library_one_window_a_turn_and_once_per_model() {
        use lodestash_core::catalog::CrawlRecord;
        let mut c = Catalog::open_in_memory().expect("open");
        c.seed_media_types().expect("seed");
        let src = c
            .upsert_import_source("Lib", "C:/lib", "folder")
            .expect("src");
        let records: Vec<CrawlRecord> = (0..3)
            .map(|i| CrawlRecord {
                rel_path: format!("p{i}.png"),
                name: format!("p{i}.png"),
                media_type: "image".into(),
                size_bytes: 1,
                mtime: 1,
                workspace_rel: None,
                content_hash: None,
            })
            .collect();
        c.record_crawl(src, None, &records).expect("crawl");
        let last = c.last_asset_id().expect("last");
        for id in 1..=last {
            c.upsert_embedding(id, "old", "image", None, Some(src), &[1.0, 0.0])
                .expect("old vector");
        }
        let queued = |c: &Catalog| -> usize {
            c.visual_assets_needing_embedding_within(
                10,
                &lodestash_core::catalog::AppraiseScope::All,
            )
            .expect("queue")
            .len()
        };
        assert_eq!(queued(&c), 0, "a finished library");
        let now = SpaceModel {
            space: ModelSpace::Visual,
            model_id: "new",
            zero_shot: None,
        };
        let mut requeue = Requeue::default();
        for turn in 1..=3 {
            requeue.step(&mut c, &now, 1);
            assert_eq!(queued(&c), turn, "turn {turn} raised more than its window");
        }
        assert_eq!(requeue.done_for.as_deref(), Some("new"));
        assert_eq!(
            c.requeued_for(ModelSpace::Visual).expect("read").as_deref(),
            Some("new")
        );
        assert_eq!(
            c.reindexing(ModelSpace::Visual).expect("read").as_deref(),
            Some("new")
        );

        // Done for this model: a new turn, or a new run, walks nothing — even past an asset a
        // walk would take (its vector is a third model's).
        for id in 1..=last {
            c.upsert_embedding(id, "new", "image", None, Some(src), &[0.0, 1.0])
                .expect("new vector");
        }
        c.upsert_embedding(1, "third", "image", None, Some(src), &[0.6, 0.8])
            .expect("a third model's");
        assert_eq!(queued(&c), 0);
        requeue.step(&mut c, &now, 1);
        Requeue::default().step(&mut c, &now, 1);
        assert_eq!(queued(&c), 0, "a finished walk ran again");
    }

    fn go(shared: &Arc<crate::throughput::IdentifyShared>, brisk: bool) -> Go {
        Go {
            shared: shared.clone(),
            stop: Arc::default(),
            brisk_since: brisk.then(Instant::now),
        }
    }

    /// ADR-0042: a brisk slice gives up at its next asset once anyone asks anything — what it
    /// finished is its answer, the rest is never started. A polite slice runs to its end, as it
    /// always did; both stop for the person's pause.
    #[test]
    fn a_brisk_slice_stops_at_its_next_asset_when_someone_asks() {
        let shared = Arc::new(crate::throughput::IdentifyShared::default());
        shared.activity.set_quiet_after(Duration::ZERO);
        let asked_at_third = |g: &Go| {
            each((0..10).collect::<Vec<i32>>(), g, |one| {
                if one[0] == 2 {
                    shared.activity.note();
                }
                one
            })
        };
        assert_eq!(
            asked_at_third(&go(&shared, true)),
            vec![0, 1, 2],
            "the brisk slice took another asset after the request"
        );
        shared.activity.set_quiet_after(Duration::from_secs(3600));
        assert_eq!(
            asked_at_third(&go(&shared, false)).len(),
            10,
            "a polite slice runs to its end"
        );
        // A brisk slice sent the moment after a request — the lane no longer brisk — takes
        // nothing.
        assert!(asked_at_third(&go(&shared, true)).is_empty());
        shared.paused.store(true, Ordering::Relaxed);
        assert!(
            asked_at_third(&go(&shared, false)).is_empty(),
            "a paused slice took an asset"
        );
    }
}
