//! The operations, called as an adapter calls them (v2 plan Task 3.1). The HTTP face of the same
//! behaviour is `lodestash-api`'s tests; these hold the domain rules that moved here from it. Every
//! engine here lives in a temp dir with its own config — none reads or writes the user's catalog,
//! config, caches, models or credential store.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, CrawlRecord};
use lodestash_protocol::dto::*;
use lodestash_protocol::{Caller, Operations};
use serde_json::{json, Value};

use crate::appraise::Models;
use crate::jobs::JobState;
use crate::{Engine, EngineConfig, EngineStatus};

const SETTLE: Duration = Duration::from_secs(5);
const AGENT: Caller = Caller::Agent;

/// An engine over a catalog `seed` filled before it started, with nothing on the idle lane the
/// test did not ask for and no model loaded.
fn engine_over(root: &Path, seed: impl FnOnce(&mut Catalog)) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(root);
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
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    (engine, cfg)
}

/// A typed answer as the JSON it is on the wire — what these tests read.
fn wire<T: serde::Serialize>(answer: T) -> Value {
    serde_json::to_value(answer).expect("an answer serializes")
}

fn rec(name: &str, media: &str) -> CrawlRecord {
    CrawlRecord {
        workspace_rel: None,
        content_hash: None,
        rel_path: name.into(),
        name: name.into(),
        media_type: media.into(),
        size_bytes: 1,
        mtime: 1,
    }
}

/// `images` walls and `models` pillars in library "Lib", one arch in "Other".
fn two_libraries(root: &Path, images: usize, models: usize) -> (Engine, EngineConfig, i64, i64) {
    let mut ids = (0, 0);
    let (engine, cfg) = engine_over(root, |c| {
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        let mut records: Vec<CrawlRecord> = (0..images)
            .map(|i| rec(&format!("wall {i:04}.png"), "image"))
            .collect();
        records.extend((0..models).map(|i| rec(&format!("wall pillar {i:02}.fbx"), "model_3d")));
        c.record_crawl(src, None, &records).unwrap();
        let other = c
            .upsert_import_source("Other", "C:/other", "folder")
            .unwrap();
        c.record_crawl(other, None, &[rec("arch.fbx", "model_3d")])
            .unwrap();
        ids = (src, other);
    });
    (engine, cfg, ids.0, ids.1)
}

fn walk_args(source_id: i64) -> ListAssetsArgs {
    ListAssetsArgs {
        source_id,
        package_id: None,
        media_type: None,
        status: None,
        tag_state: None,
        selection: None,
        limit: None,
        cursor: None,
    }
}

