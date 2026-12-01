//! UI-SPEC §16.3 Level 1, the file-copy bridge (ADR-0036): a project whose Unity plugin is not
//! polling has its imports copied into it by Lodestash, fenced, atomically, and recorded as an
//! ack records them. Every library, archive and Unity project here is a temp dir; no plugin
//! polls unless a test says so.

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
const AGENT: Caller = Caller::Agent;
const SETTLE: Duration = Duration::from_secs(5);

/// The library (`lib`: `Rock.png`, `Moss.png`, the material `Mossy.mat` that uses `Moss.png`,
/// and a pack `Crates.unitypackage` whose three pictures are catalogued in-pack, never
/// extracted) and a Unity project (`Game`, with `Assets/`), registered and active. Nothing polls
/// its queue.
struct World {
    engine: Engine,
    cfg: EngineConfig,
    lib: PathBuf,
    project: PathBuf,
    pid: i64,
    ids: HashMap<String, i64>,
}

impl World {
    fn id(&self, name: &str) -> i64 {
        self.ids[name]
    }

    fn file(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.project.join(rel)).ok()
    }

    /// The project's files, relative, sorted — temp files included, so a test sees one left.
    fn tree(&self) -> Vec<String> {
        tree(&self.project)
    }

    fn import(&self, names: &[&str], deps: bool, existing: ExistingChoice) -> ImportAnswer {
        self.engine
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
            .expect("the import answers")
    }

    /// Import and wait for the job to end; its wire form.
    fn imported(&self, names: &[&str], deps: bool, existing: ExistingChoice) -> Value {
        match self.import(names, deps, existing) {
            ImportAnswer::Started(s) => {
                assert_eq!(s.bridge, ImportBridge::Copy, "no plugin polls: Level 1");
                ended(&self.engine, &s.job.job_id)
            }
            other => panic!("a job: {other:?}"),
        }
    }

    fn batch_files(&self, batch: &str) -> Vec<String> {
        let c = Catalog::open(&self.cfg.catalog).unwrap();
        let mut files: Vec<String> = c
            .import_batch_files(batch)
            .unwrap()
            .into_iter()
            .map(|(_, dest)| dest)
            .collect();
        files.sort();
        files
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

const CRATES: [(&str, char); 3] = [("CrateA", 'a'), ("CrateB", 'b'), ("CrateC", 'c')];

fn guid(c: char) -> String {
    c.to_string().repeat(32)
}

fn world(root: &Path, dest_subfolder: Option<&str>) -> World {
    let lib = root.join("lib");
    let project = root.join("Game");
    fs::create_dir_all(&lib).unwrap();
    fs::create_dir_all(project.join("Assets")).unwrap();
    fs::write(lib.join("Rock.png"), "rock bytes").unwrap();
    fs::write(lib.join("Moss.png"), "moss bytes").unwrap();
    fs::write(lib.join("Mossy.mat"), "material yaml").unwrap();
    let archive = lib.join("Crates.unitypackage");
    let payloads: Vec<(String, String, Vec<u8>)> = CRATES
        .iter()
        .map(|(name, c)| {
            (
                guid(*c),
                format!("Assets/Crates/{name}.png"),
                format!("{name} payload").into_bytes(),
            )
        })
        .collect();
    let refs: Vec<(&str, &str, &[u8], Option<&str>)> = payloads
        .iter()
        .map(|(g, p, b)| (g.as_str(), p.as_str(), b.as_slice(), None))
        .collect();
    lodestash_ingest::unitypackage::write_package_with_meta(&archive, &refs).expect("archive");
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
    let mut ids = HashMap::new();
    let pid;
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let rec = |file: &str, media: &str| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: file.into(),
            name: file.rsplit_once('.').unwrap().0.into(),
            media_type: media.into(),
            size_bytes: 10,
            mtime: 1,
        };
        let src = c
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        c.record_crawl(
            src,
            None,
            &[
                rec("Rock.png", "image"),
                rec("Moss.png", "image"),
                rec("Mossy.mat", "material"),
            ],
        )
        .unwrap();
        let pack = c
            .upsert_package(src, &archive.to_string_lossy(), "Crates", None, None)
            .unwrap();
        c.record_package_entries(pack, &entries).unwrap();
        let classes: HashMap<String, InPackClass> = CRATES
            .iter()
            .map(|(name, g)| {
                (
                    guid(*g),
                    InPackClass {
                        name: (*name).into(),
                        media_type: "image".into(),
                    },
                )
            })
            .collect();
        c.mint_in_pack_assets(pack, &classes).unwrap();
        let all = c.recent_asset_ids(50).unwrap();
        for row in c.asset_summaries(&all).unwrap() {
            ids.insert(row.name.clone(), row.id);
        }
        pid = c
            .register_project_with(&project.to_string_lossy(), None, None, None, dest_subfolder)
            .unwrap();
        c.set_active_project(pid).unwrap();
    }
    rusqlite::Connection::open(&cfg.catalog)
        .unwrap()
        .execute(
            "INSERT INTO asset_relationship (id, from_asset_id, to_asset_id, kind, source, state)
             VALUES (900, ?1, ?2, 'uses_texture', 'unity_meta', 'resolved')",
            [ids["Mossy"], ids["Moss"]],
        )
        .unwrap();
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    // No Asset Store cache is looked for: this is not the owner's profile.
    engine.set_unity_cache_roots(Vec::new());
    World {
        engine,
        cfg,
        lib,
        project,
        pid,
        ids,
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

#[test]
fn a_plain_copy_lands_in_the_project_and_is_recorded_as_an_ack_is() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let job = w.imported(&["Rock"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    let result = &job["result"];
    assert_eq!(result["bridge"], "copy");
    assert_eq!(result["recorded"], 1, "{job}");
    assert_eq!(result["unreachable"], 0);
    assert_eq!(
        w.file("Assets/Lodestash/Rock.png").as_deref(),
        Some("rock bytes"),
        "the default folder"
    );
    assert_eq!(
        w.tree(),
        ["Assets/Lodestash/Rock.png"],
        "no .meta (Unity makes it), no temp file"
    );
    let batch = result["batch_id"].as_str().unwrap();
    assert_eq!(w.batch_files(batch), ["Assets/Lodestash/Rock.png"]);
    assert_eq!(
        fs::read_to_string(w.lib.join("Rock.png")).unwrap(),
        "rock bytes",
        "the original is only read"
    );
    // The dup-guard sees the copy: asked again, it is in the project.
    let again = w.import(&["Rock"], false, ExistingChoice::Ask);
    assert!(
        matches!(&again, ImportAnswer::Conflict(c) if c.existing == vec![w.id("Rock")]),
        "{again:?}"
    );
    // The answer said how it would land, and the wire carries it.
    let wire = serde_json::to_value(w.import(&["Moss"], false, ExistingChoice::Skip)).unwrap();
    assert_eq!(wire["bridge"], "copy", "{wire}");
}

#[test]
fn a_dependency_closure_is_copied_with_its_pick_into_the_projects_folder() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), Some("Art/Props"));
    let job = w.imported(&["Mossy"], true, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["recorded"], 2, "{job}");
    assert_eq!(
        w.tree(),
        ["Assets/Art/Props/Moss.png", "Assets/Art/Props/Mossy.mat"],
        "the project's own destination, the material and its texture"
    );
    assert_eq!(
        w.file("Assets/Art/Props/Moss.png").as_deref(),
        Some("moss bytes")
    );
}

