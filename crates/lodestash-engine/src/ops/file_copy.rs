//! UI-SPEC §16.3 Level 1 — the file-copy bridge ([ADR-0036]): with no Unity plugin polling the
//! project, Lodestash copies an import into the project itself and Unity imports the files on
//! next editor focus. What it wrote is recorded exactly as a plugin's ack is (`record_landed`),
//! so the dup-guard, Overwrite / Skip existing and batch undo work on it unchanged.
//!
//! **Every write is fenced** (the non-destructive invariant):
//! - the destination folder is created one level at a time, each level judged where it
//!   **resolves** before anything is made inside it — inside the project root, and outside every
//!   library source root and the Unity Asset Store cache (`sandbox::inside_any`, the fence batch
//!   undo and overwrite hold to). A link out of the project is never followed, and a project that
//!   itself sits inside a library root is refused whole;
//! - a new file never replaces anything: it takes the first free name (`Rock.fbx`, `Rock 1.fbx`,
//!   …, Unity's own way) — free meaning no file, link or `.meta` of that name;
//! - an overwrite writes only over the copies `Engine::standing` admits (Lodestash's own recorded
//!   file, a regular file inside the project, outside the originals, still exactly as it was
//!   written), checked again here — the fingerprint last, just before the rename (ADR-0046);
//! - each file is written to a temp file beside it (a dot-name Unity ignores, opened
//!   `create_new`, so never through a link), synced, then renamed into place: a Stop between
//!   files, or a failure, leaves no half-written file.
//!
//! **Each new file brings its own `.meta`** ([ADR-0040], `unity_meta.rs`) — from beside its
//! source, or its pack's `asset.meta` — so its GUID, and the references to it inside what was
//! copied with it, survive. Only when that GUID is in neither the project (one scan per run) nor
//! this run already: otherwise no `.meta` is written, Unity mints a fresh GUID, and the run counts
//! it in `guids_reassigned`. The `.meta` is written after its file, under the same fence — into
//! the fenced folder, at a name `free_name` already checked, through `write_atomically` — and its
//! GUID is the record's `unity_guid`, so batch undo removes it with the file. An overwritten copy
//! keeps the `.meta` it has.
//!
//! **What was written is recorded** (M44, [ADR-0046]): each file's length and BLAKE3, taken from the
//! bytes as they pass into the temp file, and its carried `.meta`'s — so undo and a later
//! Overwrite can tell Lodestash's own unchanged copy from a file the person changed.
//!
//! **Export to folder** (`export.rs`, card R22) names and writes its files with the same three
//! helpers — `safe_name`, `free_name`, `write_atomically` — so it never replaces a file either.
//!
//! [ADR-0036]: ../../../../docs/decisions/ADR-0036-level-1-copies-into-the-project.md
//! [ADR-0040]: ../../../../docs/decisions/ADR-0040-level-1-carries-each-files-meta.md
//! [ADR-0046]: ../../../../docs/decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lodestash_protocol::dto::{AckAsset, ImportBridge};
use serde_json::json;

use super::core_err;
use super::entries::is_unity_yaml;
use super::export::file_name_for;
use super::projects::{LandedFile, QueueEntry};
use super::unity_meta::{guid_at, scan_project, unanswered, Copied, ProjectGuids};
use crate::jobs::{Job, JobState};
use crate::writer::{project_file, ProjectFile};
use crate::Engine;

/// Where an import lands when neither the request nor the project names a folder
/// (`ImportRequest.dest_subfolder`'s documented default).
pub(crate) const DEFAULT_SUBFOLDER: &str = "Lodestash";

/// How many ` N` suffixes are tried for a free name before that file is given up.
const MAX_SUFFIX: u32 = 999;

