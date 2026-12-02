//! Starting the engine and its server — the part the window, `--serve` and `--background` share
//! (v2 spec §8) — and which profile this process is.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use lodestash_engine::{Engine, EngineConfig, McpLaunch};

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
    let profile = Profile::from_env();
    attach_desktop(engine, window, &profile);
    let exe = std::env::current_exe().ok();
    engine.set_app_shell(app_shell(exe.as_deref()));
    let state = Arc::new(lodestash_api::ServerState::new(engine.clone()));
    let handshake = lodestash_api::serve(state.clone())?;
    // Settings → MCP's server forwards to this server, so it is attached once this one listens.
    match mcp_launch(&profile, lodestash_api::handshake_file(), exe.as_deref()) {
        Ok(launch) => {
            engine.attach_mcp_server(launch);
            let _ = MCP_OWNER.set(engine.clone());
        }
        Err(why) => {
            tracing::info!(%why, "the MCP server cannot run from this process");
            engine.refuse_mcp_server(why);
        }
    }
    Ok((state, handshake.port))
}

/// The engine whose MCP server child this process runs, for [`leave`].
static MCP_OWNER: OnceLock<Engine> = OnceLock::new();

/// What `lodestash_log::init` set up for this process, kept for Settings' ABOUT card.
static LOGGING: OnceLock<lodestash_log::Logging> = OnceLock::new();

/// Keep what logging set up (`lib.rs`, before anything else runs).
pub fn set_logging(logging: lodestash_log::Logging) {
    let _ = LOGGING.set(logging);
}

/// The commit this binary was built from (`build.rs`: git's short hash, or `LODESTASH_BUILD`).
pub const BUILD: Option<&str> = option_env!("LODESTASH_BUILD");

/// What this shell tells the engine about the app (`app_info`): its build, the folder its log
/// file is in, and the folder its binary is in — where an installed release keeps
/// `THIRD-PARTY-NOTICES.txt` (the desktop README, "Install and uninstall").
pub fn app_shell(exe: Option<&Path>) -> lodestash_engine::AppShell {
    lodestash_engine::AppShell {
        build: BUILD.filter(|b| !b.is_empty()).map(str::to_string),
        logs_dir: LOGGING.get().and_then(|l| l.dir.clone()),
        install_dir: exe.and_then(Path::parent).map(Path::to_path_buf),
    }
}

/// On the way out: stop the MCP server child and wait for it. (A process that dies without this
/// takes the child with it anyway — the child leaves when its stdin pipe closes.)
pub fn leave() {
    if let Some(engine) = MCP_OWNER.get() {
        engine.stop_mcp_server();
    }
}

/// The binary's file name on this platform.
const MCP_BIN: &str = if cfg!(windows) {
    "lodestash-mcp.exe"
} else {
    "lodestash-mcp"
};

