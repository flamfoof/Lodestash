//! `--serve` and `--background` (v2 plan Task 3.5), through the real binary on temp dirs: the
//! catalog, config, cache, handshake and UI are all the test's own (`LODESTASH_CATALOG`,
//! `LODESTASH_CONFIG_DIR`, `LODESTASH_CACHE_DIR`, `LODESTASH_ENGINE_JSON`, `LODESTASH_WEB_DIST`);
//! nothing reads or writes the user's. No window is opened.
//!
//! **Time budget.** Starting a debug build of the app and creating a catalog takes seconds, so the
//! start-up step of each test declares [`START`] (15 s) — and, for the MCP launch, the launcher's
//! own 20 s wait; every step after it is held to the project's 5 s.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The start-up budget: spawn the binary, create the catalog, bind, publish.
const START: Duration = Duration::from_secs(15);
const STEP: Duration = Duration::from_secs(5);

/// Temp locations for everything the app would otherwise take from the user's profile.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let dist = dir.path().join("dist");
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><title>fixture ui</title><script type=module src=/assets/app.js></script>",
        )
        .unwrap();
        std::fs::write(dist.join("assets").join("app.js"), "export {};").unwrap();
        Self { dir }
    }

    fn handshake(&self) -> PathBuf {
        self.dir.path().join("engine.json")
    }

    fn env(&self, cmd: &mut Command) {
        let p = self.dir.path();
        cmd.env("LODESTASH_CATALOG", p.join("catalog.db"))
            .env("LODESTASH_CONFIG_DIR", p.join("config"))
            .env("LODESTASH_CACHE_DIR", p.join("cache"))
            .env("LODESTASH_ENGINE_JSON", self.handshake())
            .env("LODESTASH_WEB_DIST", p.join("dist"))
            .env("LODESTASH_NO_PREVIEW_DRAIN", "1")
            .env("RUST_LOG", "warn");
    }
}

