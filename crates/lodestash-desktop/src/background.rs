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
use crate::window::{self, on_second_launch, Launch, Wake, MAIN};

/// How often the wake thread looks for the engine and the server it is waiting on.
const WAKE_POLL: Duration = Duration::from_millis(100);

/// Does `--background` run under the windowless event loop and hold the single-instance lock?
/// As the person's own app, where a normal launch would otherwise be refused the catalog — or on
/// a private profile that names a lock of its own (`Profile::instance`: a test of this very
/// loop, never the person's lock). And only where the lock can be held and a window opened when
/// it wakes: on Linux that is a session with a display (`DISPLAY` or `WAYLAND_DISPLAY`) **and** a
/// session bus `session_bus` reaches ([`session_bus_reachable`]; asked only then) — the lock is a
/// D-Bus name there. Windows and macOS always have both.
pub fn holds_the_instance(
    profile: &Profile,
    var: impl Fn(&str) -> Option<OsString>,
    session_bus: impl FnOnce() -> bool,
) -> bool {
    (profile.own || profile.instance.is_some())
        && lock_possible(cfg!(target_os = "linux"), var, session_bus)
}

/// The platform half of [`holds_the_instance`], with the platform named so both halves are tested
/// everywhere. Linux: a display, then the bus — never asked without a display.
fn lock_possible(
    linux: bool,
    var: impl Fn(&str) -> Option<OsString>,
    session_bus: impl FnOnce() -> bool,
) -> bool {
    if !linux {
        return true;
    }
    let display = ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|name| var(name).is_some_and(|v| !v.is_empty()));
    display && session_bus()
}

