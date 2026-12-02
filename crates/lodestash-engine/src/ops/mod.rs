//! The operations (v2 spec §5, plan Task 3.1): the engine implements
//! [`lodestash_protocol::Operations`], one method per catalog entry, so an operation declared
//! there with no implementation here does not compile.
//!
//! This is the domain half of what used to be `lodestash-api`'s `ServerState`: discovery and its
//! cursors, the approval gate and the work parked on it, the import queue and its leases, the
//! export sandbox and copy, the heavy-work limiter and the byte resolvers. The HTTP adapter keeps
//! only what an adapter owns — tokens, sessions, the allow-list view — and reaches all of this
//! through [`lodestash_protocol::dispatch`].
//!
//! Every answer is a `Result<_, ApiError>`. A catalog error is mapped by its kind
//! ([`core_err`]), a writer refusal by its variant ([`write_err`]); the codes are ENGINE-API §4 and
//! §8.4's, and the adapter maps each to its status.
//!
//! **Who is asking** ([`Caller`]) decides three things here and nothing else: an agent's gated
//! operation parks on the person's approval and a person's runs; an agent receives bytes only as
//! far as the person's byte consent releases them (`egress::agent_may_receive`, ADR-0032); and a
//! write is reported to the shell under the caller's
//! origin (ADR-0016). The per-tool allow-list is the adapter's (it gates a request before it
//! reaches the engine).

mod analysis;
mod approval;
mod bridge;
mod collections;
mod connect;
mod discovery;
mod drops;
mod entries;
mod entry_contents;
mod evidence;
mod export;
mod file_copy;
mod files;
mod frame;
mod gate;
mod identify;
mod library;
mod mapping;
mod packages;
mod projects;
mod sources;
mod stats;
mod system;
mod tags;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_agent_writes;
#[cfg(test)]
mod tests_ai_match;
#[cfg(test)]
mod tests_connect;
#[cfg(test)]
mod tests_entries;
#[cfg(test)]
mod tests_entry_contents;
#[cfg(test)]
mod tests_export_names;
#[cfg(test)]
mod tests_folders;
#[cfg(test)]
mod tests_import_conflict;
#[cfg(test)]
mod tests_level1;
#[cfg(test)]
mod tests_level1_guids;
#[cfg(test)]
mod tests_pack_import;
#[cfg(test)]
mod tests_pack_previews;
#[cfg(test)]
mod tests_unreachable;
#[cfg(test)]
mod tests_viewer;
mod unity_meta;

use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, RwLock};

use lodestash_core::catalog::{Catalog, CatalogReader};
use lodestash_core::error::{CoreError, ErrorKind};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError, Caller, Operations};
use serde_json::{json, Value};

use crate::changes::Origin;
use crate::engine::{EngineStatus, ReadError};
use crate::writer::{Op, WriteError};
use crate::Engine;

pub use drops::{DropSignal, DROP_LIMIT};
pub use export::ExportReport;
pub use files::{PayloadFn, PreviewFn, PreviewSubject, QueryEmbedFn, HEAVY_DEADLINE, HEAVY_SLOTS};
pub use frame::external_url;
pub use projects::{ImportError, ImportKickoff, ImportQueuePayload};

/// What the operations keep between calls. One per engine.
pub(crate) struct Agents {
    /// The operations' own read-only connection (as the API's was): opened on first use once the
    /// engine is `Ready`, so it never races the writer's migration.
    reader: Mutex<Option<CatalogReader>>,
    /// The Library's own read-only connection (`read_sql`, v2 P8): the screens' reads, kept off
    /// the agents' connection so a long agent read does not hold up a page.
    library_reader: Mutex<Option<CatalogReader>>,
    /// Work parked on the person's approval, by job id (ENGINE-API §2 "Server-side
    /// confirmation"). The jobs themselves are in the registry, `awaiting_approval`.
    gate: Mutex<std::collections::HashMap<String, gate::Parked>>,
    /// Approved imports waiting for a Unity plugin to drain and ack (ENGINE-API §5.3).
    import_queue: Mutex<Vec<projects::QueueEntry>>,
    /// When each project's Unity plugin last polled its queue — the plugin's heartbeat, which
    /// decides how an import lands (UI-SPEC §16.3; ADR-0036). In memory, like the queue.
    plugin_seen: Mutex<std::collections::HashMap<i64, std::time::Instant>>,
    /// Archive pulls in flight, bounded by [`HEAVY_SLOTS`].
    heavy_in_flight: Arc<AtomicUsize>,
    /// How long a caller waits for one heavy job; a test shortens it.
    heavy_deadline: Mutex<std::time::Duration>,
    /// Overrides for the byte resolvers and the query encoder. `None` is the engine's own.
    preview: RwLock<Option<Arc<PreviewFn>>>,
    payload: RwLock<Option<Arc<PayloadFn>>>,
    query: RwLock<Option<Arc<QueryEmbedFn>>>,
    /// Where Delete sends files instead of the config's bin (a test's).
    recycle: RwLock<Option<Arc<dyn crate::recycle::RecycleBin>>>,
    /// The desktop's own actions — reveal, open, the folder dialog — when a shell attached them.
    desktop: RwLock<Option<Arc<dyn Desktop>>>,
    /// What was dragged over and dropped on the window (`drops.rs`), from the shell.
    drops: drops::Drops,
    /// What each folder's last pack discovery found, by folder (`packages.rs`). In memory, like
    /// the jobs: a restart forgets it and the folder is searched again.
    discovered: Mutex<std::collections::HashMap<String, packages::Discovery>>,
    /// Where to look for a Unity Asset Store cache instead of where Unity keeps it.
    unity_roots: Mutex<Option<Vec<std::path::PathBuf>>>,
    /// Where to read Unity Hub's projects instead of the person's (`connect.rs`); set, it also
    /// lets an engine that is not the person's profile look for project folders.
    unity_hub: Mutex<Option<Option<std::path::PathBuf>>>,
    /// Where this engine keeps its AI models instead of where its profile says (`system.rs`).
    models_dir: Mutex<Option<std::path::PathBuf>>,
    /// The loopback port the API adapter bound; `0` while none has.
    bridge_port: std::sync::atomic::AtomicU32,
    /// Candidate archives' manifests, read off the request thread (`retarget_preview`).
    manifests: bridge::ManifestReads,
    /// How long `retarget_preview` waits for one; a test shortens it.
    manifest_wait: Mutex<std::time::Duration>,
    /// Relink candidates hashed under the heavy-work slots (`relink_asset_preview`).
    relink_hashes: bridge::RelinkHashes,
    /// Told of every path a scan's crawl asks about — a test's view of the walk.
    #[cfg(test)]
    pub(crate) scan_visit: Mutex<Option<Arc<ScanVisitFn>>>,
}

/// A test's view of a scan's walk: every path the crawl asks about.
#[cfg(test)]
pub(crate) type ScanVisitFn = dyn Fn(&std::path::Path) + Send + Sync;

/// What only a desktop shell can do for the person at the machine (v2 spec §6 "System
/// operations"): the shell attaches it ([`Engine::set_desktop`]); an engine without one answers
/// these operations `unavailable`.
pub trait Desktop: Send + Sync {
    /// Show `path` selected in the system file manager.
    fn reveal(&self, path: &std::path::Path) -> Result<(), String>;
    /// Open `path` with its default application.
    fn open(&self, path: &std::path::Path) -> Result<(), String>;
    /// The native folder dialog; `None` when the person cancelled.
    fn pick_folder(&self, title: &str) -> Result<Option<std::path::PathBuf>, String>;
    /// The native file dialog, offering only files with one of `extensions` (no dot; empty: any
    /// file); `None` when the person cancelled.
    fn pick_file(
        &self,
        title: &str,
        extensions: &[String],
    ) -> Result<Option<std::path::PathBuf>, String>;
    /// Open `url` in the person's browser. The engine has already checked it
    /// ([`external_url`]): an absolute `http`/`https` URL with a host, no credentials, and no
    /// whitespace, quote or backslash — so it is one argument to whatever opens it.
    fn open_url(&self, url: &str) -> Result<(), String>;
}