/// An asset still inside a `.unitypackage` is pulled out of the archive (verified, capped — the
/// file route's own pull, never an unpack) and copied like any other; the archive is only read.
#[test]
fn a_pack_sourced_asset_is_pulled_from_its_archive() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let archive = w.lib.join("Crates.unitypackage");
    let before = fs::read(&archive).unwrap();
    let job = w.imported(&["CrateB"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["recorded"], 1, "{job}");
    assert_eq!(
        w.file("Assets/Lodestash/CrateB.png").as_deref(),
        Some("CrateB payload")
    );
    assert_eq!(
        fs::read(&archive).unwrap(),
        before,
        "the archive is only read"
    );

    // An archive that is gone leaves its pick unreachable: said, not written, not recorded.
    fs::rename(&archive, w.lib.join("moved.unitypackage")).unwrap();
    let job = w.imported(&["CrateC", "Rock"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(
        (&job["result"]["recorded"], &job["result"]["unreachable"]),
        (&Value::from(1), &Value::from(1)),
        "{job}"
    );
    assert!(w.file("Assets/Lodestash/CrateC.png").is_none());
}

/// Skip leaves a copy as it is; overwrite replaces only Lodestash's own copy, in place, keeping
/// the `.meta` Unity gave it; a file the person put there under the same name is never replaced —
/// the new copy takes the next free name.
#[test]
fn skip_and_overwrite_hold_to_what_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let first = w.imported(&["Rock"], false, ExistingChoice::Skip);
    assert_eq!(first["state"], "done", "{first}");
    fs::write(
        w.project.join("Assets/Lodestash/Rock.png"),
        "edited in Unity",
    )
    .unwrap();
    fs::write(w.project.join("Assets/Lodestash/Rock.png.meta"), "guid: 1").unwrap();
    // The person's own file where Moss would land.
    fs::write(w.project.join("Assets/Lodestash/Moss.png"), "theirs").unwrap();

    let skipped = w.import(&["Rock", "Moss"], false, ExistingChoice::Skip);
    let ImportAnswer::Started(s) = &skipped else {
        panic!("{skipped:?}")
    };
    assert_eq!(s.skipped_existing, vec![w.id("Rock")]);
    let job = ended(&w.engine, &s.job.job_id);
    assert_eq!(job["result"]["recorded"], 1, "{job}");
    assert_eq!(
        w.file("Assets/Lodestash/Rock.png").as_deref(),
        Some("edited in Unity"),
        "skip leaves it"
    );
    assert_eq!(
        w.file("Assets/Lodestash/Moss.png").as_deref(),
        Some("theirs")
    );
    assert_eq!(
        w.file("Assets/Lodestash/Moss 1.png").as_deref(),
        Some("moss bytes"),
        "the next free name, Unity's way"
    );
    let batch = job["result"]["batch_id"].as_str().unwrap();
    assert_eq!(w.batch_files(batch), ["Assets/Lodestash/Moss 1.png"]);

    // Overwrite never replaces a copy the person changed (R20, ADR-0046): it stays in the
    // project, and with nothing else asked for, nothing starts.
    let over = w.import(&["Rock"], false, ExistingChoice::Overwrite);
    assert!(
        matches!(&over, ImportAnswer::Skipped(s) if s.imported_existing == vec![w.id("Rock")]),
        "{over:?}"
    );
    assert_eq!(
        w.file("Assets/Lodestash/Rock.png").as_deref(),
        Some("edited in Unity"),
        "a changed copy is never replaced"
    );

    // As Lodestash wrote it again, and the library's file updated since: replaced in place.
    fs::write(w.project.join("Assets/Lodestash/Rock.png"), "rock bytes").unwrap();
    fs::write(w.lib.join("Rock.png"), "rock bytes, updated").unwrap();
    let over = w.import(&["Rock"], false, ExistingChoice::Overwrite);
    let ImportAnswer::Started(o) = &over else {
        panic!("{over:?}")
    };
    assert_eq!(o.overwriting, vec![w.id("Rock")]);
    let job = ended(&w.engine, &o.job.job_id);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(
        (&job["result"]["recorded"], &job["result"]["replaced"]),
        (&Value::from(1), &Value::from(1)),
        "{job}"
    );
    assert_eq!(
        w.file("Assets/Lodestash/Rock.png").as_deref(),
        Some("rock bytes, updated"),
        "replaced in place"
    );
    assert_eq!(
        w.file("Assets/Lodestash/Rock.png.meta").as_deref(),
        Some("guid: 1"),
        "Unity's sidecar, and with it the GUID, kept"
    );
    let batch = job["result"]["batch_id"].as_str().unwrap();
    assert_eq!(w.batch_files(batch), ["Assets/Lodestash/Rock.png"]);
    assert!(
        !w.tree().iter().any(|f| f.ends_with(".lodestash-tmp")),
        "{:?}",
        w.tree()
    );
}

/// Undo of a Level 1 batch removes what it copied (and the `.meta` Unity made for it) — the
/// library untouched — and the asset can be imported again.
#[test]
fn undo_of_a_level_1_batch_removes_its_copies() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let job = w.imported(&["Mossy"], true, ExistingChoice::Skip);
    let batch = job["result"]["batch_id"].as_str().unwrap().to_string();
    fs::write(w.project.join("Assets/Lodestash/Moss.png.meta"), "guid: 2").unwrap();
    let undone = w
        .engine
        .undo_import(
            &UI,
            BatchArgs {
                batch_id: batch.clone(),
            },
        )
        .expect("undone");
    assert_eq!((undone.changed, undone.failed, undone.kept), (2, 0, 0));
    assert!(w.tree().is_empty(), "{:?}", w.tree());
    assert!(w.batch_files(&batch).is_empty());
    assert_eq!(
        fs::read_to_string(w.lib.join("Moss.png")).unwrap(),
        "moss bytes"
    );
    let again = w.imported(&["Moss"], false, ExistingChoice::Skip);
    assert_eq!(again["result"]["recorded"], 1);
    assert_eq!(
        binned(&w),
        ["Moss.png", "Moss.png.meta", "Mossy.mat"],
        "to the engine's recycle bin, never unlinked"
    );
}

