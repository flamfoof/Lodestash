//! Drag-in (UI-SPEC §0.6, DESIGN-GUIDELINES §7 "Drag & drop"): files and folders dropped on the
//! app's window, handed to the engine by the desktop shell.
//!
//! **Paths come from the shell, never from a request.** The window is a browser of the engine's
//! own server with no IPC (ADR-0021), and a DOM drop gives a page a `File` with no path. So the
//! shell hears the window's own drag-and-drop events and calls [`Engine::drag_over`] and
//! [`Engine::take_drop`]; the UI hears that something happened on the change feed (a `drop`
//! event, the UI session's only — never a path), reads the drop with `dropped_paths` and answers
//! it with `answer_drop`. Both are `Ui` operations of the desktop seam: an engine with no shell
//! attached — a window-less process under a `LODESTASH_*` override, a test — has no drops and
//! answers them `503 unavailable` (ENGINE-API §1 "Who acts on the desktop").
//!
//! **What a drop means** (UI-SPEC §0.6). A folder that is no library and overlaps none becomes a
//! library, in place, through the same scan as `add_source` — nothing is copied, moved or
//! written beside the originals. Everything else is said and left alone: a folder that is a
//! library already, sits inside one or holds one (it would list those assets twice), a file (a
//! library is a folder), and a path that is gone. Nothing is added until the person answers.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::lock;
use crate::Engine;

/// How many dropped paths a drop keeps; the rest are counted (`DroppedSet.more`) and never added.
pub const DROP_LIMIT: usize = 64;

/// What the change feed tells the UI session about the window's drag-in: whether a drag is over
/// it, and the id of the drop waiting for an answer. Never a path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DropSignal {
    pub over: bool,
    pub pending: Option<u64>,
}

struct Dropped {
    id: u64,
    paths: Vec<PathBuf>,
    more: usize,
}

/// The engine's drag-in state.
pub(crate) struct Drops {
    signal: tokio::sync::watch::Sender<DropSignal>,
    pending: Mutex<Option<Dropped>>,
    next: AtomicU64,
}

impl Default for Drops {
    fn default() -> Self {
        Self {
            signal: tokio::sync::watch::Sender::new(DropSignal::default()),
            pending: Mutex::new(None),
            next: AtomicU64::new(1),
        }
    }
}

/// `path` as comparable components: on Windows, case does not tell two paths apart.
fn key(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| {
            let text = c.as_os_str().to_string_lossy();
            if cfg!(windows) {
                text.to_lowercase()
            } else {
                text.into_owned()
            }
        })
        .collect()
}

/// What adding `path` would do, given the libraries `(name, root)` there are — and the library
/// the verdict names, if any.
pub(crate) fn verdict(
    path: &Path,
    libraries: &[(String, PathBuf)],
) -> (DropVerdict, Option<String>) {
    if !path.is_absolute() {
        return (DropVerdict::Missing, None);
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return (DropVerdict::Missing, None);
    };
    if meta.is_file() {
        return (DropVerdict::File, None);
    }
    if !meta.is_dir() {
        return (DropVerdict::Missing, None);
    }
    let dropped = key(path);
    // The exact library first, then the one it sits in, then one it holds.
    let mut found: Option<(DropVerdict, &String)> = None;
    for (name, root) in libraries {
        let root = key(root);
        let at = if root == dropped {
            DropVerdict::Library
        } else if dropped.starts_with(&root) {
            DropVerdict::Inside
        } else if root.starts_with(&dropped) {
            DropVerdict::Contains
        } else {
            continue;
        };
        let rank = |v: DropVerdict| match v {
            DropVerdict::Library => 0,
            DropVerdict::Inside => 1,
            _ => 2,
        };
        if found.is_none_or(|(v, _)| rank(at) < rank(v)) {
            found = Some((at, name));
        }
    }
    match found {
        Some((v, name)) => (v, Some(name.clone())),
        None => (DropVerdict::Add, None),
    }
}

impl Engine {
    fn drops(&self) -> &Drops {
        &self.agents().drops
    }

    /// The shell: files or folders are dragged over the window (`true`), or left it (`false`).
    pub fn drag_over(&self, over: bool) {
        self.drops().signal.send_if_modified(|s| {
            let changed = s.over != over;
            s.over = over;
            changed
        });
    }

    /// The shell: `paths` were dropped on the window. They wait for the person's answer
    /// (`answer_drop`), replacing a drop not answered yet. An engine with no desktop attached
    /// takes none — a drop is the desktop's, like its dialogs.
    pub fn take_drop(&self, paths: Vec<PathBuf>) {
        if self.desktop().is_err() {
            tracing::warn!("a drop reached an engine with no desktop attached; ignored");
            return;
        }
        let drops = self.drops();
        if paths.is_empty() {
            return self.drag_over(false);
        }
        let id = drops.next.fetch_add(1, Ordering::Relaxed);
        let more = paths.len().saturating_sub(DROP_LIMIT);
        let paths: Vec<PathBuf> = paths.into_iter().take(DROP_LIMIT).collect();
        tracing::info!(
            id,
            dropped = paths.len() + more,
            "paths dropped on the window"
        );
        *lock(&drops.pending) = Some(Dropped { id, paths, more });
        drops.signal.send_replace(DropSignal {
            over: false,
            pending: Some(id),
        });
    }