impl Agents {
    pub(crate) fn new(query: Option<QueryEmbedFn>) -> Self {
        Self {
            reader: Mutex::new(None),
            library_reader: Mutex::new(None),
            gate: Mutex::default(),
            import_queue: Mutex::default(),
            plugin_seen: Mutex::default(),
            heavy_in_flight: Arc::default(),
            heavy_deadline: Mutex::new(HEAVY_DEADLINE),
            preview: RwLock::new(None),
            payload: RwLock::new(None),
            query: RwLock::new(query.map(Arc::new)),
            recycle: RwLock::new(None),
            desktop: RwLock::new(None),
            drops: drops::Drops::default(),
            discovered: Mutex::default(),
            unity_roots: Mutex::new(None),
            unity_hub: Mutex::new(None),
            models_dir: Mutex::new(None),
            bridge_port: std::sync::atomic::AtomicU32::new(0),
            manifests: Default::default(),
            manifest_wait: Mutex::new(bridge::MANIFEST_WAIT),
            relink_hashes: Default::default(),
            #[cfg(test)]
            scan_visit: Mutex::new(None),
        }
    }
}

/// A lock whose holder panicked still holds plain data.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// An error with a code, a message and a `detail` sentence (v1 envelopes carry one).
pub(crate) fn refusal(code: &str, message: impl Into<String>, detail: &str) -> ApiError {
    ApiError::new(code, message).with_detail(json!(detail))
}

/// ENGINE-API §8.4 `invalid_argument` (400): the request is malformed or out of range.
/// A body the engine built, as the type its operation declares. The one builder stays the
/// source of the bytes (`Job::to_wire`, `ImportKickoff::to_json`), so typing an answer cannot
/// change it; a body that does not fit its declared type is our fault, logged and `internal`.
fn typed<T: serde::de::DeserializeOwned>(body: Value) -> Result<T, ApiError> {
    serde_json::from_value(body).map_err(|e| {
        tracing::error!(%e, "an answer does not fit its declared shape");
        ApiError::new(codes::INTERNAL, "The answer could not be reported.")
    })
}

/// The person's own session, or `denied` — for what must never reach an agent even if an adapter
/// let it through (the MCP server's token).
fn person_only(caller: &Caller) -> Result<(), ApiError> {
    match caller {
        Caller::Ui => Ok(()),
        _ => Err(ApiError::new(
            codes::DENIED,
            "only the person at the app may do this",
        )),
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new("invalid_argument", message)
}

/// A catalog error as the code its **kind** calls for (ENGINE-API §4, v2 spec §4.4): the failures
/// a caller can act on carry core's sentence; anything else is a fault of ours — `job_failed`, its
/// text logged and not sent.
pub fn core_err(e: CoreError) -> ApiError {
    // A refusal that carries its own stable code answers it (ENGINE-API §8.4, §8.5).
    if let CoreError::Coded { code, message, .. } = &e {
        tracing::debug!(%e, "request refused");
        return ApiError::new(*code, message.clone());
    }
    let code = match e.kind() {
        ErrorKind::NotFound => codes::NOT_FOUND,
        ErrorKind::Invalid => codes::INVALID,
        ErrorKind::Conflict => codes::CONFLICT,
        ErrorKind::Unavailable => codes::UNAVAILABLE,
        ErrorKind::Internal => {
            tracing::warn!(%e, "catalog query failed");
            return ApiError::new("job_failed", "The catalog query failed.");
        }
    };
    tracing::debug!(%e, code, "request refused");
    ApiError::new(code, e.to_string())
}

/// A writer refusal as ENGINE-API §4 codes it. `Failed` — the command ran and said no — keeps the
/// code each operation has always answered (`failed`), with the writer's reason as the detail; the
/// typed variants answer their own kinds: `busy` (not run, or still running — the message says
/// which), `conflict`, `unavailable`, and `internal` for a command that panicked (its text logged,
/// not sent).
pub fn write_err(e: WriteError, failed: (&str, &str)) -> ApiError {
    match e {
        WriteError::Failed(why) => refusal(failed.0, failed.1, &why),
        WriteError::Conflict(why) => ApiError::new(codes::CONFLICT, why),
        e @ (WriteError::Busy | WriteError::StillRunning) => {
            ApiError::new(codes::BUSY, e.to_string())
        }
        WriteError::Unavailable(why) => ApiError::new(codes::UNAVAILABLE, why),
        WriteError::Internal(why) => {
            tracing::error!(%why, "a writer command failed unexpectedly");
            ApiError::new(
                codes::INTERNAL,
                "the write failed unexpectedly; the writer is still running",
            )
        }
    }
}

/// How long `restore_catalog_backup` waits for the restored catalog to open before it answers
/// with the status as it is then. Not a test's wait: a restored backup from an older schema
/// migrates first, which on a large catalog takes seconds; the change feed reports the rest.
const RESTORE_SETTLE: std::time::Duration = std::time::Duration::from_secs(30);

/// A reading connection for the engine's read slots. While appraisal writes, an AI search on it
/// reuses the last vector snapshot for up to [`lodestash_core::catalog::SNAPSHOT_REBUILD_EVERY`]
/// instead of re-reading every vector on each query (S9, M12; `snapshots.rs`).
fn bounded_reader(catalog: &std::path::Path) -> Result<CatalogReader, ApiError> {
    let reader = Catalog::open_reader(catalog).map_err(core_err)?;
    reader.bound_snapshot_rebuilds(lodestash_core::catalog::SNAPSHOT_REBUILD_EVERY);
    Ok(reader)
}

/// What an agent may read of a status body: `config_recovered` as its file name, and the home
/// directory written `~` in every other string.
fn redact_paths(v: &mut Value) {
    if let Some(recovered) = v.get_mut("config_recovered") {
        if let Some(name) = recovered
            .as_str()
            .and_then(|p| std::path::Path::new(p).file_name())
            .map(|n| n.to_string_lossy().into_owned())
        {
            *recovered = Value::String(name);
        }
    }
    let Some(home) = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()) else {
        return;
    };
    if home.len() < 2 {
        return;
    }
    fn walk(v: &mut Value, home: &str, alt: &str) {
        match v {
            Value::String(s) if s.contains(home) || s.contains(alt) => {
                *s = s.replace(home, "~").replace(alt, "~");
            }
            Value::Array(items) => items.iter_mut().for_each(|i| walk(i, home, alt)),
            Value::Object(fields) => fields.values_mut().for_each(|f| walk(f, home, alt)),
            _ => {}
        }
    }
    let alt = home.replace('\\', "/");
    walk(v, &home, &alt);
}

/// ENGINE-API §8.4: a job id this session never issued (jobs live for the session).
fn job_not_found() -> ApiError {
    refusal(
        "job_not_found",
        "No such job.",
        "Jobs live for the session that created them.",
    )
}

/// The person at the machine, as opposed to anything holding the bearer token. A caller this
/// engine does not know is an agent: the gates fail closed (ADR-0024).
pub(crate) fn is_person(caller: &Caller) -> bool {
    matches!(caller, Caller::Ui)
}