/// A raw HTTP/1.1 exchange: status, headers (lowercased names), body.
fn http(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(STEP)).unwrap();
    let mut req =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a header block");
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .expect("a status line");
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    (status, headers, raw[split + 4..].to_vec())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn read_handshake(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Kills a process by pid when dropped — the background app outlives everything that started it.
struct KillOnDrop(Option<u32>);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let Some(pid) = self.0 else { return };
        let _ = if cfg!(windows) {
            Command::new("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
        } else {
            Command::new("kill").args(["-9", &pid.to_string()]).status()
        };
        // Let it release the catalog before the temp dir goes.
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// `--serve` prints one URL; following it signs the person in and lands on the UI's `index.html`
/// with the session cookie; `/v1/status` answers ready; the handshake names this binary; closing
/// stdin ends the process and takes the handshake with it.
#[test]
fn serve_prints_a_url_that_signs_in_and_ends_when_stdin_closes() {
    let sandbox = Sandbox::new();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lodestash-desktop"));
    cmd.arg("--serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    sandbox.env(&mut cmd);
    let mut child: Child = cmd.spawn().expect("spawn lodestash-desktop --serve");
    let _guard = KillOnDrop(Some(child.id()));

    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut stderr = child.stderr.take().unwrap();
    let log = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let url = lines
        .recv_timeout(START)
        .expect("--serve printed its sign-in line");
    let rest = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap_or_else(|| panic!("not a loopback URL: {url}"));
    let (port, path) = rest.split_once('/').unwrap();
    let port: u16 = port.parse().unwrap();
    assert!(path.starts_with("session?code="), "{url}");

    let (status, headers, _) = http(port, "GET", &format!("/{path}"), &[]);
    assert_eq!(status, 303);
    assert_eq!(header(&headers, "location"), Some("/"));
    let cookie = header(&headers, "set-cookie")
        .expect("a session cookie")
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let (status, headers, body) = http(port, "GET", "/", &[("Cookie", &cookie)]);
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains("fixture ui"));
    assert!(header(&headers, "content-security-policy")
        .is_some_and(|csp| csp.contains("script-src 'self'")));

    let (status, _, body) = http(port, "GET", "/v1/status", &[("Cookie", &cookie)]);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let status_body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(status_body["state"], "ready", "{status_body}");

    // This process has no window and runs under profile overrides (the sandbox): it must not
    // act on the desktop. The person's own session asking for a dialog or a link is answered
    // `503 unavailable` — and nothing opens on anyone's screen (`boot::acts_on_the_desktop`).
    let origin = format!("http://127.0.0.1:{port}");
    for path in ["/v1/system/pick-folder", "/v1/system/pick-file"] {
        let (status, _, body) = http(
            port,
            "POST",
            path,
            &[
                ("Cookie", &cookie),
                ("Origin", &origin),
                ("Content-Length", "0"),
            ],
        );
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (503, Some("unavailable")),
            "{path}: {body}"
        );
    }
    // No window, no drag-in: the drop the window would hand over is the desktop's too.
    let (status, _, body) = http(port, "GET", "/v1/system/drop", &[("Cookie", &cookie)]);
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (503, Some("unavailable")),
        "/v1/system/drop: {body}"
    );

    // Its log file is inside the overridden profile — `<LODESTASH_CONFIG_DIR>/logs` — never the
    // person's (release review M8), and ABOUT names that folder and this build (M9).
    let logs = sandbox.dir.path().join("config").join("logs");
    let names: Vec<String> = std::fs::read_dir(&logs)
        .unwrap_or_else(|e| panic!("{}: {e}", logs.display()))
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("lodestash-app.") && n.ends_with(".log")),
        "{names:?}"
    );
    let (status, _, body) = http(port, "GET", "/v1/about", &[("Cookie", &cookie)]);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let about: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(about["version"], env!("CARGO_PKG_VERSION"), "{about}");
    let logs_row = about["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["place"] == "logs")
        .cloned()
        .unwrap();
    assert_eq!(logs_row["path"], logs.to_string_lossy().as_ref(), "{about}");
    assert_eq!(logs_row["exists"], true, "{about}");
    // A cargo build has no notices beside it (the installer puts them there).
    assert_eq!(about["notices"], false, "{about}");

    let hs = read_handshake(&sandbox.handshake());
    assert_eq!(hs["port"], port);
    assert_eq!(hs["pid"], child.id());
    let exe = PathBuf::from(hs["exe"].as_str().expect("the handshake names its binary"));
    assert_eq!(
        std::fs::canonicalize(exe).unwrap(),
        std::fs::canonicalize(env!("CARGO_BIN_EXE_lodestash-desktop")).unwrap()
    );

    drop(child.stdin.take());
    let until = Instant::now() + STEP;
    let exit = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < until, "--serve outlived its stdin");
        std::thread::sleep(Duration::from_millis(50));
    };
    let log = log.join().unwrap();
    assert!(exit.success(), "{exit:?}\n{log}");
    assert!(
        lines.recv_timeout(Duration::from_millis(100)).is_err(),
        "--serve printed more than its one line"
    );
    assert!(
        !sandbox.handshake().exists(),
        "the handshake outlived the process"
    );
}