fn ids(page: &Value) -> Vec<i64> {
    page["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_i64().unwrap())
        .collect()
}

fn settle(engine: &Engine, job_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE;
    loop {
        let job = engine.jobs().get(job_id).expect("the job").to_wire();
        if !matches!(
            job["state"].as_str(),
            Some("awaiting_approval" | "queued" | "running")
        ) {
            return job;
        }
        assert!(
            Instant::now() < deadline,
            "job {job_id} never settled: {job}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A walk pages by cursor to every asset once, and a cursor is refused when it is not this walk's
/// — another scope, another catalog, a random selection, or garbage.
#[test]
fn a_walk_pages_by_cursor_and_refuses_anyone_elses() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, src, _) = two_libraries(dir.path(), 60, 0);
    let mut req = ListAssetsArgs {
        limit: Some(25),
        ..walk_args(src)
    };
    let (mut all, mut pages) = (Vec::new(), 0);
    loop {
        let page = engine.list_assets(&AGENT, req.clone()).unwrap();
        pages += 1;
        all.extend(ids(&page));
        match page["next_cursor"].as_str() {
            Some(c) => req.cursor = Some(c.to_string()),
            None => break,
        }
    }
    assert_eq!((pages, all.len()), (3, 60));
    let mut unique = all.clone();
    unique.dedup();
    assert_eq!(unique.len(), 60, "an asset came back twice");

    let first = engine
        .list_assets(
            &AGENT,
            ListAssetsArgs {
                limit: Some(25),
                ..walk_args(src)
            },
        )
        .unwrap();
    let cursor = first["next_cursor"].as_str().unwrap().to_string();
    let catalog_id = engine.get_server_info(&AGENT, NoInput {}).unwrap()["catalog_id"]
        .as_str()
        .unwrap()
        .to_string();
    let base = || ListAssetsArgs {
        cursor: Some(cursor.clone()),
        ..walk_args(src)
    };
    assert!(engine.list_assets(&AGENT, base()).is_ok(), "its own walk");
    let code = |r: ListAssetsArgs| engine.list_assets(&AGENT, r).unwrap_err().code;
    let mut r = base();
    r.media_type = Some("image".into());
    assert_eq!(code(r), "invalid_cursor", "another scope");
    let mut r = base();
    r.selection = Some("random".into());
    assert_eq!(code(r), "invalid_cursor", "a random selection");
    let mut r = base();
    r.cursor = Some("w1.x.y.z.q".into());
    assert_eq!(code(r), "invalid_cursor", "garbage");
    let mut r = base();
    r.cursor = Some(cursor.replace(&catalog_id, "00000000000000000000000000000000"));
    assert_eq!(code(r), "invalid_cursor", "another catalog");
}

/// Bad input is refused by name, never widened or emptied.
#[test]
fn a_bad_request_is_invalid_not_empty() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, cfg, src, other) = two_libraries(dir.path(), 3, 1);
    let package_of_other = {
        let c = rusqlite::Connection::open(&cfg.catalog).unwrap();
        c.execute(
            "INSERT INTO package (uuid, source_id, package_path, name) VALUES ('p', ?1, 'x', 'P')",
            [other],
        )
        .unwrap();
        c.last_insert_rowid()
    };
    let code = |r: ListAssetsArgs| engine.list_assets(&AGENT, r).unwrap_err().code;
    for bad in [
        ListAssetsArgs {
            media_type: Some("mesh".into()),
            ..walk_args(src)
        },
        ListAssetsArgs {
            status: Some("done".into()),
            ..walk_args(src)
        },
        ListAssetsArgs {
            tag_state: Some("some".into()),
            ..walk_args(src)
        },
        ListAssetsArgs {
            selection: Some("first".into()),
            ..walk_args(src)
        },
        ListAssetsArgs {
            limit: Some(0),
            ..walk_args(src)
        },
        ListAssetsArgs {
            limit: Some(super::discovery::MAX_PAGE + 1),
            ..walk_args(src)
        },
        walk_args(-1),
        walk_args(9999),
        ListAssetsArgs {
            package_id: Some(package_of_other),
            ..walk_args(src)
        },
    ] {
        assert_eq!(code(bad.clone()), "invalid_argument", "{bad:?}");
    }
    let models = engine
        .list_assets(
            &AGENT,
            ListAssetsArgs {
                media_type: Some("model_3d".into()),
                ..walk_args(src)
            },
        )
        .unwrap();
    assert_eq!(
        ids(&models).len(),
        1,
        "the other library's model is not here"
    );
    assert_eq!(models["assets"][0]["source_id"], src);
    assert_eq!(models["assets"][0]["file_availability"], "denied");
    // The person is not an agent: nothing is denied them.
    let mine = engine
        .list_assets(
            &Caller::Ui,
            ListAssetsArgs {
                media_type: Some("model_3d".into()),
                ..walk_args(src)
            },
        )
        .unwrap();
    assert_eq!(mine["assets"][0]["file_availability"], "missing");

    let search = |tags: Vec<&str>| {
        engine.search_assets(
            &AGENT,
            SearchArgs {
                tags: Some(tags.into_iter().map(str::to_string).collect()),
                ..Default::default()
            },
        )
    };
    assert_eq!(search(vec!["wall"]).unwrap_err().code, "invalid_argument");
    assert_eq!(search(vec![":wall"]).unwrap_err().code, "invalid_argument");
    assert!(search(vec!["subject:wall"]).is_ok());
}

/// Both searches take the scope before they rank: two models behind sixty images that match the
/// same word are found with a limit of five (v1 plan S12).
#[test]
fn search_ranks_inside_its_scope() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, src, _) = two_libraries(dir.path(), 60, 2);
    let args = SearchArgs {
        query: "wall".into(),
        limit: Some(5),
        source_id: Some(src),
        media_type: Some("model_3d".into()),
        ..Default::default()
    };
    let found = engine.search_assets(&AGENT, args.clone()).unwrap();
    let names: Vec<&str> = found["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["media_type"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["model_3d", "model_3d"], "{found}");

    assert_eq!(
        engine
            .semantic_search(&AGENT, args.clone())
            .unwrap_err()
            .code,
        "ai_unavailable",
        "no model is loaded"
    );
    engine.set_query_embedder(Some(Box::new(|_| vec![("none".to_string(), vec![1.0])])));
    let semantic = engine.semantic_search(&AGENT, args).unwrap();
    assert_eq!(
        semantic["results"].as_array().unwrap().len(),
        2,
        "the hybrid path scopes before ranking too"
    );
}

