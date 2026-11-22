//! The app's MCP server over HTTP (UI-SPEC §11.5, v2 spec §7, ADR-0022): Settings → MCP's
//! **Enable MCP server** runs `lodestash-mcp --http <port>` as a child of this process.
//!
//! **Who owns what.** The engine owns the child: it owns the config the toggle and port live in,
//! the change feed the status is announced on, and the `/v1` operations that read and rotate the
//! token. The desktop owns where the binary is and what this process's handshake file is called
//! ([`McpLaunch`], attached with [`crate::Engine::attach_mcp_server`]) — and whether this process
//! may run one at all. Until it attaches one, the server is `unavailable`, and nothing is spawned.
//!
//! **The access token** is the app's (the server never mints one): minted on first need — 64 hex
//! digits from the OS RNG behind a `lode-mcp-` prefix — and kept until ↻ Regenerate
//! ([`McpServer::regenerate`]). The person's own profile keeps it in the OS credential store
//! (`secrets::OsCredential::MCP_TOKEN`); any other profile, or an OS with no credential store
//! wired, holds it in memory for the run. It reaches the child through `LODESTASH_MCP_TOKEN` in
//! **the child's environment only** — never this process's, never `config.json`, never a log line,
//! never a `/v1` answer but `reveal_mcp_token`'s.
//!
//! **The child's life.** One supervisor thread, started by the attach, follows the config: on, it
//! spawns the binary and waits for the one line it prints (its endpoint) — `listening`; off, a new
//! port or a new token, it stops the child and (if still wanted) starts another. Stopping closes
//! the child's stdin, which the server leaves on, and kills it after [`STOP_WAIT`]. The stdin pipe
//! is also what ends the child when this process dies without stopping it: the OS closes the pipe.
//! A child that fails to start or exits on its own is `failed`, with its last stderr line; it is not
//! restarted until the person changes something (the toggle, the port or the token).

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use lodestash_protocol::dto::{McpServerState, McpServerStatus};

use crate::changes::Changes;
use crate::config_store::ConfigStore;
use crate::secrets::SecretStore;

/// The variable the server reads its token from (`lodestash-mcp`'s `http::TOKEN_ENV`).
pub const TOKEN_ENV: &str = "LODESTASH_MCP_TOKEN";
/// The ports a person may choose: above the privileged range, and never `0` (an ephemeral port is
/// not a URL a host can be configured with).
pub const PORTS: std::ops::RangeInclusive<u16> = 1024..=65535;
/// How long a started child has to print its endpoint.
pub const START_WAIT: Duration = Duration::from_secs(10);
/// How long a child has to leave after its stdin closes before it is killed.
pub const STOP_WAIT: Duration = Duration::from_secs(3);
/// How often a running child is looked at.
const POLL: Duration = Duration::from_millis(100);

/// How to run the server — what the desktop knows and the engine does not.
#[derive(Debug, Clone)]
pub struct McpLaunch {
    /// The `lodestash-mcp` binary.
    pub program: PathBuf,
    /// Arguments before `--http <port>` — none for the real server (a test's stand-in needs some).
    pub args: Vec<OsString>,
    /// Set in the child's environment besides the token: `LODESTASH_ENGINE_JSON` naming this
    /// process's handshake file, so the child forwards to this app and no other.
    pub env: Vec<(OsString, OsString)>,
}

/// Does an engine keep the token in the OS credential store? Only as the person's own profile —
/// its own config (`os_keychain`) and no `LODESTASH_*` override. Anything else never touches it.
pub(crate) fn token_in_os_store(os_keychain: bool, overridden: bool) -> bool {
    os_keychain && !overridden
}

