//! KANBAN R18 through the real writer: the *Auto-identify new files* switch reaches the background
//! lane at its next working turn, both ways, with no restart. Embedders are stand-ins
//! ([`crate::appraise::testkit`]) — no model is loaded — and each engine has its own temp dir.

use std::path::Path;
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, CatalogReader, CrawlRecord};

use crate::appraise::testkit::{stub_siglip, write_png};
use crate::appraise::Models;
use crate::types::PersistBatch;
use crate::writer::Op;
use crate::{Engine, EngineConfig, EngineStatus};

/// An engine under `root` with a stand-in SigLIP, and auto-identify as asked. The source watch
/// is off: these tests say when a scan happens.
fn engine(root: &Path, auto_identify: bool) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = auto_identify;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let engine = Engine::start_with(cfg.clone(), Models::fixed(Some(stub_siglip()), None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    (engine, cfg)
}

/// Write `name` under `<root>/lib` and scan it, as a crawl would.
fn add_png(engine: &Engine, root: &Path, name: &str) {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).expect("lib");
    write_png(&lib.join(name));
    engine
        .writer()
        .run(Op::PersistScan {
            batches: vec![PersistBatch {
                root: lib.to_string_lossy().into_owned(),
                name: "lib".into(),
                excludes_json: None,
                records: vec![CrawlRecord {
                    rel_path: name.into(),
                    name: name.into(),
                    media_type: "image".into(),
                    size_bytes: 1,
                    mtime: 1,
                    workspace_rel: None,
                    content_hash: None,
                }],
            }],
            packs: Vec::new(),
        })
        .expect("scan");
}

fn reader(cfg: &EngineConfig) -> CatalogReader {
    Catalog::open_reader(&cfg.catalog).expect("reader")
}

/// Has `name` a vector yet?
fn embedded(cfg: &EngineConfig, name: &str) -> bool {
    let r = reader(cfg);
    let source = r.source_infos().expect("sources")[0].id;
    let id = r
        .entries_for_source(source)
        .expect("entries")
        .into_iter()
        .find(|a| a.rel_path == name)
        .unwrap_or_else(|| panic!("{name} is not in the catalog"))
        .asset_id;
    r.embedding_of(id).expect("embedding").is_some()
}

/// Wait for `done`, at most 4 s: a slice the lane sent to its worker lands a moment after the
/// turn that sent it.
fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(4);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Switched **on** while the app runs: the lane resolves its models at its next turn and
/// identifies. Before R18 it read the switch only at start, so it went on measuring.
#[test]
fn switching_auto_identify_on_starts_the_lane_without_a_restart() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = engine(dir.path(), false);
    add_png(&engine, dir.path(), "rock.png");
    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    engine.writer().run(Op::IdleTurn).expect("and another");
    assert!(!embedded(&cfg, "rock.png"), "embedded with the switch off");

    engine
        .config_store()
        .update(|c| c.auto_identify = true)
        .expect("switch on");
    engine.writer().run(Op::IdleTurn).expect("the next turn");
    eventually("the picture's vector", || embedded(&cfg, "rock.png"));
}

/// Switched **off** while the app runs: from the lane's next turn nothing new is identified,
/// though it still measures — and switched on again, it picks up where it left off.
#[test]
fn switching_auto_identify_off_stops_the_lane_at_its_next_turn() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = engine(dir.path(), true);
    add_png(&engine, dir.path(), "first.png");
    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    eventually("the first picture's vector", || embedded(&cfg, "first.png"));

    engine
        .config_store()
        .update(|c| c.auto_identify = false)
        .expect("switch off");
    add_png(&engine, dir.path(), "second.png");
    for _ in 0..3 {
        engine.writer().run(Op::IdleTurn).expect("an idle turn");
    }
    // Long enough for a slice sent by any of those turns to have landed.
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !embedded(&cfg, "second.png"),
        "the lane identified after the switch went off"
    );

    engine
        .config_store()
        .update(|c| c.auto_identify = true)
        .expect("switch on again");
    engine.writer().run(Op::IdleTurn).expect("the next turn");
    eventually("the second picture's vector", || {
        embedded(&cfg, "second.png")
    });
}
