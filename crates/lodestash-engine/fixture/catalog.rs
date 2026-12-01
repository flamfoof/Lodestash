//! The fixture catalog's contents and its builder — the data half of `fixture-catalog.rs`, which
//! says what is in it and why. Split out so the engine's own tests can build the same catalog
//! (`src/tests_read_sql.rs` holds the SQL read path to the snapshot on it) without also compiling
//! the binary's `main` and tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{
    AssetFacts, AssetMetrics, Catalog, CrawlRecord, FailureKind, ImportSpec, PackageEntryRecord,
    StageKey, TagAssignment,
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
pub const LIBRARIES: &[(&str, &str)] = &[
    ("Synty", "folder"),
    ("Human3", "folder"),
    ("Asset Store", "asset_store_cache"),
    ("Humble", "folder"),
];

/// `(name, library index, licence)` per pack.
pub const PACKS: &[(&str, usize, &str)] = &[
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

pub fn mb(n: f64) -> i64 {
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

/// The rest of each asset's stat block as the prototype writes it (`buildAssets()` `rows`): a
/// model's Materials and — Beaver_LowPoly's alone — Rig, a sound's Sample rate and Channels, a
/// picture's Channels and Color space. Where the prototype draws no row the facet stays unknown.
/// A picture's Channels is the engine's own code for the layout the prototype names (`RGB` is
/// `rgb8`), and its colour space is the `.meta`'s (`srgb` | `linear`, DATA-MODEL §14).
fn prototype_facts(name: &str) -> AssetFacts {
    let model = |materials: i64, bones: Option<i64>| AssetFacts {
        material_count: Some(materials),
        bone_count: bones,
        ..Default::default()
    };
    let sound = |rate: i64, channels: i64| AssetFacts {
        sample_rate_hz: Some(rate),
        channels: Some(channels),
        ..Default::default()
    };
    let picture = |format: &str, space: &str| AssetFacts {
        pixel_format: Some(format.into()),
        color_space: Some(space.into()),
        ..Default::default()
    };
    match name {
        "Beaver_LowPoly" => model(2, Some(0)),
        "Rock_Mossy_03" | "Sword_Iron_02" | "Fern_Cluster_01" | "Rock_Mossy_L" => model(1, None),
        "Cart_Wooden" => model(3, None),
        "SM_Asset_0117" => model(4, None),
        "mesh_export_final2" | "untitled_scan_08" => model(2, None),
        "rock_pickup_01" | "footstep_grass_03" | "sword_swing_02" => sound(44_100, 1),
        "audio_23_final" => sound(44_100, 2),
        "ambience_cave_loop" => sound(48_000, 2),
        "bark_oak_albedo" | "tex_0042" | "grass_tile_02" => picture("rgb8", "srgb"),
        "cliff_rock_normal" => picture("rgb8", "linear"),
        "ui_frame_gold" => picture("rgba8", "srgb"),
        _ => AssetFacts::default(),
    }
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
pub const PROJECT_DEST: &str = "Imported";
pub const PROJECT_COLOR: &str = "var(--ls-success)";
/// The asset whose visual embedding is recorded as failed, so the failed-assets filter
/// (`query_assets` `failed`) always has one to find — never zero by luck (plan P7 API gaps 2).
pub const FAILED: &str = "SM_Asset_0117";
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
    /// The asset `--missing-file` added, whose file a scan could not find. `None` without it.
    pub missing: Option<MissingFixture>,
    /// The copies `--duplicates` added ([`COPIES`]' order): `(asset id, name)`. Empty without it.
    pub copies: Vec<(i64, String)>,
}

/// `--missing-file`: one asset of [`MOVED_LIBRARY`] whose file is missing where the catalog has
/// it, and is now in a subfolder of the library (the same bytes) — beside a file of other bytes.
pub struct MissingFixture {
    pub asset_id: i64,
    pub name: String,
    /// The library's folder.
    pub library: PathBuf,
    /// Where the catalog has it — no file is there.
    pub was: PathBuf,
    /// The same bytes, where it went.
    pub moved_to: PathBuf,
    /// A file of other bytes, in the library, catalogued as nothing.
    pub edited: PathBuf,
}

/// A ninth pack whose archive is recorded but was never extracted (plan P7 API gaps 3): its
/// entries are listed by `package_entries` with `extracted: false` and no asset, so the pack
/// browser can drive a **first** extraction for real — every other pack's entries are files in
/// the workspace already. `(name, library index, licence)`; its publisher is its library's name.
pub const SEALED_PACK: (&str, usize, &str) = ("Stone Cliffs", 0, "Synty EULA");
/// Its entries: `(file name, media type)`; `None` is a file Lodestash does not catalogue.
pub const SEALED_ENTRIES: &[(&str, Option<&str>)] = &[
    ("SM_Cliff_01.fbx", Some("model_3d")),
    ("T_Cliff_Albedo.png", Some("image")),
    ("Rockfall.wav", Some("audio")),
    ("CliffSpawner.cs", None),
    // Designs 9: a prefab whose hierarchy the pack browser reads from the archive, and a file
    // with neither a picture nor anything to read (the pane says why).
    ("SM_Cliff_01.prefab", None),
    ("Cliffs_Readme.pdf", None),
];

/// `CliffSpawner.cs` in the sealed pack: a script the pack browser shows as text.
const SEALED_SPAWNER_CS: &str = "using UnityEngine;

namespace StoneCliffs
{
    /// Drops a rock from the cliff's ledge now and then.
    public class CliffSpawner : MonoBehaviour
    {
        public GameObject rock;
        public float interval = 4f;

        void Start() => InvokeRepeating(nameof(Drop), interval, interval);

        void Drop() => Instantiate(rock, transform.position, Quaternion.identity);
    }
}
";

/// `SM_Cliff_01.prefab` in the sealed pack: Unity YAML — the cliff (its mesh, renderer and
/// collider), a ledge holding two rocks, and a spawner carrying `CliffSpawner.cs` by its GUID.
fn sealed_cliff_prefab() -> String {
    let object = |go: u32, t: u32, name: &str, father: u32, kids: &[u32], extra: &[u32]| {
        let mut y = format!(
            "--- !u!1 &{go}\nGameObject:\n  m_Component:\n  - component: {{fileID: {t}}}\n"
        );
        for c in extra {
            y += &format!("  - component: {{fileID: {c}}}\n");
        }
        y += &format!(
            "  m_Name: {name}\n--- !u!4 &{t}\nTransform:\n  m_GameObject: {{fileID: {go}}}\n"
        );
        if kids.is_empty() {
            y += "  m_Children: []\n";
        } else {
            y += "  m_Children:\n";
            for k in kids {
                y += &format!("  - {{fileID: {k}}}\n");
            }
        }
        y += &format!("  m_Father: {{fileID: {father}}}\n");
        y
    };
    let component = |id: u32, class: u32, kind: &str, go: u32| {
        format!("--- !u!{class} &{id}\n{kind}:\n  m_GameObject: {{fileID: {go}}}\n")
    };
    let mut y = String::from("%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n");
    y += &object(100, 400, "SM_Cliff_01", 0, &[401, 404], &[3300, 2300, 6400]);
    y += &format!(
        "--- !u!33 &3300\nMeshFilter:\n  m_GameObject: {{fileID: 100}}\n  m_Mesh: {{fileID: 4300000, guid: {}, type: 3}}\n",
        guid("SM_Cliff_01.fbx")
    );
    y += &component(2300, 23, "MeshRenderer", 100);
    y += &component(6400, 64, "MeshCollider", 100);
    y += &object(101, 401, "Ledge", 400, &[402, 403], &[]);
    y += &object(102, 402, "Rock_A", 401, &[], &[]);
    y += &object(103, 403, "Rock_B", 401, &[], &[]);
    y += &object(104, 404, "Spawner", 400, &[], &[11400]);
    y += &format!(
        "--- !u!114 &11400\nMonoBehaviour:\n  m_GameObject: {{fileID: 104}}\n  m_Script: {{fileID: 11500000, guid: {}, type: 3}}\n",
        guid("CliffSpawner.cs")
    );
    y
}

/// `SM_Cliff_01.fbx` in the sealed pack: a small ASCII FBX 7.4 wedge (six corners, two
/// triangles and three quads) — a real model the pack browser draws before extraction.
const SEALED_CLIFF_FBX: &str = "; FBX 7.4.0 project file
FBXHeaderExtension:  {
\tFBXHeaderVersion: 1003
\tFBXVersion: 7400
}
Objects:  {
\tGeometry: 100, \"Geometry::Cliff\", \"Mesh\" {
\t\tVertices: *18 {
\t\t\ta: 0,0,0,2,0,0,0,0,1,0,1.5,0,2,1.2,0,0,1.5,1
\t\t}
\t\tPolygonVertexIndex: *18 {
\t\t\ta: 0,1,-3,3,5,-5,0,3,4,-2,0,2,5,-4,1,4,5,-3
\t\t}
\t\tGeometryVersion: 124
\t}
\tModel: 200, \"Model::SM_Cliff_01\", \"Mesh\" {
\t\tVersion: 232
\t}
}
Connections:  {
\tC: \"OO\",200,0
\tC: \"OO\",100,200
}
";

