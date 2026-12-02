//! Identify: pause, resume and Stop through the real writer (v2 P8 Task 7). Stand-in embedders,
//! a temp catalog per test; the embedder that stops a pass does it from inside the pass, so the
//! test needs no timing to land a Stop "between two assets".

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use lodestash_ai::embedder::Embedder;
use lodestash_core::catalog::{Catalog, CatalogReader, CrawlRecord};

use crate::appraise::testkit::{stub_clap, stub_siglip, write_png, write_wav};
use crate::appraise::{Models, SharedEmbedder};
use crate::jobs::{Job, JobState};
use crate::types::PersistBatch;
use crate::writer::Op;
use crate::{Engine, EngineConfig, EngineStatus, Origin};

fn start(root: &Path, auto_identify: bool, models: Models) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = auto_identify;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let engine = Engine::start_with(cfg.clone(), models);
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    (engine, cfg)
}

fn lib(root: &Path) -> PathBuf {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).expect("lib");
    lib
}

/// Write and scan `names` — PNGs, or WAVs for a `.wav` name.
fn scan(engine: &Engine, root: &Path, names: &[&str]) {
    let records = names
        .iter()
        .map(|name| {
            let audio = name.ends_with(".wav");
            if audio {
                write_wav(&lib(root).join(name));
            } else {
                write_png(&lib(root).join(name));
            }
            CrawlRecord {
                rel_path: (*name).into(),
                name: (*name).into(),
                media_type: if audio { "audio" } else { "image" }.into(),
                size_bytes: 1,
                mtime: 1,
                workspace_rel: None,
                content_hash: None,
            }
        })
        .collect();
    engine
        .writer()
        .run(Op::PersistScan {
            batches: vec![PersistBatch {
                root: lib(root).to_string_lossy().into_owned(),
                name: "lib".into(),
                excludes_json: None,
                records,
            }],
            packs: Vec::new(),
        })
        .expect("scan");
}

fn reader(cfg: &EngineConfig) -> CatalogReader {
    Catalog::open_reader(&cfg.catalog).expect("reader")
}

/// `(asset id, rel path)` of every scanned asset.
fn ids(cfg: &EngineConfig) -> Vec<(i64, String)> {
    let r = reader(cfg);
    let source = r.source_infos().expect("sources")[0].id;
    r.entries_for_source(source)
        .expect("entries")
        .into_iter()
        .map(|a| (a.asset_id, a.rel_path))
        .collect()
}

fn embedded(cfg: &EngineConfig) -> usize {
    let r = reader(cfg);
    ids(cfg)
        .iter()
        .filter(|(id, _)| r.embedding_of(*id).expect("embedding").is_some())
        .count()
}

fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(4);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The pixel tower, with something done from inside the pass the first time it sees a picture.
struct Hooked {
    inner: SharedEmbedder,
    pictures: AtomicUsize,
    on_first: Box<dyn Fn() + Send + Sync>,
}

impl Embedder for Hooked {
    fn model_id(&self) -> &str {
        self.inner.model_id()
    }
    fn dim(&self) -> usize {
        self.inner.dim()
    }
    fn embed_text(&self, text: &str) -> Vec<f32> {
        self.inner.embed_text(text)
    }
    fn embed_image(&self, img: &image::RgbaImage) -> Vec<f32> {
        if self.pictures.fetch_add(1, Ordering::SeqCst) == 0 {
            (self.on_first)();
        }
        self.inner.embed_image(img)
    }
    fn supports_image(&self) -> bool {
        self.inner.supports_image()
    }
}

fn hooked(on_first: impl Fn() + Send + Sync + 'static) -> SharedEmbedder {
    Arc::new(Hooked {
        inner: stub_siglip(),
        pictures: AtomicUsize::new(0),
        on_first: Box::new(on_first),
    })
}

/// Paused, the idle lane measures and identifies nothing; resumed, it identifies again. The
/// meter is told nothing while paused.
#[test]
fn a_paused_engine_measures_and_identifies_nothing() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), true, Models::fixed(Some(stub_siglip()), None));
    scan(&engine, dir.path(), &["wall.png"]);
    let progress = engine.pause_identify().expect("pause");
    assert!(progress.paused);

    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    // A slice would have been sent off the writer by now; give one the time it takes here.
    std::thread::sleep(Duration::from_millis(300));
    let r = reader(&cfg);
    let (id, _) = ids(&cfg)[0].clone();
    let measured = r
        .entries_for_source(r.source_infos().expect("sources")[0].id)
        .expect("entries")[0]
        .metrics
        .width_px;
    assert!(measured.is_some(), "a paused lane still measures");
    assert_eq!(embedded(&cfg), 0, "a paused lane embedded {id}");

    let progress = engine.resume_identify().expect("resume");
    assert!(!progress.paused);
    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    eventually("the resumed lane to embed", || embedded(&cfg) == 1);
}