/// Heavy work is bounded (v1 plan S12b): two pulls at once, a third is `busy` straight away, and
/// a caller waiting past the deadline gets `deadline_exceeded` while the pull runs on — its slot
/// held until it really ends.
#[test]
fn archive_pulls_are_bounded_and_answer_within_a_deadline() {
    use std::sync::Barrier;
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, _, _) = two_libraries(dir.path(), 1, 0);
    engine.set_heavy_deadline(Duration::from_millis(300));
    let release = Arc::new(Barrier::new(3));
    let pulls: Vec<_> = (0..2)
        .map(|_| {
            let (engine, gate) = (engine.clone(), release.clone());
            std::thread::spawn(move || {
                engine.heavy(move || {
                    gate.wait();
                    Ok(1)
                })
            })
        })
        .collect();
    let deadline = Instant::now() + SETTLE;
    while engine.heavy_in_flight() < 2 {
        assert!(Instant::now() < deadline, "the two pulls never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.heavy(|| Ok(3)).unwrap_err().code, "busy");
    for pull in pulls {
        assert_eq!(pull.join().unwrap().unwrap_err().code, "deadline_exceeded");
    }
    assert_eq!(
        engine.heavy_in_flight(),
        2,
        "an overrun gave its slot back early"
    );
    release.wait();
    let deadline = Instant::now() + SETTLE;
    while engine.heavy_in_flight() > 0 {
        assert!(Instant::now() < deadline, "the pulls never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.heavy(|| Ok(4)).unwrap(), 4);
}

/// `get_assets` answers in the order asked, lists what it cannot return — including an asset
/// outside the named library, reported like one that does not exist — and refuses a malformed id
/// list outright.
#[test]
fn a_read_keeps_order_and_names_what_it_cannot_return() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, src, other) = two_libraries(dir.path(), 3, 0);
    let mine = ids(&engine.list_assets(&AGENT, walk_args(src)).unwrap());
    let theirs = ids(&engine.list_assets(&AGENT, walk_args(other)).unwrap())[0];
    let read = engine
        .get_assets(
            &AGENT,
            GetAssetsArgs {
                asset_ids: vec![mine[2], 424242, mine[0], theirs],
                source_id: Some(src),
            },
        )
        .unwrap();
    assert_eq!(ids(&read), vec![mine[2], mine[0]]);
    assert_eq!(
        read["unavailable"],
        json!([{"id": 424242, "code": "asset_not_found"}, {"id": theirs, "code": "asset_not_found"}])
    );
    assert!(read["assets"][0]["analysis_revision"]
        .as_str()
        .is_some_and(|r| r.starts_with("a1-")));
    for bad in [vec![], vec![mine[0], mine[0]], vec![0], (1..=101).collect()] {
        let err = engine
            .get_assets(
                &AGENT,
                GetAssetsArgs {
                    asset_ids: bad.clone(),
                    source_id: None,
                },
            )
            .unwrap_err();
        assert_eq!(err.code, "invalid_argument", "{bad:?}");
    }
}

/// An in-pack material still resolves to something renderable: its own locator and its albedo's,
/// both inside the pack.
#[test]
fn an_in_pack_material_carries_both_its_own_locator_and_its_albedos() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, cfg) = engine_over(dir.path(), |_| {});
    rusqlite::Connection::open(&cfg.catalog)
        .unwrap()
        .execute_batch(
            "INSERT INTO import_source (id, uuid, name, root_path, kind)
                 VALUES (1, 'src-1', 's', '/s', 'folder');
             INSERT INTO package (id, uuid, source_id, package_path, name)
                 VALUES (10, 'p1', 1, 'G:/cache/Pack.unitypackage', 'Pack');
             INSERT INTO package_entry (id, package_id, guid, pathname, tar_offset, size_bytes) VALUES
                 (100, 10, 'g1', 'Assets/Stone.mat', 4096, 512),
                 (101, 10, 'g2', 'Assets/Stone_albedo.png', 8192, 2048);
             INSERT INTO asset (id, uuid, source_id, media_type_id, package_id, name, created_at, updated_at) VALUES
                 (1, 'a1', 1, (SELECT id FROM media_type WHERE code = 'material'), 10, 'Stone', 0, 0),
                 (2, 'a2', 1, (SELECT id FROM media_type WHERE code = 'image'), 10, 'Stone_albedo', 0, 0);
             INSERT INTO asset_file (id, asset_id, rel_path, ext, size_bytes, mtime, package_entry_id, workspace_rel) VALUES
                 (1, 1, 'Stone.mat', 'mat', 512, 0, 100, NULL),
                 (2, 2, 'Stone_albedo.png', 'png', 2048, 0, 101, NULL);
             UPDATE asset SET primary_file_id = 1 WHERE id = 1;
             UPDATE asset SET primary_file_id = 2 WHERE id = 2;
             INSERT INTO asset_relationship (from_asset_id, to_asset_id, kind, state)
                 VALUES (1, 2, 'uses_texture', 'resolved');",
        )
        .expect("fixture");
    let s = engine
        .preview_subject(1)
        .unwrap()
        .expect("the material resolves");
    assert_eq!(s.media_type, "material");
    assert!(s.disk_path.is_none(), "an in-pack material has no file");
    let locator = |offset, size, ext: &str| {
        Some((
            "G:/cache/Pack.unitypackage".to_string(),
            offset,
            size,
            ext.to_string(),
        ))
    };
    assert_eq!(s.in_pack, locator(4096, 512, "mat"));
    assert!(s.albedo.is_none(), "the texture is not on disk either");
    assert_eq!(s.albedo_in_pack, locator(8192, 2048, "png"));
}

