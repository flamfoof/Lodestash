//! Unreachable files (`docs/superpowers/plans/2026-11-23-v2-unreachable-audio.md`): a missing
//! file and an unavailable library's assets are listed and say why (`AssetSummary.unreachable`),
//! and a relink's file hash is heavy work, cached by the file's stamp, that never holds other
//! requests up. Every engine lives in a temp dir with its own config; every file is written there.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, CrawlRecord};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;
const SETTLE: Duration = Duration::from_secs(5);

fn rec(rel: &str, bytes: &[u8]) -> CrawlRecord {
    CrawlRecord {
        rel_path: rel.into(),
        name: rel.rsplit('/').next().unwrap().into(),
        media_type: "image".into(),
        size_bytes: bytes.len() as i64,
        mtime: 1,
        workspace_rel: None,
        content_hash: Some(blake3::hash(bytes).to_hex().to_string()),
    }
}

/// "Lib" (on disk): `oak.png`, and `stone.png` a scan flagged missing — its bytes now in
/// `moved/`, other bytes in `edited.png`; "Gone": `far.png` in a folder that is not there.
fn engine(root: &Path) -> Engine {
    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let lib = root.join("lib");
    std::fs::create_dir_all(lib.join("moved")).unwrap();
    std::fs::write(lib.join("oak.png"), b"oak").unwrap();
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        c.record_crawl(
            src,
            None,
            &[rec("stone.png", b"stone"), rec("oak.png", b"oak")],
        )
        .unwrap();
        let present = ["oak.png".to_string()].into_iter().collect();
        c.reconcile_missing(src, &present).unwrap();
        let gone = c
            .upsert_import_source("Gone", &root.join("unplugged").to_string_lossy(), "folder")
            .unwrap();
        c.record_crawl(gone, None, &[rec("far.png", b"far")])
            .unwrap();
        c.refresh_source_health().unwrap();
    }
    std::fs::write(lib.join("moved").join("stone.png"), b"stone").unwrap();
    std::fs::write(lib.join("edited.png"), b"stone, edited").unwrap();
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    engine
}

fn page(engine: &Engine) -> Vec<AssetSummary> {
    let args: QueryAssetsArgs = serde_json::from_value(serde_json::json!({})).unwrap();
    Operations::query_assets(engine, &UI, args).unwrap().assets
}

fn named<'a>(assets: &'a [AssetSummary], name: &str) -> &'a AssetSummary {
    assets
        .iter()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"))
}

/// A missing file is drawn — browsable like any asset — and says why; so is every asset of a
/// library whose folder cannot be reached. A reachable one says nothing. Duplicates keep to the
/// files a scan found.
#[test]
fn a_missing_file_and_an_unavailable_librarys_assets_are_listed_and_say_why() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let assets = page(&engine);
    assert_eq!(assets.len(), 3, "oak, the missing stone, the far one");

    let stone = named(&assets, "stone.png");
    let u = stone
        .unreachable
        .as_ref()
        .expect("the missing file says so");
    assert_eq!((u.why.as_str(), u.library.as_str()), ("missing", "Lib"));
    assert_eq!(
        Path::new(&u.path).components().collect::<Vec<_>>(),
        dir.path()
            .join("lib")
            .join("stone.png")
            .components()
            .collect::<Vec<_>>(),
        "where the catalog has it"
    );
    assert_eq!(u.since, None);
    assert_eq!(stone.preview_url, None, "nothing to draw: the plate");

    let far = named(&assets, "far.png");
    let u = far
        .unreachable
        .as_ref()
        .expect("an unavailable library says so");
    assert_eq!(
        (u.why.as_str(), u.library.as_str()),
        ("library_unavailable", "Gone")
    );
    assert!(u.path.ends_with("far.png"), "{}", u.path);

    assert!(named(&assets, "oak.png").unreachable.is_none());
    let counts = Operations::library_counts(&engine, &UI, NoInput {}).unwrap();
    assert_eq!(counts.total, 3, "counted like any other");
    let json = serde_json::to_value(named(&assets, "oak.png")).unwrap();
    assert!(
        json.get("unreachable").is_none(),
        "absent on a reachable asset"
    );
}

