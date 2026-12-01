//! The catalog file's lifecycle (v2 spec §4.2, plan Task 1.2): created when missing, backed up
//! before a migration touches it, migrated once however many connections race to do it, and
//! refused — untouched — when a newer build wrote it.

use super::*;

/// The version `n` migrations before the last — a version a catalog can actually stop at (the
/// numbers need not be consecutive).
fn back(n: usize) -> u32 {
    MIGRATIONS[MIGRATIONS.len() - 1 - n].0
}

/// A file catalog stopped at `version`, closed — what an older build leaves on disk.
fn file_catalog_at(path: &Path, version: u32) {
    let conn = Connection::open(path).expect("open");
    configure_connection(&conn).expect("pragmas");
    let mut c = Catalog {
        conn,
        db_path: Some(path.to_path_buf()),
        appraise_focus: AppraiseFocus::default(),
    };
    c.apply_migrations_up_to(version)
        .unwrap_or_else(|e| panic!("migrations to v{version}: {e}"));
    c.upsert_import_source("Lib", "C:/lib", "folder")
        .expect("a row worth keeping");
}

fn user_version(path: &Path) -> u32 {
    Connection::open(path)
        .expect("raw")
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .expect("user_version")
}

/// The `<catalog>.v<N>.bak` files beside `db`, by version, oldest first.
fn backups(db: &Path) -> Vec<u32> {
    let prefix = format!("{}.v", db.file_name().unwrap().to_string_lossy());
    let mut found: Vec<u32> = std::fs::read_dir(db.parent().unwrap())
        .expect("dir")
        .filter_map(|e| {
            let name = e.ok()?.file_name().to_string_lossy().into_owned();
            name.strip_prefix(&prefix)?
                .strip_suffix(".bak")?
                .parse()
                .ok()
        })
        .collect();
    found.sort_unstable();
    found
}

fn remove_catalog(db: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let p = PathBuf::from(format!("{}{suffix}", db.display()));
        if p.exists() {
            std::fs::remove_file(&p).expect("remove");
        }
    }
}

#[test]
fn a_missing_catalog_is_created_at_the_current_schema_without_a_backup() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    let c = Catalog::open(&db).expect("create");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    drop(c);
    assert!(db.exists(), "the file was created");
    assert_eq!(user_version(&db), SCHEMA_VERSION);
    assert!(backups(&db).is_empty(), "nothing to back up in a new file");
}

/// The schema as `sqlite_master` holds it: every object, with the SQL that made it.
fn schema_of(path: &Path) -> Vec<(String, String, Option<String>)> {
    let raw = Connection::open(path).expect("raw");
    let mut stmt = raw
        .prepare("SELECT type, name, sql FROM sqlite_master ORDER BY type, name")
        .expect("prep");
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .expect("schema")
        .map(|r| r.expect("row"))
        .collect();
    rows
}

/// A new catalog is built in one commit (V2-Q1): the write-ahead log holds each page of the new
/// file once — 43 commits wrote the schema's pages again on every step, about twice the pages —
/// and the schema is exactly the one an older catalog reaches step by step. Creating the file is
/// the one piece of work between a new engine's start and `Ready`.
#[test]
fn a_new_catalog_is_built_in_one_commit_and_matches_one_migrated_step_by_step() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    let c = Catalog::open(&db).expect("create");
    let pages: u64 = c
        .conn
        .pragma_query_value(None, "page_count", |r| r.get(0))
        .expect("page count");
    let page_size: u64 = c
        .conn
        .pragma_query_value(None, "page_size", |r| r.get(0))
        .expect("page size");
    // The log as the open left it, before closing checkpoints it away: a 32-byte header, then
    // frames of a 24-byte header and one page each.
    let wal = std::fs::metadata(format!("{}-wal", db.display()))
        .expect("the catalog is in WAL mode")
        .len();
    let frames = wal.saturating_sub(32) / (page_size + 24);
    assert!(
        frames <= pages,
        "{frames} pages written to the log for a {pages}-page catalog: more than one commit"
    );
    drop(c);

    let stepped = dir.path().join("stepped.db");
    file_catalog_at(&stepped, MIGRATIONS[0].0);
    Catalog::open(&stepped).expect("migrate step by step");
    assert_eq!(user_version(&stepped), SCHEMA_VERSION);
    assert_eq!(schema_of(&db), schema_of(&stepped));
}

/// A backup is taken when, and only when, a migration is about to change an existing catalog —
/// and it is the catalog as it was: the old version, with its rows.
#[test]
fn an_existing_catalog_is_backed_up_before_it_is_migrated_and_only_then() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    file_catalog_at(&db, back(1));

    let c = Catalog::open(&db).expect("migrate");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(c.source_infos().expect("sources").len(), 1, "rows kept");
    drop(c);
    assert_eq!(backups(&db), vec![back(1)]);
    let bak = PathBuf::from(format!("{}.v{}.bak", db.display(), back(1)));
    assert_eq!(user_version(&bak), back(1), "the backup is the old file");
    let rows: i64 = Connection::open(&bak)
        .expect("backup opens")
        .query_row("SELECT COUNT(*) FROM import_source", [], |r| r.get(0))
        .expect("rows");
    assert_eq!(rows, 1, "the backup holds the old rows");

    // Opening a current catalog migrates nothing, so it backs up nothing.
    drop(Catalog::open(&db).expect("reopen"));
    assert_eq!(backups(&db), vec![back(1)], "no second backup");
}

fn backup_path(db: &Path, version: u32) -> PathBuf {
    PathBuf::from(format!("{}.v{version}.bak", db.display()))
}

/// Stamp a backup as written `age_secs` ago (negative: ahead of the clock), so "newest" is stated
/// rather than raced.
fn set_age(path: &Path, age_secs: i64) {
    let span = std::time::Duration::from_secs(age_secs.unsigned_abs());
    let now = std::time::SystemTime::now();
    let when = if age_secs >= 0 {
        now - span
    } else {
        now + span
    };
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open backup")
        .set_modified(when)
        .expect("set mtime");
}

/// "Newest" is by when a backup was written, not by its schema number: the versions arrive out of
/// order here (a catalog restored from an older copy migrates again), and the two written last
/// are the two kept. Keeping the two highest versions kept `v(N-1)` — the oldest file of the
/// three — and dropped the one before last.
#[test]
fn the_newest_two_backups_are_kept() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    let order = [back(1), back(3), back(2)];
    for (i, from) in order.into_iter().enumerate() {
        remove_catalog(&db);
        file_catalog_at(&db, from);
        drop(Catalog::open(&db).expect("migrate"));
        // Written in this order, a minute apart.
        set_age(&backup_path(&db, from), 600 - 60 * i as i64);
    }
    assert_eq!(
        backups(&db),
        vec![back(3), back(2)],
        "the two most recently written are kept, whatever their versions"
    );
}