    /// The feed's view of the drag-in (the UI session's only).
    pub fn drop_signal(&self) -> tokio::sync::watch::Receiver<DropSignal> {
        self.drops().signal.subscribe()
    }

    /// The libraries a drop is compared with: name and root.
    fn library_roots(&self) -> Result<Vec<(String, PathBuf)>, ApiError> {
        Ok(self
            .source_infos()?
            .into_iter()
            .map(|s| (s.name, PathBuf::from(s.root_path)))
            .collect())
    }

    /// `dropped_paths`.
    pub(crate) fn drop_state(&self) -> Result<DropState, ApiError> {
        self.desktop()?;
        let over = self.drops().signal.borrow().over;
        let pending = lock(&self.drops().pending)
            .as_ref()
            .map(|d| (d.id, d.paths.clone(), d.more));
        let Some((id, paths, more)) = pending else {
            return Ok(DropState { over, drop: None });
        };
        let libraries = self.library_roots()?;
        let items = paths
            .iter()
            .map(|p| {
                let (verdict, library) = verdict(p, &libraries);
                DroppedItem {
                    path: p.to_string_lossy().into_owned(),
                    verdict,
                    library,
                }
            })
            .collect();
        Ok(DropState {
            over,
            drop: Some(DroppedSet { id, items, more }),
        })
    }

    /// `answer_drop`: the folders whose verdict is still `add` — judged again now, not when they
    /// were listed — become libraries through `add_source`'s scan; the drop is forgotten either
    /// way. A drop that was answered or replaced is `409 conflict`, and nothing is added.
    pub(crate) fn answer_dropped(&self, args: AnswerDropArgs) -> Result<DropAnswer, ApiError> {
        self.desktop()?;
        let drops = self.drops();
        let taken = {
            let mut pending = lock(&drops.pending);
            match pending.as_ref() {
                Some(d) if d.id == args.id => pending.take(),
                _ => None,
            }
        };
        let Some(dropped) = taken else {
            return Err(ApiError::new(
                codes::CONFLICT,
                "that drop was answered already, or another drop replaced it",
            ));
        };
        drops.signal.send_if_modified(|s| {
            let changed = s.pending.is_some();
            s.pending = None;
            changed
        });
        if !args.add {
            return Ok(DropAnswer { jobs: Vec::new() });
        }
        let libraries = self.library_roots()?;
        let mut jobs = Vec::new();
        for path in &dropped.paths {
            if verdict(path, &libraries).0 != DropVerdict::Add {
                continue;
            }
            jobs.push(self.add_source(&path.to_string_lossy())?);
        }
        Ok(DropAnswer { jobs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn libs(root: &Path) -> Vec<(String, PathBuf)> {
        vec![("Synty".into(), root.join("Synty"))]
    }

    /// Every verdict, from real folders: only a folder that overlaps no library is added.
    #[test]
    fn a_dropped_path_is_judged_against_the_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for d in ["Synty/Props", "New", "Parent"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("rock.png"), b"x").unwrap();
        let mut libraries = libs(root);
        libraries.push(("Inner".into(), root.join("Parent").join("Inner")));
        let at = |p: PathBuf| verdict(&p, &libraries);
        assert_eq!(at(root.join("New")), (DropVerdict::Add, None));
        assert_eq!(
            at(root.join("Synty")),
            (DropVerdict::Library, Some("Synty".into()))
        );
        assert_eq!(
            at(root.join("Synty/Props")),
            (DropVerdict::Inside, Some("Synty".into()))
        );
        assert_eq!(
            at(root.join("Parent")),
            (DropVerdict::Contains, Some("Inner".into()))
        );
        assert_eq!(at(root.join("rock.png")), (DropVerdict::File, None));
        assert_eq!(at(root.join("gone")), (DropVerdict::Missing, None));
        assert_eq!(at(PathBuf::from("relative")), (DropVerdict::Missing, None));
        // A sibling whose name starts with a library's is not inside it.
        std::fs::create_dir_all(root.join("SyntyExtra")).unwrap();
        assert_eq!(at(root.join("SyntyExtra")), (DropVerdict::Add, None));
    }

    /// Windows does not tell `C:\Lib` from `c:\lib`: neither may the overlap check.
    #[cfg(windows)]
    #[test]
    fn case_does_not_hide_an_overlap_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Synty").join("Props")).unwrap();
        let upper = PathBuf::from(dir.path().to_string_lossy().to_uppercase());
        let (v, lib) = verdict(&upper.join("SYNTY").join("PROPS"), &libs(dir.path()));
        assert_eq!((v, lib.as_deref()), (DropVerdict::Inside, Some("Synty")));
    }
}
