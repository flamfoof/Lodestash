//! The import dup-guard and its choice (ENGINE-API §5.4; UI-SPEC §16.2's conflict and running
//! states): `ask` answers which assets are already in the project and starts nothing, `skip`
//! imports the rest, `overwrite` replaces only the copies Lodestash itself put into the project.
//! Every engine, library and Unity project here is a temp dir; the "plugin" is the test, polling
//! and acking as ENGINE-API §5.3 says — polling from the start, so every import here is Level 2
//! (queued; ADR-0036). Level 1's own are `tests_level1.rs`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, CrawlRecord, ImportSpec};
use lodestash_protocol::dto::*;
use lodestash_protocol::{Caller, Operations};
use serde_json::{json, Value};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;
const SETTLE: Duration = Duration::from_secs(5);

/// The library, a Unity project, and what an earlier import left in it:
/// - `kept` — recorded, its copy on disk: **in the project**;
/// - `gone` — recorded, its copy deleted from the project since: **not** in the project;
/// - `fresh` — never imported;
/// - `shared` — recorded at a path inside a second library's root, which is inside the project
///   (`Assets/Shared` registered as a library): in the project, and an original — never replaced.
struct World {
    engine: Engine,
    cfg: EngineConfig,
    project: PathBuf,
    pid: i64,
    kept: i64,
    gone: i64,
    fresh: i64,
    shared: i64,
}

const OLD: &str = "the copy an earlier import wrote";

fn world(root: &Path) -> World {
    let project = root.join("Game");
    fs::create_dir_all(project.join("Assets/Lodestash")).unwrap();
    fs::create_dir_all(project.join("Assets/Shared")).unwrap();
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::write(project.join("Assets/Lodestash/kept.png"), OLD).unwrap();
    fs::write(project.join("Assets/Shared/shared.png"), OLD).unwrap();

    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let mut named = std::collections::HashMap::new();
    let pid;
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let rec = |name: &str| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: name.into(),
            name: name.into(),
            media_type: "image".into(),
            size_bytes: 1,
            mtime: 1,
        };
        let lib = root.join("lib").to_string_lossy().into_owned();
        let src = c.upsert_import_source("Lib", &lib, "folder").unwrap();
        c.record_crawl(
            src,
            None,
            &[rec("kept.png"), rec("gone.png"), rec("fresh.png")],
        )
        .unwrap();
        let inside = project.join("Assets/Shared").to_string_lossy().into_owned();
        let shared = c.upsert_import_source("Shared", &inside, "folder").unwrap();
        c.record_crawl(shared, None, &[rec("shared.png")]).unwrap();
        let ids = c.recent_asset_ids(10).unwrap();
        for row in c.asset_summaries(&ids).unwrap() {
            named.insert(row.name.clone(), row.id);
        }
        pid = c
            .register_project(&project.to_string_lossy(), None, None)
            .unwrap();
        c.set_active_project(pid).unwrap();
        let spec = |name: &str, dest: &str| ImportSpec {
            asset_id: named[name],
            source_package_id: None,
            dest_path: dest.into(),
            unity_guid: None,
            with_deps: false,
            // What an earlier import wrote (M44): `OLD`, which is what is there.
            written: Some(crate::written::of_bytes(OLD.as_bytes())),
            meta_written: None,
        };
        c.record_imports(
            pid,
            &[
                spec("kept.png", "Assets/Lodestash/kept.png"),
                spec("gone.png", "Assets/Lodestash/gone.png"),
                spec("shared.png", "Assets/Shared/shared.png"),
            ],
            "earlier",
        )
        .unwrap();
    }
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    // No Asset Store cache is looked for: this is not the owner's profile.
    engine.set_unity_cache_roots(Vec::new());
    // The plugin's heartbeat: its first poll, before any import (Level 2).
    assert!(engine.poll_import_queue(pid).unwrap().is_empty());
    World {
        engine,
        cfg,
        project,
        pid,
        kept: named["kept.png"],
        gone: named["gone.png"],
        fresh: named["fresh.png"],
        shared: named["shared.png"],
    }
}

fn ask(ids: &[i64], existing: ExistingChoice) -> ImportRequest {
    ImportRequest {
        asset_ids: ids.to_vec(),
        project_id: None,
        dest_subfolder: None,
        with_dependencies: false,
        existing,
    }
}

fn wire<T: serde::Serialize>(answer: T) -> Value {
    serde_json::to_value(answer).expect("an answer serializes")
}

