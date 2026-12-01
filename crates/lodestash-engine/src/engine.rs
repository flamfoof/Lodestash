//! The [`Engine`] handle: one per catalog, the only code that opens it for writing (v2 spec §4,
//! ADR-0021).
//!
//! [`Engine::start`] never fails. It takes the catalog's lock, spawns the writer — which creates
//! the catalog when it is missing and migrates it when it is old — and returns at once; what
//! happened is [`Engine::status`]. A failure is a status the shell shows, never an empty library
//! (v2 spec §1.5, review S1).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once};
use std::time::{Duration, Instant};

use lodestash_core::catalog::AppraiseFocus;

use crate::appraise::Models;
use crate::changes::{ChangedEvent, PUBLISH_WINDOW};
use crate::config_store::ConfigStore;
use crate::jobs::{JobProgress, JobRegistry};
use crate::writer::{WriterHandle, WriterSetup};

/// Every path one engine uses. The engine reads no process-wide location itself: the desktop
/// passes the OS defaults ([`Self::os_default`]), a test passes a temp dir ([`Self::under`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineConfig {
    /// The catalog file. Created when missing; its parent directory too.
    pub catalog: PathBuf,
    /// Where `config.json` lives.
    pub config_dir: PathBuf,
    /// The preview cache: thumbnails, viewer proxies, in-pack scratch.
    pub cache_dir: PathBuf,
    /// Extracted pack payloads (`asset_file.workspace_rel` resolves against it).
    pub workspace_dir: PathBuf,
    /// Keep the cloud API key in the OS credential store. Only the app's own config does; a
    /// private config keeps it in its file, so a test never reads or clears the user's key.
    pub os_keychain: bool,
    /// Where Delete sends a file (ADR-0027): the OS recycle bin for the app's own locations, a
    /// folder for anything else — a test's engine can never reach the real bin.
    pub recycle: crate::recycle::Recycle,
}

impl EngineConfig {
    /// The app's own locations: `LODESTASH_CATALOG` or the data dir's catalog,
    /// `LODESTASH_CONFIG_DIR` or the OS config dir, `LODESTASH_CACHE_DIR` or the OS cache dir.
    /// A config named by `LODESTASH_CONFIG_DIR` keeps its cloud key in its own file — a test or
    /// the web gate never reads or clears the user's. `None` when the OS has no such directories.
    pub fn os_default() -> Option<Self> {
        let dirs = crate::paths::AppDirs::os()?;
        let mut cfg = Self::for_catalog(crate::paths::catalog_db_path()?, &dirs);
        if crate::paths::AppDirs::private_config() {
            // Not the app's own config — a spawned test, the web gate: its key stays in its file,
            // and Delete moves files into a folder beside its config, not the OS recycle bin.
            cfg.os_keychain = false;
            cfg.recycle = crate::recycle::Recycle::Folder(cfg.config_dir.join("recycle-bin"));
        }
        Some(cfg)
    }

    /// `catalog` laid out against the app's directories: the shared config and preview cache,
    /// and a workspace that is **this catalog's alone** ([`crate::paths::workspace_for`]) — the
    /// default catalog's is where it has always been, any other catalog's sits beside it.
    pub fn for_catalog(catalog: PathBuf, dirs: &crate::paths::AppDirs) -> Self {
        Self {
            workspace_dir: crate::paths::workspace_for(&catalog, dirs),
            catalog,
            config_dir: dirs.config_dir.clone(),
            cache_dir: dirs.cache_dir.clone(),
            os_keychain: true,
            recycle: crate::recycle::Recycle::System,
        }
    }

    /// Everything under one directory, the credential store untouched — a test, or a library kept
    /// apart from the app's own.
    pub fn under(root: &Path) -> Self {
        Self {
            catalog: root.join("catalog.db"),
            config_dir: root.join("config"),
            cache_dir: root.join("cache").join("thumbs"),
            workspace_dir: root.join("cache").join("workspace"),
            os_keychain: false,
            recycle: crate::recycle::Recycle::Folder(root.join("recycle-bin")),
        }
    }

    /// This engine's `config.json`.
    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }

    /// Open this engine's config. The engine opens it once, at start, and every read and write of
    /// it goes through that store ([`Engine::config_store`]); a test opens one here to seed the file
    /// before the engine starts.
    pub fn open_config(&self) -> ConfigStore {
        ConfigStore::open(self.config_path(), self.os_keychain)
    }

    /// The exclusive lock file beside the catalog (v2 spec §4.2).
    pub fn lock_path(&self) -> PathBuf {
        let mut name = self.catalog.as_os_str().to_owned();
        name.push(".lock");
        PathBuf::from(name)
    }
}

