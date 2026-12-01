//! ADR-0040: a Level 1 import carries each file's own `.meta`, so the GUIDs — and the references
//! between what is copied together — survive the copy; a GUID the project already has is never
//! written again, and the run says what it could not keep. Every library, archive and Unity
//! project here is a temp dir; no plugin polls.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, CrawlRecord, InPackClass, PackageEntryRecord};
use lodestash_protocol::dto::*;
use lodestash_protocol::{Caller, Operations};
use serde_json::Value;

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;
const SETTLE: Duration = Duration::from_secs(5);

fn g(c: char) -> String {
    c.to_string().repeat(32)
}

/// A `.meta` as Unity writes one: its GUID, then the importer's settings.
fn meta(guid: &str, importer: &str, extra: &str) -> String {
    format!("fileFormatVersion: 2\nguid: {guid}\n{importer}:\n  serializedVersion: 2\n{extra}")
}

/// The library is a Unity project's folder: each file has its `.meta` beside it.
/// `BoulderPrefab.prefab` uses the mesh `BoulderMesh.fbx` and the material `BoulderMat.mat`,
/// which uses `BoulderTex.png`; `Lonely.prefab` names one GUID nothing has and one the project
/// already has. The pack `Props.unitypackage` holds `Crate.png` (in the pack) and `Barrel.png`
/// (extracted into the workspace), each with its `asset.meta`.
struct World {
    engine: Engine,
    cfg: EngineConfig,
    lib: PathBuf,
    project: PathBuf,
    ids: HashMap<String, i64>,
    /// Each library file's `.meta` text, by asset name.
    metas: HashMap<String, String>,
}

const PREFAB: char = 'a';
const MESH: char = 'b';
const MAT: char = 'c';
const TEX: char = 'd';
const LONELY: char = 'e';
const NOWHERE: char = 'f';
const THEIRS: char = '1';
const CRATE: char = '2';
const BARREL: char = '3';

impl World {
    fn id(&self, name: &str) -> i64 {
        self.ids[name]
    }

