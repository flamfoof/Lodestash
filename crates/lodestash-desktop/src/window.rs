//! The window: a browser of the app's own loopback server, and nothing more (v2 spec §8,
//! ADR-0021). No command, no custom scheme, no IPC capability — everything the UI does is a `/v1`
//! request, and what needs the desktop (reveal, open, the folder dialog) is an engine operation
//! this shell backs (`system.rs`).
//!
//! **Start-up.** The window opens at once on the shell's own page (`shell/`, a [`Notice`]) so that
//! a slow migration, a held catalog or a failed start is something the person reads, not a blank
//! window. The engine starts on a thread of its own; when it is ready the server binds, a one-time
//! sign-in code is minted in-process, and the window goes to `<origin>/session?code=…` — the
//! engine's origin, or in a debug build the dev server's (`devserver.rs`).
//!
//! **One window.** A second launch of the person's app focuses this window and exits
//! (`tauri-plugin-single-instance`); a second `--background` launch is ignored rather than raising
//! the window over the person's work ([`on_second_launch`]). A process on another profile
//! ([`Profile`]) is not this app. The same lock is held by a `--background` instance on the
//! person's profile, which opens this window when a normal launch wakes it (`background.rs`).
//!
//! **Navigation.** The window may go to the shell's page and to the origin the shell opened
//! ([`Gate`]); a new window is never opened.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lodestash_engine::{Engine, EngineStatus};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use tauri_plugin_window_state::AppHandleExt;

use crate::boot::{self, Profile};
use crate::landing::{self, Gate, Notice};

/// The one window's label.
pub(crate) const MAIN: &str = "main";
/// The design's default and floor (ADR-0009; `--window-min-w/h` in `tokens.css`).
const SIZE: (f64, f64) = (1440.0, 900.0);
const MIN_SIZE: (f64, f64) = (900.0, 600.0);
/// `--ls-bg`: what the window is before its first paint.
const BACKGROUND: tauri::window::Color = tauri::window::Color(0x0E, 0x11, 0x17, 0xFF);
/// How often the start-up page is brought up to date with the engine.
const STATUS_POLL: Duration = Duration::from_millis(250);

/// Throttle for the geometry save on Moved/Resized — shared across every event so a drag writes
/// at most every 300ms.
static LAST_GEOMETRY_SAVE: Mutex<Option<Instant>> = Mutex::new(None);

/// Who a second launch of the person's app is, as its arguments say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// A plain launch: the person, from a shortcut or a file manager.
    Person,
    /// `--background` (what `lodestash-mcp` starts) or `--serve`: nobody is asking for a window.
    Headless,
}

impl Launch {
    /// The second launch's arguments, its program first (as the single-instance plugin hands
    /// them over).
    pub fn of(args: &[String]) -> Self {
        if args
            .iter()
            .skip(1)
            .any(|a| a == "--background" || a == "--serve")
        {
            Launch::Headless
        } else {
            Launch::Person
        }
    }
}

/// What the instance holding the person's single-instance lock does about a second launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// Nothing: a headless launch asks for no window, and raising one over the person's work
    /// because an agent started a process would be a window nobody asked for.
    Ignore,
    /// Bring the window that is already open to the front.
    Focus,
    /// Open the window — the instance has none yet (`--background`).
    Open,
}

/// The decision, kept apart from Tauri so it is tested without a window or the real lock.
pub fn on_second_launch(launch: Launch, has_window: bool) -> Wake {
    match (launch, has_window) {
        (Launch::Headless, _) => Wake::Ignore,
        (Launch::Person, true) => Wake::Focus,
        (Launch::Person, false) => Wake::Open,
    }
}

/// The shell's Tauri context. One call site: it embeds the shell's own page.
pub(crate) fn context() -> tauri::Context<Wry> {
    tauri::generate_context!()
}

/// The Tauri builder both window-holding modes start from: with `lock`, the single-instance
/// lock (named by the context's identifier), `on_second` deciding what a second launch does; with
/// `geometry`, the remembered window geometry. Both are the person's own profile's — the lock
/// also a private profile's own when it names one (`Profile::instance`, `background.rs`).
pub(crate) fn builder(
    lock: bool,
    geometry: bool,
    on_second: impl Fn(&AppHandle, Launch) + Send + Sync + 'static,
) -> tauri::Builder<Wry> {
    let mut app = tauri::Builder::default();
    if lock {
        // First, as the plugin asks: a second launch stops here, before anything starts.
        app = app.plugin(tauri_plugin_single_instance::init(
            move |app, args, _cwd| on_second(app, Launch::of(&args)),
        ));
    }
    if geometry {
        app = app
            // Window geometry (size/position/maximized) is remembered across launches and
            // restored before the window is shown.
            .plugin(tauri_plugin_window_state::Builder::default().build())
            // The plugin writes the state file only on a graceful exit. A killed process never
            // reaches it, so persist on Moved/Resized too, throttled.
            .on_window_event(|window, event| {
                if matches!(
                    event,
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
                ) {
                    let mut last = LAST_GEOMETRY_SAVE.lock().unwrap_or_else(|p| p.into_inner());
                    if last
                        .map(|t| t.elapsed() >= Duration::from_millis(300))
                        .unwrap_or(true)
                    {
                        *last = Some(Instant::now());
                        drop(last);
                        let _ = window
                            .app_handle()
                            .save_window_state(tauri_plugin_window_state::StateFlags::all());
                    }
                }
            });
    }
    app
}