/// What a Level 1 run wrote, and what stopped it.
#[derive(Default)]
struct Landed {
    written: Vec<LandedFile>,
    /// Picks whose bytes could not be read: a missing file, an archive gone or changed.
    unreachable: usize,
    /// Copies an overwrite was to replace that no longer passed the fence, or changed since they
    /// were written (ADR-0046): left as they are.
    left: usize,
    /// New files whose own `.meta` was written beside them: their GUIDs kept.
    guids_kept: usize,
    /// New files that had a `.meta` but were written without it — its GUID already in the
    /// project or in this run, or the `.meta` could not be written: Unity gives them new GUIDs.
    guids_reassigned: usize,
    /// GUIDs the copied files reference that nothing in the project answers to after the copy.
    outside: usize,
    /// A write failed: the run stopped there.
    error: Option<String>,
}

impl Engine {
    /// Run one Level 1 import on this (worker) thread and end its job: `done` with the import
    /// result plus `unreachable`/`left`, `cancelled` (with the same result) when Stop landed
    /// between two files, or `error` — what was written before a failure is still recorded.
    pub(crate) fn copy_into_project(&self, job: Arc<Job>, entry: QueueEntry, project_path: String) {
        let landed = match self.copy_run(&job, &entry, &project_path) {
            Ok(l) => l,
            Err(why) => return job.fail(why),
        };
        let mut result =
            match self.record_landed(&entry, &landed.written, job.origin, ImportBridge::Copy) {
                Ok(r) => r,
                Err(e) => {
                    return job.fail(format!(
                        "{} file(s) were copied into the project but could not be recorded: {}",
                        landed.written.len(),
                        e.message
                    ))
                }
            };
        result["unreachable"] = json!(landed.unreachable);
        result["left"] = json!(landed.left);
        result["guids_kept"] = json!(landed.guids_kept);
        result["guids_reassigned"] = json!(landed.guids_reassigned);
        result["outside"] = json!(landed.outside);
        if let Some(why) = landed.error {
            job.set_result(result);
            return job.fail(why);
        }
        if job.is_cancelled() {
            job.set_result(result);
            job.set_state(JobState::Cancelled);
            tracing::info!(%job.id, written = landed.written.len(), "import copy stopped part-way");
            return;
        }
        job.finish(result);
    }

