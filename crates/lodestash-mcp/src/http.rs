//! `lodestash-mcp --http [port]` — the same MCP server over Streamable HTTP (MCP 2025-11-25,
//! Basic → Transports; v2 spec §7; `docs/superpowers/plans/2026-11-22-v2-p8-mcp-http.md`).
//!
//! The tools, the forwarding and the app it forwards to are stdio's: one `tools::Lodestash` per
//! request over one shared [`App`], so the one-launch rule (ADR-0024) holds across clients. What
//! this module adds is the listener and the door in front of it, which **fails closed**: a request
//! reaches rmcp only once its `Host` names this server on loopback, its `Origin` (if any) is this
//! server's own, and it carries the access token. Nothing here can be configured open.
//!
//! - **Loopback only.** The listener is `127.0.0.1:<port>`; there is no option for another
//!   address.
//! - **Token.** `LODESTASH_MCP_TOKEN`, at least [`MIN_TOKEN_LEN`] visible ASCII characters, or the
//!   server does not start. It is never minted, written or printed here: the app owns it.
//! - **The agent destinations' own tokens** (ADR-0043), in `LODESTASH_MCP_DESTINATION_TOKENS`,
//!   comma-separated, each held to the same rule (one that is not, and the server does not
//!   start). A host presenting one is admitted as one with the server's token is, and its token
//!   goes with every request it makes to the app (`X-Lodestash-Destination-Token`), which tells
//!   that destination apart by it. Every token is compared, in full, on every request.
//! - **Stateless, JSON answers.** No `MCP-Session-Id` is issued; GET and DELETE answer 405 (both
//!   allowed by 2025-11-25). Nothing is server-initiated, so nothing needs a stream.

use std::convert::Infallible;
use std::ffi::OsString;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::{header, HeaderMap, HeaderValue, Method, Request, Response, StatusCode};
use http_body_util::{combinators::BoxBody, BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::forward::App;
use crate::tools::Lodestash;

/// The access token's environment variable. The app passes it to the child it starts.
pub const TOKEN_ENV: &str = "LODESTASH_MCP_TOKEN";
/// The agent destinations' own tokens, comma-separated (ADR-0043). The app passes them to the
/// child it starts.
pub const DESTINATION_TOKENS_ENV: &str = "LODESTASH_MCP_DESTINATION_TOKENS";
/// The stable port MCP clients are configured with (MCP-AND-ENGINES §2, UI-SPEC §11.5).
pub const DEFAULT_PORT: u16 = 4319;
/// The shortest token accepted: 32 characters, about 190 bits from a random alphanumeric source.
pub const MIN_TOKEN_LEN: usize = 32;
/// The MCP endpoint.
pub const PATH: &str = "/mcp";
/// The largest request body read. A tool input is a few hundred bytes.
pub const MAX_BODY: usize = 4 << 20;
/// Requests in flight at once. A call can hold a blocking thread for its whole timeout (120 s).
pub const MAX_IN_FLIGHT: usize = 32;
/// How long a connection may take to send its request headers.
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
/// The protocol revisions this server serves over HTTP — the `initialize` era that defines
/// Streamable HTTP. 2026-07-28 changes the transport's header rules (`Mcp-Method` / `Mcp-Name`
/// checked against the body), which rmcp 2.2 does not implement; a request declaring it is refused
/// with a plain 400, which that revision tells a client to answer by falling back to `initialize`.
const VERSIONS: &[&str] = &["2025-03-26", "2025-06-18", "2025-11-25"];

type Body = BoxBody<Bytes, Infallible>;

/// The access token. Compared in constant time in its own length; never shown.
#[derive(Clone)]
pub struct Token(Arc<[u8]>);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(..)")
    }
}

impl Token {
    /// The token from `raw` (the environment variable's value): present, at least
    /// [`MIN_TOKEN_LEN`] characters, every one visible ASCII (it travels in a header).
    pub fn parse(raw: Option<OsString>) -> Result<Token, String> {
        let raw = raw.ok_or_else(|| format!("{TOKEN_ENV} is not set: no token, no server"))?;
        let raw = raw
            .into_string()
            .map_err(|_| format!("{TOKEN_ENV} is not valid text"))?;
        Token::checked(raw, TOKEN_ENV)
    }