/// Run the window until it is closed.
pub fn run() {
    let profile = Profile::from_env();
    let gate = Arc::new(Gate::default());

    // The lock only where it can be taken: on Linux a session bus the plugin can reach, or it
    // panics on an unusable address (`background::session_bus_reachable`). Without one, a second
    // launch opens its own window and meets this one at the catalog lock.
    let app = builder(
        profile.own && crate::background::session_bus_reachable(),
        profile.own,
        |app, launch| match on_second_launch(launch, app.get_webview_window(MAIN).is_some()) {
            Wake::Focus | Wake::Open => focus(app),
            Wake::Ignore => tracing::info!("a headless launch of this profile: nothing to show"),
        },
    );

    app.setup(move |app| {
        let window = open(app, &profile, gate.clone())?;
        std::thread::Builder::new()
            .name("lodestash-boot".into())
            .spawn(move || boot(&window, &gate))?;
        Ok(())
    })
    // `build` + `run`, not `run` alone: Tauri ends the process when the last window closes, so
    // anything after a bare `.run(...)` never executes. The exit event is where cleanup lands.
    .build(context())
    .expect("error while running Lodestash")
    .run(|_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            #[cfg(debug_assertions)]
            crate::devserver::shutdown();
            // Settings → MCP's server stops with the app.
            boot::leave();
            // A clean exit takes `engine.json` with it (ENGINE-API §1) — only this process's
            // own file: one another instance wrote stays.
            lodestash_api::remove_handshake();
        }
    });
}

/// Bring the window to the person: what a second launch asks of the first.
pub(crate) fn focus(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// Open the window on the "starting" notice.
pub(crate) fn open<M: Manager<Wry>>(
    app: &M,
    profile: &Profile,
    gate: Arc<Gate>,
) -> tauri::Result<WebviewWindow> {
    let mut window =
        WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App(Notice::starting().page().into()))
            .title("Lodestash")
            .inner_size(SIZE.0, SIZE.1)
            .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
            .theme(Some(tauri::Theme::Dark))
            .background_color(BACKGROUND)
            .on_navigation(move |url| {
                let allowed = gate.may_navigate(url);
                if !allowed {
                    tracing::warn!(to = %landing::loggable(url), "navigation refused");
                }
                allowed
            })
            // `window.open`, `target=_blank`: the UI has one window.
            .on_new_window(|url, _features| {
                tracing::warn!(to = %landing::loggable(&url), "new window refused");
                NewWindowResponse::Deny
            })
            .on_page_load(|_window, payload| {
                if payload.event() == PageLoadEvent::Finished {
                    tracing::info!(page = %landing::loggable(payload.url()), "page loaded");
                }
            })
            .on_document_title_changed(|_window, title| tracing::info!(%title, "page title"));
    if let Some(dir) = &profile.webview_dir {
        window = window.data_directory(dir.clone());
    }
    window.build()
}