/// The backup a migration has just taken is the one copy of the catalog as it was — it is never
/// the one pruned (review finding 4). With two higher-versioned backups already beside it, keeping
/// "the two highest versions" deleted the file it had written a moment before.
#[test]
fn the_backup_just_written_is_never_pruned() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    let (older, newer, restored) = (back(2), back(1), back(3));
    for (version, age) in [(older, 7200), (newer, 3600)] {
        std::fs::write(backup_path(&db, version), b"an earlier backup").expect("backup");
        set_age(&backup_path(&db, version), age);
    }
    // The user put an older copy of the catalog back; opening it migrates it again.
    file_catalog_at(&db, restored);
    drop(Catalog::open(&db).expect("migrate"));

    assert_eq!(
        backups(&db),
        vec![restored, newer],
        "the new backup and the newest earlier one are kept"
    );
    assert_eq!(
        user_version(&backup_path(&db, restored)),
        restored,
        "and it is the catalog as it was"
    );
}

/// Every row of every table in the catalog at `path`, as text, table by table — what "the same
/// rows" is compared on.
fn all_rows(path: &Path) -> Vec<(String, Vec<String>)> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .expect("open read-only");
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
             ORDER BY name",
        )
        .expect("tables");
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .expect("tables")
        .collect::<rusqlite::Result<_>>()
        .expect("tables");
    tables
        .into_iter()
        .map(|table| {
            let mut stmt = conn
                .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid"))
                .or_else(|_| conn.prepare(&format!("SELECT * FROM \"{table}\"")))
                .expect("select");
            let width = stmt.column_count();
            let mut rows: Vec<String> = stmt
                .query_map([], |r| {
                    (0..width)
                        .map(|i| {
                            r.get::<_, rusqlite::types::Value>(i)
                                .map(|v| format!("{v:?}"))
                        })
                        .collect::<rusqlite::Result<Vec<_>>>()
                        .map(|cells| cells.join("|"))
                })
                .expect("rows")
                .collect::<rusqlite::Result<_>>()
                .expect("rows");
            rows.sort();
            (table, rows)
        })
        .collect()
}

/// What an upgrade interrupted after reaching `to` leaves behind: the backup of `from` taken, the
/// steps up to `to` applied, the rest not.
fn interrupted_upgrade(db: &Path, to: u32) {
    let conn = Connection::open(db).expect("open");
    configure_connection(&conn).expect("pragmas");
    let mut c = Catalog {
        conn,
        db_path: Some(db.to_path_buf()),
        appraise_focus: AppraiseFocus::default(),
    };
    let from = c.schema_version().expect("version");
    c.backup_before_migration(db, from)
        .expect("backup")
        .expect("a backup was taken");
    c.apply_migrations_up_to(to)
        .unwrap_or_else(|e| panic!("migrations to v{to}: {e}"));
}

/// The backup taken before a v1-era catalog's first v2 step is the only way back to v1 (which
/// opens a newer catalog for writing without complaint), so the rotation never reaches it: a v31
/// catalog whose upgrade is interrupted twice and then completed — four backups in all — still
/// has its `.v31.bak`, unchanged since it was written and holding exactly the v31 rows. The
/// rotation still keeps only the two newest v2-era backups.
#[test]
fn the_v1_era_backup_survives_every_later_rotation() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    file_catalog_at(&db, LAST_V1_SCHEMA);
    {
        let mut c = Catalog {
            conn: Connection::open(&db).expect("open"),
            db_path: Some(db.clone()),
            appraise_focus: AppraiseFocus::default(),
        };
        configure_connection(&c.conn).expect("pragmas");
        c.seed_media_types().expect("seed");
        let src = c.source_infos().expect("sources")[0].id;
        c.record_crawl(
            src,
            None,
            &[CrawlRecord {
                rel_path: "a.png".into(),
                name: "a.png".into(),
                media_type: "image".into(),
                size_bytes: 1,
                mtime: 1,
                workspace_rel: None,
                content_hash: Some("h-a".into()),
            }],
        )
        .expect("crawl");
    }
    let v1_rows = all_rows(&db);
    assert!(
        v1_rows
            .iter()
            .any(|(t, rows)| t == "asset" && rows.len() == 1),
        "the fixture holds an asset"
    );

    let v1_backup = backup_path(&db, LAST_V1_SCHEMA);
    // Upgrade 1, interrupted after M33; upgrade 2, interrupted after M36; then a complete one.
    interrupted_upgrade(&db, 33);
    let written = std::fs::read(&v1_backup).expect("the v31 backup was taken");
    set_age(&v1_backup, 3 * 3600);
    interrupted_upgrade(&db, 36);
    set_age(&backup_path(&db, 33), 2 * 3600);
    drop(Catalog::open(&db).expect("complete the upgrade"));
    set_age(&backup_path(&db, 36), 3600);
    assert_eq!(user_version(&db), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![LAST_V1_SCHEMA, 33, 36]);

    // A later schema bump: the catalog is put back a step (as a restored v2 copy would be) and
    // migrated again — one more v2-era backup, and the oldest v2-era one rotates out.
    remove_catalog(&db);
    file_catalog_at(&db, back(1));
    drop(Catalog::open(&db).expect("bump again"));
    assert_eq!(
        backups(&db),
        vec![LAST_V1_SCHEMA, 36, back(1)],
        "two v2-era backups rotate; the v1-era one stays"
    );

    assert_eq!(
        std::fs::read(&v1_backup).expect("still there"),
        written,
        "the v31 backup was never rewritten"
    );
    assert_eq!(user_version(&v1_backup), LAST_V1_SCHEMA);
    assert_eq!(
        all_rows(&v1_backup),
        v1_rows,
        "the v31 backup holds the v31 rows"
    );
}

/// Pruning is housekeeping: a backup that cannot be removed (here a directory wearing a backup's
/// name), or a folder that cannot be listed, is logged and the catalog still opens.
#[test]
fn a_backup_that_cannot_be_pruned_does_not_fail_the_open() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    // v2-era numbers: a v1-era backup is never pruned at all.
    let stuck = backup_path(&db, LAST_V1_SCHEMA + 1);
    std::fs::create_dir(&stuck).expect("a directory where a backup would be");
    std::fs::write(stuck.join("keeps-it-non-empty"), b"x").expect("fill");
    // Newer than the directory, so the directory is the one pruning reaches for.
    let newer = backup_path(&db, LAST_V1_SCHEMA + 2);
    std::fs::write(&newer, b"an earlier backup").expect("backup");
    set_age(&newer, -60);
    file_catalog_at(&db, back(1));

    let c = Catalog::open(&db).expect("a failed prune must not fail the open");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(
        user_version(&backup_path(&db, back(1))),
        back(1),
        "the backup was still taken"
    );
    assert!(stuck.is_dir(), "the unremovable entry is left as it was");
}