/// An agent's byte refusal (ADR-0032): `bytes_not_released` (403), the sentence naming what is
/// missing, and `detail.missing_consent` — `mcp_bytes_enabled`, `agent_destination`,
/// `visual_bytes`, `audio_bytes`, `remote_audio` or `modality` — for a client to act on.
fn bytes_refusal(denied: &crate::egress::Denied, media_type: Option<&str>) -> ApiError {
    ApiError::new("bytes_not_released", denied.to_string()).with_detail(json!({
        "missing_consent": denied.missing_consent(),
        "media_type": media_type,
    }))
}

/// Who a write is reported as (ADR-0016).
pub(crate) fn origin_of(caller: &Caller) -> Origin {
    if is_person(caller) {
        Origin::User
    } else {
        Origin::Agent
    }
}

impl Engine {
    pub(crate) fn agents(&self) -> &Agents {
        self.agents_slot()
    }

    /// Where Delete sends files: a bin set with [`Self::set_recycle_bin`], else the config's.
    pub fn recycle_bin(&self) -> Arc<dyn crate::recycle::RecycleBin> {
        self.agents()
            .recycle
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .unwrap_or_else(|| self.config().recycle.bin())
    }

    /// Send deleted files to `bin` instead (a test's).
    pub fn set_recycle_bin(&self, bin: Arc<dyn crate::recycle::RecycleBin>) {
        *self
            .agents()
            .recycle
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Some(bin);
    }

    /// Attach the shell's desktop actions (reveal, open, the folder dialog).
    pub fn set_desktop(&self, desktop: Arc<dyn Desktop>) {
        *self
            .agents()
            .desktop
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Some(desktop);
    }

    pub(crate) fn desktop(&self) -> Result<Arc<dyn Desktop>, ApiError> {
        self.agents()
            .desktop
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .ok_or_else(|| {
                ApiError::new(
                    codes::UNAVAILABLE,
                    "no desktop shell is attached to this engine, so it cannot open windows",
                )
            })
    }

    /// Run `f` on the operations' read connection. `unavailable` while the engine is not `Ready`
    /// — a read is never answered from a catalog that is still opening or failed to.
    pub(crate) fn with_reader<T>(
        &self,
        f: impl FnOnce(&CatalogReader) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let status = self.status();
        if status != EngineStatus::Ready {
            return Err(ApiError::new(
                codes::UNAVAILABLE,
                ReadError::NotReady(status).to_string(),
            ));
        }
        let mut slot = lock(&self.agents().reader);
        if slot.is_none() {
            *slot = Some(bounded_reader(&self.config().catalog)?);
        }
        f(slot.as_ref().expect("opened above"))
    }

    /// `unavailable` unless the engine is `Ready` — for an operation that reads no catalog but
    /// must not act for one that is still opening or failed to.
    pub(crate) fn ready(&self) -> Result<(), ApiError> {
        let status = self.status();
        if status != EngineStatus::Ready {
            return Err(ApiError::new(
                codes::UNAVAILABLE,
                ReadError::NotReady(status).to_string(),
            ));
        }
        Ok(())
    }

    /// One call on the Library's reader (`read_sql`) — as [`Self::with_reader`], on a connection
    /// of its own.
    pub(crate) fn with_library_reader<T>(
        &self,
        f: impl FnOnce(&CatalogReader) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let status = self.status();
        if status != EngineStatus::Ready {
            return Err(ApiError::new(
                codes::UNAVAILABLE,
                ReadError::NotReady(status).to_string(),
            ));
        }
        let mut slot = lock(&self.agents().library_reader);
        if slot.is_none() {
            *slot = Some(bounded_reader(&self.config().catalog)?);
        }
        f(slot.as_ref().expect("opened above"))
    }

    /// May `caller` receive the bytes of a `media_type` asset? The person always may; an agent as
    /// far as the person's byte consent releases them — the master switch, then the most
    /// restrictive per-modality consent among the agent destinations (ADR-0032). Read from the
    /// config on every call, so a Settings change applies to the next request. The refusal is
    /// `bytes_not_released`, naming the missing consent in its message and `detail`.
    pub(crate) fn agent_bytes(&self, caller: &Caller, media_type: &str) -> Result<(), ApiError> {
        if is_person(caller) {
            return Ok(());
        }
        let destination = caller.destination().map(|d| d.as_str());
        self.config_store()
            .read(|c| crate::egress::agent_may_receive_as(c, destination, media_type))
            .map_err(|denied| bytes_refusal(&denied, Some(media_type)))
    }

    /// [`Self::agent_bytes`] for the asset `id`. With nothing released at all it refuses before
    /// the asset is looked up; otherwise its media type is read from the catalog — metadata, which
    /// an agent may read; nothing of the file is touched. An id with no live asset has no bytes to
    /// release: the caller's own not-found answers it.
    pub(crate) fn agent_bytes_for(&self, caller: &Caller, id: i64) -> Result<(), ApiError> {
        if is_person(caller) {
            return Ok(());
        }
        let destination = caller.destination().map(|d| d.as_str());
        self.config_store()
            .read(|c| crate::egress::agent_may_receive_any_as(c, destination))
            .map_err(|denied| bytes_refusal(&denied, None))?;
        match self.asset_row(id)? {
            Some(row) => self.agent_bytes(caller, &row.media_type),
            None => self
                .library_row(id, |_, _, _| Ok(()))?
                .map_or(Ok(()), |(row, ())| {
                    self.agent_bytes(caller, row.media_type().map_or("", |m| m.code()))
                }),
        }
    }

    /// Does an agent receive any bytes at all now — some modality released (`bytes_released` in
    /// `server_info` and the bridge status)? Asked for `caller`: an agent its destination's own
    /// token identified is answered for that destination (ADR-0044).
    pub(crate) fn any_bytes_released(&self, caller: &Caller) -> bool {
        let destination = caller.destination().map(|d| d.as_str());
        self.config_store()
            .read(|c| !crate::egress::agent_release_as(c, destination).is_empty())
    }

    /// Is the agent tool `name` switched on (UI-SPEC §11.5)? Read from the config on every call,
    /// so a Settings change applies to the next request.
    pub fn agent_tool_enabled(&self, name: &str) -> bool {
        self.config_store()
            .read(|c| c.mcp_enabled_tools())
            .is_none_or(|on| on.contains(name))
    }

    /// One writer command on `caller`'s behalf.
    pub(crate) fn write_as(
        &self,
        caller: &Caller,
        op: Op,
        failed: (&str, &str),
    ) -> Result<crate::WriteResult, ApiError> {
        self.writer()
            .run_as(op, origin_of(caller))
            .map_err(|e| write_err(e, failed))
    }

    /// The engine's status as `caller` may read it (`GET /v1/status`, the `status` event). The
    /// person reads it whole. An agent reads it with paths redacted (ADR-0024): the set-aside
    /// config is named by its file name alone, and the home directory in any message is `~` — a
    /// model has no use for where the user's profile is, and what it reads may be sent anywhere.
    pub fn status_for(&self, caller: &Caller) -> Value {
        let mut v = serde_json::to_value(self.report()).unwrap_or(Value::Null);
        if !is_person(caller) {
            redact_paths(&mut v);
        }
        v
    }

    /// [`Self::status_for`] as the typed answer `get_status` declares — the same body.
    fn typed_status(&self, caller: &Caller) -> Result<StatusReport, ApiError> {
        serde_json::from_value(self.status_for(caller)).map_err(|e| {
            tracing::error!(%e, "the status report does not fit its declared shape");
            ApiError::new(
                codes::INTERNAL,
                "The engine's status could not be reported.",
            )
        })
    }

