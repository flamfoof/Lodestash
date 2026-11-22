//! Build the **fixture catalog** the web gate runs the app on (v2 plan P6 Task 6.8).
//!
//! `cargo run -p lodestash-engine --bin fixture-catalog -- <dir>`
//!
//! `<dir>` must be empty or absent — this never opens a catalog that already exists, so it cannot
//! be pointed at a real one. It writes `<dir>/catalog.db`, `<dir>/config/config.json` and the
//! library folders, then prints one line of JSON: the environment `lodestash-desktop --serve`
//! needs to run on it (`LODESTASH_CATALOG`, `LODESTASH_CONFIG_DIR`, `LODESTASH_CACHE_DIR`,
//! `LODESTASH_ENGINE_JSON`, `LODESTASH_NO_PREVIEW_DRAIN`).
//!
//! **What is in it.** The 19 assets the design prototype draws — the same names, types, packs,
//! libraries, statuses, tags, sizes and metrics as `web/src/fixtures/library.ts`, which the
//! fixture gallery renders — so the app on real data can be measured against the same contract.
//! Also its two collections, three traits, the active project `MyRPG` with three imports, and one
//! exact-duplicate pair. Each pack's publisher is its library's name (the four the prototype's
//! Packages screen groups by); each has a real `.unitypackage` in its library folder — its assets'
//! bytes under their GUIDs and a `package.json` stating `1.<n>.0` — with its locators recorded and
//! the pack marked unpacked, so it reads as present and **↻ Sync** / Extract have an archive to
//! read. A ninth pack, `Stone Cliffs` (Synty), holds **no asset**: its archive is written and its
//! entries recorded, never extracted, so the pack browser can drive a real first extraction (it
//! mints that entry's asset — the 20th — so a run that does it measures the 19 first). The config
//! saves **no cloud endpoint**, so Settings' **Test** never leaves the machine.
//!
//! **`--loose-files`** adds a fifth library, `Loose files`, holding two assets that are files of
//! their own in a library folder (`Pebble_Loose.png`, `Chime_Loose.wav`) — the 19 are all inside
//! packs, and an asset inside a pack cannot be deleted (ADR-0027), so without these the app gate
//! has nothing to drive **Delete** on. They are opt-in so that the default fixture stays exactly
//! the 19 assets the contract measures: counts, facets and the first page are unchanged unless
//! the flag is given. With it, the printed JSON also carries `loose: [{id, name, path}]`, and a
//! deleted file lands in `<dir>/config/recycle-bin`.
//!
//! **What is deliberately different from `library.ts`:**
//! - *Linked files.* A resolved link points at a catalogued asset, so only the prototype's
//!   cross-pack links (three) and its missing ones (seven) are here. Its in-pack materials and
//!   textures would be assets beyond the 19, and are left out.
//! - *Files.* Sizes and metrics are what the prototype states; the files themselves are tiny
//!   stand-ins (a flat-colour PNG, a short PCM WAV — also under the one `.ogg` name, no Vorbis
//!   encoder being in the tree — and placeholder bytes for a model). Nothing re-measures them:
//!   every backfill flag is cleared and the config turns auto-identify and watching off.
//! - *Thumbnails.* A model's stored preview is a flat tint, as the gallery's placeholder is.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{
    AssetMetrics, Catalog, CrawlRecord, FailureKind, ImportSpec, PackageEntryRecord, StageKey,
    TagAssignment,
};
use lodestash_engine::EngineConfig;

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Unidentified,
    Identified,
    Confirmed,
}
use Status::*;

/// `(name, kind)` per library, in the sidebar's order.
const LIBRARIES: &[(&str, &str)] = &[
    ("Synty", "folder"),
    ("Human3", "folder"),
    ("Asset Store", "asset_store_cache"),
    ("Humble", "folder"),
];

/// `(name, library index, licence)` per pack.
const PACKS: &[(&str, usize, &str)] = &[
    ("Forest Pack", 0, "Synty EULA"),
    ("Medieval Props", 1, "CC-BY 4.0"),
    ("POLYGON City", 2, "Unity Asset Store"),
    ("Mega Fantasy Pack", 3, "Humble Bundle"),
    ("RPG SFX", 2, "Unity Asset Store"),
    ("Ambience Bundle", 3, "Humble Bundle"),
    ("Nature Textures", 2, "Unity Asset Store"),
    ("Fantasy UI Kit", 3, "Humble Bundle"),
];

/// A dependency the prototype lists: another of the 19, or a file that was not found.
enum Link {
    Asset(&'static str),
    Missing(&'static str),
}
use Link::*;

struct Row {
    name: &'static str,
    media: &'static str,
    ext: &'static str,
    pack: usize,
    status: Status,
    size: i64,
    metrics: AssetMetrics,
    /// The placeholder picture's `(hue, saturation %)`; a sound has none.
    hue: Option<(f32, f32)>,
    manual: &'static [&'static str],
    /// `(value, confidence %)`.
    ai: &'static [(&'static str, u8)],
    links: &'static [Link],
    imported: bool,
}

fn mb(n: f64) -> i64 {
    (n * 1024.0 * 1024.0).round() as i64
}

fn kb(n: i64) -> i64 {
    n * 1024
}

fn tris(n: i64) -> AssetMetrics {
    AssetMetrics {
        tri_count: Some(n),
        ..Default::default()
    }
}

fn secs(s: f64) -> AssetMetrics {
    AssetMetrics {
        duration_ms: Some((s * 1000.0).round() as i64),
        ..Default::default()
    }
}

