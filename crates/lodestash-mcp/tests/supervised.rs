//! Settings → MCP end to end (UI-SPEC §11.5): the app's engine runs the **built** `lodestash-mcp
//! --http` as its child — the toggle starts it, the token the engine minted lets a client in and
//! nothing else does, ↻ Regenerate locks the old token out, a taken port is tried again and then
//! `failed` with why, the toggle stops it — against today's `/v1` router on a temp catalog
//! (`common::App`).
//!
//! The engine is on a temp profile, so its token is held in memory and never reaches the OS
//! credential store; the child gets the test's handshake file and an app binary that does not
//! exist, so it can launch nothing. Every child is stopped before the test returns, and the port
//! it held is checked to be free again.

mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use common::{App, STEP};
use lodestash_engine::protocol::dto::{McpServerState, NoInput};
use lodestash_engine::protocol::{Caller, Operations};
use lodestash_engine::{Engine, McpLaunch, RestartPolicy};
use serde_json::{json, Value};

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + STEP * 2;
    while !ok() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn state(engine: &Engine) -> McpServerState {
    engine
        .mcp_server_status(&Caller::Ui, NoInput {})
        .unwrap()
        .state
}

/// The settings switch, as the Settings screen saves it.
fn switch(engine: &Engine, on: bool, port: u16) {
    let mut s = engine.get_settings(&Caller::Ui, NoInput {}).unwrap();
    s.agents.mcp_http_enabled = on;
    s.agents.mcp_http_port = Some(port);
    engine.update_settings(&Caller::Ui, s).expect("save");
}

/// A port nothing listens on now.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// One raw HTTP/1.1 request; the status code and body.
fn http(port: u16, method: &str, path: &str, bearer: &str, body: &str) -> (u16, String) {
    // A server restarting refuses or drops the connection: no answer, code 0.
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return (0, String::new());
    };
    stream.set_read_timeout(Some(STEP)).unwrap();
    let _ = write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {bearer}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         MCP-Protocol-Version: 2025-11-25\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    let code = answer
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = answer
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (code, body)
}

/// `tools/call` over the MCP endpoint with `token`.
fn call(port: u16, token: &str, tool: &str) -> (u16, Value) {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": tool, "arguments": {}}});
    let (code, text) = http(port, "POST", "/mcp", token, &body.to_string());
    (code, serde_json::from_str(&text).unwrap_or(Value::Null))
}

#[test]
fn the_settings_switch_runs_the_real_server_on_the_apps_token() {
    let app = App::start();
    app.publish();
    let engine = app.state.0.clone();
    engine.attach_mcp_server(McpLaunch {
        program: env!("CARGO_BIN_EXE_lodestash-mcp").into(),
        args: Vec::new(),
        env: vec![
            ("LODESTASH_ENGINE_JSON".into(), app.handshake.clone().into()),
            ("LODESTASH_APP".into(), app.no_app().into()),
        ],
    });
    assert_eq!(state(&engine), McpServerState::Off);

    // On: it listens where the card says, and the app's token is the key.
    let port = free_port();
    switch(&engine, true, port);
    until("listening", || state(&engine) == McpServerState::Listening);
    let status = engine.mcp_server_status(&Caller::Ui, NoInput {}).unwrap();
    assert_eq!(status.endpoint, format!("http://127.0.0.1:{port}/mcp"));
    let token = engine
        .reveal_mcp_token(&Caller::Ui, NoInput {})
        .unwrap()
        .token;
    let (code, info) = call(port, &token, "get_server_info");
    assert_eq!(code, 200, "{info}");
    let mcp = &info["result"]["structuredContent"]["mcp"];
    assert_eq!(mcp["transport"], "http", "{info}");
    assert_eq!(mcp["port"], app.port, "forwarded to this app: {info}");
    assert_eq!(
        call(
            port,
            "not-the-token-0123456789abcdefghijkl",
            "get_server_info"
        )
        .0,
        401
    );

    // The token is the person's: the app's own agent token cannot read or rotate it.
    for path in [
        "/v1/settings/mcp/token",
        "/v1/settings/mcp/token/regenerate",
    ] {
        let (code, body) = http(app.port, "POST", path, &app.token, "");
        assert_eq!(code, 403, "{path}: {body}");
        assert!(!body.contains(&token), "{path}: {body}");
    }
    let (code, body) = http(app.port, "GET", "/v1/settings/mcp", &app.token, "");
    assert_eq!(code, 403, "{body}");

    // ↻ Regenerate: the server restarts on the new token; the old one is refused from then on.
    engine
        .regenerate_mcp_token(&Caller::Ui, NoInput {})
        .unwrap();
    let fresh = engine
        .reveal_mcp_token(&Caller::Ui, NoInput {})
        .unwrap()
        .token;
    assert_ne!(fresh, token);
    until("the new token to be the key", || {
        state(&engine) == McpServerState::Listening
            && TcpStream::connect(("127.0.0.1", port)).is_ok()
            && call(port, &fresh, "get_server_info").0 == 200
    });
    assert_eq!(
        call(port, &token, "get_server_info").0,
        401,
        "the old token"
    );

    // A port something else holds: the real server exits, is tried again after each wait of the
    // policy (short here; the app's are 1–16 s), and is then `failed`, saying so.
    engine.set_mcp_restart_policy(RestartPolicy {
        waits: vec![Duration::from_millis(50), Duration::from_millis(100)],
        steady: Duration::from_secs(60),
    });
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = held.local_addr().unwrap().port();
    switch(&engine, true, taken);
    until("failed", || state(&engine) == McpServerState::Failed);
    let error = engine
        .mcp_server_status(&Caller::Ui, NoInput {})
        .unwrap()
        .error
        .unwrap_or_default();
    assert!(!error.is_empty() && !error.contains(&fresh), "{error}");
    assert!(error.contains("3 times"), "two tries, then failed: {error}");
    drop(held);

    // Off: the child leaves and its port is free again.
    switch(&engine, true, port);
    until("listening again", || {
        state(&engine) == McpServerState::Listening
    });
    switch(&engine, false, port);
    until("off", || state(&engine) == McpServerState::Off);
    until("the port to be released", || {
        TcpListener::bind(("127.0.0.1", port)).is_ok()
    });
    engine.stop_mcp_server();
}

/// The app leaving takes the server with it: `stop_mcp_server` (what the desktop calls on the
/// way out) stops a listening child and waits for it.
#[test]
fn leaving_stops_the_server() {
    let app = App::start();
    app.publish();
    let engine = app.state.0.clone();
    engine.attach_mcp_server(McpLaunch {
        program: env!("CARGO_BIN_EXE_lodestash-mcp").into(),
        args: Vec::new(),
        env: vec![
            ("LODESTASH_ENGINE_JSON".into(), app.handshake.clone().into()),
            ("LODESTASH_APP".into(), app.no_app().into()),
        ],
    });
    let port = free_port();
    switch(&engine, true, port);
    until("listening", || state(&engine) == McpServerState::Listening);
    engine.stop_mcp_server();
    assert!(
        TcpListener::bind(("127.0.0.1", port)).is_ok(),
        "the server still holds its port after the app left"
    );
    // Nothing starts it again.
    switch(&engine, false, port);
    switch(&engine, true, port);
    std::thread::sleep(Duration::from_millis(300));
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
}
