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
const FAKE_LIFE: &str = "LODESTASH_FAKE_MCP_LIFE";
const PATIENCE: Duration = Duration::from_secs(10);

/// The stand-in server. Run as a test it does nothing; run by a supervisor (`FAKE_MODE` set) it
/// appends `start <pid> <port> <token>` to `FAKE_OUT`, then — by mode — prints its endpoint
/// (`listen`), says nothing (`silent`), writes a bind error and exits 1 (`die`), or prints its
/// endpoint and crashes after `FAKE_LIFE` milliseconds (`flaky`); then waits for its stdin to
/// close, appends `left <pid>` and exits.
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
    let destinations = std::env::var(DESTINATION_TOKENS_ENV).unwrap_or_else(|_| "-".into());
    let pid = std::process::id();
    note(&out, &format!("start {pid} {port} {token} {destinations}"));
    match mode.to_str() {
        Some("die") => {
            eprintln!(
                "ERROR lodestash_mcp: the MCP server stopped e=127.0.0.1:{port}: address in use"
            );
            std::process::exit(1);
        }
        Some("silent") => {}
        Some("flaky") => {
            let life: u64 = std::env::var(FAKE_LIFE)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let mut stdout = std::io::stdout();
            let _ = writeln!(stdout, "\nhttp://127.0.0.1:{port}/mcp");
            let _ = stdout.flush();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(life));
                eprintln!("thread 'main' panicked: the stand-in crashed");
                std::process::exit(101);
            });
        }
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

/// What the stand-ins noted: `(pid, port, token)` per start, the agent destinations' tokens it
/// was given (comma-separated, `-` for none), and the pids that left.
#[derive(Debug, Default)]
struct Notes {
    starts: Vec<(u32, u16, String)>,
    destinations: Vec<String>,
    left: Vec<u32>,
}

