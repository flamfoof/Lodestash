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
//!
//! **The agent destinations' own tokens** ([`destinations`], ADR-0044) reach the child the same
//! way, all of them in `LODESTASH_MCP_DESTINATION_TOKENS` (comma-separated): it admits a host
//! presenting one as it admits one with its own, and forwards it to the app, which tells that
//! destination apart by it. A token made, regenerated or taken away restarts the child, as a new
//! access token does.
//!
//! **A child that stops by itself** (it exits, or never says it listens) is started again after a
//! growing wait — [`RESTART_WAITS`]: 1, 2, 4, 8 and 16 s, five tries — and is `restarting` while
//! it waits, with its last stderr line. One that then stays up for [`STEADY`] has recovered: its
//! tries start over should it stop again. After the last try it is `failed` and stays off until the
//! person changes something (the toggle, the port or the token) — a crash loop never runs
//! unattended for long (owner decision 2026-11-23). A program that cannot be started at all is
//! `failed` at once: trying it again would change nothing. Nothing restarts while the person has
//! switched it off, or once the app is leaving.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use lodestash_protocol::dto::{McpRestart, McpServerState, McpServerStatus};
use lodestash_protocol::{codes, ApiError};

use crate::changes::Changes;
use crate::config_store::ConfigStore;
use crate::secrets::{SecretStore, SecretVault};

pub(crate) mod destinations;

use destinations::DestinationTokens;

/// The variable the server reads its token from (`lodestash-mcp`'s `http::TOKEN_ENV`).
pub const TOKEN_ENV: &str = "LODESTASH_MCP_TOKEN";
/// The variable the server reads the agent destinations' own tokens from, comma-separated
/// (`lodestash-mcp`'s `http::DESTINATION_TOKENS_ENV`, ADR-0044).
pub const DESTINATION_TOKENS_ENV: &str = "LODESTASH_MCP_DESTINATION_TOKENS";
/// The ports a person may choose: above the privileged range, and never `0` (an ephemeral port is
/// not a URL a host can be configured with).
pub const PORTS: std::ops::RangeInclusive<u16> = 1024..=65535;
/// How long a started child has to print its endpoint.
pub const START_WAIT: Duration = Duration::from_secs(10);
/// How long a child has to leave after its stdin closes before it is killed.
pub const STOP_WAIT: Duration = Duration::from_secs(3);
/// How often a running child is looked at.
const POLL: Duration = Duration::from_millis(100);
/// The wait before each automatic restart of a server that stopped by itself: five tries, the wait
/// doubling from 1 s (31 s in all) — long enough for a port to be released or a host to settle,
/// short enough that a server that will not run is reported within a minute.
pub const RESTART_WAITS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(16),
];
/// A restarted server that has listened this long has recovered: should it stop again, its tries
/// start over rather than continue the count.
pub const STEADY: Duration = Duration::from_secs(60);

/// How a server that stops by itself is restarted: [`RESTART_WAITS`] and [`STEADY`] in the app; a
/// test makes them short.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestartPolicy {
    /// The wait before each try; as many tries as waits. None: a stop is `failed` at once.
    pub waits: Vec<Duration>,
    /// How long a server must listen to count as recovered.
    pub steady: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            waits: RESTART_WAITS.to_vec(),
            steady: STEADY,
        }
    }
}

/// The automatic restart under way: which try, and — while it is waited for — when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Try {
    attempt: u32,
    at: Option<Instant>,
}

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
            // Asked and then read back: a store that says the entry is gone and still answers
            // with it is refused the same.
            let cleared = self.store.clear();
            if !cleared || self.store.load().is_some_and(|t| t != token) {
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

/// What the child must be started with; a change of any of it restarts it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    port: u16,
    token: String,
    /// The agent destinations' own tokens, in a fixed order.
    destinations: Vec<String>,
}

