//! An early refusal reads the request body first (V2-S1). The gate, the caller check and the
//! Host/Origin checks answer before any operation decodes a body; answering with the body still
//! unread made hyper close the connection with bytes in its receive buffer — a TCP reset, which on
//! macOS fails the client's next `setsockopt` before it reads the buffered answer (ureq: "Error
//! encountered in a header: Invalid argument", so `lodestash-mcp` said `app_unavailable` instead of
//! `tool_disabled`). Pinned here on every OS without racing a reset: the server waits for the body
//! before it answers, and the connection is still open for the next request afterwards.
//!
//! A real listener, so the HTTP stack's connection handling is what is under test.

mod common;

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use common::Fixture;

/// How long the server is given to answer a request whose body has not been sent. Before the fix
/// it answered at once; now it waits for the body.
const QUIET: Duration = Duration::from_millis(400);
const STEP: Duration = Duration::from_secs(5);

/// Serve `f`'s engine on a real loopback listener; its port.
fn listen(f: &Fixture) -> (u16, Arc<lodestash_api::ServerState>) {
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
    (port, state)
}

/// One response off `stream`: the status line and the body, framed by `Content-Length`.
fn response(stream: &mut TcpStream) -> (String, String) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).expect("the answer's head");
        assert_eq!(n, 1, "the connection closed mid-answer: {head:?}");
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let length: usize = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).expect("the answer's body");
    (
        head.lines().next().unwrap_or_default().to_string(),
        String::from_utf8_lossy(&body).into_owned(),
    )
}

/// Send `head` (ending in the blank line) and nothing more; assert the server says nothing while
/// the body it declared is missing; then send `body` and read the answer.
fn refused_after_the_body(stream: &mut TcpStream, head: &str, body: &str) -> (String, String) {
    stream.write_all(head.as_bytes()).unwrap();
    stream.set_read_timeout(Some(QUIET)).unwrap();
    let mut early = [0u8; 64];
    match stream.read(&mut early) {
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
        Ok(n) => panic!(
            "answered before the body was sent: {:?}",
            String::from_utf8_lossy(&early[..n])
        ),
        Err(e) => panic!("the connection failed before the body was sent: {e}"),
    }
    stream.set_read_timeout(Some(STEP)).unwrap();
    stream.write_all(body.as_bytes()).unwrap();
    response(stream)
}

/// The allow-list gate (`403 tool_disabled`) and the caller check (`401`) both wait for the body,
/// and leave the connection open: the next request on it is answered.
#[test]
fn an_early_refusal_reads_the_body_and_keeps_the_connection() {
    let f = Fixture::empty();
    f.disable(&["export_asset"]);
    let (port, state) = listen(&f);
    let host = format!("127.0.0.1:{port}");
    let body = r#"{"asset_ids":[1],"dest_path":"/nowhere"}"#;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();

    // The gate: a switched-off tool, with the app's own bearer token.
    let head = format!(
        "POST /v1/export HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        state.token(),
        body.len()
    );
    let (status, answer) = refused_after_the_body(&mut stream, &head, body);
    assert!(status.starts_with("HTTP/1.1 403"), "{status} {answer}");
    assert!(answer.contains("\"tool_disabled\""), "{answer}");

    // The same connection, the caller check: a token that is not the app's.
    let head = format!(
        "POST /v1/export HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer not-the-token\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let (status, answer) = refused_after_the_body(&mut stream, &head, body);
    assert!(status.starts_with("HTTP/1.1 401"), "{status} {answer}");

    // Still the same connection: it was kept, and answers the next request.
    write!(
        stream,
        "GET /v1/server-info HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\n\r\n",
        state.token()
    )
    .unwrap();
    let (status, answer) = response(&mut stream);
    assert!(status.starts_with("HTTP/1.1 200"), "{status} {answer}");
}
