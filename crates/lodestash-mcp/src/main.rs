//! `lodestash-mcp` — Lodestash's MCP server: a thin client of the running app (ADR-0022, v2 spec
//! §7). It serves the protocol catalog's agent operations as MCP tools — over stdio, or with
//! `--http [port]` over Streamable HTTP on loopback (`http.rs`) — and answers each by asking the
//! app over `/v1`, starting the app when none is running. It never opens the catalog.
//!
//! Setup and host registration: `crates/lodestash-mcp/README.md`.

mod forward;
mod http;
mod launch;
mod tools;

use std::pin::Pin;
use std::process::ExitCode;
use std::task::{Context, Poll};
use std::time::Duration;

fn main() -> ExitCode {
    // stderr and the daily `lodestash-mcp.<date>.log` beside the app's (release review M8), with
    // the panic record — never stdout: it is the JSON-RPC channel, and one log line there is a
    // malformed message to the host. Under a `LODESTASH_*` override (a test, the app's own child
    // on a private profile) the file stays inside that profile or is not kept.
    lodestash_log::init(
        lodestash_log::Process::Mcp,
        "warn,lodestash_mcp=info",
        lodestash_log::logs_dir(lodestash_protocol::platform_handshake_path().as_deref()),
    );
    #[cfg(windows)]
    launch::keep_stdio_out_of_children();

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            tracing::error!(%e, "no async runtime");
            return ExitCode::FAILURE;
        }
    };
    let mode = match Mode::from_args(std::env::args_os().skip(1)) {
        Ok(mode) => mode,
        Err(e) => {
            tracing::error!("{e}");
            eprintln!(
                "usage: lodestash-mcp                (stdio)\n       \
                 lodestash-mcp --http [port]  (Streamable HTTP on 127.0.0.1, default port {}; \
                 token from {})",
                http::DEFAULT_PORT,
                http::TOKEN_ENV
            );
            return ExitCode::from(2);
        }
    };
    let served = match mode {
        Mode::Stdio => {
            // A host configured with its agent destination's own token (ADR-0044) sends it with
            // every request; one that is not a usable token is refused here, before anything runs.
            let destination = match forward::destination_from_env() {
                Ok(destination) => destination,
                Err(e) => {
                    tracing::error!("{e}");
                    runtime.shutdown_background();
                    return ExitCode::from(2);
                }
            };
            runtime.block_on(serve(destination))
        }
        Mode::Http(port) => {
            // Tokens first: without one there is no server, and nothing is bound.
            let tokens = http::Token::parse(std::env::var_os(http::TOKEN_ENV)).and_then(|token| {
                http::Token::parse_list(std::env::var_os(http::DESTINATION_TOKENS_ENV))
                    .map(|destinations| (token, destinations))
            });
            let (token, destinations) = match tokens {
                Ok(tokens) => tokens,
                Err(e) => {
                    tracing::error!("{e}");
                    runtime.shutdown_background();
                    return ExitCode::from(2);
                }
            };
            runtime.block_on(serve_http(port, token, destinations))
        }
    };
    // The host is gone. Dropping the runtime would wait for every call still in flight on the
    // blocking pool — up to a call's whole timeout — to answer a host that will never read it.
    // Leave now; a request already sent is the app's to finish.
    runtime.shutdown_background();
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(%e, "the MCP server stopped");
            ExitCode::FAILURE
        }
    }
}

/// How long the server stays after the host closes stdin: long enough for an answer already on
/// its way to be written, short enough that a host waiting for this process to exit is not kept
/// waiting. (Left to itself the MCP runtime waits five seconds for calls in flight.)
const LEAVE_AFTER_STDIN_CLOSES: Duration = Duration::from_secs(1);

/// stdin, noticing when the host closes it.
struct HostInput {
    stdin: tokio::io::Stdin,
    closed: tokio::sync::watch::Sender<bool>,
}

impl tokio::io::AsyncRead for HostInput {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let wanted = buf.remaining() > 0;
        let before = buf.filled().len();
        let read = Pin::new(&mut self.stdin).poll_read(cx, buf);
        // A read that asked for bytes and completed with none is the end of input; a failed one
        // is as final.
        let ended = match &read {
            Poll::Ready(Ok(())) => wanted && buf.filled().len() == before,
            Poll::Ready(Err(_)) => true,
            Poll::Pending => false,
        };
        if ended {
            let _ = self.closed.send(true);
        }
        read
    }
}