    /// The copy itself. `Err` refuses the whole run before any file is written.
    fn copy_run(
        &self,
        job: &Job,
        entry: &QueueEntry,
        project_path: &str,
    ) -> Result<Landed, String> {
        let root = Path::new(project_path).canonicalize().map_err(|e| {
            format!("the project folder {project_path} is not available ({e}) — nothing was copied")
        })?;
        // With no roots the fence admits everything: an unreadable list refuses the run.
        let roots = self
            .with_reader(|cat| Ok(cat.source_roots()))
            .map_err(|e| e.message)?
            .map_err(|e| {
                format!("the library's source roots could not be read ({e}) — nothing was copied")
            })?;
        let originals = crate::sandbox::originals(roots, &self.unity_cache_roots());
        let sub = entry
            .dest_subfolder
            .as_deref()
            .filter(|d| !d.is_empty())
            .unwrap_or(DEFAULT_SUBFOLDER)
            .replace('\\', "/");
        let folder = format!("Assets/{}", sub.trim_end_matches('/'));
        if !lodestash_core::types::is_plain_relative_path(&folder) {
            return Err(format!("{folder:?} is not a folder inside the project"));
        }
        let dir = fenced_dir(&root, &folder, &originals)?;
        let rows = self
            .with_reader(|cat| cat.asset_summaries(&entry.asset_ids).map_err(core_err))
            .map_err(|e| e.message)?;

        // What each copy to overwrite was when written: judged again just before it is replaced.
        let recorded: Vec<(i64, String, Option<crate::written::Fingerprint>)> =
            if entry.replace.is_empty() {
                Vec::new()
            } else {
                let ids: Vec<i64> = entry.replace.iter().map(|(id, _)| *id).collect();
                self.with_reader(|cat| {
                    cat.project_import_written(&ids, entry.project_id)
                        .map_err(core_err)
                })
                .map_err(|e| e.message)?
            };

        job.set_total(entry.asset_ids.len() as u64);
        let mut landed = Landed::default();
        let mut taken: HashSet<String> = HashSet::new();

        // Each file's own `.meta`, and the GUIDs already in the project — read once, before the
        // first write; skipped when nothing could carry or name a GUID (ADR-0040).
        let cancelled = || job.is_cancelled();
        let metas = self.own_metas(&rows, &cancelled);
        let in_project =
            if metas.is_empty() && !rows.iter().any(|r| is_unity_yaml(&file_name_for(r))) {
                ProjectGuids {
                    complete: true,
                    ..Default::default()
                }
            } else {
                scan_project(&root, &cancelled)
            };
        // GUIDs this run's `.meta` files gave their copies.
        let mut carried: HashSet<String> = HashSet::new();
        let mut copied: Vec<Copied> = Vec::new();

        for &id in &entry.asset_ids {
            if job.is_cancelled() {
                break;
            }
            let Some(row) = rows.iter().find(|r| r.id == id) else {
                landed.unreachable += 1;
                job.advance();
                continue;
            };
            let src = match self.import_source(row) {
                Ok(p) => p,
                Err(e) => {
                    tracing::info!(asset_id = id, code = %e.code, "import copy: the source cannot be read");
                    landed.unreachable += 1;
                    job.advance();
                    continue;
                }
            };
            let (target, dest_path, replacing) = match entry.replace.iter().find(|(r, _)| *r == id)
            {
                Some((_, dest)) => match (
                    replaceable(&root, dest, &originals),
                    recorded
                        .iter()
                        .find(|(r, at, _)| *r == id && at == dest)
                        .and_then(|(_, _, fp)| fp.clone()),
                ) {
                    (Some(abs), Some(fp)) => (abs, dest.clone(), Some(fp)),
                    _ => {
                        tracing::warn!(asset_id = id, %dest, "import copy: the copy to overwrite no longer passes the fence; left");
                        landed.left += 1;
                        job.advance();
                        continue;
                    }
                },
                None => {
                    let Some(name) = free_name(&dir, &safe_name(&file_name_for(row)), &mut taken)
                    else {
                        landed.error = Some(format!("no free name for {} in {folder}", row.name));
                        break;
                    };
                    // Its `.meta`'s name is this run's too: `free_name` checked it is free.
                    taken.insert(format!("{name}.meta").to_lowercase());
                    (dir.join(&name), format!("{folder}/{name}"), None)
                }
            };
            let written = fs::File::open(&src)
                .and_then(|mut from| write_atomically(&mut from, &target, replacing.as_ref()));
            let file_written = match written {
                Ok(Some(fp)) => fp,
                Ok(None) => {
                    tracing::info!(asset_id = id, %dest_path, "import copy: the copy to overwrite changed since it was written; left");
                    landed.left += 1;
                    job.advance();
                    continue;
                }
                Err(e) => {
                    landed.error = Some(format!(
                        "{dest_path} could not be written ({e}); {} file(s) copied before it are recorded",
                        landed.written.len()
                    ));
                    break;
                }
            };
            let replacing = replacing.is_some();
            let meta_path = PathBuf::from(format!("{}.meta", target.display()));
            let own = metas.get(&id);
            let mut meta_written = None;
            let unity_guid = if replacing {
                // An overwritten copy keeps the `.meta` it has, and with it its GUID.
                guid_at(&meta_path)
            } else if let Some(own) = own {
                let free = in_project.complete
                    && !in_project.guids.contains(&own.guid)
                    && !carried.contains(&own.guid);
                let kept = free
                    && match write_atomically(&mut own.bytes.as_slice(), &meta_path, None) {
                        Ok(fp) => {
                            meta_written = fp;
                            true
                        }
                        Err(e) => {
                            tracing::warn!(asset_id = id, %e, "import copy: the file's .meta could not be written; Unity gives it a new GUID");
                            false
                        }
                    };
                if kept {
                    carried.insert(own.guid.clone());
                    landed.guids_kept += 1;
                    Some(own.guid.clone())
                } else {
                    landed.guids_reassigned += 1;
                    None
                }
            } else {
                // No `.meta` to carry: Unity assigns the GUID when it imports the file.
                None
            };
            // Its `.meta` naming itself is no reference, carried or not.
            copied.push(Copied {
                src: src.clone(),
                name: dest_path.rsplit('/').next().unwrap_or_default().to_string(),
                guid: unity_guid.clone().or_else(|| own.map(|m| m.guid.clone())),
                meta: own.filter(|_| !replacing).map(|m| m.bytes.clone()),
            });
            landed.written.push(LandedFile {
                ack: AckAsset {
                    asset_id: id,
                    dest_path,
                    unity_guid,
                },
                written: Some(file_written),
                meta_written,
            });
            job.advance();
        }
        let mut answers = in_project.guids;
        answers.extend(carried);
        landed.outside = unanswered(&copied, &answers);
        Ok(landed)
    }
}