    /// `{app, schema, api, …}` (ENGINE-API §4 "Versioning", "Capabilities").
    fn server_info(&self, caller: &Caller) -> Result<Value, ApiError> {
        let (schema, catalog_id) =
            self.with_reader(|cat| Ok((cat.schema_version(), cat.catalog_id())))?;
        let enabled: Vec<&str> = crate::config::agent_tool_names()
            .filter(|name| self.agent_tool_enabled(name))
            .collect();
        let writer = if self.writer().is_available() {
            "in_process"
        } else {
            "none"
        };
        let mut info = json!({
            "app": env!("CARGO_PKG_VERSION"),
            "schema": schema.map_err(core_err)?,
            "api": "v1",
            "catalog_id": catalog_id.map_err(core_err)?,
            "writer": writer,
            "writer_detail": Value::Null,
            "bytes_released": self.any_bytes_released(caller),
            "enabled_tools": enabled,
        });
        // Which agent destination the caller's own token identified (ADR-0044): absent for an
        // agent nothing identifies, so the answer is unchanged for every caller before it.
        if let Some(destination) = caller.destination() {
            info["agent_destination"] = json!(destination.as_str());
        }
        Ok(info)
    }

    /// `get_job_status` — any job of the session, by its id. A job this session does not know is
    /// `job_not_found` (ENGINE-API §8.4), never assumed finished.
    fn job_status(&self, id: &str) -> Result<JobStatus, ApiError> {
        identify::job_status(&*self.jobs().get(id).ok_or_else(job_not_found)?)
    }

    /// `cancel_job` — idempotent; a finished job is left alone.
    fn cancel(&self, id: &str) -> Result<JobStatus, ApiError> {
        let job = self.jobs().get(id).ok_or_else(job_not_found)?;
        job.cancel();
        // An import has no worker to notice the flag: it waits in the editor's queue. Not yet
        // handed out, it is taken out and ends now; handed out, the editor's ack still lands it.
        if job.kind == "import" {
            self.drop_queued_import(&job);
        }
        identify::job_status(&job)
    }

    /// `identify_asset` — one job, the writer's pass reporting through it (v2 plan Task 3.1).
    fn identify(&self, caller: &Caller, asset_ids: Vec<i64>) -> Result<JobStatus, ApiError> {
        if asset_ids.is_empty() {
            return Err(refusal(
                "invalid_request",
                "Identify refused.",
                "asset_ids must not be empty",
            ));
        }
        // The person paused identification; an agent's pass waits for their resume like theirs.
        if self.identify_shared().is_paused() {
            return Err(ApiError::new(
                lodestash_protocol::codes::CONFLICT,
                "Identification is paused by the person at the machine. Try again after they resume it.",
            ));
        }
        let job = self.jobs().create(
            "identify",
            crate::jobs::counted("Identify", asset_ids.len(), "asset"),
            origin_of(caller),
            crate::jobs::JobState::Queued,
            true,
        );
        let (engine, carried, origin) = (self.clone(), job.clone(), origin_of(caller));
        // The pass is bounded but long; the caller polls the job rather than wait for it.
        std::thread::spawn(move || {
            // The caller named these assets: their stage failures are forgotten (ADR-0028).
            let op = Op::IdentifyIds {
                asset_ids,
                set: crate::writer::IdentifySet::Named,
                job: Some(carried.clone()),
            };
            if let Err(e) = engine.writer().run_as(op, origin) {
                carried.fail(e.to_string());
            }
        });
        identify::job_status(&job)
    }

    /// `unpack_package` — one job that ends with the unpack's real outcome, not when the writer
    /// accepts it (v2 plan Task 3.1).
    fn unpack(&self, caller: &Caller, package_id: i64) -> Result<JobStatus, ApiError> {
        self.unpack_entries(
            caller,
            package_id,
            None,
            format!("Unpack package {package_id}"),
        )
    }

    /// [`Self::unpack`] of the whole pack (`guids: None`) or of chosen entries
    /// (`extract_package_entries`).
    pub(crate) fn unpack_entries(
        &self,
        caller: &Caller,
        package_id: i64,
        guids: Option<Vec<String>>,
        label: String,
    ) -> Result<JobStatus, ApiError> {
        let job = self.jobs().create(
            "unpack",
            label,
            origin_of(caller),
            crate::jobs::JobState::Queued,
            true,
        );
        let (engine, carried, origin) = (self.clone(), job.clone(), origin_of(caller));
        // The writer answers on acceptance, but may be busy with a pass first: off this thread.
        std::thread::spawn(move || {
            let op = Op::ExtractPackage {
                package_id,
                job: Some(carried.clone()),
                guids,
            };
            if let Err(e) = engine.writer().run_as(op, origin) {
                carried.fail(e.to_string());
            }
        });
        identify::job_status(&job)
    }
}

impl Operations for Engine {
    fn get_server_info(&self, caller: &Caller, _: NoInput) -> Result<Value, ApiError> {
        self.server_info(caller)
    }

    fn search_assets(&self, caller: &Caller, input: SearchArgs) -> Result<Value, ApiError> {
        self.search(caller, &input, false)
    }

    fn semantic_search(&self, caller: &Caller, input: SearchArgs) -> Result<Value, ApiError> {
        self.search(caller, &input, true)
    }

    fn list_libraries(&self, _: &Caller, input: ListLibrariesArgs) -> Result<Value, ApiError> {
        self.libraries(&input)
    }

    fn list_assets(&self, caller: &Caller, input: ListAssetsArgs) -> Result<Value, ApiError> {
        self.walk(caller, &input)
    }

    fn get_assets(&self, caller: &Caller, input: GetAssetsArgs) -> Result<Value, ApiError> {
        self.read_assets(caller, &input)
    }

    fn get_asset(&self, caller: &Caller, input: AssetArgs) -> Result<Value, ApiError> {
        self.asset_detail(caller, input.id)?.ok_or_else(|| {
            refusal(
                codes::NOT_FOUND,
                "No such asset.",
                "The catalog may have moved on since the id was issued.",
            )
        })
    }

    fn get_asset_preview(
        &self,
        caller: &Caller,
        input: PreviewArgs,
    ) -> Result<FileAnswer, ApiError> {
        let id = input.id;
        let answer = self.preview_with(caller, input)?;
        self.agent_bytes_for(caller, id)?;
        Ok(answer)
    }

    fn get_asset_evidence(
        &self,
        caller: &Caller,
        input: EvidenceArgs,
    ) -> Result<AssetEvidence, ApiError> {
        self.evidence(caller, input)
    }

    fn get_vocabulary(&self, _: &Caller, input: VocabularyArgs) -> Result<Vocabulary, ApiError> {
        self.vocabulary(input)
    }

    fn review_tags(&self, caller: &Caller, input: TagReviewRequest) -> Result<Value, ApiError> {
        self.request_tag_review(caller, input).map(|k| k.to_json())
    }

    fn propose_vocabulary_changes(
        &self,
        caller: &Caller,
        input: VocabularyProposalRequest,
    ) -> Result<Value, ApiError> {
        self.request_vocabulary_proposal(caller, input)
            .map(|k| k.to_json())
    }

    fn find_similar(&self, caller: &Caller, input: SimilarArgs) -> Result<Value, ApiError> {
        self.similar(caller, input.id, input.limit.unwrap_or(20).clamp(1, 200))
    }

    fn suggest_tags(&self, _: &Caller, input: AssetArgs) -> Result<Value, ApiError> {
        self.suggested_tags(input.id)
    }