/// `Path::parent` of a bare `catalog.db` is `Some("")`, not `None` — and listing `""` fails, which
/// used to fail the open of any catalog named by a bare relative path.
#[test]
fn a_bare_file_name_has_the_current_directory_as_its_folder() {
    assert_eq!(folder_of(Path::new("catalog.db")), Path::new("."));
    assert_eq!(folder_of(Path::new("data/catalog.db")), Path::new("data"));
    assert!(std::fs::read_dir(folder_of(Path::new("catalog.db"))).is_ok());
}

/// A catalog a newer build wrote is refused by both constructors, with what to do, and left
/// exactly as it was — no migration, no backup.
#[test]
fn a_newer_schema_is_refused_by_both_constructors_and_left_alone() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    drop(Catalog::open(&db).expect("create"));
    let future = SCHEMA_VERSION + 1;
    Connection::open(&db)
        .expect("raw")
        .execute_batch(&format!("PRAGMA user_version = {future};"))
        .expect("future marker");

    let refused = |r: Result<()>| match r {
        Err(CoreError::SchemaTooNew { found, supported }) => {
            assert_eq!((found, supported), (future, SCHEMA_VERSION));
        }
        other => panic!("not refused as too new: {other:?}"),
    };
    refused(Catalog::open(&db).map(drop));
    refused(Catalog::open_reader(&db).map(drop));
    assert_eq!(user_version(&db), future, "the refused file was changed");
    assert!(backups(&db).is_empty(), "a refusal backed up the file");
}

/// Two connections opening the same new file at the same moment both succeed, and every
/// migration ran exactly once: one schema version, one catalog identity.
#[test]
fn two_connections_racing_to_create_one_catalog_both_succeed() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    let barrier = std::sync::Barrier::new(2);
    let ids: Vec<String> = std::thread::scope(|s| {
        let racers: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    barrier.wait();
                    let c = Catalog::open(&db).expect("open while another opens");
                    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
                    c.catalog_id().expect("identity")
                })
            })
            .collect();
        racers.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(ids[0], ids[1], "the identity was minted twice");
    assert_eq!(user_version(&db), SCHEMA_VERSION);
}

/// The same race over a catalog that **needs migrating**, so both connections also back it up.
/// Both succeed, the step ran once, and the one backup beside the catalog is whole and is the
/// catalog as it was. They used to share one temporary name: the second `VACUUM INTO` found the
/// first's file there and the open failed.
#[test]
fn two_connections_racing_to_migrate_one_catalog_both_succeed() {
    for round in 0..12 {
        let dir = tempfile::tempdir().expect("tmp");
        let db = dir.path().join("catalog.db");
        file_catalog_at(&db, back(1));
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let racers: Vec<_> = (0..2)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        let c = Catalog::open(&db)
                            .unwrap_or_else(|e| panic!("round {round}: a racing open failed: {e}"));
                        assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
                        assert_eq!(c.source_infos().expect("sources").len(), 1, "rows kept");
                    })
                })
                .collect();
            for h in racers {
                h.join().unwrap();
            }
        });
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(backups(&db), vec![back(1)], "round {round}");
        let bak = backup_path(&db, back(1));
        assert_eq!(
            user_version(&bak),
            back(1),
            "round {round}: the backup is not the catalog as it was"
        );
        let rows: i64 = Connection::open(&bak)
            .expect("backup opens")
            .query_row("SELECT COUNT(*) FROM import_source", [], |r| r.get(0))
            .expect("rows");
        assert_eq!(rows, 1, "round {round}: the backup lost its rows");
        let strays: Vec<String> = std::fs::read_dir(dir.path())
            .expect("dir")
            .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
            .filter(|n| n.contains(".partial"))
            .collect();
        assert!(strays.is_empty(), "round {round}: left {strays:?} behind");
    }
}

// ---- M32: the crawl and in-pack lookups are index searches (v2 plan Task 1.4) ----------------

/// How SQLite would run `sql` here, one plan line per step.
fn query_plan(c: &Catalog, sql: &str, args: impl rusqlite::Params) -> String {
    let mut stmt = c
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .expect("explain");
    let lines = stmt
        .query_map(args, |r| r.get::<_, String>(3))
        .expect("plan")
        .collect::<std::result::Result<Vec<_>, _>>()
        .expect("plan rows");
    lines.join("\n")
}

/// How many loose files and how many pack entries [`populated`] holds.
const PLAN_ROWS: usize = 600;

/// A catalog **file** with real rows in it and fresh statistics: two sources of [`PLAN_ROWS`]
/// loose files each (the same relative paths in both, so `rel_path` alone is not unique), and one
/// pack of [`PLAN_ROWS`] minted entries.
///
/// The plan tests used to explain their query against an empty in-memory database, where the
/// planner has nothing to weigh and the answer is the same whatever the data would make it do.
/// Here it plans as it does for a library: with rows, on a file, after `ANALYZE`.
fn populated(dir: &Path) -> (Catalog, i64, i64) {
    let mut c = Catalog::open(&dir.join("catalog.db")).expect("open");
    c.seed_media_types().expect("seed");
    let records: Vec<CrawlRecord> = (0..PLAN_ROWS)
        .map(|i| CrawlRecord {
            rel_path: format!("dir{}/file{i}.png", i % 20),
            name: format!("file{i}.png"),
            media_type: "image".into(),
            size_bytes: 1,
            mtime: 1,
            workspace_rel: None,
            content_hash: None,
        })
        .collect();
    let mut first = 0;
    for root in ["C:/lib-a", "C:/lib-b"] {
        let src = c.upsert_import_source(root, root, "folder").expect("src");
        c.record_crawl(src, None, &records).expect("crawl");
        if first == 0 {
            first = src;
        }
    }
    let pkg = c
        .upsert_package(first, "C:/lib-a/p.unitypackage", "p", None, None)
        .expect("package");
    let entries: Vec<PackageEntryRecord> = (0..PLAN_ROWS)
        .map(|i| PackageEntryRecord {
            guid: format!("{i:032x}"),
            pathname: Some(format!("Assets/dir{}/in{i}.png", i % 20)),
            tar_offset: Some(512 * (i as i64 + 1)),
            size_bytes: Some(10),
            color_space: None,
            measure: Default::default(),
        })
        .collect();
    c.record_package_entries(pkg, &entries).expect("entries");
    let classified: HashMap<String, InPackClass> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let class = InPackClass {
                name: format!("in{i}"),
                media_type: "image".into(),
            };
            (e.guid.clone(), class)
        })
        .collect();
    c.mint_in_pack_assets(pkg, &classified).expect("mint");
    c.conn.execute_batch("ANALYZE;").expect("analyze");
    (c, first, pkg)
}

