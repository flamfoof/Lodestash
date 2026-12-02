//! The loopback HTTP/JSON API (`/v1/`) — an adapter over the engine (v2 spec §6, ADR-0021).
//! Wire contract: `docs/ENGINE-API.md`.
//!
//! **Derived, not written.** Every route is an operation in `lodestash_protocol::OPERATIONS`; the
//! engine implements them (`impl Operations for Engine`), and [`router`] is generated from the
//! catalog — one handler for all of them ([`routes`]). What stays here is what an HTTP adapter
//! owns: who is calling (the bearer token today), the per-tool allow-list view, and turning an
//! answer or an `ApiError` into a response.

mod auth;
#[cfg(test)]
mod embed;
mod events;
pub mod handshake;
pub mod routes;
mod session;
pub mod static_ui;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use lodestash_engine::Engine;

pub use events::EventTiming;
pub use session::{CODE_LIFETIME, COOKIE};
pub use static_ui::UiSource;

pub use handshake::{remove_handshake, write_handshake};
/// The handshake's shape and its file's location: one statement for the app and the MCP server.
pub use lodestash_protocol::{handshake_file, platform_handshake_path, Handshake};
pub use routes::router;

/// Every agent-facing operation by MCP tool name: the catalog's `Agent` operations.
pub use lodestash_engine::config::agent_tool_names;

/// What the adapter keeps: the engine it serves and the credentials it checks — the bearer token,
/// the UI's sign-in codes and sessions, and the port its `Host` check expects. Everything the
/// operations remember between calls — the approval gate, the import queue, the limiter — is the
/// engine's.
pub struct ServerState {
    engine: Engine,
    /// The per-session bearer token (ENGINE-API §1) an agent caller presents.
    token: String,
    /// The UI's one-time codes and the sessions they became.
    sessions: session::Sessions,
    /// The port this state is served on — `Host` must name it. Unset, nothing is answered.
    port: OnceLock<u16>,
    /// The change feed's heartbeat and queue bound.
    event_timing: std::sync::Mutex<EventTiming>,
    /// Where the app's own UI is served from.
    ui: Mutex<UiSource>,
    /// Requests (and event streams) running now, and when the last one ended — what
    /// `--background` measures idleness by.
    in_flight: Arc<AtomicUsize>,
    last_activity: Arc<Mutex<Instant>>,
}