/// What the engine's (folder) recycle bin holds, by original name, sorted — a test's engine never
/// reaches the real bin (`EngineConfig::under`).
fn binned(w: &World) -> Vec<String> {
    let crate::recycle::Recycle::Folder(bin) = &w.cfg.recycle else {
        panic!("a test's engine has a folder bin")
    };
    let mut names: Vec<String> = fs::read_dir(bin)
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.split_once('-').map(|(_, r)| r.to_string()).unwrap_or(n)
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// R20 (ADR-0046): a Level 1 copy records what it wrote (M44); undo then sends the copy still as
/// written to the recycle bin and keeps the one Unity rewrote since — file, `.meta` and record —
/// said apart in `kept_changed`.
#[test]
fn undo_of_a_level_1_batch_keeps_a_copy_changed_since() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let job = w.imported(&["Mossy"], true, ExistingChoice::Skip);
    let batch = job["result"]["batch_id"].as_str().unwrap().to_string();
    let c = lodestash_core::catalog::Catalog::open(&w.cfg.catalog).unwrap();
    let recorded = c.import_batch_written(&batch).unwrap();
    assert_eq!(recorded.len(), 2);
    for r in &recorded {
        assert_eq!(
            r.written,
            crate::written::of_regular_file(&w.project.join(&r.place.1)),
            "{} recorded as written",
            r.place.1
        );
    }
    drop(c);
    // The material, rewritten as Unity rewrites one it upgrades; its .meta with it.
    fs::write(
        w.project.join("Assets/Lodestash/Mossy.mat"),
        "material yaml, upgraded",
    )
    .unwrap();
    fs::write(w.project.join("Assets/Lodestash/Mossy.mat.meta"), "guid: 3").unwrap();

    let undone = w
        .engine
        .undo_import(
            &UI,
            BatchArgs {
                batch_id: batch.clone(),
            },
        )
        .expect("undone");
    assert_eq!(
        (
            undone.changed,
            undone.kept,
            undone.kept_changed,
            undone.failed
        ),
        (1, 0, 1, 0),
        "{undone:?}"
    );
    assert_eq!(serde_json::to_value(&undone).unwrap()["kept_changed"], 1);
    assert_eq!(
        w.file("Assets/Lodestash/Mossy.mat").as_deref(),
        Some("material yaml, upgraded")
    );
    assert_eq!(
        w.file("Assets/Lodestash/Mossy.mat.meta").as_deref(),
        Some("guid: 3"),
        "the .meta follows its file: kept"
    );
    assert_eq!(binned(&w), ["Moss.png"]);
    assert_eq!(w.batch_files(&batch), ["Assets/Lodestash/Mossy.mat"]);
}

