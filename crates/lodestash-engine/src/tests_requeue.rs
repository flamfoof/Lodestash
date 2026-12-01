//! KANBAN R15 (ADR-0045) through the real writer: a model id change, or a first SigLIP install,
//! re-does the library at the lane's pace — every asset of that space gets the new model's vector
//! and zero-shot tags, the old vectors go as they are replaced, a person's and an agent's tags
//! stay, Settings' model row says so while it lasts, and the lane still backs off when someone
//! asks. Embedders are stand-ins ([`crate::appraise::testkit`]); each engine has its own temp dir.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lodestash_core::catalog::CrawlRecord;
use lodestash_protocol::dto::{NoInput, TagAssetsArgs};
use lodestash_protocol::{Caller, Operations};

use crate::appraise::testkit::{
    counting_clap, counting_siglip, slow_siglip_named, write_obj, write_png, write_wav,
};
use crate::appraise::{Models, SharedEmbedder};
use crate::types::PersistBatch;
use crate::writer::Op;
use crate::{Engine, EngineConfig, EngineStatus};

const ZERO_SHOT: &str = "ai:siglip-zeroshot";

fn config(root: &Path) -> EngineConfig {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = true;
            c.watch_sources = false;
        })
        .expect("seed the config");
    cfg
}

/// Start an engine on `cfg`, trying again while a previous one's writer still holds the
/// catalog's lock (it lets go as its thread ends, a moment after the handle is dropped).
fn start(cfg: &EngineConfig, models: Models) -> Engine {
    for _ in 0..100 {
        let engine = Engine::start_with(cfg.clone(), models.clone());
        match engine.wait_settled(crate::START_UP_BOUND) {
            EngineStatus::Ready => return engine,
            EngineStatus::Failed { code, .. } if code == "catalog_locked" => {
                drop(engine);
                std::thread::sleep(Duration::from_millis(100));
            }
            other => panic!("the engine did not start: {other:?}"),
        }
    }
    panic!("the catalog's lock was never released");
}

fn lib(root: &Path) -> std::path::PathBuf {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).expect("lib");
    lib
}