/// `path` resolves (it exists) inside `root` and outside every original.
fn admitted(path: &Path, root: &Path, originals: &[PathBuf]) -> Result<PathBuf, String> {
    let shown = shown(path);
    let real = path
        .canonicalize()
        .map_err(|e| format!("{shown} cannot be resolved ({e}) — nothing was copied"))?;
    // The originals first: a link into a library is said as that, wherever the library is.
    if crate::sandbox::inside_any(&real, originals) {
        return Err(format!(
            "{shown} is inside a library source root or the Unity Asset Store cache — Lodestash \
             never writes there; nothing was copied"
        ));
    }
    if !real.starts_with(root) {
        return Err(format!(
            "{shown} leads out of the project — nothing was copied"
        ));
    }
    Ok(real)
}

/// A path as the person would write it: without Windows' `\\?\` verbatim prefix.
fn shown(path: &Path) -> String {
    let s = path.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}

/// The project's `folder` (`Assets/…`), made where missing, one level at a time: each level is
/// judged where it resolves **before** anything is created in it, so a link that leads out of the
/// project, or into a library or the Asset Store cache, refuses the run with nothing made there.
fn fenced_dir(root: &Path, folder: &str, originals: &[PathBuf]) -> Result<PathBuf, String> {
    let mut at = admitted(root, root, originals)?;
    for part in folder.split('/') {
        let next = at.join(part);
        match fs::symlink_metadata(&next) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::create_dir(&next) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("{} could not be made ({e})", shown(&next))),
            },
            Err(e) => return Err(format!("{} cannot be read ({e})", shown(&next))),
        }
        at = admitted(&next, root, originals)?;
        if !at.is_dir() {
            return Err(format!("{} is not a folder", shown(&next)));
        }
    }
    Ok(at)
}

/// The copy an overwrite replaces, if it still passes the fence `Engine::standing` applied: its
/// recorded path resolves (through its real parent) inside the project, to a regular file — not a
/// link — outside every original.
fn replaceable(root: &Path, recorded: &str, originals: &[PathBuf]) -> Option<PathBuf> {
    let ProjectFile::Delete(abs) = project_file(root, recorded) else {
        return None;
    };
    let meta = fs::symlink_metadata(&abs).ok()?;
    (meta.file_type().is_file() && !crate::sandbox::inside_any(&abs, originals)).then_some(abs)
}

/// A file name that stays one name in the folder: path separators and characters Windows
/// refuses become `_`; an empty or dot-only name becomes `asset`.
pub(super) fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
        "asset".into()
    } else {
        cleaned
    }
}

/// Something — a file, a folder or a link — answers to `path`, or it cannot be told.
fn occupied(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

/// The first of `name`, `<stem> 1<.ext>`, `<stem> 2<.ext>`, … that nothing in `dir` answers to
/// (nor its `.meta`, which Unity would otherwise pair with the new file), and this run has not
/// used — compared without case, as Windows and Unity do.
pub(super) fn free_name(dir: &Path, name: &str, taken: &mut HashSet<String>) -> Option<String> {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    // Names already in the folder, without case: a Unity project moves between case-insensitive
    // (Windows, macOS) and case-sensitive file systems, so `rock.FBX` beside `Rock.fbx` is a
    // collision everywhere, not only where the file system says so.
    let present: HashSet<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .collect()
        })
        .unwrap_or_default();
    (0..=MAX_SUFFIX)
        .map(|n| {
            if n == 0 {
                name.to_string()
            } else {
                format!("{stem} {n}{ext}")
            }
        })
        .find(|candidate| {
            let lower = candidate.to_lowercase();
            !taken.contains(&lower)
                && !present.contains(&lower)
                && !present.contains(&format!("{lower}.meta"))
                && !occupied(&dir.join(candidate))
                && !occupied(&dir.join(format!("{candidate}.meta")))
        })
        .inspect(|chosen| {
            taken.insert(chosen.to_lowercase());
        })
}