/// `record_crawl` looks every crawled path up in its source. Without an index led by `rel_path`
/// that is a walk of the source per file — 2,000 lookups over a 20k-asset catalog took 4.5 s.
///
/// Asserted where it matters: on a populated file, where the planner could choose to walk the
/// source's assets instead — and does, the moment the index is gone, which is what proves the
/// assertion can fail.
#[test]
fn the_crawl_lookup_searches_by_path() {
    let dir = tempfile::tempdir().expect("tmp");
    let (c, src, _) = populated(dir.path());
    let args = || (src, "dir7/file7.png");
    let found: i64 = c
        .conn
        .query_row(
            &format!("SELECT COUNT(*) FROM ({CRAWL_LOOKUP_SQL})"),
            args(),
            |r| r.get(0),
        )
        .expect("the lookup runs");
    assert_eq!(
        found, 1,
        "one row of this source, though two sources hold the path"
    );

    let plan = query_plan(&c, CRAWL_LOOKUP_SQL, args());
    assert!(
        plan.contains("USING INDEX idx_file_rel_path (rel_path=?)") && !plan.contains("SCAN"),
        "the crawl lookup walks instead of searching:\n{plan}"
    );

    c.conn
        .execute_batch("DROP INDEX idx_file_rel_path;")
        .expect("drop");
    let without = query_plan(&c, CRAWL_LOOKUP_SQL, args());
    assert!(
        !without.contains("rel_path=?"),
        "without its index the lookup cannot search by path, so the assertion above is real:\n{without}"
    );
}

/// Materializing an extracted pack finds each entry by `(package, pathname)`; without an index
/// over both, every file walks the whole pack's manifest. Same shape as the test above.
#[test]
fn the_materialize_lookup_searches_by_package_and_path() {
    let dir = tempfile::tempdir().expect("tmp");
    let (c, _, pkg) = populated(dir.path());
    let args = || (pkg, "Assets/dir7/in7.png", "ws/in7.png");
    let plan = query_plan(&c, MATERIALIZE_SQL, args());
    assert!(
        plan.contains("idx_pkgentry_path (package_id=? AND pathname=?)") && !plan.contains("SCAN"),
        "the materialize lookup walks the pack:\n{plan}"
    );
    assert_eq!(
        c.conn.execute(MATERIALIZE_SQL, args()).expect("it runs"),
        1,
        "and it updates exactly the one file of that entry"
    );

    c.conn
        .execute_batch("DROP INDEX idx_pkgentry_path;")
        .expect("drop");
    let without = query_plan(&c, MATERIALIZE_SQL, args());
    assert!(
        !without.contains("pathname=?"),
        "without its index the lookup cannot search by pathname:\n{without}"
    );
}

/// M32 adds indexes and nothing else: a v31 catalog keeps every row.
#[test]
fn migrating_a_v31_catalog_to_v32_keeps_its_rows() {
    let mut c = Catalog {
        conn: Connection::open_in_memory().expect("open"),
        db_path: None,
        appraise_focus: AppraiseFocus::default(),
    };
    configure_connection(&c.conn).expect("pragmas");
    c.apply_migrations_up_to(31).expect("v31");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("source");
    let rec = |rel: &str| CrawlRecord {
        rel_path: rel.into(),
        name: rel.into(),
        media_type: "image".into(),
        size_bytes: 1,
        mtime: 1,
        workspace_rel: None,
        content_hash: Some(format!("h-{rel}")),
    };
    c.record_crawl(src, None, &[rec("a.png"), rec("b/c.png")])
        .expect("crawl");
    let pkg = c
        .upsert_package(src, "C:/lib/p.unitypackage", "p", None, None)
        .expect("package");
    // As a v31 build wrote it (today's `record_package_entries` writes M40's columns).
    c.conn
        .execute(
            "INSERT INTO package_entry (package_id, guid, pathname, tar_offset, size_bytes)
             VALUES (?1, '0123456789abcdef0123456789abcdef', 'Assets/x.png', 512, 10)",
            [pkg],
        )
        .expect("entries");

    const TABLES: [&str; 4] = ["import_source", "asset", "asset_file", "package_entry"];
    let counts = |c: &Catalog| -> Vec<i64> {
        TABLES
            .iter()
            .map(|t| {
                c.conn
                    .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                    .expect("count")
            })
            .collect()
    };
    let before = counts(&c);
    assert_eq!(before, vec![1, 2, 2, 1], "the fixture holds what it should");

    c.apply_migrations_up_to(32).expect("v32");
    assert_eq!(c.schema_version().expect("version"), 32);
    assert_eq!(counts(&c), before, "M32 changed rows");
    let indexes: i64 = c
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index'
                AND name IN ('idx_file_rel_path', 'idx_pkgentry_path')",
            [],
            |r| r.get(0),
        )
        .expect("indexes");
    assert_eq!(indexes, 2);
}