    fn file(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.project.join(rel)).ok()
    }

    fn tree(&self) -> Vec<String> {
        tree(&self.project)
    }

    fn imported(&self, names: &[&str], deps: bool, existing: ExistingChoice) -> Value {
        let answer = self
            .engine
            .import_to_project(
                &UI,
                ImportRequest {
                    asset_ids: names.iter().map(|n| self.id(n)).collect(),
                    project_id: None,
                    dest_subfolder: None,
                    with_dependencies: deps,
                    existing,
                },
            )
            .expect("the import answers");
        match answer {
            ImportAnswer::Started(s) => {
                assert_eq!(s.bridge, ImportBridge::Copy, "no plugin polls: Level 1");
                ended(&self.engine, &s.job.job_id)
            }
            other => panic!("a job: {other:?}"),
        }
    }

    /// `(dest_path, unity_guid)` of each record in `batch`.
    fn records(&self, batch: &str) -> Vec<(String, Option<String>)> {
        let c = rusqlite::Connection::open(&self.cfg.catalog).unwrap();
        let mut s = c
            .prepare("SELECT dest_path, unity_guid FROM import_record WHERE batch_id = ?1 ORDER BY dest_path")
            .unwrap();
        s.query_map([batch], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
}

fn tree(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let link = fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink());
            if p.is_dir() && !link {
                walk(&p, base, out);
            } else {
                out.push(
                    p.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn ended(engine: &Engine, job_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE;
    loop {
        let job = engine.jobs().get(job_id).expect("the job").to_wire();
        if !matches!(
            job["state"].as_str(),
            Some("running" | "queued" | "awaiting_approval")
        ) {
            return job;
        }
        assert!(Instant::now() < deadline, "job {job_id} never ended: {job}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A directory link at `link` to `target`: a junction on Windows, a symlink elsewhere.
fn dir_link(link: &Path, target: &Path) {
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("mklink runs");
        assert!(made.status.success(), "junction: {made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("symlink");
}

fn world(root: &Path) -> World {
    let lib = root.join("lib");
    let project = root.join("Game");
    fs::create_dir_all(&lib).unwrap();
    fs::create_dir_all(project.join("Assets")).unwrap();
    let mut metas = HashMap::new();
    let files: [(&str, &str, String, String); 6] = [
        (
            "BoulderPrefab.prefab",
            "model_3d",
            format!(
                "--- !u!33 &1\nMeshFilter:\n  m_Mesh: {{fileID: 4300000, guid: {}, type: 3}}\n--- !u!23 &2\nMeshRenderer:\n  m_Materials:\n  - {{fileID: 2100000, guid: {}, type: 2}}\n",
                g(MESH),
                g(MAT)
            ),
            meta(&g(PREFAB), "PrefabImporter", ""),
        ),
        (
            "BoulderMesh.fbx",
            "model_3d",
            "fbx bytes".into(),
            meta(
                &g(MESH),
                "ModelImporter",
                &format!(
                    "  externalObjects:\n  - first:\n      type: UnityEngine:Material\n    second: {{fileID: 2100000, guid: {}, type: 2}}\n",
                    g(MAT)
                ),
            ),
        ),
        (
            "BoulderMat.mat",
            "material",
            format!(
                "Material:\n  m_Shader: {{fileID: 46, guid: 0000000000000000f000000000000000, type: 0}}\n  m_SavedProperties:\n    m_TexEnvs:\n    - _MainTex:\n        m_Texture: {{fileID: 2800000, guid: {}, type: 3}}\n",
                g(TEX)
            ),
            meta(&g(MAT), "NativeFormatImporter", ""),
        ),
        (
            "BoulderTex.png",
            "image",
            "png bytes".into(),
            meta(&g(TEX), "TextureImporter", "  sRGBTexture: 1\n"),
        ),
        // The same texture under another name — the same GUID (a second copy of one pack).
        (
            "BoulderTexCopy.png",
            "image",
            "png bytes".into(),
            meta(&g(TEX), "TextureImporter", "  sRGBTexture: 1\n"),
        ),
        (
            "Lonely.prefab",
            "model_3d",
            format!(
                "MeshFilter:\n  m_Mesh: {{fileID: 4300000, guid: {}, type: 3}}\nMonoBehaviour:\n  m_Script: {{fileID: 11500000, guid: {}, type: 3}}\n",
                g(NOWHERE),
                g(THEIRS)
            ),
            meta(&g(LONELY), "PrefabImporter", ""),
        ),
    ];
    for (file, _, body, m) in &files {
        fs::write(lib.join(file), body).unwrap();
        fs::write(lib.join(format!("{file}.meta")), m).unwrap();
        metas.insert(file.rsplit_once('.').unwrap().0.to_string(), m.clone());
    }

    // The pack: Crate in it, Barrel extracted — both with the `asset.meta` Unity exported.
    let archive = lib.join("Props.unitypackage");
    let crate_meta = meta(&g(CRATE), "TextureImporter", "  sRGBTexture: 1\n");
    let barrel_meta = meta(&g(BARREL), "TextureImporter", "  sRGBTexture: 0\n");
    metas.insert("Crate".into(), crate_meta.clone());
    metas.insert("Barrel".into(), barrel_meta.clone());
    let (crate_guid, barrel_guid) = (g(CRATE), g(BARREL));
    lodestash_ingest::unitypackage::write_package_with_meta(
        &archive,
        &[
            (
                crate_guid.as_str(),
                "Assets/Props/Crate.png",
                b"crate payload".as_slice(),
                Some(crate_meta.as_str()),
            ),
            (
                barrel_guid.as_str(),
                "Assets/Props/Barrel.png",
                b"barrel payload".as_slice(),
                Some(barrel_meta.as_str()),
            ),
        ],
    )
    .expect("archive");
    let entries: Vec<PackageEntryRecord> = lodestash_ingest::unitypackage::read_manifest(&archive)
        .expect("manifest")
        .into_iter()
        .map(|e| PackageEntryRecord {
            size_bytes: e.asset_size.map(|s| s as i64),
            guid: e.guid,
            pathname: e.pathname,
            tar_offset: e.asset_offset.map(|o| o as i64),
            color_space: None,
            measure: Default::default(),
        })
        .collect();

    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    // Barrel's extracted copy in the workspace: the payload alone, as an extraction leaves it.
    let barrel_rel = "props/Barrel.png";
    let barrel_file = cfg.workspace_dir.join(barrel_rel);
    fs::create_dir_all(barrel_file.parent().unwrap()).unwrap();
    fs::write(&barrel_file, "barrel payload").unwrap();

    let mut ids = HashMap::new();
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        let recs: Vec<CrawlRecord> = files
            .iter()
            .map(|(file, media, _, _)| CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: (*file).into(),
                name: file.rsplit_once('.').unwrap().0.into(),
                media_type: (*media).into(),
                size_bytes: 10,
                mtime: 1,
            })
            .collect();
        c.record_crawl(src, None, &recs).unwrap();
        let pack = c
            .upsert_package(src, &archive.to_string_lossy(), "Props", None, None)
            .unwrap();
        c.record_package_entries(pack, &entries).unwrap();
        c.mint_in_pack_assets(
            pack,
            &HashMap::from([(
                g(CRATE),
                InPackClass {
                    name: "Crate".into(),
                    media_type: "image".into(),
                },
            )]),
        )
        .unwrap();
        c.record_crawl(
            src,
            Some(pack),
            &[CrawlRecord {
                workspace_rel: Some(barrel_rel.into()),
                content_hash: None,
                rel_path: barrel_rel.into(),
                name: "Barrel".into(),
                media_type: "image".into(),
                size_bytes: 14,
                mtime: 1,
            }],
        )
        .unwrap();
        let all = c.recent_asset_ids(50).unwrap();
        for row in c.asset_summaries(&all).unwrap() {
            ids.insert(row.name.clone(), row.id);
        }
        // Barrel's GUID, as the dependency harvest records it: how its pack entry is found.
        c.record_dependencies(ids["Barrel"], Some(&g(BARREL)), "uses_texture", &[])
            .unwrap();
        let pid = c
            .register_project_with(&project.to_string_lossy(), None, None, None, None)
            .unwrap();
        c.set_active_project(pid).unwrap();
    }
    // The closure: the prefab uses the mesh and the material, the material the texture.
    let conn = rusqlite::Connection::open(&cfg.catalog).unwrap();
    for (n, (from, to)) in [
        ("BoulderPrefab", "BoulderMesh"),
        ("BoulderPrefab", "BoulderMat"),
        ("BoulderMat", "BoulderTex"),
    ]
    .iter()
    .enumerate()
    {
        conn.execute(
            "INSERT INTO asset_relationship (id, from_asset_id, to_asset_id, kind, source, state)
             VALUES (?1, ?2, ?3, 'uses_texture', 'unity_meta', 'resolved')",
            [900 + n as i64, ids[*from], ids[*to]],
        )
        .unwrap();
    }
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    engine.set_unity_cache_roots(Vec::new());
    World {
        engine,
        cfg,
        lib,
        project,
        ids,
        metas,
    }
}

/// The headline case (release review M6): a prefab, its mesh, its material and the material's
/// texture copied together each bring their own `.meta`, so every GUID reference between them
/// still resolves in Unity. The GUIDs are recorded; the library is only read.
#[test]
fn a_prefab_its_mesh_material_and_texture_keep_their_guids() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let lib_before = tree(&w.lib);
    let job = w.imported(&["BoulderPrefab"], true, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    let r = &job["result"];
    assert_eq!(
        (
            &r["recorded"],
            &r["guids_kept"],
            &r["guids_reassigned"],
            &r["outside"]
        ),
        (
            &Value::from(4),
            &Value::from(4),
            &Value::from(0),
            &Value::from(0)
        ),
        "{job}"
    );
    for name in [
        "BoulderPrefab.prefab",
        "BoulderMesh.fbx",
        "BoulderMat.mat",
        "BoulderTex.png",
    ] {
        let stem = name.rsplit_once('.').unwrap().0;
        assert_eq!(
            w.file(&format!("Assets/Lodestash/{name}.meta")).as_deref(),
            Some(w.metas[stem].as_str()),
            "{name} keeps its own .meta, byte for byte"
        );
    }
    assert_eq!(
        w.tree().len(),
        8,
        "four files, four metas, no temp file: {:?}",
        w.tree()
    );
    let batch = r["batch_id"].as_str().unwrap();
    assert_eq!(
        w.records(batch),
        [
            ("Assets/Lodestash/BoulderMat.mat".into(), Some(g(MAT))),
            ("Assets/Lodestash/BoulderMesh.fbx".into(), Some(g(MESH))),
            (
                "Assets/Lodestash/BoulderPrefab.prefab".into(),
                Some(g(PREFAB))
            ),
            ("Assets/Lodestash/BoulderTex.png".into(), Some(g(TEX))),
        ],
        "the carried GUIDs are the records'"
    );
    assert_eq!(tree(&w.lib), lib_before, "the library is only read");
}

/// A GUID the project already has — for another file — is never written a second time: that
/// file's `.meta` is left out (Unity mints a fresh GUID), the project's own file is untouched,
/// and the run counts it. References to it still resolve to the project's file, so they are not
/// counted twice.
#[test]
fn a_guid_already_in_the_project_is_not_written_again_and_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let theirs = w.project.join("Assets/Theirs");
    fs::create_dir_all(&theirs).unwrap();
    fs::write(theirs.join("Other.png"), "theirs").unwrap();
    let their_meta = meta(&g(TEX), "TextureImporter", "");
    fs::write(theirs.join("Other.png.meta"), &their_meta).unwrap();

    let job = w.imported(&["BoulderPrefab"], true, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    let r = &job["result"];
    assert_eq!(
        (
            &r["recorded"],
            &r["guids_kept"],
            &r["guids_reassigned"],
            &r["outside"]
        ),
        (
            &Value::from(4),
            &Value::from(3),
            &Value::from(1),
            &Value::from(0)
        ),
        "{job}"
    );
    assert_eq!(
        w.file("Assets/Lodestash/BoulderTex.png").as_deref(),
        Some("png bytes")
    );
    assert!(
        w.file("Assets/Lodestash/BoulderTex.png.meta").is_none(),
        "no second .meta with that GUID"
    );
    assert_eq!(w.file("Assets/Theirs/Other.png.meta"), Some(their_meta));
    let batch = r["batch_id"].as_str().unwrap();
    assert!(w
        .records(batch)
        .contains(&("Assets/Lodestash/BoulderTex.png".into(), None)));

    // The same GUID twice in one run: the first copy keeps it, the second is left out.
    let w2 = world(&dir.path().join("second"));
    let job = w2.imported(
        &["BoulderTex", "BoulderTexCopy"],
        false,
        ExistingChoice::Skip,
    );
    assert_eq!(
        (
            &job["result"]["guids_kept"],
            &job["result"]["guids_reassigned"]
        ),
        (&Value::from(1), &Value::from(1)),
        "{job}"
    );
    let metas: Vec<String> = w2
        .tree()
        .into_iter()
        .filter(|f| f.ends_with(".meta"))
        .collect();
    assert_eq!(metas.len(), 1, "one .meta for one GUID: {metas:?}");
}

/// What the copied files reference that nothing in the project answers to — a mesh in no pack,
/// library or project — is counted as a reference the copy could not keep; one the project
/// already has (its package cache included) is not.
#[test]
fn references_nothing_answers_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let cache = w.project.join("Library/PackageCache/com.x@1.0");
    fs::create_dir_all(&cache).unwrap();
    fs::write(
        cache.join("Script.cs.meta"),
        meta(&g(THEIRS), "MonoImporter", ""),
    )
    .unwrap();
    let job = w.imported(&["Lonely"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(
        (&job["result"]["guids_kept"], &job["result"]["outside"]),
        (&Value::from(1), &Value::from(1)),
        "{job}"
    );
    // Without its dependencies, the material's texture is a reference left behind.
    let job = w.imported(&["BoulderMat"], false, ExistingChoice::Skip);
    assert_eq!(job["result"]["outside"], 1, "{job}");
}

/// A pack member brings the `asset.meta` its archive carries — whether it is still in the pack
/// (pulled) or already extracted into the workspace (which keeps payloads only).
#[test]
fn a_pack_member_brings_its_asset_meta_in_the_pack_or_extracted() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let archive = w.lib.join("Props.unitypackage");
    let before = fs::read(&archive).unwrap();
    let job = w.imported(&["Crate", "Barrel"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["guids_kept"], 2, "{job}");
    assert_eq!(
        w.file("Assets/Lodestash/Crate.png").as_deref(),
        Some("crate payload")
    );
    assert_eq!(
        w.file("Assets/Lodestash/Crate.png.meta").as_deref(),
        Some(w.metas["Crate"].as_str())
    );
    assert_eq!(
        w.file("Assets/Lodestash/Barrel.png").as_deref(),
        Some("barrel payload")
    );
    assert_eq!(
        w.file("Assets/Lodestash/Barrel.png.meta").as_deref(),
        Some(w.metas["Barrel"].as_str())
    );
    assert_eq!(
        fs::read(&archive).unwrap(),
        before,
        "the archive is only read"
    );
}

/// Batch undo removes the `.meta` Lodestash wrote with its file — and nothing of the library.
#[test]
fn undo_removes_the_meta_it_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let lib_before = tree(&w.lib);
    let job = w.imported(&["BoulderMat", "Crate"], false, ExistingChoice::Skip);
    assert_eq!(job["result"]["guids_kept"], 2, "{job}");
    assert_eq!(w.tree().len(), 4, "{:?}", w.tree());
    let undone = w
        .engine
        .undo_import(
            &UI,
            BatchArgs {
                batch_id: job["result"]["batch_id"].as_str().unwrap().into(),
            },
        )
        .expect("undone");
    assert_eq!((undone.changed, undone.failed, undone.kept), (2, 0, 0));
    assert!(
        w.tree().is_empty(),
        "the files and their metas: {:?}",
        w.tree()
    );
    assert_eq!(tree(&w.lib), lib_before);
}

/// Overwrite replaces the file and keeps the `.meta` the project has (Unity's, with whatever the
/// person changed in it) — no `.meta` is written over it — and records that GUID. The copy itself
/// is as Lodestash wrote it (an edited one is never replaced, ADR-0046); the library's file was
/// updated since. A changed `.meta` alone does not stop it: the `.meta` follows its file.
#[test]
fn overwrite_keeps_the_existing_meta() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let first = w.imported(&["BoulderTex"], false, ExistingChoice::Skip);
    assert_eq!(first["result"]["guids_kept"], 1, "{first}");
    fs::write(w.lib.join("BoulderTex.png"), "png bytes, updated").unwrap();
    let edited = meta(
        &g(TEX),
        "TextureImporter",
        "  sRGBTexture: 0\n  maxTextureSize: 512\n",
    );
    fs::write(
        w.project.join("Assets/Lodestash/BoulderTex.png.meta"),
        &edited,
    )
    .unwrap();
    let job = w.imported(&["BoulderTex"], false, ExistingChoice::Overwrite);
    assert_eq!(job["state"], "done", "{job}");
    let r = &job["result"];
    assert_eq!(
        (&r["replaced"], &r["guids_kept"], &r["guids_reassigned"]),
        (&Value::from(1), &Value::from(0), &Value::from(0)),
        "{job}"
    );
    assert_eq!(
        w.file("Assets/Lodestash/BoulderTex.png").as_deref(),
        Some("png bytes, updated")
    );
    assert_eq!(
        w.file("Assets/Lodestash/BoulderTex.png.meta"),
        Some(edited),
        "the project's .meta is kept"
    );
    assert_eq!(
        w.records(r["batch_id"].as_str().unwrap()),
        [("Assets/Lodestash/BoulderTex.png".into(), Some(g(TEX)))]
    );
}

/// The fence holds with `.meta` files to carry: a destination folder that is a link into the
/// library refuses the run with nothing written anywhere, and a link standing where a `.meta`
/// would go is never written through — the file takes the next free name.
#[test]
fn links_and_junctions_are_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let lib_before = tree(&w.lib);
    dir_link(&w.project.join("Assets").join("Lodestash"), &w.lib);
    let job = w.imported(&["BoulderTex"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "error", "{job}");
    assert!(job["error"].as_str().unwrap().contains("library"), "{job}");
    assert_eq!(tree(&w.lib), lib_before, "nothing written into the library");

    let w2 = world(&dir.path().join("second"));
    let lib_before = tree(&w2.lib);
    let dest = w2.project.join("Assets").join("Lodestash");
    fs::create_dir_all(&dest).unwrap();
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    dir_link(&dest.join("BoulderTex.png.meta"), &elsewhere);
    let job = w2.imported(&["BoulderTex"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["guids_kept"], 1, "{job}");
    assert_eq!(
        w2.file("Assets/Lodestash/BoulderTex 1.png.meta").as_deref(),
        Some(w2.metas["BoulderTex"].as_str())
    );
    assert!(
        tree(&elsewhere).is_empty(),
        "nothing written through the link"
    );
    assert_eq!(tree(&w2.lib), lib_before);
}