/// A library with `rock.mat` → `rock_albedo.png`, an unrelated texture, and the files on disk.
fn export_fixture(root: &Path) -> (Engine, EngineConfig, std::path::PathBuf, i64, i64) {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    for f in ["rock.mat", "rock_albedo.png", "unrelated.png"] {
        std::fs::write(lib.join(f), b"x").unwrap();
    }
    let mut pair = (0, 0);
    let (engine, cfg) = engine_over(root, |cat| {
        let src = cat
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        cat.record_crawl(
            src,
            None,
            &[
                rec("rock.mat", "material"),
                rec("rock_albedo.png", "texture"),
                rec("unrelated.png", "texture"),
            ],
        )
        .unwrap();
        let id = |name: &str| {
            cat.assets_for_source(src)
                .unwrap()
                .into_iter()
                .find(|a| a.rel_path == name)
                .unwrap()
                .asset_id
        };
        let (mat, tex) = (id("rock.mat"), id("rock_albedo.png"));
        cat.record_dependencies(tex, Some("texguid"), "uses_texture", &[])
            .unwrap();
        cat.record_dependencies(mat, Some("matguid"), "uses_texture", &["texguid".into()])
            .unwrap();
        pair = (mat, tex);
    });
    (engine, cfg, lib, pair.0, pair.1)
}

/// `with_dependencies` copies the closure, not just the named asset — and the detail names exactly
/// what an export would add. The agent's export writes nothing until the person approves it, and a
/// denial is final.
#[test]
fn an_agents_export_waits_for_approval_and_copies_the_closure() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, lib, mat, tex) = export_fixture(dir.path());
    let detail = engine.get_asset(&AGENT, AssetArgs { id: mat }).unwrap();
    assert_eq!(detail["dependencies"]["asset_ids"], json!([tex]));

    let dest = dir.path().join("out");
    let export = |dest: &Path| ExportArgs {
        asset_ids: vec![mat],
        dest_path: dest.to_string_lossy().into(),
        with_dependencies: true,
    };
    let parked = wire(engine.export_asset(&AGENT, export(&dest)).unwrap());
    assert_eq!(parked["state"], "awaiting_approval");
    assert!(!dest.exists(), "an unapproved export writes nothing");
    let job_id = parked["job_id"].as_str().unwrap();
    engine.approve_job(job_id);
    let done = settle(&engine, job_id);
    assert_eq!(done["state"], "done", "{done}");
    assert!(dest.join("rock.mat").exists() && dest.join("rock_albedo.png").exists());
    assert!(
        !dest.join("unrelated.png").exists(),
        "closure, not the library"
    );
    assert_eq!(done["result"]["dependencies_added"], 1);
    assert!(lib.join("rock.mat").exists(), "the original is untouched");

    let denied = wire(
        engine
            .export_asset(&AGENT, export(&dir.path().join("out2")))
            .unwrap(),
    );
    let denied_id = denied["job_id"].as_str().unwrap();
    engine.deny_job(denied_id);
    assert_eq!(
        engine.jobs().get(denied_id).unwrap().state(),
        JobState::Cancelled
    );
    engine.approve_job(denied_id);
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        !dir.path().join("out2").exists(),
        "a denied export stays denied"
    );
}

/// The person's export is not parked: they are the one asking (ENGINE-API §2). The same code runs,
/// so the sandbox holds for them too.
#[test]
fn the_persons_export_runs_without_the_gate_but_not_without_the_sandbox() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, lib, mat, _) = export_fixture(dir.path());
    let dest = dir.path().join("mine");
    let started = engine
        .export_asset(
            &Caller::Ui,
            ExportArgs {
                asset_ids: vec![mat],
                dest_path: dest.to_string_lossy().into(),
                with_dependencies: false,
            },
        )
        .map(wire)
        .unwrap();
    assert_ne!(started["state"], "awaiting_approval");
    let done = settle(&engine, started["job_id"].as_str().unwrap());
    assert_eq!(done["state"], "done", "{done}");
    assert!(dest.join("rock.mat").exists());
    assert!(engine.jobs().awaiting_approval().is_empty());

    let refused = engine
        .export_asset(
            &Caller::Ui,
            ExportArgs {
                asset_ids: vec![mat],
                dest_path: lib.join("out").to_string_lossy().into(),
                with_dependencies: false,
            },
        )
        .unwrap_err();
    assert_eq!(refused.code, "forbidden_destination");
    assert!(!lib.join("out").exists());
}

/// The export sandbox judges a destination where it **resolves** (V2-S1): an export overwrites a
/// same-named file, so a folder reached through a link into a library root — or inside the Unity
/// Asset Store cache — is refused, and the original there is untouched.
#[test]
fn an_export_through_a_link_into_the_library_or_into_the_cache_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, lib, mat, _) = export_fixture(dir.path());
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    engine.set_unity_cache_roots(vec![cache.clone()]);
    let link = dir.path().join("looks-elsewhere");
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&lib)
            .output()
            .expect("mklink runs");
        assert!(made.status.success(), "junction: {made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&lib, &link).unwrap();

    // The refusal names the folder for what it is (designs 9 B1): the cache is not a library.
    for (dest, named) in [
        (link.clone(), "inside a library source root"),
        (link.join("new-folder"), "inside a library source root"),
        (
            cache.join("Publisher"),
            "inside the Unity Asset Store cache",
        ),
    ] {
        let refused = engine
            .export_asset(
                &Caller::Ui,
                ExportArgs {
                    asset_ids: vec![mat],
                    dest_path: dest.to_string_lossy().into(),
                    with_dependencies: false,
                },
            )
            .unwrap_err();
        assert_eq!(refused.code, "forbidden_destination", "{dest:?}");
        assert!(
            refused.message.contains(named),
            "{dest:?}: {}",
            refused.message
        );
    }
    assert_eq!(std::fs::read(lib.join("rock.mat")).unwrap(), b"x");
    assert!(!cache.join("Publisher").exists());
}