/// The plugin's poll: the one request this import queued.
fn polled(w: &World) -> crate::ops::ImportQueuePayload {
    let deadline = Instant::now() + SETTLE;
    loop {
        let mut reqs = w.engine.poll_import_queue(w.pid).unwrap();
        if let Some(r) = reqs.pop() {
            assert!(reqs.is_empty(), "one request");
            return r;
        }
        assert!(Instant::now() < deadline, "never queued");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The plugin acks `ids` at `Assets/Lodestash/<name>`, writing each file as it would.
fn ack(w: &World, req: &crate::ops::ImportQueuePayload, ids: &[i64]) {
    let imported = ids
        .iter()
        .map(|id| {
            let name = &req
                .assets
                .iter()
                .find(|a| a.id == *id)
                .expect("queued")
                .name;
            let dest = format!("Assets/Lodestash/{name}");
            fs::write(w.project.join(&dest), "the new copy").unwrap();
            AckAsset {
                asset_id: *id,
                dest_path: dest,
                unity_guid: Some(format!("guid-{id}")),
            }
        })
        .collect();
    w.engine.ack_import(&req.request_id, imported).unwrap();
}

fn settle(w: &World, job_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE;
    loop {
        let job = w.engine.jobs().get(job_id).expect("the job").to_wire();
        if job["state"] != "running" && job["state"] != "queued" {
            return job;
        }
        assert!(
            Instant::now() < deadline,
            "job {job_id} never settled: {job}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn batch_files(w: &World, batch: &str) -> Vec<String> {
    let c = Catalog::open(&w.cfg.catalog).unwrap();
    let mut files: Vec<String> = c
        .import_batch_files(batch)
        .unwrap()
        .into_iter()
        .map(|(_, dest)| dest)
        .collect();
    files.sort();
    files
}

fn read(w: &World, rel: &str) -> String {
    fs::read_to_string(w.project.join(rel)).unwrap()
}

#[test]
fn ask_answers_a_partial_conflict_and_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let answer = w
        .engine
        .import_to_project(&UI, ask(&[w.kept, w.gone, w.fresh], ExistingChoice::Ask))
        .unwrap();
    let ImportAnswer::Conflict(c) = &answer else {
        panic!("a choice to make: {answer:?}")
    };
    assert_eq!(c.existing, vec![w.kept], "a record whose copy is on disk");
    assert_eq!(
        c.new,
        vec![w.gone, w.fresh],
        "a copy deleted from the project is not in it (§5.4 'still resolves')"
    );
    let body = wire(&answer);
    assert_eq!(body["job_id"], Value::Null);
    assert!(body.get("imported_existing").is_none(), "{body}");
    assert!(
        w.engine.poll_import_queue(w.pid).unwrap().is_empty(),
        "nothing queued"
    );
    assert!(w.engine.jobs().list().is_empty(), "no job made");
}

#[test]
fn skip_imports_the_rest_and_leaves_the_copies_there() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let answer = w
        .engine
        .import_to_project(&UI, ask(&[w.kept, w.gone, w.fresh], ExistingChoice::Skip))
        .unwrap();
    let ImportAnswer::Started(s) = &answer else {
        panic!("a job: {answer:?}")
    };
    assert_eq!(s.skipped_existing, vec![w.kept]);
    assert!(s.overwriting.is_empty());
    let req = polled(&w);
    let mut queued: Vec<i64> = req.assets.iter().map(|a| a.id).collect();
    queued.sort();
    let mut want = vec![w.gone, w.fresh];
    want.sort();
    assert_eq!(queued, want, "the existing copy is not sent again");
    assert!(req.replace.is_empty(), "skip replaces nothing");
    ack(&w, &req, &[w.gone, w.fresh]);
    let job = settle(&w, &s.job.job_id);
    assert_eq!(job["state"], "done");
    assert_eq!(job["result"]["recorded"], 2, "{job}");
    assert_eq!(
        job["result"]["replaced"], 1,
        "the gone copy's record is taken over by the new one"
    );
    assert_eq!(read(&w, "Assets/Lodestash/kept.png"), OLD, "left alone");
    let batch = job["result"]["batch_id"].as_str().unwrap();
    assert_eq!(
        batch_files(&w, batch),
        vec!["Assets/Lodestash/fresh.png", "Assets/Lodestash/gone.png"]
    );
    assert_eq!(
        batch_files(&w, "earlier"),
        vec!["Assets/Lodestash/kept.png", "Assets/Shared/shared.png"],
        "the re-imported record left the earlier run"
    );
}

#[test]
fn all_in_the_project_asks_and_then_skip_is_nothing_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let asked = w
        .engine
        .import_to_project(&UI, ask(&[w.kept, w.shared], ExistingChoice::Ask))
        .unwrap();
    let ImportAnswer::Conflict(c) = &asked else {
        panic!("{asked:?}")
    };
    assert_eq!(c.existing, vec![w.kept, w.shared]);
    assert!(c.new.is_empty());

    let skipped = w
        .engine
        .import_to_project(&UI, ask(&[w.kept, w.shared], ExistingChoice::Skip))
        .unwrap();
    assert!(
        matches!(&skipped, ImportAnswer::Skipped(s) if s.imported_existing == vec![w.kept, w.shared]),
        "{skipped:?}"
    );
    assert_eq!(wire(&skipped)["job_id"], Value::Null);
    assert!(w.engine.jobs().list().is_empty(), "no job made");
}

/// Overwrite replaces Lodestash's own copy and only that: a recorded file inside a library root
/// (an original) is left as it is, said in `skipped_existing`, and not offered to the plugin.
#[test]
fn overwrite_replaces_only_lodestash_copies() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let answer = w
        .engine
        .import_to_project(
            &UI,
            ask(&[w.kept, w.shared, w.fresh], ExistingChoice::Overwrite),
        )
        .unwrap();
    let ImportAnswer::Started(s) = &answer else {
        panic!("a job: {answer:?}")
    };
    assert_eq!(s.overwriting, vec![w.kept]);
    assert_eq!(
        s.skipped_existing,
        vec![w.shared],
        "inside a library root: never replaced"
    );
    let body = wire(&answer);
    assert_eq!(body["overwriting"], json!([w.kept]));
    assert!(body["summary"]
        .as_str()
        .unwrap()
        .contains("replacing 1 already there"));

    let req = polled(&w);
    assert_eq!(
        req.replace,
        vec![(w.kept, "Assets/Lodestash/kept.png".to_string())],
        "the only file the plugin may write over"
    );
    assert!(
        !req.assets.iter().any(|a| a.id == w.shared),
        "the original is not sent"
    );
    ack(&w, &req, &[w.kept, w.fresh]);
    let job = settle(&w, &s.job.job_id);
    assert_eq!(job["result"]["recorded"], 2, "{job}");
    assert_eq!(job["result"]["replaced"], 1, "{job}");
    assert_eq!(read(&w, "Assets/Lodestash/kept.png"), "the new copy");
    assert_eq!(read(&w, "Assets/Shared/shared.png"), OLD, "the original");
    // The replaced record moved to the new run: undoing the earlier one no longer touches it.
    assert_eq!(
        batch_files(&w, "earlier"),
        vec!["Assets/Lodestash/gone.png", "Assets/Shared/shared.png"]
    );
}