/// Write what `from` reads (a source file, or a `.meta`'s bytes) to `target` through a temp file
/// beside it: written whole and synced, then moved into place. A new file never replaces one that
/// appeared meanwhile (a hard link, which refuses an existing name, or a rename after a last look
/// where links are not supported). `replacing` names what the copy being overwritten was when
/// Lodestash wrote it: the copy is judged against it **after** the temp file is written, just
/// before the rename — the narrowest window there is — and only an unchanged copy is renamed over
/// (the rename replaces the entry itself and never follows a link); a changed one is left and the
/// answer is `Ok(None)` (ADR-0046). Otherwise the answer is what was written. On any failure, and
/// on `Ok(None)`, the temp file is removed.
///
/// The replaced copy is not sent to the recycle bin first: that is a second move, so the name
/// would stand empty between the two — long enough for Unity to delete the copy's `.meta`, and
/// with it the GUID every reference uses — and the copy is proven to be Lodestash's own bytes,
/// whose original is still in the library (ADR-0046).
pub(super) fn write_atomically(
    from: &mut dyn io::Read,
    target: &Path,
    replacing: Option<&crate::written::Fingerprint>,
) -> io::Result<Option<crate::written::Fingerprint>> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no file name"));
    };
    // A dot-name: Unity skips it, should the editor refresh mid-copy.
    let tmp = dir.join(format!(
        ".{}.{}.lodestash-tmp",
        name.to_string_lossy(),
        uuid::Uuid::new_v4().simple()
    ));
    let written = (|| {
        let mut to = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let mut from = crate::written::Hashing::new(from);
        io::copy(&mut from, &mut to)?;
        to.sync_all()?;
        drop(to);
        let wrote = from.finish();
        if let Some(recorded) = replacing {
            let replaced = replace_unchanged(target, recorded, || fs::rename(&tmp, target))?;
            return Ok(replaced.then_some(wrote));
        }
        match fs::hard_link(&tmp, target) {
            Ok(()) => {
                let _ = fs::remove_file(&tmp);
                Ok(Some(wrote))
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
            Err(_) if occupied(target) => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a file appeared at the destination",
            )),
            Err(_) => fs::rename(&tmp, target).map(|()| Some(wrote)),
        }
    })();
    if !matches!(written, Ok(Some(_))) {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// How often, and how far apart, a rename refused because another process holds the copy is tried
/// again: a scanner or the Unity editor lets go within this, or the overwrite is an error.
const RENAME_TRIES: u32 = 20;
const RENAME_PAUSE: std::time::Duration = std::time::Duration::from_millis(50);

/// Run `rename` over `target` while it still matches `recorded`; `false` when it does not. The
/// copy is judged before **every** attempt, so one changed during a wait is left (ADR-0046).
fn replace_unchanged(
    target: &Path,
    recorded: &crate::written::Fingerprint,
    mut rename: impl FnMut() -> io::Result<()>,
) -> io::Result<bool> {
    let mut tries = 1;
    loop {
        let unchanged = crate::written::judge(target, Some(recorded))
            .is_ok_and(|v| v == crate::written::Verdict::Unchanged);
        if !unchanged {
            return Ok(false);
        }
        match rename() {
            Ok(()) => return Ok(true),
            Err(e) if tries < RENAME_TRIES && held_open(&e) => {
                tries += 1;
                std::thread::sleep(RENAME_PAUSE);
            }
            Err(e) => return Err(e),
        }
    }
}

/// Whether Windows refused a rename as it does while another process has the file open:
/// `ERROR_ACCESS_DENIED` (what a held rename target answers) or `ERROR_SHARING_VIOLATION`.
/// Elsewhere an open file never refuses a rename.
fn held_open(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_name_skips_files_links_metas_and_this_runs_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::write(d.join("Rock.fbx"), "theirs").unwrap();
        fs::write(d.join("Rock 1.fbx.meta"), "an orphan sidecar").unwrap();
        let mut taken = HashSet::new();
        assert_eq!(
            free_name(d, "Rock.fbx", &mut taken).as_deref(),
            Some("Rock 2.fbx")
        );
        assert_eq!(
            free_name(d, "rock.FBX", &mut taken).as_deref(),
            Some("rock 3.FBX"),
            "this run's names count, without case"
        );
        assert_eq!(free_name(d, "Fresh", &mut taken).as_deref(), Some("Fresh"));
        assert_eq!(
            free_name(d, ".hidden", &mut taken).as_deref(),
            Some(".hidden")
        );
    }

    #[test]
    fn a_name_stays_one_name() {
        assert_eq!(safe_name("a/b\\c:d"), "a_b_c_d");
        assert_eq!(safe_name(".."), "asset");
        assert_eq!(safe_name("  "), "asset");
        assert_eq!(safe_name("Beaver.fbx"), "Beaver.fbx");
    }

    #[test]
    fn an_atomic_write_never_replaces_a_file_that_is_there_unless_told() {
        let dir = tempfile::tempdir().unwrap();
        let src = b"new".as_slice();
        let target = dir.path().join("t.bin");
        fs::write(&target, "ours").unwrap();
        let ours = crate::written::of_bytes(b"ours");
        assert!(write_atomically(&mut { src }, &target, None).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "ours");
        // Changed since it was written: left, the temp file gone (ADR-0046).
        fs::write(&target, "ours, edited").unwrap();
        assert_eq!(
            write_atomically(&mut { src }, &target, Some(&ours)).unwrap(),
            None
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), "ours, edited");
        // Still as written: replaced, and the answer is what was written.
        fs::write(&target, "ours").unwrap();
        assert_eq!(
            write_atomically(&mut { src }, &target, Some(&ours)).unwrap(),
            Some(crate::written::of_bytes(b"new"))
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        let fresh = dir.path().join("fresh.bin");
        assert_eq!(
            write_atomically(&mut { src }, &fresh, None).unwrap(),
            Some(crate::written::of_bytes(b"new"))
        );
        assert_eq!(fs::read_to_string(&fresh).unwrap(), "new");
        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".lodestash-tmp"))
            .collect();
        assert!(left.is_empty(), "temp files left: {left:?}");
    }

    /// The wait for a reader is a window in which the person can save: the next attempt looks again.
    #[cfg(windows)]
    #[test]
    fn a_copy_changed_while_an_overwrite_waits_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("t.bin");
        fs::write(&target, "ours").unwrap();
        let mut tries = 0;
        let replaced = replace_unchanged(&target, &crate::written::of_bytes(b"ours"), || {
            tries += 1;
            fs::write(&target, "ours, edited").unwrap();
            Err(io::Error::from_raw_os_error(32))
        });
        assert!(!replaced.unwrap());
        assert_eq!(tries, 1);
    }

    /// A scanner or Unity holding the copy open, without sharing its deletion, refuses the rename
    /// until it lets go (R27).
    #[cfg(windows)]
    #[test]
    fn an_overwrite_outwaits_a_reader() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("t.bin");
        let ours = crate::written::of_bytes(b"ours");
        let hold = || {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&target)
                .unwrap()
        };

        // Let go of shortly after: replaced.
        fs::write(&target, "ours").unwrap();
        let held = hold();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(held);
        });
        let wrote = write_atomically(&mut b"new".as_slice(), &target, Some(&ours));
        reader.join().unwrap();
        assert_eq!(wrote.unwrap(), Some(crate::written::of_bytes(b"new")));
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");

        // Never let go of: refused, and the copy is as it was.
        fs::write(&target, "ours").unwrap();
        let held = hold();
        assert!(write_atomically(&mut b"new".as_slice(), &target, Some(&ours)).is_err());
        drop(held);
        assert_eq!(fs::read_to_string(&target).unwrap(), "ours");
    }
}