    /// The agent destinations' own tokens from `raw` ([`DESTINATION_TOKENS_ENV`]'s value): none
    /// when it is unset or empty, otherwise every comma-separated one held to [`Token::parse`]'s
    /// rule — one that is not, and none are taken.
    pub fn parse_list(raw: Option<OsString>) -> Result<Vec<Token>, String> {
        let Some(raw) = raw else {
            return Ok(Vec::new());
        };
        let raw = raw
            .into_string()
            .map_err(|_| format!("{DESTINATION_TOKENS_ENV} is not valid text"))?;
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        raw.split(',')
            .map(|one| Token::checked(one.to_string(), DESTINATION_TOKENS_ENV))
            .collect()
    }

    fn checked(raw: String, var: &str) -> Result<Token, String> {
        if raw.len() < MIN_TOKEN_LEN {
            return Err(format!(
                "{var} holds a token of {} characters; at least {MIN_TOKEN_LEN} are required",
                raw.len()
            ));
        }
        if !raw.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(format!(
                "{var} must be visible ASCII only (no spaces or control characters)"
            ));
        }
        Ok(Token(raw.into_bytes().into()))
    }

    /// The token as it is forwarded to the app (it is visible ASCII: `parse`).
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("")
    }

    /// Is `presented` this token? Every byte of the secret is compared whatever the input.
    fn matches(&self, presented: &[u8]) -> bool {
        let secret = &self.0;
        let mut diff = u8::from(secret.len() != presented.len());
        for (i, s) in secret.iter().enumerate() {
            diff |= s ^ presented.get(i).copied().unwrap_or(0);
        }
        diff == 0
    }
}

/// A bound listener and what answers on it.
pub struct Server {
    listener: TcpListener,
    door: Arc<Door>,
}

/// The agent destination's own token a request was admitted with (ADR-0043), in the request's
/// extensions for the tools to forward. Absent: admitted with the server's own token.
#[derive(Clone)]
pub struct DestinationToken(pub Arc<str>);

impl std::fmt::Debug for DestinationToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DestinationToken(..)")
    }
}

/// What a request was admitted with.
enum Admitted {
    /// The server's own access token.
    Server,
    /// An agent destination's own token.
    Destination(Token),
}

/// What every request passes before rmcp sees it.
struct Door {
    port: u16,
    token: Token,
    /// The agent destinations' own tokens (ADR-0043).
    destinations: Vec<Token>,
    in_flight: Arc<Semaphore>,
    /// The largest body read ([`MAX_BODY`] but in tests).
    max_body: usize,
    mcp: StreamableHttpService<Lodestash, NeverSessionManager>,
}

impl Server {
    /// Bind `127.0.0.1:port` (0: any free port) for `app`, admitting `token` and each of the
    /// agent destinations' own `destinations`.
    pub async fn bind(
        port: u16,
        token: Token,
        destinations: Vec<Token>,
        app: App,
    ) -> std::io::Result<Server> {
        Server::bind_with(port, token, destinations, app, MAX_IN_FLIGHT, MAX_BODY).await
    }

