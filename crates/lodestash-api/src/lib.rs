//! The loopback HTTP/JSON API (`/v1/`) — an adapter over the engine (v2 spec §6, ADR-0021).
//! Wire contract: `docs/ENGINE-API.md`.
//!
//! **Derived, not written.** Every route is an operation in `lodestash_protocol::OPERATIONS`; the
//! engine implements them (`impl Operations for Engine`), and [`router`] is generated from the
//! catalog — one handler for all of them ([`routes`]). What stays here is what an HTTP adapter
//! owns: who is calling (the bearer token today), the per-tool allow-list view, and turning an
//! answer or an `ApiError` into a response.

pub mod handshake;
pub mod routes;

use std::sync::Arc;

use lodestash_engine::Engine;

pub use handshake::{handshake_path, remove_handshake, write_handshake, Handshake};
pub use routes::router;

/// Every agent-facing operation by MCP tool name: the catalog's `Agent` operations.
pub use lodestash_engine::config::agent_tool_names;

/// What the adapter keeps: the engine it serves and the credentials it checks. Everything the
/// operations remember between calls — the approval gate, the import queue, the limiter — is the
/// engine's.
pub struct ServerState {
    engine: Engine,
    /// The per-session bearer token (ENGINE-API §1) an agent caller presents.
    token: String,
}

impl ServerState {
    pub fn new(engine: Engine) -> Self {
        Self {
            engine,
            token: new_token(),
        }
    }

    pub fn token(&self) -> &str {
        &self.token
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
    let mut handshake = Handshake::new(port, state.token());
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