/// R20 (ADR-0046): a copy changed since Lodestash wrote it — edited in Unity, or the person's own
/// file now at that name — is never replaced: it is left with `skipped_existing`, never offered to
/// the plugin, and its bytes and record stay. A record from before M44 (no fingerprint) is left the
/// same way.
#[test]
fn overwrite_never_replaces_a_copy_changed_since_it_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    fs::write(
        w.project.join("Assets/Lodestash/kept.png"),
        "edited in Unity",
    )
    .unwrap();
    let answer = w
        .engine
        .import_to_project(&UI, ask(&[w.kept, w.fresh], ExistingChoice::Overwrite))
        .unwrap();
    let ImportAnswer::Started(s) = &answer else {
        panic!("a job: {answer:?}")
    };
    assert!(s.overwriting.is_empty(), "{answer:?}");
    assert_eq!(s.skipped_existing, vec![w.kept], "left, as with skip");
    let req = polled(&w);
    assert!(req.replace.is_empty(), "nothing the plugin may write over");
    assert!(!req.assets.iter().any(|a| a.id == w.kept));
    assert_eq!(read(&w, "Assets/Lodestash/kept.png"), "edited in Unity");

    // As written again, but recorded before M44: nothing shows it unchanged, so it is left too.
    fs::write(w.project.join("Assets/Lodestash/kept.png"), OLD).unwrap();
    rusqlite::Connection::open(&w.cfg.catalog)
        .unwrap()
        .execute(
            "UPDATE import_record SET written_size = NULL, written_hash = NULL WHERE asset_id = ?1",
            [w.kept],
        )
        .unwrap();
    let again = w
        .engine
        .import_to_project(&UI, ask(&[w.kept], ExistingChoice::Overwrite))
        .unwrap();
    assert!(
        matches!(&again, ImportAnswer::Skipped(s) if s.imported_existing == vec![w.kept]),
        "{again:?}"
    );
    assert_eq!(read(&w, "Assets/Lodestash/kept.png"), OLD);
}