/// Stop lands between two files: the file being written is finished, nothing after it starts,
/// what was written is recorded (so it can be undone), and the job ends `cancelled`.
#[test]
fn stop_mid_run_leaves_whole_files_and_records_them() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let scratch = dir.path().join("scratch");
    fs::create_dir_all(&scratch).unwrap();
    // The archive pull for the first pick stops the job from inside the run — no timing needed.
    let engine = w.engine.clone();
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = calls.clone();
    w.engine.set_payload_resolver(Box::new(move |entry| {
        if seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            for job in engine.jobs().list() {
                if job.kind == "import" {
                    job.cancel();
                }
            }
        }
        let path = scratch.join(&entry.guid);
        fs::write(&path, format!("pulled {}", entry.guid)).unwrap();
        Ok(path)
    }));
    let job = w.imported(&["CrateA", "CrateB", "CrateC"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "cancelled", "{job}");
    assert_eq!(job["result"]["recorded"], 1, "{job}");
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "nothing after Stop"
    );
    let files = w.tree();
    assert_eq!(files.len(), 1, "one whole file, no temp file: {files:?}");
    assert!(
        w.file(&files[0]).unwrap().starts_with("pulled "),
        "{files:?}"
    );
    let batch = job["result"]["batch_id"].as_str().unwrap();
    assert_eq!(w.batch_files(batch), files, "what landed is recorded");
}