/// `T_Cliff_Albedo.png`'s `asset.meta` in the sealed pack: an albedo, imported sRGB.
const SEALED_ALBEDO_META: &str =
    "fileFormatVersion: 2\nTextureImporter:\n  sRGBTexture: 1\n  textureType: 0\n";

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
    let mut files: Vec<(String, String, Vec<u8>, Option<String>)> = Vec::new();
    for (file, media) in SEALED_ENTRIES {
        let bytes = match media {
            Some("image") => png(tint(30.0, 20.0))?,
            Some("audio") => wav(0.5),
            // A real model, so the pack browser draws it from the archive before extraction.
            Some("model_3d") => SEALED_CLIFF_FBX.as_bytes().to_vec(),
            _ if file.ends_with(".cs") => SEALED_SPAWNER_CS.as_bytes().to_vec(),
            _ if file.ends_with(".prefab") => sealed_cliff_prefab().into_bytes(),
            _ => format!("fixture stand-in for {file}\n").into_bytes(),
        };
        // The picture's Unity import settings travel in the archive as its `asset.meta`.
        let meta = (*media == Some("image")).then(|| SEALED_ALBEDO_META.to_string());
        files.push((guid(file), format!("Assets/{name}/{file}"), bytes, meta));
    }
    let manifest = format!(
        r#"{{"name":"com.fixture.stone-cliffs","version":"{}"}}"#,
        pack_version(PACKS.len())
    );
    files.push((
        guid(&format!("{name}-package.json")),
        format!("Assets/{name}/package.json"),
        manifest.into_bytes(),
        None,
    ));
    let refs: Vec<(&str, &str, &[u8], Option<&str>)> = files
        .iter()
        .map(|(g, p, b, m)| (g.as_str(), p.as_str(), b.as_slice(), m.as_deref()))
        .collect();
    io(
        &archive,
        lodestash_ingest::unitypackage::write_package_with_meta(&archive, &refs),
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
        color_space: e.meta.color_space.map(|c| c.code().to_string()),
        measure: e.measure,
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

/// The copies `--duplicates` adds: the prototype's `dupExtras`, each another pack's copy of one
/// of the 19 — `(name, extension, media type, pack index, the asset it copies, identified,
/// size in MB, metrics, near)`.
/// A copy with `near` is the same picture in other bytes (a perceptual hash `near` bits from the
/// one it copies); without, it is the same bytes (its content hash). With them the review queue
/// holds the prototype's four groups: Rock_Mossy_03 / Rock_Mossy_L (already a pair), Sword_Iron_02
/// twice, grass_tile_02 against two copies, rock_pickup_01 twice.
type Copy = (
    &'static str,
    &'static str,
    &'static str,
    usize,
    &'static str,
    bool,
    f64,
    fn() -> AssetMetrics,
    Option<u8>,
);
const COPIES: &[Copy] = &[
    (
        "Sword_Iron_02",
        "fbx",
        "model_3d",
        3,
        "Sword_Iron_02",
        true,
        3.2,
        || tris(2104),
        None,
    ),
    (
        "Grass_Ground_D",
        "png",
        "image",
        2,
        "grass_tile_02",
        false,
        1.4,
        || px(1024),
        Some(1),
    ),
    (
        "grass_tile_02_old",
        "png",
        "image",
        3,
        "grass_tile_02",
        true,
        0.6,
        || px(512),
        Some(2),
    ),
    (
        "rock_pickup_01",
        "wav",
        "audio",
        5,
        "rock_pickup_01",
        true,
        0.2,
        || secs(1.2),
        None,
    ),
];

/// Add [`COPIES`] to their packs, as extracted files of the workspace like the 19; and give
/// grass_tile_02 its perceptual hash, so its copies are near it. Their ids, in [`COPIES`]' order.
fn add_duplicate_copies(
    cat: &mut Catalog,
    cfg: &EngineConfig,
    sources: &[i64],
    packs: &[i64],
    ids: &HashMap<String, i64>,
) -> Result<Vec<i64>, String> {
    let phash =
        |bits: u8| -> [u8; 8] { [(1u16 << bits).wrapping_sub(1) as u8, 0, 0, 0, 0, 0, 0, 0] };
    core(
        "near hash",
        cat.set_perceptual_hash(ids["grass_tile_02"], Some(phash(0))),
    )?;
    let mut out = Vec::new();
    for (n, (name, ext, media, pack, of, identified, size, metrics, near)) in
        COPIES.iter().enumerate()
    {
        let (pack_name, lib, _) = PACKS[*pack];
        let rel = format!("{pack_name}/{name}.{ext}");
        let file = cfg
            .workspace_dir
            .join(pack_name)
            .join(format!("{name}.{ext}"));
        if let Some(dir) = file.parent() {
            io(dir, std::fs::create_dir_all(dir))?;
        }
        // A picture is a picture (its thumbnail is drawn from it); anything else a stand-in.
        let bytes = match *media {
            "image" => png(tint(112.0, 45.0))?,
            "audio" => wav(1.2),
            _ => format!("fixture copy of {of}\n").into_bytes(),
        };
        io(&file, std::fs::write(&file, &bytes))?;
        let hash = match near {
            Some(_) => format!("fixture-copy-{name}"),
            None => format!("fixture-{of}"),
        };
        core(
            "copy crawl",
            cat.record_crawl(
                sources[lib],
                Some(packs[*pack]),
                &[CrawlRecord {
                    rel_path: rel.clone(),
                    name: (*name).into(),
                    media_type: (*media).into(),
                    size_bytes: mb(*size),
                    mtime: 1_700_200_000 + n as i64,
                    workspace_rel: Some(rel.clone()),
                    content_hash: Some(hash),
                }],
            ),
        )?;
        let id = core("copy ids", cat.assets_for_source(sources[lib]))?
            .into_iter()
            .find(|a| a.rel_path == rel)
            .map(|a| a.asset_id)
            .ok_or_else(|| format!("the copy {name} was not catalogued"))?;
        core(
            "copy metrics",
            cat.set_measured(id, metrics(), &prototype_facts(of)),
        )?;
        core("copy tags", cat.set_tags(id, "manual", None, &[]))?;
        // An identified copy carries the model's tags the prototype gives it (an asset is identified
        // once it is embedded and tagged, DATA-MODEL §8); the Unidentified one none.
        let ai: &[(&str, f64)] = match (*name, *identified) {
            (_, false) => &[],
            ("Sword_Iron_02", _) => &[("sword", 0.95), ("weapon", 0.90)],
            ("grass_tile_02_old", _) => &[("grass", 0.91), ("ground", 0.77)],
            _ => &[("rock", 0.88), ("stone", 0.71)],
        };
        let ai: Vec<TagAssignment> = ai
            .iter()
            .map(|(value, confidence)| TagAssignment {
                namespace: "free".into(),
                value: (*value).into(),
                confidence: Some(*confidence),
            })
            .collect();
        core("copy tags", cat.set_tags(id, "ai", Some("fixture"), &ai))?;
        core(
            "copy guid",
            cat.record_dependencies(id, Some(&guid(&rel)), "uses_texture", &[]),
        )?;
        if let Some(bits) = near {
            core("near hash", cat.set_perceptual_hash(id, Some(phash(*bits))))?;
        }
        if *identified {
            let media_id = core("media type", cat.media_type_id(media))?;
            core(
                "copy embedding",
                cat.upsert_embedding(
                    id,
                    "fixture",
                    if *media == "audio" { "audio" } else { "visual" },
                    media_id,
                    Some(sources[lib]),
                    &[1.0, 0.0, 0.0, 0.0],
                ),
            )?;
        }
        out.push(id);
    }
    Ok(out)
}

/// The library `--missing-file` adds.
const MOVED_LIBRARY: &str = "Moved files";

/// Add [`MOVED_LIBRARY`] with one asset, `Ember.png`, catalogued with its real BLAKE3 (so the
/// relink's content check has something true to compare) and flagged missing by a scan that did
/// not find it; its bytes now at `Moved/Ember.png`, and other bytes at `Ember_edited.png`.
fn add_missing_file(cat: &mut Catalog, root: &Path) -> Result<MissingFixture, String> {
    let dir = root.join("libraries").join(MOVED_LIBRARY);
    io(&dir, std::fs::create_dir_all(dir.join("Moved")))?;
    let source = core(
        "moved library",
        cat.upsert_import_source(MOVED_LIBRARY, &dir.to_string_lossy(), "folder"),
    )?;
    let bytes = png(tint(18.0, 80.0))?;
    let name = "Ember.png";
    core(
        "moved crawl",
        cat.record_crawl(
            source,
            None,
            &[CrawlRecord {
                rel_path: name.into(),
                name: name.into(),
                media_type: "image".into(),
                size_bytes: bytes.len() as i64,
                mtime: 1_700_200_000,
                workspace_rel: None,
                content_hash: Some(blake3::hash(&bytes).to_hex().to_string()),
            }],
        ),
    )?;
    let asset_id = core("moved ids", cat.assets_for_source(source))?
        .into_iter()
        .find(|a| a.rel_path == name)
        .map(|a| a.asset_id)
        .ok_or_else(|| format!("{name} was not catalogued"))?;
    core(
        "moved metrics",
        cat.set_metrics(asset_id, AssetMetrics::default()),
    )?;
    core("moved tags", cat.set_tags(asset_id, "manual", None, &[]))?;
    core(
        "moved tags",
        cat.set_tags(asset_id, "ai", Some("fixture"), &[]),
    )?;
    core(
        "moved guid",
        cat.record_dependencies(asset_id, None, "uses_texture", &[]),
    )?;
    // The scan that did not find it.
    core(
        "moved missing",
        cat.reconcile_missing(source, &std::collections::HashSet::new()),
    )?;
    let moved_to = dir.join("Moved").join(name);
    io(&moved_to, std::fs::write(&moved_to, &bytes))?;
    let edited = dir.join("Ember_edited.png");
    io(&edited, std::fs::write(&edited, png(tint(200.0, 60.0))?))?;
    Ok(MissingFixture {
        asset_id,
        name: name.into(),
        was: dir.join(name),
        library: dir,
        moved_to,
        edited,
    })
}

/// Build a **first run** under `root`: a catalog with no library, no project and no asset, the
/// config as [`build_with`] sets it with the first-run panel left on, and a folder of two files
/// beside it (`<root>/first-library`) for the panel to add. Returns that folder.
pub fn build_empty(root: &Path) -> Result<(EngineConfig, PathBuf), String> {
    let cfg = layout(root);
    if cfg.catalog.exists() {
        return Err(format!(
            "{} already exists — the fixture is only ever built into an empty folder",
            cfg.catalog.display()
        ));
    }
    io(root, std::fs::create_dir_all(root))?;
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
            c.api_base_url = String::new();
            c.skip_onboarding = false;
        })
        .map_err(|e| format!("config: {e}"))?;
    let cat = core("open", Catalog::open(&cfg.catalog))?;
    core("media types", cat.seed_media_types())?;
    let first = root.join("first-library");
    io(&first, std::fs::create_dir_all(&first))?;
    let pebble = first.join("Pebble.png");
    io(&pebble, std::fs::write(&pebble, png(tint(0.3, 0.2))?))?;
    let chime = first.join("Chime.wav");
    io(&chime, std::fs::write(&chime, wav(0.5)))?;
    Ok((cfg, first))
}