#[test]
fn overwrite_with_nothing_safe_to_replace_is_nothing_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let answer = w
        .engine
        .import_to_project(&UI, ask(&[w.shared], ExistingChoice::Overwrite))
        .unwrap();
    assert!(
        matches!(&answer, ImportAnswer::Skipped(s) if s.imported_existing == vec![w.shared]),
        "{answer:?}"
    );
    assert_eq!(read(&w, "Assets/Shared/shared.png"), OLD);
}

/// A copy whose project folder cannot be found cannot be shown gone, nor shown safe to replace.
#[test]
fn a_project_folder_that_is_gone_keeps_every_record_and_replaces_none() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    fs::rename(&w.project, dir.path().join("Moved")).unwrap();
    let answer = w
        .engine
        .import_to_project(&UI, ask(&[w.kept, w.gone], ExistingChoice::Overwrite))
        .unwrap();
    assert!(
        matches!(&answer, ImportAnswer::Skipped(s) if s.imported_existing == vec![w.kept, w.gone]),
        "{answer:?}"
    );
}

/// `import_staged` carries the choice, and a completed import takes what is now in the project
/// out of the tray — the picks acked and the ones already there — and nothing else.
#[test]
fn import_staged_carries_the_choice_and_clears_what_landed() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    w.engine
        .stage_assets(
            &UI,
            AssetIdsArgs {
                asset_ids: vec![w.kept, w.gone, w.fresh],
            },
        )
        .unwrap();
    let staged = |w: &World| {
        let mut ids: Vec<i64> = w
            .engine
            .staged_rows()
            .unwrap()
            .iter()
            .map(|a| a.id)
            .collect();
        ids.sort();
        ids
    };
    let asked = w
        .engine
        .import_staged(
            &UI,
            ImportStagedArgs {
                existing: ExistingChoice::Ask,
            },
        )
        .unwrap();
    assert!(
        matches!(&asked, ImportAnswer::Conflict(c) if c.existing == vec![w.kept]),
        "{asked:?}"
    );
    assert_eq!(staged(&w).len(), 3, "asking changes nothing");

    let started = w
        .engine
        .import_staged(&UI, ImportStagedArgs::default())
        .unwrap();
    let ImportAnswer::Started(s) = &started else {
        panic!("{started:?}")
    };
    assert_eq!(s.skipped_existing, vec![w.kept], "skip is the default");
    let req = polled(&w);
    // The editor reports only one of the two it was sent.
    ack(&w, &req, &[w.fresh]);
    assert_eq!(settle(&w, &s.job.job_id)["state"], "done");
    assert_eq!(
        staged(&w),
        vec![w.gone],
        "the pick the editor did not report stays staged"
    );
}

/// An import stopped before the editor took it is not handed out, and records nothing.
#[test]
fn a_stopped_import_is_not_handed_to_the_editor() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let answer = w
        .engine
        .import_to_project(&UI, ask(&[w.fresh], ExistingChoice::Skip))
        .unwrap();
    let ImportAnswer::Started(s) = &answer else {
        panic!("{answer:?}")
    };
    w.engine
        .cancel_job(
            &UI,
            JobArgs {
                job_id: s.job.job_id.clone(),
            },
        )
        .unwrap();
    assert_eq!(settle(&w, &s.job.job_id)["state"], "cancelled");
    assert!(w.engine.poll_import_queue(w.pid).unwrap().is_empty());
}

/// The wire: the choice is optional and defaults to skip on both planes' shared input type.
#[test]
fn the_choice_defaults_to_skip() {
    let req: ImportRequest = serde_json::from_value(json!({ "asset_ids": [1] })).unwrap();
    assert_eq!(req.existing, ExistingChoice::Skip);
    let staged: ImportStagedArgs = serde_json::from_value(json!({})).unwrap();
    assert_eq!(staged.existing, ExistingChoice::Skip);
    let ask: ImportStagedArgs = serde_json::from_value(json!({ "existing": "overwrite" })).unwrap();
    assert_eq!(ask.existing, ExistingChoice::Overwrite);
    assert!(serde_json::from_value::<ImportStagedArgs>(json!({ "existing": "replace" })).is_err());
}