/// `http://127.0.0.1:<port>/mcp`.
pub fn endpoint(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// A fresh token: 244 random bits (two v4 UUIDs, as the API's session cookie) as hex.
fn mint() -> String {
    format!(
        "lode-mcp-{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// What the server accepts: 32+ visible ASCII characters. A stored value that is not is replaced.
fn usable(token: &str) -> bool {
    token.len() >= 32 && token.bytes().all(|b| b.is_ascii_graphic())
}

/// The access token and where it rests.
struct TokenSlot {
    store: Box<dyn SecretStore>,
    /// The store outlives the process (the OS credential store), as opposed to memory.
    durable: bool,
    held: Option<String>,
    /// `held` is in a durable store.
    kept: bool,
}

impl TokenSlot {
    fn new(store: Box<dyn SecretStore>, durable: bool) -> Self {
        Self {
            store,
            durable,
            held: None,
            kept: false,
        }
    }

    /// The token, minted (and stored) if there is none yet.
    fn get(&mut self) -> String {
        if let Some(token) = &self.held {
            return token.clone();
        }
        if let Some(stored) = self.store.load().filter(|t| usable(t)) {
            self.kept = self.durable;
            self.held = Some(stored.clone());
            return stored;
        }
        self.replace()
    }

    /// A new token, in place of the old one everywhere it was kept. When the store will not take
    /// it, the old one is cleared from the store all the same: a revoked token left there would be
    /// loaded back — and accepted again — on the next start.
    fn replace(&mut self) -> String {
        let token = mint();
        let stored = self.store.store(&token);
        if !stored {
            self.store.clear();
            if self.store.load().is_some_and(|t| t != token) {
                tracing::error!(
                    "the replaced MCP access token could not be cleared from the credential \
                     store; the next start would load it again"
                );
            }
        }
        self.kept = stored && self.durable;
        if !self.kept {
            tracing::warn!(
                "the MCP access token is held for this run only: there is no credential store to \
                 keep it in, so the next start makes a new one"
            );
        }
        self.held = Some(token.clone());
        token
    }
}

/// What the child must be started with; a change of either restarts it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    port: u16,
    token: String,
}

/// What the supervisor and the operations share.
struct State {
    /// `Err(why)` until the desktop attaches a launch, or when it says this process may not run one.
    launch: Result<McpLaunch, String>,
    token: TokenSlot,
    /// What the child is doing, and why when it failed.
    state: McpServerState,
    error: Option<String>,
    /// The toggle and port the config said last, to tell a change the person made.
    seen: Option<(bool, u16)>,
    /// Something changed: the supervisor looks again.
    nudged: bool,
    /// The person asked again (toggle, port, token): a failed start may be tried once more.
    retry: bool,
    shutdown: bool,
    /// The supervisor thread runs.
    running: bool,
}

struct Shared {
    config: Arc<ConfigStore>,
    changes: Changes,
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Set what the child is doing; a change is announced on the feed (`config_gen`: a client
    /// re-reads the settings and what they gate).
    fn set(&self, state: McpServerState, error: Option<String>) {
        let mut s = self.lock();
        if s.state == state && s.error == error {
            return;
        }
        match &error {
            Some(why) => tracing::warn!(?state, %why, "MCP server"),
            None => tracing::info!(?state, "MCP server"),
        }
        s.state = state;
        s.error = error;
        drop(s);
        self.changes.config();
    }

    fn nudge(&self, retry: bool) {
        let mut s = self.lock();
        s.nudged = true;
        s.retry |= retry;
        drop(s);
        self.wake.notify_all();
    }
}

/// The supervisor of the MCP server child. One per engine.
pub(crate) struct McpServer {
    shared: Arc<Shared>,
}

impl McpServer {
    pub(crate) fn new(
        config: Arc<ConfigStore>,
        changes: Changes,
        token_store: Box<dyn SecretStore>,
        durable: bool,
    ) -> Self {
        let shared = Arc::new(Shared {
            config: config.clone(),
            changes,
            state: Mutex::new(State {
                launch: Err("no desktop shell has attached the MCP server to this engine".into()),
                token: TokenSlot::new(token_store, durable),
                state: McpServerState::Off,
                error: None,
                seen: None,
                nudged: false,
                retry: false,
                shutdown: false,
                running: false,
            }),
            wake: Condvar::new(),
        });
        let weak = Arc::downgrade(&shared);
        config.on_change(move |c| {
            let Some(shared) = weak.upgrade() else {
                return;
            };
            let now = (c.mcp_http_enabled, c.mcp_http_port);
            let changed = {
                let mut s = shared.lock();
                let changed = s.seen.is_some_and(|seen| seen != now);
                s.seen = Some(now);
                changed
            };
            shared.nudge(changed);
        });
        Self { shared }
    }

    /// Keep the token in `store` instead (a test's credential store). The token held so far is
    /// forgotten.
    pub(crate) fn set_token_store(&self, store: Box<dyn SecretStore>, durable: bool) {
        self.shared.lock().token = TokenSlot::new(store, durable);
        self.shared.nudge(true);
    }

    /// The desktop says how to run the server; the supervisor starts and follows the config.
    pub(crate) fn attach(&self, launch: McpLaunch) {
        let start = {
            let mut s = self.shared.lock();
            if s.shutdown {
                return;
            }
            s.launch = Ok(launch);
            s.seen = Some(
                self.shared
                    .config
                    .read(|c| (c.mcp_http_enabled, c.mcp_http_port)),
            );
            !std::mem::replace(&mut s.running, true)
        };
        if start {
            let shared = self.shared.clone();
            let spawned = std::thread::Builder::new()
                .name("lodestash-mcp-server".into())
                .spawn(move || supervise(shared));
            if let Err(e) = spawned {
                self.shared.lock().running = false;
                self.shared.set(
                    McpServerState::Failed,
                    Some(format!("could not start its supervisor: {e}")),
                );
                return;
            }
        }
        self.shared.nudge(true);
    }

    /// This process may not run the server, and why.
    pub(crate) fn refuse(&self, why: String) {
        self.shared.lock().launch = Err(why);
        self.shared.nudge(false);
    }

    /// Stop the child, if one runs, and the supervisor; wait for both. For leaving: nothing
    /// starts again afterwards.
    pub(crate) fn shutdown(&self) {
        let mut s = self.shared.lock();
        s.shutdown = true;
        s.nudged = true;
        self.shared.wake.notify_all();
        let deadline = Instant::now() + STOP_WAIT + Duration::from_secs(2);
        while s.running {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                tracing::error!("the MCP server's supervisor did not stop in time");
                break;
            }
            s = self
                .shared
                .wake
                .wait_timeout(s, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }

    /// `mcp_server_status`.
    pub(crate) fn status(&self) -> McpServerStatus {
        let (enabled, port) = self
            .shared
            .config
            .read(|c| (c.mcp_http_enabled, c.mcp_http_port));
        let s = self.shared.lock();
        let (state, error) = if s.shutdown {
            (McpServerState::Off, None)
        } else if let Err(why) = &s.launch {
            (McpServerState::Unavailable, Some(why.clone()))
        } else if let Some(why) = unwritable(&self.shared.config) {
            (McpServerState::Unavailable, Some(why))
        } else if !enabled {
            (McpServerState::Off, None)
        } else if !PORTS.contains(&port) {
            (
                McpServerState::Failed,
                Some(format!(
                    "port {port} is not one it may use — choose one from {} to {}",
                    PORTS.start(),
                    PORTS.end()
                )),
            )
        } else if s.state == McpServerState::Off {
            // Switched on a moment ago; the supervisor has not looked yet.
            (McpServerState::Starting, None)
        } else {
            (s.state, s.error.clone())
        };
        McpServerStatus {
            enabled,
            port,
            state,
            endpoint: endpoint(port),
            error,
            token_kept: s.token.kept || (s.token.held.is_none() && s.token.durable),
        }
    }

    /// `reveal_mcp_token`: the token, minted now if there is none.
    pub(crate) fn token(&self) -> String {
        self.shared.lock().token.get()
    }

    /// `regenerate_mcp_token`: a new token; a running child restarts on it.
    pub(crate) fn regenerate(&self) -> McpServerStatus {
        self.shared.lock().token.replace();
        self.shared.nudge(true);
        self.status()
    }
}

/// Why this engine's config cannot drive a server: another Lodestash owns it.
fn unwritable(config: &ConfigStore) -> Option<String> {
    config.is_read_only().then(|| {
        "another Lodestash has the catalog; the MCP server runs beside that one".to_string()
    })
}

/// A started child.
struct Running {
    key: Key,
    child: Child,
    /// Closing it tells the server to leave.
    stdin: Option<ChildStdin>,
    /// The endpoint line, once printed.
    endpoint: mpsc::Receiver<String>,
    started: Instant,
    listening: bool,
    /// The last line the child wrote to stderr: why it stopped, usually.
    last_err: Arc<Mutex<Option<String>>>,
}

impl Running {
    fn last_err(&self) -> Option<String> {
        self.last_err
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

/// The supervisor thread: follow the config until shutdown.
fn supervise(shared: Arc<Shared>) {
    let mut running: Option<Running> = None;
    // The key a start failed for: not tried again until the person asks again.
    let mut failed: Option<Key> = None;
    loop {
        let (desired, launch, shutdown) = {
            let mut s = shared.lock();
            if !s.nudged && !s.shutdown {
                s = if running.is_some() {
                    shared
                        .wake
                        .wait_timeout(s, POLL)
                        .unwrap_or_else(|p| p.into_inner())
                        .0
                } else {
                    shared
                        .wake
                        .wait_while(s, |s| !s.nudged && !s.shutdown)
                        .unwrap_or_else(|p| p.into_inner())
                };
            }
            s.nudged = false;
            if std::mem::take(&mut s.retry) {
                failed = None;
            }
            let shutdown = s.shutdown;
            let launch = s.launch.clone().ok();
            let (enabled, port) = shared
                .config
                .read(|c| (c.mcp_http_enabled, c.mcp_http_port));
            let wanted = !shutdown
                && enabled
                && launch.is_some()
                && unwritable(&shared.config).is_none()
                && PORTS.contains(&port);
            let desired = wanted.then(|| Key {
                port,
                token: s.token.get(),
            });
            (desired, launch, shutdown)
        };

        if running
            .as_ref()
            .is_some_and(|r| Some(&r.key) != desired.as_ref())
        {
            stop(running.take().expect("checked"));
            shared.set(McpServerState::Off, None);
        }

        if let Some(r) = running.as_mut() {
            match r.child.try_wait() {
                Ok(Some(exit)) => {
                    let why = match r.last_err() {
                        Some(line) => format!("it stopped ({exit}): {line}"),
                        None => format!("it stopped ({exit})"),
                    };
                    failed = Some(r.key.clone());
                    running = None;
                    shared.set(McpServerState::Failed, Some(why));
                }
                Ok(None) if !r.listening => {
                    if let Ok(line) = r.endpoint.try_recv() {
                        r.listening = true;
                        if line != endpoint(r.key.port) {
                            tracing::warn!(%line, "the MCP server printed an unexpected endpoint");
                        }
                        shared.set(McpServerState::Listening, None);
                    } else if r.started.elapsed() > START_WAIT {
                        let key = r.key.clone();
                        stop(running.take().expect("checked"));
                        failed = Some(key);
                        shared.set(
                            McpServerState::Failed,
                            Some(format!(
                                "it did not start listening within {} s",
                                START_WAIT.as_secs()
                            )),
                        );
                    }
                }
                Ok(None) => {}
                Err(e) => tracing::warn!(%e, "could not look at the MCP server's process"),
            }
        }

        if shutdown {
            if let Some(r) = running.take() {
                stop(r);
            }
            shared.set(McpServerState::Off, None);
            break;
        }

        match (&running, desired, launch) {
            (None, Some(key), Some(launch)) if failed.as_ref() != Some(&key) => {
                shared.set(McpServerState::Starting, None);
                match spawn(&launch, &key) {
                    Ok(r) => running = Some(r),
                    Err(why) => {
                        failed = Some(key);
                        shared.set(McpServerState::Failed, Some(why));
                    }
                }
            }
            (None, None, _) => {
                failed = None;
                shared.set(McpServerState::Off, None);
            }
            _ => {}
        }
    }
    let mut s = shared.lock();
    s.running = false;
    drop(s);
    shared.wake.notify_all();
}

/// Start `launch` on `key`: the token in the child's environment only, stdin held open (closing
/// it is how the child is told to leave), stdout read for the endpoint, stderr drained to the log.
fn spawn(launch: &McpLaunch, key: &Key) -> Result<Running, String> {
    let mut cmd = Command::new(&launch.program);
    cmd.args(&launch.args)
        .arg("--http")
        .arg(key.port.to_string())
        .envs(launch.env.iter().map(|(k, v)| (k, v)))
        .env(TOKEN_ENV, &key.token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A console program started by a windowed app gets a console window of its own otherwise.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "{} could not be started: {e}",
            launch.program.file_name().map_or_else(
                || launch.program.display().to_string(),
                |n| n.to_string_lossy().into_owned()
            )
        )
    })?;
    tracing::info!(pid = child.id(), port = key.port, "MCP server started");
    let stdin = child.stdin.take();
    let (tx, endpoint) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        let _ = std::thread::Builder::new()
            .name("lodestash-mcp-stdout".into())
            .spawn(move || {
                // The server prints one line, its endpoint; anything else is ignored, and the pipe
                // is kept drained so the child never blocks on it.
                let mut told = false;
                for line in BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    let line = line.trim();
                    if !told && line.starts_with("http://") {
                        told = true;
                        let _ = tx.send(line.to_string());
                    }
                }
            });
    }
    let last_err = Arc::new(Mutex::new(None));
    if let Some(err) = child.stderr.take() {
        let last = last_err.clone();
        let _ = std::thread::Builder::new()
            .name("lodestash-mcp-stderr".into())
            .spawn(move || {
                for line in BufReader::new(err).lines() {
                    let Ok(line) = line else { break };
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    // The server never writes its token; its log is the app's to keep.
                    tracing::info!(target: "lodestash_mcp_child", "{line}");
                    let short: String = line.chars().take(300).collect();
                    *last.lock().unwrap_or_else(|p| p.into_inner()) = Some(short);
                }
            });
    }
    Ok(Running {
        key: key.clone(),
        child,
        stdin,
        endpoint,
        started: Instant::now(),
        listening: false,
        last_err,
    })
}

/// Tell the child to leave (close its stdin), wait [`STOP_WAIT`], then kill it; reap it either way.
fn stop(mut r: Running) {
    drop(r.stdin.take());
    let deadline = Instant::now() + STOP_WAIT;
    loop {
        match r.child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                tracing::warn!(
                    pid = r.child.id(),
                    "the MCP server did not leave; killing it"
                );
                let _ = r.child.kill();
                let _ = r.child.wait();
                break;
            }
        }
    }
    tracing::info!(pid = r.child.id(), "MCP server stopped");
}

#[cfg(test)]
mod tests;