fn px(side: i64) -> AssetMetrics {
    AssetMetrics {
        width_px: Some(side),
        height_px: Some(side),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn model(
    name: &'static str,
    ext: &'static str,
    pack: usize,
    status: Status,
    size: f64,
    tri_count: i64,
    hue: (f32, f32),
    manual: &'static [&'static str],
    ai: &'static [(&'static str, u8)],
    links: &'static [Link],
) -> Row {
    Row {
        name,
        media: "model_3d",
        ext,
        pack,
        status,
        size: mb(size),
        metrics: tris(tri_count),
        hue: Some(hue),
        manual,
        ai,
        links,
        imported: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn sound(
    name: &'static str,
    ext: &'static str,
    pack: usize,
    status: Status,
    size: i64,
    seconds: f64,
    manual: &'static [&'static str],
    ai: &'static [(&'static str, u8)],
) -> Row {
    Row {
        name,
        media: "audio",
        ext,
        pack,
        status,
        size,
        metrics: secs(seconds),
        hue: None,
        manual,
        ai,
        links: &[],
        imported: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn image(
    name: &'static str,
    pack: usize,
    status: Status,
    size: i64,
    side: i64,
    hue: (f32, f32),
    manual: &'static [&'static str],
    ai: &'static [(&'static str, u8)],
) -> Row {
    Row {
        name,
        media: "image",
        ext: "png",
        pack,
        status,
        size,
        metrics: px(side),
        hue: Some(hue),
        manual,
        ai,
        links: &[],
        imported: false,
    }
}

/// The 19 assets, in the prototype's order (`buildAssets()`; `library.ts` `ROWS`).
fn rows() -> Vec<Row> {
    let imported = |mut r: Row| {
        r.imported = true;
        r
    };
    vec![
        imported(model(
            "Beaver_LowPoly",
            "fbx",
            0,
            Confirmed,
            4.1,
            1248,
            (28.0, 50.0),
            &["animal"],
            &[("lowpoly", 94), ("creature", 81), ("forest", 72)],
            &[],
        )),
        model(
            "Rock_Mossy_03",
            "fbx",
            0,
            Identified,
            1.8,
            640,
            (95.0, 22.0),
            &["environment"],
            &[("rock", 96), ("moss", 84)],
            &[Asset("cliff_rock_normal")],
        ),
        model(
            "Sword_Iron_02",
            "fbx",
            1,
            Confirmed,
            3.2,
            2104,
            (212.0, 18.0),
            &["weapon"],
            &[("sword", 97), ("medieval", 88)],
            &[Missing("T_Sword_Metallic.png")],
        ),
        model(
            "Cart_Wooden",
            "fbx",
            1,
            Identified,
            6.8,
            3410,
            (32.0, 45.0),
            &[],
            &[("prop", 91), ("wood", 87), ("vehicle", 64)],
            &[Asset("bark_oak_albedo"), Missing("T_Rope_Albedo.png")],
        ),
        model(
            "SM_Asset_0117",
            "fbx",
            2,
            Unidentified,
            9.4,
            5102,
            (38.0, 35.0),
            &[],
            &[],
            &[Asset("tex_0042"), Missing("tex_0087.png")],
        ),
        model(
            "mesh_export_final2",
            "obj",
            3,
            Unidentified,
            3.7,
            1922,
            (205.0, 20.0),
            &[],
            &[],
            &[Missing("well_diffuse.png"), Missing("well_wood_diff.png")],
        ),
        model(
            "Fern_Cluster_01",
            "fbx",
            0,
            Identified,
            0.9,
            420,
            (122.0, 42.0),
            &[],
            &[("plant", 93), ("foliage", 90)],
            &[],
        ),
        imported(sound(
            "rock_pickup_01",
            "wav",
            4,
            Confirmed,
            kb(210),
            1.2,
            &["pickup"],
            &[("rock", 90), ("sfx", 95)],
        )),
        sound(
            "footstep_grass_03",
            "wav",
            4,
            Identified,
            kb(140),
            0.8,
            &[],
            &[("footstep", 96), ("grass", 90)],
        ),
        sound(
            "ambience_cave_loop",
            "ogg",
            5,
            Identified,
            mb(12.4),
            84.0,
            &["loop"],
            &[("ambience", 94), ("cave", 88)],
        ),
        sound(
            "audio_23_final",
            "wav",
            5,
            Unidentified,
            kb(120),
            0.6,
            &[],
            &[],
        ),
        sound(
            "sword_swing_02",
            "wav",
            4,
            Confirmed,
            kb(98),
            0.5,
            &["whoosh"],
            &[("swing", 93), ("weapon", 87)],
        ),
        imported(image(
            "bark_oak_albedo",
            6,
            Confirmed,
            mb(5.2),
            2048,
            (26.0, 42.0),
            &["albedo"],
            &[("bark", 95), ("tileable", 82)],
        )),
        image(
            "cliff_rock_normal",
            6,
            Identified,
            mb(4.8),
            2048,
            (246.0, 55.0),
            &[],
            &[("normalmap", 93), ("cliff", 90)],
        ),
        image(
            "ui_frame_gold",
            7,
            Identified,
            kb(240),
            512,
            (44.0, 60.0),
            &["gold"],
            &[("ui", 96), ("frame", 88)],
        ),
        image(
            "tex_0042",
            2,
            Unidentified,
            mb(1.1),
            1024,
            (220.0, 8.0),
            &[],
            &[],
        ),
        image(
            "grass_tile_02",
            6,
            Identified,
            mb(2.0),
            1024,
            (112.0, 45.0),
            &[],
            &[("grass", 94), ("tileable", 90)],
        ),
        model(
            "untitled_scan_08",
            "obj",
            3,
            Unidentified,
            4.9,
            2614,
            (30.0, 40.0),
            &[],
            &[],
            &[Missing("barrel_nrm.jpg")],
        ),
        model(
            "Rock_Mossy_L",
            "obj",
            3,
            Identified,
            1.9,
            655,
            (96.0, 20.0),
            &[],
            &[("rock", 95), ("moss", 82)],
            &[],
        ),
    ]
}