// ── Batch undo's fence (V2-S1) ─────────────────────────────────────────────────────────────────
// Undo deletes what an import copied, so it holds to the fence overwrite does: a recorded file
// inside a library source root (or the Unity Asset Store cache) is an original, and stays.

/// The world's `earlier` batch recorded `shared.png` inside `Assets/Shared`, a library root: undo
/// leaves that file's bytes (and its `.meta`) exactly as they were, says so in `kept`, and keeps
/// its record — the copy is still in the project — while Lodestash's own copy goes.
#[test]
fn batch_undo_never_deletes_a_file_inside_a_library_root() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let original = w.project.join("Assets/Shared/shared.png");
    let meta = w.project.join("Assets/Shared/shared.png.meta");
    fs::write(&meta, "guid: 1").unwrap();
    let before = fs::read(&original).unwrap();

    let done = w.engine.undo_import(
        &UI,
        BatchArgs {
            batch_id: "earlier".into(),
        },
    );

    assert_eq!(
        fs::read(&original).ok(),
        Some(before),
        "batch undo deleted or changed a library original inside the project"
    );
    let done = done.expect("the undo answers");
    assert_eq!(done.kept, 1, "the original is reported kept: {done:?}");
    assert_eq!(done.failed, 0, "{done:?}");
    assert!(meta.exists(), "the original's Unity sidecar was deleted");
    assert!(
        !w.project.join("Assets/Lodestash/kept.png").exists(),
        "Lodestash's own copy is still removed"
    );
    assert_eq!(
        batch_files(&w, "earlier"),
        vec!["Assets/Shared/shared.png"],
        "only the kept file's record stays, so the run stays listed"
    );
    assert_eq!(serde_json::to_value(&done).unwrap()["kept"], 1);

    // Asked again, the same: kept, never deleted.
    let again = w
        .engine
        .undo_import(
            &UI,
            BatchArgs {
                batch_id: "earlier".into(),
            },
        )
        .expect("a second undo answers");
    assert_eq!((again.kept, again.failed), (1, 0));
    assert_eq!(read(&w, "Assets/Shared/shared.png"), OLD);
}

/// The Unity Asset Store cache is fenced like a library root: a recorded file that resolves inside
/// it is kept.
#[test]
fn batch_undo_never_deletes_a_file_inside_the_asset_store_cache() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    // The test's stand-in for the cache, over the folder Lodestash's own copies sit in.
    w.engine
        .set_unity_cache_roots(vec![w.project.join("Assets/Lodestash")]);

    let done = w
        .engine
        .undo_import(
            &UI,
            BatchArgs {
                batch_id: "earlier".into(),
            },
        )
        .expect("the undo answers");
    assert_eq!(done.kept, 2, "shared.png and kept.png: {done:?}");
    assert_eq!(read(&w, "Assets/Lodestash/kept.png"), OLD);
    assert_eq!(read(&w, "Assets/Shared/shared.png"), OLD);
    assert_eq!(
        batch_files(&w, "earlier"),
        vec!["Assets/Lodestash/kept.png", "Assets/Shared/shared.png"],
        "the gone copy's record went; the kept ones stayed"
    );
}

/// A link inside the project to a library folder does not hide it: the recorded file is judged
/// where it resolves, inside the library root, and kept.
#[test]
fn batch_undo_does_not_follow_a_link_into_a_library_root() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    // `Assets/Linked` is a directory link to `Assets/Shared`, the library root; the import was
    // recorded through the link.
    let link = w.project.join("Assets").join("Linked");
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(w.project.join("Assets").join("Shared"))
            .output()
            .expect("mklink runs");
        assert!(made.status.success(), "junction: {made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(w.project.join("Assets/Shared"), &link).expect("symlink");
    {
        let c = Catalog::open(&w.cfg.catalog).unwrap();
        c.record_imports(
            w.pid,
            &[ImportSpec {
                asset_id: w.fresh,
                source_package_id: None,
                dest_path: "Assets/Linked/shared.png".into(),
                unity_guid: None,
                with_deps: false,
                written: None,
                meta_written: None,
            }],
            "linked",
        )
        .unwrap();
    }
    let done = w
        .engine
        .undo_import(
            &UI,
            BatchArgs {
                batch_id: "linked".into(),
            },
        )
        .expect("the undo answers");
    assert_eq!(done.kept, 1, "{done:?}");
    assert_eq!(read(&w, "Assets/Shared/shared.png"), OLD);
}
