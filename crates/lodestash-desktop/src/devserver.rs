//! The dev frontend server, started by the app that needs it (debug builds only; v2 spec §8).
//!
//! A debug window loads the UI from Vite (`web/`, hot reload) instead of the built `web/dist`.
//! Vite proxies `/v1` and `/session` to the engine, so the page and the API are one origin to the
//! browser — the dev server's — and the session cookie is that origin's.
//!
//! **The engine's origin rule is not relaxed for this.** The server still answers only requests
//! whose `Origin` is its own (ENGINE-API §1). The proxy (`scripts/dev-proxy.mjs`, wired in
//! `web/vite.config.ts`) applies the same rule one hop out — the `Origin` must be the dev server's
//! own, as the request addressed it — and only then presents the request as the engine's origin;
//! any other `Origin` is forwarded as it came, and the engine refuses it.
//!
//! **Only a server this process started is used.** The proxy's target is fixed when Vite starts
//! (`LODESTASH_ENGINE`), and the window hands the dev server a one-time sign-in code — so a server
//! that was already on the port is not trusted with either: it may proxy to another engine, or not
//! be Vite at all. Then, and whenever Vite cannot be started, the window falls back to the UI the
//! engine serves itself (`web/dist`), and the log says why.

use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Where `web/vite.config.ts` listens (`server.port`, `strictPort`). Kept in step by
/// `the_port_is_the_one_vite_listens_on` below rather than by memory.
///
/// The host is resolved rather than hard-coded to `127.0.0.1`: Vite binds `localhost`, which on
/// Windows is `::1` first and **only** — an IPv4 probe reports a server that is plainly running as
/// down.
const DEV_ADDR: &str = "localhost:5180";
/// The dev server's origin, as the window addresses it.
pub const DEV_ORIGIN: &str = "http://localhost:5180";
/// What tells `web/vite.config.ts` which engine to proxy to.
const ENGINE_ENV: &str = "LODESTASH_ENGINE";

/// The Vite this process started, if it started one.
static SPAWNED: Mutex<Option<Child>> = Mutex::new(None);

fn listening() -> bool {
    DEV_ADDR
        .to_socket_addrs()
        .map(|addrs| {
            addrs
                .into_iter()
                .any(|a| TcpStream::connect_timeout(&a, Duration::from_millis(250)).is_ok())
        })
        .unwrap_or(false)
}

/// Start the dev server proxying to `engine_origin`, and answer its origin once it is up.
/// `None` — the window uses the engine's own UI — when the UI was named explicitly
/// (`LODESTASH_WEB_DIST`), when something else already holds the port, or when Vite did not start.
pub fn start(engine_origin: &str) -> Option<&'static str> {
    if std::env::var_os(lodestash_api::static_ui::WEB_DIST_ENV).is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let web = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("web");
    if !web.join("package.json").is_file() {
        tracing::warn!(?web, "no web/ beside this build; using the built UI");
        return None;
    }
    if listening() {
        tracing::warn!(
            "a server is already on {DEV_ADDR} and this app did not start it, so it is not given \
             the sign-in code; using the built UI (web/dist). Stop that server for hot reload."
        );
        return None;
    }
    // Bun is a shim rather than a plain exe on most Windows installs, so go through `cmd.exe`.
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.args(["/c", "bun", "run", "dev"]);
        c
    } else {
        let mut c = Command::new("bun");
        c.args(["run", "dev"]);
        c
    };
    let child = match cmd.current_dir(&web).env(ENGINE_ENV, engine_origin).spawn() {
        Ok(child) => child,
        Err(e) => {
            tracing::error!(%e, ?web, "could not start the dev server; using the built UI");
            return None;
        }
    };
    *SPAWNED.lock().unwrap_or_else(|p| p.into_inner()) = Some(child);

    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        // `strictPort`: had another server taken the port meanwhile, ours has exited — and what
        // answers is not ours.
        if !still_running() {
            tracing::error!("the dev server exited before it listened; using the built UI");
            return None;
        }
        if listening() {
            tracing::info!("dev server up on {DEV_ADDR}, proxying to {engine_origin}");
            return Some(DEV_ORIGIN);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    tracing::error!("dev server did not answer on {DEV_ADDR} within 60s; using the built UI");
    shutdown();
    None
}

fn still_running() -> bool {
    SPAWNED
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_mut()
        .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
}

/// Stop the dev server this process started. Vite is a grandchild (`cmd.exe` → `bun` → `node`), so
/// only a tree kill reaches it; killing the shell alone leaves the port held.
pub fn shutdown() {
    let Some(mut child) = SPAWNED.lock().unwrap_or_else(|p| p.into_inner()).take() else {
        return;
    };
    if cfg!(windows) {
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::{DEV_ADDR, DEV_ORIGIN, ENGINE_ENV};

    /// The address here and `server.port` in `web/vite.config.ts` are the same fact written twice;
    /// a window pointed at a port nothing serves is the failure this module exists to prevent.
    #[test]
    fn the_port_is_the_one_vite_listens_on() {
        let conf = include_str!("../../../web/vite.config.ts");
        let port = DEV_ADDR.rsplit(':').next().unwrap();
        assert!(
            conf.contains(&format!("port: {port},")) && conf.contains("strictPort: true"),
            "web/vite.config.ts no longer listens strictly on {port}"
        );
        assert_eq!(DEV_ORIGIN, format!("http://{DEV_ADDR}"));
    }

    /// The proxy is told its target by the variable this module sets, and it is the proxy that
    /// carries the origin rule (`scripts/dev-proxy.mjs`).
    #[test]
    fn vite_reads_the_engine_from_the_variable_this_sets() {
        let conf = include_str!("../../../web/vite.config.ts");
        assert!(conf.contains(&format!("process.env.{ENGINE_ENV}")));
        assert!(conf.contains("dev-proxy.mjs"));
    }
}