    fn list_tags(&self, _: &Caller, input: TagsArgs) -> Result<TagList, ApiError> {
        self.tag_list(
            input.prefix.as_deref().unwrap_or(""),
            input.limit.unwrap_or(500),
        )
    }

    fn add_tag(&self, caller: &Caller, input: AddTagArgs) -> Result<Value, ApiError> {
        self.legacy_add_tag(caller, input)
    }

    fn write_tags(&self, caller: &Caller, input: TagBatchRequest) -> Result<Value, ApiError> {
        self.request_tag_batch(caller, input).map(|k| k.to_json())
    }

    fn list_collections(&self, _: &Caller, _: NoInput) -> Result<CollectionList, ApiError> {
        self.collections()
    }

    fn apply_mapping(
        &self,
        caller: &Caller,
        input: MappingArgs,
    ) -> Result<MappingApplied, ApiError> {
        self.apply_mapping_counted(caller, input.taxonomy_id)
    }

    fn identify_asset(&self, caller: &Caller, input: IdentifyArgs) -> Result<JobStatus, ApiError> {
        self.identify(caller, input.asset_ids)
    }

    fn list_packages(&self, _: &Caller, _: NoInput) -> Result<Value, ApiError> {
        self.packages()
    }

    fn unpack_package(&self, caller: &Caller, input: UnpackArgs) -> Result<JobStatus, ApiError> {
        self.unpack(caller, input.package_id)
    }

    fn export_asset(&self, caller: &Caller, input: ExportArgs) -> Result<ExportJob, ApiError> {
        let job = self.request_export(caller, input)?;
        typed(job.to_wire())
    }

    fn register_project(
        &self,
        caller: &Caller,
        input: RegisterProjectArgs,
    ) -> Result<ProjectRegistered, ApiError> {
        let (project_id, is_active) = self.register(caller, &input)?;
        Ok(ProjectRegistered {
            project_id,
            is_active,
        })
    }

    fn list_projects(&self, _: &Caller, _: NoInput) -> Result<ProjectList, ApiError> {
        self.projects()
    }

    fn import_to_project(
        &self,
        caller: &Caller,
        input: ImportRequest,
    ) -> Result<ImportAnswer, ApiError> {
        typed(self.import(caller, input)?.to_json())
    }

    fn stage_asset(&self, caller: &Caller, input: StageArgs) -> Result<WriteAnswer, ApiError> {
        let r = self.write_as(
            caller,
            Op::StageAssets {
                asset_ids: vec![input.asset_id],
            },
            ("stage_failed", "Staging refused."),
        )?;
        Ok(self.answer(r))
    }

    fn list_staged(&self, caller: &Caller, _: NoInput) -> Result<Value, ApiError> {
        self.staged(caller)
    }

    fn import_staged(
        &self,
        caller: &Caller,
        input: ImportStagedArgs,
    ) -> Result<ImportAnswer, ApiError> {
        typed(self.import_the_tray(caller, input.existing)?.to_json())
    }

    fn get_job_status(&self, _: &Caller, input: JobArgs) -> Result<JobStatus, ApiError> {
        self.job_status(&input.job_id)
    }

    fn cancel_job(&self, _: &Caller, input: JobArgs) -> Result<JobStatus, ApiError> {
        self.cancel(&input.job_id)
    }

    fn import_queue(&self, _: &Caller, input: ImportQueueArgs) -> Result<Value, ApiError> {
        let requests = self.poll_import_queue(input.project_id)?;
        Ok(Value::Array(
            requests
                .iter()
                .map(|r| {
                    json!({
                        "request_id": r.request_id,
                        "job_id": r.job_id,
                        "dest_subfolder": r.dest_subfolder,
                        "assets": r.assets.iter().map(discovery::summary_json).collect::<Vec<_>>(),
                        // The only files already in the project this request may write over.
                        "replace": r.replace.iter().map(|(asset_id, dest_path)| {
                            json!({ "asset_id": asset_id, "dest_path": dest_path })
                        }).collect::<Vec<_>>(),
                    })
                })
                .collect(),
        ))
    }

    fn import_queue_ack(&self, _: &Caller, input: AckRequest) -> Result<Value, ApiError> {
        self.ack_import(&input.request_id, input.imported)?;
        Ok(json!({}))
    }

    fn get_status(&self, caller: &Caller, _: NoInput) -> Result<StatusReport, ApiError> {
        self.typed_status(caller)
    }

    fn dismiss_config_recovered(
        &self,
        caller: &Caller,
        _: NoInput,
    ) -> Result<StatusReport, ApiError> {
        self.dismiss_config_recovered();
        self.typed_status(caller)
    }

    fn restore_catalog_backup(
        &self,
        caller: &Caller,
        input: RestoreBackupArgs,
    ) -> Result<StatusReport, ApiError> {
        self.writer()
            .run(Op::RestoreCatalogBackup { file: input.file })
            .map_err(|e| write_err(e, ("restore_failed", "The backup was not restored.")))?;
        // The writer opens the restored catalog next — and migrates it, when the backup is from
        // an older schema. Answer once that has settled, or with where it is; the change feed
        // carries the rest.
        self.wait_settled(RESTORE_SETTLE);
        self.typed_status(caller)
    }

    // Each byte route asks the consent again once its file is ready (ADR-0032): a render or an
    // archive pull can take seconds, and a revocation meanwhile is answered before any byte goes.

    fn asset_file(&self, caller: &Caller, input: AssetArgs) -> Result<FileAnswer, ApiError> {
        let path = self.resolve_file(caller, input.id)?;
        self.agent_bytes_for(caller, input.id)?;
        Ok(FileAnswer {
            content_type: crate::media::mime_for(&path).into(),
            path,
        })
    }

    fn asset_thumb(&self, caller: &Caller, input: AssetArgs) -> Result<FileAnswer, ApiError> {
        let answer = self.thumb_answer(caller, input.id)?;
        self.agent_bytes_for(caller, input.id)?;
        Ok(answer)
    }

    fn asset_mesh(&self, caller: &Caller, input: AssetArgs) -> Result<FileAnswer, ApiError> {
        let answer = self.mesh_answer(caller, input.id)?;
        self.agent_bytes_for(caller, input.id)?;
        Ok(answer)
    }

    fn asset_slot_texture(&self, caller: &Caller, input: SlotArgs) -> Result<FileAnswer, ApiError> {
        let answer = self.slot_texture_answer(caller, input.id, input.slot)?;
        self.agent_bytes_for(caller, input.id)?;
        Ok(answer)
    }

    // The Library's operations (v2 plan Task 3.6, `library.rs`): `Ui` audience — the router
    // refuses a bearer caller before any of these runs.

    fn query_assets(&self, _: &Caller, input: QueryAssetsArgs) -> Result<AssetPage, ApiError> {
        self.library_query(input)
    }

    fn library_folders(
        &self,
        _: &Caller,
        input: LibraryFoldersArgs,
    ) -> Result<LibraryFolders, ApiError> {
        self.folder_level(input)
    }

    fn library_counts(&self, _: &Caller, _: NoInput) -> Result<LibraryCounts, ApiError> {
        self.counts()
    }

    fn asset_detail(&self, _: &Caller, input: AssetArgs) -> Result<AssetDetail, ApiError> {
        self.ui_detail(input.id)
    }

    fn asset_material_maps(&self, _: &Caller, input: AssetArgs) -> Result<MaterialMaps, ApiError> {
        self.material_maps_answer(input.id)
    }