    async fn bind_with(
        port: u16,
        token: Token,
        destinations: Vec<Token>,
        app: App,
        in_flight: usize,
        max_body: usize,
    ) -> std::io::Result<Server> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await?;
        let port = listener.local_addr()?.port();
        let handler = Lodestash::new(app).over_http();
        let config = StreamableHttpServerConfig::default()
            .with_stateful_mode(false)
            .with_json_response(true)
            .with_sse_keep_alive(None)
            .with_sse_retry(None);
        let mcp = StreamableHttpService::new(
            move || Ok(handler.clone()),
            Arc::new(NeverSessionManager::default()),
            config,
        );
        Ok(Server {
            listener,
            door: Arc::new(Door {
                port,
                token,
                destinations,
                in_flight: Arc::new(Semaphore::new(in_flight)),
                max_body,
                mcp,
            }),
        })
    }

    #[cfg(test)]
    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// The endpoint a client is configured with.
    pub fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}{PATH}", self.door.port)
    }

    /// Serve until `stop` completes. Connections already open are dropped with the runtime.
    pub async fn serve(self, stop: impl Future<Output = ()>) {
        tokio::pin!(stop);
        loop {
            let accepted = tokio::select! {
                () = &mut stop => return,
                accepted = self.listener.accept() => accepted,
            };
            let (stream, _) = match accepted {
                Ok(conn) => conn,
                Err(e) => {
                    // A connection that failed before it was ours (reset, too many files): the
                    // listener itself is fine.
                    tracing::debug!(%e, "accept failed");
                    continue;
                }
            };
            let door = self.door.clone();
            tokio::spawn(async move {
                let service = hyper::service::service_fn(move |request| {
                    let door = door.clone();
                    async move { Ok::<_, Infallible>(door.answer(request).await) }
                });
                let served = hyper::server::conn::http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(HEADER_TIMEOUT)
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
                if let Err(e) = served {
                    tracing::debug!(%e, "connection ended");
                }
            });
        }
    }
}

impl Door {
    async fn answer(&self, mut request: Request<Incoming>) -> Response<Body> {
        match self.admit(request.headers()) {
            Err(refused) => return refused,
            Ok(Admitted::Server) => {}
            Ok(Admitted::Destination(token)) => {
                request
                    .extensions_mut()
                    .insert(DestinationToken(token.as_str().into()));
            }
        }
        if request.uri().path() != PATH {
            return plain(StatusCode::NOT_FOUND, "Not Found: the MCP endpoint is /mcp");
        }
        if let Some(version) = request.headers().get("mcp-protocol-version") {
            let known = version.to_str().is_ok_and(|v| VERSIONS.contains(&v));
            if !known {
                return plain(
                    StatusCode::BAD_REQUEST,
                    "Bad Request: unsupported MCP-Protocol-Version; this server speaks 2025-11-25 \
                     (and 2025-06-18, 2025-03-26) after initialize",
                );
            }
        }
        let declared = request
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        if declared.is_some_and(|n| n > self.max_body as u64) {
            return too_large();
        }
        let Ok(_permit) = self.in_flight.clone().try_acquire_owned() else {
            return plain(
                StatusCode::SERVICE_UNAVAILABLE,
                "Service Unavailable: too many requests in flight",
            );
        };
        let (parts, body) = request.into_parts();
        // Read here, under the cap, so an oversized body is a 413 however it was framed.
        let bytes = if parts.method == Method::POST {
            match Limited::new(body, self.max_body).collect().await {
                Ok(collected) => collected.to_bytes(),
                Err(e) if e.is::<http_body_util::LengthLimitError>() => return too_large(),
                Err(e) => {
                    tracing::debug!(%e, "request body not read");
                    return plain(StatusCode::BAD_REQUEST, "Bad Request: body not read");
                }
            }
        } else {
            Bytes::new()
        };
        self.mcp
            .handle(Request::from_parts(parts, Full::new(bytes)))
            .await
    }

    /// `Host`, then `Origin`, then the token — the app's own order (ENGINE-API §1 item 4), so a
    /// rebinding page learns nothing about the token from the answer.
    #[allow(clippy::result_large_err)]
    fn admit(&self, headers: &HeaderMap) -> Result<Admitted, Response<Body>> {
        let host = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .filter(|h| self.is_this_server(h))
            .ok_or_else(|| {
                plain(
                    StatusCode::MISDIRECTED_REQUEST,
                    "Misdirected Request: Host must be 127.0.0.1 or localhost with this port",
                )
            })?;
        if let Some(origin) = headers.get(header::ORIGIN) {
            if origin.as_bytes() != format!("http://{host}").as_bytes() {
                return Err(forbidden_origin());
            }
        }
        let presented = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.as_bytes().strip_prefix(b"Bearer "));
        match presented.and_then(|token| self.which(token)) {
            Some(admitted) => Ok(admitted),
            None => {
                let mut refused = plain(
                    StatusCode::UNAUTHORIZED,
                    "Unauthorized: send Authorization: Bearer <the access token>",
                );
                refused.headers_mut().insert(
                    header::WWW_AUTHENTICATE,
                    HeaderValue::from_static("Bearer realm=\"lodestash-mcp\""),
                );
                Err(refused)
            }
        }
    }

    /// Which token `presented` is: the server's or an agent destination's. Every token is
    /// compared in full whatever matched before, so the time taken says nothing about which.
    fn which(&self, presented: &[u8]) -> Option<Admitted> {
        let server = self.token.matches(presented);
        let mut destination = None;
        for token in &self.destinations {
            if token.matches(presented) && destination.is_none() {
                destination = Some(token.clone());
            }
        }
        match (server, destination) {
            (true, _) => Some(Admitted::Server),
            (false, Some(token)) => Some(Admitted::Destination(token)),
            (false, None) => None,
        }
    }

    /// `127.0.0.1:<port>` or `localhost:<port>` (the name case-insensitive) — nothing else.
    fn is_this_server(&self, host: &str) -> bool {
        let Some((name, port)) = host.rsplit_once(':') else {
            return false;
        };
        port.parse::<u16>().ok() == Some(self.port)
            && (name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost"))
    }
}

