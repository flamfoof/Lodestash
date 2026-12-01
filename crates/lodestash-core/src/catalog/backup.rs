//! Routine catalog backups, the integrity check and the restore (DATA-MODEL §13 "Routine backups
//! and the integrity check", ADR-0041).
//!
//! The catalog holds work no rescan recovers — tags, confirmations, collections — and until this
//! module its only copies were the ones a migration takes. So:
//!
//! - **A daily copy.** At most once a day the engine's writer, when it has been quiet, copies the
//!   catalog with `VACUUM INTO` to `<catalog>.daily-<UTC stamp>.bak` beside it — the same place,
//!   the same whole-or-absent write (a private temporary name, renamed) and the same housekeeping
//!   rule (a prune that fails is logged, never fatal) as the migration backups. The newest
//!   [`KEEP_DAILY`] are kept. Pruning matches `<catalog>.daily-` only, so it cannot reach a
//!   migration backup — least of all the permanent v1-era one (`LAST_V1_SCHEMA`).
//! - **An integrity check on open.** [`check_integrity`] runs `PRAGMA quick_check` before anything
//!   migrates or writes. A catalog that fails it is not opened for writing; the engine reports
//!   `catalog_damaged` and offers the newest backup that passes the same check
//!   ([`newest_good_backup`]).
//! - **A restore that is the person's act.** [`restore_backup`] moves the damaged file (and its
//!   `-wal` and `-shm`) aside under `<catalog>.damaged-<stamp>` and copies the backup into place.
//!   Nothing is deleted: the damaged file stays for whoever wants to try to recover more of it.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, ErrorCode, OpenFlags};

use super::{folder_of, Catalog};
use crate::error::{CoreError, Result};

/// How many daily backups are kept beside the catalog.
pub const KEEP_DAILY: usize = 3;

/// A daily backup is taken when the newest is at least this old.
pub const DAILY_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// How old a `.daily-….bak.partial-…` must be before a later backup sweeps it: one that young may
/// still be being written.
const STALE_PARTIAL: Duration = Duration::from_secs(60 * 60);

/// What `PRAGMA quick_check` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Integrity {
    Ok,
    /// The file is damaged: what SQLite said about it (its first lines, at most ten).
    Damaged(Vec<String>),
}

/// Which kind of copy a backup is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupKind {
    /// A routine daily copy.
    Daily,
    /// Taken before a migration from this schema.
    Migration(u32),
}

/// A backup beside a catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupFile {
    pub path: PathBuf,
    pub kind: BackupKind,
    /// When it was taken: the stamp in a daily backup's name, a migration backup's modification
    /// time.
    pub taken_at: SystemTime,
}

