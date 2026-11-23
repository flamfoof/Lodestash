//! `--background` on the person's own profile: the engine and its server under a **windowless
//! Tauri event loop that holds the person's single-instance lock** (v2 spec §8, ADR-0034).
//!
//! `lodestash-mcp` starts the app this way when none answers, so an agent can work while the
//! person has no window open. That instance owns the catalog; a normal launch used to meet it at
//! the catalog lock (`catalog_locked`), and a job waiting for the person's approval could then
//! never be approved. Now the normal launch is a second instance of the same lock: the OS hands
//! its arguments to this process (`tauri-plugin-single-instance` — a window message on Windows,
//! D-Bus on Linux) and exits, and this process
//!
//! 1. opens its window on the shell's own page,
//! 2. mints its own one-time sign-in code, for that window alone (`window::sign_in`) — the code
//!    never leaves the process that serves it, and
//! 3. stops its idle exit: from here it is the person's app, and ends when its window closes.
//!
//! **Only the OS's single-instance channel wakes it** — not the HTTP API, not anything an agent's
//! token can call, no MCP tool. Whoever can send that message can already start the app as the
//! person. A second `--background` launch is ignored ([`crate::window::on_second_launch`]).
//!
//! Not on another profile (a `LODESTASH_*` override: tests, the web gate, a fixture run) and not
//! on a Linux session with no display, where no window could open: those keep the plain
//! window-less `--background` of `headless.rs` ([`holds_the_instance`]).

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lodestash_engine::{Engine, EngineStatus};
use tauri::{AppHandle, Manager};

use crate::boot::{self, Profile};
use crate::headless::{IDLE_EXIT, IDLE_POLL};
use crate::landing::{Gate, Notice};
use crate::window::{self, on_second_launch, Wake, MAIN};

/// How often the wake thread looks for the engine and the server it is waiting on.
const WAKE_POLL: Duration = Duration::from_millis(100);

/// Does `--background` run under the windowless event loop and hold the single-instance lock?
/// As the person's own app, where a normal launch would otherwise be refused the catalog — or on
/// a private profile that names a lock of its own (`Profile::instance`: a test of this very
/// loop, never the person's lock). And only where a window could be opened when it wakes: on
/// Linux that is a session with a display (`DISPLAY` or `WAYLAND_DISPLAY`); Windows and macOS
/// always have one.
pub fn holds_the_instance(profile: &Profile, var: impl Fn(&str) -> Option<OsString>) -> bool {
    (profile.own || profile.instance.is_some()) && display_available(var)
}

fn display_available(var: impl Fn(&str) -> Option<OsString>) -> bool {
    if !cfg!(target_os = "linux") {
        return true;
    }
    ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|name| var(name).is_some_and(|v| !v.is_empty()))
}

/// The server this process runs: its state and port, or why it could not start.
type Served = Result<(Arc<lodestash_api::ServerState>, u16), String>;

/// What the boot thread and the wake share.
#[derive(Default)]
pub struct Held {
    /// A normal launch woke this instance: it is the person's app now.
    woken: AtomicBool,
    engine: Mutex<Option<Engine>>,
    served: Mutex<Option<Served>>,
}

impl Held {
    /// Mark the instance woken. `true` the first time only — one window is opened, once.
    pub fn wake(&self) -> bool {
        !self.woken.swap(true, Ordering::SeqCst)
    }

    pub fn is_woken(&self) -> bool {
        self.woken.load(Ordering::SeqCst)
    }

    /// Is it time to leave? Only while nobody has woken it, after [`IDLE_EXIT`] with no request
    /// and no open event stream (`idle` is `None` while a request is in flight).
    pub fn idle_exit_due(&self, idle: Option<Duration>) -> bool {
        !self.is_woken() && idle.is_some_and(|d| d >= IDLE_EXIT)
    }