/// Serve MCP on stdin/stdout until the host closes stdin, and leave promptly when it does — even
/// with a call still waiting on the app.
async fn serve(destination: Option<String>) -> std::io::Result<()> {
    use rmcp::ServiceExt;

    let app = forward::App::from_env().with_destination(destination);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        handshake = ?app.handshake_path(),
        "lodestash-mcp serving on stdio"
    );
    let (closed, mut host_closed) = tokio::sync::watch::channel(false);
    let input = HostInput {
        stdin: tokio::io::stdin(),
        closed,
    };
    let running = tools::Lodestash::new(app)
        .serve((input, tokio::io::stdout()))
        .await
        .map_err(std::io::Error::other)?;
    let host_left = async move {
        // An error means the reader itself is gone — the input with it.
        let _ = host_closed.wait_for(|closed| *closed).await;
        tokio::time::sleep(LEAVE_AFTER_STDIN_CLOSES).await;
    };
    tokio::select! {
        quit = running.waiting() => quit.map(|_| ()).map_err(std::io::Error::other),
        () = host_left => Ok(()),
    }
}

/// Which transport this process serves.
#[derive(Debug, PartialEq)]
enum Mode {
    /// No arguments: a host's child over stdin/stdout.
    Stdio,
    /// `--http [port]`: Streamable HTTP on `127.0.0.1:port` (`http.rs`). `0` takes a free port.
    Http(u16),
}

impl Mode {
    fn from_args(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<Mode, String> {
        let Some(first) = args.next() else {
            return Ok(Mode::Stdio);
        };
        if first != "--http" {
            return Err(format!("unknown argument {first:?}"));
        }
        let port = match args.next() {
            None => http::DEFAULT_PORT,
            Some(port) => port
                .to_str()
                .and_then(|p| p.parse::<u16>().ok())
                .ok_or_else(|| format!("{port:?} is not a port"))?,
        };
        if let Some(extra) = args.next() {
            return Err(format!("unexpected argument {extra:?}"));
        }
        Ok(Mode::Http(port))
    }
}

/// Serve MCP over Streamable HTTP on `127.0.0.1:port` until Ctrl-C or until stdin closes — the
/// child of an app that is gone goes with it rather than holding the port (the app's `--serve`
/// leaves on the same rule). The endpoint, never the token, is the one line on stdout.
async fn serve_http(
    port: u16,
    token: http::Token,
    destinations: Vec<http::Token>,
) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let app = forward::App::from_env();
    let handshake = app.handshake_path().map(std::path::Path::to_path_buf);
    let server = http::Server::bind(port, token, destinations, app).await?;
    let endpoint = server.endpoint();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        %endpoint,
        handshake = ?handshake,
        "lodestash-mcp serving Streamable HTTP"
    );
    let mut stdout = tokio::io::stdout();
    stdout.write_all(format!("{endpoint}\n").as_bytes()).await?;
    stdout.flush().await?;
    let stdin_closed = async {
        let mut stdin = tokio::io::stdin();
        let mut buf = [0u8; 256];
        // Input is not read for anything; only its end matters.
        while matches!(stdin.read(&mut buf).await, Ok(n) if n > 0) {}
    };
    let stop = async {
        tokio::select! {
            () = stdin_closed => tracing::info!("stdin closed: leaving"),
            _ = tokio::signal::ctrl_c() => tracing::info!("interrupted: leaving"),
        }
    };
    server.serve(stop).await;
    Ok(())
}

/// Test stand-ins shared with the integration tests: fake app binaries and a raw listener.
// Declared at the crate root, not inside `mod testkit { … }`: a `#[path]` in an inline module is
// resolved from `src/testkit/`, a directory that does not exist, and `src/testkit/../..` only
// resolves where the OS normalises the path lexically (Windows) — Linux rustfmt and rustc fail.
#[cfg(test)]
#[path = "../tests/common/fake_app.rs"]
mod testkit_fake_app;
#[cfg(test)]
#[path = "../tests/common/raw.rs"]
mod testkit_raw;
#[cfg(test)]
mod testkit {
    pub(crate) use super::testkit_fake_app as fake_app;
    pub(crate) use super::testkit_raw as raw;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(args: &[&str]) -> Result<Mode, String> {
        Mode::from_args(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn the_arguments_choose_the_transport_and_nothing_else() {
        assert_eq!(mode(&[]), Ok(Mode::Stdio));
        assert_eq!(mode(&["--http"]), Ok(Mode::Http(http::DEFAULT_PORT)));
        assert_eq!(mode(&["--http", "4400"]), Ok(Mode::Http(4400)));
        assert_eq!(mode(&["--http", "0"]), Ok(Mode::Http(0)));
        // No address can be named: the listener is loopback by construction.
        for bad in [
            &["--http", "0.0.0.0:4319"][..],
            &["--http", "70000"],
            &["--http", "4319", "--bind"],
            &["--serve"],
            &["4319"],
        ] {
            assert!(mode(bad).is_err(), "{bad:?}");
        }
    }
}