/// An asset still inside its pack, never extracted, whose pack's `.unitypackage` is gone says so
/// (`archive_missing`, designs 10 §3): the archive is the path, its library is named, and no
/// picture is drawn. The same pack's extracted asset is in the workspace and stays reachable, and a
/// pack whose archive is there says nothing. The archive is looked at, never written.
#[test]
fn an_in_pack_asset_whose_archive_is_gone_says_so_and_names_the_archive() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = EngineConfig::under(&dir.path().join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let cache = dir.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let here = cache.join("Here.unitypackage");
    std::fs::write(&here, b"stands in for an archive").unwrap();
    let gone = cache.join("Gone.unitypackage");
    Catalog::open(&cfg.catalog)
        .expect("catalog")
        .seed_media_types()
        .expect("media types");
    let sql = format!(
        "INSERT INTO import_source (id, uuid, name, root_path, kind)
             VALUES (1, 'src-1', 'Asset Store', '{root}', 'folder');
         INSERT INTO package (id, uuid, source_id, package_path, name) VALUES
             (10, 'p-here', 1, '{here}', 'Here'),
             (11, 'p-gone', 1, '{gone}', 'Gone');
         INSERT INTO package_entry (id, package_id, guid, pathname, tar_offset, size_bytes) VALUES
             (100, 10, 'g1', 'Assets/Kept.png', 4096, 16),
             (101, 11, 'g2', 'Assets/Lost.png', 4096, 16),
             (102, 11, 'g3', 'Assets/Lifted.png', 8192, 16);
         INSERT INTO asset (id, uuid, source_id, media_type_id, package_id, name, created_at, updated_at) VALUES
             (1, 'a1', 1, (SELECT id FROM media_type WHERE code = 'image'), 10, 'Kept', 0, 0),
             (2, 'a2', 1, (SELECT id FROM media_type WHERE code = 'image'), 11, 'Lost', 0, 0),
             (3, 'a3', 1, (SELECT id FROM media_type WHERE code = 'image'), 11, 'Lifted', 0, 0);
         INSERT INTO asset_file (id, asset_id, rel_path, ext, size_bytes, mtime, package_entry_id, workspace_rel) VALUES
             (1, 1, 'Kept.png', 'png', 16, 0, 100, NULL),
             (2, 2, 'Lost.png', 'png', 16, 0, 101, NULL),
             (3, 3, 'Lifted.png', 'png', 16, 0, 102, 'Gone/Assets/Lifted.png');
         UPDATE asset SET primary_file_id = id;",
        root = cache.to_string_lossy().replace('\'', "''"),
        here = here.to_string_lossy().replace('\'', "''"),
        gone = gone.to_string_lossy().replace('\'', "''"),
    );
    rusqlite::Connection::open(&cfg.catalog)
        .unwrap()
        .execute_batch(&sql)
        .expect("fixture");
    Catalog::open(&cfg.catalog)
        .unwrap()
        .refresh_source_health()
        .unwrap();
    let before = std::fs::read(&here).unwrap();
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(engine.wait_settled(SETTLE), EngineStatus::Ready);

    let assets = page(&engine);
    assert_eq!(assets.len(), 3, "every one is listed");
    let lost = named(&assets, "Lost");
    let u = lost.unreachable.as_ref().expect("an archive gone says so");
    assert_eq!(
        (u.why.as_str(), u.library.as_str(), u.since),
        ("archive_missing", "Asset Store", None)
    );
    assert_eq!(
        Path::new(&u.path),
        gone.as_path(),
        "the archive is the path"
    );
    assert_eq!(
        lost.package.as_ref().map(|p| p.id),
        Some(11),
        "the pack to retarget"
    );
    assert_eq!(lost.preview_url, None, "nothing to draw: the plate");

    assert!(
        named(&assets, "Kept").unreachable.is_none(),
        "its archive is there"
    );
    assert!(
        named(&assets, "Lifted").unreachable.is_none(),
        "an extracted copy is read from the workspace"
    );
    assert_eq!(std::fs::read(&here).unwrap(), before, "only looked at");
    assert!(!gone.exists());
}