/// M35 adds four facet columns and a measurement version, and changes no row: an asset measured
/// under M34 keeps what it had, has the new facets unknown, is stamped as measured by an older
/// build — and is **not** put back in the metrics queue. It waits in the re-measure queue, which
/// only the idle lane drains. The catalog is backed up first, like every step since M32.
#[test]
fn m35_adds_facets_without_touching_a_row_and_queues_a_lazy_remeasure() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    {
        let conn = Connection::open(&db).expect("open");
        configure_connection(&conn).expect("pragmas");
        let mut c = Catalog {
            conn,
            db_path: Some(db.clone()),
            appraise_focus: AppraiseFocus::default(),
        };
        c.apply_migrations_up_to(34).expect("to M34");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", "C:/lib", "folder")
            .expect("library");
        c.record_crawl(
            src,
            None,
            &[CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: "clip.wav".into(),
                name: "clip.wav".into(),
                media_type: "audio".into(),
                size_bytes: 9,
                mtime: 1,
            }],
        )
        .expect("crawl");
        // Measured, as M34's `set_metrics` wrote it.
        c.conn
            .execute("UPDATE asset SET duration_ms = 1250, metrics_dirty = 0", [])
            .expect("measured under M34");
    }

    let c = Catalog::open(&db).expect("migrates");

    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![34], "backed up before the step");
    let id: i64 = c
        .conn
        .query_row("SELECT id FROM asset", [], |r| r.get(0))
        .expect("the row is still there");
    let row = &c.asset_summaries(&[id]).expect("summary")[0];
    assert_eq!(row.metrics.duration_ms, Some(1250), "what it had is kept");
    assert_eq!(
        row.facts,
        AssetFacts::default(),
        "the new facets are unknown"
    );
    let all = AppraiseScope::All;
    assert!(
        c.assets_needing_metrics_within(10, &all)
            .expect("metrics queue")
            .is_empty(),
        "the migration re-queued a measured asset"
    );
    let behind: Vec<i64> = c
        .assets_needing_remeasure_within(10, &all)
        .expect("re-measure queue")
        .into_iter()
        .map(|j| j.asset_id)
        .collect();
    assert_eq!(behind, [id]);

    // Measured again, it is stamped current and leaves that queue.
    c.set_measured(
        id,
        row.metrics,
        &AssetFacts {
            sample_rate_hz: Some(44_100),
            channels: Some(2),
            ..Default::default()
        },
    )
    .expect("re-measured");
    assert!(c
        .assets_needing_remeasure_within(10, &all)
        .expect("re-measure queue")
        .is_empty());
    let row = &c.asset_summaries(&[id]).expect("summary")[0];
    assert_eq!(
        (
            row.facts.sample_rate_hz,
            row.facts.channels,
            row.metrics.duration_ms
        ),
        (Some(44_100), Some(2), Some(1250))
    );
}

/// M39 adds a model's bones and a picture's colour space and changes no row: a catalog at M38,
/// backed up first, keeps what every asset had measured, has the two unknown, re-queues nothing
/// for the metrics stage — and lists for the idle lane's re-measure only the models and pictures
/// measured under M35's version. A sound has nothing new to measure; it is not read again.
#[test]
fn m39_adds_bones_and_color_space_and_queues_only_what_they_apply_to() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    {
        let conn = Connection::open(&db).expect("open");
        configure_connection(&conn).expect("pragmas");
        let mut c = Catalog {
            conn,
            db_path: Some(db.clone()),
            appraise_focus: AppraiseFocus::default(),
        };
        c.apply_migrations_up_to(38).expect("to M38");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", "C:/lib", "folder")
            .expect("library");
        let records: Vec<CrawlRecord> = [
            ("clip.wav", "audio"),
            ("rig.fbx", "model_3d"),
            ("wall.png", "texture"),
            ("font.ttf", "font"),
        ]
        .iter()
        .map(|(name, media)| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: (*name).into(),
            name: (*name).into(),
            media_type: (*media).into(),
            size_bytes: 9,
            mtime: 1,
        })
        .collect();
        c.record_crawl(src, None, &records).expect("crawl");
        // Measured under M35's version, as that build's `set_measured` wrote it.
        c.conn
            .execute(
                "UPDATE asset SET tri_count = 12, material_count = 1, pixel_format = 'rgba8',
                                  metrics_version = 1, metrics_dirty = 0",
                [],
            )
            .expect("measured under M38");
    }

    let c = Catalog::open(&db).expect("migrates");

    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![38], "backed up before the step");
    let ids: Vec<i64> = {
        let mut stmt = c
            .conn
            .prepare("SELECT a.id FROM asset a JOIN asset_file af ON af.id = a.primary_file_id ORDER BY af.rel_path")
            .expect("prep");
        stmt.query_map([], |r| r.get(0))
            .expect("ids")
            .map(|r| r.expect("id"))
            .collect()
    };
    // clip.wav, font.ttf, rig.fbx, wall.png
    let rows = c.asset_summaries(&ids).expect("summaries");
    assert_eq!(rows.len(), 4, "every row is kept");
    for row in &rows {
        assert_eq!(row.metrics.tri_count, Some(12), "what it had is kept");
        assert_eq!(row.facts.material_count, Some(1));
        assert_eq!(
            (row.facts.bone_count, row.facts.color_space.as_deref()),
            (None, None),
            "the new facets are unknown"
        );
    }
    let all = AppraiseScope::All;
    assert!(
        c.assets_needing_metrics_within(10, &all)
            .expect("metrics queue")
            .is_empty(),
        "the migration re-queued a measured asset"
    );
    let mut behind: Vec<i64> = c
        .assets_needing_remeasure_within(10, &all)
        .expect("re-measure queue")
        .into_iter()
        .map(|j| j.asset_id)
        .collect();
    behind.sort_unstable();
    let mut expected = vec![ids[2], ids[3]];
    expected.sort_unstable();
    assert_eq!(
        behind, expected,
        "the model and the picture; not the sound, not the font"
    );

    // Stored, both read back; and only the two codes are a colour space.
    c.set_measured(
        ids[3],
        rows[3].metrics,
        &AssetFacts {
            color_space: Some("linear".into()),
            ..Default::default()
        },
    )
    .expect("re-measured");
    c.set_measured(
        ids[2],
        rows[2].metrics,
        &AssetFacts {
            bone_count: Some(41),
            ..Default::default()
        },
    )
    .expect("re-measured");
    let rows = c.asset_summaries(&ids).expect("summaries");
    assert_eq!(rows[3].facts.color_space.as_deref(), Some("linear"));
    assert_eq!(rows[2].facts.bone_count, Some(41));
    assert!(c
        .assets_needing_remeasure_within(10, &all)
        .expect("re-measure queue")
        .is_empty());
    assert!(c
        .conn
        .execute(
            "UPDATE asset SET color_space = 'sRGB' WHERE id = ?1",
            [ids[3]]
        )
        .is_err());
}

