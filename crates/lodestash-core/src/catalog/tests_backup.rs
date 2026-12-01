//! Routine backups, the integrity check and the restore (DATA-MODEL §13 "Routine backups and the
//! integrity check", ADR-0041). Everything in temp dirs.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::backup::{
    check_integrity, daily_backup_due, list_backups, newest_good_backup, restore_backup, utc_stamp,
    BackupKind, Integrity, KEEP_DAILY,
};
use super::*;

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(86_400);

/// 2026-12-01 09:30:00 UTC.
fn t0() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_796_117_400)
}

/// A real catalog with a few hundred pages of rows in it, closed.
fn catalog_with_rows(path: &Path, rows: usize) {
    let c = Catalog::open(path).expect("open");
    c.upsert_import_source("Lib", "C:/lib", "folder")
        .expect("a source");
    c.conn
        .execute_batch("CREATE TABLE IF NOT EXISTS filler(id INTEGER PRIMARY KEY, body BLOB)")
        .expect("filler");
    let mut stmt = c
        .conn
        .prepare("INSERT INTO filler(body) VALUES (randomblob(900))")
        .expect("prep");
    for _ in 0..rows {
        stmt.execute([]).expect("row");
    }
}

fn filler_rows(path: &Path) -> i64 {
    Connection::open(path)
        .expect("raw")
        .query_row("SELECT COUNT(*) FROM filler", [], |r| r.get(0))
        .expect("count")
}

/// Scribble over every third page after the first two — the header stays, the b-trees do not.
fn corrupt(path: &Path) {
    let mut bytes = std::fs::read(path).expect("read");
    let page = 4096;
    assert!(bytes.len() > page * 8, "too small to corrupt meaningfully");
    let mut p = 2;
    while (p + 1) * page <= bytes.len() {
        for b in &mut bytes[p * page..(p + 1) * page] {
            *b = 0xA5;
        }
        p += 3;
    }
    std::fs::write(path, bytes).expect("write");
}

fn dailies(db: &Path) -> Vec<String> {
    list_backups(db)
        .into_iter()
        .filter(|b| b.kind == BackupKind::Daily)
        .map(|b| b.file_name())
        .collect()
}

#[test]
fn a_stamp_names_the_time_it_was_taken_and_reads_back() {
    assert_eq!(utc_stamp(t0()), "20261201-093000");
    assert_eq!(utc_stamp(UNIX_EPOCH), "19700101-000000");
    // 2028-02-29 23:59:59 — a leap day, the last second of it.
    let leap = UNIX_EPOCH + Duration::from_secs(1_835_481_599);
    assert_eq!(utc_stamp(leap), "20280229-235959");
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 1);
    let c = Catalog::open(&db).expect("open");
    c.take_daily_backup(leap).expect("backup");
    assert_eq!(list_backups(&db)[0].taken_at, leap, "the name is the time");
}

#[test]
fn a_daily_backup_is_taken_at_most_once_a_day() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 10);
    let c = Catalog::open(&db).expect("open");
    assert!(daily_backup_due(&db, t0()), "none yet: due");
    let first = c.take_daily_backup(t0()).expect("backup").expect("taken");
    assert_eq!(
        first.file_name().unwrap().to_string_lossy(),
        "catalog.db.daily-20261201-093000.bak"
    );
    assert_eq!(filler_rows(&first), 10, "a whole copy");
    assert_eq!(c.take_daily_backup(t0() + HOUR).expect("again"), None);
    assert_eq!(
        c.take_daily_backup(t0() + DAY - Duration::from_secs(1))
            .expect("again"),
        None,
        "a second short of a day is not a day"
    );
    assert_eq!(dailies(&db).len(), 1);
    assert!(c.take_daily_backup(t0() + DAY).expect("a day on").is_some());
    assert_eq!(dailies(&db).len(), 2);
    // A clock set back does not hold the copy off: the future-dated one does not count.
    assert!(daily_backup_due(&db, t0() - 3 * DAY));
}

#[test]
fn the_newest_three_daily_backups_are_kept() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 3);
    let c = Catalog::open(&db).expect("open");
    for day in 0..6u32 {
        c.take_daily_backup(t0() + DAY * day)
            .expect("backup")
            .expect("due every day");
    }
    assert_eq!(KEEP_DAILY, 3);
    assert_eq!(
        dailies(&db),
        vec![
            "catalog.db.daily-20261206-093000.bak",
            "catalog.db.daily-20261205-093000.bak",
            "catalog.db.daily-20261204-093000.bak",
        ]
    );
}

#[test]
fn the_v31_backup_and_the_migration_backups_are_never_pruned_by_the_daily_rotation() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 3);
    for v in ["v30", "v31", "v42"] {
        std::fs::copy(&db, dir.path().join(format!("catalog.db.{v}.bak"))).expect("migration bak");
    }
    // Another catalog's dailies in the same folder are not this one's to prune.
    std::fs::write(
        dir.path().join("other.db.daily-20200101-000000.bak"),
        b"not ours",
    )
    .expect("other");
    let c = Catalog::open(&db).expect("open");
    for day in 0..5u32 {
        c.take_daily_backup(t0() + DAY * day).expect("backup");
    }
    for v in ["v30", "v31", "v42"] {
        assert!(
            dir.path().join(format!("catalog.db.{v}.bak")).is_file(),
            "{v} was pruned"
        );
    }
    assert!(dir
        .path()
        .join("other.db.daily-20200101-000000.bak")
        .is_file());
    assert_eq!(dailies(&db).len(), 3);
}