/// What the engine is doing (v2 spec §4.2) — what `GET /v1/status` will answer and what the shell
/// shows instead of a library while it is not `Ready`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EngineStatus {
    Starting,
    Migrating {
        from: u32,
        to: u32,
    },
    Ready,
    /// `code` is stable (`catalog_locked`, `schema_too_new`, `catalog_open_failed`,
    /// `catalog_unreadable`, `catalog_damaged`, `no_catalog_location`); `message` says what to
    /// do. `catalog_damaged` comes with [`EngineReport::catalog_damaged`].
    Failed {
        code: String,
        message: String,
    },
}

impl EngineStatus {
    /// `Ready` or `Failed` — nothing more will happen on its own.
    pub fn is_settled(&self) -> bool {
        matches!(self, EngineStatus::Ready | EngineStatus::Failed { .. })
    }
}

/// The status and what the user should be told about it — the body `GET /v1/status` will answer
/// (v2 spec §4.2, §4.5).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EngineReport {
    #[serde(flatten)]
    pub status: EngineStatus,
    /// Set when `config.json` did not parse at start: where the bad file was moved. The engine ran
    /// on defaults; reported until [`Engine::dismiss_config_recovered`] (review B12).
    pub config_recovered: Option<PathBuf>,
    /// Set while `config.json` is there and could not be loaded, with why. The engine runs on a
    /// fallback that switches nothing on, the file is left as it is, and settings are not saved
    /// until it loads ([`crate::ConfigStore::unreadable`]).
    pub config_unreadable: Option<String>,
    /// Set while the status is `Failed { code: "catalog_damaged" }`: what the integrity check
    /// found, and the newest backup that passes it — what [`Engine::restore_catalog_backup`]
    /// would bring in (DATA-MODEL §13, ADR-0041).
    pub catalog_damaged: Option<CatalogDamage>,
}

/// A catalog that failed `PRAGMA quick_check` when the engine opened it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CatalogDamage {
    /// What SQLite said, its first lines.
    pub problems: Vec<String>,
    /// The newest backup beside the catalog that passes the check; `None` when there is none.
    pub backup: Option<BackupOffer>,
}

/// A backup a damaged catalog can be restored from.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BackupOffer {
    /// Its file name, beside the catalog — what a restore names.
    pub file: String,
    /// `daily` | `migration`.
    pub kind: &'static str,
    /// When it was taken, seconds since 1970-01-01 UTC.
    pub taken_at: u64,
}

/// The status, shared with the writer thread that moves it.
pub(crate) struct StatusCell {
    status: Mutex<EngineStatus>,
    changed: Condvar,
    /// What the integrity check found, while the status is `catalog_damaged`.
    damage: Mutex<Option<CatalogDamage>>,
}

impl StatusCell {
    fn new(status: EngineStatus) -> Self {
        Self {
            status: Mutex::new(status),
            changed: Condvar::new(),
            damage: Mutex::new(None),
        }
    }

    /// Report the catalog damaged — the status and what goes with it, set together.
    pub(crate) fn set_damaged(&self, status: EngineStatus, damage: CatalogDamage) {
        *self.damage.lock().unwrap_or_else(|p| p.into_inner()) = Some(damage);
        self.set(status);
    }