/// The Unity GUID of the asset (or archive entry) called `name`: 32 hex digits, as Unity writes
/// them and as an archive's folders must be named to be read — derived from the name, so it is
/// the same in every build of the fixture.
fn guid(name: &str) -> String {
    blake3::hash(format!("fixture-guid-{name}").as_bytes()).to_hex()[..32].to_string()
}

/// [`LONE_SOUND`]'s `asset.meta` in its pack's archive, as Unity exports an audio clip's.
pub fn lone_sound_meta() -> String {
    format!(
        "fileFormatVersion: 2\nguid: {}\nAudioImporter:\n  serializedVersion: 7\n  loadInBackground: 0\n",
        guid(LONE_SOUND)
    )
}

/// The version pack `i` states about itself: `1.<i>.0`.
fn pack_version(i: usize) -> String {
    format!("1.{i}.0")
}

/// The engine's layout under `root` — exactly what `lodestash-desktop --serve` derives from the
/// environment [`env_for`] prints (`EngineConfig::os_default` with a private config): the catalog's
/// own workspace beside it, the config's own recycle folder, no OS credential store.
pub fn layout(root: &Path) -> EngineConfig {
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
    build_with_extras(root, loose_files, false)
}

/// [`build_with`], and with `missing_file` the missing asset of [`MOVED_LIBRARY`] as well.
pub fn build_with_extras(
    root: &Path,
    loose_files: bool,
    missing_file: bool,
) -> Result<Built, String> {
    build_all(root, loose_files, missing_file, false, false)
}