    fn engine(&self) -> Option<Engine> {
        self.engine
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn served(&self) -> Option<Served> {
        self.served
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

/// Run until idle, interrupted, or — once woken — until the window closes. The exit code.
pub fn run() -> i32 {
    let profile = Profile::from_env();
    let held = Arc::new(Held::default());
    let gate = Arc::new(Gate::default());

    let wake_with = (held.clone(), gate.clone(), profile.clone());
    let app = window::builder(true, profile.own, move |app, launch| {
        let has_window = app.get_webview_window(MAIN).is_some();
        match on_second_launch(launch, has_window) {
            Wake::Ignore => tracing::info!("another headless launch of this profile: ignored"),
            Wake::Focus => window::focus(app),
            Wake::Open => {
                let (held, gate, profile) = wake_with.clone();
                wake(app, held, gate, profile);
            }
        }
    });

    let boot_held = held.clone();
    let built = app
        .setup(move |app| {
            // No Dock icon and no menu bar while nobody has asked for a window.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("lodestash-boot".into())
                .spawn(move || start(&handle, &boot_held))?;
            Ok(())
        })
        .build(context(&profile));
    let app = match built {
        Ok(app) => app,
        Err(e) => {
            eprintln!("lodestash: the background app could not start: {e}");
            return 1;
        }
    };
    let code = app.run_return(|_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            boot::leave();
            lodestash_api::remove_handshake();
        }
    });
    tracing::info!(code, "leaving");
    code
}

/// The shell's context, its identifier — the lock's name — made the private profile's own when it
/// names one, so the lock is never the person's.
fn context(profile: &Profile) -> tauri::Context<tauri::Wry> {
    let mut context = window::context();
    if let Some(id) = profile.instance.as_deref().filter(|_| !profile.own) {
        let config = context.config_mut();
        config.identifier = format!("{}.instance-{id}", config.identifier);
    }
    context
}

/// Start the engine and the server, then watch for idleness until woken. Runs on its own thread:
/// the event loop is the main thread's.
fn start(app: &AppHandle, held: &Held) {
    let Some(engine) = boot::start_engine() else {
        eprintln!("lodestash: {}", boot::NO_LOCATION_MESSAGE);
        return app.exit(2);
    };
    *held.engine.lock().unwrap_or_else(|p| p.into_inner()) = Some(engine.clone());
    let status = engine.wait_settled(Duration::from_secs(600));
    if let EngineStatus::Failed { code, message } = &status {
        if code == "catalog_locked" {
            // Another process serves this catalog (a `--serve` of the person's own profile).
            eprintln!("lodestash: {message}");
            return app.exit(3);
        }
        tracing::error!(%code, %message, "the engine failed to start; serving its status");
    }
    let served = boot::serve(&engine, None).map_err(|e| e.to_string());
    *held.served.lock().unwrap_or_else(|p| p.into_inner()) = Some(served.clone());
    let state = match served {
        Ok((state, _)) => state,
        Err(e) => {
            eprintln!("lodestash: the engine API could not start: {e}");
            return app.exit(1);
        }
    };
    loop {
        std::thread::sleep(IDLE_POLL);
        if held.is_woken() {
            tracing::info!("woken by a normal launch: no idle exit from here");
            return;
        }
        if held.idle_exit_due(state.idle_for()) {
            tracing::info!("idle");
            return app.exit(0);
        }
    }
}

/// A normal launch reached this instance: open the window, and once the server is up sign the
/// window in with a code minted here. The window is built off the event loop's thread, which the
/// plugin's message is handled on.
fn wake(app: &AppHandle, held: Arc<Held>, gate: Arc<Gate>, profile: Profile) {
    if !held.wake() {
        // A window is already on its way.
        return window::focus(app);
    }
    tracing::info!("a normal launch: opening the window");
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("lodestash-wake".into())
        .spawn(move || {
            let window = match window::open(&app, &profile, gate.clone()) {
                Ok(window) => window,
                Err(e) => return tracing::error!(%e, "the window could not be opened"),
            };
            window::focus(&app);
            present(&window, &held, &gate, &profile);
        });
    if let Err(e) = spawned {
        tracing::error!(%e, "no thread to open the window on");
    }
}

/// Bring the just-opened window to what the engine is doing, then to the UI.
fn present(window: &tauri::WebviewWindow, held: &Held, gate: &Gate, profile: &Profile) {
    let show = |notice: &Notice| window::go(window, notice.url());
    let engine = loop {
        if let Some(engine) = held.engine() {
            break engine;
        }
        std::thread::sleep(WAKE_POLL);
    };
    if let EngineStatus::Failed { code, message } = window::settle(&engine, &show) {
        return show(&Notice::failed(&code, &message));
    }
    let served = loop {
        if let Some(served) = held.served() {
            break served;
        }
        std::thread::sleep(WAKE_POLL);
    };
    match served {
        Err(e) => show(&Notice::failed(
            "api_unavailable",
            &format!("The local server the window talks to could not start: {e}"),
        )),
        Ok((state, port)) => {
            // The dialogs belong to the window now, and what is dropped on it reaches the engine.
            boot::attach_desktop(&engine, Some(window.clone()), profile);
            window::sign_in(window, gate, &state, port);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars<'a>(list: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            list.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    /// The person's own profile holds the lock; any override keeps today's headless
    /// `--background` — so a test or a fixture run never takes the person's lock — unless a private
    /// profile names a lock of its own.
    #[test]
    fn only_the_persons_own_profile_holds_the_instance() {
        let own = Profile::from(vars(&[]));
        let display = [("DISPLAY", ":0")];
        assert!(holds_the_instance(&own, vars(&display)));
        for name in [
            "LODESTASH_CATALOG",
            "LODESTASH_CONFIG_DIR",
            "LODESTASH_CACHE_DIR",
            "LODESTASH_ENGINE_JSON",
        ] {
            let other = Profile::from(vars(&[(name, "x")]));
            assert!(!holds_the_instance(&other, vars(&display)), "{name}");
        }
        let test = Profile::from(vars(&[
            ("LODESTASH_CONFIG_DIR", "cfg"),
            ("LODESTASH_ENGINE_JSON", "e.json"),
            ("LODESTASH_INSTANCE_ID", "t-1"),
        ]));
        assert!(holds_the_instance(&test, vars(&display)));
        assert_eq!(
            context(&test).config().identifier,
            "dev.flamfoof.lodestash.instance-t-1",
            "a lock of its own, never the person's"
        );
        assert_eq!(context(&own).config().identifier, "dev.flamfoof.lodestash");
    }

    /// On Linux a session with no display could never open the window a normal launch asks for;
    /// elsewhere there is always one.
    #[test]
    fn a_session_without_a_display_keeps_the_headless_background() {
        let own = Profile::from(vars(&[]));
        let none = holds_the_instance(&own, vars(&[]));
        let empty = holds_the_instance(&own, vars(&[("DISPLAY", "")]));
        let wayland = holds_the_instance(&own, vars(&[("WAYLAND_DISPLAY", "wayland-0")]));
        if cfg!(target_os = "linux") {
            assert!(!none && !empty && wayland);
        } else {
            assert!(none && empty && wayland);
        }
    }

    /// Woken once: one window. Before it, the idle exit applies after `IDLE_EXIT` with nothing in
    /// flight; after it, never — the person's app ends when its window closes.
    #[test]
    fn a_woken_instance_stops_its_idle_exit_and_opens_one_window() {
        let held = Held::default();
        assert!(!held.idle_exit_due(Some(IDLE_EXIT - Duration::from_secs(1))));
        assert!(!held.idle_exit_due(None), "a request in flight");
        assert!(held.idle_exit_due(Some(IDLE_EXIT)));

        assert!(held.wake(), "the first wake opens the window");
        assert!(!held.wake(), "a second only focuses it");
        assert!(held.is_woken());
        assert!(!held.idle_exit_due(Some(IDLE_EXIT * 10)));
    }
}
