//! The MCP server's supervisor, against a stand-in child: this test binary run again as
//! [`fake_server`] (it prints an endpoint and waits for stdin to close, or dies, or says nothing).
//! The real `lodestash-mcp` is driven end to end in `crates/lodestash-mcp/tests/supervised.rs`.
//!
//! Every engine is on a temp profile (`EngineConfig::under`: no OS credential store) and every
//! child is stopped before its test ends — each test waits for the child's own "left" line.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lodestash_protocol::dto::{McpServerState, NoInput};
use lodestash_protocol::{codes, Caller, Operations};

use super::*;
use crate::{Engine, EngineConfig};

const FAKE_MODE: &str = "LODESTASH_FAKE_MCP";
const FAKE_OUT: &str = "LODESTASH_FAKE_MCP_OUT";
const PATIENCE: Duration = Duration::from_secs(10);

/// The stand-in server. Run as a test it does nothing; run by a supervisor (`FAKE_MODE` set) it
/// appends `start <pid> <port> <token>` to `FAKE_OUT`, then — by mode — prints its endpoint
/// (`listen`), says nothing (`silent`) or writes a bind error and exits 1 (`die`); then waits for
/// its stdin to close, appends `left <pid>` and exits.
#[test]
fn fake_server() {
    let Some(mode) = std::env::var_os(FAKE_MODE) else {
        return;
    };
    let out = PathBuf::from(std::env::var_os(FAKE_OUT).expect("FAKE_OUT"));
    let args: Vec<String> = std::env::args().collect();
    let port = args
        .iter()
        .position(|a| a == "--http")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();
    let token = std::env::var(TOKEN_ENV).unwrap_or_default();
    let pid = std::process::id();
    note(&out, &format!("start {pid} {port} {token}"));
    match mode.to_str() {
        Some("die") => {
            eprintln!(
                "ERROR lodestash_mcp: the MCP server stopped e=127.0.0.1:{port}: address in use"
            );
            std::process::exit(1);
        }
        Some("silent") => {}
        _ => {
            let mut stdout = std::io::stdout();
            // On a line of its own: the harness has already written `test … ... ` without one.
            let _ = writeln!(stdout, "\nhttp://127.0.0.1:{port}/mcp");
            let _ = stdout.flush();
        }
    }
    let mut stdin = std::io::stdin();
    let mut buf = [0u8; 64];
    while matches!(stdin.read(&mut buf), Ok(n) if n > 0) {}
    note(&out, &format!("left {pid}"));
    std::process::exit(0);
}

fn note(out: &Path, line: &str) {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)
        .expect("fake out");
    writeln!(f, "{line}").expect("note");
}

/// This binary, run as [`fake_server`] in `mode`, noting to `out`.
fn fake(mode: &str, out: &Path) -> McpLaunch {
    McpLaunch {
        program: std::env::current_exe().expect("test exe"),
        args: [
            "--exact",
            "mcp_server::tests::fake_server",
            "--nocapture",
            "--test-threads",
            "1",
            "--",
        ]
        .map(OsString::from)
        .to_vec(),
        env: vec![
            (FAKE_MODE.into(), mode.into()),
            (FAKE_OUT.into(), out.as_os_str().to_owned()),
        ],
    }
}

/// What the stand-ins noted: `(pid, port, token)` per start, and the pids that left.
#[derive(Debug, Default)]
struct Notes {
    starts: Vec<(u32, u16, String)>,
    left: Vec<u32>,
}

fn notes(out: &Path) -> Notes {
    let mut n = Notes::default();
    for line in std::fs::read_to_string(out).unwrap_or_default().lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        match parts.as_slice() {
            ["start", pid, port, token] => n.starts.push((
                pid.parse().unwrap(),
                port.parse().unwrap_or(0),
                token.to_string(),
            )),
            ["left", pid] => n.left.push(pid.parse().unwrap()),
            _ => {}
        }
    }
    n
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !ok() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn state_of(engine: &Engine) -> McpServerState {
    engine.mcp_server().status().state
}

fn engine(root: &Path) -> Engine {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed");
    let engine = Engine::start(cfg);
    engine.wait_settled(PATIENCE);
    engine
}

fn switch(engine: &Engine, on: bool, port: u16) {
    engine
        .config_store()
        .update(|c| {
            c.mcp_http_enabled = on;
            c.mcp_http_port = port;
        })
        .expect("save");
}

/// Every start has left: no stand-in outlives its test.
fn all_left(out: &Path) {
    until("every child to leave", || {
        let n = notes(out);
        n.starts.iter().all(|(pid, ..)| n.left.contains(pid))
    });
}

