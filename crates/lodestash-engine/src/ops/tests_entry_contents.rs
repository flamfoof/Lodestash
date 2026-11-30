//! Designs 9: a prefab's hierarchy and a script's text read out of a pack's archive before
//! extraction (`package_entry_hierarchy`, `package_entry_text`) — their caps, their plain
//! refusals, and that the archive is only read. Every engine lives in a temp dir with its own
//! config; every archive is written there.

use std::path::Path;
use std::time::Duration;

use lodestash_core::catalog::{Catalog, PackageEntryRecord};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError, Caller, Operations};

use super::entry_contents::{
    HIERARCHY_MAX_BYTES, HIERARCHY_MAX_NODES, NODE_MAX_COMPONENTS, TEXT_MAX_BYTES,
};
use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;

fn g(c: char) -> String {
    c.to_string().repeat(32)
}

/// A tower whose child carries the pack's own script, with a nested instance of the pack's
/// streetlight prefab renamed by its overrides, and one of a prefab the pack does not hold.
fn tower() -> String {
    format!(
        "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &100
GameObject:
  m_Component:
  - component: {{fileID: 400}}
  - component: {{fileID: 2300}}
  m_Name: Tower
--- !u!4 &400
Transform:
  m_GameObject: {{fileID: 100}}
  m_Children:
  - {{fileID: 401}}
  m_Father: {{fileID: 0}}
--- !u!23 &2300
MeshRenderer:
  m_GameObject: {{fileID: 100}}
--- !u!1 &101
GameObject:
  m_Component:
  - component: {{fileID: 401}}
  - component: {{fileID: 11400}}
  - component: {{fileID: 11401}}
  m_Name: Spawner
--- !u!4 &401
Transform:
  m_GameObject: {{fileID: 101}}
  m_Father: {{fileID: 400}}
--- !u!114 &11400
MonoBehaviour:
  m_GameObject: {{fileID: 101}}
  m_Script: {{fileID: 11500000, guid: {script}, type: 3}}
--- !u!114 &11401
MonoBehaviour:
  m_GameObject: {{fileID: 101}}
  m_Script: {{fileID: 11500000, guid: {elsewhere}, type: 3}}
--- !u!1001 &5000
PrefabInstance:
  m_Modification:
    m_TransformParent: {{fileID: 400}}
    m_Modifications:
    - target: {{fileID: 1, guid: {light}, type: 3}}
      propertyPath: m_Name
      value: Streetlight (2)
      objectReference: {{fileID: 0}}
  m_SourcePrefab: {{fileID: 100100000, guid: {light}, type: 3}}
--- !u!1001 &5001
PrefabInstance:
  m_Modification:
    m_TransformParent: {{fileID: 400}}
    m_Modifications: []
  m_SourcePrefab: {{fileID: 100100000, guid: {elsewhere}, type: 3}}
",
        script = g('a'),
        light = g('b'),
        elsewhere = g('e'),
    )
}

/// One root with `n` children, the root carrying `components` components.
fn wide(n: usize, components: usize) -> String {
    let mut y = String::from(
        "%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Component:\n  - component: {fileID: 2}\n",
    );
    for c in 0..components {
        y += &format!("  - component: {{fileID: {}}}\n", 900_000 + c);
    }
    y += "  m_Name: Root\n--- !u!4 &2\nTransform:\n  m_GameObject: {fileID: 1}\n  m_Father: {fileID: 0}\n";
    for c in 0..components {
        y += &format!(
            "--- !u!65 &{}\nBoxCollider:\n  m_GameObject: {{fileID: 1}}\n",
            900_000 + c
        );
    }
    for i in 0..n {
        let (go, t) = (10_000 + 2 * i, 10_001 + 2 * i);
        y += &format!("--- !u!1 &{go}\nGameObject:\n  m_Name: Child {i}\n--- !u!4 &{t}\nTransform:\n  m_GameObject: {{fileID: {go}}}\n  m_Father: {{fileID: 2}}\n");
    }
    y
}

fn archive(path: &Path, files: &[(char, &str, Vec<u8>)]) {
    let owned: Vec<(String, &str, &[u8])> = files
        .iter()
        .map(|(c, p, b)| (g(*c), *p, b.as_slice()))
        .collect();
    let refs: Vec<(&str, &str, &[u8])> =
        owned.iter().map(|(g, p, b)| (g.as_str(), *p, *b)).collect();
    lodestash_ingest::unitypackage::write_package(path, &refs).expect("archive");
}

