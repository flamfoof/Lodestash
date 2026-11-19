//! Starting the engine and its server — the part the window, `--serve` and `--background` share
//! (v2 spec §8) — and which profile this process is.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use lodestash_engine::{Engine, EngineConfig};

/// The code of an engine that had nowhere to keep a catalog.
pub const NO_LOCATION: &str = "no_catalog_location";
/// What to do about it.
pub const NO_LOCATION_MESSAGE: &str =
    "this system reports no data, config or cache folder, so there is nowhere to keep a catalog — \
     set LODESTASH_CATALOG to a file path";

/// Start the engine on the app's own locations (or the ones the `LODESTASH_*` overrides name).
/// `None` when the system gives it nowhere to keep a catalog.
pub fn start_engine() -> Option<Engine> {
    EngineConfig::os_default().map(Engine::start)
}

/// Serve `engine` on a loopback port and publish the handshake (ENGINE-API §1). The engine gets
/// this desktop's actions first (reveal, open, the dialogs, links) — with `window` as the dialogs'
/// parent when there is one.
pub fn serve(
    engine: &Engine,
    window: Option<tauri::WebviewWindow>,
) -> std::io::Result<(Arc<lodestash_api::ServerState>, u16)> {
    crate::system::attach(engine, window);
    let state = Arc::new(lodestash_api::ServerState::new(engine.clone()));
    let handshake = lodestash_api::serve(state.clone())?;
    Ok((state, handshake.port))
}

/// Which of the person's things this process may use.
///
/// The app's own profile is one per person: one window (a second launch focuses it), one
/// remembered window geometry, one webview store. A process pointed elsewhere by an override —
/// a test, the web gate, a developer's fixture catalog — is **another app** as far as those go: it
/// must not focus the real window instead of opening, nor write its geometry or cookies into the
/// real profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Where this process keeps its webview data, when not in the app's own profile.
    pub webview_dir: Option<PathBuf>,
    /// No override names another catalog, config or handshake: this is the person's app.
    pub own: bool,
}

impl Profile {
    /// The overrides that make a process someone else than the person's app.
    const OVERRIDES: [&'static str; 4] = [
        "LODESTASH_CATALOG",
        "LODESTASH_CONFIG_DIR",
        "LODESTASH_CACHE_DIR",
        "LODESTASH_ENGINE_JSON",
    ];

    pub fn from_env() -> Self {
        Self::from(|name| std::env::var_os(name))
    }

    pub fn from(var: impl Fn(&str) -> Option<OsString>) -> Self {
        let set = |name: &str| var(name).filter(|v| !v.is_empty());
        let own = Self::OVERRIDES.iter().all(|name| set(name).is_none());
        // A private process keeps its webview store with its other disposable files; with only
        // the catalog or the handshake overridden there is no such place, and it gets none
        // (Tauri's default) — still without the single-instance and geometry of the real app.
        let webview_dir = set("LODESTASH_CACHE_DIR")
            .or_else(|| set("LODESTASH_CONFIG_DIR"))
            .map(|dir| PathBuf::from(dir).join("webview"));
        Self { webview_dir, own }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(vars: &[(&str, &str)]) -> Profile {
        Profile::from(|name| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        })
    }

    #[test]
    fn with_no_override_this_is_the_persons_app() {
        let p = profile(&[]);
        assert!(p.own, "single instance and remembered geometry apply");
        assert_eq!(p.webview_dir, None);
        // An override that is set but empty is not an override (`handshake_file` reads it so).
        assert!(profile(&[("LODESTASH_ENGINE_JSON", "")]).own);
    }

    #[test]
    fn any_override_makes_it_another_app_with_its_own_webview_store() {
        for name in Profile::OVERRIDES {
            assert!(!profile(&[(name, "x")]).own, "{name}");
        }
        let p = profile(&[
            ("LODESTASH_CONFIG_DIR", "cfg"),
            ("LODESTASH_CACHE_DIR", "cache"),
        ]);
        assert_eq!(p.webview_dir, Some(PathBuf::from("cache").join("webview")));
        let p = profile(&[("LODESTASH_CONFIG_DIR", "cfg")]);
        assert_eq!(p.webview_dir, Some(PathBuf::from("cfg").join("webview")));
        assert_eq!(profile(&[("LODESTASH_CATALOG", "c.db")]).webview_dir, None);
    }
}