/// M40 adds a pack entry's colour space and the pack's `.meta`-reading version, and changes no
/// row: a catalog at M39 is backed up first, keeps every entry with its colour space unknown, and
/// lists for the idle lane's catch-up only the pack that has entries. A re-read's values land only
/// on the entries recorded at the offset it read them at, and stamp the pack; a fresh record is
/// stamped as it is written. An in-pack picture's stats say its entry's colour space; only the two
/// codes are one.
#[test]
fn m40_adds_an_entrys_color_space_and_queues_packs_read_before_it() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    let (albedo, normal) = ("a".repeat(32), "b".repeat(32));
    {
        let conn = Connection::open(&db).expect("open");
        configure_connection(&conn).expect("pragmas");
        let mut c = Catalog {
            conn,
            db_path: Some(db.clone()),
            appraise_focus: AppraiseFocus::default(),
        };
        c.apply_migrations_up_to(39).expect("to M39");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Packs", "C:/packs", "folder")
            .expect("library");
        for name in ["Tiles", "Empty"] {
            c.upsert_package(
                src,
                &format!("C:/packs/{name}.unitypackage"),
                name,
                None,
                None,
            )
            .expect("pack");
        }
        // Recorded as M39's build wrote them: no colour space column yet.
        c.conn
            .execute_batch(&format!(
                "INSERT INTO package_entry (package_id, guid, pathname, tar_offset, size_bytes)
                 VALUES (1, '{albedo}', 'Assets/T/Albedo.png', 1536, 70),
                        (1, '{normal}', 'Assets/T/Normal.png', 3072, 70);"
            ))
            .expect("entries at M39");
    }

    let mut c = Catalog::open(&db).expect("migrates");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![39], "backed up before the step");
    let entries = c.list_package_entries(1).expect("entries");
    assert_eq!(entries.len(), 2, "every entry is kept");
    assert!(entries.iter().all(|e| e.color_space.is_none()));
    assert_eq!(
        c.packages_behind_entry_meta(10).expect("queue"),
        vec![(1, "C:/packs/Tiles.unitypackage".to_string())],
        "the pack with entries; not the empty one"
    );

    // An in-pack asset for the albedo: its stats will say its entry's colour space.
    let class = |name: &str| InPackClass {
        name: name.into(),
        media_type: "texture".into(),
    };
    c.mint_in_pack_assets(1, &HashMap::from([(albedo.clone(), class("Albedo"))]))
        .expect("mint");
    let id: i64 = c
        .conn
        .query_row(
            "SELECT id FROM asset WHERE unity_guid = ?1",
            [&albedo],
            |r| r.get(0),
        )
        .expect("asset");

    // The re-read: the albedo at its recorded offset; the normal map read at an offset the
    // catalog does not record (the archive changed since) is not painted.
    let read = |guid: &str, offset: i64, space: &str, side: i64| EntryMetaRead {
        guid: guid.into(),
        tar_offset: Some(offset),
        color_space: Some(space.into()),
        measure: EntryMeasure {
            width_px: Some(side),
            height_px: Some(side / 2),
            duration_ms: None,
        },
    };
    let n = c
        .set_entry_meta(
            1,
            &[
                read(&albedo, 1536, "srgb", 512),
                read(&normal, 9999, "linear", 1024),
            ],
        )
        .expect("stored");
    assert_eq!(n, 1);
    assert!(
        c.packages_behind_entry_meta(10).expect("queue").is_empty(),
        "stamped"
    );
    let spaces: HashMap<String, Option<String>> = c
        .list_package_entries(1)
        .expect("entries")
        .into_iter()
        .map(|e| (e.guid, e.color_space))
        .collect();
    assert_eq!(spaces[&albedo].as_deref(), Some("srgb"));
    assert_eq!(spaces[&normal], None, "not at the offset it was read at");
    let row = c.asset_summaries(&[id]).expect("summary").remove(0);
    assert_eq!(
        row.facts.color_space.as_deref(),
        Some("srgb"),
        "an in-pack picture's colour space is its entry's"
    );
    let (rows, _) = c.package_entry_rows(1, None, 0, 10).expect("rows");
    assert_eq!(rows[0].color_space.as_deref(), Some("srgb"));
    // M43: the re-read's measure lands with it — the listing's size for an entry no appraisal
    // measured; the entry read at another offset keeps none.
    assert_eq!(
        (rows[0].width_px, rows[0].height_px),
        (Some(512), Some(256))
    );
    assert_eq!((rows[1].width_px, rows[1].height_px), (None, None));
    // Once appraisal measures the asset, its own size is the one listed.
    c.conn
        .execute(
            "UPDATE asset SET width_px = 500, height_px = 250 WHERE id = ?1",
            [id],
        )
        .expect("measured");
    let (rows, _) = c.package_entry_rows(1, None, 0, 10).expect("rows");
    assert_eq!(
        (rows[0].width_px, rows[0].height_px),
        (Some(500), Some(250))
    );

    // A fresh record carries its values and stamps the pack.
    c.conn
        .execute("UPDATE package SET entry_meta_version = 0", [])
        .expect("behind again");
    c.record_package_entries(
        1,
        &[PackageEntryRecord {
            guid: normal.clone(),
            pathname: Some("Assets/T/Normal.png".into()),
            tar_offset: Some(3072),
            size_bytes: Some(70),
            color_space: Some("linear".into()),
            measure: Default::default(),
        }],
    )
    .expect("recorded");
    assert!(c.packages_behind_entry_meta(10).expect("queue").is_empty());
    assert_eq!(
        c.package_entry_locator(1, &normal)
            .expect("locator")
            .expect("entry")
            .color_space
            .as_deref(),
        Some("linear")
    );
    assert!(c
        .conn
        .execute("UPDATE package_entry SET color_space = 'sRGB'", [])
        .is_err());
}

/// The renumber hazard (review-fixes-1 #3): a build briefly numbered the `exact_tag` step 39, so
/// a catalog it opened sits at v39 with that step run and neither M38 nor this build's M39 — no
/// `bone_count`, no `color_space`. A reader refuses it with what to do; the writing open adds the
/// two columns as M39 declares them, keeps every row, and the catalog then reads and writes them.
#[test]
fn a_catalog_at_v39_without_m39s_columns_is_repaired_on_open() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    // What the old build left: M1–M37, then its "39" — the exact_tag step, which rewrites
    // mapping-rule patterns only (there are none here) and adds no column.
    file_catalog_at(&db, 37);
    Connection::open(&db)
        .expect("raw")
        .execute_batch("PRAGMA user_version = 39;")
        .expect("its version");
    let columns = |path: &Path| -> Vec<(String, String)> {
        let conn = Connection::open(path).expect("raw");
        let mut stmt = conn
            .prepare(
                "SELECT name, type FROM pragma_table_info('asset')
                  WHERE name IN ('bone_count', 'color_space') ORDER BY name",
            )
            .expect("prep");
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("cols")
            .map(|r| r.expect("col"))
            .collect()
    };
    assert!(
        columns(&db).is_empty(),
        "the fixture already has the columns"
    );

    // Behind this build (M40 came after), so a reader refuses it as old; the version-40 test
    // below checks a reader's refusal of a current catalog that lacks columns.
    let err = Catalog::open_reader(&db)
        .err()
        .expect("a reader must refuse it");
    assert!(
        matches!(err, CoreError::SchemaTooOld { found: 39, .. }),
        "{err}"
    );

    let c = Catalog::open(&db).expect("the writing open repairs it");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(
        columns(&db),
        [
            ("bone_count".to_string(), "INTEGER".to_string()),
            ("color_space".to_string(), "TEXT".to_string())
        ]
    );
    let fresh = dir.path().join("fresh.db");
    drop(Catalog::open(&fresh).expect("fresh"));
    assert_eq!(
        columns(&db),
        columns(&fresh),
        "repaired as M39 declares them"
    );
    assert_eq!(
        c.source_roots().expect("sources"),
        ["C:/lib"],
        "every row is kept"
    );
    let table_sql: String = c
        .conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'asset'",
            [],
            |r| r.get(0),
        )
        .expect("asset sql");
    assert!(
        table_sql.contains("CHECK (color_space IN ('srgb', 'linear'))"),
        "the CHECK came back with the column: {table_sql}"
    );
    // Opening again finds nothing to repair.
    drop(c);
    drop(Catalog::open(&db).expect("reopen"));
    assert_eq!(
        backups(&db),
        vec![39],
        "the step to M40 took its backup; the repair took none"
    );
    Catalog::open_reader(&db).expect("a repaired catalog reads");
}

