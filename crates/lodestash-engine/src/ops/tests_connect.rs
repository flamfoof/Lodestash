//! The Connect wizard's operations (plan P7 API gaps 2): `register_project` with its colour and
//! destination in one write, `recent_imports` by project, `project_candidates` and
//! `inspect_project_folder`. Every engine lives in a temp dir; no test reads the owner's Unity Hub
//! data — a candidates search here reads only a Hub file the test wrote.

use std::fs;
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{Catalog, ImportSpec};
use lodestash_protocol::dto::*;
use lodestash_protocol::{Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;

fn engine_over(root: &Path, seed: impl FnOnce(&mut Catalog)) -> Engine {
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
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    engine
}

fn register(path: &str, color: Option<&str>, dest: Option<&str>) -> RegisterProjectArgs {
    RegisterProjectArgs {
        project_path: path.into(),
        unity_version: None,
        pipeline: None,
        color: color.map(str::to_string),
        dest_subfolder: dest.map(str::to_string),
    }
}

/// A Unity project folder: `ProjectSettings/ProjectVersion.txt` and, when given, a manifest
/// naming that render-pipeline package.
fn unity_project(at: &Path, version: &str, pipeline_package: Option<&str>) -> PathBuf {
    fs::create_dir_all(at.join("ProjectSettings")).unwrap();
    fs::create_dir_all(at.join("Assets")).unwrap();
    fs::write(
        at.join("ProjectSettings/ProjectVersion.txt"),
        format!("m_EditorVersion: {version}\nm_EditorVersionWithRevision: {version} (0)\n"),
    )
    .unwrap();
    let deps = pipeline_package
        .map(|p| format!(r#""{p}":"17.0.3""#))
        .unwrap_or_default();
    fs::create_dir_all(at.join("Packages")).unwrap();
    fs::write(
        at.join("Packages/manifest.json"),
        format!(r#"{{"dependencies":{{{deps}}}}}"#),
    )
    .unwrap();
    at.to_path_buf()
}

#[test]
fn registering_sets_the_colour_and_destination_in_the_same_write() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine_over(dir.path(), |_| {});
    let answer = engine
        .register_project(
            &UI,
            register("C:/dev/SpaceMiner", Some("#e0a030"), Some("Art/External")),
        )
        .unwrap();
    assert!(answer.is_active);
    let p = engine.list_projects(&UI, NoInput {}).unwrap().projects;
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].id, answer.project_id);
    assert_eq!(p[0].color.as_deref(), Some("#e0a030"));
    assert_eq!(p[0].dest_subfolder.as_deref(), Some("Art/External"));

    // A heartbeat without them keeps them; "" clears one.
    engine
        .register_project(&Caller::Agent, register("C:/dev/SpaceMiner", None, None))
        .unwrap();
    engine
        .register_project(&UI, register("C:/dev/SpaceMiner", Some(""), None))
        .unwrap();
    let p = engine.list_projects(&UI, NoInput {}).unwrap().projects;
    assert_eq!(p[0].color, None);
    assert_eq!(p[0].dest_subfolder.as_deref(), Some("Art/External"));
}

#[test]
fn a_bad_destination_refuses_the_registration_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine_over(dir.path(), |_| {});
    for dest in ["../Outside", "C:/abs"] {
        let err = engine
            .register_project(&UI, register("C:/dev/Bad", None, Some(dest)))
            .unwrap_err();
        assert_eq!(err.code, "invalid_argument", "{dest}: {err:?}");
    }
    assert!(engine
        .register_project(&UI, register("C:/dev/Bad", Some("red;}"), None))
        .is_err());
    assert!(
        engine
            .list_projects(&UI, NoInput {})
            .unwrap()
            .projects
            .is_empty(),
        "no project half set up"
    );
}

#[test]
fn recent_imports_keeps_to_one_project_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let mut pids = (0, 0);
    let engine = engine_over(dir.path(), |c| {
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        let records: Vec<_> = (0..3)
            .map(|i| lodestash_core::catalog::CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: format!("a{i}.png"),
                name: format!("a{i}.png"),
                media_type: "image".into(),
                size_bytes: 1,
                mtime: 1,
            })
            .collect();
        c.record_crawl(src, None, &records).unwrap();
        let ids: Vec<i64> = c.recent_asset_ids(10).unwrap();
        let a = c.register_project("C:/dev/A", None, None).unwrap();
        let b = c.register_project("C:/dev/B", None, None).unwrap();
        let spec = |id| ImportSpec {
            asset_id: id,
            source_package_id: None,
            dest_path: format!("Assets/Imported/{id}.png"),
            unity_guid: None,
            with_deps: false,
            written: None,
            meta_written: None,
        };
        c.record_imports(a, &[spec(ids[0])], "run-a").unwrap();
        for (i, id) in ids[1..].iter().enumerate() {
            c.record_imports(b, &[spec(*id)], &format!("run-b{i}"))
                .unwrap();
        }
        pids = (a, b);
    });
    let runs = |project_id: Option<i64>| {
        engine
            .recent_imports(
                &UI,
                ImportBatchesArgs {
                    limit: Some(1),
                    project_id,
                },
            )
            .unwrap()
            .batches
    };
    // Limited to one, every project's newest could be B's; asked for A, it is A's.
    let a = runs(Some(pids.0));
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].batch_id, "run-a");
    assert!(runs(Some(pids.1)).iter().all(|b| b.project_id == pids.1));
    assert_eq!(runs(None).len(), 1);
    assert!(runs(Some(9999)).is_empty());
}