#[test]
fn a_healthy_catalog_passes_and_a_corrupted_copy_does_not() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 400);
    assert_eq!(check_integrity(&db).expect("check"), Integrity::Ok);
    let copy = dir.path().join("copy.db");
    std::fs::copy(&db, &copy).expect("copy");
    corrupt(&copy);
    match check_integrity(&copy).expect("check") {
        Integrity::Damaged(why) => assert!(!why.is_empty()),
        Integrity::Ok => panic!("a corrupted copy passed quick_check"),
    }
    // Not a database at all is damage too.
    std::fs::write(&copy, vec![0x42u8; 64 * 1024]).expect("garbage");
    assert!(matches!(
        check_integrity(&copy).expect("check"),
        Integrity::Damaged(_)
    ));
    // A file that is not there has nothing to check: the open creates it.
    assert_eq!(
        check_integrity(&dir.path().join("absent.db")).expect("check"),
        Integrity::Ok
    );
    // The healthy original was only read.
    assert_eq!(check_integrity(&db).expect("check"), Integrity::Ok);
}

#[test]
fn the_offer_is_the_newest_backup_that_passes_the_check() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 400);
    let c = Catalog::open(&db).expect("open");
    let older = c.take_daily_backup(t0()).expect("backup").expect("taken");
    let newer = c
        .take_daily_backup(t0() + DAY)
        .expect("backup")
        .expect("taken");
    drop(c);
    let offered = || newest_good_backup(&db).map(|b| b.file_name());
    let name = |p: &Path| Some(p.file_name().unwrap().to_string_lossy().into_owned());
    assert_eq!(offered(), name(&newer));
    corrupt(&newer);
    assert_eq!(offered(), name(&older), "a damaged backup is never offered");
}

#[test]
fn a_restore_moves_the_damaged_catalog_aside_and_brings_the_backup_in() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 400);
    let backup = {
        let c = Catalog::open(&db).expect("open");
        let b = c.take_daily_backup(t0()).expect("backup").expect("taken");
        c.conn
            .execute("INSERT INTO filler(body) VALUES (x'00')", [])
            .expect("a row after the backup");
        b
    };
    corrupt(&db);
    let damaged_bytes = std::fs::read(&db).expect("damaged");
    // A stray `-wal` of the damaged file travels with it.
    let wal = dir.path().join("catalog.db-wal");
    std::fs::write(&wal, b"wal bytes").expect("wal");

    let name = backup.file_name().unwrap().to_string_lossy().into_owned();
    let restored = restore_backup(&db, &name, t0() + HOUR).expect("restore");

    assert_eq!(check_integrity(&db).expect("check"), Integrity::Ok);
    assert_eq!(
        filler_rows(&db),
        400,
        "the backup's rows, not the later one"
    );
    assert_eq!(
        restored.damaged_aside,
        dir.path().join("catalog.db.damaged-20261201-103000")
    );
    assert_eq!(
        std::fs::read(&restored.damaged_aside).expect("aside"),
        damaged_bytes,
        "the damaged file is kept, byte for byte"
    );
    assert_eq!(
        std::fs::read(dir.path().join("catalog.db.damaged-20261201-103000-wal")).expect("wal"),
        b"wal bytes"
    );
    assert!(
        !wal.exists(),
        "the damaged file's log is not left to replay over the backup"
    );
    assert!(backup.is_file(), "the backup stays where it was");
    // And the restored file opens as a catalog.
    Catalog::open(&db).expect("the restored catalog opens");
}

#[test]
fn a_restore_refuses_what_is_not_a_good_backup_and_moves_nothing() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    catalog_with_rows(&db, 400);
    let backup = Catalog::open(&db)
        .expect("open")
        .take_daily_backup(t0())
        .expect("backup")
        .expect("taken");
    let before = std::fs::read(&db).expect("catalog");
    for name in [
        "../catalog.db",
        "catalog.db",
        "elsewhere.db.daily-20261201-093000.bak",
        "",
    ] {
        let e = restore_backup(&db, name, t0()).expect_err(name);
        assert!(matches!(e, CoreError::NotFound(_)), "{name}: {e}");
    }
    corrupt(&backup);
    let name = backup.file_name().unwrap().to_string_lossy().into_owned();
    let e = restore_backup(&db, &name, t0()).expect_err("a damaged backup");
    assert!(matches!(e, CoreError::Invalid(_)), "{e}");
    assert_eq!(
        std::fs::read(&db).expect("catalog"),
        before,
        "nothing moved"
    );
    let names: Vec<String> = std::fs::read_dir(dir.path())
        .expect("dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names
            .iter()
            .any(|n| n.contains("damaged") || n.contains("restoring")),
        "{names:?}"
    );
}
