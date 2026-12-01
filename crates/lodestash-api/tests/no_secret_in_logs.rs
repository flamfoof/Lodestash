//! The session cookie is a credential: it appears in the one `Set-Cookie` that issues it and
//! nowhere else — not in a response body, not in a log line (v2 plan Task 3.2). Nor does any other
//! secret reach a log: the handshake's bearer token, the sign-in code, the MCP access token, an
//! agent destination's own token (ADR-0043), the cloud API key — not in what the code logs (the capture, unscrubbed), and not in the log file
//! the app keeps (release review M8: `lodestash_log::file_writer`, the writer the desktop and
//! `lodestash-mcp` install). Its own test binary, because it installs the process's log
//! subscriber, at the most verbose level, and serves a real listener so the HTTP stack's own
//! logging is in the capture too.

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use common::Fixture;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// One HTTP/1.1 exchange over a fresh connection: the raw response, headers and body.
fn http(port: u16, request: String) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut out = Vec::new();
    stream.read_to_end(&mut out).unwrap();
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn the_cookie_is_never_in_a_body_or_a_log_line() {
    let logs = Capture::default();
    let sink = logs.clone();
    let log_dir = tempfile::tempdir().unwrap();
    let file = lodestash_log::file_writer(lodestash_log::Process::App, log_dir.path()).unwrap();
    tracing_subscriber::registry()
        .with(tracing_subscriber::filter::LevelFilter::TRACE)
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(move || sink.clone()),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(file),
        )
        .init();

    let f = Fixture::empty();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Arc::new(lodestash_api::ServerState::new(f.engine.clone()));
    state.bind_port(port);
    let served = state.clone();
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async move {
                let l = tokio::net::TcpListener::from_std(listener).unwrap();
                axum::serve(l, lodestash_api::router(served)).await.unwrap();
            });
    });

    let host = format!("127.0.0.1:{port}");
    let code = state.mint_ui_code();
    let signed_in = http(
        port,
        format!("GET /session?code={code} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
    );
    let cookie_line = signed_in
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("set-cookie:"))
        .unwrap_or_else(|| panic!("no Set-Cookie: {signed_in}"));
    let session = cookie_line
        .split_once('=')
        .and_then(|(_, rest)| rest.split(';').next())
        .unwrap()
        .to_string();
    assert!(session.len() >= 32, "{cookie_line}");

    let mut answers = Vec::new();
    let with_cookie = |method: &str, path: &str, extra: &str| {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nCookie: lodestash_session={session}\r\n\
             {extra}Content-Length: 2\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{{}}"
        )
    };
    for request in [
        with_cookie("GET", "/v1/server-info", ""),
        with_cookie("GET", "/v1/assets/999", ""),
        with_cookie("GET", "/v1/no-such-route", ""),
        with_cookie("POST", "/v1/status/dismiss-config-recovered", ""),
        with_cookie(
            "POST",
            "/v1/status/dismiss-config-recovered",
            "Origin: http://evil.test\r\n",
        ),
        with_cookie(
            "POST",
            "/v1/status/dismiss-config-recovered",
            &format!("Origin: http://{host}\r\n"),
        ),
        with_cookie("GET", "/v1/search?q=x&limit=lots", ""),
        format!("GET /session?code={code} HTTP/1.1\r\nHost: {host}\r\nCookie: lodestash_session={session}\r\nConnection: close\r\n\r\n"),
    ] {
        answers.push(http(port, request));
    }
    assert!(answers[0].starts_with("HTTP/1.1 200"), "{}", answers[0]);
    assert!(answers[4].starts_with("HTTP/1.1 403"), "{}", answers[4]);
    assert!(answers[5].starts_with("HTTP/1.1 200"), "{}", answers[5]);
    for answer in &answers {
        assert!(
            !answer.contains(&session),
            "the cookie is in an answer:\n{answer}"
        );
    }
    // The issuing answer carries it in its header and nowhere else.
    let body = signed_in.split("\r\n\r\n").nth(1).unwrap_or("");
    assert!(
        !body.contains(&session),
        "the cookie is in the sign-in body"
    );

    // The other secrets: the handshake's bearer token on an agent request, the MCP access token
    // revealed to the session, a cloud API key saved through Settings.
    let bearer = state.token().to_string();
    let agent = http(
        port,
        format!(
            "GET /v1/search?q=moss HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {bearer}\r\n\
             Connection: close\r\n\r\n"
        ),
    );
    assert!(agent.starts_with("HTTP/1.1 200"), "{agent}");
    let origin = format!("Origin: http://{host}\r\n");
    let revealed = http(port, with_cookie("POST", "/v1/settings/mcp/token", &origin));
    assert!(revealed.starts_with("HTTP/1.1 200"), "{revealed}");
    let mcp_token = revealed
        .split("\"token\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no token in {revealed}"))
        .to_string();
    assert!(mcp_token.len() >= 32, "{mcp_token}");
    // An agent destination's own token (ADR-0043): made, shown to the session, then presented on
    // an agent request beside the bearer — and once more after it was replaced, refused.
    f.set_destinations(vec![common::test_destination()]);
    let regenerated = http(
        port,
        with_cookie(
            "POST",
            "/v1/settings/mcp/destinations/test/token/regenerate",
            &origin,
        ),
    );
    assert!(regenerated.starts_with("HTTP/1.1 200"), "{regenerated}");
    let shown = http(
        port,
        with_cookie("POST", "/v1/settings/mcp/destinations/test/token", &origin),
    );
    let destination_token = shown
        .split("\"token\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no token in {shown}"))
        .to_string();
    assert!(destination_token.starts_with("lode-dst-"), "{shown}");
    let as_destination = |token: &str| {
        http(
            port,
            format!(
                "GET /v1/server-info HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {bearer}\r\n\
                 X-Lodestash-Destination-Token: {token}\r\nConnection: close\r\n\r\n"
            ),
        )
    };
    let identified = as_destination(&destination_token);
    assert!(identified.starts_with("HTTP/1.1 200"), "{identified}");
    assert!(!identified.contains(&destination_token), "{identified}");
    http(
        port,
        with_cookie(
            "POST",
            "/v1/settings/mcp/destinations/test/token/regenerate",
            &origin,
        ),
    );
    let refused = as_destination(&destination_token);
    assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
    assert!(!refused.contains(&destination_token), "{refused}");
    let api_key = "sk-lodestash-test-0123456789abcdef";
    let current = http(port, with_cookie("GET", "/v1/settings", ""));
    let mut settings: serde_json::Value =
        serde_json::from_str(current.split("\r\n\r\n").nth(1).unwrap_or("")).unwrap();
    settings["api_key"] = api_key.into();
    let body = settings.to_string();
    let saved = http(
        port,
        format!(
            "PUT /v1/settings HTTP/1.1\r\nHost: {host}\r\nCookie: lodestash_session={session}\r\n\
             {origin}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\
             \r\n{body}",
            body.len()
        ),
    );
    assert!(saved.starts_with("HTTP/1.1 200"), "{saved}");
    assert!(!saved.contains(api_key), "the key is in Settings' answer");

    let logged = String::from_utf8_lossy(&logs.0.lock().unwrap()).into_owned();
    assert!(
        logged.contains("operation refused"),
        "the capture saw nothing, so it proves nothing:\n{logged}"
    );
    let file = std::fs::read_dir(log_dir.path())
        .unwrap()
        .map(|e| e.unwrap())
        .find(|e| {
            lodestash_log::is_log_file(lodestash_log::Process::App, e.file_name().to_str().unwrap())
        })
        .expect("the log file");
    let in_file = std::fs::read_to_string(file.path()).unwrap();
    assert!(
        in_file.contains("operation refused"),
        "the file saw nothing, so it proves nothing:\n{in_file}"
    );
    for (what, text) in [("a log line", &logged), ("the log file", &in_file)] {
        assert!(!text.contains(&session), "the cookie is in {what}");
        assert!(!text.contains(&code), "the sign-in code is in {what}");
        assert!(!text.contains(&bearer), "the bearer token is in {what}");
        assert!(!text.contains(&mcp_token), "the MCP token is in {what}");
        assert!(
            !text.contains(&destination_token),
            "a destination's token is in {what}"
        );
        assert!(!text.contains(api_key), "the API key is in {what}");
    }
}