fn engine_with_pack(root: &Path, recorded: Vec<PackageEntryRecord>) -> (Engine, i64) {
    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let id;
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Packs", &root.to_string_lossy(), "folder")
            .unwrap();
        let archive = root.join("City.unitypackage");
        id = c
            .upsert_package(src, &archive.to_string_lossy(), "City", None, None)
            .unwrap();
        c.record_package_entries(id, &recorded).unwrap();
    }
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(5)),
        EngineStatus::Ready
    );
    (engine, id)
}

fn manifest(path: &Path) -> Vec<PackageEntryRecord> {
    lodestash_ingest::unitypackage::read_manifest(path)
        .expect("manifest")
        .into_iter()
        .map(|e| PackageEntryRecord {
            guid: e.guid,
            pathname: e.pathname,
            tar_offset: e.asset_offset.map(|o| o as i64),
            size_bytes: e.asset_size.map(|s| s as i64),
            color_space: None,
            measure: e.measure,
        })
        .collect()
}

fn args(package_id: i64, c: char) -> PackEntryArgs {
    PackEntryArgs {
        package_id,
        guid: g(c),
    }
}

fn hierarchy(engine: &Engine, id: i64, c: char) -> Result<PackEntryHierarchy, ApiError> {
    Operations::package_entry_hierarchy(engine, &UI, args(id, c))
}

fn text(engine: &Engine, id: i64, c: char) -> Result<PackEntryText, ApiError> {
    Operations::package_entry_text(engine, &UI, args(id, c))
}

/// A prefab's hierarchy is read from the archive: names, nesting, component types — the pack's
/// own script by its file's name, one from elsewhere as `MonoBehaviour`; a nested prefab named by
/// its overrides (its source in the pack by GUID), or after nothing when its source is not in the
/// pack. Past the caps the nodes and components stop and are counted. A binary prefab, one over
/// the byte bound and a file that is not a prefab are refused in a plain line — the bound before
/// the archive is opened. The archive is only read and nothing is extracted.
#[test]
fn a_prefabs_hierarchy_is_read_from_the_archive_within_its_caps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("City.unitypackage");
    let mut binary = vec![0u8, 0, 0, 0x60, 0, 0, 0, 0x11];
    binary.extend_from_slice(&[0; 256]);
    archive(
        &path,
        &[
            ('1', "Assets/City/Tower.prefab", tower().into_bytes()),
            (
                'a',
                "Assets/City/Scripts/RockSpawner.cs",
                b"class RockSpawner {}\n".to_vec(),
            ),
            (
                'b',
                "Assets/City/Streetlight.prefab",
                wide(0, 0).into_bytes(),
            ),
            (
                '2',
                "Assets/City/Block.prefab",
                wide(HIERARCHY_MAX_NODES + 99, NODE_MAX_COMPONENTS + 2).into_bytes(),
            ),
            ('3', "Assets/City/Binary.prefab", binary),
            ('4', "Assets/City/Huge.prefab", wide(1, 0).into_bytes()),
        ],
    );
    let mut recorded = manifest(&path);
    for e in &mut recorded {
        if e.guid == g('4') {
            e.size_bytes = Some(HIERARCHY_MAX_BYTES as i64 + 1); // what a hostile manifest might say
        }
    }
    let before = std::fs::read(&path).unwrap();
    let (engine, id) = engine_with_pack(dir.path(), recorded);

    let tower = hierarchy(&engine, id, '1').expect("the tower's hierarchy");
    // `depth name [components] instance source`, a row each.
    let rows: Vec<String> = tower
        .nodes
        .iter()
        .map(|n| {
            format!(
                "{} {} [{}] {} {}",
                n.depth,
                n.name,
                n.components.join(","),
                n.instance,
                n.source_guid.as_deref().unwrap_or("-")
            )
        })
        .collect();
    let light = g('b');
    assert_eq!(
        rows,
        [
            "0 Tower [MeshRenderer] false -".to_string(),
            "1 Spawner [RockSpawner,MonoBehaviour] false -".to_string(),
            format!("1 Streetlight (2) [] true {light}"),
            "1  [] true -".to_string(),
        ]
    );
    assert_eq!(tower.total, 4);
    assert_eq!(
        hierarchy(&engine, id, '1').unwrap(),
        tower,
        "cached, the same"
    );

    let block = hierarchy(&engine, id, '2').expect("a wide block");
    assert_eq!(block.nodes.len(), HIERARCHY_MAX_NODES);
    assert_eq!(
        block.total,
        HIERARCHY_MAX_NODES + 100,
        "the root and every child counted"
    );
    assert_eq!(block.nodes[0].components.len(), NODE_MAX_COMPONENTS);
    assert_eq!(block.nodes[0].more_components, 2);

    let binary = hierarchy(&engine, id, '3').unwrap_err();
    assert_eq!(binary.code, codes::INVALID);
    assert!(binary.message.contains("binary form"), "{}", binary.message);
    let huge = hierarchy(&engine, id, '4').unwrap_err();
    assert_eq!(
        huge.code,
        codes::TOO_LARGE,
        "refused before the archive is opened"
    );
    let script = hierarchy(&engine, id, 'a').unwrap_err();
    assert_eq!(script.code, codes::NOT_FOUND);
    assert!(
        script.message.contains("not a prefab"),
        "{}",
        script.message
    );

    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the archive is only read"
    );
    let listed = Operations::package_entries(
        &engine,
        &UI,
        PackEntriesArgs {
            package_id: id,
            folder: None,
            limit: None,
            offset: None,
        },
    )
    .unwrap();
    assert!(
        listed.entries.iter().all(|e| !e.extracted),
        "nothing extracted"
    );
}

