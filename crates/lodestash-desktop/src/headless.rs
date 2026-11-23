//! `--serve` and `--background`: the engine and its UI, with no window (v2 spec §2, §8; plan
//! Task 3.5).
//!
//! - **`--serve`** starts the engine and the server, prints **one line** to stdout —
//!   `http://127.0.0.1:<port>/session?code=<code>`, the person's way in — and runs until Ctrl-C or
//!   until its stdin closes (the dev script, the web gate and a spawned test all end it that way).
//!   Nothing else is ever written to stdout; logs go to stderr.
//! - **`--background`** is `--serve` without the line: what `lodestash-mcp` launches when no app
//!   answers. It has no stdin to watch (the launch is detached), so it ends on Ctrl-C or after
//!   [`IDLE_EXIT`] with no request and no open event stream. On the person's own profile it runs
//!   in `background.rs` instead — the same start under a windowless event loop holding the
//!   single-instance lock, so a normal launch can wake it into a window (ADR-0034); this one is
//!   `--background` under a profile override, or on a Linux session with no display.
//!
//! The window is the third mode (`window.rs`); all three start the engine and the server the same
//! way (`boot.rs`).
//!
//! Both write `engine.json` (with `exe`, so the MCP launcher can find this binary again) — to
//! `LODESTASH_ENGINE_JSON` when set — and remove it on the way out. `LODESTASH_CATALOG`,
//! `LODESTASH_CONFIG_DIR`, `LODESTASH_CACHE_DIR` and `LODESTASH_WEB_DIST` point the engine and the
//! UI elsewhere (tests, the web gate). A catalog another instance holds is not served: that
//! instance owns its handshake, and this one exits instead of writing over it.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use lodestash_engine::EngineStatus;

use crate::{boot, landing};

/// How long `--background` stays up with nothing asked of it.
pub const IDLE_EXIT: Duration = Duration::from_secs(30 * 60);
/// How often `--background` looks at how idle it is.
pub(crate) const IDLE_POLL: Duration = Duration::from_secs(30);

/// How the process was asked to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The window (the default).
    Window,
    /// `--serve`: headless, the sign-in line on stdout, ends when stdin closes.
    Serve,
    /// `--background`: headless and silent, ends when idle.
    Background,
}

impl Mode {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        let mut mode = Mode::Window;
        for a in args {
            match a.as_str() {
                "--serve" => mode = Mode::Serve,
                "--background" if mode != Mode::Serve => mode = Mode::Background,
                _ => {}
            }
        }
        mode
    }
}

/// Run headless until told to stop; the process's exit code.
pub fn run(mode: Mode) -> i32 {
    let Some(engine) = boot::start_engine() else {
        eprintln!("lodestash: {}", boot::NO_LOCATION_MESSAGE);
        return 2;
    };
    let status = engine.wait_settled(Duration::from_secs(600));
    if let EngineStatus::Failed { code, message } = &status {
        if code == "catalog_locked" {
            eprintln!("lodestash: {message}");
            return 3;
        }
        // Anything else is served: the UI shows the failure and what to do (v2 spec §4.2).
        tracing::error!(%code, %message, "the engine failed to start; serving its status");
    }
    let (state, port) = match boot::serve(&engine, None) {
        Ok(served) => served,
        Err(e) => {
            eprintln!("lodestash: the engine API could not start: {e}");
            return 1;
        }
    };
    if mode == Mode::Serve {
        let line = landing::session_url(&landing::engine_origin(port), &state.mint_ui_code())
            .map(String::from)
            .unwrap_or_default();
        let mut out = std::io::stdout().lock();
        if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
            tracing::warn!("stdout is closed; the sign-in line was not printed");
        }
    }
    let why = wait(mode, &state);
    tracing::info!(why, "leaving");
    boot::leave();
    lodestash_api::remove_handshake();
    0
}

/// Block until the mode's end condition; what ended it.
fn wait(mode: Mode, state: &Arc<lodestash_api::ServerState>) -> &'static str {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            tracing::error!(%e, "no runtime to wait on; leaving");
            return "no runtime";
        }
    };
    rt.block_on(async {
        let stdin_closed = async {
            if mode != Mode::Serve {
                return std::future::pending::<()>().await;
            }
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            std::thread::spawn(move || {
                let mut sink = [0u8; 256];
                let mut stdin = std::io::stdin().lock();
                while matches!(std::io::Read::read(&mut stdin, &mut sink), Ok(n) if n > 0) {}
                let _ = tx.send(());
            });
            let _ = rx.await;
        };
        let idle = async {
            if mode != Mode::Background {
                return std::future::pending::<()>().await;
            }
            loop {
                tokio::time::sleep(IDLE_POLL).await;
                if state.idle_for().is_some_and(|d| d >= IDLE_EXIT) {
                    return;
                }
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => "interrupted",
            _ = stdin_closed => "stdin closed",
            _ = idle => "idle",
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flags_choose_the_mode() {
        let m = |args: &[&str]| Mode::from_args(args.iter().map(|s| s.to_string()));
        assert_eq!(m(&["app"]), Mode::Window);
        assert_eq!(m(&["app", "--serve"]), Mode::Serve);
        assert_eq!(m(&["app", "--background"]), Mode::Background);
        assert_eq!(m(&["app", "--background", "--serve"]), Mode::Serve);
        assert_eq!(m(&["app", "--serve", "--background"]), Mode::Serve);
    }
}
