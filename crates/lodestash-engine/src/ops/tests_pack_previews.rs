//! P7 pack previews: a model entry drawn out of its archive before extraction, with the picture
//! preview's caps discipline; a prefab or a script saying why it has none; and each picture
//! entry's import colour space (M40) — kept when a pack is read, caught up in the idle lane for a
//! pack read before, served on `PackEntry` and as an in-pack asset's `stats.color_space`. Every
//! engine lives in a temp dir with its own config; every archive is written there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, PackageEntryRecord};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError, Caller, Operations};

use crate::appraise::Models;
use crate::writer::Op;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;

/// One triangle, ASCII FBX 7.4 — what an `.fbx` entry may hold.
const TRIANGLE_FBX: &str = "; FBX 7.4.0 project file
FBXHeaderExtension:  {
\tFBXHeaderVersion: 1003
\tFBXVersion: 7400
}
Objects:  {
\tGeometry: 100, \"Geometry::Tri\", \"Mesh\" {
\t\tVertices: *9 {
\t\t\ta: 0,0,0,1,0,0,0,1,0
\t\t}
\t\tPolygonVertexIndex: *3 {
\t\t\ta: 0,1,-3
\t\t}
\t\tGeometryVersion: 124
\t}
\tModel: 200, \"Model::Tri\", \"Mesh\" {
\t\tVersion: 232
\t}
}
Connections:  {
\tC: \"OO\",200,0
\tC: \"OO\",100,200
}
";

const OBJ_QUAD: &[u8] = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n";

fn g(c: char) -> String {
    c.to_string().repeat(32)
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([90, 120, 60, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode");
    out.into_inner()
}

fn texture_meta(srgb: u8, normal: bool) -> String {
    format!(
        "fileFormatVersion: 2\nTextureImporter:\n  sRGBTexture: {srgb}\n  textureType: {}\n",
        if normal { 1 } else { 0 }
    )
}

/// Write `files` — `(guid char, Assets/-relative path, bytes, its asset.meta)` — as an archive.
fn archive(path: &Path, files: &[(char, &str, Vec<u8>, Option<String>)]) {
    let _ = std::fs::remove_file(path);
    let owned: Vec<(String, &str, &[u8], Option<&str>)> = files
        .iter()
        .map(|(c, p, b, m)| (g(*c), *p, b.as_slice(), m.as_deref()))
        .collect();
    let refs: Vec<(&str, &str, &[u8], Option<&str>)> = owned
        .iter()
        .map(|(g, p, b, m)| (g.as_str(), *p, *b, *m))
        .collect();
    lodestash_ingest::unitypackage::write_package_with_meta(path, &refs).expect("archive");
}

/// What a pack's read records: the locators, and each picture's colour space off its `.meta`.
fn manifest(path: &Path) -> Vec<PackageEntryRecord> {
    lodestash_ingest::unitypackage::read_manifest(path)
        .expect("manifest")
        .into_iter()
        .map(|e| PackageEntryRecord {
            guid: e.guid,
            pathname: e.pathname,
            tar_offset: e.asset_offset.map(|o| o as i64),
            size_bytes: e.asset_size.map(|s| s as i64),
            color_space: e.meta.color_space.map(|c| c.code().to_string()),
            measure: e.measure,
        })
        .collect()
}

fn engine_over(root: &Path, seed: impl FnOnce(&mut Catalog)) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        seed(&mut c);
    }
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(5)),
        EngineStatus::Ready
    );
    (engine, cfg)
}

/// Record `entries` as pack `name` of a library at `root`; its id.
fn record(c: &mut Catalog, root: &Path, name: &str, entries: &[PackageEntryRecord]) -> i64 {
    let src = c
        .upsert_import_source("Packs", &root.to_string_lossy(), "folder")
        .unwrap();
    let archive = root.join(format!("{name}.unitypackage"));
    let id = c
        .upsert_package(src, &archive.to_string_lossy(), name, None, None)
        .unwrap();
    c.record_package_entries(id, entries).unwrap();
    id
}

fn preview(engine: &Engine, package_id: i64, c: char) -> Result<FileAnswer, ApiError> {
    Operations::package_entry_preview(
        engine,
        &UI,
        PackEntryArgs {
            package_id,
            guid: g(c),
        },
    )
}

fn entries(engine: &Engine, package_id: i64) -> HashMap<String, PackEntry> {
    Operations::package_entries(
        engine,
        &UI,
        PackEntriesArgs {
            package_id,
            folder: None,
            limit: None,
            offset: None,
        },
    )
    .unwrap()
    .entries
    .into_iter()
    .map(|e| (e.guid.clone(), e))
    .collect()
}