/// `(name, members)` per collection.
const COLLECTIONS: &[(&str, &[&str])] = &[
    (
        "Dungeon tileset picks",
        &["Rock_Mossy_03", "Sword_Iron_02", "untitled_scan_08"],
    ),
    (
        "Forest ambience",
        &["Fern_Cluster_01", "ambience_cave_loop"],
    ),
];

/// `(name, scope, usage note, colour, icon)` per trait of the person's vocabulary. A colour is one
/// of the six palette tokens or `#RRGGBB` (`Catalog::set_trait_style`); the first is the value of
/// `--ls-gold-bright`, which is not one of the six.
const TRAITS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "hero-prop",
        "model_3d",
        "Set-dressing props important enough for close-ups — higher poly budget is fine.",
        "#ffd98a",
        "★",
    ),
    ("loopable", "audio", "", "--ls-type-sound", "∞"),
    (
        "trim-sheet",
        "image",
        "Textures laid out as reusable trim strips, not unique unwraps.",
        "--ls-type-image",
        "▦",
    ),
];

/// The two rocks are one file twice: the prototype's single duplicate group.
const DUPLICATE: [&str; 2] = ["Rock_Mossy_03", "Rock_Mossy_L"];

const PROJECT: &str = "MyRPG";
const PROJECT_DEST: &str = "Imported";
const PROJECT_COLOR: &str = "var(--ls-success)";
/// The asset whose visual embedding is recorded as failed, so the failed-assets filter
/// (`query_assets` `failed`) always has one to find — never zero by luck (plan P7 API gaps 2).
const FAILED: &str = "SM_Asset_0117";
const FAILED_REASON: &str = "fixture: the embedding model answered an error";

/// `hsl(h, s%, 24%)` as RGB — the gallery's placeholder tint.
fn tint(hue: f32, sat: f32) -> [u8; 3] {
    let (s, l) = (sat / 100.0, 0.24f32);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = hue.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u8 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r, g, b].map(|v| ((v + m) * 255.0).round() as u8)
}

fn png(rgb: [u8; 3]) -> Result<Vec<u8>, String> {
    let img = image::RgbImage::from_pixel(16, 16, image::Rgb(rgb));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| format!("png: {e}"))?;
    Ok(out.into_inner())
}