/// One request's share of [`ServerState::idle_for`]: activity until dropped.
pub(crate) struct Busy {
    in_flight: Arc<AtomicUsize>,
    last: Arc<Mutex<Instant>>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        *self.last.lock().unwrap_or_else(|p| p.into_inner()) = Instant::now();
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ServerState {
    pub fn new(engine: Engine) -> Self {
        Self {
            engine,
            token: new_token(),
            sessions: session::Sessions::default(),
            port: OnceLock::new(),
            event_timing: std::sync::Mutex::new(EventTiming::default()),
            ui: Mutex::new(UiSource::for_build()),
            in_flight: Arc::default(),
            last_activity: Arc::new(Mutex::new(Instant::now())),
        }
    }

    /// Serve the UI from `source` instead of this build's own (a test's fixture).
    pub fn set_ui(&self, source: UiSource) {
        *self.ui.lock().unwrap_or_else(|p| p.into_inner()) = source;
    }

    /// Is there a UI to serve — an `index.html` in this state's source? The window asks before it
    /// opens on it: without one every page is the `503` that says so, as JSON.
    pub fn has_ui(&self) -> bool {
        self.ui().has_index()
    }

    pub(crate) fn ui(&self) -> UiSource {
        self.ui.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Mark activity until the guard drops.
    pub(crate) fn busy(&self) -> Busy {
        self.in_flight.fetch_add(1, Ordering::SeqCst);
        Busy {
            in_flight: self.in_flight.clone(),
            last: self.last_activity.clone(),
        }
    }

    /// How long nothing has been asked of this server: `None` while a request or an event stream
    /// is open, else the time since the last one ended (or since the server started).
    pub fn idle_for(&self) -> Option<Duration> {
        if self.in_flight.load(Ordering::SeqCst) > 0 {
            return None;
        }
        Some(
            self.last_activity
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .elapsed(),
        )
    }

    pub(crate) fn event_timing(&self) -> EventTiming {
        *self.event_timing.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[doc(hidden)]
    /// Another heartbeat and queue bound for the change feed — how a test reaches them.
    pub fn set_event_timing(&self, timing: EventTiming) {
        *self.event_timing.lock().unwrap_or_else(|p| p.into_inner()) = timing;
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Is `presented` the bearer token? Constant-time in the token's length.
    pub fn token_matches(&self, presented: &str) -> bool {
        session::same(presented.as_bytes(), self.token.as_bytes())
    }

    /// The port this state answers on. [`serve`] binds it; a caller serving the router on a
    /// listener of its own (a test) says which. The first port bound stays.
    pub fn bind_port(&self, port: u16) {
        if self.port.set(port).is_ok() {
            // The engine answers `bridge_status`; only this adapter knows the port.
            self.engine().set_bridge_port(port);
        }
    }

    pub fn port(&self) -> Option<u16> {
        self.port.get().copied()
    }

    /// A one-time sign-in code for the UI (60 s, single use): `GET /session?code=<it>` answers
    /// the session cookie. Minted in-process only — no request can ask for one.
    pub fn mint_ui_code(&self) -> String {
        self.sessions.mint(session::CODE_LIFETIME)
    }

    #[doc(hidden)]
    /// [`Self::mint_ui_code`] with another lifetime — how a test reaches expiry.
    pub fn mint_ui_code_valid_for(&self, ttl: std::time::Duration) -> String {
        self.sessions.mint(ttl)
    }

    pub(crate) fn sessions(&self) -> &session::Sessions {
        &self.sessions
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The allow-list view (UI-SPEC §11.5): is the agent tool `name` switched on? Read from the
    /// engine's config on every request, so a Settings change applies to the next one.
    pub fn allows(&self, name: &str) -> bool {
        self.engine.agent_tool_enabled(name)
    }
}

/// Per-session bearer token (ENGINE-API §1). A v4 UUID: 122 bits from the OS RNG.
pub fn new_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Bind an ephemeral loopback port, write `engine.json`, and serve on a background thread.
/// Binding happens *here*, synchronously, so the returned handshake carries the real port.
///
/// ponytail: the server thread runs until the process exits — no shutdown handle. The app owns
/// the API's whole lifetime; add one if the API ever becomes toggleable at runtime.
pub fn serve(state: Arc<ServerState>) -> std::io::Result<Handshake> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    state.bind_port(port);
    let mut handshake = handshake::for_this_process(port, state.token());
    handshake.catalog_id = catalog_id(&state.engine);
    let path = write_handshake(&handshake)?;
    tracing::info!(port, path = %path.display(), "engine API listening");

    std::thread::Builder::new()
        .name("lodestash-api".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => return tracing::error!(%e, "engine API runtime"),
            };
            rt.block_on(async move {
                match tokio::net::TcpListener::from_std(listener) {
                    Ok(l) => {
                        if let Err(e) = axum::serve(l, router(state)).await {
                            tracing::error!(%e, "engine API stopped");
                        }
                    }
                    Err(e) => tracing::error!(%e, "engine API listener"),
                }
            });
        })?;
    Ok(handshake)
}

/// The catalog the engine has open, for the handshake (M31) — from `get_server_info`, the same
/// answer a client gets.
fn catalog_id(engine: &Engine) -> Option<String> {
    use lodestash_protocol::{dto::NoInput, Caller, Operations};
    let info = engine.get_server_info(&Caller::Agent, NoInput {}).ok()?;
    info["catalog_id"].as_str().map(str::to_string)
}