/// A model entry is drawn out of the archive before extraction, the way an extracted model's
/// thumbnail is — and bounded as the picture preview is: a declared size over the bound is
/// refused before the archive is opened, bytes that are not a model are `422`, a locator the
/// archive does not confirm `409`. A prefab, a script and a model format read only from disk
/// say why they have no picture. The archive is only read; nothing is extracted or minted.
#[test]
fn a_model_entry_is_drawn_from_the_archive_and_the_rest_say_why_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Props.unitypackage");
    archive(
        &path,
        &[
            ('1', "Assets/Props/Crate.fbx", TRIANGLE_FBX.into(), None),
            ('2', "Assets/Props/Rock.obj", OBJ_QUAD.to_vec(), None),
            (
                '3',
                "Assets/Props/Broken.fbx",
                b"Kaydara FBX".to_vec(),
                None,
            ),
            ('4', "Assets/Props/Huge.fbx", TRIANGLE_FBX.into(), None),
            (
                '5',
                "Assets/Props/Crate.prefab",
                b"--- !u!1 &1\n".to_vec(),
                None,
            ),
            (
                '6',
                "Assets/Props/Spawner.cs",
                b"class Spawner {}".to_vec(),
                None,
            ),
            ('7', "Assets/Props/Crate.blend", b"BLENDER".to_vec(), None),
        ],
    );
    let mut recorded = manifest(&path);
    for e in &mut recorded {
        if e.guid == g('4') {
            e.size_bytes = Some(5 * 1024 * 1024 * 1024); // what a hostile manifest might say
        }
    }
    let before = std::fs::read(&path).unwrap();
    let mut id = 0;
    let (engine, _) = engine_over(dir.path(), |c| {
        id = record(c, dir.path(), "Props", &recorded);
    });

    for c in ['1', '2'] {
        let drawn = preview(&engine, id, c).expect("a model's preview");
        assert_eq!(drawn.content_type, "image/png");
        let img = image::open(&drawn.path).expect("a png").to_rgba8();
        assert!(img.width() <= 512 && img.height() <= 512);
        assert!(img.pixels().any(|p| p.0[3] > 0), "{c}: the model is drawn");
        assert!(
            img.pixels().any(|p| p.0[3] == 0),
            "{c}: on a clear background"
        );
        assert_eq!(preview(&engine, id, c).unwrap().path, drawn.path, "cached");
    }
    let code = |c| preview(&engine, id, c).unwrap_err();
    assert_eq!(code('3').code, codes::INVALID, "not a model inside");
    assert_eq!(
        code('4').code,
        codes::TOO_LARGE,
        "declared 5 GiB: never opened"
    );
    for (c, why) in [
        ('5', "a prefab"),
        ('6', "a script"),
        ('7', "drawn once it is extracted"),
    ] {
        let e = code(c);
        assert_eq!(e.code, codes::NOT_FOUND);
        assert!(e.message.contains(why), "{c}: {}", e.message);
    }
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the archive is only read"
    );
    assert!(
        entries(&engine, id)
            .values()
            .all(|e| !e.extracted && e.asset_id.is_none()),
        "nothing extracted, nothing minted"
    );

    // The archive re-exported in place: the old locator is refused, not drawn.
    let crate_png = preview(&engine, id, '1').unwrap().path;
    std::fs::remove_file(&crate_png).unwrap();
    archive(
        &path,
        &[('9', "Assets/Props/Other.fbx", TRIANGLE_FBX.into(), None)],
    );
    assert_eq!(code('1').code, codes::CONFLICT);
}

fn ended(engine: &Engine, job_id: &str) -> JobStatus {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let job = Operations::get_job_status(
            engine,
            &UI,
            JobArgs {
                job_id: job_id.into(),
            },
        )
        .unwrap();
        if matches!(job.state.as_str(), "done" | "error" | "cancelled") {
            return job;
        }
        assert!(Instant::now() < deadline, "the job never ended: {job:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A pack's read keeps each picture entry's import colour space off its `asset.meta` in the
/// archive: `PackEntry.color_space` says it, and once the entry is extracted its asset's
/// `stats.color_space` falls back to it — the workspace copy has no `.meta` beside it. The
/// archive is only read.
#[test]
fn a_picture_entrys_color_space_is_its_archived_meta_and_its_assets_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Tiles.unitypackage");
    archive(
        &path,
        &[
            (
                'a',
                "Assets/Tiles/T_Albedo.png",
                png(4, 4),
                Some(texture_meta(1, false)),
            ),
            (
                'b',
                "Assets/Tiles/T_Normal.png",
                png(4, 4),
                Some(texture_meta(1, true)),
            ),
            (
                'c',
                "Assets/Tiles/T_Mask.png",
                png(4, 4),
                Some(texture_meta(0, false)),
            ),
            ('d', "Assets/Tiles/T_Plain.png", png(4, 4), None),
        ],
    );
    let before = std::fs::read(&path).unwrap();
    let recorded = manifest(&path);
    let mut id = 0;
    let (engine, _) = engine_over(dir.path(), |c| {
        id = record(c, dir.path(), "Tiles", &recorded);
    });
    let now = entries(&engine, id);
    let space = |c: char| now[&g(c)].color_space.clone();
    assert_eq!(space('a').as_deref(), Some("srgb"));
    assert_eq!(space('b').as_deref(), Some("linear"), "a normal map");
    assert_eq!(space('c').as_deref(), Some("linear"));
    assert_eq!(space('d'), None, "no .meta: unknown, not guessed");

    let started = Operations::extract_package_entries(
        &engine,
        &UI,
        ExtractEntriesArgs {
            package_id: id,
            guids: vec![g('c')],
        },
    )
    .unwrap();
    assert_eq!(ended(&engine, &started.job_id).state, "done");
    let asset = entries(&engine, id)[&g('c')]
        .asset_id
        .expect("extracted and minted");
    let detail = Operations::asset_detail(&engine, &UI, AssetArgs { id: asset }).unwrap();
    assert_eq!(
        detail.summary.stats.color_space.as_deref(),
        Some("linear"),
        "an extracted picture's colour space is its entry's"
    );
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the archive is only read"
    );
}

