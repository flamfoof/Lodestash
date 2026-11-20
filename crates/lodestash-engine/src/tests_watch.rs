//! Watching a library folder (DATA-MODEL §6, INGESTION §1 "Watching"): a file dropped into a
//! watched folder is indexed without anyone asking — and how long that takes.
//!
//! **Declared time bounds.** These tests wait on a real filesystem watcher, so they are slower
//! than the 5 s rule allows without a reason, and this is the reason: the watcher waits for the
//! folder to be quiet for [`QUIET`] (2 s) before it signals, and the writer looks for the signal
//! on its idle tick (1 s). Each wait below is bounded by [`BOUND`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lodestash_core::catalog::Catalog;

use crate::appraise::testkit::write_png;
use crate::appraise::Models;
use crate::types::PersistBatch;
use crate::writer::Op;
use crate::{Engine, EngineConfig, EngineStatus};

/// The watcher's quiet period (`writer::rebuild_watch`).
const QUIET: Duration = Duration::from_secs(2);
/// The longest a dropped file may take to be indexed on an idle engine: the quiet period, two
/// idle ticks, and room for the crawl on a loaded test machine.
const BOUND: Duration = Duration::from_secs(10);

fn start(root: &Path, watch_sources: bool) -> (Engine, EngineConfig, PathBuf) {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = watch_sources;
        })
        .expect("seed the config");
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).expect("lib");
    write_png(&lib.join("first.png"));
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(5)),
        EngineStatus::Ready
    );
    // The library is added the way `add_source` adds it: a crawl, persisted on the writer.
    let crawled = crate::scan::crawl_source(0, &lib, &[], &Default::default());
    engine
        .writer()
        .run(Op::PersistScan {
            batches: vec![PersistBatch {
                root: lib.to_string_lossy().into_owned(),
                name: "lib".into(),
                excludes_json: None,
                records: crate::persist::crawl_records(crawled.entries.iter().map(|(_, f)| f)),
            }],
            packs: Vec::new(),
        })
        .expect("scan");
    assert_eq!(names(&cfg), ["first.png"]);
    (engine, cfg, lib)
}

/// The catalogued files of the one library, by relative path.
fn names(cfg: &EngineConfig) -> Vec<String> {
    let r = Catalog::open_reader(&cfg.catalog).expect("reader");
    let source = r.source_infos().expect("sources")[0].id;
    let mut names: Vec<String> = r
        .entries_for_source(source)
        .expect("entries")
        .into_iter()
        .map(|a| a.rel_path)
        .collect();
    names.sort();
    names
}

/// Wait until `name` is catalogued; how long it took. Panics past [`BOUND`].
fn indexed_within_bound(cfg: &EngineConfig, name: &str) -> Duration {
    let started = Instant::now();
    loop {
        if names(cfg).iter().any(|n| n == name) {
            return started.elapsed();
        }
        assert!(
            started.elapsed() < BOUND,
            "{name} was not indexed within {BOUND:?} of being dropped into a watched folder"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The contract: on an idle engine that is watching, a dropped file is in the catalog a few
/// seconds later — after the quiet period, never before it.
#[test]
fn a_file_dropped_into_a_watched_library_is_indexed_within_the_bound() {
    let dir = tempfile::tempdir().expect("tmp");
    let (_engine, cfg, lib) = start(dir.path(), true);
    // Let the look that follows arming the watch go by (two idle ticks), so what is measured
    // below is the watcher's own signal.
    std::thread::sleep(Duration::from_millis(2500));

    write_png(&lib.join("dropped.png"));
    let took = indexed_within_bound(&cfg, "dropped.png");

    assert!(
        took >= QUIET - Duration::from_millis(300),
        "indexed after {took:?}: the watcher is meant to wait for the folder to go quiet"
    );
}

/// A file dropped the moment a scan is reported done is not lost. The scan's answer used to be
/// sent before the watch was armed, so a file landing between the two was seen by neither the
/// crawl nor the watcher, and stayed out of the catalog until something else in the folder
/// changed — this test failed about one run in five. The watch is armed before the answer, and
/// arming is followed by one look at the folders.
#[test]
fn a_file_dropped_as_the_scan_finishes_is_not_lost() {
    for round in 0..3 {
        let dir = tempfile::tempdir().expect("tmp");
        let (_engine, cfg, lib) = start(dir.path(), true);
        // `start` returns as soon as the scan's write is answered.
        let name = format!("at_once_{round}.png");
        write_png(&lib.join(&name));
        indexed_within_bound(&cfg, &name);
    }
}

/// Switching **Watch library folders** on in Settings takes effect while the app runs. It used
/// to be read once, when the writer started: turned on later, nothing watched until the next
/// restart (or the next scan, which happened to re-arm it) — a dropped file simply never
/// appeared. Turning it on also looks once, for what changed while nobody was watching.
#[test]
fn switching_watching_on_while_running_starts_watching() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg, lib) = start(dir.path(), false);
    // Dropped while not watching: nobody notices…
    write_png(&lib.join("while_off.png"));
    std::thread::sleep(QUIET + Duration::from_millis(1500));
    assert_eq!(names(&cfg), ["first.png"], "indexed with watching off");

    engine
        .config_store()
        .update(|c| c.watch_sources = true)
        .expect("switch watching on");

    // …until watching is switched on, which catches up,
    indexed_within_bound(&cfg, "while_off.png");
    // and from then on the folder is followed.
    write_png(&lib.join("after_on.png"));
    indexed_within_bound(&cfg, "after_on.png");

    // Switched off again, it stops.
    engine
        .config_store()
        .update(|c| c.watch_sources = false)
        .expect("switch watching off");
    std::thread::sleep(Duration::from_millis(1500)); // two idle ticks: the switch is seen
    write_png(&lib.join("after_off.png"));
    std::thread::sleep(QUIET + Duration::from_millis(1500));
    assert!(
        !names(&cfg).iter().any(|n| n == "after_off.png"),
        "still watching after it was switched off"
    );
}
