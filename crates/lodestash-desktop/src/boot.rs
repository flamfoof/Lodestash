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

/// Does this process act on the person's desktop — open the folder and file dialogs, their
/// browser, their file manager, an asset's default application?
///
/// **With a window, yes:** someone is looking at it and the dialogs are its children. **Without
/// one (`--serve`, `--background`), only as the person's own app.** A window-less process under a
/// `LODESTASH_*` override is a test, the web gate or a fixture run: nobody is in front of it, and
/// a dialog it opens lands on the owner's screen out of nowhere — a gate run did that four times.
/// It gets no desktop, and those operations answer `503 unavailable` (ENGINE-API §2), which is
/// what a shell-less engine has always answered.
///
/// Plain `--serve` and `--background` on the person's own profile keep it: the only caller of
/// these operations is the person's own UI session (`Ui` audience), in their browser, on this
/// machine — where a folder dialog is what they asked for.
pub fn acts_on_the_desktop(has_window: bool, profile: &Profile) -> bool {
    has_window || profile.own
}

/// Give `engine` this desktop's actions when this process may have them
/// ([`acts_on_the_desktop`]). `true` when it did.
pub fn attach_desktop(
    engine: &Engine,
    window: Option<tauri::WebviewWindow>,
    profile: &Profile,
) -> bool {
    let attach = acts_on_the_desktop(window.is_some(), profile);
    if attach {
        crate::system::attach(engine, window);
    } else {
        tracing::info!(
            "no window and a profile override: the dialogs, reveal, open and links are off"
        );
    }
    attach
}

/// Serve `engine` on a loopback port and publish the handshake (ENGINE-API §1). The engine gets
/// this desktop's actions first (reveal, open, the dialogs, links) — with `window` as the dialogs'
/// parent when there is one, and not at all for a window-less process under a profile override
/// ([`acts_on_the_desktop`]).
pub fn serve(
    engine: &Engine,
    window: Option<tauri::WebviewWindow>,
) -> std::io::Result<(Arc<lodestash_api::ServerState>, u16)> {
    attach_desktop(engine, window, &Profile::from_env());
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

    /// A window-less process under any override never touches the desktop; a window, or the
    /// person's own profile, does.
    #[test]
    fn a_window_less_process_under_an_override_does_not_act_on_the_desktop() {
        let own = profile(&[]);
        assert!(acts_on_the_desktop(false, &own), "--serve as the person");
        assert!(acts_on_the_desktop(true, &own));
        for name in Profile::OVERRIDES {
            let other = profile(&[(name, "x")]);
            assert!(!acts_on_the_desktop(false, &other), "{name}: no window");
            assert!(acts_on_the_desktop(true, &other), "{name}: a window");
        }
    }

    /// The engine of such a process has no desktop attached: the dialogs answer `unavailable`
    /// — nothing is launched to find that out.
    #[test]
    fn an_engine_served_without_a_window_under_an_override_has_no_desktop() {
        use lodestash_engine::protocol::{dto, Caller, Operations};
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::start(EngineConfig::under(dir.path()));
        engine.wait_settled(std::time::Duration::from_secs(5));
        let other = profile(&[("LODESTASH_CATALOG", "x.db")]);

        assert!(!attach_desktop(&engine, None, &other));

        let unavailable = |code: String| assert_eq!(code, "unavailable");
        unavailable(
            engine
                .pick_folder(&Caller::Ui, dto::PickFolderArgs { title: None })
                .unwrap_err()
                .code,
        );
        unavailable(
            engine
                .pick_file(&Caller::Ui, serde_json::from_str("{}").unwrap())
                .unwrap_err()
                .code,
        );
        unavailable(
            engine
                .open_external(
                    &Caller::Ui,
                    serde_json::from_str(r#"{"url":"https://example.com/"}"#).unwrap(),
                )
                .unwrap_err()
                .code,
        );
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