/// **Export to folder** from the desktop skips the gate, never the sandbox; a pick that cannot be
/// copied is counted and told apart; the originals survive.
#[test]
fn export_now_skips_the_gate_but_not_the_sandbox() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("here.png"), b"aaa").unwrap();
    let (engine, _) = engine_over(dir.path(), |cat| {
        let src = cat
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        cat.record_crawl(
            src,
            None,
            &[rec("here.png", "image"), rec("gone.png", "image")],
        )
        .unwrap();
    });
    let ids = ids(&engine.list_assets(&AGENT, walk_args(1)).unwrap());
    assert_eq!(ids.len(), 2, "fixture");
    let refusal = engine
        .export_now(ExportArgs {
            asset_ids: ids.clone(),
            dest_path: lib.join("out").to_string_lossy().into(),
            with_dependencies: false,
        })
        .expect_err("exporting into the library was allowed");
    assert!(
        refusal.contains("inside a library source root"),
        "{refusal}"
    );
    assert!(!lib.join("out").exists());

    let dest = dir.path().join("out");
    let report = engine
        .export_now(ExportArgs {
            asset_ids: ids,
            dest_path: dest.to_string_lossy().into(),
            with_dependencies: false,
        })
        .expect("export");
    assert_eq!(
        (report.written, report.unreachable, report.in_pack),
        (1, 1, 0)
    );
    assert!(dest.join("here.png").exists() && !dest.join("gone.png").exists());
    assert_eq!(std::fs::read(lib.join("here.png")).unwrap(), b"aaa");
}

/// R.4: an unreadable list of library roots refuses the export, on the gated path and on the
/// desktop's own, before a job exists — no roots would admit every folder, the library included.
#[test]
fn an_export_refuses_when_the_library_roots_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, cfg, lib, mat, _) = export_fixture(dir.path());
    rusqlite::Connection::open(&cfg.catalog)
        .unwrap()
        .execute_batch(
            "INSERT INTO import_source (uuid, name, root_path, kind)
             VALUES ('damaged', 'Damaged', x'00ff', 'folder');",
        )
        .unwrap();
    let inside = lib.join("out");
    let request = || ExportArgs {
        asset_ids: vec![mat],
        dest_path: inside.to_string_lossy().into(),
        with_dependencies: false,
    };
    let refused = engine.export_asset(&AGENT, request()).unwrap_err();
    assert_eq!(refused.code, "unavailable");
    assert!(engine.jobs().awaiting_approval().is_empty());
    let said = engine
        .export_now(request())
        .expect_err("ran without the roots");
    assert!(said.contains("source roots"), "{said}");
    assert!(!inside.exists());
}

/// The register → import → dup-guard round trip (ENGINE-API §5): no project ⇒ refused; register
/// activates; an import parks and records nothing until approved; the plugin's poll is leased; a
/// malformed ack is refused whole without consuming the request; the ack completes the job; and a
/// re-import is dup-guarded.
#[test]
fn an_import_parks_queues_leases_and_dup_guards() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, src, _) = two_libraries(dir.path(), 1, 0);
    let asset = ids(&engine.list_assets(&AGENT, walk_args(src)).unwrap())[0];
    let mk = |project_id| ImportRequest {
        asset_ids: vec![asset],
        project_id,
        dest_subfolder: None,
        with_dependencies: false,
        existing: Default::default(),
    };
    assert_eq!(
        engine.import_to_project(&AGENT, mk(None)).unwrap_err().code,
        "project_not_registered"
    );
    let registered = engine
        .register_project(
            &AGENT,
            RegisterProjectArgs {
                project_path: "C:/dev/Game".into(),
                unity_version: Some("6000.0.23f1".into()),
                pipeline: Some("urp".into()),
                dest_subfolder: None,
                color: None,
            },
        )
        .unwrap();
    let pid = registered.project_id;
    assert!(registered.is_active);
    // The plugin's heartbeat, before the import: it goes to the queue (Level 2, ADR-0036).
    assert!(engine.poll_import_queue(pid).unwrap().is_empty());

    let parked = wire(engine.import_to_project(&AGENT, mk(None)).unwrap());
    assert_eq!(parked["state"], "awaiting_approval");
    let again = wire(engine.import_to_project(&AGENT, mk(Some(pid))).unwrap());
    assert_eq!(
        again["state"], "awaiting_approval",
        "nothing recorded before approval"
    );
    let job_id = parked["job_id"].as_str().unwrap();
    engine.approve_job(job_id);
    let deadline = Instant::now() + SETTLE;
    let reqs = loop {
        let reqs = engine.poll_import_queue(pid).unwrap();
        if !reqs.is_empty() {
            break reqs;
        }
        assert!(Instant::now() < deadline, "never queued");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(reqs.len(), 1);
    assert!(
        engine.poll_import_queue(pid).unwrap().is_empty(),
        "a re-poll inside the lease"
    );
    let ack = |asset_id, dest: &str| AckAsset {
        asset_id,
        dest_path: dest.into(),
        unity_guid: Some("8e1c".into()),
    };
    assert_eq!(
        engine
            .ack_import(&reqs[0].request_id, vec![ack(999_999, "Assets/Bogus")])
            .unwrap_err()
            .code,
        "not_found"
    );
    for hostile in ["\\Users\\x\\keep.txt", "C:keep.txt", "../keep.txt"] {
        assert_eq!(
            engine
                .ack_import(&reqs[0].request_id, vec![ack(asset, hostile)])
                .unwrap_err()
                .code,
            "invalid",
            "{hostile:?}"
        );
    }
    engine
        .ack_import(
            &reqs[0].request_id,
            vec![ack(asset, "Assets/Wildlife/a.png")],
        )
        .unwrap();
    assert_eq!(settle(&engine, job_id)["state"], "done");
    let replay = engine.import_to_project(&AGENT, mk(Some(pid))).unwrap();
    assert!(
        matches!(&replay, ImportAnswer::Skipped(s) if s.job_id.is_none()),
        "the dup-guard answers the typed 'nothing to do': {replay:?}"
    );
    let replay = wire(replay);
    assert_eq!(replay["job_id"], Value::Null);
    assert_eq!(replay["imported_existing"], json!([asset]));
    assert!(replay.get("state").is_none(), "no job fields on a skip");
}

