//! The facets M35 and M39 added (v2 P8 Task 6; DATA-MODEL §14): measured where the file is
//! already open, and — for an asset measured before they existed — measured again by the idle
//! lane, and only by it. Real small files, the real writer, results read back through a read-only
//! connection.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lodestash_core::catalog::{AssetFacts, AssetMetrics, Catalog, CrawlRecord};

use crate::appraise::testkit::{write_obj, write_png, write_wav, OBJ_TRIANGLES};
use crate::appraise::Models;
use crate::writer::Op;
use crate::{Engine, EngineConfig, EngineStatus};

const FILES: [(&str, &str); 3] = [
    ("clip.wav", "audio"),
    ("wall.png", "image"),
    ("crate.obj", "model_3d"),
];

/// `wall.png`'s Unity `.meta`: imported linear (a mask, say), whatever its pixels are.
const WALL_META: &str = "fileFormatVersion: 2\nguid: 5f1e2d3c4b5a69788796a5b4c3d2e1f0\n\
                         TextureImporter:\n  mipmaps:\n    sRGBTexture: 0\n  textureType: 0\n";

/// A library of three real files, catalogued before the engine starts. `seed` runs on the
/// catalog with their ids, in [`FILES`]' order.
fn start(root: &Path, seed: impl FnOnce(&Catalog, &[i64])) -> (Engine, EngineConfig, Vec<i64>) {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let lib: PathBuf = root.join("lib");
    std::fs::create_dir_all(&lib).expect("lib");
    write_wav(&lib.join("clip.wav"));
    write_png(&lib.join("wall.png"));
    // The picture is in a Unity project: its import settings say how it is sampled.
    std::fs::write(lib.join("wall.png.meta"), WALL_META).expect("meta");
    write_obj(&lib.join("crate.obj"));
    let ids = {
        let mut cat = Catalog::open(&cfg.catalog).expect("catalog");
        cat.seed_media_types().expect("media types");
        let src = cat
            .upsert_import_source("lib", &lib.to_string_lossy(), "folder")
            .expect("library");
        let records: Vec<CrawlRecord> = FILES
            .iter()
            .map(|(name, media)| CrawlRecord {
                rel_path: (*name).into(),
                name: (*name).into(),
                media_type: (*media).into(),
                size_bytes: 1,
                mtime: 1,
                workspace_rel: None,
                content_hash: None,
            })
            .collect();
        cat.record_crawl(src, None, &records).expect("crawl");
        let found = cat.entries_for_source(src).expect("entries");
        let ids: Vec<i64> = FILES
            .iter()
            .map(|(name, _)| found.iter().find(|a| a.rel_path == *name).unwrap().asset_id)
            .collect();
        seed(&cat, &ids);
        ids
    };
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(5)),
        EngineStatus::Ready
    );
    (engine, cfg, ids)
}

fn facts(cfg: &EngineConfig, ids: &[i64]) -> Vec<AssetFacts> {
    Catalog::open_reader(&cfg.catalog)
        .expect("reader")
        .asset_summaries_with_trash(ids)
        .expect("summaries")
        .into_iter()
        .map(|row| row.facts)
        .collect()
}

/// What each of the three files measures as.
fn measured() -> Vec<AssetFacts> {
    vec![
        AssetFacts {
            sample_rate_hz: Some(48_000),
            channels: Some(1),
            ..Default::default()
        },
        AssetFacts {
            pixel_format: Some("rgba8".into()),
            color_space: Some("linear".into()),
            ..Default::default()
        },
        AssetFacts {
            material_count: Some(0),
            bone_count: Some(0),
            ..Default::default()
        },
    ]
}

/// A freshly scanned file gets all of its facets in the one measurement it gets anyway.
#[test]
fn a_new_file_is_measured_for_every_facet_at_once() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg, ids) = start(dir.path(), |_, _| {});
    assert_eq!(facts(&cfg, &ids), vec![AssetFacts::default(); 3]);

    engine.writer().run(Op::IdleTurn).expect("an idle turn");

    assert_eq!(facts(&cfg, &ids), measured());
    // The older facets come from the same look.
    let rows = Catalog::open_reader(&cfg.catalog)
        .expect("reader")
        .asset_summaries_with_trash(&ids)
        .expect("summaries");
    assert_eq!(rows[0].metrics.duration_ms, Some(1000), "the clip's length");
    assert_eq!(rows[1].metrics.width_px, Some(16));
    assert_eq!(rows[2].metrics.tri_count, Some(OBJ_TRIANGLES));
}

