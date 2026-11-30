//! The orbit viewport's two gaps (plan designs 11): a model still inside its pack is served to the
//! viewer from its one payload — the verified surgical pull `resolve_file` uses, bounded, under the
//! heavy-work slots, never an unpack — and painted from the same pack; a material is its shader
//! ball wearing its albedo, with every map it declares named (`asset_material_maps`). Every engine
//! lives in a temp dir with its own config; every archive is written there.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lodestash_core::catalog::Catalog;
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError, Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;
const SETTLE: Duration = Duration::from_secs(5);

const MODEL: i64 = 1;
const MAT: i64 = 2;
const TEX: i64 = 3;

fn g(c: char) -> String {
    c.to_string().repeat(32)
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([200, 40, 40, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode");
    out.into_inner()
}

struct Crate {
    engine: Engine,
    archive: PathBuf,
    workspace: PathBuf,
    catalog: PathBuf,
}

/// "Crate.unitypackage", indexed in place and never extracted: a two-material OBJ, the material
/// its first slot wears (its `_BaseMap` the pack's texture, its `_MaskMap` a texture no catalog
/// holds), and the texture. `model_size` is what the catalog records for the model's payload.
fn crate_pack(root: &Path, model_size: Option<i64>) -> Crate {
    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let packs = root.join("packs");
    std::fs::create_dir_all(&packs).unwrap();
    let archive = packs.join("Crate.unitypackage");
    let obj = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
usemtl Crate\nf 1/1 2/2 3/3\nusemtl Trim\nf 1/1 3/3 4/4\n";
    let mat = format!(
        "Material:\n  m_Name: Crate\n  m_SavedProperties:\n    m_TexEnvs:\n    - _BaseMap:\n        m_Texture: {{fileID: 2800000, guid: {}, type: 3}}\n    - _MaskMap:\n        m_Texture: {{fileID: 2800000, guid: {}, type: 3}}\n",
        g('3'),
        g('d')
    );
    let tex = png(8, 8);
    lodestash_ingest::unitypackage::write_package(
        &archive,
        &[
            (&g('1'), "Assets/Crate/Crate.obj", obj),
            (&g('2'), "Assets/Crate/Crate.mat", mat.as_bytes()),
            (&g('3'), "Assets/Crate/T_Crate.png", &tex),
        ],
    )
    .expect("archive");
    let manifest = lodestash_ingest::unitypackage::read_manifest(&archive).expect("manifest");
    let locator = |guid: &str| {
        let e = manifest.iter().find(|e| e.guid == guid).expect("entry");
        (e.asset_offset.unwrap() as i64, e.asset_size.unwrap() as i64)
    };
    let (mo, ms) = locator(&g('1'));
    let (ao, asz) = locator(&g('2'));
    let (to, ts) = locator(&g('3'));
    let ms = model_size.unwrap_or(ms);
    Catalog::open(&cfg.catalog)
        .expect("catalog")
        .seed_media_types()
        .expect("media types");
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let sql = format!(
        "INSERT INTO import_source (id, uuid, name, root_path, kind)
             VALUES (1, 'src-1', 'Packs', '{root}', 'folder');
         INSERT INTO package (id, uuid, source_id, package_path, name)
             VALUES (10, 'p-crate', 1, '{archive}', 'Crate');
         INSERT INTO package_entry (id, package_id, guid, pathname, tar_offset, size_bytes) VALUES
             (100, 10, '{g1}', 'Assets/Crate/Crate.obj', {mo}, {ms}),
             (101, 10, '{g2}', 'Assets/Crate/Crate.mat', {ao}, {asz}),
             (102, 10, '{g3}', 'Assets/Crate/T_Crate.png', {to}, {ts});
         INSERT INTO asset (id, uuid, source_id, media_type_id, package_id, name, unity_guid, created_at, updated_at) VALUES
             (1, 'a1', 1, (SELECT id FROM media_type WHERE code = 'model_3d'), 10, 'Crate', '{g1}', 0, 0),
             (2, 'a2', 1, (SELECT id FROM media_type WHERE code = 'material'), 10, 'Crate_Mat', '{g2}', 0, 0),
             (3, 'a3', 1, (SELECT id FROM media_type WHERE code = 'texture'), 10, 'T_Crate', '{g3}', 0, 0);
         INSERT INTO asset_file (id, asset_id, rel_path, ext, size_bytes, mtime, package_entry_id, workspace_rel) VALUES
             (1, 1, 'Crate.obj', 'obj', {ms}, 0, 100, NULL),
             (2, 2, 'Crate.mat', 'mat', {asz}, 0, 101, NULL),
             (3, 3, 'T_Crate.png', 'png', {ts}, 0, 102, NULL);
         UPDATE asset SET primary_file_id = id;
         INSERT INTO asset_relationship (from_asset_id, to_asset_id, kind, declared_path, state, role) VALUES
             (1, 2, 'uses_material', '{g2}', 'resolved', NULL),
             (2, 3, 'uses_texture', '{g3}', 'resolved', '_BaseMap'),
             (2, NULL, 'uses_texture', '{gd}', 'missing', '_MaskMap');",
        root = q(&packs),
        archive = q(&archive),
        g1 = g('1'),
        g2 = g('2'),
        g3 = g('3'),
        gd = g('d'),
    );
    rusqlite::Connection::open(&cfg.catalog)
        .unwrap()
        .execute_batch(&sql)
        .expect("fixture");
    Catalog::open(&cfg.catalog)
        .unwrap()
        .refresh_source_health()
        .unwrap();
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(engine.wait_settled(SETTLE), EngineStatus::Ready);
    Crate {
        engine,
        archive,
        workspace: cfg.workspace_dir.clone(),
        catalog: cfg.catalog.clone(),
    }
}

fn mesh(c: &Crate, id: i64) -> Result<Vec<u8>, ApiError> {
    Operations::asset_mesh(&c.engine, &UI, AssetArgs { id })
        .map(|a| std::fs::read(a.path).expect("the answer is a file"))
}

fn slot(c: &Crate, id: i64, slot: u32) -> Result<image::DynamicImage, ApiError> {
    Operations::asset_slot_texture(&c.engine, &UI, SlotArgs { id, slot }).map(|a| {
        assert_eq!(a.content_type, "image/png");
        image::open(a.path).expect("a PNG")
    })
}

/// The slots an `LSM1` answer's trailer names (`mesh::encode_slots`: `SLT1`, count, slots).
fn slots_of(lsm: &[u8]) -> Vec<u32> {
    let at = lsm
        .windows(4)
        .rposition(|w| w == b"SLT1")
        .expect("a slot trailer");
    let n = u32::from_le_bytes(lsm[at + 4..at + 8].try_into().unwrap()) as usize;
    (0..n)
        .map(|i| u32::from_le_bytes(lsm[at + 8 + i * 4..at + 12 + i * 4].try_into().unwrap()))
        .collect()
}

/// What was extracted into the workspace: nothing, ever, by viewing.
fn workspace_files(ws: &Path) -> usize {
    fn walk(p: &Path) -> usize {
        std::fs::read_dir(p)
            .map(|rd| {
                rd.flatten()
                    .map(|e| {
                        let p = e.path();
                        if p.is_dir() {
                            walk(&p)
                        } else {
                            1
                        }
                    })
                    .sum()
            })
            .unwrap_or(0)
    }
    walk(ws)
}

/// A model never extracted is drawn from its one payload — split by material slot — and its slot
/// is painted with the texture the graph resolves in the same pack; a slot nothing paints is
/// `not_found`. The archive is only read: nothing lands in the workspace and the catalog still
/// says every asset is in its pack.
#[test]
fn an_in_pack_model_is_orbitable_from_its_payload_and_painted_from_its_pack() {
    let dir = tempfile::tempdir().unwrap();
    let c = crate_pack(dir.path(), None);
    let before = std::fs::read(&c.archive).unwrap();

    let lsm = mesh(&c, MODEL).expect("the in-pack model's mesh");
    assert_eq!(&lsm[..4], b"LSM1");
    let mut slots = slots_of(&lsm);
    slots.sort_unstable();
    assert_eq!(slots, vec![0, 1], "split by material, as a file on disk is");
    assert_eq!(
        mesh(&c, MODEL).unwrap(),
        lsm,
        "asked again: the same answer"
    );

    let painted = slot(&c, MODEL, 0).expect("slot 0 wears the material's albedo");
    assert_eq!((painted.width(), painted.height()), (8, 8));
    assert_eq!(
        slot(&c, MODEL, 1).expect_err("nothing paints slot 1").code,
        codes::NOT_FOUND
    );

    assert_eq!(std::fs::read(&c.archive).unwrap(), before, "only read");
    assert_eq!(workspace_files(&c.workspace), 0, "nothing extracted");
    let still: i64 = rusqlite::Connection::open(&c.catalog)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM asset_file WHERE workspace_rel IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(still, 3, "the catalog still has every asset in its pack");
}

/// A material is its shader ball wearing slot 0 — its `_BaseMap`, pulled out of the same pack —
/// and `asset_material_maps` names every map it declares: the one the ball wears, and one the
/// catalog cannot resolve, by the GUID the material declared. Only a material has maps.
#[test]
fn a_material_is_a_ball_wearing_its_albedo_and_names_every_map() {
    let dir = tempfile::tempdir().unwrap();
    let c = crate_pack(dir.path(), None);

    let ball = mesh(&c, MAT).expect("the shader ball");
    assert_eq!(slots_of(&ball), vec![0], "one mesh, wearing slot 0");
    let albedo = slot(&c, MAT, 0).expect("the albedo");
    assert_eq!((albedo.width(), albedo.height()), (8, 8));
    assert_eq!(slot(&c, MAT, 1).unwrap_err().code, codes::NOT_FOUND);

    let maps = Operations::asset_material_maps(&c.engine, &UI, AssetArgs { id: MAT })
        .expect("the material's maps");
    assert_eq!(maps.asset_id, MAT);
    let map = |property: &str, texture: String, texture_id, state: &str, albedo| MaterialMap {
        property: Some(property.into()),
        texture,
        texture_id,
        state: state.into(),
        albedo,
    };
    assert_eq!(
        maps.maps,
        vec![
            map("_BaseMap", "T_Crate".into(), Some(TEX), "resolved", true),
            map("_MaskMap", g('d'), None, "missing", false),
        ]
    );
    let not_a_material = Operations::asset_material_maps(&c.engine, &UI, AssetArgs { id: MODEL })
        .expect_err("a model declares no maps");
    assert_eq!(not_a_material.code, codes::NOT_FOUND);
    assert_eq!(workspace_files(&c.workspace), 0, "nothing extracted");
}

/// The viewer's bound is the pack browser's: a model the archive says is past 64 MiB is refused
/// (`too_large`) before the archive is opened — even with no archive there to open.
#[test]
fn an_in_pack_model_past_the_viewers_bound_is_refused_before_the_archive_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let c = crate_pack(dir.path(), Some(65 * 1024 * 1024));
    std::fs::remove_file(&c.archive).unwrap();
    let refused = mesh(&c, MODEL).expect_err("past the bound");
    assert_eq!(refused.code, codes::TOO_LARGE, "{refused:?}");
    assert!(refused.message.contains("64 MiB"), "{}", refused.message);
}

/// The pull is heavy work (ENGINE-API §8.2): with both slots taken the viewer's mesh is `busy` at
/// once; once they are free it is answered.
#[test]
fn the_viewers_pull_takes_a_heavy_work_slot() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let c = crate_pack(dir.path(), None);
    let release = Arc::new(Barrier::new(3));
    let holders: Vec<_> = (0..2)
        .map(|_| {
            let (engine, gate) = (c.engine.clone(), release.clone());
            std::thread::spawn(move || {
                engine.heavy(move || {
                    gate.wait();
                    Ok(())
                })
            })
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(5);
    while c.engine.heavy_in_flight() < 2 {
        assert!(Instant::now() < deadline, "the holders never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(mesh(&c, MODEL).unwrap_err().code, codes::BUSY);
    release.wait();
    for h in holders {
        h.join().unwrap().unwrap();
    }
    assert!(mesh(&c, MODEL).is_ok());
}