/// Scan `files` — `(name, media type)`, already written under `<root>/lib` — as a crawl would.
fn scan(engine: &Engine, root: &Path, files: &[(&str, &str)]) {
    let records = files
        .iter()
        .map(|(name, media_type)| CrawlRecord {
            rel_path: (*name).into(),
            name: (*name).into(),
            media_type: (*media_type).into(),
            size_bytes: 1,
            mtime: 1,
            workspace_rel: None,
            content_hash: None,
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

/// A raw connection to read results through (and, with no engine open, to write a library's
/// past into).
fn raw(cfg: &EngineConfig) -> rusqlite::Connection {
    rusqlite::Connection::open(&cfg.catalog).expect("raw")
}

fn id_of(cfg: &EngineConfig, name: &str) -> i64 {
    raw(cfg)
        .query_row("SELECT id FROM asset WHERE name = ?1", [name], |r| r.get(0))
        .unwrap_or_else(|_| panic!("{name} is not in the catalog"))
}

/// One number from the catalog.
fn count(cfg: &EngineConfig, sql: &str) -> i64 {
    raw(cfg)
        .query_row(sql, [], |r| r.get(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

/// The `(source, value)` of every tag on an asset, sorted.
fn tags(cfg: &EngineConfig, id: i64) -> Vec<(String, String)> {
    let conn = raw(cfg);
    let mut stmt = conn
        .prepare(
            "SELECT at.source, t.name FROM asset_tag at JOIN tag t ON t.id = at.tag_id
              WHERE at.asset_id = ?1 ORDER BY 1, 2",
        )
        .expect("prep");
    let rows = stmt
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("tags");
    rows.map(|r| r.expect("row")).collect()
}

/// Wait for `done`, at most `bound` — which each caller declares the reason for.
fn eventually_within(what: &str, bound: Duration, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + bound;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The siglip row's re-index count in Settings (`models_status`).
fn reindexing(engine: &Engine) -> Option<u64> {
    Operations::models_status(engine, &Caller::Ui, NoInput {})
        .expect("models_status")
        .models
        .into_iter()
        .find(|m| m.id == "siglip")
        .expect("the siglip row")
        .reindexing
}

/// The model the visual space was last re-queued for.
fn requeued_for(cfg: &EngineConfig) -> Option<String> {
    use rusqlite::OptionalExtension;
    raw(cfg)
        .query_row(
            "SELECT value FROM catalog_meta WHERE key = 'requeued:visual'",
            [],
            |r| r.get(0),
        )
        .optional()
        .expect("catalog_meta")
}

/// A tag as a person or an agent leaves it, written with no engine open.
fn put_tag(cfg: &EngineConfig, id: i64, name: &str, source: &str) {
    let conn = raw(cfg);
    conn.execute(
        "INSERT OR IGNORE INTO tag (name, norm_name, namespace) VALUES (?1, ?1, 'free')",
        [name],
    )
    .expect("tag");
    conn.execute(
        "INSERT INTO asset_tag (asset_id, tag_id, source, confidence, model_id, created_at)
         SELECT ?1, id, ?2, NULL, NULL, 0 FROM tag WHERE norm_name = ?3",
        rusqlite::params![id, source, name],
    )
    .expect("asset_tag");
}

/// A model id change — an update that ships another SigLIP — re-does every asset of the visual
/// space, pictures and models alike, at the lane's pace: each gets the new model's vector (the old
/// one replaced, not kept beside it) and each picture the new model's zero-shot tags. The audio
/// space, whose model did not change, is not touched. A person's and an agent's tags survive,
/// Settings' model row says "re-indexing" while it lasts, and the walk runs once.
///
/// Waits are declared: the first library's appraisal and the re-index each at most 10 s (stand-in
/// encoders, a handful of assets, a debug build — two clip decodes are ~1 s of it).
#[test]
fn a_model_id_change_redoes_every_asset_of_its_space_and_keeps_human_and_agent_tags() {
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = config(dir.path());
    let pictures = ["wall_0.png", "wall_1.png", "wall_2.png"];
    for p in pictures {
        write_png(&lib(dir.path()).join(p));
    }
    write_obj(&lib(dir.path()).join("rock.obj"));
    write_wav(&lib(dir.path()).join("rain.wav"));
    let files: Vec<(&str, &str)> = pictures
        .iter()
        .map(|p| (*p, "image"))
        .chain([("rock.obj", "model_3d"), ("rain.wav", "audio")])
        .collect();

    // The library as the old model left it: everything identified, nobody waiting.
    let old = counting_siglip("siglip-a");
    let clap_a = counting_clap("stub-clap", "rain");
    let engine = start(
        &cfg,
        Models::fixed(Some(old.clone() as SharedEmbedder), Some(clap_a)),
    );
    engine.activity().set_quiet_after(Duration::ZERO);
    scan(&engine, dir.path(), &files);
    let identified = |model: &str| {
        let visual = count(
            &cfg,
            &format!("SELECT COUNT(*) FROM asset_embedding WHERE model_id = '{model}'"),
        );
        let zero_shot = count(
            &cfg,
            &format!(
                "SELECT COUNT(DISTINCT asset_id) FROM asset_tag
                  WHERE source = '{ZERO_SHOT}' AND model_id = '{model}-zeroshot'"
            ),
        );
        visual == 4 && zero_shot == 3
    };
    eventually_within("the old model's library", Duration::from_secs(10), || {
        identified("siglip-a")
            && count(
                &cfg,
                "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'stub-clap'",
            ) == 1
    });
    assert_eq!(
        requeued_for(&cfg).as_deref(),
        Some("siglip-a"),
        "a first library is walked once for its model too"
    );
    assert_eq!(
        reindexing(&engine),
        None,
        "nothing was re-done: a fresh library is no re-index"
    );
    drop(engine);

    // A person's tag and an agent's on a picture, a person's on the model.
    let (wall, rock, rain) = (
        id_of(&cfg, "wall_0.png"),
        id_of(&cfg, "rock.obj"),
        id_of(&cfg, "rain.wav"),
    );
    put_tag(&cfg, wall, "mine", "manual");
    put_tag(&cfg, wall, "theirs", "ai:codex");
    put_tag(&cfg, rock, "boulder", "manual");
    let rain_vector: Vec<u8> = raw(&cfg)
        .query_row(
            "SELECT embedding FROM asset_embedding WHERE asset_id = ?1",
            [rain],
            |r| r.get(0),
        )
        .expect("the clip's vector");

    // The update: another SigLIP. Someone is using the app, so the lane is polite — one turn, and
    // Settings says what is being re-done.
    let new = counting_siglip("siglip-b");
    let clap_b = counting_clap("stub-clap", "rain");
    let engine = start(
        &cfg,
        Models::fixed(Some(new.clone() as SharedEmbedder), Some(clap_b.clone())),
    );
    engine.activity().set_quiet_after(Duration::from_secs(3600));
    engine.note_request("query_assets", false);
    engine.writer().run(Op::IdleTurn).expect("one idle turn");
    let owed = reindexing(&engine);
    assert!(
        owed.is_some_and(|n| n >= 1),
        "Settings did not say the library is being re-done: {owed:?}"
    );

    // Nobody now: the lane hurries through it.
    engine.activity().set_quiet_after(Duration::ZERO);
    eventually_within("the new model's library", Duration::from_secs(10), || {
        identified("siglip-b") && reindexing(&engine).is_none()
    });
    assert_eq!(
        count(
            &cfg,
            "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'siglip-a'"
        ),
        0,
        "the old model's vectors were kept beside the new ones"
    );
    assert_eq!(
        count(
            &cfg,
            &format!(
                "SELECT COUNT(*) FROM asset_tag
                  WHERE source = '{ZERO_SHOT}' AND model_id <> 'siglip-b-zeroshot'"
            )
        ),
        0,
        "an old zero-shot tag is left"
    );
    // One encode a picture (ADR-0043), and the model's four views.
    assert_eq!(new.images.load(Ordering::SeqCst), 3 + 4);
    // The audio space's model did not change: its clip was not touched.
    assert_eq!(
        clap_b.clips.load(Ordering::SeqCst),
        0,
        "the clip was re-encoded"
    );
    let rain_after: Vec<u8> = raw(&cfg)
        .query_row(
            "SELECT embedding FROM asset_embedding WHERE asset_id = ?1 AND model_id = 'stub-clap'",
            [rain],
            |r| r.get(0),
        )
        .expect("the clip's vector");
    assert_eq!(rain_after, rain_vector);

    // Provenance: the person's and the agent's tags are as they were.
    let on_wall = tags(&cfg, wall);
    for kept in [("manual", "mine"), ("ai:codex", "theirs")] {
        assert!(
            on_wall.contains(&(kept.0.to_string(), kept.1.to_string())),
            "{kept:?} is gone: {on_wall:?}"
        );
    }
    assert!(tags(&cfg, rock).contains(&("manual".to_string(), "boulder".to_string())));
    assert_eq!(
        count(
            &cfg,
            "SELECT COUNT(*) FROM asset WHERE name LIKE 'wall_%' AND status = 'identified'"
        ),
        3,
        "the pictures did not cycle back to identified"
    );

    // Walked once for this model: the catalog remembers it, so a restart walks nothing.
    assert_eq!(requeued_for(&cfg).as_deref(), Some("siglip-b"));
}

/// A first SigLIP install over a library identified without it (tagged by file name): the
/// pictures are re-tagged — the zero-shot's tags beside the file name's — and nothing a person
/// added is lost. The install finishes while the app runs (R4's `models::installs`); a first
/// vector replaces nothing, so before R15 these pictures were never zero-shot tagged.
///
/// Declared wait: the re-tag, at most 10 s (stand-in encoder, two pictures, a debug build).
#[test]
fn a_first_siglip_install_retags_pictures_tagged_by_name() {
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = config(dir.path());
    let installed = Arc::new(AtomicBool::new(false));
    // A stand-in whose pictures land on a label (their colour's), so the zero-shot says something.
    let siglip: SharedEmbedder = counting_siglip("stub-siglip");
    let models = {
        let installed = installed.clone();
        Models::resolving(
            move || installed.load(Ordering::SeqCst).then(|| siglip.clone()),
            || None,
        )
    };
    let engine = start(&cfg, models);
    for p in ["wall.png", "crate.png"] {
        write_png(&lib(dir.path()).join(p));
    }
    scan(
        &engine,
        dir.path(),
        &[("wall.png", "image"), ("crate.png", "image")],
    );
    // ✦ Identify with no model: the file name's tags, and no vector.
    engine.writer().run(Op::IdentifyAll).expect("identify all");
    let wall = id_of(&cfg, "wall.png");
    assert!(tags(&cfg, wall).contains(&("ai:filename".to_string(), "wall".to_string())));
    Operations::tag_assets(
        &engine,
        &Caller::Ui,
        TagAssetsArgs {
            asset_ids: vec![wall],
            namespace: "free".into(),
            value: "favourite".into(),
        },
    )
    .expect("a person's tag");
    assert_eq!(
        count(
            &cfg,
            &format!("SELECT COUNT(*) FROM asset_tag WHERE source = '{ZERO_SHOT}'")
        ),
        0
    );

    // SigLIP is installed while the app runs.
    installed.store(true, Ordering::SeqCst);
    crate::models::installed_now();
    engine.activity().set_quiet_after(Duration::ZERO);
    eventually_within(
        "the pictures' zero-shot tags",
        Duration::from_secs(10),
        || {
            count(
                &cfg,
                &format!(
                    "SELECT COUNT(DISTINCT asset_id) FROM asset_tag WHERE source = '{ZERO_SHOT}'"
                ),
            ) == 2
        },
    );
    let on_wall = tags(&cfg, wall);
    assert!(
        on_wall.contains(&("ai:filename".to_string(), "wall".to_string())),
        "the file name's tag went: {on_wall:?}"
    );
    assert!(
        on_wall.contains(&("manual".to_string(), "favourite".to_string())),
        "the person's tag went: {on_wall:?}"
    );
    assert_eq!(
        count(
            &cfg,
            "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'stub-siglip'"
        ),
        2
    );
}

/// `pictures` pictures, scanned with no model and then given, with no engine open, what an old
/// model left: each its `siglip-old` vector, every flag lowered.
fn old_library(cfg: &EngineConfig, root: &Path, pictures: usize) {
    let names: Vec<String> = (0..pictures).map(|i| format!("p_{i:03}.png")).collect();
    for name in &names {
        write_png(&lib(root).join(name));
    }
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "image")).collect();
    let engine = start(cfg, Models::fixed(None, None));
    scan(&engine, root, &files);
    drop(engine);
    let mut conn = raw(cfg);
    let tx = conn.transaction().expect("tx");
    tx.execute(
        "INSERT INTO asset_embedding
            (asset_id, model_id, modality, dim, media_type_id, source_id, embedding, created_at)
         SELECT id, 'siglip-old', 'image', 1, media_type_id, source_id, X'0000803F', 0
           FROM asset",
        [],
    )
    .expect("old vectors");
    tx.execute(
        "UPDATE asset SET embedding_dirty = 0, tags_dirty = 0, metrics_dirty = 0",
        [],
    )
    .expect("finished");
    tx.commit().expect("commit");
}

/// With auto-identify off the lane re-queues nothing — the person keeps identification in their
/// hands — and the next ✦ does it: the kick walks the library for its model before its pass, so
/// a model update is picked up by the first identify the person asks for, whatever its scope.
#[test]
fn with_auto_identify_off_the_next_kick_requeues_for_the_new_model() {
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = config(dir.path());
    cfg.open_config()
        .update(|c| c.auto_identify = false)
        .expect("auto-identify off");
    old_library(&cfg, dir.path(), 3);
    let engine = start(
        &cfg,
        Models::fixed(Some(counting_siglip("siglip-new") as SharedEmbedder), None),
    );
    engine.activity().set_quiet_after(Duration::ZERO);
    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    assert_eq!(
        requeued_for(&cfg),
        None,
        "the lane re-queued with auto-identify off"
    );

    // A per-card ✦ is a pass over the whole backlog, its card first (AI-PIPELINE §2.2): with the
    // walk before it, that backlog is the library the new model must re-do.
    let one = id_of(&cfg, "p_000.png");
    engine
        .writer()
        .run(Op::IdentifyOne { asset_id: one })
        .expect("a per-card ✦");
    assert_eq!(requeued_for(&cfg).as_deref(), Some("siglip-new"));
    assert_eq!(
        count(
            &cfg,
            "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'siglip-new'"
        ),
        3,
        "the library has the new model's vectors"
    );
    assert_eq!(
        count(
            &cfg,
            "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'siglip-old'"
        ),
        0
    );
}

/// KANBAN R10's pace holds for a re-index (ADR-0042): a model change queues 300 pictures, the
/// lane hurries through them while nobody asks, and the first request stops its slice at the next
/// asset and puts it back on the polite duty cycle.
///
/// Declared waits: the brisk lane's first slice (at most 20 s), its next one (at most 10 s after
/// it), then the two looks after someone asks (half a second, then two more) — R10's own test, on
/// a re-queued library. Hurrying is told by the slices' size and spacing, not by how soon the
/// first lands, which a loaded machine stretches (KANBAN R16; `tests_appraise` says more).
#[test]
fn a_reindex_hurries_while_nobody_asks_and_backs_off_when_someone_does() {
    const PICTURES: usize = 300;
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = config(dir.path());
    old_library(&cfg, dir.path(), PICTURES);

    let engine = start(
        &cfg,
        Models::fixed(
            Some(slow_siglip_named("siglip-new", Duration::from_millis(10))),
            None,
        ),
    );
    let vectors = || -> usize {
        count(
            &cfg,
            "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'siglip-new'",
        ) as usize
    };
    // Nobody: the lane re-queues and hurries. Polite, it stores a slice of eight in a turn every
    // four seconds: no single step of the count is more than eight, and four more turns (twelve
    // seconds at least) come before it has stored another 32.
    engine.activity().set_quiet_after(Duration::ZERO);
    let brisk_slice = |bound: Duration, what: &str| {
        let mut last = vectors();
        eventually_within(what, bound, || {
            let now = vectors();
            let step = now - last;
            last = now;
            step > 8
        });
    };
    brisk_slice(Duration::from_secs(20), "a slice larger than a polite one");
    brisk_slice(
        Duration::from_secs(10),
        "the next brisk slice, sooner than four polite turns",
    );

    // Someone asks something.
    engine.activity().set_quiet_after(Duration::from_secs(3600));
    engine.note_request("query_assets", false);
    let at_request = vectors();
    std::thread::sleep(Duration::from_millis(500));
    let settled = vectors();
    std::thread::sleep(Duration::from_secs(2));
    let later = vectors();
    assert!(
        settled - at_request <= 32,
        "the slice in flight did not stop at its next asset: {at_request} → {settled} in 0.5 s"
    );
    assert!(
        later - settled <= 8,
        "the lane kept hurrying once someone asked: {settled} → {later} in 2 s"
    );
    assert!(
        later < PICTURES,
        "everything was re-done: nothing was slowed"
    );
    assert_eq!(
        count(
            &cfg,
            "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'siglip-old'"
        ) as usize,
        PICTURES - later,
        "an old vector went before its new one came, or stayed after"
    );
}