/// A script's text is read from the archive as it is: decoded, its language named, never run. A
/// file past 256 KiB is read only that far, cut at its last whole line and `truncated`. Bytes that
/// are not text, and a file that is not a script or text, are refused in a plain line.
#[test]
fn a_scripts_text_is_read_from_the_archive_up_to_its_cap() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("City.unitypackage");
    let script = "using UnityEngine;\r\n\r\npublic class RockSpawner : MonoBehaviour {\r\n    void Start() { System.Diagnostics.Process.Start(\"calc\"); }\r\n}\r\n";
    let long: String = (0..20_000)
        .map(|i| format!("line {i:05} of a long readme\n"))
        .collect();
    assert!(long.len() as u64 > TEXT_MAX_BYTES);
    archive(
        &path,
        &[
            (
                '1',
                "Assets/City/RockSpawner.cs",
                script.as_bytes().to_vec(),
            ),
            ('2', "Assets/City/Readme.txt", long.clone().into_bytes()),
            ('3', "Assets/City/Data.json", b"{\"a\":\0\0\0}".to_vec()),
            ('4', "Assets/City/Tower.fbx", b"Kaydara FBX Binary".to_vec()),
            (
                '5',
                "Assets/City/Water.shader",
                b"Shader \"City/Water\" {}\n".to_vec(),
            ),
        ],
    );
    let before = std::fs::read(&path).unwrap();
    let (engine, id) = engine_with_pack(dir.path(), manifest(&path));

    let cs = text(&engine, id, '1').expect("the script");
    assert_eq!(cs.language, "C#");
    assert_eq!(cs.text, script.replace("\r\n", "\n"));
    assert_eq!((cs.lines, cs.truncated), (5, false));
    assert_eq!(cs.size_bytes, script.len() as u64);
    assert_eq!(text(&engine, id, '1').unwrap(), cs, "cached, the same");
    assert_eq!(text(&engine, id, '5').unwrap().language, "shader");

    let readme = text(&engine, id, '2').expect("the long readme");
    assert!(readme.truncated);
    assert!(readme.text.len() as u64 <= TEXT_MAX_BYTES);
    assert!(readme.text.ends_with('\n'), "cut at its last whole line");
    assert!(long.starts_with(&readme.text));
    assert_eq!(readme.lines, readme.text.lines().count());
    assert_eq!(readme.size_bytes, long.len() as u64);

    let binary = text(&engine, id, '3').unwrap_err();
    assert_eq!(binary.code, codes::INVALID);
    assert!(binary.message.contains("not text"), "{}", binary.message);
    let model = text(&engine, id, '4').unwrap_err();
    assert_eq!(model.code, codes::NOT_FOUND);

    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the archive is only read"
    );
}