/// An import that has been answered **is queued**. The enqueue used to happen on a worker thread
/// started after the answer, so a plugin poll that followed the `202` at once found an empty
/// queue — which is how `an_import_run_is_listed_and_undone` failed one run in many, on a loaded
/// machine. Asked many times here, because the old code lost this race only sometimes.
#[test]
fn an_import_that_was_answered_is_in_the_queue_when_the_plugin_polls() {
    const UI: Caller = Caller::Ui;
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, src, _) = two_libraries(dir.path(), 1, 0);
    let asset = ids(&engine.list_assets(&AGENT, walk_args(src)).unwrap())[0];
    let pid = engine
        .register_project(
            &AGENT,
            RegisterProjectArgs {
                project_path: "C:/dev/Game".into(),
                unity_version: None,
                pipeline: None,
                dest_subfolder: None,
                color: None,
            },
        )
        .unwrap()
        .project_id;
    // The plugin is polling (Level 2, ADR-0036): every import below is queued for it.
    assert!(engine.poll_import_queue(pid).unwrap().is_empty());
    let request = || ImportRequest {
        asset_ids: vec![asset],
        project_id: Some(pid),
        dest_subfolder: None,
        with_dependencies: true,
        existing: Default::default(),
    };
    for round in 0..200 {
        // The person's own import: no approval, so it is queued by the time it is answered.
        let started = wire(engine.import_to_project(&UI, request()).unwrap());
        assert_eq!(started["state"], "running", "round {round}: {started}");
        assert_eq!(
            engine.poll_import_queue(pid).unwrap().len(),
            1,
            "round {round}: the person's import was answered before it was queued"
        );
        // An agent's, once approved.
        let parked = wire(engine.import_to_project(&AGENT, request()).unwrap());
        engine.approve_job(parked["job_id"].as_str().unwrap());
        assert_eq!(
            engine.poll_import_queue(pid).unwrap().len(),
            1,
            "round {round}: an approved import was not queued when approve_job returned"
        );
    }
}

/// Carry-over from Task 2.5: an agent's `identify_asset` is **one** job — the writer's pass
/// reports through it — and it ends with the pass's real count.
#[test]
fn an_agents_identify_is_one_job_with_the_real_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, src, _) = two_libraries(dir.path(), 2, 0);
    let assets = ids(&engine.list_assets(&AGENT, walk_args(src)).unwrap());
    let started = engine
        .identify_asset(&AGENT, IdentifyArgs { asset_ids: assets })
        .unwrap();
    let done = settle(&engine, &started.job_id);
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["kind"], "identify");
    assert!(done["result"]["changed"].is_u64(), "{done}");
    let kinds: Vec<String> = engine
        .jobs()
        .list()
        .iter()
        .map(|j| j.kind.clone())
        .collect();
    assert_eq!(kinds, vec!["identify"], "a second record for the same work");
}

