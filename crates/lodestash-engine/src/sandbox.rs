//! The export sandbox (ENGINE-API §2 `export_asset`, FEATURES §7.1): where the app may write
//! copies of a user's assets, and therefore where undoing an export may delete them.
//!
//! One rule, two callers: the API checks a destination before an export job exists, and the
//! writer re-checks it before undo deletes anything (the destination may since have become a
//! library source). It lives in the engine so the writer does not depend on the HTTP crate
//! (v2 spec §3); `lodestash_api::export` re-exports it.

use std::path::{Component, Path, PathBuf};

/// Why a destination was refused. These map to ENGINE-API §4 error codes.
#[derive(Debug, PartialEq, Eq)]
pub enum SandboxError {
    /// A relative path, or one containing `..`.
    Traversal,
    /// Inside a library source root — exporting there would write into the user's own asset
    /// folders, which the non-destructive invariant forbids.
    InsideLibrary,
    /// Inside the Unity Asset Store cache (V2-S1) — the same `forbidden_destination`, named for
    /// what the folder is: the cache is not a library, and saying so sends the person to the
    /// right place (designs 9 B1). Only the resolved check meets it; [`check_dest`] knows no
    /// cache.
    InsideAssetStoreCache,
    /// The source roots could not be read, so "inside a library source root" cannot be answered.
    /// Refused: [`check_dest`] with no roots admits every folder, the library's own included.
    RootsUnknown,
}

impl SandboxError {
    pub fn code(&self) -> &'static str {
        match self {
            SandboxError::Traversal => "path_traversal",
            SandboxError::InsideLibrary | SandboxError::InsideAssetStoreCache => {
                "forbidden_destination"
            }
            SandboxError::RootsUnknown => lodestash_protocol::codes::UNAVAILABLE,
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            SandboxError::Traversal => "dest_path must be absolute and free of '..'.",
            SandboxError::InsideLibrary => {
                "dest_path is inside a library source root; exports must go elsewhere."
            }
            SandboxError::InsideAssetStoreCache => {
                "dest_path is inside the Unity Asset Store cache; exports must go elsewhere."
            }
            SandboxError::RootsUnknown => {
                "the library's source roots could not be read, so the destination cannot be \
                 checked against them; nothing was exported."
            }
        }
    }
}

/// [`check_dest`] against roots that may not have been readable — what a caller holding a
/// `Result` from the catalog uses, so an unreadable root list can never become an empty one.
pub fn check_dest_against<E: std::fmt::Display>(
    dest: &str,
    source_roots: Result<Vec<String>, E>,
) -> Result<PathBuf, SandboxError> {
    let roots = source_roots.map_err(|e| {
        tracing::warn!(%e, "export sandbox: the source roots could not be read; refusing");
        SandboxError::RootsUnknown
    })?;
    check_dest(dest, &roots)
}

/// Validate a destination *before* any job exists. Lexical only — the path need not exist yet,
/// and we refuse `..` outright rather than trying to resolve it.
pub fn check_dest(dest: &str, source_roots: &[String]) -> Result<PathBuf, SandboxError> {
    let path = Path::new(dest);
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(SandboxError::Traversal);
    }
    let normal = normalize(path);
    for root in source_roots {
        let root = normalize(Path::new(root));
        let root = root.trim_end_matches('/');
        // Compare on path boundaries: `C:/library_exports` is not inside `C:/lib`.
        if normal == root || normal.starts_with(&format!("{root}/")) {
            return Err(SandboxError::InsideLibrary);
        }
    }
    Ok(path.to_path_buf())
}

