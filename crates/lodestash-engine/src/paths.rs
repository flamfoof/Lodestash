//! Where Lodestash keeps things on disk.
//!
//! Split out of `app.rs` (B1): the cache/catalog/model locations are shared by the GUI, the
//! `--mcp` stdio server and the drains, and none of them is a rendering concern.

use std::path::{Path, PathBuf};

/// The file `rel` under `root`, spelled the way this platform spells paths.
///
/// The catalog stores relative paths `/`-separated on every platform (DATA-MODEL §2), and
/// `Path::join` appends one as it is — so on Windows a library at `D:\Lib` and `sub/pine.png`
/// became `D:\Lib\sub/pine.png`: one file, two separators, in every place a path is shown or
/// copied. Joining segment by segment gives the platform's own separator throughout. A segment
/// is never interpreted: `..` stays `..` for the fences that refuse it.
pub fn under(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    // A backslash separates only where the platform says so; elsewhere it is a legal name.
    let separates = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    for segment in rel.split(separates).filter(|s| !s.is_empty()) {
        path.push(segment);
    }
    path
}

/// Default cache locations, shared by the GUI and the `--mcp` entry point.
pub fn default_cache_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
    (
        dirs::cache_dir().map(|d| d.join("Lodestash").join("thumbs")),
        dirs::cache_dir().map(|d| d.join("Lodestash").join("workspace")),
    )
}

/// The locations one user's Lodestash is given by the OS — what
/// [`crate::EngineConfig::for_catalog`] lays a catalog out against. A value, so a test can stand
/// one up under a temp dir instead of reading the machine's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    /// The catalog the app opens when `LODESTASH_CATALOG` names no other.
    pub default_catalog: PathBuf,
    /// Where `config.json` lives.
    pub config_dir: PathBuf,
    /// The preview cache. Shared by every catalog: everything in it regenerates.
    pub cache_dir: PathBuf,
    /// The **default catalog's** extraction workspace. No other catalog uses it
    /// ([`workspace_for`]).
    pub workspace_dir: PathBuf,
}

/// The config directory to use instead of the OS one — a spawned-process test, the web gate.
/// Such a config is private: its cloud key rests in its own file, never in the OS credential
/// store ([`AppDirs::private_config`]).
pub const CONFIG_DIR_ENV: &str = "LODESTASH_CONFIG_DIR";
/// The preview cache to use instead of the OS one, for the same callers.
pub const CACHE_DIR_ENV: &str = "LODESTASH_CACHE_DIR";

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

impl AppDirs {
    /// This machine's — or, where `LODESTASH_CONFIG_DIR` / `LODESTASH_CACHE_DIR` name others,
    /// those. `None` when the OS reports no data, config or cache directory.
    pub fn os() -> Option<Self> {
        let (cache, workspace) = default_cache_dirs();
        let config_dir = match env_dir(CONFIG_DIR_ENV) {
            Some(dir) => dir,
            None => crate::config::config_file_path()?.parent()?.to_path_buf(),
        };
        let cache_dir = match env_dir(CACHE_DIR_ENV) {
            Some(dir) => dir,
            None => cache?,
        };
        Some(Self {
            default_catalog: default_catalog_path()?,
            config_dir,
            cache_dir,
            workspace_dir: workspace?,
        })
    }

    /// Is the config somewhere `LODESTASH_CONFIG_DIR` put it? Then it is not the app's own, and
    /// nothing it holds goes near the user's credential store.
    pub fn private_config() -> bool {
        env_dir(CONFIG_DIR_ENV).is_some()
    }
}

/// `<data>/Lodestash/catalog.db` — the catalog the app opens when it is told no other. Nothing is
/// created here; [`catalog_db_path`] makes the folder when this is the one it answers.
pub fn default_catalog_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("Lodestash").join("catalog.db"))
}

/// Where `catalog` keeps the payloads it extracts from packs.
///
/// The workspace is swept by what **one** catalog references (`storage::plan_reclaim`), so two
/// catalogs in one folder each see the other's files as unreferenced and Reclaim deletes them —
/// which is what `<cache>/Lodestash/workspace` for every catalog amounted to. The default catalog
/// keeps that folder, so nothing already extracted moves; any other catalog (`LODESTASH_CATALOG`:
/// a second library, a test fixture) gets `<catalog file>.workspace` beside itself.
pub fn workspace_for(catalog: &Path, dirs: &AppDirs) -> PathBuf {
    if same_file(catalog, &dirs.default_catalog) {
        return dirs.workspace_dir.clone();
    }
    let mut name = catalog.as_os_str().to_owned();
    name.push(".workspace");
    PathBuf::from(name)
}