impl BackupFile {
    /// The file's name — what the person is shown and what a restore names.
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Is this SQLite failure the file's own damage, rather than a lock, a permission or a path?
fn is_damage(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

/// `PRAGMA quick_check` on the catalog at `path` — before anything migrates or writes it.
///
/// Damage is what SQLite reports as such: rows other than `ok`, or a corrupt / not-a-database
/// error on the way. Any other failure (a lock, a permission, a missing folder) is an error, not
/// damage — the open that follows reports it. A file that does not exist is [`Integrity::Ok`]:
/// there is nothing to check, and the open creates it.
pub fn check_integrity(path: &Path) -> Result<Integrity> {
    if !path.exists() {
        return Ok(Integrity::Ok);
    }
    let damaged = |e: rusqlite::Error| -> Result<Integrity> {
        if is_damage(&e) {
            Ok(Integrity::Damaged(vec![e.to_string()]))
        } else {
            Err(CoreError::Catalog(format!("integrity check: {e}")))
        }
    };
    // Read-write without create: the check reads through the WAL, which a read-only open of a
    // file whose `-shm` is missing cannot. `quick_check` itself writes nothing.
    let conn = match Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(e) => return damaged(e),
    };
    let _ = conn.busy_timeout(Duration::from_secs(5));
    let rows: std::result::Result<Vec<String>, rusqlite::Error> =
        conn.prepare("PRAGMA quick_check(10)").and_then(|mut stmt| {
            stmt.query_map([], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()
        });
    match rows {
        Ok(rows) if rows.len() == 1 && rows[0] == "ok" => Ok(Integrity::Ok),
        Ok(rows) => Ok(Integrity::Damaged(rows)),
        Err(e) => damaged(e),
    }
}

/// `<catalog file name>`, and the folder its backups live in.
fn name_and_dir(catalog: &Path) -> Result<(String, &Path)> {
    let name = catalog
        .file_name()
        .ok_or_else(|| CoreError::Catalog(format!("no file name in {}", catalog.display())))?
        .to_string_lossy()
        .into_owned();
    Ok((name, folder_of(catalog)))
}

/// Days since 1970-01-01 → (year, month, day), proleptic Gregorian (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// (year, month, day) → days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `YYYYMMDD-HHMMSS`, UTC — a stamp that sorts as the time it names.
pub fn utc_stamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// The time a [`utc_stamp`] names; `None` for anything else.
fn parse_stamp(s: &str) -> Option<SystemTime> {
    let (date, time) = s.split_once('-')?;
    if date.len() != 8
        || time.len() != 6
        || !(date.chars().chain(time.chars())).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let num = |s: &str| s.parse::<i64>().ok();
    let (y, m, d) = (num(&date[..4])?, num(&date[4..6])?, num(&date[6..])?);
    let (hh, mm, ss) = (num(&time[..2])?, num(&time[2..4])?, num(&time[4..])?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    let secs = days_from_civil(y, m as u32, d as u32) * 86_400 + hh * 3600 + mm * 60 + ss;
    u64::try_from(secs)
        .ok()
        .map(|s| UNIX_EPOCH + Duration::from_secs(s))
}

/// Every backup beside `catalog` — daily and migration — newest first. A folder that cannot be
/// listed has none.
pub fn list_backups(catalog: &Path) -> Vec<BackupFile> {
    let Ok((name, dir)) = name_and_dir(catalog) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let daily = format!("{name}.daily-");
    let migration = format!("{name}.v");
    let mut found: Vec<BackupFile> = entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if let Some(stamp) = file
                .strip_prefix(&daily)
                .and_then(|r| r.strip_suffix(".bak"))
            {
                return Some(BackupFile {
                    taken_at: parse_stamp(stamp)?,
                    kind: BackupKind::Daily,
                    path,
                });
            }
            let version = file
                .strip_prefix(&migration)?
                .strip_suffix(".bak")?
                .parse::<u32>()
                .ok()?;
            Some(BackupFile {
                taken_at: entry.metadata().and_then(|m| m.modified()).ok()?,
                kind: BackupKind::Migration(version),
                path,
            })
        })
        .collect();
    found.sort_by(|a, b| b.taken_at.cmp(&a.taken_at).then(b.path.cmp(&a.path)));
    found
}

/// The newest backup beside `catalog` that passes [`check_integrity`] — what a damaged catalog is
/// offered. Checked newest first, stopping at the first good one.
pub fn newest_good_backup(catalog: &Path) -> Option<BackupFile> {
    list_backups(catalog)
        .into_iter()
        .find(|b| matches!(check_integrity(&b.path), Ok(Integrity::Ok)))
}

/// Is a daily backup due at `now`? Yes unless one was taken in the [`DAILY_EVERY`] before it. One
/// stamped *after* `now` (the clock was set back) does not count: it would hold the next copy off
/// for as long as the clock is wrong.
pub fn daily_backup_due(catalog: &Path, now: SystemTime) -> bool {
    !list_backups(catalog).iter().any(|b| {
        b.kind == BackupKind::Daily
            && b.taken_at <= now
            && now
                .duration_since(b.taken_at)
                .is_ok_and(|age| age < DAILY_EVERY)
    })
}

/// Keep the newest [`KEEP_DAILY`] daily backups of `catalog` and sweep stale partials. Only
/// `<catalog>.daily-*` is ever looked at: a migration backup — the v1-era one above all — is out
/// of reach by construction. Housekeeping: every failure is logged and skipped.
fn prune_daily(catalog: &Path) {
    let Ok((name, dir)) = name_and_dir(catalog) else {
        return;
    };
    let daily: Vec<BackupFile> = list_backups(catalog)
        .into_iter()
        .filter(|b| b.kind == BackupKind::Daily)
        .collect();
    for old in daily.into_iter().skip(KEEP_DAILY) {
        if let Err(e) = std::fs::remove_file(&old.path) {
            tracing::warn!(path = %old.path.display(), %e, "an old daily catalog backup could not be pruned");
        }
    }
    let prefix = format!("{name}.daily-");
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            let stale = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.elapsed().ok())
                .is_some_and(|age| age > STALE_PARTIAL);
            if file.starts_with(&prefix) && file.contains(".bak.partial-") && stale {
                if let Err(e) = std::fs::remove_file(entry.path()) {
                    tracing::warn!(%file, %e, "a stale partial daily backup could not be removed");
                }
            }
        }
    }
}

