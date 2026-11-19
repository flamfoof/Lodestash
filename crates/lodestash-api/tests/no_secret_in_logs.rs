//! The session cookie is a credential: it appears in the one `Set-Cookie` that issues it and
//! nowhere else — not in a response body, not in a log line (v2 plan Task 3.2). Its own test
//! binary, because it installs the process's log subscriber, at the most verbose level, and serves
//! a real listener so the HTTP stack's own logging is in the capture too.

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use common::Fixture;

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
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || sink.clone())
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
    let logged = String::from_utf8_lossy(&logs.0.lock().unwrap()).into_owned();
    assert!(
        logged.contains("operation refused"),
        "the capture saw nothing, so it proves nothing:\n{logged}"
    );
    assert!(!logged.contains(&session), "the cookie is in a log line");
    assert!(!logged.contains(&code), "the sign-in code is in a log line");
}