/// `lodestash-mcp` with no app running launches the real binary with `--background`, waits for its
/// handshake and sends the call — which the app answers.
#[test]
fn the_mcp_server_launches_the_real_app_in_the_background() {
    let sandbox = Sandbox::new();
    let app = PathBuf::from(env!("CARGO_BIN_EXE_lodestash-desktop"));
    let mcp_name = if cfg!(windows) {
        "lodestash-mcp.exe"
    } else {
        "lodestash-mcp"
    };
    let mcp_exe = app.with_file_name(mcp_name);
    assert!(
        mcp_exe.is_file(),
        "{} is not built — run `cargo test --workspace`, which builds every binary",
        mcp_exe.display()
    );

    let mut cmd = Command::new(&mcp_exe);
    cmd.env("LODESTASH_APP", &app)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    sandbox.env(&mut cmd);
    let mut mcp = cmd.spawn().expect("spawn lodestash-mcp");
    let mut stdin = mcp.stdin.take().unwrap();
    let stdout = mcp.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut app_guard = KillOnDrop(None);
    let mut send = |msg: serde_json::Value| {
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
    };
    let reply_to = |id: i64, budget: Duration| {
        let until = Instant::now() + budget;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let line = lines
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no reply to #{id}"));
            let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
            if reply["id"] == id {
                return reply;
            }
        }
    };
    send(
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "lodestash-desktop tests", "version": "0"}}}),
    );
    let init = reply_to(1, STEP);
    assert!(init["result"]["protocolVersion"].is_string(), "{init}");
    send(serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    send(
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "search_assets", "arguments": {"query": "anything"}}}),
    );
    // The launcher's own wait (20 s) plus the call.
    let reply = reply_to(2, Duration::from_secs(30));
    if sandbox.handshake().exists() {
        app_guard.0 = read_handshake(&sandbox.handshake())["pid"]
            .as_u64()
            .map(|p| p as u32);
    }
    let result = &reply["result"];
    assert_eq!(result["isError"], false, "{reply}");
    assert_eq!(
        result["structuredContent"]["results"],
        serde_json::json!([]),
        "{reply}"
    );

    let hs = read_handshake(&sandbox.handshake());
    assert_ne!(hs["pid"], mcp.id(), "the app is its own process");
    assert_eq!(
        std::fs::canonicalize(hs["exe"].as_str().unwrap()).unwrap(),
        std::fs::canonicalize(&app).unwrap(),
        "the launched app is the real binary"
    );
    let _ = mcp.kill();
    let _ = mcp.wait();
}