/// Carry-over from Task 2.5: an agent's `unpack_package` is **one** job whose outcome is the
/// unpack's — here the archive is gone, so it fails and says why — not `done` the moment the
/// writer accepted it.
#[test]
fn an_agents_unpack_is_one_job_that_ends_with_the_unpacks_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _) = engine_over(dir.path(), |_| {});
    let lib = dir.path().join("lib").to_string_lossy().into_owned();
    engine
        .writer()
        .run(crate::writer::Op::PersistScan {
            batches: vec![crate::types::PersistBatch {
                root: lib.clone(),
                name: "lib".into(),
                excludes_json: None,
                records: Vec::new(),
            }],
            packs: vec![crate::writer::DiscoveredPack {
                root: lib.clone(),
                abs_path: format!("{lib}/gone.unitypackage"),
                display_name: "Gone".into(),
                entries: vec![lodestash_core::catalog::PackageEntryRecord {
                    guid: "aaaa1111bbbb2222cccc3333dddd4444".into(),
                    pathname: Some("Assets/Gone/Rock.png".into()),
                    tar_offset: Some(512),
                    size_bytes: Some(16),
                    color_space: None,
                    measure: Default::default(),
                }],
            }],
        })
        .expect("the pack is browsable");
    let before = engine.jobs().list().len();
    let package_id = engine.list_packages(&AGENT, NoInput {}).unwrap()["packages"][0]["id"]
        .as_i64()
        .unwrap();
    let started = engine
        .unpack_package(&AGENT, UnpackArgs { package_id })
        .unwrap();
    let ended = settle(&engine, &started.job_id);
    assert_eq!(ended["state"], "error", "{ended}");
    assert_eq!(ended["kind"], "unpack");
    assert!(
        ended["error"].as_str().is_some_and(|e| !e.is_empty()),
        "{ended}"
    );
    let added: Vec<String> = engine.jobs().list()[before..]
        .iter()
        .map(|j| j.kind.clone())
        .collect();
    assert_eq!(added, vec!["unpack"], "a second record for the same work");

    // A package that does not exist: the same job says so.
    let missing = engine
        .unpack_package(&AGENT, UnpackArgs { package_id: 4242 })
        .unwrap();
    let failed = settle(&engine, &missing.job_id);
    assert_eq!(failed["state"], "error");
    assert!(
        failed["error"].as_str().unwrap().contains("4242"),
        "{failed}"
    );
}

/// A committed `write_tags` request is remembered by a digest of its serialization, and a retry is
/// matched against that receipt. The serialization is frozen here — v1's type wrote these bytes,
/// and a request committed then must still be recognised (or every retry is `request_conflict`).
#[test]
fn a_tag_batch_digests_the_bytes_v1_wrote() {
    let body = json!({
        "request_id": "8f14e45f-ceea-4e6b-9c39-6a4e2f6b8d11",
        "assets": [{ "mode": "append", "producer_id": "codex@test", "expected_revision": "r1-abc",
                     "asset_id": 3, "model_id": "gpt-5-codex",
                     "tags": [{ "value": "stone", "namespace": "subject", "confidence": 0.8 }] }],
    });
    let req: TagBatchRequest = serde_json::from_value(body).unwrap();
    let text = serde_json::to_string(&req).unwrap();
    assert_eq!(
        text,
        r#"{"request_id":"8f14e45f-ceea-4e6b-9c39-6a4e2f6b8d11","vocabulary_revision":null,"assets":[{"asset_id":3,"expected_revision":"r1-abc","producer_id":"codex@test","model_id":"gpt-5-codex","mode":"append","tags":[{"namespace":"subject","value":"stone","confidence":0.8}],"description":null}]}"#
    );
    assert_eq!(
        super::tags::digest(&req).0,
        blake3::hash(text.as_bytes()).to_hex().to_string()
    );
}

/// A catalog error answers the code of its kind, with core's sentence; an internal fault's text
/// stays in the log.
#[test]
fn a_catalog_error_answers_the_code_of_its_kind() {
    use lodestash_core::error::CoreError;
    for (e, code) in [
        (
            CoreError::NotFound("no project has id 9".into()),
            "not_found",
        ),
        (
            CoreError::Invalid("dest_path is not inside".into()),
            "invalid",
        ),
        (CoreError::Conflict("the tray changed".into()), "conflict"),
        (
            CoreError::SchemaTooOld {
                found: 3,
                supported: 32,
            },
            "unavailable",
        ),
    ] {
        let said = e.to_string();
        let got = super::core_err(e);
        assert_eq!((got.code.as_str(), got.message), (code, said));
    }
    let internal = super::core_err(CoreError::Catalog("no such table: asset_file".into()));
    assert_eq!(internal.code, "job_failed");
    assert!(!internal.message.contains("asset_file"));
}

/// Every writer refusal has its documented code (ENGINE-API §4).
#[test]
fn a_writer_refusal_answers_its_documented_code() {
    use crate::writer::WriteError;
    let failed = ("write_failed", "The tag write failed.");
    for (e, code) in [
        (WriteError::Failed("no such asset".into()), "write_failed"),
        (WriteError::Conflict("moved".into()), "conflict"),
        (WriteError::Busy, "busy"),
        (WriteError::StillRunning, "busy"),
        (WriteError::Unavailable("not started".into()), "unavailable"),
        (WriteError::Internal("a panic".into()), "internal"),
    ] {
        assert_eq!(super::write_err(e, failed).code, code);
    }
    let detail = super::write_err(WriteError::Failed("no such asset".into()), failed);
    assert_eq!(detail.detail, Some(json!("no such asset")));
    let hidden = super::write_err(WriteError::Internal("secret path".into()), failed);
    assert!(!hidden.message.contains("secret"));
}