/// `relink_asset_preview`'s file hash is heavy work (ENGINE-API §8.2): past the deadline the
/// request answers `deadline_exceeded` while the hash runs on — other requests answer meanwhile —
/// with both slots taken a preview is `busy` at once, and the finished hash is kept by the file's
/// path, length and time: the retry and the relink read nothing again, a changed file is read
/// afresh.
#[test]
fn a_relinks_file_hash_is_heavy_work_kept_by_the_files_stamp() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let stone = named(&page(&engine), "stone.png").id;
    let lib = dir.path().join("lib");

    let (hold, hashed) = (
        Arc::new(AtomicBool::new(true)),
        Arc::new(AtomicUsize::new(0)),
    );
    {
        let (hold, hashed) = (hold.clone(), hashed.clone());
        engine.set_relink_hasher(Arc::new(move |path: &Path| {
            hashed.fetch_add(1, Ordering::SeqCst);
            // A file far too large to hash before the deadline: held until the test lets go.
            let until = Instant::now() + SETTLE;
            while hold.load(Ordering::SeqCst) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            lodestash_ingest::crawler::hash_file(path)
        }));
    }
    engine.set_heavy_deadline(Duration::from_millis(300));
    let judge = move |engine: &Engine, path: &Path| {
        Operations::relink_asset_preview(
            engine,
            &UI,
            AssetRelinkArgs {
                asset_id: stone,
                path: path.to_string_lossy().into_owned(),
            },
        )
    };

    let asked = Instant::now();
    let slow = {
        let (engine, path) = (engine.clone(), lib.join("moved"));
        std::thread::spawn(move || judge(&engine, &path))
    };
    let deadline = Instant::now() + SETTLE;
    while engine.heavy_in_flight() < 1 {
        assert!(Instant::now() < deadline, "the hash never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    // While it hashes, the Library and Settings still answer at once.
    let other = Instant::now();
    assert_eq!(page(&engine).len(), 3);
    Operations::list_sources(&engine, &UI, NoInput {}).unwrap();
    assert!(
        other.elapsed() < Duration::from_secs(2),
        "a hash held other requests up for {:?}",
        other.elapsed()
    );
    assert_eq!(slow.join().unwrap().unwrap_err().code, "deadline_exceeded");
    assert!(
        asked.elapsed() < Duration::from_secs(3),
        "the request waited {:?}",
        asked.elapsed()
    );

    // Both slots taken (the hash running on, and one more): a preview is `busy` straight away.
    let second = {
        let (engine, hold) = (engine.clone(), hold.clone());
        std::thread::spawn(move || {
            engine.heavy(move || {
                while hold.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Ok(())
            })
        })
    };
    let deadline = Instant::now() + SETTLE;
    while engine.heavy_in_flight() < 2 {
        assert!(Instant::now() < deadline, "the second slot was never taken");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        judge(&engine, &lib.join("moved")).unwrap_err().code,
        codes::BUSY
    );
    hold.store(false, Ordering::SeqCst);
    let _ = second.join().unwrap();
    let deadline = Instant::now() + SETTLE;
    while engine.heavy_in_flight() > 0 {
        assert!(Instant::now() < deadline, "the hash never finished");
        std::thread::sleep(Duration::from_millis(5));
    }

    // The retry: the verdict at once, from the hash that ran on.
    let v = judge(&engine, &lib.join("moved")).unwrap();
    assert_eq!((v.verdict.as_str(), v.ok), ("same", true), "{v:?}");
    assert_eq!(hashed.load(Ordering::SeqCst), 1, "hashed once");
    // Another file is read; asked again, it is not; rewritten, it is read afresh.
    let edited = lib.join("edited.png");
    assert_eq!(judge(&engine, &edited).unwrap().verdict, "different");
    assert_eq!(judge(&engine, &edited).unwrap().verdict, "different");
    assert_eq!(hashed.load(Ordering::SeqCst), 2, "the edited file, once");
    std::fs::write(&edited, b"stone, edited twice over").unwrap();
    assert_eq!(judge(&engine, &edited).unwrap().verdict, "different");
    assert_eq!(
        hashed.load(Ordering::SeqCst),
        3,
        "a rewritten file is read again"
    );
    // The write judges again — on the kept hash.
    Operations::relink_asset(
        &engine,
        &UI,
        AssetRelinkArgs {
            asset_id: stone,
            path: lib.join("moved").to_string_lossy().into_owned(),
        },
    )
    .unwrap();
    assert_eq!(hashed.load(Ordering::SeqCst), 3, "the relink read nothing");
    assert!(
        named(&page(&engine), "stone.png").unreachable.is_none(),
        "relinked: reachable again"
    );
    // An unavailable library's asset is refused before any file is read.
    let far = Operations::relink_asset_preview(
        &engine,
        &UI,
        AssetRelinkArgs {
            asset_id: named(&page(&engine), "far.png").id,
            path: edited.to_string_lossy().into_owned(),
        },
    )
    .unwrap();
    assert_eq!(far.verdict, "library_unavailable");
    assert_eq!(hashed.load(Ordering::SeqCst), 3);
}