    fn similar_assets(
        &self,
        _: &Caller,
        input: SimilarAssetsArgs,
    ) -> Result<SimilarAssets, ApiError> {
        self.similar_page(input.id, input.limit.unwrap_or(50).clamp(1, 200))
    }

    fn staging_tray(&self, _: &Caller, _: NoInput) -> Result<StagingTray, ApiError> {
        self.tray()
    }

    fn asset_waveform(&self, _: &Caller, input: WaveformArgs) -> Result<Waveform, ApiError> {
        self.waveform(input)
    }

    fn recent_ops(&self, _: &Caller, input: HistoryArgs) -> Result<History, ApiError> {
        self.history(input.limit)
    }

    fn get_settings(&self, _: &Caller, _: NoInput) -> Result<Settings, ApiError> {
        Ok(self.config_store().settings())
    }

    fn list_traits(&self, _: &Caller, _: NoInput) -> Result<Traits, ApiError> {
        self.traits()
    }

    fn set_favorite(&self, _: &Caller, input: SetFavoriteArgs) -> Result<WriteAnswer, ApiError> {
        self.favorite(input)
    }

    fn trash_assets(&self, _: &Caller, input: AssetIdsArgs) -> Result<WriteAnswer, ApiError> {
        self.trash(input.asset_ids, true)
    }

    fn restore_assets(&self, _: &Caller, input: AssetIdsArgs) -> Result<WriteAnswer, ApiError> {
        self.trash(input.asset_ids, false)
    }

    fn delete_asset_files(
        &self,
        _: &Caller,
        input: DeleteFilesArgs,
    ) -> Result<DeleteAnswer, ApiError> {
        self.delete_files(input)
    }

    fn tag_assets(&self, _: &Caller, input: TagAssetsArgs) -> Result<WriteAnswer, ApiError> {
        self.tag(input, true)
    }

    fn untag_assets(&self, _: &Caller, input: TagAssetsArgs) -> Result<WriteAnswer, ApiError> {
        self.tag(input, false)
    }

    fn collection_add(
        &self,
        _: &Caller,
        input: CollectionAssetsArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.membership(input, true)
    }

    fn collection_remove(
        &self,
        _: &Caller,
        input: CollectionAssetsArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.membership(input, false)
    }

    fn ignore_link(&self, _: &Caller, input: LinkArgs) -> Result<WriteAnswer, ApiError> {
        self.link(input.link_id, true)
    }

    fn restore_link(&self, _: &Caller, input: LinkArgs) -> Result<WriteAnswer, ApiError> {
        self.link(input.link_id, false)
    }

    fn undo(&self, _: &Caller, input: OpArgs) -> Result<WriteAnswer, ApiError> {
        self.replay(input.op_id, true)
    }

    fn redo(&self, _: &Caller, input: OpArgs) -> Result<WriteAnswer, ApiError> {
        self.replay(input.op_id, false)
    }

    fn update_settings(&self, _: &Caller, input: Settings) -> Result<Settings, ApiError> {
        self.save_settings(input)
    }

    fn update_project(&self, _: &Caller, input: UpdateProjectArgs) -> Result<ProjectRef, ApiError> {
        self.project_prefs(input)
    }

    fn reveal_asset(&self, _: &Caller, input: AssetArgs) -> Result<Done, ApiError> {
        self.show(input.id, true)
    }

    fn open_asset(&self, _: &Caller, input: AssetArgs) -> Result<Done, ApiError> {
        self.show(input.id, false)
    }

    fn pick_folder(&self, _: &Caller, input: PickFolderArgs) -> Result<PickedFolder, ApiError> {
        self.folder_dialog(input.title)
    }

    fn project_candidates(&self, _: &Caller, _: NoInput) -> Result<ProjectCandidates, ApiError> {
        self.find_project_folders()
    }

    fn inspect_project_folder(
        &self,
        _: &Caller,
        input: ProjectFolderArgs,
    ) -> Result<ProjectFolder, ApiError> {
        self.read_project_folder(input)
    }

    // The frame's operations (v2 P7 API plan slice 1, `frame.rs`).

    fn list_jobs(&self, _: &Caller, _: NoInput) -> Result<Jobs, ApiError> {
        Ok(self.jobs_tray())
    }

    fn set_active_project(&self, _: &Caller, input: ProjectArgs) -> Result<WriteAnswer, ApiError> {
        self.activate_project(input.project_id)
    }

    fn stage_assets(&self, _: &Caller, input: AssetIdsArgs) -> Result<WriteAnswer, ApiError> {
        self.stage(input.asset_ids)
    }

    fn unstage_assets(&self, _: &Caller, input: AssetIdsArgs) -> Result<WriteAnswer, ApiError> {
        self.unstage(input.asset_ids)
    }

    fn clear_stage(&self, _: &Caller, _: NoInput) -> Result<WriteAnswer, ApiError> {
        self.clear_tray()
    }

    fn get_ui_prefs(&self, _: &Caller, _: NoInput) -> Result<UiPrefs, ApiError> {
        Ok(self.ui_prefs())
    }

    fn update_ui_prefs(&self, _: &Caller, input: UiPrefsPatch) -> Result<UiPrefs, ApiError> {
        self.save_ui_prefs(input)
    }

    fn open_external(&self, _: &Caller, input: OpenUrlArgs) -> Result<Done, ApiError> {
        self.open_link(&input.url)
    }

    // Settings' ABOUT card (`system.rs`).

    fn app_info(&self, _: &Caller, _: NoInput) -> Result<AppInfo, ApiError> {
        Ok(Engine::app_info(self))
    }

    fn open_app_place(&self, _: &Caller, input: AppPlaceArgs) -> Result<Done, ApiError> {
        Engine::open_app_place(self, input.place)
    }

    // Collections (slice 2, `collections.rs`).

    fn create_collection(
        &self,
        _: &Caller,
        input: CreateCollectionArgs,
    ) -> Result<CollectionCreated, ApiError> {
        self.create_collection(&input.name)
    }

    fn rename_collection(
        &self,
        _: &Caller,
        input: RenameCollectionArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.rename_collection(input)
    }

    fn delete_collection(
        &self,
        _: &Caller,
        input: CollectionArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.delete_collection(input.collection_id)
    }

    // Identify (slice 3, `identify.rs`).

    fn identify_backlog(
        &self,
        _: &Caller,
        input: IdentifyBacklogArgs,
    ) -> Result<JobStatus, ApiError> {
        self.identify_backlog(input)
    }

    fn identify_progress(&self, _: &Caller, _: NoInput) -> Result<IdentifyProgress, ApiError> {
        self.identify_progress()
    }

    fn pause_identify(&self, _: &Caller, _: NoInput) -> Result<IdentifyProgress, ApiError> {
        self.pause_identify()
    }

    fn resume_identify(&self, _: &Caller, _: NoInput) -> Result<IdentifyProgress, ApiError> {
        self.resume_identify()
    }

    fn set_confirmed(&self, _: &Caller, input: SetConfirmedArgs) -> Result<WriteAnswer, ApiError> {
        self.confirm(input)
    }

    fn set_appraise_focus(&self, _: &Caller, input: AppraiseFocusArgs) -> Result<Done, ApiError> {
        self.appraise_focus(input)
    }

    fn cloud_run_estimate(&self, _: &Caller, _: NoInput) -> Result<CloudEstimate, ApiError> {
        self.cloud_estimate()
    }

    fn stage_failures(
        &self,
        _: &Caller,
        input: StageFailuresArgs,
    ) -> Result<StageFailureList, ApiError> {
        self.stage_failures(input)
    }