/// The same guard for M40's and M41's columns: a catalog whose version says it is current without
/// them is refused by a reader, naming them, and repaired by the writing open — every pack then
/// reads as behind on its entries' `.meta`s, and every asset as not keyed yet, which is what they
/// are.
#[test]
fn a_current_catalog_without_m40s_and_m41s_columns_is_repaired_on_open() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    file_catalog_at(&db, 39);
    {
        let conn = Connection::open(&db).expect("raw");
        conn.execute_batch(
            "INSERT INTO package (uuid, source_id, name, package_path)
             VALUES ('u', (SELECT id FROM import_source LIMIT 1), 'P', 'C:/p.unitypackage');
             INSERT INTO package_entry (package_id, guid, pathname, tar_offset, size_bytes)
             VALUES ((SELECT id FROM package), 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'Assets/T.png', 512, 9);
             PRAGMA user_version = 44;",
        )
        .expect("v44 without M40, M41, M42, M43 or M44");
    }
    let err = Catalog::open_reader(&db)
        .err()
        .expect("a reader must refuse a catalog missing columns");
    assert!(
        matches!(err, CoreError::SchemaIncomplete { version: 44, .. }),
        "{err}"
    );
    assert!(
        err.to_string()
            .contains("package_entry.color_space, package.entry_meta_version, asset.name_key"),
        "the refusal names what is missing: {err}"
    );
    let c = Catalog::open(&db).expect("the writing open repairs it");
    assert_eq!(
        c.list_package_entries(1).expect("entries")[0].color_space,
        None
    );
    assert_eq!(c.packages_behind_entry_meta(10).expect("queue").len(), 1);
    assert!(c.name_keys_complete().expect("keys"), "no asset to key");
    drop(c);
    Catalog::open_reader(&db).expect("a repaired catalog reads");
}

/// M36 adds the duplicate-dismissal table and changes no row: a catalog at M35 keeps its assets,
/// is backed up first, has no dismissal, and can record one.
#[test]
fn m36_adds_duplicate_dismissals_after_a_backup_and_keeps_every_row() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    {
        let conn = Connection::open(&db).expect("open");
        configure_connection(&conn).expect("pragmas");
        let mut c = Catalog {
            conn,
            db_path: Some(db.clone()),
            appraise_focus: AppraiseFocus::default(),
        };
        c.apply_migrations_up_to(35).expect("to M35");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", "C:/lib", "folder")
            .expect("library");
        let rec = |name: &str| CrawlRecord {
            workspace_rel: None,
            content_hash: Some("same".into()),
            rel_path: name.into(),
            name: name.into(),
            media_type: "image".into(),
            size_bytes: 9,
            mtime: 1,
        };
        c.record_crawl(src, None, &[rec("a.png"), rec("b.png")])
            .expect("crawl");
    }

    let c = Catalog::open(&db).expect("migrates");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![35], "backed up before the step");
    let ids: Vec<i64> = {
        let mut stmt = c.conn.prepare("SELECT id FROM asset").expect("ids");
        stmt.query_map([], |r| r.get(0))
            .expect("ids")
            .map(|r| r.expect("id"))
            .collect()
    };
    assert_eq!(ids.len(), 2, "every row is kept");
    assert!(c.duplicate_dismissals().expect("dismissals").is_empty());
    c.set_duplicate_dismissed("exact", &ids, true)
        .expect("a dismissal can be recorded");
    assert_eq!(c.duplicate_dismissals().expect("dismissals").len(), 1);
}

/// M42 adds the tag-review table and changes no row: a catalog at M41 is backed up first, keeps
/// its rows, and has no review until one is recorded.
#[test]
fn m42_adds_tag_reviews_after_a_backup_and_keeps_every_row() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    file_catalog_at(&db, 41);
    let c = Catalog::open(&db).expect("migrates");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![41], "backed up before the step");
    assert_eq!(
        c.source_infos().expect("libraries").len(),
        1,
        "every row is kept"
    );
    let reviews: i64 = c
        .conn
        .query_row("SELECT COUNT(*) FROM tag_review", [], |r| r.get(0))
        .expect("the table is there");
    assert_eq!(reviews, 0);
}

/// M43 adds a pack entry's measure columns and changes no row: a catalog at M42 is backed up
/// first, keeps its entries (unmeasured), and its packs read as behind on their entries' reading,
/// so the idle lane measures them.
#[test]
fn m43_adds_entry_measures_after_a_backup_and_keeps_every_row() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    file_catalog_at(&db, 42);
    {
        let conn = Connection::open(&db).expect("raw");
        conn.execute_batch(
            "INSERT INTO package (uuid, source_id, name, package_path, entry_meta_version)
             VALUES ('u', (SELECT id FROM import_source LIMIT 1), 'P', 'C:/p.unitypackage', 1);
             INSERT INTO package_entry (package_id, guid, pathname, tar_offset, size_bytes)
             VALUES ((SELECT id FROM package), 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'Assets/T.png', 512, 9);",
        )
        .expect("a pack read by M40's build");
    }
    let c = Catalog::open(&db).expect("migrates");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![42], "backed up before the step");
    let entries = c.list_package_entries(1).expect("entries");
    assert_eq!(entries.len(), 1, "every entry is kept");
    assert_eq!(
        entries[0].measure,
        EntryMeasure::default(),
        "not measured yet"
    );
    assert_eq!(
        c.packages_behind_entry_meta(10).expect("queue").len(),
        1,
        "a pack read before M43 is behind, so the idle lane measures it"
    );
}