    /// The catalog is no longer the damaged one (restored, or opened).
    pub(crate) fn clear_damage(&self) {
        *self.damage.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    fn damage(&self) -> Option<CatalogDamage> {
        self.damage
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub(crate) fn set(&self, status: EngineStatus) {
        *self.status.lock().unwrap_or_else(|p| p.into_inner()) = status;
        self.changed.notify_all();
    }

    fn get(&self) -> EngineStatus {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

/// Why the library cannot be read right now (v2 spec §4.2–§4.3).
///
/// A read used to answer in every state — an empty library while the engine was starting or had
/// failed, the last snapshot when a rebuild failed — so "no assets" and "I could not look" were
/// the same answer, and the callers that *delete by what a read says is unreferenced* could not
/// tell them apart (integrity review, findings 1, 8 and 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The engine is not `Ready`: still starting or migrating, or it failed. The status says
    /// which, and for a failure carries the code and what to do.
    NotReady(EngineStatus),
}

impl ReadError {
    /// The stable kind an adapter maps (`lodestash_protocol::codes`).
    pub fn code(&self) -> &'static str {
        match self {
            ReadError::NotReady(_) => lodestash_protocol::codes::UNAVAILABLE,
        }
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::NotReady(EngineStatus::Failed { code, message }) => {
                write!(f, "the library is not open ({code}): {message}")
            }
            ReadError::NotReady(EngineStatus::Migrating { from, to }) => write!(
                f,
                "the catalog is being upgraded (schema {from} to {to}) — the library opens when \
                 that finishes"
            ),
            ReadError::NotReady(_) => f.write_str("the library is still opening"),
        }
    }
}

impl std::error::Error for ReadError {}

struct Inner {
    cfg: EngineConfig,
    config: Arc<ConfigStore>,
    status: Arc<StatusCell>,
    writer: WriterHandle,
    jobs: JobRegistry,
    pump: Arc<AtomicBool>,
    appraise: Arc<crate::throughput::IdentifyShared>,
    focus: Arc<Mutex<AppraiseFocus>>,
    events: tokio::sync::broadcast::Sender<ChangedEvent>,
    publisher: Once,
    /// The operations' state (v2 plan Task 3.1): the approval gate's parked work, the import
    /// queue, the heavy-work limiter, the byte resolvers.
    agents: crate::ops::Agents,
    /// The MCP server child Settings → MCP runs (`mcp_server.rs`).
    mcp: crate::mcp_server::McpServer,
    /// What the shell says about the app: its build, its log folder, its install folder.
    about: crate::about::AboutState,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // No MCP server outlives the engine it forwards to.
        self.mcp.shutdown();
        // The writer finishes the command in hand, closes the catalog and releases the lock.
        self.writer.stop();
    }
}

/// How long a test waits for a new engine to settle ([`Engine::wait_settled`]) — the one declared
/// start-up wait, shared by every test that starts an engine (V2-Q1,
/// `docs/superpowers/plans/2026-11-30-v2-flakes.md`).
///
/// **Declared over the 5 s rule, and why.** Between start and `Ready` the engine does one thing:
/// its writer thread creates (or opens) the catalog. On the workstation a new catalog takes
/// ~30 ms in a debug build and ~0.4 s at worst with sixteen starting at once; a healthy start
/// returns as soon as it is `Ready`, so the bound only decides how long a broken one hangs. On
/// the shared Windows CI runner (4 vCPUs, four tests at a time) the file-system-heavy tests ran
/// 6–31× slower than on the workstation, and two starts beside them passed 5 s (CI run
/// 46411796537, 2026-11-30) — so 5 s is within reach of a healthy cold start there.
#[doc(hidden)]
pub const START_UP_BOUND: Duration = Duration::from_secs(15);