    fn retry_failed_stages(
        &self,
        _: &Caller,
        input: RetryStagesArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.retry_failed_stages(input)
    }

    // Duplicates and Stats (slice 4, `stats.rs`).

    fn duplicate_groups(
        &self,
        _: &Caller,
        input: DuplicatesArgs,
    ) -> Result<DuplicateGroups, ApiError> {
        self.duplicate_groups(input)
    }

    fn dismiss_duplicate_group(
        &self,
        _: &Caller,
        input: DuplicateGroupArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.keep_duplicate_group(input, true)
    }

    fn restore_duplicate_group(
        &self,
        _: &Caller,
        input: DuplicateGroupArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.keep_duplicate_group(input, false)
    }

    fn library_stats(&self, _: &Caller, _: NoInput) -> Result<LibraryStats, ApiError> {
        self.library_stats()
    }

    fn tag_graph(&self, _: &Caller, _: NoInput) -> Result<TagGraph, ApiError> {
        self.tag_graph()
    }

    // Sources, the Unity cache and packages (slice 5, `sources.rs`, `packages.rs`).

    fn list_sources(&self, _: &Caller, _: NoInput) -> Result<SourceList, ApiError> {
        self.sources()
    }

    fn add_source(&self, _: &Caller, input: AddSourceArgs) -> Result<JobStatus, ApiError> {
        self.add_source(&input.path)
    }

    fn rescan_source(&self, _: &Caller, input: SourceArgs) -> Result<JobStatus, ApiError> {
        self.rescan_source(input.source_id)
    }

    fn refresh_source_health(&self, _: &Caller, _: NoInput) -> Result<WriteAnswer, ApiError> {
        self.refresh_sources()
    }

    fn set_source_watch(
        &self,
        _: &Caller,
        input: SourceWatchArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.watch_source(input.source_id, input.watch)
    }

    fn list_source_excludes(
        &self,
        _: &Caller,
        input: SourceArgs,
    ) -> Result<SourceExcludes, ApiError> {
        self.source_excludes(input.source_id)
    }

    fn add_source_exclude(
        &self,
        _: &Caller,
        input: SourceExcludeArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.edit_source_exclude(input, true)
    }

    fn remove_source_exclude(
        &self,
        _: &Caller,
        input: SourceExcludeArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.edit_source_exclude(input, false)
    }

    fn unity_cache_candidates(&self, _: &Caller, _: NoInput) -> Result<CacheCandidates, ApiError> {
        self.unity_cache_candidates()
    }

    fn sync_unity_cache(&self, _: &Caller, _: NoInput) -> Result<JobStatus, ApiError> {
        self.sync_unity_cache()
    }

    fn package_overview(&self, _: &Caller, _: NoInput) -> Result<PackageOverview, ApiError> {
        self.package_overview()
    }

    fn package_tree(&self, _: &Caller, input: PackageArgs) -> Result<PackageTree, ApiError> {
        self.package_tree(input.package_id)
    }

    fn package_details(&self, _: &Caller, input: PackageArgs) -> Result<PackageDetails, ApiError> {
        self.package_details(input.package_id)
    }

    fn sync_package(&self, _: &Caller, input: PackageArgs) -> Result<JobStatus, ApiError> {
        self.sync_package(input.package_id)
    }

    fn package_entries(&self, _: &Caller, input: PackEntriesArgs) -> Result<PackEntries, ApiError> {
        self.package_entries(input)
    }

    fn package_entry_preview(
        &self,
        _: &Caller,
        input: PackEntryArgs,
    ) -> Result<FileAnswer, ApiError> {
        self.package_entry_preview(input)
    }

    fn package_entry_mesh(&self, _: &Caller, input: PackEntryArgs) -> Result<FileAnswer, ApiError> {
        self.package_entry_mesh(input)
    }

    fn package_entry_waveform(
        &self,
        _: &Caller,
        input: PackEntryWaveformArgs,
    ) -> Result<Waveform, ApiError> {
        self.package_entry_waveform(input)
    }

    fn package_entry_audio(
        &self,
        _: &Caller,
        input: PackEntryArgs,
    ) -> Result<FileAnswer, ApiError> {
        self.package_entry_audio(input)
    }

    fn package_entry_hierarchy(
        &self,
        _: &Caller,
        input: PackEntryArgs,
    ) -> Result<PackEntryHierarchy, ApiError> {
        self.package_entry_hierarchy(input)
    }

    fn package_entry_text(
        &self,
        _: &Caller,
        input: PackEntryArgs,
    ) -> Result<PackEntryText, ApiError> {
        self.package_entry_text(input)
    }

    fn package_entry_dependencies(
        &self,
        _: &Caller,
        input: PackEntryArgs,
    ) -> Result<PackEntryDependencies, ApiError> {
        self.package_entry_dependencies(input)
    }

    fn import_package_entries(
        &self,
        caller: &Caller,
        input: ImportEntriesArgs,
    ) -> Result<JobStatus, ApiError> {
        self.import_entries(caller, input)
    }

    fn extract_package_entries(
        &self,
        caller: &Caller,
        input: ExtractEntriesArgs,
    ) -> Result<JobStatus, ApiError> {
        self.extract_entries(caller, input)
    }

    fn set_package_pinned(
        &self,
        _: &Caller,
        input: PackagePinnedArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.pin_package(input.package_id, input.pinned)
    }

    fn set_package_keep_cached(
        &self,
        _: &Caller,
        input: PackageKeepArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.keep_package(input.package_id, input.keep)
    }

    fn discover_packages(&self, _: &Caller, input: DiscoverArgs) -> Result<JobStatus, ApiError> {
        self.discover_packages(&input.path)
    }

    fn discovered_packages(
        &self,
        _: &Caller,
        input: DiscoverArgs,
    ) -> Result<DiscoveredPackages, ApiError> {
        self.discovered_packages(&input.path)
    }

    fn import_packages(
        &self,
        _: &Caller,
        input: ImportPackagesArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.import_packages(input)
    }

    fn pick_file(&self, _: &Caller, input: PickFileArgs) -> Result<PickedFile, ApiError> {
        self.file_dialog(input)
    }

    fn dropped_paths(&self, _: &Caller, _: NoInput) -> Result<DropState, ApiError> {
        self.drop_state()
    }

    fn answer_drop(&self, _: &Caller, input: AnswerDropArgs) -> Result<DropAnswer, ApiError> {
        self.answer_dropped(input)
    }

    // Traits and Mapping (slice 6a, `mapping.rs`).

    fn upsert_trait(&self, _: &Caller, input: UpsertTraitArgs) -> Result<WriteAnswer, ApiError> {
        self.upsert_trait(input)
    }

    fn demote_trait(&self, _: &Caller, input: TraitArgs) -> Result<WriteAnswer, ApiError> {
        self.demote_trait(input.trait_id)
    }

    fn update_trait(&self, _: &Caller, input: UpdateTraitArgs) -> Result<WriteAnswer, ApiError> {
        self.update_trait(input)
    }

    fn list_taxonomies(&self, _: &Caller, _: NoInput) -> Result<TaxonomyList, ApiError> {
        self.taxonomies()
    }

    fn get_taxonomy(&self, _: &Caller, input: TaxonomyArgs) -> Result<TaxonomyDetail, ApiError> {
        self.taxonomy_detail(input.taxonomy_id)
    }

    fn create_taxonomy(
        &self,
        _: &Caller,
        input: CreateTaxonomyArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.create_taxonomy(input)
    }