/// The whole life: off → on (listening, the token in the child's environment and nowhere else) →
/// off (the child leaves) — each step on the change feed.
#[test]
fn the_switch_starts_and_stops_the_server_with_the_token_in_its_environment_only() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    assert_eq!(
        state_of(&engine),
        McpServerState::Unavailable,
        "nothing attached yet"
    );
    engine.attach_mcp_server(fake("listen", &out));
    assert_eq!(state_of(&engine), McpServerState::Off);

    let changes = engine.jobs().changes().clone();
    let before = changes.take_pending().config_gen;
    switch(&engine, true, 47_311);
    until("listening", || {
        state_of(&engine) == McpServerState::Listening
    });
    let status = engine.mcp_server().status();
    assert_eq!(status.endpoint, "http://127.0.0.1:47311/mcp");
    assert!(status.enabled && status.error.is_none());
    assert!(
        !status.token_kept,
        "a temp profile holds the token in memory"
    );
    assert!(
        changes.take_pending().config_gen >= before + 3,
        "the save, starting and listening are announced"
    );

    let token = engine
        .reveal_mcp_token(&Caller::Ui, NoInput {})
        .expect("the person may see it")
        .token;
    assert!(
        token.starts_with("lode-mcp-") && token.len() == 73,
        "{token}"
    );
    let n = notes(&out);
    assert_eq!(n.starts.len(), 1);
    assert_eq!(
        (n.starts[0].1, n.starts[0].2.as_str()),
        (47_311, token.as_str())
    );
    // Nowhere else: not this process's environment, not the config, not the settings or status.
    assert!(std::env::var_os(TOKEN_ENV).is_none());
    let config = std::fs::read_to_string(engine.config().config_path()).unwrap();
    assert!(!config.contains(&token), "the token is in config.json");
    for answer in [
        serde_json::to_string(&engine.config_store().settings()).unwrap(),
        serde_json::to_string(&engine.mcp_server().status()).unwrap(),
    ] {
        assert!(!answer.contains(&token), "{answer}");
    }

    switch(&engine, false, 47_311);
    until("off", || state_of(&engine) == McpServerState::Off);
    all_left(&out);
    engine.stop_mcp_server();
}

/// ↻ Regenerate: a new token, and the running server restarts on it — the old child leaves, and
/// the new one has the new token. With no config write at all, the restart is still announced.
#[test]
fn regenerating_restarts_the_server_on_the_new_token() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    engine.attach_mcp_server(fake("listen", &out));
    switch(&engine, true, 47_312);
    until("listening", || {
        state_of(&engine) == McpServerState::Listening
    });
    let old = engine.mcp_server().token();
    let changes = engine.jobs().changes().clone();
    let before = changes.take_pending().config_gen;

    let status = engine
        .regenerate_mcp_token(&Caller::Ui, NoInput {})
        .expect("regenerate");
    assert!(!serde_json::to_string(&status)
        .unwrap()
        .contains("lode-mcp-"));
    let new = engine.mcp_server().token();
    assert_ne!(old, new);
    until("a second start", || notes(&out).starts.len() == 2);
    until("listening again", || {
        state_of(&engine) == McpServerState::Listening
    });
    let n = notes(&out);
    assert_eq!(n.starts[1].2, new, "the new child has the new token");
    assert!(n.left.contains(&n.starts[0].0), "the old child left");
    assert!(
        changes.take_pending().config_gen > before,
        "the restart is announced"
    );

    engine.stop_mcp_server();
    all_left(&out);
}

/// A child that dies is `failed` with its last stderr line, and is not restarted behind the
/// person's back; a new port is the person asking again.
#[test]
fn a_server_that_dies_is_failed_with_why_and_waits_for_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    engine.attach_mcp_server(fake("die", &out));
    switch(&engine, true, 47_313);
    until("failed", || state_of(&engine) == McpServerState::Failed);
    let error = engine.mcp_server().status().error.unwrap();
    assert!(error.contains("address in use"), "{error}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(notes(&out).starts.len(), 1, "restarted on its own");

    // Saving something else is not asking again.
    engine.config_store().update(|c| c.volume = 0.3).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(notes(&out).starts.len(), 1);

    switch(&engine, true, 47_314);
    until("a second start", || notes(&out).starts.len() == 2);
    assert_eq!(notes(&out).starts[1].1, 47_314);
    engine.stop_mcp_server();
}

/// A child that never says it listens is stopped after [`START_WAIT`] and reported. Too slow for
/// the suite at 10 s, so this one waits on a silent child only as long as it takes to see it
/// `starting`, then leaving.
#[test]
fn leaving_stops_a_child_that_never_said_it_listens() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    engine.attach_mcp_server(fake("silent", &out));
    switch(&engine, true, 47_315);
    until("a start", || notes(&out).starts.len() == 1);
    assert_eq!(state_of(&engine), McpServerState::Starting);
    // Dropping the last handle of the engine stops it too.
    drop(engine);
    all_left(&out);
}

/// A test credential store standing for the OS one: it survives the engine.
#[derive(Clone, Default)]
struct Vault(Arc<Mutex<Option<String>>>);