/// How this process runs Settings → MCP's server (UI-SPEC §11.5), or why it may not.
///
/// - **Only where everything it would use is this profile's**: the person's own app, or a profile
///   whose config *and* handshake file are both overridden (a fixture run, a test). Under a partial
///   override — another catalog on the person's config, say — the config, the port and the
///   handshake would be the person's, and a child started from here would answer on their port for
///   another library; it is refused.
/// - **The binary is `lodestash-mcp` beside this one** — the same place `lodestash-mcp` looks for
///   the app. Nothing else is searched.
/// - **The child forwards to this app and no other**: `LODESTASH_ENGINE_JSON` names the handshake
///   this process wrote, and `LODESTASH_APP` this binary, should it ever need to start one.
pub fn mcp_launch(
    profile: &Profile,
    handshake: Option<PathBuf>,
    exe: Option<&Path>,
) -> Result<McpLaunch, String> {
    if !profile.own && !profile.private {
        return Err(
            "this Lodestash runs under a LODESTASH_* override that shares the person's config or \
             handshake, so it does not run the MCP server"
                .into(),
        );
    }
    let handshake = handshake.ok_or("this system gives the app no place for its handshake file")?;
    let exe = exe.ok_or("this process cannot tell where its own binary is")?;
    let dir = exe.parent().ok_or("this process's binary has no folder")?;
    let program = dir.join(MCP_BIN);
    if !program.is_file() {
        return Err(format!(
            "{MCP_BIN} is not installed beside the app (in {})",
            dir.display()
        ));
    }
    Ok(McpLaunch {
        program,
        args: Vec::new(),
        env: vec![
            ("LODESTASH_ENGINE_JSON".into(), handshake.into_os_string()),
            ("LODESTASH_APP".into(), exe.as_os_str().to_owned()),
        ],
    })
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
    /// Both the config and the handshake file are overridden: whatever this process keeps or
    /// publishes is its own, never the person's (`mcp_launch`).
    pub private: bool,
    /// `LODESTASH_INSTANCE_ID`, read **only on a private profile**: the name of a single-instance
    /// lock of the profile's own, so a test can run the background instance's event loop and its
    /// lock (`background.rs`) without ever touching the person's. Letters, digits and `-`, at most
    /// 64; anything else is ignored. Never read on the person's profile — it cannot rename theirs.
    pub instance: Option<String>,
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
        Self::from_with(
            |name| std::env::var_os(name),
            lodestash_api::platform_handshake_path().as_deref(),
        )
    }

    /// The profile `var` describes, with no platform handshake file to compare against.
    pub fn from(var: impl Fn(&str) -> Option<OsString>) -> Self {
        Self::from_with(var, None)
    }

    /// The profile `var` describes. `LODESTASH_ENGINE_JSON` naming `platform_handshake` — the
    /// file the person's app publishes to anyway — is not an override: `lodestash-mcp` names the
    /// handshake it waits on to every app it launches, and with no override of its own that is
    /// this file.
    pub fn from_with(
        var: impl Fn(&str) -> Option<OsString>,
        platform_handshake: Option<&Path>,
    ) -> Self {
        let set = |name: &str| {
            var(name).filter(|v| !v.is_empty()).filter(|v| {
                name != "LODESTASH_ENGINE_JSON" || platform_handshake != Some(Path::new(v))
            })
        };
        let own = Self::OVERRIDES.iter().all(|name| set(name).is_none());
        // A private process keeps its webview store with its other disposable files; with only
        // the catalog or the handshake overridden there is no such place, and it gets none
        // (Tauri's default) — still without the single-instance and geometry of the real app.
        let webview_dir = set("LODESTASH_CACHE_DIR")
            .or_else(|| set("LODESTASH_CONFIG_DIR"))
            .map(|dir| PathBuf::from(dir).join("webview"));
        let private =
            set("LODESTASH_CONFIG_DIR").is_some() && set("LODESTASH_ENGINE_JSON").is_some();
        let instance = set("LODESTASH_INSTANCE_ID")
            .filter(|_| private)
            .and_then(|v| v.into_string().ok())
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 64
                    && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            });
        Self {
            webview_dir,
            own,
            private,
            instance,
        }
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

    /// Settings → MCP's server runs from the person's own app, or from a profile whose config and
    /// handshake are both its own — never from one that shares either with the person; and only
    /// with `lodestash-mcp` beside the binary, pointed at this process's handshake.
    #[test]
    fn the_mcp_server_runs_only_where_its_config_and_handshake_are_this_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(if cfg!(windows) {
            "lodestash-desktop.exe"
        } else {
            "lodestash-desktop"
        });
        let hs = Some(dir.path().join("engine.json"));
        let missing = mcp_launch(&profile(&[]), hs.clone(), Some(&exe)).unwrap_err();
        assert!(missing.contains("not installed beside"), "{missing}");

        std::fs::write(dir.path().join(MCP_BIN), b"").unwrap();
        let launch = mcp_launch(&profile(&[]), hs.clone(), Some(&exe)).expect("own profile");
        assert_eq!(launch.program, dir.path().join(MCP_BIN));
        assert!(launch.args.is_empty());
        let env: std::collections::HashMap<_, _> = launch.env.into_iter().collect();
        assert_eq!(
            env.get(&OsString::from("LODESTASH_ENGINE_JSON")),
            Some(&hs.clone().unwrap().into_os_string())
        );
        assert_eq!(
            env.get(&OsString::from("LODESTASH_APP")),
            Some(&exe.as_os_str().to_owned())
        );
        assert!(
            !env.contains_key(&OsString::from("LODESTASH_MCP_TOKEN")),
            "the token is the engine's to add"
        );

        let private = profile(&[
            ("LODESTASH_CONFIG_DIR", "cfg"),
            ("LODESTASH_ENGINE_JSON", "e.json"),
            ("LODESTASH_CATALOG", "c.db"),
        ]);
        assert!(mcp_launch(&private, hs.clone(), Some(&exe)).is_ok());
        for shared in [
            &[("LODESTASH_CATALOG", "c.db")][..],
            &[("LODESTASH_CONFIG_DIR", "cfg")],
            &[("LODESTASH_ENGINE_JSON", "e.json")],
            &[("LODESTASH_CACHE_DIR", "cache")],
        ] {
            let p = profile(shared);
            assert!(
                mcp_launch(&p, hs.clone(), Some(&exe)).is_err(),
                "{shared:?}"
            );
        }
        assert!(mcp_launch(&profile(&[]), None, Some(&exe)).is_err());
    }

    #[test]
    fn with_no_override_this_is_the_persons_app() {
        let p = profile(&[]);
        assert!(p.own, "single instance and remembered geometry apply");
        assert_eq!(p.webview_dir, None);
        // An override that is set but empty is not an override (`handshake_file` reads it so).
        assert!(profile(&[("LODESTASH_ENGINE_JSON", "")]).own);
    }

    /// `lodestash-mcp` always names the handshake it waits on, and with no override of its own
    /// that is the platform file — the person's. Naming the person's own file is not another
    /// profile: an app it launched is the person's app (single instance, desktop, models).
    #[test]
    fn a_handshake_override_naming_the_platform_file_is_not_an_override() {
        let platform = PathBuf::from("data").join("Lodestash").join("engine.json");
        let with = |value: &Path| {
            let value = value.as_os_str().to_owned();
            Profile::from_with(
                |name| (name == "LODESTASH_ENGINE_JSON").then(|| value.clone()),
                Some(&platform),
            )
        };
        let p = with(&platform);
        assert!(p.own, "the platform file named explicitly");
        assert!(!p.private);
        let other = with(Path::new("elsewhere.json"));
        assert!(!other.own, "another file is another profile");
        // No platform file to compare with: any value is an override, as before.
        let value = platform.as_os_str().to_owned();
        assert!(
            !Profile::from_with(
                |name| (name == "LODESTASH_ENGINE_JSON").then(|| value.clone()),
                None
            )
            .own
        );
    }

    /// A lock name of its own is a private profile's only — never the person's, never a profile
    /// that shares their config or handshake — and only a plain name.
    #[test]
    fn only_a_private_profile_names_a_lock_of_its_own() {
        let private = [
            ("LODESTASH_CONFIG_DIR", "cfg"),
            ("LODESTASH_ENGINE_JSON", "e.json"),
        ];
        let with = |extra: &[(&'static str, &'static str)], id: &'static str| {
            let mut all: Vec<(&str, &str)> = extra.to_vec();
            all.push(("LODESTASH_INSTANCE_ID", id));
            profile(&all).instance
        };
        assert_eq!(with(&private, "test-42"), Some("test-42".to_string()));
        assert_eq!(with(&[], "test-42"), None, "the person's own profile");
        assert_eq!(with(&[("LODESTASH_CONFIG_DIR", "cfg")], "test-42"), None);
        for bad in ["", "a b", "../x", "x|y", &"a".repeat(65)] {
            let bad: &'static str = Box::leak(bad.to_string().into_boxed_str());
            assert_eq!(with(&private, bad), None, "{bad:?}");
        }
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