/// What the supervisor and the operations share.
struct State {
    /// `Err(why)` until the desktop attaches a launch, or when it says this process may not run one.
    launch: Result<McpLaunch, String>,
    token: TokenSlot,
    /// The agent destinations' own tokens (ADR-0044).
    destinations: DestinationTokens,
    /// What the child is doing, and why when it failed.
    state: McpServerState,
    error: Option<String>,
    /// The automatic restart under way, if any.
    restart: Option<Try>,
    policy: RestartPolicy,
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
        self.set_try(state, error, None);
    }

    /// [`Self::set`], within an automatic restart.
    fn set_try(&self, state: McpServerState, error: Option<String>, restart: Option<Try>) {
        let mut s = self.lock();
        if s.state == state && s.error == error && s.restart == restart {
            return;
        }
        let attempt = restart.map(|t| t.attempt);
        match &error {
            Some(why) => tracing::warn!(?state, ?attempt, %why, "MCP server"),
            None => tracing::info!(?state, ?attempt, "MCP server"),
        }
        s.state = state;
        s.error = error;
        s.restart = restart;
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
        vault: Box<dyn SecretVault>,
    ) -> Self {
        let mut destinations = DestinationTokens::new(vault, durable);
        destinations.sync(&config.read(|c| c.destinations()));
        let shared = Arc::new(Shared {
            config: config.clone(),
            changes,
            state: Mutex::new(State {
                launch: Err("no desktop shell has attached the MCP server to this engine".into()),
                token: TokenSlot::new(token_store, durable),
                destinations,
                state: McpServerState::Off,
                error: None,
                restart: None,
                policy: RestartPolicy::default(),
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
                // A destination removed takes its token with it, at once (ADR-0044).
                let before = s.destinations.all();
                s.destinations.sync(&c.destinations());
                changed || s.destinations.all() != before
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

    /// Keep the agent destinations' tokens in `vault` instead (a test's credential store). The
    /// tokens held so far are forgotten; the config's are loaded from it.
    pub(crate) fn set_destination_vault(&self, vault: Box<dyn SecretVault>, durable: bool) {
        let list = self.shared.config.read(|c| c.destinations());
        let mut tokens = DestinationTokens::new(vault, durable);
        tokens.sync(&list);
        self.shared.lock().destinations = tokens;
        self.shared.nudge(true);
    }

    /// Restart a server that stops by itself by `policy` from now on (a test's short waits).
    pub(crate) fn set_restart_policy(&self, policy: RestartPolicy) {
        self.shared.lock().policy = policy;
        self.shared.nudge(false);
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
        let mut restart = None;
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
            let now = Instant::now();
            restart = s.restart.map(|t| McpRestart {
                attempt: t.attempt,
                max_attempts: u32::try_from(s.policy.waits.len()).unwrap_or(u32::MAX),
                in_ms: t.at.map(|at| {
                    u64::try_from(at.saturating_duration_since(now).as_millis()).unwrap_or(u64::MAX)
                }),
            });
            (s.state, s.error.clone())
        };
        McpServerStatus {
            enabled,
            port,
            state,
            endpoint: endpoint(port),
            error,
            token_kept: s.token.kept || (s.token.held.is_none() && s.token.durable),
            restart,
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

    /// Which agent destination `presented` is the own token of (ADR-0044) — one the config still
    /// lists as having its own token, so a token made for a destination removed a moment later is
    /// nobody's.
    pub(crate) fn identify(&self, presented: &[u8]) -> Option<String> {
        let id = self.shared.lock().destinations.identify(presented)?;
        self.shared
            .config
            .read(|c| c.destinations().iter().any(|d| d.id == id && d.own_token))
            .then_some(id)
    }

    /// `reveal_destination_token`: destination `id`'s own token.
    pub(crate) fn destination_token(&self, id: &str) -> Result<String, ApiError> {
        let named = self.listed(id)?;
        self.shared
            .lock()
            .destinations
            .token(id)
            .ok_or_else(|| {
                ApiError::new(
                    codes::NOT_FOUND,
                    format!(
                        "{named} has no token of its own — its host uses the server's access                          token. Make one first (↻ Regenerate)."
                    ),
                )
            })
    }

    /// `regenerate_destination_token`: a token of its own for destination `id`, in place of any
    /// it had. The destination's flag is raised first, so the token is never held for a
    /// destination the config does not say has one; a running child restarts to admit it.
    pub(crate) fn regenerate_destination(&self, id: &str) -> Result<McpServerStatus, ApiError> {
        self.set_own_token(id, true)?;
        self.shared.lock().destinations.replace(id);
        self.shared.nudge(true);
        Ok(self.status())
    }

    /// `revoke_destination_token`: destination `id` keeps no token of its own. Clearing its flag
    /// forgets the token and clears its entry (the config observer, [`DestinationTokens::sync`]);
    /// a running child restarts without it.
    pub(crate) fn revoke_destination(&self, id: &str) -> Result<McpServerStatus, ApiError> {
        self.set_own_token(id, false)?;
        self.shared.nudge(true);
        Ok(self.status())
    }

    /// Destination `id`'s name as a sentence says it, or `not_found` when the list has no such
    /// destination.
    fn listed(&self, id: &str) -> Result<String, ApiError> {
        self.shared
            .config
            .read(|c| c.destinations().into_iter().find(|d| d.id == id))
            .map(|d| {
                if d.name.is_empty() {
                    format!("The agent destination {id}")
                } else {
                    format!("{:?}", d.name)
                }
            })
            .ok_or_else(|| no_destination(id))
    }

    fn set_own_token(&self, id: &str, on: bool) -> Result<(), ApiError> {
        let found = self
            .shared
            .config
            .update(|c| {
                let mut list = c.destinations();
                let found = list
                    .iter_mut()
                    .find(|d| d.id == id)
                    .map(|d| d.own_token = on);
                if found.is_some() {
                    c.agent_destinations = Some(list);
                }
                found.is_some()
            })
            .map_err(|e| {
                ApiError::new(
                    codes::UNAVAILABLE,
                    format!("the agent destination's token was not changed: {e}"),
                )
            })?;
        if found {
            Ok(())
        } else {
            Err(no_destination(id))
        }
    }
}

fn no_destination(id: &str) -> ApiError {
    ApiError::new(
        codes::NOT_FOUND,
        format!("no agent destination has the id {id:?}"),
    )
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
    /// Since when it has been listening.
    listening: Option<Instant>,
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

/// What the supervisor remembers between looks, besides the child.
#[derive(Default)]
struct Tries {
    /// The key a start failed for, its restarts used up: not tried again until the person asks
    /// again.
    failed: Option<Key>,
    /// Automatic restarts used since the server last ran steadily (or the person last asked).
    used: u32,
    /// The next automatic restart: for which key, and when.
    next: Option<(Key, Instant)>,
}

impl Tries {
    /// The person asked again, or the server is not wanted: everything starts over.
    fn forget(&mut self) {
        *self = Tries::default();
    }

    /// The automatic restart under way, as the status shows it.
    fn under_way(&self) -> Option<Try> {
        (self.used > 0).then_some(Try {
            attempt: self.used,
            at: self.next.as_ref().map(|(_, at)| *at),
        })
    }

    /// The child for `key` stopped by itself, `why`: schedule the next try, or — its tries used
    /// up, or none allowed — give up until the person asks again.
    fn stopped(&mut self, shared: &Shared, policy: &RestartPolicy, key: Key, why: String) {
        match policy.waits.get(self.used as usize) {
            Some(wait) => {
                self.used += 1;
                self.next = Some((key, Instant::now() + *wait));
                shared.set_try(McpServerState::Restarting, Some(why), self.under_way());
            }
            None => {
                let why = if self.used == 0 {
                    why
                } else {
                    format!(
                        "{why} — it stopped {} times in a row, so it stays off until a setting \
                         changes",
                        self.used + 1
                    )
                };
                self.failed = Some(key);
                self.used = 0;
                self.next = None;
                shared.set(McpServerState::Failed, Some(why));
            }
        }
    }
}

/// The supervisor thread: follow the config until shutdown.
fn supervise(shared: Arc<Shared>) {
    let mut running: Option<Running> = None;
    let mut tries = Tries::default();
    loop {
        let (desired, launch, shutdown, policy) = {
            let mut s = shared.lock();
            if !s.nudged && !s.shutdown {
                s = if running.is_some() {
                    shared
                        .wake
                        .wait_timeout(s, POLL)
                        .unwrap_or_else(|p| p.into_inner())
                        .0
                } else if let Some((_, at)) = &tries.next {
                    // Waiting to restart: woken early by the person or by leaving.
                    let left = at.saturating_duration_since(Instant::now());
                    shared
                        .wake
                        .wait_timeout(s, left)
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
                tries.forget();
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
                destinations: s.destinations.all(),
            });
            (desired, launch, shutdown, s.policy.clone())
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
                    let key = r.key.clone();
                    running = None;
                    tries.stopped(&shared, &policy, key, why);
                }
                Ok(None) => match r.listening {
                    None => {
                        if let Ok(line) = r.endpoint.try_recv() {
                            r.listening = Some(Instant::now());
                            if line != endpoint(r.key.port) {
                                tracing::warn!(%line, "the MCP server printed an unexpected endpoint");
                            }
                            shared.set_try(McpServerState::Listening, None, tries.under_way());
                        } else if r.started.elapsed() > START_WAIT {
                            let key = r.key.clone();
                            stop(running.take().expect("checked"));
                            tries.stopped(
                                &shared,
                                &policy,
                                key,
                                format!(
                                    "it did not start listening within {} s",
                                    START_WAIT.as_secs()
                                ),
                            );
                        }
                    }
                    // Up long enough to count as recovered: a later stop starts the tries over.
                    Some(since) if tries.used > 0 && since.elapsed() >= policy.steady => {
                        tries.forget();
                        shared.set(McpServerState::Listening, None);
                    }
                    Some(_) => {}
                },
                Err(e) => tracing::warn!(%e, "could not look at the MCP server's process"),
            }
        }

        if shutdown {
            if let Some(r) = running.take() {
                stop(r);
            }
            tries.forget();
            shared.set(McpServerState::Off, None);
            break;
        }

        match (&running, desired, launch) {
            (None, Some(key), Some(launch)) if tries.failed.as_ref() != Some(&key) => {
                let due = match &tries.next {
                    Some((next, at)) if *next == key => Instant::now() >= *at,
                    // Something else is wanted now: a start of its own, not this try.
                    Some(_) => {
                        tries.forget();
                        true
                    }
                    None => true,
                };
                if due {
                    tries.next = None;
                    shared.set_try(McpServerState::Starting, None, tries.under_way());
                    match spawn(&launch, &key) {
                        Ok(r) => running = Some(r),
                        Err(why) => {
                            // The program cannot be started: another try would change nothing.
                            tries.forget();
                            tries.failed = Some(key);
                            shared.set(McpServerState::Failed, Some(why));
                        }
                    }
                }
            }
            (None, None, _) => {
                // Switched off (or not runnable here): no restart is pending.
                tries.forget();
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
        .env_remove(DESTINATION_TOKENS_ENV)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !key.destinations.is_empty() {
        cmd.env(DESTINATION_TOKENS_ENV, key.destinations.join(","));
    }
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
        listening: None,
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