/// A catalog whose version says it ran M42 without its table is refused by a reader, naming it,
/// and repaired by the writing open — which creates the table, takes no backup and changes
/// nothing else.
#[test]
fn a_current_catalog_without_m42s_table_is_repaired_on_open() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    file_catalog_at(&db, 41);
    Connection::open(&db)
        .expect("raw")
        .execute_batch("PRAGMA user_version = 44;")
        .expect("v44 without M42, M43 or M44");
    let err = Catalog::open_reader(&db)
        .err()
        .expect("a reader must refuse a catalog missing a table");
    assert!(
        matches!(err, CoreError::SchemaIncomplete { version: 44, .. }),
        "{err}"
    );
    assert!(
        err.to_string().contains("table tag_review"),
        "the refusal names what is missing: {err}"
    );
    drop(Catalog::open(&db).expect("the writing open repairs it"));
    assert!(backups(&db).is_empty(), "a repair takes no backup");
    let reader = Catalog::open_reader(&db).expect("a repaired catalog reads");
    assert!(reader.tag_reviews(1).expect("reviews").is_empty());
}

/// A catalog stopped at M43 with two assets, a project, and an import and an export recorded the
/// way a v43 build stored them — asset 1 imported, asset 2 not.
fn records_before_m44(db: &Path) {
    {
        let conn = Connection::open(db).expect("open");
        configure_connection(&conn).expect("pragmas");
        let mut c = Catalog {
            conn,
            db_path: Some(db.to_path_buf()),
            appraise_focus: AppraiseFocus::default(),
        };
        c.apply_migrations_up_to(43).expect("to M43");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", "C:/lib", "folder")
            .expect("library");
        let rec = |name: &str| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: name.into(),
            name: name.into(),
            media_type: "image".into(),
            size_bytes: 9,
            mtime: 1,
        };
        c.record_crawl(src, None, &[rec("a.png"), rec("b.png")])
            .expect("crawl");
    }
    Connection::open(db)
        .expect("raw")
        .execute_batch(
            "INSERT INTO project (uuid, name, project_path) VALUES ('p', 'Game', 'C:/Game');
             INSERT INTO import_record (asset_id, project_id, dest_path, with_deps, imported_at, batch_id)
             VALUES ((SELECT MIN(id) FROM asset), (SELECT id FROM project),
                     'Assets/Lodestash/a.png', 0, 1, 'imp-old');
             INSERT INTO export_record (batch_id, dest_path, file_name, exported_at)
             VALUES ('exp-old', 'C:/out', 'a.png', 1);",
        )
        .expect("records from before M44");
}

/// M44 adds what Lodestash wrote to the import and export records (ADR-0046) and changes no row:
/// a catalog at M43 is backed up first, keeps its records — with no fingerprint, which is what
/// undo keeps and Overwrite leaves — and a record written after it carries one, read back as
/// written.
#[test]
fn m44_adds_written_fingerprints_after_a_backup_and_keeps_every_row() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    records_before_m44(&db);
    let c = Catalog::open(&db).expect("migrates");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    assert_eq!(backups(&db), vec![43], "backed up before the step");
    assert_eq!(
        c.import_batch_written("imp-old").expect("import records"),
        vec![RecordedFile {
            place: ("C:/Game".into(), "Assets/Lodestash/a.png".into()),
            written: None,
        }],
        "kept, and not recorded"
    );
    assert_eq!(
        c.export_batch_written("exp-old").expect("export records"),
        vec![RecordedFile {
            place: ("C:/out".into(), "a.png".into()),
            written: None,
        }]
    );
    let fp = Fingerprint {
        size: 3,
        blake3: "ab".repeat(32),
    };
    c.record_exports(
        "exp-new",
        "C:/out",
        &[(None, "b.png".into(), Some(fp.clone()))],
    )
    .expect("record");
    assert_eq!(
        c.export_batch_written("exp-new").expect("read back")[0].written,
        Some(fp.clone())
    );
    let pid: i64 = c
        .conn
        .query_row("SELECT id FROM project", [], |r| r.get(0))
        .expect("project");
    c.record_imports(
        pid,
        &[ImportSpec {
            asset_id: 2,
            source_package_id: None,
            dest_path: "Assets/Lodestash/b.png".into(),
            unity_guid: None,
            with_deps: false,
            written: Some(fp.clone()),
            meta_written: Some(Fingerprint {
                size: 9,
                blake3: "cd".repeat(32),
            }),
        }],
        "imp-new",
    )
    .expect("record");
    assert_eq!(
        c.import_batch_written("imp-new").expect("read back")[0].written,
        Some(fp.clone())
    );
    assert_eq!(
        c.project_import_written(&[1, 2], pid).expect("by asset"),
        vec![
            (1, "Assets/Lodestash/a.png".to_string(), None),
            (2, "Assets/Lodestash/b.png".to_string(), Some(fp)),
        ]
    );
    let meta: (i64, String) = c
        .conn
        .query_row(
            "SELECT meta_size, meta_hash FROM import_record WHERE asset_id = 2",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("the carried .meta's fingerprint");
    assert_eq!(meta, (9, "cd".repeat(32)));
}

/// A catalog whose version says it ran M44 without its columns is refused by a reader, naming
/// them, and repaired by the writing open — no backup, every record kept, none of them recorded.
#[test]
fn a_current_catalog_without_m44s_columns_is_repaired_on_open() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    records_before_m44(&db);
    Connection::open(&db)
        .expect("raw")
        .execute_batch("PRAGMA user_version = 44;")
        .expect("v44 without M44");
    let err = Catalog::open_reader(&db)
        .err()
        .expect("a reader must refuse a catalog missing columns");
    assert!(
        matches!(err, CoreError::SchemaIncomplete { version: 44, .. }),
        "{err}"
    );
    assert!(
        err.to_string().contains(
            "import_record.written_size, import_record.written_hash, import_record.meta_size, \
             import_record.meta_hash, export_record.written_size, export_record.written_hash"
        ),
        "the refusal names what is missing: {err}"
    );
    let c = Catalog::open(&db).expect("the writing open repairs it");
    assert!(backups(&db).is_empty(), "a repair takes no backup");
    assert_eq!(
        c.import_batch_written("imp-old").expect("records")[0].written,
        None
    );
    drop(c);
    Catalog::open_reader(&db).expect("a repaired catalog reads");
}