impl Catalog {
    /// Take today's backup if one is due at `now` ([`daily_backup_due`]): `VACUUM INTO` a private
    /// temporary name beside the catalog, renamed to `<catalog>.daily-<stamp>.bak` once whole, then
    /// keep the newest [`KEEP_DAILY`]. `None` when none was due, or for an in-memory catalog.
    ///
    /// The caller is the writer, between commands: `VACUUM INTO` reads one consistent snapshot and
    /// writes nothing to the catalog itself.
    pub fn take_daily_backup(&self, now: SystemTime) -> Result<Option<PathBuf>> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let Some(path) = self.db_path.as_deref() else {
            return Ok(None);
        };
        if !daily_backup_due(path, now) {
            return Ok(None);
        }
        let (name, dir) = name_and_dir(path)?;
        let backup = dir.join(format!("{name}.daily-{}.bak", utc_stamp(now)));
        let partial = dir.join(format!(
            "{name}.daily-{}.bak.partial-{}-{}",
            utc_stamp(now),
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let started = std::time::Instant::now();
        if let Err(e) = self
            .conn
            .execute("VACUUM INTO ?1", [partial.to_string_lossy()])
        {
            let _ = std::fs::remove_file(&partial);
            return Err(CoreError::Catalog(format!("daily backup: {e}")));
        }
        if let Err(e) = std::fs::rename(&partial, &backup) {
            let _ = std::fs::remove_file(&partial);
            return Err(e.into());
        }
        tracing::info!(
            backup = %backup.display(),
            ms = started.elapsed().as_millis() as u64,
            "daily catalog backup taken"
        );
        prune_daily(path);
        Ok(Some(backup))
    }
}

/// What [`restore_backup`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// Where the damaged catalog now is (its `-wal` and `-shm`, when it had them, beside it under
    /// the same name).
    pub damaged_aside: PathBuf,
    /// The backup that was copied into place; it stays where it was.
    pub from: PathBuf,
}

/// The `-wal` / `-shm` companion of a database file.
fn companion(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Restore `catalog` from the backup named `backup_file` beside it — the person's explicit act,
/// never the engine's own. Nothing is deleted:
///
/// 1. the backup must be one of this catalog's ([`list_backups`]) and must pass
///    [`check_integrity`];
/// 2. it is copied beside the catalog under a temporary name;
/// 3. the damaged catalog, and its `-wal` and `-shm` when present, are renamed to
///    `<catalog>.damaged-<stamp>` (`-wal`, `-shm`);
/// 4. the copy is renamed into the catalog's place.
///
/// A step that fails puts back what the earlier ones moved, so the catalog's path never ends up
/// empty — an empty path would be created afresh by the next open, and the library would look
/// lost. No connection may hold the catalog while this runs (the engine's writer calls it before
/// it opens one).
pub fn restore_backup(catalog: &Path, backup_file: &str, now: SystemTime) -> Result<Restored> {
    let (name, dir) = name_and_dir(catalog)?;
    let backup = list_backups(catalog)
        .into_iter()
        .find(|b| b.file_name() == backup_file)
        .ok_or_else(|| {
            CoreError::NotFound(format!(
                "{backup_file} is not a backup of {name} — nothing was moved"
            ))
        })?;
    match check_integrity(&backup.path)? {
        Integrity::Ok => {}
        Integrity::Damaged(why) => {
            return Err(CoreError::Invalid(format!(
                "the backup {backup_file} is damaged too ({}) — nothing was moved",
                why.join("; ")
            )))
        }
    }
    let stamp = utc_stamp(now);
    let incoming = dir.join(format!("{name}.restoring-{stamp}"));
    std::fs::copy(&backup.path, &incoming).map_err(|e| {
        let _ = std::fs::remove_file(&incoming);
        CoreError::Catalog(format!("copying {backup_file}: {e}"))
    })?;
    let aside = dir.join(format!("{name}.damaged-{stamp}"));
    // Main file last out, first back: the pair (main, -wal) must never be split the other way.
    let moves: Vec<(PathBuf, PathBuf)> = ["-wal", "-shm", ""]
        .iter()
        .map(|suffix| (companion(catalog, suffix), companion(&aside, suffix)))
        .filter(|(from, _)| from.exists())
        .collect();
    let mut done: Vec<&(PathBuf, PathBuf)> = Vec::new();
    let undo = |done: &[&(PathBuf, PathBuf)]| {
        for (from, to) in done.iter().rev() {
            if let Err(e) = std::fs::rename(to, from) {
                tracing::error!(from = %to.display(), to = %from.display(), %e, "could not put a damaged catalog file back");
            }
        }
    };
    for mv in &moves {
        if let Err(e) = std::fs::rename(&mv.0, &mv.1) {
            undo(&done);
            let _ = std::fs::remove_file(&incoming);
            return Err(CoreError::Catalog(format!(
                "moving {} aside: {e} — nothing was restored",
                mv.0.display()
            )));
        }
        done.push(mv);
    }
    if let Err(e) = std::fs::rename(&incoming, catalog) {
        undo(&done);
        let _ = std::fs::remove_file(&incoming);
        return Err(CoreError::Catalog(format!(
            "putting {backup_file} in place: {e} — the damaged catalog is back where it was"
        )));
    }
    tracing::warn!(
        from = %backup.path.display(),
        aside = %aside.display(),
        "the catalog was restored from a backup; the damaged one was kept"
    );
    Ok(Restored {
        damaged_aside: aside,
        from: backup.path,
    })
}