/// An asset measured before these facets existed is measured again — lazily, by the idle lane.
/// A kick does not: pressing Identify is not the moment to re-read an already measured library.
#[test]
fn an_asset_measured_by_an_older_build_is_remeasured_by_the_idle_lane_and_not_by_a_kick() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg, ids) = start(dir.path(), |cat, ids| {
        // As an older build left them: measured for the four facets it knew, nothing queued.
        for id in ids {
            cat.set_metrics(
                *id,
                AssetMetrics {
                    tri_count: Some(7),
                    ..Default::default()
                },
            )
            .expect("measured");
        }
    });
    // `set_metrics` stamps this build's version; M35 leaves an existing row at 0.
    rusqlite::Connection::open(&cfg.catalog)
        .expect("raw")
        .execute("UPDATE asset SET metrics_version = 0", [])
        .expect("as migrated");
    let none = vec![AssetFacts::default(); 3];
    assert_eq!(facts(&cfg, &ids), none);

    engine.writer().run(Op::IdentifyAll).expect("a kick");
    assert_eq!(facts(&cfg, &ids), none, "a kick re-measured the library");

    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    assert_eq!(facts(&cfg, &ids), measured());

    // Once: the next turn finds nothing behind.
    let behind = |cfg: &EngineConfig| -> i64 {
        rusqlite::Connection::open(&cfg.catalog)
            .expect("raw")
            .query_row(
                "SELECT COUNT(*) FROM asset WHERE metrics_version = 0",
                [],
                |r| r.get(0),
            )
            .expect("count")
    };
    assert_eq!(behind(&cfg), 0);
}

/// M39: an asset an M35 build measured is behind again — the model and the picture are read once
/// more, by the idle lane, for their bones and colour space; the sound has nothing new and is not.
/// The `.meta` it read is left as it was.
#[test]
fn an_asset_measured_for_m35_is_remeasured_for_bones_and_color_space_but_a_sound_is_not() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg, ids) = start(dir.path(), |_, _| {});
    engine.writer().run(Op::IdleTurn).expect("measured");
    // As an M35 build left them: its four facets, M39's two unknown, version 1.
    let raw = rusqlite::Connection::open(&cfg.catalog).expect("raw");
    raw.execute(
        "UPDATE asset SET bone_count = NULL, color_space = NULL, metrics_version = 1",
        [],
    )
    .expect("as an M35 build measured");
    let meta = dir.path().join("lib").join("wall.png.meta");
    let meta_before = std::fs::read(&meta).expect("meta");

    engine.writer().run(Op::IdentifyAll).expect("a kick");
    assert_eq!(
        facts(&cfg, &ids[1..])[0].color_space,
        None,
        "a kick re-measured"
    );

    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    assert_eq!(facts(&cfg, &ids), measured());
    let version = |id: i64| -> i64 {
        raw.query_row(
            "SELECT metrics_version FROM asset WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .expect("version")
    };
    assert_eq!(
        ids.iter().map(|id| version(*id)).collect::<Vec<_>>(),
        [1, 2, 2],
        "the sound was not read again"
    );
    assert_eq!(std::fs::read(&meta).expect("meta"), meta_before);
}

/// A re-measure that cannot read its file is a `metrics` failure like any other: recorded, what
/// was measured before kept, and not tried again on the next turn.
#[test]
fn a_remeasure_that_fails_is_recorded_and_keeps_what_was_measured() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg, ids) = start(dir.path(), |cat, ids| {
        for id in ids {
            cat.set_metrics(
                *id,
                AssetMetrics {
                    width_px: Some(640),
                    ..Default::default()
                },
            )
            .expect("measured");
        }
    });
    rusqlite::Connection::open(&cfg.catalog)
        .expect("raw")
        .execute("UPDATE asset SET metrics_version = 0", [])
        .expect("as migrated");
    std::fs::write(dir.path().join("lib").join("wall.png"), b"not a png").expect("corrupt");

    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    engine.writer().run(Op::IdleTurn).expect("and another");

    let reader = Catalog::open_reader(&cfg.catalog).expect("reader");
    let picture = ids[1];
    let failures = reader.stage_failures_of(picture).expect("failures");
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(
        (
            failures[0].stage.as_str(),
            failures[0].kind.as_str(),
            failures[0].attempts
        ),
        ("metrics", "unreadable", 1)
    );
    let row = &reader
        .asset_summaries_with_trash(&[picture])
        .expect("summary")[0];
    assert_eq!(row.metrics.width_px, Some(640), "what it had is kept");
    assert_eq!(row.facts, AssetFacts::default());
    // The other two were re-measured.
    assert_eq!(
        facts(&cfg, &[ids[0], ids[2]]),
        [measured()[0].clone(), measured()[2].clone()]
    );
}