/// `--background` holding a single-instance lock under its windowless event loop (ADR-0034),
/// on the sandbox's own lock — `LODESTASH_INSTANCE_ID` on a private profile, never the person's
/// lock, and no window anywhere: it publishes and serves as the headless one did; a second
/// `--background` of the same profile reaches it through the OS's single-instance channel, is
/// ignored there and exits at once without publishing; the first serves on, its handshake its
/// own. (A *normal* second launch would open the first one's window, so it is not run here: that
/// decision is `window::on_second_launch`'s, unit-tested; the wake it leads to is driven at its
/// seam by `background`'s `a_normal_launch_wakes_the_background_instance_into_one_signed_in_window`.)
///
/// Every platform's channel: a window message on Windows, a socket under `/tmp` on macOS, a D-Bus
/// name on Linux. Linux needs what the lock is made of there — a display (`holds_the_instance`
/// keeps the plain headless `--background`, with no lock, without one) and a session bus (the
/// plugin takes its name on it) — and a session without them skips the test, saying why
/// ([`lock_unavailable_here`]); CI's Linux leg runs it again under `xvfb-run dbus-run-session`
/// with `REQUIRE_LOCK_TEST=1`, which turns that skip into a failure.
#[test]
fn a_background_instance_holds_its_lock_and_a_second_background_launch_leaves_it_alone() {
    if let Some(why) = lock_unavailable_here(|name| std::env::var_os(name)) {
        assert!(
            std::env::var_os("REQUIRE_LOCK_TEST").is_none(),
            "REQUIRE_LOCK_TEST is set, but {why}"
        );
        eprintln!("skipped: {why}");
        return;
    }
    let sandbox = Sandbox::new();
    let instance = format!(
        "test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let background = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_lodestash-desktop"));
        cmd.arg("--background")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        sandbox.env(&mut cmd);
        cmd.env("LODESTASH_INSTANCE_ID", &instance)
            .env("RUST_LOG", "lodestash_desktop=info")
            .env("NO_COLOR", "1");
        cmd
    };
    let mut first = background().spawn().expect("spawn the first --background");
    let _guard = KillOnDrop(Some(first.id()));
    let mut stderr = first.stderr.take().unwrap();
    let log = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let until = Instant::now() + START;
    let port = loop {
        if let Ok(bytes) = std::fs::read(sandbox.handshake()) {
            if let Ok(hs) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                if hs["pid"] == first.id() {
                    break hs["port"].as_u64().unwrap() as u16;
                }
            }
        }
        assert!(
            first.try_wait().unwrap().is_none(),
            "the background app exited before publishing"
        );
        assert!(Instant::now() < until, "no handshake within {START:?}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let token = read_handshake(&sandbox.handshake())["token"]
        .as_str()
        .unwrap()
        .to_string();
    let bearer = format!("Bearer {token}");
    let (status, _, body) = http(port, "GET", "/v1/status", &[("Authorization", &bearer)]);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));

    // The second launch meets the lock: handed over and gone, well inside a step.
    let began = Instant::now();
    let mut second = background().spawn().expect("spawn the second --background");
    let exit = loop {
        if let Some(status) = second.try_wait().unwrap() {
            break status;
        }
        if began.elapsed() > STEP {
            let _ = second.kill();
            panic!("the second --background did not leave within {STEP:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(exit.success(), "{exit:?}");
    assert_eq!(
        read_handshake(&sandbox.handshake())["pid"],
        first.id(),
        "the second launch published nothing"
    );
    assert!(first.try_wait().unwrap().is_none(), "the first one left");
    let (status, _, _) = http(port, "GET", "/v1/status", &[("Authorization", &bearer)]);
    assert_eq!(status, 200, "the first one still serves");

    drop(_guard);
    let log = log.join().unwrap();
    assert!(
        log.contains("another headless launch of this profile: ignored"),
        "the first instance heard the second through the lock:\n{log}"
    );
}

/// Why this session cannot hold the single-instance lock under `--background`, if it cannot. Only
/// Linux can lack it: there the lock is a D-Bus name on the session bus
/// (`DBUS_SESSION_BUS_ADDRESS`, or the bus under `XDG_RUNTIME_DIR` where zbus looks without it),
/// and `--background` takes it only where a window could open (`DISPLAY` or `WAYLAND_DISPLAY`).
fn lock_unavailable_here(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let set = |name: &str| var(name).is_some_and(|v| !v.is_empty());
    if !set("DISPLAY") && !set("WAYLAND_DISPLAY") {
        return Some(
            "no display (DISPLAY, WAYLAND_DISPLAY): --background keeps the headless mode, with no \
             lock, where no window could open"
                .into(),
        );
    }
    let bus = set("DBUS_SESSION_BUS_ADDRESS")
        || var("XDG_RUNTIME_DIR").is_some_and(|dir| Path::new(&dir).join("bus").exists());
    if !bus {
        return Some(
            "no session bus (DBUS_SESSION_BUS_ADDRESS): the single-instance lock is a D-Bus name \
             on Linux"
                .into(),
        );
    }
    None
}

/// The skip is Linux's alone and names what is missing; elsewhere the lock is always there.
#[test]
fn the_lock_test_skips_only_where_linux_lacks_a_display_or_a_session_bus() {
    fn vars(
        list: &'static [(&'static str, &'static str)],
    ) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        move |name| {
            list.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| std::ffi::OsString::from(v))
        }
    }
    let none = lock_unavailable_here(vars(&[]));
    let no_bus = lock_unavailable_here(vars(&[("DISPLAY", ":99")]));
    let both = lock_unavailable_here(vars(&[
        ("WAYLAND_DISPLAY", "wayland-0"),
        ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
    ]));
    if cfg!(target_os = "linux") {
        assert!(none.is_some_and(|why| why.contains("no display")));
        assert!(no_bus.is_some_and(|why| why.contains("no session bus")));
        assert_eq!(both, None);
    } else {
        assert_eq!((none, no_bus, both), (None, None, None));
    }
}