/// Can this process connect to its session bus — the bus `tauri-plugin-single-instance` takes the
/// lock on, as a D-Bus name, on Linux? The plugin unwraps the bus's address
/// (`Builder::session().unwrap()`), so a set but unusable `DBUS_SESSION_BUS_ADDRESS` (empty, say)
/// panics the process; with no bus at all it carries on holding nothing, and a normal launch
/// then meets this instance at the catalog lock. Asked of the bus itself, through the same zbus
/// call the plugin makes, rather than predicted from the environment. Elsewhere there is no bus
/// to ask: `true`.
pub fn session_bus_reachable() -> bool {
    #[cfg(target_os = "linux")]
    {
        zbus::blocking::Connection::session().is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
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
        let (held, gate, profile) = wake_with.clone();
        let desktop = Desktop {
            app: app.clone(),
            gate,
            profile,
        };
        second_launch(&desktop, launch, &held);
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

/// What the wake does to the desktop: the seam between the wake's sequence ([`second_launch`],
/// [`present`]) and Tauri, so the sequence is driven by a test with no window, no lock and no
/// profile of the person's. [`Desktop`] is the app's; the tests' records what is asked of it.
pub(crate) trait Shell: Clone + Send + 'static {
    /// The window once opened.
    type Window: Send + 'static;
    /// Is the one window open?
    fn has_window(&self) -> bool;
    /// Bring the open window to the person.
    fn focus(&self);
    /// The app is about to have a window (on the thread the second launch was heard on).
    fn becoming_windowed(&self) {}
    /// Open the window on the "starting" notice.
    fn open(&self) -> Result<Self::Window, String>;
    /// Show a notice in the window.
    fn show(&self, window: &Self::Window, notice: &Notice);
    /// Give the engine this desktop's actions, the window the dialogs' parent.
    fn attach(&self, window: &Self::Window, engine: &Engine);
    /// Sign the window in: a one-time code minted by `state`, in this process, for it alone.
    fn sign_in(&self, window: &Self::Window, state: &lodestash_api::ServerState, port: u16);
}

/// The app's own [`Shell`]: its Tauri handle, the window's navigation gate and the profile.
#[derive(Clone)]
struct Desktop {
    app: AppHandle,
    gate: Arc<Gate>,
    profile: Profile,
}

impl Shell for Desktop {
    type Window = tauri::WebviewWindow;

    fn has_window(&self) -> bool {
        self.app.get_webview_window(MAIN).is_some()
    }

    fn focus(&self) {
        window::focus(&self.app)
    }

    fn becoming_windowed(&self) {
        #[cfg(target_os = "macos")]
        let _ = self
            .app
            .set_activation_policy(tauri::ActivationPolicy::Regular);
    }

    fn open(&self) -> Result<Self::Window, String> {
        window::open(&self.app, &self.profile, self.gate.clone()).map_err(|e| e.to_string())
    }

    fn show(&self, window: &Self::Window, notice: &Notice) {
        window::go(window, notice.url())
    }

    fn attach(&self, window: &Self::Window, engine: &Engine) {
        boot::attach_desktop(engine, Some(window.clone()), &self.profile);
    }

    fn sign_in(&self, window: &Self::Window, state: &lodestash_api::ServerState, port: u16) {
        window::sign_in(window, &self.gate, state, port)
    }
}

/// A second launch of this profile reached the instance through the OS's single-instance channel:
/// a headless one is ignored, the person's focuses the window or — the wake — opens it. On open,
/// the window is built on a thread of its own (the plugin's message is handled on the event
/// loop's), whose handle comes back; the wake happens once ([`Held::wake`]).
pub(crate) fn second_launch<S: Shell>(
    shell: &S,
    launch: Launch,
    held: &Arc<Held>,
) -> (Wake, Option<std::thread::JoinHandle<()>>) {
    let wake = on_second_launch(launch, shell.has_window());
    let opening = match wake {
        Wake::Ignore => {
            tracing::info!("another headless launch of this profile: ignored");
            None
        }
        Wake::Focus => {
            shell.focus();
            None
        }
        Wake::Open if !held.wake() => {
            // A window is already on its way.
            shell.focus();
            None
        }
        Wake::Open => {
            tracing::info!("a normal launch: opening the window");
            shell.becoming_windowed();
            let (shell, held) = (shell.clone(), held.clone());
            let spawned = std::thread::Builder::new()
                .name("lodestash-wake".into())
                .spawn(move || {
                    let window = match shell.open() {
                        Ok(window) => window,
                        Err(e) => return tracing::error!(%e, "the window could not be opened"),
                    };
                    shell.focus();
                    present(&shell, &window, &held);
                });
            spawned
                .map_err(|e| tracing::error!(%e, "no thread to open the window on"))
                .ok()
        }
    };
    (wake, opening)
}

/// Bring the just-opened window to what the engine is doing, then to the UI: it waits for the
/// boot thread's engine and server, shows a failure as the window mode does, and otherwise hands
/// the window the desktop and signs it in.
fn present<S: Shell>(shell: &S, window: &S::Window, held: &Held) {
    let show = |notice: &Notice| shell.show(window, notice);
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
            shell.attach(window, &engine);
            shell.sign_in(window, &state, port);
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

    /// A session bus that answers.
    fn bus() -> bool {
        true
    }

    /// A bus that must not be asked: the decision was already made without it.
    fn unasked() -> bool {
        panic!("the session bus was asked although the answer could not change the decision")
    }

    /// On Linux the lock is a D-Bus name: a display without a reachable session bus keeps the
    /// headless `--background`, as no display does — rather than the plugin panicking on an
    /// unusable address, or holding nothing while a normal launch meets this instance at the
    /// catalog lock. The bus is asked only on Linux, and only once there is a display.
    #[test]
    fn a_session_without_a_session_bus_keeps_the_headless_background() {
        let display = [("DISPLAY", ":0")];
        let wayland = [("WAYLAND_DISPLAY", "wayland-0")];
        assert!(!lock_possible(true, vars(&display), || false));
        assert!(!lock_possible(true, vars(&wayland), || false));
        assert!(lock_possible(true, vars(&display), bus));
        assert!(
            !lock_possible(true, vars(&[]), unasked),
            "no display: never asked"
        );
        assert!(
            lock_possible(false, vars(&[]), unasked),
            "not Linux: never asked"
        );

        let own = Profile::from(vars(&[]));
        let other = Profile::from(vars(&[("LODESTASH_CATALOG", "x")]));
        assert!(
            !holds_the_instance(&other, vars(&display), unasked),
            "another profile: never asked"
        );
        let no_bus = holds_the_instance(&own, vars(&display), || false);
        assert_eq!(no_bus, !cfg!(target_os = "linux"));
    }

    /// The person's own profile holds the lock; any override keeps today's headless
    /// `--background` — so a test or a fixture run never takes the person's lock — unless a private
    /// profile names a lock of its own.
    #[test]
    fn only_the_persons_own_profile_holds_the_instance() {
        let own = Profile::from(vars(&[]));
        let display = [("DISPLAY", ":0")];
        assert!(holds_the_instance(&own, vars(&display), bus));
        for name in [
            "LODESTASH_CATALOG",
            "LODESTASH_CONFIG_DIR",
            "LODESTASH_CACHE_DIR",
            "LODESTASH_ENGINE_JSON",
        ] {
            let other = Profile::from(vars(&[(name, "x")]));
            assert!(
                !holds_the_instance(&other, vars(&display), unasked),
                "{name}"
            );
        }
        let test = Profile::from(vars(&[
            ("LODESTASH_CONFIG_DIR", "cfg"),
            ("LODESTASH_ENGINE_JSON", "e.json"),
            ("LODESTASH_INSTANCE_ID", "t-1"),
        ]));
        assert!(holds_the_instance(&test, vars(&display), bus));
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
        let none = holds_the_instance(&own, vars(&[]), bus);
        let empty = holds_the_instance(&own, vars(&[("DISPLAY", "")]), bus);
        let wayland = holds_the_instance(&own, vars(&[("WAYLAND_DISPLAY", "wayland-0")]), bus);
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

    /// The [`Shell`] a test drives the wake through: no window, no lock, no profile — it writes
    /// down what it is asked, in order.
    #[derive(Clone, Default)]
    struct Recorder {
        asked: Arc<Mutex<Vec<String>>>,
        window_open: Arc<AtomicBool>,
    }

    impl Recorder {
        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }

        fn note(&self, what: String) {
            self.asked.lock().unwrap().push(what);
        }
    }

    impl Shell for Recorder {
        type Window = &'static str;

        fn has_window(&self) -> bool {
            self.window_open.load(Ordering::SeqCst)
        }

        fn focus(&self) {
            self.note("focus".into());
        }

        fn becoming_windowed(&self) {
            self.note("windowed".into());
        }

        fn open(&self) -> Result<Self::Window, String> {
            self.window_open.store(true, Ordering::SeqCst);
            self.note("open".into());
            Ok("main")
        }

        fn show(&self, window: &Self::Window, notice: &Notice) {
            let code = notice.code.as_deref().unwrap_or("-");
            self.note(format!("show {window} {} {code}", notice.state));
        }

        fn attach(&self, window: &Self::Window, engine: &Engine) {
            assert_eq!(
                engine.status(),
                EngineStatus::Ready,
                "attached to a ready engine"
            );
            self.note(format!("attach {window}"));
        }

        fn sign_in(&self, window: &Self::Window, state: &lodestash_api::ServerState, port: u16) {
            // What `window::sign_in` hands the window: a code the serving state minted.
            let code = state.mint_ui_code();
            assert!(!code.is_empty());
            self.note(format!("sign_in {window} {port}"));
        }
    }

    /// An engine on a temp dir, nothing of the person's: no model, no watcher.
    fn engine_in(dir: &std::path::Path) -> Engine {
        let cfg = lodestash_engine::EngineConfig::under(dir);
        cfg.open_config()
            .update(|c| {
                c.auto_identify = false;
                c.watch_sources = false;
            })
            .unwrap();
        Engine::start_with(cfg, lodestash_engine::appraise::Models::fixed(None, None))
    }

    /// The opening thread ends within the start-up bound (it waits on the engine at most that).
    fn finished(opening: std::thread::JoinHandle<()>) {
        let until = std::time::Instant::now() + lodestash_engine::START_UP_BOUND;
        while !opening.is_finished() {
            assert!(
                std::time::Instant::now() < until,
                "the wake did not finish within {:?}",
                lodestash_engine::START_UP_BOUND
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        opening.join().expect("the wake thread panicked");
    }

    /// ADR-0034's wake, end to end at its seam: a headless second launch changes nothing; the
    /// person's opens one window — before the boot thread has an engine, so it waits for it and for
    /// the server — hands it the desktop and signs it in with a code the serving state minted, and
    /// stops the idle exit; the person's next launch only focuses that window.
    #[test]
    fn a_normal_launch_wakes_the_background_instance_into_one_signed_in_window() {
        let dir = tempfile::tempdir().unwrap();
        let shell = Recorder::default();
        let held = Arc::new(Held::default());
        let headless = ["lodestash-desktop".to_string(), "--background".into()];
        let person = ["lodestash-desktop".to_string()];

        let (wake, opening) = second_launch(&shell, Launch::of(&headless), &held);
        assert_eq!((wake, opening.is_none()), (Wake::Ignore, true));
        assert!(
            shell.asked().is_empty() && !held.is_woken(),
            "{:?}",
            shell.asked()
        );
        assert!(
            held.idle_exit_due(Some(IDLE_EXIT)),
            "still the agent's instance"
        );

        // The person's launch arrives while the boot thread is still starting the engine.
        let (wake, opening) = second_launch(&shell, Launch::of(&person), &held);
        assert_eq!(wake, Wake::Open);
        let opening = opening.expect("a thread opens the window");
        assert!(held.is_woken());
        assert!(
            !held.idle_exit_due(Some(IDLE_EXIT * 10)),
            "the person's app now"
        );

        // What the boot thread does (`start`): the engine, then the server.
        let engine = engine_in(dir.path());
        *held.engine.lock().unwrap() = Some(engine.clone());
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let state = Arc::new(lodestash_api::ServerState::new(engine.clone()));
        *held.served.lock().unwrap() = Some(Ok((state, 4242)));
        finished(opening);

        let asked = shell.asked();
        let tail: Vec<&str> = asked
            .iter()
            .map(String::as_str)
            .filter(|a| !a.starts_with("show"))
            .collect();
        assert_eq!(
            tail,
            [
                "windowed",
                "open",
                "focus",
                "attach main",
                "sign_in main 4242"
            ],
            "{asked:?}"
        );
        assert!(
            !asked.iter().any(|a| a.contains("failed")),
            "no failure shown: {asked:?}"
        );

        // A second launch by the person: the window is there, so it is brought forward — never a
        // second window; a headless one still changes nothing.
        let (wake, opening) = second_launch(&shell, Launch::of(&person), &held);
        assert_eq!((wake, opening.is_none()), (Wake::Focus, true));
        let (wake, _) = second_launch(&shell, Launch::of(&headless), &held);
        assert_eq!(wake, Wake::Ignore);
        let after = shell.asked();
        assert_eq!(&after[asked.len()..], ["focus"]);
        assert_eq!(after.iter().filter(|a| *a == "open").count(), 1);
    }

    /// Two launches before the window exists open it once: the second only asks for focus.
    #[test]
    fn a_wake_already_opening_the_window_is_not_repeated() {
        let shell = Recorder::default();
        let held = Arc::new(Held::default());
        assert!(held.wake(), "a wake already under way");
        let (wake, opening) = second_launch(&shell, Launch::Person, &held);
        assert_eq!((wake, opening.is_none()), (Wake::Open, true));
        assert_eq!(shell.asked(), ["focus"]);
    }

    /// A server that could not start is said in the woken window, as the window mode says it, and
    /// nothing is signed in.
    #[test]
    fn a_woken_window_whose_server_could_not_start_says_so_and_signs_nothing_in() {
        let dir = tempfile::tempdir().unwrap();
        let shell = Recorder::default();
        let held = Arc::new(Held::default());
        let engine = engine_in(dir.path());
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        *held.engine.lock().unwrap() = Some(engine.clone());
        *held.served.lock().unwrap() = Some(Err("the port is taken".into()));

        let (_, opening) = second_launch(&shell, Launch::Person, &held);
        finished(opening.expect("a thread opens the window"));
        let asked = shell.asked();
        assert_eq!(
            asked.last().map(String::as_str),
            Some("show main failed api_unavailable"),
            "{asked:?}"
        );
        assert!(
            !asked
                .iter()
                .any(|a| a.starts_with("attach") || a.starts_with("sign_in")),
            "{asked:?}"
        );
    }
}
