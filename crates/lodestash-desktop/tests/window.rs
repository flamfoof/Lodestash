//! The window, through the real binary (v2 plan P5 Task 5.1). **These open a real window**, so
//! they are `#[ignore]`d — a headless CI has no display — and run on request:
//!
//! ```sh
//! cargo test -p lodestash-desktop --test window -- --ignored --test-threads=1
//! ```
//!
//! Everything the app would take from the person's profile is the test's own, as in `serve.rs`
//! (`LODESTASH_CATALOG`, `_CONFIG_DIR`, `_CACHE_DIR`, `_ENGINE_JSON`, `_WEB_DIST`): a process under
//! those overrides is not the person's app (`boot::Profile`) — it does not take the single-instance
//! lock, focus their window, or touch their window geometry or webview store. Each test ends the
//! process it started.
//!
//! What a test can see of a window is what the shell logs about it: the page that finished loading
//! (without its query) and the page's title. The shell's own page sets its title from the notice,
//! and the fixture UI has a title of its own, so a title in the log is that page, rendered.
//!
//! **Time budget.** A debug build's first window (WebView2 start-up included) takes seconds: each
//! wait declares [`WINDOW`] (30 s).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(30);

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    /// A profile of the test's own whose UI is one page running `script`.
    fn new(script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let dist = dir.path().join("dist");
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><title>fixture ui</title><script type=module src=/assets/app.js></script>",
        )
        .unwrap();
        std::fs::write(dist.join("assets").join("app.js"), script).unwrap();
        Self { dir }
    }

    fn handshake(&self) -> PathBuf {
        self.dir.path().join("engine.json")
    }

    fn command(&self, args: &[&str]) -> Command {
        let p = self.dir.path();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_lodestash-desktop"));
        cmd.args(args)
            .env("LODESTASH_CATALOG", p.join("catalog.db"))
            .env("LODESTASH_CONFIG_DIR", p.join("config"))
            .env("LODESTASH_CACHE_DIR", p.join("cache"))
            .env("LODESTASH_ENGINE_JSON", self.handshake())
            .env("LODESTASH_WEB_DIST", p.join("dist"))
            .env("LODESTASH_NO_PREVIEW_DRAIN", "1")
            .env("RUST_LOG", "lodestash_desktop=info")
            .env("NO_COLOR", "1");
        cmd
    }
}

/// A spawned app and its log, ended when dropped.
struct App {
    child: Child,
    log: mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl App {
    fn window(sandbox: &Sandbox) -> Self {
        let mut child = sandbox
            .command(&[])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn lodestash-desktop");
        let stderr = child.stderr.take().unwrap();
        let (tx, log) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            log,
            seen: Vec::new(),
        }
    }

    /// Wait for a log line that has every one of `parts`.
    fn wait_for(&mut self, parts: &[&str]) -> String {
        let until = Instant::now() + WINDOW;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.log.recv_timeout(left) {
                Ok(line) => {
                    self.seen.push(line.clone());
                    if parts.iter().all(|p| line.contains(p)) {
                        return line;
                    }
                }
                Err(_) => panic!(
                    "no log line with {parts:?} within {WINDOW:?}; the log:\n{}",
                    self.seen.join("\n")
                ),
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // The webview's helper processes are the window's children: end the tree.
        if cfg!(windows) {
            let _ = Command::new("taskkill")
                .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn get(port: u16, path: &str, token: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n\
         Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .expect("a status line");
    (status, raw)
}

fn handshake(sandbox: &Sandbox) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(sandbox.handshake()).unwrap()).unwrap()
}

/// The whole path: the window opens on the shell's page, the engine starts, and the window signs
/// in through `/session` and lands on the UI the server serves.
#[test]
#[ignore = "opens a window"]
fn the_window_signs_in_and_lands_on_the_ui() {
    let sandbox = Sandbox::new("export {};");
    let mut app = App::window(&sandbox);

    // The UI's own page, reached through the one-time code: `/session` answered the cookie and
    // the redirect, or the page would be the 401 envelope and not this title.
    app.wait_for(&["page title", "fixture ui"]);
    let log = app.seen.join("\n");
    assert!(
        log.contains("Lodestash is starting"),
        "the shell's page was not shown first:\n{log}"
    );
    assert!(!log.contains("code="), "a sign-in code was logged:\n{log}");
    assert!(!log.contains("refused"), "a navigation was refused:\n{log}");

    app.wait_for(&["page loaded", "http://127.0.0.1:"]);
    let log = app.seen.join("\n");
    let h = handshake(&sandbox);
    assert_eq!(
        h["pid"],
        app.child.id(),
        "the window publishes its own handshake"
    );
    let port = h["port"].as_u64().unwrap() as u16;
    let (status, body) = get(port, "/v1/status", h["token"].as_str().unwrap());
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""state":"ready""#), "{body}");
    assert!(
        log.contains(&format!("http://127.0.0.1:{port}/")),
        "the page loaded is not the engine's origin:\n{log}"
    );
}

/// A catalog another instance holds: the window says so, binds nothing, and the owner's handshake
/// is left as it was.
#[test]
#[ignore = "opens a window"]
fn a_held_catalog_is_a_notice_not_a_blank_window() {
    let sandbox = Sandbox::new("export {};");
    let mut owner = sandbox
        .command(&["--serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn --serve");
    let mut line = String::new();
    BufReader::new(owner.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.starts_with("http://127.0.0.1:"), "{line}");
    let before = handshake(&sandbox);
    assert_eq!(before["pid"], owner.id());

    let mut app = App::window(&sandbox);
    app.wait_for(&["page title", "Lodestash is already open"]);
    let log = app.seen.join("\n");
    assert!(log.contains("catalog_locked"), "{log}");
    assert_eq!(
        handshake(&sandbox),
        before,
        "the owner's handshake was written over"
    );

    drop(app);
    drop(owner.stdin.take());
    let _ = owner.wait();
}

/// The window may not leave the app's own origin, whatever a page asks.
#[test]
#[ignore = "opens a window"]
fn a_page_cannot_take_the_window_elsewhere() {
    let sandbox = Sandbox::new(r#"location.href = "https://example.invalid/elsewhere?x=1";"#);
    let mut app = App::window(&sandbox);
    app.wait_for(&["page title", "fixture ui"]);
    let refused = app.wait_for(&["navigation refused"]);
    assert!(
        refused.contains("https://example.invalid/elsewhere"),
        "{refused}"
    );
    assert!(
        !refused.contains("x=1"),
        "a refused URL is logged without its query"
    );
    assert!(
        !app.seen
            .iter()
            .any(|l| l.contains("page loaded") && l.contains("example.invalid")),
        "the window went there:\n{}",
        app.seen.join("\n")
    );
}