/// [`build`], and with `duplicates` the copies of [`COPIES`] as well — the prototype's four
/// duplicate groups.
pub fn build_with_duplicates(root: &Path) -> Result<Built, String> {
    build_all(root, false, false, true, false)
}

/// The asset `--lone-sound` encodes under a model of its own ([`LONE_MODEL`]): the prototype's
/// sound that "is encoded and has nothing near it" (designs 2 §5, state `similar+none`).
pub const LONE_SOUND: &str = "ambience_cave_loop";

/// The model only [`LONE_SOUND`] is encoded by under `--lone-sound` — as the first asset a newly
/// installed model has re-encoded is, while every other still carries the old model's vector.
/// Find similar ranks within one model's vectors, so nothing is near it.
pub const LONE_MODEL: &str = "fixture-lone";

/// Every flag of `fixture-catalog` but `--empty`.
pub fn build_all(
    root: &Path,
    loose_files: bool,
    missing_file: bool,
    duplicates: bool,
    lone_sound: bool,
) -> Result<Built, String> {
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
        core(
            "metrics",
            cat.set_measured(id, row.metrics, &prototype_facts(row.name)),
        )?;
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
                    if lone_sound && row.name == LONE_SOUND {
                        LONE_MODEL
                    } else {
                        "fixture"
                    },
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
        // The lone sound carries the `asset.meta` Unity exports with every entry, so a Level 1
        // import of it brings its GUID along (ADR-0040; the app gate's import run checks it).
        // The others carry none — a sound's meta is read by nothing else, so no measured state
        // changes.
        let lone_meta = lone_sound_meta();
        let mut files: Vec<(&str, &str, &[u8], Option<&str>)> = archived[i]
            .iter()
            .map(|(g, p, b)| {
                let meta = (*g == guid(LONE_SOUND)).then_some(lone_meta.as_str());
                (g.as_str(), p.as_str(), b.as_slice(), meta)
            })
            .collect();
        files.push((&manifest_guid, &manifest_path, manifest.as_bytes(), None));
        io(
            &archive,
            lodestash_ingest::unitypackage::write_package_with_meta(&archive, &files),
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
            color_space: e.meta.color_space.map(|c| c.code().to_string()),
            measure: e.measure,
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
    let missing = if missing_file {
        Some(add_missing_file(&mut cat, root)?)
    } else {
        None
    };
    let copies = if duplicates {
        add_duplicate_copies(&mut cat, &cfg, &sources, &packs, &ids)?
            .into_iter()
            .zip(COPIES.iter().map(|c| c.0.to_string()))
            .collect()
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
            written: None,
            meta_written: None,
        })
        .collect();
    core(
        "imports",
        cat.record_imports(project, &specs, "fixture-imports"),
    )?;
    // The copies those imports left in the project: a record whose file is gone is not "in the
    // project" (ENGINE-API §5.4), so without them the tray's conflict state could not be reached.
    for spec in &specs {
        let copy = project_dir.join(&spec.dest_path);
        if let Some(dir) = copy.parent() {
            io(dir, std::fs::create_dir_all(dir))?;
        }
        io(
            &copy,
            std::fs::write(&copy, b"a copy an earlier import left in the project"),
        )?;
    }

    Ok(Built {
        cfg,
        ids,
        loose,
        missing,
        copies,
    })
}