/// The wire spells a failed job `error` (ENGINE-API §3), whoever opened it.
#[test]
fn a_failed_job_is_error_on_the_wire() {
    let registry = crate::jobs::JobRegistry::default();
    let (handles, scan) = registry.open("Import Rocks".into(), "import", false);
    scan.finish(crate::jobs::Outcome::Failed(
        "the source folder is gone".into(),
    ));
    let body = handles.job.to_wire();
    assert_eq!(body["state"], "error");
    assert_eq!(body["error"], "the source folder is gone");
    assert_eq!(body["kind"], "import");
}

/// Task 9 (v2 P8): `retarget_preview` read a whole candidate archive on the request's thread — a
/// multi-GB pack held the request for as long as the read took. The read runs on a worker; the
/// request waits a bounded time and answers `busy` while it is not done, and the finished read is
/// kept, so asking again answers the count. The reader here waits for the test's word, so "not
/// done yet" is a fact, not a race.
#[test]
fn a_retarget_preview_does_not_hold_the_request_while_the_archive_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let pack_path = dir.path().join("Stones.unitypackage");
    let mut package_id = 0;
    let (engine, _) = engine_over(dir.path(), |c| {
        let src = c
            .upsert_import_source("Packs", &dir.path().to_string_lossy(), "folder")
            .unwrap();
        package_id = c
            .upsert_package(src, &pack_path.to_string_lossy(), "Stones", None, None)
            .unwrap();
        c.record_package_entries(
            package_id,
            &[("a", "Assets/A.png"), ("b", "Assets/B.png")].map(|(guid, path)| {
                lodestash_core::catalog::PackageEntryRecord {
                    guid: guid.repeat(32),
                    pathname: Some(path.into()),
                    tar_offset: None,
                    size_bytes: None,
                    color_space: None,
                    measure: Default::default(),
                }
            }),
        )
        .unwrap();
    });
    let candidate = dir.path().join("Moved.unitypackage");
    std::fs::write(&candidate, b"stands in for a large archive").unwrap();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = std::sync::Mutex::new(gate);
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = reads.clone();
    engine.set_manifest_reader(Arc::new(move |_: &Path| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        gate.lock().unwrap().recv().ok();
        Ok(vec!["a".repeat(32), "c".repeat(32)])
    }));
    engine.set_manifest_wait(Duration::ZERO);
    let args = || RetargetArgs {
        package_id,
        path: candidate.to_string_lossy().into_owned(),
    };

    let started = Instant::now();
    let busy = engine.retarget_preview(args()).expect_err("still reading");
    assert_eq!(busy.code, "busy", "{busy:?}");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the request waited for the read"
    );
    let again = engine.retarget_preview(args()).expect_err("still reading");
    assert_eq!(again.code, "busy");

    release.send(()).unwrap();
    engine.set_manifest_wait(Duration::from_secs(4));
    let count = engine.retarget_preview(args()).expect("the read finished");
    assert_eq!((count.matched, count.total), (1, 2));
    assert_eq!(
        reads.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the archive was read once, for all three requests"
    );
}

/// Task 9 (v2 P8): a scan job's cancel did not interrupt the walk — the crawl ran to the end of
/// the library and only then looked. The cancel is raised here, from the walk, as it enters the
/// second folder: no later folder is read, nothing is written, and the job ends `cancelled`.
#[test]
fn a_scan_cancelled_mid_walk_reads_no_later_folder_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, cfg) = engine_over(dir.path(), |_| {});
    let lib = dir.path().join("Rocks");
    for sub in ["a", "b", "c", "d"] {
        std::fs::create_dir_all(lib.join(sub)).unwrap();
        std::fs::write(lib.join(sub).join(format!("{sub}.png")), b"x").unwrap();
    }
    let folders = Arc::new(std::sync::Mutex::new(Vec::<std::path::PathBuf>::new()));
    let (seen, jobs) = (folders.clone(), engine.jobs().clone());
    *super::lock(&engine.agents().scan_visit) = Some(Arc::new(move |p: &Path| {
        if !p.is_dir() {
            return;
        }
        let mut seen = seen.lock().unwrap();
        seen.push(p.to_path_buf());
        // The root, the first folder — and as the walk enters the second, the person's Stop.
        if seen.len() == 3 {
            for job in jobs.list() {
                if job.kind == "scan" {
                    job.cancel();
                }
            }
        }
    }));

    let started = engine
        .add_source(&lib.to_string_lossy())
        .expect("a scan job");
    let job = engine.jobs().get(&started.job_id).expect("the job");
    let deadline = Instant::now() + Duration::from_secs(4);
    while !job.state().is_terminal() {
        assert!(Instant::now() < deadline, "the scan never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(job.state(), JobState::Cancelled);
    let seen = folders.lock().unwrap().clone();
    assert_eq!(seen.len(), 3, "the walk went on after the cancel: {seen:?}");
    let reader = Catalog::open_reader(&cfg.catalog).unwrap();
    assert!(
        reader.source_infos().unwrap().is_empty(),
        "a cancelled scan wrote a library"
    );
}