/// `path` is in or under one of `roots` — the **originals fence** every engine write or delete
/// inside a Unity project or an export folder holds to (the non-destructive invariant): an import's
/// overwrite (`Engine::standing`), a Level 1 copy into a project (`ops/file_copy.rs`), batch undo
/// of an import, and undo of an export. `roots` are the
/// library source roots and the Unity Asset Store cache.
///
/// A root that resolves is compared resolved (so a link or an `8.3` name cannot hide the file in
/// it) — `path` must then be resolved too, at least through its parent; one that does not resolve
/// is compared by its spelling, separators and case folded — a root that is not there may still be
/// spelt over the file.
pub(crate) fn inside_any(path: &Path, roots: &[PathBuf]) -> bool {
    let spelt = |p: &Path| {
        let s = normalize(p);
        let s = s.strip_prefix("//?/").map(str::to_string).unwrap_or(s);
        s.trim_end_matches('/').to_string()
    };
    let file = spelt(path);
    roots.iter().any(|root| {
        if let Ok(real) = root.canonicalize() {
            if path.starts_with(&real) {
                return true;
            }
        }
        let root = spelt(root);
        !root.is_empty() && (file == root || file.starts_with(&format!("{root}/")))
    })
}

/// `path` as it resolves: its longest existing prefix canonicalised, the rest (not created yet)
/// appended — so a destination an export will create under a link is judged where it will land.
pub(crate) fn resolved(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = at.canonicalize() {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                at = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// The roots [`inside_any`] fences: every library source root, then the Asset Store cache's.
pub(crate) fn originals(source_roots: Vec<String>, cache_roots: &[PathBuf]) -> Vec<PathBuf> {
    source_roots
        .into_iter()
        .map(PathBuf::from)
        .chain(cache_roots.iter().cloned())
        .collect()
}

/// Lowercased, forward-slashed form for prefix comparison. Windows paths are case-insensitive and
/// arrive with either separator, so `G:\Lib` and `g:/lib/sub` must compare as the same tree.
fn normalize(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sandbox has exactly two jobs: no traversal, and never inside the library. Windows only:
    /// `G:/…` is not an absolute path anywhere else (the Unix twin is below).
    #[cfg(windows)]
    #[test]
    fn dest_sandbox_admits_only_absolute_paths_outside_every_source_root() {
        let roots = vec!["G:/Game_Assets/Synty".to_string(), "C:\\lib".to_string()];

        assert!(check_dest("G:/exports/rocks", &roots).is_ok());
        assert!(check_dest("D:/anywhere", &roots).is_ok());

        assert_eq!(
            check_dest("exports/rocks", &roots).unwrap_err(),
            SandboxError::Traversal,
            "relative"
        );
        assert_eq!(
            check_dest("G:/exports/../../Windows", &roots).unwrap_err(),
            SandboxError::Traversal,
            "climbing out"
        );
        assert_eq!(
            check_dest("G:/Game_Assets/Synty/Models", &roots).unwrap_err(),
            SandboxError::InsideLibrary,
            "under a source root"
        );
        assert_eq!(
            check_dest("g:\\game_assets\\synty", &roots).unwrap_err(),
            SandboxError::InsideLibrary,
            "same root, other case and separator"
        );
        assert_eq!(
            check_dest("c:/lib/sub", &roots).unwrap_err(),
            SandboxError::InsideLibrary
        );
        // A sibling directory whose name merely starts with a root's name is fine.
        assert!(check_dest("C:/library_exports", &roots).is_ok());
    }

    /// The same two jobs on Unix paths.
    #[cfg(not(windows))]
    #[test]
    fn dest_sandbox_admits_only_absolute_paths_outside_every_source_root_on_unix() {
        let roots = vec!["/assets/Synty".to_string(), "/lib/".to_string()];

        assert!(check_dest("/exports/rocks", &roots).is_ok());
        assert_eq!(
            check_dest("exports/rocks", &roots).unwrap_err(),
            SandboxError::Traversal,
            "relative"
        );
        assert_eq!(
            check_dest("/exports/../../etc", &roots).unwrap_err(),
            SandboxError::Traversal,
            "climbing out"
        );
        assert_eq!(
            check_dest("/assets/Synty/Models", &roots).unwrap_err(),
            SandboxError::InsideLibrary,
            "under a source root"
        );
        assert_eq!(
            check_dest("/lib/sub", &roots).unwrap_err(),
            SandboxError::InsideLibrary,
            "a root written with a trailing slash"
        );
        // A sibling directory whose name merely starts with a root's name is fine.
        assert!(check_dest("/library_exports", &roots).is_ok());
    }
}