/// A pack read before M40 (or M43) catches up in the idle lane: its archive is re-read once, off
/// the writer, and its entries' colour spaces and measures land; a pack with no picture or sound
/// entry is stamped without a read (its archive need not even be there); one whose archive is gone
/// stays behind. The archives are only read.
#[test]
fn a_pack_read_before_m40_learns_its_entries_color_spaces_in_the_idle_lane() {
    let dir = tempfile::tempdir().unwrap();
    let tiles = dir.path().join("Tiles.unitypackage");
    archive(
        &tiles,
        &[
            (
                'a',
                "Assets/Tiles/T_Albedo.png",
                png(4, 4),
                Some(texture_meta(1, false)),
            ),
            (
                'b',
                "Assets/Tiles/T_Normal.png",
                png(4, 4),
                Some(texture_meta(1, true)),
            ),
            ('c', "Assets/Tiles/Hit.wav", b"RIFF....WAVE".to_vec(), None),
        ],
    );
    let before = std::fs::read(&tiles).unwrap();
    let tiles_entries = manifest(&tiles);
    let entry = |c: char, p: &str| PackageEntryRecord {
        guid: g(c),
        pathname: Some(p.into()),
        tar_offset: Some(512),
        size_bytes: Some(10),
        color_space: None,
        measure: Default::default(),
    };
    let catalog: PathBuf = EngineConfig::under(&dir.path().join("profile")).catalog;
    let mut ids = (0, 0, 0);
    let (engine, _) = engine_over(dir.path(), |c| {
        ids.0 = record(c, dir.path(), "Tiles", &tiles_entries);
        ids.1 = record(c, dir.path(), "Scripts", &[entry('e', "Assets/S/Hit.cs")]);
        ids.2 = record(c, dir.path(), "Gone", &[entry('f', "Assets/G/T.png")]);
        // As a build before M40 left them: no colour space, behind on the `.meta` reading.
        let raw = rusqlite::Connection::open(&catalog).unwrap();
        raw.execute_batch(
            "UPDATE package_entry SET color_space = NULL;
             UPDATE package SET entry_meta_version = 0;",
        )
        .unwrap();
    });
    let cfg_catalog = catalog.clone();
    let space = |c: char| entries(&engine, ids.0)[&g(c)].color_space.clone();
    assert_eq!(space('a'), None, "behind before the idle lane");
    let behind = || {
        let raw = rusqlite::Connection::open(&cfg_catalog).unwrap();
        let mut stmt = raw
            .prepare("SELECT id FROM package WHERE entry_meta_version < 1 ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| r.get::<_, i64>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
    };
    assert_eq!(behind(), vec![ids.0, ids.1, ids.2]);

    let deadline = Instant::now() + Duration::from_secs(5);
    while space('a').is_none() {
        assert!(Instant::now() < deadline, "the idle lane never caught up");
        engine.writer().run(Op::IdleTurn).expect("an idle turn");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(space('a').as_deref(), Some("srgb"));
    assert_eq!(space('b').as_deref(), Some("linear"));
    assert_eq!(space('c'), None, "a sound has none");
    // M43: each picture's size, off its payload's header, lands with it.
    let measured = |c: char| {
        let e = &entries(&engine, ids.0)[&g(c)];
        (e.width_px, e.height_px, e.duration_ms)
    };
    assert_eq!(measured('a'), (Some(4), Some(4), None));
    assert_eq!(
        measured('c'),
        (None, None, None),
        "a WAV with no chunks says no length"
    );
    assert_eq!(
        behind(),
        vec![ids.2],
        "Tiles read, Scripts stamped without a read; Gone's archive is not there"
    );
    engine.writer().run(Op::IdleTurn).expect("an idle turn");
    assert_eq!(behind(), vec![ids.2], "Gone is not retried this session");
    assert_eq!(
        std::fs::read(&tiles).unwrap(),
        before,
        "the archive is only read"
    );
}