/// Start the engine and the server, and take the window to the UI — or to the reason there is
/// none. Runs on its own thread: the window is already up.
fn boot(window: &WebviewWindow, gate: &Gate) {
    let show = |notice: &Notice| {
        tracing::info!(state = notice.state, code = ?notice.code, title = %notice.title, "notice");
        go(window, notice.url());
    };

    let Some(engine) = boot::start_engine() else {
        return show(&Notice::failed(
            boot::NO_LOCATION,
            boot::NO_LOCATION_MESSAGE,
        ));
    };
    match settle(&engine, &show) {
        // A damaged catalog is answered in the UI (ADR-0041): its engine screen offers the newest
        // good backup and the person restores it there, so the window signs in as for a ready one.
        EngineStatus::Failed { code, message } if code == "catalog_damaged" => {
            tracing::error!(%code, %message, "the catalog is damaged; the UI offers its backup");
            match boot::serve(&engine, Some(window.clone())) {
                Ok((state, port)) => sign_in(window, gate, &state, port),
                Err(e) => {
                    tracing::error!(%e, "the engine API could not start");
                    show(&Notice::failed(&code, &message));
                }
            }
        }
        EngineStatus::Failed { code, message } => {
            tracing::error!(%code, %message, "the engine failed to start");
            // A catalog another instance holds is that instance's to serve: binding here would
            // write over its handshake. Any other failure is served, as `--serve` does, so an
            // agent reads the same reason the person does.
            if code != "catalog_locked" {
                if let Err(e) = boot::serve(&engine, Some(window.clone())) {
                    tracing::error!(%e, "the engine API could not start");
                }
            }
            show(&Notice::failed(&code, &message));
        }
        _ => match boot::serve(&engine, Some(window.clone())) {
            Err(e) => show(&Notice::failed(
                "api_unavailable",
                &format!("The local server the window talks to could not start: {e}"),
            )),
            Ok((state, port)) => sign_in(window, gate, &state, port),
        },
    }
}

/// Take the window to the UI: a one-time sign-in code minted here, in the process that serves
/// it, and handed to this window alone (ENGINE-API §1) — or to the reason there is no UI.
pub(crate) fn sign_in(
    window: &WebviewWindow,
    gate: &Gate,
    state: &lodestash_api::ServerState,
    port: u16,
) {
    let show = |notice: &Notice| {
        tracing::info!(state = notice.state, code = ?notice.code, title = %notice.title, "notice");
        go(window, notice.url());
    };
    match ui_origin(state, port) {
        Err(notice) => show(&notice),
        Ok(origin) => {
            let url = landing::session_url(&origin, &state.mint_ui_code());
            match url.filter(|_| gate.open(&origin)) {
                Some(url) => go(window, url),
                None => show(&Notice::failed(
                    "api_unavailable",
                    &format!("{origin} is not an address this window may open."),
                )),
            }
        }
    }
}

/// Wait for the engine to be ready or failed, keeping the notice in step meanwhile.
pub(crate) fn settle(engine: &Engine, show: &impl Fn(&Notice)) -> EngineStatus {
    let mut shown = Notice::starting();
    loop {
        let status = engine.wait_settled(STATUS_POLL);
        if status.is_settled() {
            return status;
        }
        if let Some(notice) = Notice::for_status(&status).filter(|n| *n != shown) {
            show(&notice);
            shown = notice;
        }
    }
}

/// The origin the window loads the UI from: the dev server's in a debug build that could start
/// one, else the engine's own — which must have a UI to serve.
fn ui_origin(state: &lodestash_api::ServerState, port: u16) -> Result<String, Notice> {
    let engine = landing::engine_origin(port);
    #[cfg(debug_assertions)]
    if let Some(dev) = crate::devserver::start(&engine) {
        return Ok(dev.to_string());
    }
    if state.has_ui() {
        Ok(engine)
    } else {
        Err(Notice::failed(
            "ui_missing",
            "The interface was not built into this copy of Lodestash. Run `bun run build` (or \
             point LODESTASH_WEB_DIST at a built UI) and start it again.",
        ))
    }
}

pub(crate) fn go(window: &WebviewWindow, url: Url) {
    let to = landing::loggable(&url);
    if let Err(e) = window.navigate(url) {
        tracing::error!(%e, %to, "the window could not be taken to its page");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// The program is the first argument and never counts: only a flag after it makes a launch
    /// headless.
    #[test]
    fn a_second_launch_is_the_person_unless_it_asks_for_no_window() {
        assert_eq!(Launch::of(&args(&["lodestash-desktop"])), Launch::Person);
        assert_eq!(Launch::of(&args(&[])), Launch::Person);
        assert_eq!(
            Launch::of(&args(&["lodestash-desktop", "--background"])),
            Launch::Headless
        );
        assert_eq!(
            Launch::of(&args(&["lodestash-desktop", "--serve"])),
            Launch::Headless
        );
        assert_eq!(
            Launch::of(&args(&[r"C:\--background\lodestash-desktop.exe"])),
            Launch::Person,
            "the program's own path is not a flag"
        );
    }

    /// The person's launch shows the window — focusing the one there is, or opening one where a
    /// background instance has none; a headless launch never raises anything.
    #[test]
    fn what_a_second_launch_does_to_the_instance_holding_the_lock() {
        assert_eq!(on_second_launch(Launch::Person, true), Wake::Focus);
        assert_eq!(on_second_launch(Launch::Person, false), Wake::Open);
        assert_eq!(on_second_launch(Launch::Headless, true), Wake::Ignore);
        assert_eq!(on_second_launch(Launch::Headless, false), Wake::Ignore);
    }
}