impl SecretStore for Vault {
    fn load(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn store(&self, secret: &str) -> bool {
        *self.0.lock().unwrap() = Some(secret.into());
        true
    }
    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

/// Owner question 3 of the MCP HTTP plan, answered for now: the token stays until ↻ Regenerate.
/// A restart (a second engine on the same credential store) reads the same token back.
#[test]
fn the_token_is_kept_until_it_is_regenerated() {
    let vault = Vault::default();
    let dir = tempfile::tempdir().unwrap();
    let first = {
        let engine = engine(dir.path());
        engine.set_mcp_token_store(Box::new(vault.clone()));
        assert!(engine.mcp_server().status().token_kept);
        engine.mcp_server().token()
    };
    assert_eq!(vault.load().as_deref(), Some(first.as_str()));
    let engine = engine(dir.path());
    engine.set_mcp_token_store(Box::new(vault.clone()));
    assert_eq!(engine.mcp_server().token(), first, "a restart keeps it");
    engine.mcp_server().regenerate();
    let second = engine.mcp_server().token();
    assert_ne!(second, first);
    assert_eq!(vault.load(), Some(second));

    // A stored value the server would refuse is replaced, not handed to it.
    *vault.0.lock().unwrap() = Some("short".into());
    let engine2 = {
        drop(engine);
        let e = self::engine(dir.path());
        e.set_mcp_token_store(Box::new(vault.clone()));
        e
    };
    let third = engine2.mcp_server().token();
    assert!(usable(&third) && third != "short");
}

/// The same credential store, refusing every write (locked, full, its service gone) but still
/// reading and clearing.
#[derive(Clone)]
struct JammedVault(Vault);

impl SecretStore for JammedVault {
    fn load(&self) -> Option<String> {
        self.0.load()
    }
    fn store(&self, _: &str) -> bool {
        false
    }
    fn clear(&self) {
        self.0.clear();
    }
}

/// ↻ Regenerate when the credential store will not take the new token (review-fixes-1 #5): the
/// revoked one must not stay there to be loaded — and accepted — on the next start.
#[test]
fn a_regenerate_the_store_refuses_still_revokes_the_stored_token() {
    let vault = Vault::default();
    let dir = tempfile::tempdir().unwrap();
    let revoked = {
        let engine = engine(dir.path());
        engine.set_mcp_token_store(Box::new(vault.clone()));
        engine.mcp_server().token()
    };
    let engine = engine(dir.path());
    engine.set_mcp_token_store(Box::new(JammedVault(vault.clone())));
    assert_eq!(engine.mcp_server().token(), revoked, "read back as before");
    let status = engine.mcp_server().regenerate();
    let fresh = engine.mcp_server().token();
    assert_ne!(fresh, revoked);
    assert!(!status.token_kept, "held for this run only, and said so");
    assert_eq!(
        vault.load(),
        None,
        "the revoked token is still in the store"
    );
    drop(engine);

    let restarted = self::engine(dir.path());
    restarted.set_mcp_token_store(Box::new(vault.clone()));
    let next = restarted.mcp_server().token();
    assert_ne!(next, revoked, "a restart brought the revoked token back");
}

/// Only the person's own profile keeps the token in the OS credential store.
#[test]
fn only_the_persons_own_profile_uses_the_os_credential_store() {
    assert!(token_in_os_store(true, false));
    assert!(!token_in_os_store(false, false), "a private config");
    assert!(!token_in_os_store(true, true), "a LODESTASH_* override");
    assert!(!token_in_os_store(false, true));
}

/// An agent never gets the token or rotates it, whatever let it through; a port outside the range
/// is refused before it is saved; an unattached or refused engine spawns nothing.
#[test]
fn the_token_is_the_persons_and_nothing_runs_unattached() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    for err in [
        engine
            .reveal_mcp_token(&Caller::Agent, NoInput {})
            .unwrap_err(),
        engine
            .regenerate_mcp_token(&Caller::Agent, NoInput {})
            .unwrap_err(),
    ] {
        assert_eq!(err.code, codes::DENIED);
    }

    let mut s = engine.config_store().settings();
    for port in [0, 80, 1023] {
        s.agents.mcp_http_port = Some(port);
        let err = engine.update_settings(&Caller::Ui, s.clone()).unwrap_err();
        assert_eq!(err.code, "invalid_argument", "{port}");
    }
    assert_eq!(engine.config_store().get().mcp_http_port, 4319);
    s.agents.mcp_http_port = None;
    s.agents.mcp_http_enabled = true;
    let stored = engine.update_settings(&Caller::Ui, s).expect("save");
    assert_eq!(
        stored.agents.mcp_http_port,
        Some(4319),
        "absent keeps the port"
    );

    // Switched on, but no launch attached: unavailable, with why.
    let status = engine.mcp_server().status();
    assert_eq!(status.state, McpServerState::Unavailable);
    assert!(status.error.is_some());
    engine.refuse_mcp_server("not on this profile");
    assert_eq!(
        engine.mcp_server().status().error.as_deref(),
        Some("not on this profile")
    );
    engine.stop_mcp_server();
}