/// A link in the project that leads into a library root — or out of the project — is never
/// followed: the run is refused with nothing written anywhere.
#[test]
fn a_link_in_the_project_into_a_library_or_out_of_it_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let lib_before = tree(&w.lib);
    dir_link(&w.project.join("Assets").join("Lodestash"), &w.lib);
    let job = w.imported(&["Rock"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "error", "{job}");
    assert!(job["error"].as_str().unwrap().contains("library"), "{job}");
    assert_eq!(tree(&w.lib), lib_before, "nothing written into the library");

    // Out of the project, to a folder that is no library: refused all the same.
    let outside = dir.path().join("elsewhere");
    fs::create_dir_all(&outside).unwrap();
    let w2 = world(&dir.path().join("second"), Some("Out"));
    dir_link(&w2.project.join("Assets").join("Out"), &outside);
    let job = w2.imported(&["Rock"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "error", "{job}");
    assert!(
        job["error"]
            .as_str()
            .unwrap()
            .contains("out of the project"),
        "{job}"
    );
    assert!(tree(&outside).is_empty(), "{:?}", tree(&outside));
    // A destination spelt to climb out is refused before anything starts.
    let refused = w2
        .engine
        .import_to_project(
            &AGENT,
            ImportRequest {
                asset_ids: vec![w2.id("Rock")],
                project_id: Some(w2.pid),
                dest_subfolder: Some("../../escape".into()),
                with_dependencies: false,
                existing: ExistingChoice::Skip,
            },
        )
        .unwrap_err();
    assert_eq!(refused.code, "invalid", "{refused:?}");
}

/// Roots that cannot be read cannot be fenced against: the run is refused, nothing written.
#[test]
fn roots_that_cannot_be_read_refuse_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    rusqlite::Connection::open(&w.cfg.catalog)
        .unwrap()
        .execute_batch(
            "INSERT INTO import_source (uuid, name, root_path, kind)
             VALUES ('damaged', 'Damaged', x'00ff', 'folder');",
        )
        .unwrap();
    let job = w.imported(&["Rock"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "error", "{job}");
    assert!(
        job["error"].as_str().unwrap().contains("source roots"),
        "{job}"
    );
    assert!(w.tree().is_empty(), "{:?}", w.tree());
}

/// The bridge is the plugin's heartbeat: a project whose plugin polled has its imports queued
/// (Level 2) — nothing copied — and a copy already running is never handed to a plugin that
/// appears during it.
#[test]
fn a_polling_plugin_takes_the_import_and_a_copy_is_never_handed_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    assert!(w.engine.poll_import_queue(w.pid).unwrap().is_empty());
    let answer = w.import(&["Rock"], false, ExistingChoice::Skip);
    let ImportAnswer::Started(s) = &answer else {
        panic!("{answer:?}")
    };
    assert_eq!(s.bridge, ImportBridge::Plugin);
    let queued = w.engine.poll_import_queue(w.pid).unwrap();
    assert_eq!(queued.len(), 1);
    assert!(w.tree().is_empty(), "Level 2 copies nothing itself");
    assert_eq!(
        w.engine.jobs().get(&s.job.job_id).unwrap().to_wire()["state"],
        "running",
        "it waits for the plugin's ack"
    );

    // A Level 1 run in another project, while a plugin starts polling there mid-run.
    let dir2 = tempfile::tempdir().unwrap();
    let w2 = world(dir2.path(), None);
    let engine = w2.engine.clone();
    let pid = w2.pid;
    let scratch = dir2.path().join("scratch");
    fs::create_dir_all(&scratch).unwrap();
    w2.engine.set_payload_resolver(Box::new(move |entry| {
        // The plugin's first poll, in the middle of the copy: it is handed nothing.
        assert!(engine.poll_import_queue(pid).unwrap().is_empty());
        let path = scratch.join(&entry.guid);
        fs::write(&path, "pulled").unwrap();
        Ok(path)
    }));
    let job = w2.imported(&["CrateA", "CrateB"], false, ExistingChoice::Skip);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["recorded"], 2, "{job}");
    assert_eq!(job["result"]["bridge"], "copy");
    // The plugin is live now: the next import is its.
    let next = w2.import(&["Rock"], false, ExistingChoice::Skip);
    assert!(
        matches!(&next, ImportAnswer::Started(s) if s.bridge == ImportBridge::Plugin),
        "{next:?}"
    );
}