/// The engine: the catalog's one owner. Cheap to clone; every clone is the same engine.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl Engine {
    /// Start an engine on `cfg`. Never fails: a failure is [`EngineStatus::Failed`].
    ///
    /// Synchronously: create the catalog's directory and take `<catalog>.lock`
    /// (`File::try_lock`), so a second engine on the same catalog fails fast with
    /// `catalog_locked` instead of migrating it concurrently. Then the writer thread opens —
    /// creating or migrating — the catalog and reports `Ready`; [`Self::wait_settled`] waits for it.
    pub fn start(cfg: EngineConfig) -> Engine {
        // Semantic search embeds the query exactly as the grid's AI mode does — SigLIP and CLAP,
        // resolved lazily on the first such search and kept (model load is seconds).
        let query: crate::ops::QueryEmbedFn = Box::new(crate::appraise::query_spaces);
        Self::start_inner(cfg, Models::installed(), Some(query))
    }

    /// [`Self::start`], with the embedders given rather than loaded from the model directory —
    /// for appraisal and for encoding semantic-search queries. A test passes
    /// `Models::fixed(None, None)`: no model is loaded, and semantic search is `ai_unavailable`.
    pub fn start_with(cfg: EngineConfig, models: Models) -> Engine {
        let encoders = models.clone();
        let query: crate::ops::QueryEmbedFn = Box::new(move |text| {
            [encoders.visual(), encoders.audio()]
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    let v = e.embed_text(text);
                    (!v.is_empty()).then(|| (e.model_id().to_string(), v))
                })
                .collect()
        });
        Self::start_inner(cfg, models, Some(query))
    }

    fn start_inner(
        cfg: EngineConfig,
        models: Models,
        query: Option<crate::ops::QueryEmbedFn>,
    ) -> Engine {
        let status = Arc::new(StatusCell::new(EngineStatus::Starting));
        // The lock first: only the engine that owns the catalog may write the config. A second
        // instance that was refused reads `config.json` but cannot save it — its copy goes stale
        // as the owner changes settings, and one save from it would put the stale copy back
        // (ADR-0024).
        let lock = take_lock(&cfg);
        // Opened once: the writer, the read model and the shell all read this one.
        let config = Arc::new(match &lock {
            Ok(_) => cfg.open_config(),
            Err(_) => ConfigStore::open_read_only(
                cfg.config_path(),
                cfg.os_keychain,
                "this Lodestash did not get the catalog, so it does not save settings — the \
                 Lodestash that has it does",
            ),
        });
        if let Some(moved) = config.recovered() {
            tracing::error!(to = %moved.display(), "config.json did not parse; running on defaults");
        }
        if let Some(why) = config.unreadable() {
            tracing::error!(%why, "config.json could not be loaded; it is left as it is and nothing is saved over it");
        }
        let jobs = JobRegistry::default();
        // A saved setting is a change a client hears of (`config_gen`, v2 plan Task 3.3).
        let changes = jobs.changes().clone();
        config.on_change(move |_| changes.config());
        let mcp = mcp_server_for(&cfg, config.clone(), jobs.changes().clone());
        let pump = Arc::new(AtomicBool::new(false));
        let appraise = Arc::new(crate::throughput::IdentifyShared::default());
        let focus = Arc::new(Mutex::new(AppraiseFocus::default()));
        let writer = match lock {
            Ok(lock) => crate::writer::spawn(WriterSetup {
                db_path: cfg.catalog.clone(),
                cache_dir: Some(cfg.cache_dir.clone()),
                workspace_dir: Some(cfg.workspace_dir.clone()),
                config: config.clone(),
                lock,
                status: status.clone(),
                jobs: jobs.clone(),
                models,
                pump: pump.clone(),
                appraise: appraise.clone(),
                focus: focus.clone(),
            }),
            Err(failed) => {
                let why = match &failed {
                    EngineStatus::Failed { message, .. } => message.clone(),
                    _ => String::new(),
                };
                tracing::error!(%why, "engine not started");
                status.set(failed);
                WriterHandle::absent(why)
            }
        };
        let (events, _) = tokio::sync::broadcast::channel(64);
        Engine {
            inner: Arc::new(Inner {
                cfg,
                config,
                status,
                writer,
                jobs,
                pump,
                appraise,
                focus,
                events,
                publisher: Once::new(),
                agents: crate::ops::Agents::new(query),
                mcp,
                about: Default::default(),
            }),
        }
    }

    /// An engine that could not even be configured — no catalog location on this system. It
    /// reports `Failed { code, message }`, and refuses every write and every read with it.
    pub fn failed(code: &str, message: &str) -> Engine {
        let status = Arc::new(StatusCell::new(EngineStatus::Failed {
            code: code.into(),
            message: message.into(),
        }));
        let cfg = EngineConfig {
            catalog: PathBuf::new(),
            config_dir: PathBuf::new(),
            cache_dir: PathBuf::new(),
            workspace_dir: PathBuf::new(),
            os_keychain: false,
            recycle: crate::recycle::Recycle::Folder(PathBuf::new()),
        };
        // Nowhere to keep a config either: defaults, held in memory.
        let config = Arc::new(ConfigStore::in_memory());
        let (events, _) = tokio::sync::broadcast::channel(64);
        let jobs = JobRegistry::default();
        let mcp = mcp_server_for(&cfg, config.clone(), jobs.changes().clone());
        Engine {
            inner: Arc::new(Inner {
                cfg,
                config,
                status,
                writer: WriterHandle::absent(message),
                jobs,
                pump: Arc::new(AtomicBool::new(false)),
                appraise: Arc::new(crate::throughput::IdentifyShared::default()),
                focus: Arc::new(Mutex::new(AppraiseFocus::default())),
                events,
                publisher: Once::new(),
                agents: crate::ops::Agents::new(None),
                mcp,
                about: Default::default(),
            }),
        }
    }

    pub(crate) fn mcp_server(&self) -> &crate::mcp_server::McpServer {
        &self.inner.mcp
    }

    /// What the shell knows about the app — its build, its log folder, the folder it is
    /// installed in — for Settings' ABOUT card (`app_info`). The desktop calls this as it serves.
    pub fn set_app_shell(&self, shell: crate::AppShell) {
        self.inner.about.set(shell);
    }

    pub(crate) fn app_shell(&self) -> crate::AppShell {
        self.inner.about.get()
    }

    /// Run Settings → MCP's server with `launch` (UI-SPEC §11.5): from now on the engine starts
    /// `lodestash-mcp --http <port>` while the setting is on, and stops it when it goes off. The
    /// desktop calls this once its server is listening and its handshake is written.
    pub fn attach_mcp_server(&self, launch: crate::mcp_server::McpLaunch) {
        self.inner.mcp.attach(launch);
    }

    /// Restart an MCP server that stops by itself by `policy` instead of the app's
    /// ([`crate::mcp_server::RESTART_WAITS`]) — a test's short waits.
    pub fn set_mcp_restart_policy(&self, policy: crate::mcp_server::RestartPolicy) {
        self.inner.mcp.set_restart_policy(policy);
    }

    /// This process may not run the MCP server; `mcp_server_status` says `why`.
    pub fn refuse_mcp_server(&self, why: impl Into<String>) {
        self.inner.mcp.refuse(why.into());
    }

    /// Stop the MCP server child and its supervisor, and wait for both — for leaving. Nothing
    /// starts it again.
    pub fn stop_mcp_server(&self) {
        self.inner.mcp.shutdown();
    }

    /// Keep the MCP access token in `store` — a test's credential store, which stands for the OS
    /// one (it survives what the test calls a restart).
    pub fn set_mcp_token_store(&self, store: Box<dyn crate::secrets::SecretStore>) {
        self.inner.mcp.set_token_store(store, true);
    }

    /// Keep the agent destinations' own tokens in `vault` — a test's credential store, which
    /// stands for the OS one (ADR-0043).
    pub fn set_destination_token_vault(&self, vault: Box<dyn crate::secrets::SecretVault>) {
        self.inner.mcp.set_destination_vault(vault, true);
    }

    /// The agent destination whose own token `presented` is (ADR-0043), for the API adapter to
    /// tell a caller apart by: compared in constant time against every destination's token.
    /// `None` for anything else — a revoked token, a removed destination's, the server's own.
    pub fn agent_destination(&self, presented: &str) -> Option<lodestash_protocol::DestinationId> {
        self.inner
            .mcp
            .identify(presented.as_bytes())
            .and_then(|id| lodestash_protocol::DestinationId::new(&id))
    }

    pub(crate) fn agents_slot(&self) -> &crate::ops::Agents {
        &self.inner.agents
    }

    /// What the engine is doing now.
    pub fn status(&self) -> EngineStatus {
        self.inner.status.get()
    }

    /// The status, with what the user still has to be told (a recovered config).
    pub fn report(&self) -> EngineReport {
        EngineReport {
            status: self.status(),
            config_recovered: self.config_recovered(),
            config_unreadable: self.inner.config.unreadable(),
            catalog_damaged: self.inner.status.damage(),
        }
    }

    /// Where a `config.json` that failed to parse at start was moved, until dismissed (B12).
    pub fn config_recovered(&self) -> Option<PathBuf> {
        self.inner.config.recovered()
    }

    /// The user has seen that their config was reset.
    pub fn dismiss_config_recovered(&self) {
        self.inner.config.dismiss_recovered();
    }

    /// Wait until the engine is `Ready` or `Failed`, at most `timeout`, and say which. A test
    /// passes [`START_UP_BOUND`].
    pub fn wait_settled(&self, timeout: Duration) -> EngineStatus {
        let deadline = Instant::now() + timeout;
        let cell = &self.inner.status;
        let mut status = cell.status.lock().unwrap_or_else(|p| p.into_inner());
        while !status.is_settled() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            status = cell
                .changed
                .wait_timeout(status, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        status.clone()
    }

    /// The paths this engine was started with.
    pub fn config(&self) -> &EngineConfig {
        &self.inner.cfg
    }

    /// This engine's configuration — the only way to read or write its `config.json`.
    pub fn config_store(&self) -> &Arc<ConfigStore> {
        &self.inner.config
    }

    /// Every committed change, coalesced (ADR-0016). The publisher starts with the first
    /// subscriber; until then marks only accumulate, so a headless engine emits nothing.
    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<ChangedEvent> {
        let rx = self.inner.events.subscribe();
        self.inner.publisher.call_once(|| {
            let tx = self.inner.events.clone();
            self.inner
                .jobs
                .changes()
                .spawn_publisher(PUBLISH_WINDOW, move |event| {
                    // No subscriber left is not an error: the event is simply not wanted.
                    let _ = tx.send(event);
                });
        });
        rx
    }

    /// The writer: typed commands, replies bounded by a timeout.
    pub fn writer(&self) -> &WriterHandle {
        &self.inner.writer
    }

    /// The catalog generation now (ADR-0016): it climbs once per committed change.
    pub fn catalog_generation(&self) -> u64 {
        self.inner.jobs.changes().catalog_generation()
    }

    /// The one job registry (v2 spec §4.1): the tray reads it, and so does the HTTP API.
    pub fn jobs(&self) -> &JobRegistry {
        &self.inner.jobs
    }

    /// True while the writer runs an appraise pass (B11d).
    pub fn pump_active(&self) -> bool {
        self.inner.pump.load(Ordering::Relaxed)
    }

    /// The running appraise pass's counters (B11d).
    pub fn appraise_progress(&self) -> &JobProgress {
        &self.inner.appraise
    }

    /// What identification shares besides the catalog: the pass's counters, the person's pause
    /// and the rate meter (v2 P8 Task 7).
    pub fn identify_shared(&self) -> &crate::throughput::IdentifyShared {
        &self.inner.appraise
    }

    /// Where the user is looking (UI-SPEC §3): the next appraise pass takes this order. Never a
    /// writer command — browsing must not queue behind a running pass.
    pub fn set_appraise_focus(&self, focus: AppraiseFocus) {
        if let Ok(mut f) = self.inner.focus.lock() {
            *f = focus;
        }
    }

    /// An adapter dispatched `op` for a caller (the person's window, an agent). Unless it is one
    /// nobody made by hand — `feed`: the client re-asked because the change feed said the catalog
    /// moved; or a heartbeat ([`crate::pace::NOT_ACTIVITY`]) — it is someone using the app, and the
    /// backlog lane goes back to its polite pace at once (KANBAN R10, [`crate::pace`]).
    pub fn note_request(&self, op: &str, feed: bool) {
        if crate::pace::is_activity(op, feed) {
            self.inner.appraise.activity.note();
        }
    }

    /// When someone last used the app, and the backlog lane's pace that follows from it.
    pub fn activity(&self) -> &crate::pace::Activity {
        &self.inner.appraise.activity
    }
}