/// Do two paths name one file? Resolved when both exist; otherwise compared as written — made
/// absolute, and on Windows without regard to case or which separator was typed.
fn same_file(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) {
        return a == b;
    }
    let spelled = |p: &Path| {
        let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let text = abs.to_string_lossy().replace('\\', "/");
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text
        }
    };
    spelled(a) == spelled(b)
}

pub fn catalog_db_path() -> Option<PathBuf> {
    // A catalog somewhere else: an isolated fixture for a spawned-process test, or a second library.
    // Taken as given — nothing is created for it, so a wrong path is a missing catalog, not a new one.
    if let Some(path) = std::env::var_os("LODESTASH_CATALOG") {
        return Some(PathBuf::from(path));
    }
    let dir = dirs::data_dir()?.join("Lodestash");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("catalog.db"))
}

/// Model id recorded with every vector; the query side reads back under the same id. Bump if
/// the encoder changes (old vectors then simply don't match — no collision).
pub const SIGLIP_MODEL_ID: &str = "siglip2-base-patch16-256";

/// Locate the SigLIP towers + tokenizer: `SIGLIP_{VISION,TEXT,TOKENIZER}` env override (dev),
/// else `{vision.onnx,text.onnx,tokenizer.json}` in [`crate::models::siglip_dir`], where the model
/// manager downloads them. `None` unless all three are present — and `None` on an overridden
/// profile that names no models folder, which has no models (`models::models_root_from`).
pub fn siglip_model_paths() -> Option<(PathBuf, PathBuf, PathBuf)> {
    siglip_model_paths_from(|name| std::env::var_os(name), crate::models::siglip_dir())
}

fn siglip_model_paths_from(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    dir: Option<PathBuf>,
) -> Option<(PathBuf, PathBuf, PathBuf)> {
    if let (Some(v), Some(t), Some(k)) = (
        var("SIGLIP_VISION"),
        var("SIGLIP_TEXT"),
        var("SIGLIP_TOKENIZER"),
    ) {
        return Some((PathBuf::from(v), PathBuf::from(t), PathBuf::from(k)));
    }
    let dir = dir?;
    let (v, t, k) = (
        dir.join("vision.onnx"),
        dir.join("text.onnx"),
        dir.join("tokenizer.json"),
    );
    (v.exists() && t.exists() && k.exists()).then_some((v, t, k))
}

#[cfg(test)]
mod siglip_paths_tests {
    use super::*;

    /// Regression (2026-11-22): this lookup read `<data>/Lodestash/models/siglip` directly, so a
    /// process on an overridden profile — every app-gate run — loaded the owner's installed model.
    /// It now asks the models folder, which an overridden profile does not have.
    #[test]
    fn an_overridden_profile_finds_no_siglip_model() {
        let profile =
            |name: &str| (name == "LODESTASH_CATALOG").then(|| std::ffi::OsString::from("x.db"));
        let root = crate::models::models_root_from(profile, Some(PathBuf::from("data")));
        assert_eq!(root, None);
        assert_eq!(
            siglip_model_paths_from(|_| None, root.map(|r| r.join("siglip"))),
            None
        );
    }

    #[test]
    fn finds_the_three_files_in_the_folder_it_is_given_or_the_env_triple() {
        let dir = tempfile::tempdir().expect("tmp");
        assert_eq!(
            siglip_model_paths_from(|_| None, Some(dir.path().into())),
            None
        );
        for f in ["vision.onnx", "text.onnx", "tokenizer.json"] {
            std::fs::write(dir.path().join(f), b"").expect("write");
        }
        let found = siglip_model_paths_from(|_| None, Some(dir.path().into())).expect("found");
        assert_eq!(found.0, dir.path().join("vision.onnx"));
        let env = |name: &str| Some(std::ffi::OsString::from(format!("/{name}")));
        assert_eq!(
            siglip_model_paths_from(env, None).map(|p| p.2),
            Some(PathBuf::from("/SIGLIP_TOKENIZER"))
        );
    }
}