fn notes(out: &Path) -> Notes {
    let mut n = Notes::default();
    for line in std::fs::read_to_string(out).unwrap_or_default().lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        match parts.as_slice() {
            ["start", pid, port, token, destinations] => {
                n.starts.push((
                    pid.parse().unwrap(),
                    port.parse().unwrap_or(0),
                    token.to_string(),
                ));
                n.destinations.push(destinations.to_string());
            }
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
    engine.wait_settled(crate::START_UP_BOUND);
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

/// ADR-0044: a destination's own token reaches the running server — which restarts to admit it,
/// and again when it is replaced or taken away — in the child's environment only; removing the
/// destination takes the token out of the next start, and out of the store.
#[test]
fn a_destinations_token_restarts_the_server_and_reaches_only_its_environment() {
    use lodestash_protocol::dto::{AgentDestination, DestinationArgs};
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    let vault = crate::secrets::MemoryVault::default();
    let vault = Arc::new(vault);
    struct Shared(Arc<crate::secrets::MemoryVault>);
    impl crate::secrets::SecretVault for Shared {
        fn load(&self, name: &str) -> Option<String> {
            self.0.load(name)
        }
        fn store(&self, name: &str, secret: &str) -> bool {
            self.0.store(name, secret)
        }
        fn clear(&self, name: &str) {
            self.0.clear(name)
        }
    }
    engine.set_destination_token_vault(Box::new(Shared(vault.clone())));
    let host = |id: &str| AgentDestination {
        id: id.into(),
        name: format!("host {id}"),
        remote: false,
        visual_bytes: true,
        audio_bytes: false,
        carried_over: false,
        own_token: false,
    };
    engine
        .config_store()
        .update(|c| c.agent_destinations = Some(vec![host("d1"), host("d2")]))
        .unwrap();
    engine.attach_mcp_server(fake("listen", &out));
    switch(&engine, true, 47_318);
    until("listening", || {
        state_of(&engine) == McpServerState::Listening
    });
    assert_eq!(notes(&out).destinations, ["-"], "none yet");

    let args = |id: &str| DestinationArgs {
        destination_id: id.into(),
    };
    engine
        .regenerate_destination_token(&Caller::Ui, args("d1"))
        .expect("made");
    let first = engine
        .reveal_destination_token(&Caller::Ui, args("d1"))
        .unwrap()
        .token;
    until("a second start", || notes(&out).starts.len() == 2);
    assert_eq!(notes(&out).destinations[1], first);
    assert!(
        engine
            .config_store()
            .settings()
            .agents
            .agent_destinations
            .unwrap()[0]
            .own_token
    );

    engine
        .regenerate_destination_token(&Caller::Ui, args("d2"))
        .unwrap();
    let second = engine
        .reveal_destination_token(&Caller::Ui, args("d2"))
        .unwrap()
        .token;
    until("a third start", || notes(&out).starts.len() == 3);
    let mut both = notes(&out).destinations[2]
        .split(',')
        .map(str::to_string)
        .collect::<Vec<_>>();
    both.sort();
    let mut want = vec![first.clone(), second.clone()];
    want.sort();
    assert_eq!(both, want);

    // Nowhere else: not this process's environment, the config file, the settings or status.
    assert!(std::env::var_os(DESTINATION_TOKENS_ENV).is_none());
    let config = std::fs::read_to_string(engine.config().config_path()).unwrap();
    for answer in [
        config,
        serde_json::to_string(&engine.config_store().settings()).unwrap(),
        serde_json::to_string(&engine.mcp_server().status()).unwrap(),
    ] {
        assert!(!answer.contains(&first) && !answer.contains(&second));
    }

    // d1 removed from the list: its token leaves the next start and the store.
    engine
        .config_store()
        .update(|c| {
            c.agent_destinations = Some(
                vec![host("d2")]
                    .into_iter()
                    .map(|d| AgentDestination {
                        own_token: true,
                        ..d
                    })
                    .collect(),
            )
        })
        .unwrap();
    until("a fourth start", || notes(&out).starts.len() == 4);
    assert_eq!(notes(&out).destinations[3], second);
    assert!(vault.load("d1").is_none());
    assert_eq!(vault.load("d2").as_deref(), Some(second.as_str()));
    assert_eq!(engine.agent_destination(&first), None);
    assert_eq!(
        engine
            .agent_destination(&second)
            .map(|d| d.as_str().to_string()),
        Some("d2".to_string())
    );

    // Taken away: the next start has none, and the store holds none.
    engine
        .revoke_destination_token(&Caller::Ui, args("d2"))
        .unwrap();
    until("a fifth start", || notes(&out).starts.len() == 5);
    assert_eq!(notes(&out).destinations[4], "-");
    assert!(vault.load("d2").is_none());
    let err = engine
        .reveal_destination_token(&Caller::Ui, args("d2"))
        .unwrap_err();
    assert_eq!(err.code, codes::NOT_FOUND);
    // An agent may do none of it.
    for refused in [
        engine
            .reveal_destination_token(&Caller::Agent, args("d2"))
            .err(),
        engine
            .regenerate_destination_token(&Caller::Agent, args("d2"))
            .err(),
        engine
            .revoke_destination_token(&Caller::Agent, args("d2"))
            .err(),
    ] {
        assert_eq!(refused.map(|e| e.code), Some(codes::DENIED.to_string()));
    }

    engine.stop_mcp_server();
    all_left(&out);
}

/// The app's restart policy, as the owner decided it (2026-11-23): a few tries, each wait longer.
#[test]
fn the_apps_restart_policy_is_a_few_tries_with_a_growing_wait() {
    let policy = RestartPolicy::default();
    assert_eq!(
        policy.waits,
        [1, 2, 4, 8, 16].map(Duration::from_secs).to_vec()
    );
    assert!(policy.waits.windows(2).all(|w| w[0] < w[1]), "growing");
    assert!(policy.steady > *policy.waits.last().unwrap());
}

/// This test's waits: short, but each longer than the last.
fn quick(waits_ms: &[u64], steady_ms: u64) -> RestartPolicy {
    RestartPolicy {
        waits: waits_ms
            .iter()
            .copied()
            .map(Duration::from_millis)
            .collect(),
        steady: Duration::from_millis(steady_ms),
    }
}

/// The status, read now.
fn status_of(engine: &Engine) -> McpServerStatus {
    engine.mcp_server().status()
}

/// A child that dies is started again after each wait of the policy — `restarting`, saying which
/// try and why it stopped, announced on the feed — and after the last try is `failed` with its
/// last stderr line, and waits for the person: saving something else is not asking again; a new
/// port is.
#[test]
fn a_server_that_dies_is_restarted_a_few_times_then_waits_for_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    let waits = [150, 300, 600];
    engine.set_mcp_restart_policy(quick(&waits, 60_000));
    engine.attach_mcp_server(fake("die", &out));
    let changes = engine.jobs().changes().clone();
    let before = changes.take_pending().config_gen;
    switch(&engine, true, 47_313);

    // Each start's time, as the stand-ins' notes appear.
    let mut seen = vec![];
    let mut restarting = None;
    until("failed", || {
        let starts = notes(&out).starts.len();
        while seen.len() < starts {
            seen.push(Instant::now());
        }
        let status = status_of(&engine);
        if status.state == McpServerState::Restarting && restarting.is_none() {
            restarting = Some(status.clone());
        }
        status.state == McpServerState::Failed
    });

    let status = restarting.expect("it was restarting between tries");
    let restart = status.restart.clone().expect("which try");
    assert_eq!(restart.max_attempts, 3);
    assert!((1..=3).contains(&restart.attempt), "{restart:?}");
    assert!(restart.in_ms.is_some_and(|ms| ms <= 600), "{restart:?}");
    assert!(
        status
            .error
            .as_deref()
            .unwrap_or("")
            .contains("address in use"),
        "why it stopped: {status:?}"
    );
    assert!(
        changes.take_pending().config_gen >= before + 4,
        "the save and each step are announced"
    );

    assert_eq!(
        notes(&out).starts.len(),
        4,
        "the first start and three tries"
    );
    seen.truncate(4);
    for (i, wait) in waits.iter().enumerate() {
        let gap = seen[i + 1] - seen[i];
        assert!(
            gap + Duration::from_millis(40) >= Duration::from_millis(*wait),
            "try {} came {gap:?} after the last start, before its {wait} ms wait",
            i + 1
        );
    }
    let failed = status_of(&engine);
    assert_eq!(failed.restart, None);
    let error = failed.error.unwrap();
    assert!(
        error.contains("address in use") && error.contains("4 times"),
        "{error}"
    );

    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(notes(&out).starts.len(), 4, "restarted after its last try");
    // Saving something else is not asking again.
    engine.config_store().update(|c| c.volume = 0.3).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(notes(&out).starts.len(), 4);

    switch(&engine, true, 47_314);
    until("a fifth start", || notes(&out).starts.len() == 5);
    assert_eq!(notes(&out).starts[4].1, 47_314);
    engine.stop_mcp_server();
    let stopped = notes(&out).starts.len();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(notes(&out).starts.len(), stopped, "a try after leaving");
}

/// No policy at all: a child that dies is `failed` at once, as before the owner's decision.
#[test]
fn with_no_tries_a_server_that_dies_is_failed_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    engine.set_mcp_restart_policy(quick(&[], 60_000));
    engine.attach_mcp_server(fake("die", &out));
    switch(&engine, true, 47_316);
    until("failed", || state_of(&engine) == McpServerState::Failed);
    let error = status_of(&engine).error.unwrap();
    assert!(
        error.contains("address in use") && !error.contains("times"),
        "{error}"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(notes(&out).starts.len(), 1);
    engine.stop_mcp_server();
}

/// A restart waits on nobody the person has switched off, and on no app that is leaving: either
/// one ends the wait with no try.
#[test]
fn switching_it_off_or_leaving_cancels_a_pending_restart() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    engine.set_mcp_restart_policy(quick(&[700, 700], 60_000));
    engine.attach_mcp_server(fake("die", &out));

    switch(&engine, true, 47_317);
    until("restarting", || {
        state_of(&engine) == McpServerState::Restarting
    });
    switch(&engine, false, 47_317);
    until("off", || state_of(&engine) == McpServerState::Off);
    assert_eq!(status_of(&engine).restart, None);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(notes(&out).starts.len(), 1, "restarted while switched off");

    // On again is the person asking: a start at once, its own tries.
    switch(&engine, true, 47_317);
    until("a second start", || notes(&out).starts.len() == 2);
    until("restarting", || {
        status_of(&engine).restart.is_some_and(|r| r.attempt == 1)
    });
    let started = Instant::now();
    engine.stop_mcp_server();
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "leaving waited {:?} for a pending restart",
        started.elapsed()
    );
    assert_eq!(state_of(&engine), McpServerState::Off);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(notes(&out).starts.len(), 2, "restarted while leaving");
}