/// The MCP server's supervisor for an engine on `cfg`. Its token rests in the OS credential store
/// only on the person's own profile (`os_keychain` and no `LODESTASH_*` override); anywhere else it
/// is held in memory and never touches that store.
fn mcp_server_for(
    cfg: &EngineConfig,
    config: Arc<ConfigStore>,
    changes: crate::changes::Changes,
) -> crate::mcp_server::McpServer {
    use crate::secrets::{
        MemorySecret, MemoryVault, OsCredential, OsVault, SecretStore, SecretVault,
    };
    type Stores = (Box<dyn SecretStore>, Box<dyn SecretVault>, bool);
    let (store, vault, durable): Stores = if crate::mcp_server::token_in_os_store(
        cfg.os_keychain,
        crate::models::profile_overridden(),
    ) {
        (
            Box::new(OsCredential::MCP_TOKEN),
            Box::new(OsVault::destinations()),
            cfg!(windows),
        )
    } else {
        (
            Box::<MemorySecret>::default(),
            Box::<MemoryVault>::default(),
            false,
        )
    };
    crate::mcp_server::McpServer::new(config, changes, store, durable, vault)
}

/// Create the catalog's directory and take its exclusive lock. The lock is held by the writer
/// thread for its life: a second engine on this catalog is told so instead of migrating it.
fn take_lock(cfg: &EngineConfig) -> Result<std::fs::File, EngineStatus> {
    let fail = |code: &str, message: String| EngineStatus::Failed {
        code: code.into(),
        message,
    };
    if let Some(dir) = cfg.catalog.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| {
            fail(
                "catalog_open_failed",
                format!("could not create the catalog folder {}: {e}", dir.display()),
            )
        })?;
    }
    let path = cfg.lock_path();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| {
            fail(
                "catalog_open_failed",
                format!("could not open the catalog lock {}: {e}", path.display()),
            )
        })?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(fail(
            "catalog_locked",
            format!(
                "another Lodestash is already using the catalog at {} — close it, or point this \
                 one at a different catalog",
                cfg.catalog.display()
            ),
        )),
        Err(std::fs::TryLockError::Error(e)) => Err(fail(
            "catalog_open_failed",
            format!(
                "could not lock the catalog at {}: {e}",
                cfg.catalog.display()
            ),
        )),
    }
}