/// A pass started while paused is refused; resume lifts it; a new engine on the same catalog
/// is not paused — the pause is the session's, in memory.
#[test]
fn a_kick_while_paused_is_refused_and_a_restart_is_not_paused() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), false, Models::fixed(None, None));
    scan(&engine, dir.path(), &["wall.png"]);
    engine.pause_identify().expect("pause");
    engine
        .pause_identify()
        .expect("pausing twice is pausing once");
    let jobs = engine.jobs().list().len();
    let refused = engine
        .identify_backlog(Default::default())
        .expect_err("a backlog pass while paused");
    assert_eq!(refused.code, lodestash_protocol::codes::CONFLICT);
    assert_eq!(
        engine.jobs().list().len(),
        jobs,
        "a refused pass left a job behind"
    );

    engine.resume_identify().expect("resume");
    let job = engine
        .identify_backlog(Default::default())
        .expect("a pass after resume");
    let job = engine.jobs().get(&job.job_id).expect("the job");
    assert!(job.cancellable, "an identify job offers Stop");
    eventually("the pass to end", || job.state().is_terminal());

    engine.pause_identify().expect("pause");
    drop(engine);
    let deadline = Instant::now() + Duration::from_secs(4);
    let engine = loop {
        let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
        match engine.wait_settled(crate::START_UP_BOUND) {
            EngineStatus::Ready => break engine,
            other => {
                assert!(Instant::now() < deadline, "never released: {other:?}");
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    };
    let progress = engine.identify_progress().expect("progress");
    assert!(!progress.paused, "a restart is not paused");
    assert_eq!(
        (progress.throughput_per_min, progress.eta_seconds),
        (None, None),
        "nothing measured, nothing guessed"
    );
}

/// Stop is real: the job's cancel, raised while the pass embeds its first picture, ends the pass
/// at the next asset — one picture embedded of three, no tag stage — and the job ends
/// `cancelled`.
#[test]
fn stop_ends_an_identify_pass_at_its_next_asset() {
    let dir = tempfile::tempdir().expect("tmp");
    let job: Arc<OnceLock<Arc<Job>>> = Arc::default();
    let stop = job.clone();
    let emb = hooked(move || stop.get().expect("the job").cancel());
    let (engine, cfg) = start(dir.path(), false, Models::fixed(Some(emb), None));
    scan(&engine, dir.path(), &["a.png", "b.png", "c.png"]);
    let ids: Vec<i64> = ids(&cfg).into_iter().map(|(id, _)| id).collect();
    let created = engine.jobs().create(
        "identify",
        "Identify 3 assets".into(),
        Origin::User,
        JobState::Queued,
        true,
    );
    job.set(created.clone()).ok();

    engine
        .writer()
        .run(Op::IdentifyIds {
            asset_ids: ids.clone(),
            set: crate::writer::IdentifySet::Named,
            job: Some(created.clone()),
        })
        .expect("the pass");
    assert_eq!(created.state(), JobState::Cancelled);
    assert_eq!(embedded(&cfg), 1, "the pass went on past its Stop");
    let r = reader(&cfg);
    for id in &ids {
        assert!(
            r.asset_tag_rows(*id).expect("tags").is_empty(),
            "the tag stage ran after Stop"
        );
    }
    assert_eq!(created.counts().1, 3, "the job knew what it had to do");
}

/// The job's counters move while the pass runs, asset by asset — not once at its end: when the
/// pass reaches its first picture, its two clips are already counted done.
#[test]
fn an_identify_jobs_counts_move_while_its_pass_runs() {
    let dir = tempfile::tempdir().expect("tmp");
    let job: Arc<OnceLock<Arc<Job>>> = Arc::default();
    let seen: Arc<OnceLock<(u64, u64)>> = Arc::default();
    let (j, s) = (job.clone(), seen.clone());
    let emb = hooked(move || {
        s.set(j.get().expect("the job").counts()).ok();
    });
    let (engine, cfg) = start(
        dir.path(),
        false,
        Models::fixed(Some(emb), Some(stub_clap("explosion"))),
    );
    scan(
        &engine,
        dir.path(),
        &["boom.wav", "bang.wav", "a.png", "b.png"],
    );
    let ids: Vec<i64> = ids(&cfg).into_iter().map(|(id, _)| id).collect();
    let created = engine.jobs().create(
        "identify",
        "Identify 4 assets".into(),
        Origin::User,
        JobState::Queued,
        true,
    );
    job.set(created.clone()).ok();
    engine
        .writer()
        .run(Op::IdentifyIds {
            asset_ids: ids,
            set: crate::writer::IdentifySet::Named,
            job: Some(created.clone()),
        })
        .expect("the pass");
    assert_eq!(
        seen.get().copied(),
        Some((2, 4)),
        "mid-pass, the clips were counted"
    );
    assert_eq!(created.state(), JobState::Done);
    assert_eq!(created.counts(), (4, 4));
}

/// Pause cuts a backlog pass short; resume starts it again, and it finishes the work.
#[test]
fn resume_starts_again_the_backlog_pass_a_pause_cut_short() {
    let dir = tempfile::tempdir().expect("tmp");
    let engine_slot: Arc<OnceLock<Engine>> = Arc::default();
    let slot = engine_slot.clone();
    // From inside the pass, as the person's click would arrive: on another thread, and the pass
    // carries on until it sees the pause.
    let emb = hooked(move || {
        let engine = slot.get().expect("the engine").clone();
        std::thread::spawn(move || engine.pause_identify().expect("pause"));
        let deadline = Instant::now() + Duration::from_secs(2);
        while !slot.get().unwrap().identify_shared().is_paused() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let (engine, cfg) = start(dir.path(), false, Models::fixed(Some(emb), None));
    engine_slot.set(engine.clone()).ok();
    scan(&engine, dir.path(), &["a.png", "b.png", "c.png"]);

    let first = engine
        .identify_backlog(Default::default())
        .expect("a backlog pass");
    let first = engine.jobs().get(&first.job_id).expect("the job");
    eventually("the paused pass to end", || first.state().is_terminal());
    assert_eq!(embedded(&cfg), 1, "the pass stopped at its next asset");
    assert!(engine.identify_progress().expect("progress").paused);

    let before = engine.jobs().list().len();
    engine.resume_identify().expect("resume");
    assert_eq!(
        engine.jobs().list().len(),
        before + 1,
        "a pass was started again"
    );
    eventually("the restarted pass to embed the rest", || {
        embedded(&cfg) == 3
    });
}