/// An agent's import is still parked on the approval gate; approved, it copies.
#[test]
fn an_agents_import_is_approved_before_it_copies() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    let answer = w
        .engine
        .import_to_project(
            &AGENT,
            ImportRequest {
                asset_ids: vec![w.id("Rock")],
                project_id: None,
                dest_subfolder: None,
                with_dependencies: false,
                existing: ExistingChoice::Skip,
            },
        )
        .unwrap();
    let ImportAnswer::Started(s) = &answer else {
        panic!("{answer:?}")
    };
    assert_eq!(s.job.state, "awaiting_approval");
    std::thread::sleep(Duration::from_millis(50));
    assert!(w.tree().is_empty(), "nothing copied before approval");
    w.engine.approve_job(&s.job.job_id);
    let job = ended(&w.engine, &s.job.job_id);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(w.tree(), ["Assets/Lodestash/Rock.png"]);
}

/// `import_staged` at Level 1: what was copied leaves the tray, with the records.
#[test]
fn a_level_1_tray_import_clears_what_landed() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path(), None);
    w.engine
        .stage_assets(
            &UI,
            AssetIdsArgs {
                asset_ids: vec![w.id("Rock"), w.id("Moss")],
            },
        )
        .unwrap();
    let started = w
        .engine
        .import_staged(&UI, ImportStagedArgs::default())
        .unwrap();
    let ImportAnswer::Started(s) = &started else {
        panic!("{started:?}")
    };
    let job = ended(&w.engine, &s.job.job_id);
    assert_eq!(job["state"], "done", "{job}");
    assert!(
        w.engine.staged_rows().unwrap().is_empty(),
        "the tray emptied"
    );
    assert_eq!(
        w.tree(),
        ["Assets/Lodestash/Moss.png", "Assets/Lodestash/Rock.png"]
    );
}