#[test]
fn an_engine_that_is_not_the_persons_does_not_look_for_projects() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine_over(dir.path(), |_| {});
    let answer = engine.project_candidates(&UI, NoInput {}).unwrap();
    assert!(!answer.searched);
    assert!(answer.candidates.is_empty());
}

#[test]
fn candidates_come_from_the_hub_beside_the_projects_and_in_the_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let projects = root.join("projects");
    let registered = unity_project(&projects.join("MyRPG"), "6000.0.23f1", None);
    let sibling = unity_project(
        &projects.join("SpaceMiner"),
        "6000.0.30f1",
        Some("com.unity.render-pipelines.universal"),
    );
    fs::create_dir_all(projects.join("NotAProject")).unwrap();
    let elsewhere = unity_project(
        &root.join("elsewhere/Racer"),
        "2022.3.10f1",
        Some("com.unity.render-pipelines.high-definition"),
    );
    let gone = root.join("gone/Old");
    let library = root.join("library");
    let in_library = unity_project(&library.join("Samples"), "2021.3.1f1", None);
    let hub = root.join("projects-v1.json");
    let json_path = |p: &Path| p.to_string_lossy().replace('\\', "\\\\");
    fs::write(
        &hub,
        format!(
            r#"{{"schema_version":"v1","data":{{
                "a":{{"path":"{}","lastModified":300}},
                "b":{{"path":"{}","lastModified":200}},
                "c":{{"path":"{}","lastModified":100}}
            }}}}"#,
            json_path(&elsewhere),
            json_path(&gone),
            json_path(&registered),
        ),
    )
    .unwrap();

    let reg_path = registered.to_string_lossy().into_owned();
    let lib_path = library.to_string_lossy().into_owned();
    let engine = engine_over(&root, |c| {
        c.register_project(&reg_path, None, None).unwrap();
        c.upsert_import_source("Lib", &lib_path, "folder").unwrap();
    });
    engine.set_unity_hub_file(Some(hub));
    let answer = engine.project_candidates(&UI, NoInput {}).unwrap();
    assert!(answer.searched);
    let got: Vec<(&str, &str, Option<&str>, Option<&str>)> = answer
        .candidates
        .iter()
        .map(|c| {
            (
                c.name.as_str(),
                c.found_by.as_str(),
                c.unity_version.as_deref(),
                c.pipeline.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("Racer", "unity_hub", Some("2022.3.10f1"), Some("hdrp")),
            (
                "SpaceMiner",
                "beside_project",
                Some("6000.0.30f1"),
                Some("urp")
            ),
            ("Samples", "library", Some("2021.3.1f1"), Some("built_in")),
        ],
        "the registered one, the missing one and the plain folder are left out"
    );
    assert!(answer.candidates.iter().all(|c| c.unity));
    assert_eq!(
        answer.candidates[1].path,
        sibling.to_string_lossy(),
        "the path is the folder's"
    );
    assert_eq!(answer.candidates[2].path, in_library.to_string_lossy());
}

#[test]
fn a_chosen_folder_is_read_for_its_editor_and_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine_over(dir.path(), |_| {});
    let project = unity_project(
        &dir.path().join("SpaceMiner"),
        "6000.0.23f1",
        Some("com.unity.render-pipelines.universal"),
    );
    let read = engine
        .inspect_project_folder(
            &UI,
            ProjectFolderArgs {
                path: project.to_string_lossy().into_owned(),
            },
        )
        .unwrap();
    assert_eq!(read.name, "SpaceMiner");
    assert!(read.unity);
    assert_eq!(read.unity_version.as_deref(), Some("6000.0.23f1"));
    assert_eq!(read.pipeline.as_deref(), Some("urp"));
    assert_eq!(read.found_by, "chosen");

    let plain = dir.path().join("Textures");
    fs::create_dir_all(&plain).unwrap();
    let read = engine
        .inspect_project_folder(
            &UI,
            ProjectFolderArgs {
                path: plain.to_string_lossy().into_owned(),
            },
        )
        .unwrap();
    assert!(!read.unity);
    assert_eq!((read.unity_version, read.pipeline), (None, None));

    let err = |path: &str| {
        engine
            .inspect_project_folder(&UI, ProjectFolderArgs { path: path.into() })
            .unwrap_err()
            .code
    };
    assert_eq!(err("relative/folder"), "invalid_argument");
    assert_eq!(
        err(&dir.path().join("missing").to_string_lossy()),
        "not_found"
    );
    // Nothing was written into the folders read.
    assert_eq!(fs::read_dir(&project).unwrap().count(), 3);
}
