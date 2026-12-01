//! The integrity check on open and the person's restore, through the engine (DATA-MODEL §13,
//! ADR-0041). Every catalog here is a temp dir's; no model is loaded.

use std::path::Path;
use std::time::{Duration, SystemTime};

use lodestash_core::catalog::Catalog;
use lodestash_protocol::dto::{NoInput, RestoreBackupArgs};
use lodestash_protocol::{codes, Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

fn quiet(root: &Path) -> EngineConfig {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    cfg
}

/// Start an engine on `cfg` and wait for it to settle. The writer of an engine dropped just
/// before lets go of the catalog's lock as its thread ends, so a `catalog_locked` is tried again
/// (for at most two seconds).
fn start(cfg: &EngineConfig) -> Engine {
    for _ in 0..40 {
        let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
        match engine.wait_settled(crate::START_UP_BOUND) {
            EngineStatus::Failed { code, .. } if code == "catalog_locked" => {
                drop(engine);
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => return engine,
        }
    }
    panic!("the catalog's lock was never released");
}

/// Drop `engine` and wait until its writer has let go of the catalog — its connection closed
/// (and the log checkpointed) — so a test may touch the file's bytes. At most three seconds.
fn stop(engine: Engine, cfg: &EngineConfig) {
    drop(engine);
    let until = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(cfg.lock_path())
            .expect("lock file");
        if lock.try_lock().is_ok() {
            return;
        }
        assert!(std::time::Instant::now() < until, "the writer never let go");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A catalog the engine made, with one library in it, and a daily backup of it beside it.
fn catalog_with_backup(cfg: &EngineConfig) -> String {
    stop(start(cfg), cfg);
    let c = Catalog::open(&cfg.catalog).expect("open");
    c.upsert_import_source("Lib", "C:/lib", "folder")
        .expect("a row the backup holds");
    let backup = c
        .take_daily_backup(SystemTime::now())
        .expect("backup")
        .expect("taken");
    backup.file_name().unwrap().to_string_lossy().into_owned()
}

/// Scribble over every third page after the first two — the header stays, the b-trees do not.
fn corrupt(path: &Path) {
    let mut bytes = std::fs::read(path).expect("read");
    let page = 4096;
    assert!(bytes.len() > page * 8, "too small to corrupt meaningfully");
    let mut p = 2;
    while (p + 1) * page <= bytes.len() {
        bytes[p * page..(p + 1) * page].fill(0xA5);
        p += 3;
    }
    std::fs::write(path, bytes).expect("write");
}

fn names_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_corrupted_catalog_starts_with_catalog_damaged_and_offers_the_newest_good_backup() {
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = quiet(dir.path());
    let backup = catalog_with_backup(&cfg);
    corrupt(&cfg.catalog);
    let damaged = std::fs::read(&cfg.catalog).expect("damaged bytes");

    let engine = start(&cfg);
    match engine.status() {
        EngineStatus::Failed { code, message } => {
            assert_eq!(code, "catalog_damaged");
            assert!(message.contains(&backup), "{message}");
        }
        other => panic!("a corrupted catalog opened: {other:?}"),
    }
    let report = engine
        .report()
        .catalog_damaged
        .expect("the damage is reported");
    assert!(!report.problems.is_empty());
    let offer = report.backup.expect("a backup is offered");
    assert_eq!(
        (offer.file.as_str(), offer.kind),
        (backup.as_str(), "daily")
    );
    // The typed status a client reads carries the same.
    let status = engine.get_status(&Caller::Ui, NoInput {}).expect("status");
    assert_eq!(status.code.as_deref(), Some("catalog_damaged"));
    assert_eq!(
        status
            .catalog_damaged
            .and_then(|d| d.backup)
            .map(|b| b.file),
        Some(backup)
    );
    // Nothing reads or writes the damaged file meanwhile.
    let read = engine
        .library_counts(&Caller::Ui, NoInput {})
        .expect_err("a read");
    assert_eq!(read.code, codes::UNAVAILABLE);
    assert!(engine
        .writer()
        .run(crate::writer::Op::RefreshSourceHealth)
        .is_err());
    stop(engine, &cfg);
    assert_eq!(
        std::fs::read(&cfg.catalog).expect("still there"),
        damaged,
        "the engine wrote to a damaged catalog"
    );
}

#[test]
fn a_restore_moves_the_damaged_file_aside_brings_the_backup_in_and_opens_it() {
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = quiet(dir.path());
    let backup = catalog_with_backup(&cfg);
    corrupt(&cfg.catalog);
    let damaged = std::fs::read(&cfg.catalog).expect("damaged bytes");
    let engine = start(&cfg);

    // A name that is not one of this catalog's backups moves nothing.
    let refused = engine
        .restore_catalog_backup(
            &Caller::Ui,
            RestoreBackupArgs {
                file: "../elsewhere.db".into(),
            },
        )
        .expect_err("not a backup");
    assert_eq!(refused.code, "restore_failed");
    assert_eq!(std::fs::read(&cfg.catalog).expect("catalog"), damaged);

    let status = engine
        .restore_catalog_backup(
            &Caller::Ui,
            RestoreBackupArgs {
                file: backup.clone(),
            },
        )
        .expect("restore");
    assert_eq!(status.state, "ready", "{status:?}");
    assert_eq!(status.catalog_damaged, None);
    assert_eq!(engine.status(), EngineStatus::Ready);
    // The backup's library is the library now.
    let counts = engine
        .library_counts(&Caller::Ui, NoInput {})
        .expect("reads again");
    assert_eq!(counts.libraries.len(), 1);
    // The damaged file was kept, byte for byte, and the backup is still there.
    let aside: Vec<String> = names_in(dir.path())
        .into_iter()
        .filter(|n| {
            n.starts_with("catalog.db.damaged-") && !n.ends_with("-wal") && !n.ends_with("-shm")
        })
        .collect();
    assert_eq!(aside.len(), 1, "{:?}", names_in(dir.path()));
    assert_eq!(
        std::fs::read(dir.path().join(&aside[0])).expect("aside"),
        damaged
    );
    assert!(dir.path().join(&backup).is_file());
}

#[test]
fn nothing_happens_to_a_healthy_catalog() {
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = quiet(dir.path());
    let backup = catalog_with_backup(&cfg);
    let before = names_in(dir.path());

    let engine = start(&cfg);
    assert_eq!(engine.status(), EngineStatus::Ready);
    assert_eq!(engine.report().catalog_damaged, None);
    // A restore asked of a healthy catalog is refused, and moves nothing.
    let refused = engine
        .restore_catalog_backup(&Caller::Ui, RestoreBackupArgs { file: backup })
        .expect_err("a healthy catalog is not restored over");
    assert_eq!(refused.code, "restore_failed");
    assert_eq!(engine.status(), EngineStatus::Ready);
    let counts = engine
        .library_counts(&Caller::Ui, NoInput {})
        .expect("reads");
    assert_eq!(counts.libraries.len(), 1);
    let mut after = names_in(dir.path());
    // The WAL's companions come and go with the connections; nothing else may appear.
    after.retain(|n| !n.ends_with("-wal") && !n.ends_with("-shm"));
    let mut before = before;
    before.retain(|n| !n.ends_with("-wal") && !n.ends_with("-shm"));
    after.sort();
    before.sort();
    assert_eq!(after, before);
}

#[test]
fn a_damaged_catalog_with_no_good_backup_says_so_and_offers_none() {
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = quiet(dir.path());
    stop(start(&cfg), &cfg);
    corrupt(&cfg.catalog);
    let engine = start(&cfg);
    assert!(matches!(
        engine.status(),
        EngineStatus::Failed { ref code, .. } if code == "catalog_damaged"
    ));
    assert_eq!(
        engine.report().catalog_damaged.expect("damage").backup,
        None
    );
}