/// A restarted server that stays up for the policy's steady time has recovered: when it crashes
/// again its tries start over. With one try allowed, a second crash would otherwise be final.
#[test]
fn a_server_that_stays_up_long_enough_gets_its_tries_back() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fake.log");
    let engine = engine(dir.path());
    engine.set_mcp_restart_policy(quick(&[100], 300));
    let mut launch = fake("flaky", &out);
    launch.env.push((FAKE_LIFE.into(), "700".into()));
    engine.attach_mcp_server(launch);
    switch(&engine, true, 47_318);

    until("a restart that listens", || {
        let status = status_of(&engine);
        status.state == McpServerState::Listening && status.restart.is_some_and(|r| r.attempt == 1)
    });
    // Up for longer than `steady`: recovered — the try is no longer shown.
    until("recovered", || {
        let status = status_of(&engine);
        status.state == McpServerState::Listening && status.restart.is_none()
    });
    // It crashes again, and is tried again (the first try again) — not `failed`.
    until("a third start", || notes(&out).starts.len() == 3);
    assert_ne!(state_of(&engine), McpServerState::Failed);
    engine.stop_mcp_server();
    all_left_or_crashed(&out);
}

/// Every start has left or crashed by itself (a `flaky` stand-in exits on its own): none
/// outlives its test.
fn all_left_or_crashed(out: &Path) {
    until("every child to end", || {
        notes(out).starts.iter().all(|(pid, ..)| !alive(*pid))
    });
}

/// Is process `pid` still running?
fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let filter = format!("PID eq {pid}");
        std::process::Command::new("tasklist")
            .args(["/FI", &filter, "/NH", "/FO", "CSV"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
    }
    #[cfg(not(windows))]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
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
    fn clear(&self) -> bool {
        *self.0.lock().unwrap() = None;
        true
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
    fn clear(&self) -> bool {
        self.0.clear()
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