/// Mono 16-bit PCM at 8 kHz, `seconds` long: a decaying tone, so its waveform has a shape.
fn wav(seconds: f64) -> Vec<u8> {
    const RATE: u32 = 8000;
    let n = (seconds * RATE as f64).round() as usize;
    let data_len = (n * 2) as u32;
    let mut b = Vec::with_capacity(44 + n * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..n {
        let t = i as f32 / n.max(1) as f32;
        let envelope = (t * std::f32::consts::PI).sin();
        let s = ((i as f32 * 0.35).sin() * envelope * 12000.0) as i16;
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

fn svg(rgb: [u8; 3]) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 96 80\">\
         <rect width=\"96\" height=\"80\" fill=\"#{:02x}{:02x}{:02x}\"/></svg>",
        rgb[0], rgb[1], rgb[2]
    )
}

fn core<T>(what: &str, r: lodestash_core::error::Result<T>) -> Result<T, String> {
    r.map_err(|e| format!("{what}: {e}"))
}

fn io<T>(what: &Path, r: std::io::Result<T>) -> Result<T, String> {
    r.map_err(|e| format!("{}: {e}", what.display()))
}

/// What was built: the engine layout under `root`, and each asset's id by name.
pub struct Built {
    pub cfg: EngineConfig,
    pub ids: HashMap<String, i64>,
    /// The loose files `--loose-files` added: `(asset id, name, path)`. Empty without it.
    pub loose: Vec<(i64, String, PathBuf)>,
}

/// A ninth pack whose archive is recorded but was never extracted (plan P7 API gaps 3): its
/// entries are listed by `package_entries` with `extracted: false` and no asset, so the pack
/// browser can drive a **first** extraction for real — every other pack's entries are files in
/// the workspace already. `(name, library index, licence)`; its publisher is its library's name.
const SEALED_PACK: (&str, usize, &str) = ("Stone Cliffs", 0, "Synty EULA");
/// Its entries: `(file name, media type)`; `None` is a file Lodestash does not catalogue.
const SEALED_ENTRIES: &[(&str, Option<&str>)] = &[
    ("SM_Cliff_01.fbx", Some("model_3d")),
    ("T_Cliff_Albedo.png", Some("image")),
    ("Rockfall.wav", Some("audio")),
    ("CliffSpawner.cs", None),
];

/// Write [`SEALED_PACK`]'s archive and record its pack and entries — nothing minted, nothing
/// extracted, not marked unpacked.
fn add_sealed_pack(cat: &mut Catalog, source: i64, lib_dir: &Path) -> Result<i64, String> {
    let (name, _, license) = SEALED_PACK;
    let archive = lib_dir.join(format!("{name}.unitypackage"));
    let id = core(
        "sealed pack",
        cat.upsert_package(
            source,
            &archive.to_string_lossy(),
            name,
            Some(LIBRARIES[SEALED_PACK.1].0),
            None,
        ),
    )?;
    core(
        "sealed licence",
        cat.set_package_metadata(
            id,
            Some(&pack_version(PACKS.len())),
            Some(license),
            None,
            None,
        ),
    )?;
    let mut files: Vec<(String, String, Vec<u8>)> = Vec::new();
    for (file, media) in SEALED_ENTRIES {
        let bytes = match media {
            Some("image") => png(tint(30.0, 20.0))?,
            Some("audio") => wav(0.5),
            _ => format!("fixture stand-in for {file}\n").into_bytes(),
        };
        files.push((guid(file), format!("Assets/{name}/{file}"), bytes));
    }
    let manifest = format!(
        r#"{{"name":"com.fixture.stone-cliffs","version":"{}"}}"#,
        pack_version(PACKS.len())
    );
    files.push((
        guid(&format!("{name}-package.json")),
        format!("Assets/{name}/package.json"),
        manifest.into_bytes(),
    ));
    let refs: Vec<(&str, &str, &[u8])> = files
        .iter()
        .map(|(g, p, b)| (g.as_str(), p.as_str(), b.as_slice()))
        .collect();
    io(
        &archive,
        lodestash_ingest::unitypackage::write_package(&archive, &refs),
    )?;
    let entries: Vec<PackageEntryRecord> = io(
        &archive,
        lodestash_ingest::unitypackage::read_manifest(&archive),
    )?
    .into_iter()
    .map(|e| PackageEntryRecord {
        guid: e.guid,
        pathname: e.pathname,
        tar_offset: e.asset_offset.map(|o| o as i64),
        size_bytes: e.asset_size.map(|s| s as i64),
    })
    .collect();
    core("sealed entries", cat.record_package_entries(id, &entries))?;
    Ok(id)
}

/// The library `--loose-files` adds, and its two files: `(file name, media type)`.
const LOOSE_LIBRARY: &str = "Loose files";
const LOOSE: &[(&str, &str)] = &[("Pebble_Loose.png", "image"), ("Chime_Loose.wav", "audio")];

/// Add [`LOOSE_LIBRARY`]: two assets whose files are their own, in a library folder under `root`.
/// Like the 19, nothing re-measures them — every backfill flag is cleared.
fn add_loose_files(cat: &mut Catalog, root: &Path) -> Result<Vec<(i64, String, PathBuf)>, String> {
    let dir = root.join("libraries").join(LOOSE_LIBRARY);
    io(&dir, std::fs::create_dir_all(&dir))?;
    let source = core(
        "loose library",
        cat.upsert_import_source(LOOSE_LIBRARY, &dir.to_string_lossy(), "folder"),
    )?;
    let mut out = Vec::new();
    for (n, (file_name, media)) in LOOSE.iter().enumerate() {
        let path = dir.join(file_name);
        let bytes = if *media == "audio" {
            wav(0.5)
        } else {
            png(tint(0.3, 0.2))?
        };
        let size = bytes.len() as i64;
        io(&path, std::fs::write(&path, bytes))?;
        core(
            "loose crawl",
            cat.record_crawl(
                source,
                None,
                &[CrawlRecord {
                    rel_path: (*file_name).into(),
                    name: (*file_name).into(),
                    media_type: (*media).into(),
                    size_bytes: size,
                    mtime: 1_700_100_000 + n as i64,
                    workspace_rel: None,
                    content_hash: Some(format!("fixture-loose-{file_name}")),
                }],
            ),
        )?;
        let id = core("loose ids", cat.assets_for_source(source))?
            .into_iter()
            .find(|a| a.rel_path == *file_name)
            .map(|a| a.asset_id)
            .ok_or_else(|| format!("{file_name} was not catalogued"))?;
        core(
            "loose metrics",
            cat.set_metrics(id, AssetMetrics::default()),
        )?;
        core("loose tags", cat.set_tags(id, "manual", None, &[]))?;
        core("loose tags", cat.set_tags(id, "ai", Some("fixture"), &[]))?;
        core(
            "loose guid",
            cat.record_dependencies(id, None, "uses_texture", &[]),
        )?;
        out.push((id, (*file_name).to_string(), path));
    }
    Ok(out)
}

/// The Unity GUID of the asset (or archive entry) called `name`: 32 hex digits, as Unity writes
/// them and as an archive's folders must be named to be read — derived from the name, so it is
/// the same in every build of the fixture.
fn guid(name: &str) -> String {
    blake3::hash(format!("fixture-guid-{name}").as_bytes()).to_hex()[..32].to_string()
}

/// The version pack `i` states about itself: `1.<i>.0`.
fn pack_version(i: usize) -> String {
    format!("1.{i}.0")
}

/// The engine's layout under `root` — exactly what `lodestash-desktop --serve` derives from the
/// environment [`env_for`] prints (`EngineConfig::os_default` with a private config): the catalog's
/// own workspace beside it, the config's own recycle folder, no OS credential store.
fn layout(root: &Path) -> EngineConfig {
    let dirs = lodestash_engine::paths::AppDirs {
        // Somewhere this catalog is not, so it gets a workspace of its own.
        default_catalog: root.join("no-default").join("catalog.db"),
        config_dir: root.join("config"),
        cache_dir: root.join("cache"),
        workspace_dir: root.join("no-default").join("workspace"),
    };
    let mut cfg = EngineConfig::for_catalog(root.join("catalog.db"), &dirs);
    cfg.os_keychain = false;
    cfg.recycle = lodestash_engine::recycle::Recycle::Folder(cfg.config_dir.join("recycle-bin"));
    cfg
}

/// Build the fixture under `root`, which must hold no catalog: the prototype's 19 assets.
pub fn build(root: &Path) -> Result<Built, String> {
    build_with(root, false)
}

/// [`build`], and with `loose_files` the two deletable assets of [`LOOSE_LIBRARY`] as well.
pub fn build_with(root: &Path, loose_files: bool) -> Result<Built, String> {
    let cfg = layout(root);
    if cfg.catalog.exists() {
        return Err(format!(
            "{} already exists — the fixture is only ever built into an empty folder",
            cfg.catalog.display()
        ));
    }
    io(root, std::fs::create_dir_all(root))?;
    // Nothing identifies, watches or re-scans: the catalog stays exactly what is written here.
    // No cloud endpoint either: the default names a remote preset, and with none saved **Test**
    // answers without anything leaving the machine.
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
            c.api_base_url = String::new();
        })
        .map_err(|e| format!("config: {e}"))?;

    let mut cat = core("open", Catalog::open(&cfg.catalog))?;
    core("media types", cat.seed_media_types())?;

    let lib_root = |i: usize| root.join("libraries").join(LIBRARIES[i].0);
    let mut sources = Vec::new();
    for (i, (name, kind)) in LIBRARIES.iter().enumerate() {
        let dir = lib_root(i);
        io(&dir, std::fs::create_dir_all(&dir))?;
        sources.push(core(
            "library",
            cat.upsert_import_source(name, &dir.to_string_lossy(), kind),
        )?);
    }
    let mut packs = Vec::new();
    for (i, (name, lib, license)) in PACKS.iter().enumerate() {
        // A pack is its archive's path (written below, once its assets are known). Its publisher
        // is its library's name, as the prototype's Packages screen groups them.
        let archive = lib_root(*lib).join(format!("{name}.unitypackage"));
        let id = core(
            "pack",
            cat.upsert_package(
                sources[*lib],
                &archive.to_string_lossy(),
                name,
                Some(LIBRARIES[*lib].0),
                None,
            ),
        )?;
        core(
            "licence",
            cat.set_package_metadata(id, Some(&pack_version(i)), Some(license), None, None),
        )?;
        packs.push(id);
    }
    // Each pack's archive entries: `(guid, Assets/-relative pathname, bytes)`.
    let mut archived: Vec<Vec<(String, String, Vec<u8>)>> = vec![Vec::new(); PACKS.len()];

    let rows = rows();
    let mut ids: HashMap<String, i64> = HashMap::new();
    // One crawl per asset, in the prototype's order, so ids ascend in that order.
    for (n, row) in rows.iter().enumerate() {
        let (pack_name, lib, _) = PACKS[row.pack];
        // An asset of a pack is a file extracted into the catalog's workspace (DATA-MODEL §7).
        let rel = format!("{pack_name}/{}.{}", row.name, row.ext);
        let file = cfg
            .workspace_dir
            .join(pack_name)
            .join(format!("{}.{}", row.name, row.ext));
        if let Some(dir) = file.parent() {
            io(dir, std::fs::create_dir_all(dir))?;
        }
        let bytes = match (row.media, row.hue) {
            ("image", Some((h, s))) => png(tint(h, s))?,
            ("audio", _) => wav(row.metrics.duration_ms.unwrap_or(0) as f64 / 1000.0),
            _ => format!("fixture stand-in for {}\n", row.name).into_bytes(),
        };
        io(&file, std::fs::write(&file, &bytes))?;
        archived[row.pack].push((
            guid(row.name),
            format!("Assets/{pack_name}/{}.{}", row.name, row.ext),
            bytes,
        ));
        let hash = if DUPLICATE.contains(&row.name) {
            "fixture-duplicate-rock".to_string()
        } else {
            format!("fixture-{}", row.name)
        };
        core(
            "crawl",
            cat.record_crawl(
                sources[lib],
                Some(packs[row.pack]),
                &[CrawlRecord {
                    rel_path: rel.clone(),
                    name: row.name.into(),
                    media_type: row.media.into(),
                    size_bytes: row.size,
                    mtime: 1_700_000_000 + n as i64,
                    workspace_rel: Some(rel.clone()),
                    content_hash: Some(hash),
                }],
            ),
        )?;
        let id = core("ids", cat.assets_for_source(sources[lib]))?
            .into_iter()
            .find(|a| a.rel_path == rel)
            .map(|a| a.asset_id)
            .ok_or_else(|| format!("{} was not catalogued", row.name))?;
        ids.insert(row.name.to_string(), id);
    }

    for row in &rows {
        let id = ids[row.name];
        core("metrics", cat.set_metrics(id, row.metrics))?;
        let assign = |value: &str, confidence: Option<f64>| TagAssignment {
            namespace: "free".into(),
            value: value.into(),
            confidence,
        };
        let manual: Vec<_> = row.manual.iter().map(|v| assign(v, None)).collect();
        let ai: Vec<_> = row
            .ai
            .iter()
            .map(|(v, pct)| assign(v, Some(f64::from(*pct) / 100.0)))
            .collect();
        // Written even when empty: that is what clears the "needs tagging" flag.
        core("tags", cat.set_tags(id, "manual", None, &manual))?;
        core("tags", cat.set_tags(id, "ai", Some("fixture"), &ai))?;
        if row.media == "model_3d" {
            if let Some((h, s)) = row.hue {
                core(
                    "preview",
                    cat.set_vector_preview(id, &svg(tint(h, s)), 1, "fixture"),
                )?;
            }
        }
        if row.status != Unidentified {
            // An identified asset is one that is embedded and tagged (DATA-MODEL §8).
            let media = core("media type", cat.media_type_id(row.media))?;
            core(
                "embedding",
                cat.upsert_embedding(
                    id,
                    "fixture",
                    if row.media == "audio" {
                        "audio"
                    } else {
                        "visual"
                    },
                    media,
                    Some(sources[PACKS[row.pack].1]),
                    &[1.0, 0.0, 0.0, 0.0],
                ),
            )?;
        }
    }

    // Links: every asset gets a GUID and its edges in one call — which also clears its
    // dependency-scan flag, so the stand-in bytes are never parsed.
    for row in &rows {
        core(
            "guid",
            cat.record_dependencies(ids[row.name], Some(&guid(row.name)), "uses_texture", &[]),
        )?;
    }
    for row in rows.iter().filter(|r| !r.links.is_empty()) {
        let refs: Vec<String> = row
            .links
            .iter()
            .map(|l| match l {
                Asset(name) => guid(name),
                Missing(file) => (*file).to_string(),
            })
            .collect();
        core(
            "links",
            cat.record_dependencies(ids[row.name], Some(&guid(row.name)), "uses_texture", &refs),
        )?;
    }

    // The packs' archives: the same bytes under the same GUIDs, with a `package.json` stating the
    // version, so a pack reads as present, Sync re-reads something real, and an entry can be
    // pulled from it. Its locators are recorded as an import would; the packs count as unpacked —
    // their assets are already files in the workspace, as the prototype's packs are.
    for (i, (name, lib, _)) in PACKS.iter().enumerate() {
        let archive = lib_root(*lib).join(format!("{name}.unitypackage"));
        let manifest = format!(
            r#"{{"name":"com.fixture.{}","version":"{}"}}"#,
            name.to_lowercase().replace(' ', "-"),
            pack_version(i)
        );
        let manifest_path = format!("Assets/{name}/package.json");
        let manifest_guid = guid(&format!("{name}-package.json"));
        let mut files: Vec<(&str, &str, &[u8])> = archived[i]
            .iter()
            .map(|(g, p, b)| (g.as_str(), p.as_str(), b.as_slice()))
            .collect();
        files.push((&manifest_guid, &manifest_path, manifest.as_bytes()));
        io(
            &archive,
            lodestash_ingest::unitypackage::write_package(&archive, &files),
        )?;
        let entries: Vec<PackageEntryRecord> = io(
            &archive,
            lodestash_ingest::unitypackage::read_manifest(&archive),
        )?
        .into_iter()
        .map(|e| PackageEntryRecord {
            guid: e.guid,
            pathname: e.pathname,
            tar_offset: e.asset_offset.map(|o| o as i64),
            size_bytes: e.asset_size.map(|s| s as i64),
        })
        .collect();
        core("entries", cat.record_package_entries(packs[i], &entries))?;
        core(
            "unpacked",
            cat.mark_package_unpacked(packs[i], archived[i].len()),
        )?;
    }

    add_sealed_pack(&mut cat, sources[SEALED_PACK.1], &lib_root(SEALED_PACK.1))?;

    let loose = if loose_files {
        add_loose_files(&mut cat, root)?
    } else {
        Vec::new()
    };

    core(
        "stage failure",
        cat.record_stage_failure(
            ids[FAILED],
            StageKey::VisualEmbed,
            FailureKind::Failed,
            FAILED_REASON,
        ),
    )?;

    core("statuses", cat.promote_statuses())?;
    for row in rows.iter().filter(|r| r.status == Confirmed) {
        core("confirm", cat.set_confirmed(ids[row.name], true))?;
    }

    for (name, members) in COLLECTIONS {
        let collection = core("collection", cat.create_collection(name))?;
        for member in *members {
            core(
                "collection member",
                cat.collection_add_asset(collection, ids[*member]),
            )?;
        }
    }
    for (name, scope, usage, color, icon) in TRAITS {
        let usage = Some(*usage).filter(|u| !u.is_empty());
        let id = core(
            "trait",
            cat.upsert_trait("free", name, Some(scope), usage, false),
        )?;
        core(
            "trait style",
            cat.set_trait_style(id, Some(color), Some(icon)),
        )?;
    }

    let project_dir = root.join("projects").join(PROJECT);
    let assets_dir = project_dir.join("Assets");
    io(&assets_dir, std::fs::create_dir_all(&assets_dir))?;
    // One write, as the Connect wizard's `register_project` makes it.
    let project = core(
        "project",
        cat.register_project_with(
            &project_dir.to_string_lossy(),
            Some("6000.0.23f1"),
            Some("urp"),
            Some(PROJECT_COLOR),
            Some(PROJECT_DEST),
        ),
    )?;
    core("active project", cat.set_active_project(project))?;
    let specs: Vec<ImportSpec> = rows
        .iter()
        .filter(|r| r.imported)
        .map(|r| ImportSpec {
            asset_id: ids[r.name],
            source_package_id: Some(packs[r.pack]),
            dest_path: format!("Assets/{PROJECT_DEST}/{}.{}", r.name, r.ext),
            unity_guid: None,
            with_deps: false,
        })
        .collect();
    core(
        "imports",
        cat.record_imports(project, &specs, "fixture-imports"),
    )?;

    Ok(Built { cfg, ids, loose })
}