fn plain(status: StatusCode, message: &'static str) -> Response<Body> {
    let mut response = Response::new(Full::new(Bytes::from_static(message.as_bytes())).boxed());
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn too_large() -> Response<Body> {
    plain(
        StatusCode::PAYLOAD_TOO_LARGE,
        "Payload Too Large: a request body is at most 4 MiB",
    )
}

/// 403 with a JSON-RPC error without an `id`, as the spec's Security Warning allows.
fn forbidden_origin() -> Response<Body> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "error": {"code": -32600, "message": "Forbidden: Origin is not this server's"},
    });
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())).boxed());
    *response.status_mut() = StatusCode::FORBIDDEN;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use super::*;

    const TOKEN: &str = "test-token-0123456789abcdefghijklmnopqrstuv";
    /// An agent destination's own token, admitted as the server's is (ADR-0043).
    const DESTINATION: &str = "lode-dst-test-0123456789abcdefghijklmnopqrstuv";

    /// A server on an ephemeral loopback port, in its own runtime, with no app behind it: its
    /// handshake file is a path in a temp dir that does not exist, and the app binary named is
    /// not there either — a refusal can be proven to come before any call could.
    struct Running {
        port: u16,
        _dir: tempfile::TempDir,
        _runtime: tokio::runtime::Runtime,
        _stop: tokio::sync::oneshot::Sender<()>,
    }

    fn start() -> Running {
        start_with(MAX_IN_FLIGHT, MAX_BODY)
    }

    fn start_with(in_flight: usize, max_body: usize) -> Running {
        let dir = tempfile::tempdir().unwrap();
        let app = App::for_tests(
            dir.path().join("engine.json"),
            dir.path().join("no-such-app.exe"),
        );
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let token = Token::parse(Some(TOKEN.into())).unwrap();
        let destinations = Token::parse_list(Some(DESTINATION.into())).unwrap();
        let server = runtime
            .block_on(Server::bind_with(
                0,
                token,
                destinations,
                app,
                in_flight,
                max_body,
            ))
            .expect("bind");
        let addr = server.local_addr().unwrap();
        assert!(addr.ip().is_loopback(), "bound {addr}");
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        runtime.spawn(server.serve(async move {
            let _ = stopped.await;
        }));
        Running {
            port: addr.port(),
            _dir: dir,
            _runtime: runtime,
            _stop: stop,
        }
    }

    /// One raw HTTP/1.1 exchange: `(status, headers + body)`. Raw, so `Host` and `Origin` can be
    /// anything.
    fn exchange(port: u16, request: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let status = answer
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| panic!("no status line: {answer:?}"));
        (status, answer)
    }

    const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#;

    /// A POST of `body` to `path` with the given extra header lines.
    fn post(port: u16, path: &str, host: &str, extra: &[&str], body: &str) -> (u16, String) {
        let mut request = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\
             Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
             Content-Length: {}\r\n",
            body.len()
        );
        for line in extra {
            request.push_str(line);
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        request.push_str(body);
        exchange(port, &request)
    }

    fn bearer() -> String {
        format!("Authorization: Bearer {TOKEN}")
    }

    #[test]
    fn the_right_token_on_loopback_is_answered_and_gets_no_session() {
        let s = start();
        let auth = bearer();
        for host in [
            format!("127.0.0.1:{}", s.port),
            format!("localhost:{}", s.port),
            format!("LocalHost:{}", s.port),
        ] {
            let (status, answer) = post(s.port, PATH, &host, &[&auth], INIT);
            assert_eq!(status, 200, "{host}: {answer}");
            assert!(
                answer.contains("\"protocolVersion\":\"2025-11-25\""),
                "{answer}"
            );
            assert!(
                !answer.to_ascii_lowercase().contains("mcp-session-id"),
                "stateless: {answer}"
            );
        }
    }

    #[test]
    fn no_token_or_a_wrong_one_is_unauthorized() {
        let s = start();
        let host = format!("127.0.0.1:{}", s.port);
        let near = format!("Authorization: Bearer {}x", &TOKEN[..TOKEN.len() - 1]);
        let long = format!("Authorization: Bearer {TOKEN}x");
        let short = format!("Authorization: Bearer {}", &TOKEN[..TOKEN.len() - 1]);
        let basic = format!("Authorization: Basic {TOKEN}");
        let lower = format!("Authorization: bearer{TOKEN}");
        let cases: [&[&str]; 6] = [&[], &[&near], &[&long], &[&short], &[&basic], &[&lower]];
        for extra in cases {
            let (status, answer) = post(s.port, PATH, &host, extra, INIT);
            assert_eq!(status, 401, "{extra:?}: {answer}");
            assert!(answer.contains("WWW-Authenticate") || answer.contains("www-authenticate"));
            assert!(!answer.contains(TOKEN), "the token is never echoed");
        }
    }

    /// DNS rebinding: a page on `evil.example` that resolves to 127.0.0.1 sends its own name as
    /// `Host`. Refused before the token is even looked at — with the right token too.
    #[test]
    fn rebinding_hosts_are_misdirected() {
        let s = start();
        let auth = bearer();
        let other_port = if s.port == 1 { 2 } else { s.port - 1 };
        for host in [
            format!("evil.example:{}", s.port),
            "evil.example".to_string(),
            format!("127.0.0.1:{other_port}"),
            "127.0.0.1".to_string(),
            format!("0.0.0.0:{}", s.port),
            format!("[::1]:{}", s.port),
            format!("127.0.0.2:{}", s.port),
            format!("localhost.evil.example:{}", s.port),
        ] {
            let (status, answer) = post(s.port, PATH, &host, &[&auth], INIT);
            assert_eq!(status, 421, "{host}: {answer}");
        }
        // No Host at all (HTTP/1.0).
        let (status, _) = exchange(
            s.port,
            &format!("POST /mcp HTTP/1.0\r\n{auth}\r\nContent-Length: 0\r\n\r\n"),
        );
        assert_eq!(status, 421);
    }

    #[test]
    fn foreign_origins_are_forbidden() {
        let s = start();
        let auth = bearer();
        let host = format!("127.0.0.1:{}", s.port);
        for origin in [
            "http://evil.example".to_string(),
            "null".to_string(),
            format!("https://127.0.0.1:{}", s.port),
            format!("http://localhost:{}", s.port), // not the Host this request addressed
            format!("http://127.0.0.1:{}.evil.example", s.port),
        ] {
            let line = format!("Origin: {origin}");
            let (status, answer) = post(s.port, PATH, &host, &[&auth, &line], INIT);
            assert_eq!(status, 403, "{origin}: {answer}");
            assert!(answer.contains("\"jsonrpc\":\"2.0\""), "{answer}");
            assert!(
                !answer.contains("\"id\""),
                "an error without an id: {answer}"
            );
        }
        let own = format!("Origin: http://{host}");
        let (status, answer) = post(s.port, PATH, &host, &[&auth, &own], INIT);
        assert_eq!(status, 200, "its own origin: {answer}");
    }

    #[test]
    fn only_post_to_the_endpoint_is_served() {
        let s = start();
        let auth = bearer();
        let host = format!("127.0.0.1:{}", s.port);
        let (status, _) = post(s.port, "/other", &host, &[&auth], INIT);
        assert_eq!(status, 404);
        for method in ["GET", "DELETE", "PUT"] {
            let (status, answer) = exchange(
                s.port,
                &format!(
                    "{method} /mcp HTTP/1.1\r\nHost: {host}\r\n{auth}\r\nAccept: text/event-stream\r\n\
                     Connection: close\r\nContent-Length: 0\r\n\r\n"
                ),
            );
            assert_eq!(status, 405, "{method}: {answer}");
        }
        // A path is refused only after the door: unauthenticated probing learns nothing.
        let (status, _) = post(s.port, "/other", &host, &[], INIT);
        assert_eq!(status, 401);
    }

    #[test]
    fn unsupported_protocol_versions_are_refused() {
        let s = start();
        let auth = bearer();
        let host = format!("127.0.0.1:{}", s.port);
        let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
        for version in ["2026-07-28", "2024-11-05", "1999-01-01", "garbage"] {
            let line = format!("MCP-Protocol-Version: {version}");
            let (status, answer) = post(s.port, PATH, &host, &[&auth, &line], list);
            assert_eq!(status, 400, "{version}: {answer}");
            // A plain body: a 2026-07-28 client reads it as "not a modern server" and falls back
            // to initialize (2026-07-28, Backward Compatibility).
            assert!(!answer.contains("jsonrpc"), "{answer}");
        }
        let line = "MCP-Protocol-Version: 2025-11-25";
        let (status, answer) = post(s.port, PATH, &host, &[&auth, line], list);
        assert_eq!(status, 200, "{answer}");
        assert!(
            answer.contains("search_assets"),
            "the catalog's tools: {answer}"
        );
    }

    #[test]
    fn an_oversized_body_is_refused() {
        let s = start();
        let auth = bearer();
        let host = format!("127.0.0.1:{}", s.port);
        // Declared too large: refused before a byte of it is read.
        let (status, _) = exchange(
            s.port,
            &format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\n{auth}\r\nContent-Type: application/json\r\n\
                 Accept: application/json, text/event-stream\r\nConnection: close\r\n\
                 Content-Length: {}\r\n\r\n",
                MAX_BODY + 1
            ),
        );
        assert_eq!(status, 413);
    }

    /// A body with no declared length (chunked) is a 413 too, once it has read past the cap —
    /// not a 500 from a parser that ran out of memory budget. The cap is small here so the whole
    /// body is on the wire in one write and the answer is not lost to a reset.
    #[test]
    fn a_chunked_body_past_the_cap_is_refused() {
        let s = start_with(MAX_IN_FLIGHT, 64);
        let auth = bearer();
        let host = format!("127.0.0.1:{}", s.port);
        let filler = " ".repeat(200);
        let (status, answer) = exchange(
            s.port,
            &format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\n{auth}\r\nContent-Type: application/json\r\n\
                 Accept: application/json, text/event-stream\r\nConnection: close\r\n\
                 Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{filler}\r\n0\r\n\r\n",
                filler.len()
            ),
        );
        assert_eq!(status, 413, "{answer}");
        // Under the cap, the same framing is served.
        let small = start_with(MAX_IN_FLIGHT, 4096);
        let host = format!("127.0.0.1:{}", small.port);
        let (status, answer) = exchange(
            small.port,
            &format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\n{auth}\r\nContent-Type: application/json\r\n\
                 Accept: application/json, text/event-stream\r\nConnection: close\r\n\
                 Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{INIT}\r\n0\r\n\r\n",
                INIT.len()
            ),
        );
        assert_eq!(status, 200, "{answer}");
    }

    /// Past the cap a request is turned away at once rather than queued behind calls that may
    /// each hold a thread for two minutes. (A cap of 0 makes every admitted request the one too
    /// many; the door still runs first.)
    #[test]
    fn in_flight_requests_are_capped() {
        let s = start_with(0, MAX_BODY);
        let host = format!("127.0.0.1:{}", s.port);
        let (status, answer) = post(s.port, PATH, &host, &[&bearer()], INIT);
        assert_eq!(status, 503, "{answer}");
        let (status, _) = post(s.port, PATH, &host, &[], INIT);
        assert_eq!(status, 401, "the door before the cap");
    }

    #[test]
    fn a_token_must_be_set_long_and_plain() {
        assert!(Token::parse(None).is_err());
        assert!(Token::parse(Some("short".into())).is_err());
        assert!(Token::parse(Some("x".repeat(MIN_TOKEN_LEN - 1).into())).is_err());
        assert!(Token::parse(Some(format!("{} ", "x".repeat(MIN_TOKEN_LEN)).into())).is_err());
        assert!(Token::parse(Some(format!("{}é", "x".repeat(MIN_TOKEN_LEN)).into())).is_err());
        let token = Token::parse(Some("x".repeat(MIN_TOKEN_LEN).into())).unwrap();
        assert!(token.matches("x".repeat(MIN_TOKEN_LEN).as_bytes()));
        assert!(!token.matches("x".repeat(MIN_TOKEN_LEN + 1).as_bytes()));
        assert!(!token.matches("x".repeat(MIN_TOKEN_LEN - 1).as_bytes()));
        assert!(!token.matches(b""));
        assert_eq!(format!("{token:?}"), "Token(..)", "never shown");
    }

    /// ADR-0043: none, or every one long and plain — a single bad one and none are taken.
    #[test]
    fn destination_tokens_are_each_held_to_the_rule() {
        let ok = "x".repeat(MIN_TOKEN_LEN);
        assert!(Token::parse_list(None).unwrap().is_empty());
        assert!(Token::parse_list(Some("".into())).unwrap().is_empty());
        assert_eq!(
            Token::parse_list(Some(format!("{ok},{ok}y").into()))
                .unwrap()
                .len(),
            2
        );
        for bad in [
            format!("{ok},"),
            format!("{ok},short"),
            format!("{ok}, {ok}"),
            format!(",{ok}"),
        ] {
            assert!(
                Token::parse_list(Some(bad.clone().into())).is_err(),
                "{bad}"
            );
        }
    }

    /// A host holding a destination's own token is admitted as one with the server's is; the
    /// door tells the two apart, and neither a near miss nor the two run together gets in.
    #[test]
    fn a_destinations_own_token_is_admitted_and_told_apart() {
        let s = start();
        let host = format!("127.0.0.1:{}", s.port);
        let own = format!("Authorization: Bearer {DESTINATION}");
        let (status, answer) = post(s.port, PATH, &host, &[&own], INIT);
        assert_eq!(status, 200, "{answer}");
        assert!(!answer.contains(DESTINATION), "never echoed");
        let near = format!(
            "Authorization: Bearer {}x",
            &DESTINATION[..DESTINATION.len() - 1]
        );
        let both = format!("Authorization: Bearer {TOKEN}{DESTINATION}");
        for extra in [near, both] {
            let (status, answer) = post(s.port, PATH, &host, &[&extra], INIT);
            assert_eq!(status, 401, "{extra}: {answer}");
        }

        let dir = tempfile::tempdir().unwrap();
        let door = Door {
            port: 1,
            token: Token::parse(Some(TOKEN.into())).unwrap(),
            destinations: Token::parse_list(Some(DESTINATION.into())).unwrap(),
            in_flight: Arc::new(Semaphore::new(1)),
            max_body: MAX_BODY,
            mcp: StreamableHttpService::new(
                move || {
                    Ok(Lodestash::new(App::for_tests(
                        dir.path().join("engine.json"),
                        dir.path().join("no-such-app.exe"),
                    )))
                },
                Arc::new(NeverSessionManager::default()),
                StreamableHttpServerConfig::default(),
            ),
        };
        assert!(matches!(
            door.which(TOKEN.as_bytes()),
            Some(Admitted::Server)
        ));
        match door.which(DESTINATION.as_bytes()) {
            Some(Admitted::Destination(token)) => assert_eq!(token.as_str(), DESTINATION),
            _ => panic!("the destination's token is told apart"),
        }
        assert!(door.which(b"lode-dst-nope").is_none());
    }
}