    fn set_active_taxonomy(
        &self,
        _: &Caller,
        input: TaxonomyArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.activate_taxonomy(input.taxonomy_id)
    }

    fn delete_taxonomy(&self, _: &Caller, input: TaxonomyArgs) -> Result<WriteAnswer, ApiError> {
        self.delete_taxonomy(input.taxonomy_id)
    }

    fn add_category(&self, _: &Caller, input: AddCategoryArgs) -> Result<WriteAnswer, ApiError> {
        self.add_category(input)
    }

    fn rename_category(
        &self,
        _: &Caller,
        input: RenameCategoryArgs,
    ) -> Result<WriteAnswer, ApiError> {
        self.rename_category(input)
    }

    fn delete_category(&self, _: &Caller, input: CategoryArgs) -> Result<WriteAnswer, ApiError> {
        self.delete_category(input.category_id)
    }

    fn add_rule(&self, _: &Caller, input: AddRuleArgs) -> Result<WriteAnswer, ApiError> {
        self.add_rule(input)
    }

    fn delete_rule(&self, _: &Caller, input: RuleArgs) -> Result<WriteAnswer, ApiError> {
        self.delete_rule(input.rule_id)
    }

    // Settings' own operations (slice 6b, `system.rs`).

    fn models_status(&self, _: &Caller, _: NoInput) -> Result<ModelsStatus, ApiError> {
        Ok(self.models_status())
    }

    fn download_model(&self, _: &Caller, input: DownloadModelArgs) -> Result<JobStatus, ApiError> {
        self.download_model(&input.model)
    }

    fn remove_models(&self, _: &Caller, _: NoInput) -> Result<Done, ApiError> {
        self.remove_models()
    }

    fn storage_usage(&self, _: &Caller, _: NoInput) -> Result<StorageUsage, ApiError> {
        self.storage_usage()
    }

    fn reclaim_workspace(&self, _: &Caller, _: NoInput) -> Result<Reclaimed, ApiError> {
        self.reclaim()
    }

    fn clear_preview_cache(&self, _: &Caller, _: NoInput) -> Result<CacheCleared, ApiError> {
        self.clear_previews()
    }

    fn api_presets(&self, _: &Caller, _: NoInput) -> Result<ApiPresets, ApiError> {
        Ok(self.api_presets())
    }

    fn test_tagger(&self, _: &Caller, _: NoInput) -> Result<TaggerTest, ApiError> {
        Ok(self.test_tagger())
    }

    // Approvals, the bridge, relink, history (slice 6c, `bridge.rs`).

    fn approve_job(&self, _: &Caller, input: JobArgs) -> Result<JobStatus, ApiError> {
        self.decide(&input.job_id, true)
    }

    fn deny_job(&self, _: &Caller, input: JobArgs) -> Result<JobStatus, ApiError> {
        self.decide(&input.job_id, false)
    }

    // What a waiting request would do — reads only (R9, `approval.rs`).
    fn approval_preview(&self, _: &Caller, input: JobArgs) -> Result<ApprovalPreview, ApiError> {
        self.approval_preview(&input.job_id)
    }

    fn bridge_status(&self, _: &Caller, _: NoInput) -> Result<BridgeStatus, ApiError> {
        Ok(self.bridge_status())
    }

    fn mcp_server_status(&self, _: &Caller, _: NoInput) -> Result<McpServerStatus, ApiError> {
        Ok(self.mcp_server().status())
    }

    // `Ui` audience: the adapter refuses an agent before it gets here. Checked again, because a
    // token in an agent's hands is a second door it could open for itself.
    fn reveal_mcp_token(&self, caller: &Caller, _: NoInput) -> Result<McpToken, ApiError> {
        person_only(caller)?;
        Ok(McpToken {
            token: self.mcp_server().token(),
        })
    }

    fn regenerate_mcp_token(
        &self,
        caller: &Caller,
        _: NoInput,
    ) -> Result<McpServerStatus, ApiError> {
        person_only(caller)?;
        Ok(self.mcp_server().regenerate())
    }

    // `Ui` audience, and checked again, as for the server's own token (ADR-0044).
    fn reveal_destination_token(
        &self,
        caller: &Caller,
        input: DestinationArgs,
    ) -> Result<McpToken, ApiError> {
        person_only(caller)?;
        Ok(McpToken {
            token: self.mcp_server().destination_token(&input.destination_id)?,
        })
    }

    fn regenerate_destination_token(
        &self,
        caller: &Caller,
        input: DestinationArgs,
    ) -> Result<McpServerStatus, ApiError> {
        person_only(caller)?;
        self.mcp_server()
            .regenerate_destination(&input.destination_id)
    }

    fn revoke_destination_token(
        &self,
        caller: &Caller,
        input: DestinationArgs,
    ) -> Result<McpServerStatus, ApiError> {
        person_only(caller)?;
        self.mcp_server().revoke_destination(&input.destination_id)
    }

    fn list_agent_tools(&self, _: &Caller, _: NoInput) -> Result<AgentTools, ApiError> {
        Ok(self.agent_tools())
    }

    // `Ui` audience, and checked again: an agent that could switch tools on would decide its
    // own permissions.
    fn set_agent_tool(
        &self,
        caller: &Caller,
        input: SetAgentToolArgs,
    ) -> Result<AgentTools, ApiError> {
        person_only(caller)?;
        self.switch_agent_tool(input)
    }

    fn relink_preview(&self, _: &Caller, input: RelinkArgs) -> Result<MatchCount, ApiError> {
        self.relink_preview(input)
    }

    fn relink_source(&self, _: &Caller, input: RelinkArgs) -> Result<WriteAnswer, ApiError> {
        self.relink_source(input)
    }

    fn missing_files(&self, _: &Caller, input: MissingFilesArgs) -> Result<MissingFiles, ApiError> {
        self.missing_files(input)
    }

    fn relink_asset_preview(
        &self,
        _: &Caller,
        input: AssetRelinkArgs,
    ) -> Result<AssetRelinkVerdict, ApiError> {
        self.relink_asset_preview(input)
    }

    fn relink_asset(&self, _: &Caller, input: AssetRelinkArgs) -> Result<WriteAnswer, ApiError> {
        self.relink_asset(input)
    }

    fn relink_folder_preview(
        &self,
        _: &Caller,
        input: FolderRelinkArgs,
    ) -> Result<FolderRelinkVerdict, ApiError> {
        self.relink_folder_preview(input)
    }

    fn relink_folder(&self, _: &Caller, input: FolderRelinkArgs) -> Result<WriteAnswer, ApiError> {
        self.relink_folder(input)
    }

    fn retarget_preview(&self, _: &Caller, input: RetargetArgs) -> Result<MatchCount, ApiError> {
        self.retarget_preview(input)
    }

    fn retarget_package(&self, _: &Caller, input: RetargetArgs) -> Result<WriteAnswer, ApiError> {
        self.retarget_package(input)
    }

    fn recent_imports(
        &self,
        _: &Caller,
        input: ImportBatchesArgs,
    ) -> Result<ImportBatches, ApiError> {
        self.import_runs(input.limit, input.project_id)
    }

    fn undo_import(&self, _: &Caller, input: BatchArgs) -> Result<UndoneBatch, ApiError> {
        self.undo_batch(input.batch_id, true)
    }

    fn recent_exports(&self, _: &Caller, input: BatchesArgs) -> Result<ExportBatches, ApiError> {
        self.recent_exports(input.limit)
    }

    fn undo_export(&self, _: &Caller, input: BatchArgs) -> Result<UndoneBatch, ApiError> {
        self.undo_batch(input.batch_id, false)
    }
}
