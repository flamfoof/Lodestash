//! Lodestash desktop shell (Tauri 2): a window onto the engine's loopback server (v2 spec §8,
//! ADR-0021).
//!
//! The shell starts the [`lodestash_engine::Engine`] and hands it to `lodestash-api`; the UI
//! (`web/`) is that server's client, in this window or in a browser. There is no Tauri command,
//! no custom scheme and no IPC capability here — an operation the UI needs is a `/v1` operation,
//! and one that needs the desktop is backed by [`system`] through the engine's `Desktop` seam.
//!
//! Three ways to run, one way to start ([`boot`]): the window ([`window`], the default), and
//! `--serve` / `--background` with no window ([`headless`]) — `--background` on the person's own
//! profile under a windowless event loop a normal launch can wake ([`background`]).

pub mod background;
pub mod boot;
#[cfg(debug_assertions)]
mod devserver;
pub mod headless;
pub mod landing;
mod system;
mod window;

/// What is logged unless `RUST_LOG` says otherwise: every Lodestash crate at `info`, everything
/// else at `warn`.
pub const DEFAULT_LOG_FILTER: &str = "warn,lodestash=info";

pub fn run() {
    // First, so everything after it — a panic included — is on record. A release build has no
    // console: the daily file under the profile's logs folder is where a crash leaves its reason
    // (release review M8, `lodestash-log`). `stderr` is kept for a terminal (`--serve`, a debug
    // run).
    let logs = lodestash_log::logs_dir(lodestash_api::platform_handshake_path().as_deref());
    boot::set_logging(lodestash_log::init(
        lodestash_log::Process::App,
        DEFAULT_LOG_FILTER,
        logs,
    ));

    // Point `ort` at the runtime the model manager downloaded, before anything tries to load an
    // embedder. `ort` is built with `load-dynamic` (TECH-STACK §5), so it dlopens
    // `onnxruntime.dll` from `ORT_DYLIB_PATH` and *panics* when it cannot — which the loaders
    // catch and report as "ONNX Runtime unavailable or incompatible". This is the only caller, in
    // every mode: without it there are no embeddings, no zero-shot tags, and nothing can become
    // Identified.
    //
    // Here rather than inside the loaders: setting an environment variable is only sound while
    // the process is still single-threaded, and this is before the writer, the server and
    // Tauri's own threads exist.
    lodestash_engine::models::apply_ort_dylib_env();

    // The MCP server is its own binary now (ADR-0022). A host still configured with
    // `lodestash-desktop --mcp` is told so, rather than opening a window it cannot see.
    if std::env::args().any(|a| a == "--mcp") {
        eprintln!(
            "lodestash-desktop --mcp was removed: register the lodestash-mcp binary with your MCP \
             host instead (crates/lodestash-mcp/README.md)"
        );
        std::process::exit(2);
    }

    // No window: the engine and its UI on a loopback port (v2 spec §2). `--background` as the
    // person's own app holds their single-instance lock under a windowless event loop, so a
    // normal launch can wake it into a window (ADR-0034); anywhere else it is plain headless.
    let mode = headless::Mode::from_args(std::env::args());
    match mode {
        headless::Mode::Window => window::run(),
        headless::Mode::Background
            if background::holds_the_instance(
                &boot::Profile::from_env(),
                |name| std::env::var_os(name),
                background::session_bus_reachable,
            ) =>
        {
            std::process::exit(background::run())
        }
        _ => std::process::exit(headless::run(mode)),
    }
}