/// The environment `lodestash-desktop --serve` runs the fixture with.
fn env_for(root: &Path) -> serde_json::Value {
    let cfg = layout(root);
    let s = |p: PathBuf| p.to_string_lossy().into_owned();
    serde_json::json!({
        "LODESTASH_CATALOG": s(cfg.catalog),
        "LODESTASH_CONFIG_DIR": s(cfg.config_dir),
        "LODESTASH_CACHE_DIR": s(cfg.cache_dir),
        "LODESTASH_ENGINE_JSON": s(root.join("engine.json")),
        // The stand-in model files are not meshes: nothing should try to trace them.
        "LODESTASH_NO_PREVIEW_DRAIN": "1",
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let loose_files = args.iter().any(|a| a == "--loose-files");
    let dirs: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let unknown = args
        .iter()
        .any(|a| a.starts_with("--") && a != "--loose-files");
    let [dir] = dirs[..] else {
        eprintln!("usage: fixture-catalog <empty dir> [--loose-files]");
        std::process::exit(2);
    };
    if unknown {
        eprintln!("usage: fixture-catalog <empty dir> [--loose-files]");
        std::process::exit(2);
    }
    let root = PathBuf::from(dir);
    match build_with(&root, loose_files) {
        Ok(built) => {
            let mut out = serde_json::json!({
                "assets": built.ids.len() + built.loose.len(),
                "env": env_for(&root),
            });
            if loose_files {
                out["loose"] = built
                    .loose
                    .iter()
                    .map(|(id, name, path)| {
                        serde_json::json!({ "id": id, "name": name, "path": path.to_string_lossy() })
                    })
                    .collect();
            }
            println!("{out}");
        }
        Err(e) => {
            eprintln!("fixture-catalog: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lodestash_engine::appraise::Models;
    use lodestash_engine::{Engine, EngineStatus};

    use super::*;

    /// The engine serves what the prototype draws, and an idle turn leaves it as built.
    #[test]
    fn the_engine_reads_the_prototypes_library_and_leaves_it_alone() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        assert_eq!(built.ids.len(), 19);

        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(Duration::from_secs(5)),
            EngineStatus::Ready
        );
        let check = |when: &str| {
            let lib = engine.read().expect("read model");
            let s = lib.status();
            assert_eq!(
                (s.total_assets, s.unidentified, s.identified, s.confirmed),
                (19, 5, 9, 5),
                "{when}"
            );
            assert_eq!(s.duplicate_groups, 1, "{when}");
            let libraries: Vec<(String, i64)> = s
                .sources
                .iter()
                .map(|l| (l.name.clone(), l.asset_count))
                .collect();
            assert_eq!(
                libraries,
                // The engine lists libraries by name.
                [
                    ("Asset Store".to_string(), 8),
                    ("Human3".to_string(), 2),
                    ("Humble".to_string(), 6),
                    ("Synty".to_string(), 3)
                ],
                "{when}"
            );
        };
        check("as built");
        // The backfills find nothing to measure, trace or scan, and promote nothing. The idle
        // lane ticks on its own; 1.5 s (declared) is several of its turns.
        std::thread::sleep(Duration::from_millis(1500));
        check("after the idle lane has run");

        let cat =
            lodestash_core::catalog::Catalog::open_reader(&built.cfg.catalog).expect("reader");
        let beaver = built.ids["Beaver_LowPoly"];
        let row = &cat.asset_summaries_with_trash(&[beaver]).expect("summary")[0];
        assert_eq!(row.status, "confirmed");
        assert_eq!(row.size_bytes, mb(4.1));
        assert_eq!(row.metrics.tri_count, Some(1248));
        assert_eq!(cat.asset_tag_rows(beaver).expect("tags").len(), 4);
        let cart = cat.related_assets(built.ids["Cart_Wooden"]).expect("links");
        assert_eq!(
            cart.iter()
                .filter(|l| l.outbound)
                .map(|l| l.state.as_str())
                .collect::<Vec<_>>()
                .len(),
            2
        );
        assert!(cart.iter().any(|l| l.state == "missing"));
        assert!(cart
            .iter()
            .any(|l| l.asset_id == Some(built.ids["bark_oak_albedo"])));
    }

    /// The packs group under their libraries' names as publishers, each has a real archive that
    /// Sync can re-read without adding or losing anything, and no cloud endpoint is saved — so
    /// the app gate can press **Test** knowing nothing leaves the machine.
    #[test]
    fn the_packs_have_publishers_and_archives_and_no_endpoint_is_saved() {
        use lodestash_engine::protocol::{dto, Caller, Operations};
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        assert_eq!(
            built.cfg.open_config().read(|c| c.api_base_url.clone()),
            "",
            "Test has nowhere to send"
        );
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(Duration::from_secs(5)),
            EngineStatus::Ready
        );
        let overview = engine
            .package_overview(&Caller::Ui, dto::NoInput {})
            .expect("overview");
        let mut publishers: Vec<&str> = overview
            .packages
            .iter()
            .map(|p| p.publisher.as_str())
            .collect();
        publishers.dedup();
        publishers.sort();
        publishers.dedup();
        assert_eq!(publishers, ["Asset Store", "Human3", "Humble", "Synty"]);
        assert_eq!(
            overview.packages.len(),
            PACKS.len() + 1,
            "and the sealed one"
        );
        for p in &overview.packages {
            assert!(p.archive_present, "{}: its archive is written", p.name);
            assert_eq!(
                p.extracted,
                p.name != SEALED_PACK.0,
                "{}: its assets are files already — but for the sealed pack's",
                p.name
            );
            assert!(p.version.as_deref().is_some_and(|v| v.starts_with("1.")));
        }
        assert_eq!(
            overview.packages.iter().map(|p| p.count).sum::<usize>(),
            19,
            "the archives add no assets"
        );

        // Sync re-reads one: its entries are the archive's, and nothing is added or lost.
        let forest = overview
            .packages
            .iter()
            .find(|p| p.name == "Forest Pack")
            .expect("forest");
        let archive = std::path::PathBuf::from(&forest.package_path);
        let before = std::fs::read(&archive).expect("archive");
        let job = engine
            .sync_package(
                &Caller::Ui,
                dto::PackageArgs {
                    package_id: forest.id,
                },
            )
            .expect("sync");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let done = loop {
            let j = engine.jobs().get(&job.job_id).expect("job").to_wire();
            if j["state"] != "running" && j["state"] != "queued" {
                break j;
            }
            assert!(std::time::Instant::now() < deadline, "sync did not end");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(done["result"]["added"], 0, "{done}");
        assert_eq!(done["result"]["gone"], 0, "{done}");
        assert_eq!(
            done["result"]["entries"].as_u64(),
            Some(forest.count as u64 + 1),
            "its assets and its package.json"
        );
        assert_eq!(std::fs::read(&archive).expect("archive"), before);
        assert_eq!(engine.read().expect("read").status().total_assets, 19);
    }

    /// The sealed pack: its entries are recorded and none is extracted or an asset, so a pick of
    /// one is a real first extraction — the entry's asset is minted, its bytes land in the
    /// workspace, and the archive is only read. The 19 are as built until then.
    #[test]
    fn the_sealed_packs_first_extraction_is_real() {
        use lodestash_engine::protocol::{dto, Caller, Operations};
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(Duration::from_secs(5)),
            EngineStatus::Ready
        );
        let sealed = engine
            .package_overview(&Caller::Ui, dto::NoInput {})
            .expect("overview")
            .packages
            .into_iter()
            .find(|p| p.name == SEALED_PACK.0)
            .expect("the sealed pack");
        assert_eq!((sealed.count, sealed.extracted), (0, false));
        assert_eq!(sealed.publisher, LIBRARIES[SEALED_PACK.1].0);
        let entries = |engine: &Engine| {
            engine
                .package_entries(
                    &Caller::Ui,
                    dto::PackEntriesArgs {
                        package_id: sealed.id,
                        folder: None,
                        limit: None,
                        offset: None,
                    },
                )
                .expect("entries")
        };
        let before = entries(&engine);
        assert_eq!(
            before.total,
            SEALED_ENTRIES.len() + 1,
            "and its package.json"
        );
        assert!(before
            .entries
            .iter()
            .all(|e| !e.extracted && e.asset_id.is_none()));
        let texture = before
            .entries
            .iter()
            .find(|e| e.pathname.as_deref() == Some("Assets/Stone Cliffs/T_Cliff_Albedo.png"))
            .expect("the texture entry");
        assert_eq!(texture.media_type.as_deref(), Some("image"));
        assert_eq!(engine.read().expect("read").status().total_assets, 19);

        let archive = std::path::PathBuf::from(&sealed.package_path);
        let bytes = std::fs::read(&archive).expect("archive");
        let job = engine
            .extract_package_entries(
                &Caller::Ui,
                dto::ExtractEntriesArgs {
                    package_id: sealed.id,
                    guids: vec![texture.guid.clone()],
                },
            )
            .expect("extract");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let j = engine
                .get_job_status(
                    &Caller::Ui,
                    dto::JobArgs {
                        job_id: job.job_id.clone(),
                    },
                )
                .expect("job");
            if !matches!(j.state.as_str(), "queued" | "running") {
                assert_eq!(j.state, "done", "{j:?}");
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the extraction did not end"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // The writer materializes after the worker reports: wait for the entry to say so.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let after = loop {
            let after = entries(&engine);
            let e = after
                .entries
                .iter()
                .find(|e| e.guid == texture.guid)
                .cloned();
            if e.as_ref().is_some_and(|e| e.extracted) {
                break e.expect("the entry");
            }
            assert!(
                std::time::Instant::now() < deadline,
                "never extracted: {e:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(after.asset_id.is_some(), "its asset was minted");
        assert_eq!(after.media_type.as_deref(), Some("image"));
        assert_eq!(
            std::fs::read(&archive).expect("archive"),
            bytes,
            "only read"
        );
        assert_eq!(
            entries(&engine)
                .entries
                .iter()
                .filter(|e| e.extracted)
                .count(),
            1,
            "only the one picked"
        );
    }

    /// `--loose-files`: two assets with files of their own, so Delete can be driven end to end
    /// — into the fixture's own folder bin, never the system's. The 19 are untouched by it.
    #[test]
    fn with_loose_files_delete_runs_end_to_end_into_the_fixtures_bin() {
        use lodestash_engine::protocol::{dto, Caller, Operations};
        let dir = tempfile::tempdir().expect("tmp");
        let built = build_with(dir.path(), true).expect("build");
        assert_eq!((built.ids.len(), built.loose.len()), (19, 2));
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(Duration::from_secs(5)),
            EngineStatus::Ready
        );
        {
            let lib = engine.read().expect("read model");
            let s = lib.status();
            assert_eq!(s.total_assets, 21);
            assert_eq!(
                s.duplicate_groups, 1,
                "the loose files are nobody's duplicate"
            );
        }

        let (id, _, path) = &built.loose[0];
        let detail = engine
            .asset_detail(&Caller::Ui, dto::AssetArgs { id: *id })
            .expect("detail");
        assert!(!detail.summary.in_pack);
        assert_eq!(detail.summary.delete_blocked, None, "Delete is offered");
        let shown = detail.abs_path.expect("a file of its own");
        assert_eq!(shown, path.to_string_lossy());

        let answer = engine
            .delete_asset_files(
                &Caller::Ui,
                dto::DeleteFilesArgs {
                    asset_ids: vec![*id],
                    confirmed_paths: vec![shown],
                },
            )
            .expect("delete");
        assert_eq!(answer.outcomes[0].result, "deleted", "{answer:?}");
        assert!(!path.exists(), "the file left its library folder");
        let bin = built.cfg.config_dir.join("recycle-bin");
        let binned = std::fs::read_dir(&bin).expect("the fixture's bin").count();
        assert_eq!(binned, 1, "it is in {}", bin.display());
        // A pack asset is still refused, with the reason.
        let beaver = built.ids["Beaver_LowPoly"];
        let packed = engine
            .asset_detail(&Caller::Ui, dto::AssetArgs { id: beaver })
            .expect("detail");
        assert!(packed.summary.delete_blocked.is_some());
    }

    /// The failed-assets filter always has one to find, and the project was set up in one write
    /// with its colour and destination; its import run is found by project.
    #[test]
    fn one_asset_has_a_failed_stage_and_the_project_is_set_up() {
        use lodestash_engine::protocol::{dto, Caller, Operations};
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(Duration::from_secs(5)),
            EngineStatus::Ready
        );
        let failed = engine
            .query_assets(
                &Caller::Ui,
                dto::QueryAssetsArgs {
                    failed: Some(true),
                    ..Default::default()
                },
            )
            .expect("query");
        let names: Vec<&str> = failed.assets.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, [FAILED]);

        let projects = engine
            .list_projects(&Caller::Ui, dto::NoInput {})
            .expect("projects");
        let p = &projects.projects[0];
        assert_eq!(p.color.as_deref(), Some(PROJECT_COLOR));
        assert_eq!(p.dest_subfolder.as_deref(), Some(PROJECT_DEST));
        let runs = |project_id| {
            engine
                .recent_imports(
                    &Caller::Ui,
                    dto::ImportBatchesArgs {
                        limit: Some(50),
                        project_id: Some(project_id),
                    },
                )
                .expect("runs")
                .batches
                .len()
        };
        assert_eq!(runs(p.id), 1);
        assert_eq!(runs(p.id + 1000), 0);
    }

    /// It never writes into a folder that already has a catalog.
    #[test]
    fn a_folder_with_a_catalog_is_refused() {
        let dir = tempfile::tempdir().expect("tmp");
        build(dir.path()).expect("first build");
        assert!(build(dir.path()).is_err());
    }
}
