//! `lodestash-mcp --http` as a client sees it: the built binary on an ephemeral loopback port,
//! forwarding to today's `/v1` router on a temp catalog through a temp `engine.json`. The tools
//! are stdio's, the app answers them, and the process leaves when its stdin closes. The door's
//! refusals (Host, Origin, token, size, versions) are `src/http.rs`'s in-process tests.

mod common;

use std::time::{Duration, Instant};

use common::http_mcp::{HttpMcp, TOKEN};
use common::{App, Mcp, STEP};
use serde_json::{json, Value};

fn names(list: &Value) -> Vec<String> {
    let mut names: Vec<String> = list["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("no tools: {list}"))
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    names
}

/// Same tools as stdio, answered by the app; `get_server_info` names the transport; no session.
#[test]
fn over_http_the_tools_are_stdios_and_the_app_answers_them() {
    let app = App::start();
    app.publish();
    let http = HttpMcp::spawn(&app.handshake, &app.no_app(), Some(TOKEN))
        .unwrap_or_else(|_| panic!("the server did not print its endpoint"));

    let init = http.request(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "http e2e", "version": "0"}}),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25", "{init}");
    assert_eq!(init["result"]["serverInfo"]["name"], "lodestash");

    let over_http = names(&http.request(2, "tools/list", json!({}))["result"]);
    let mut stdio = Mcp::spawn(&app.handshake, &app.no_app());
    stdio.initialize();
    let over_stdio = names(&stdio.request("tools/list", json!({}))["result"]);
    assert_eq!(over_http, over_stdio, "one catalog, two transports");
    assert!(stdio.close().success());

    let found = http.request(
        3,
        "tools/call",
        json!({"name": "search_assets", "arguments": {"query": "mossy"}}),
    );
    let results = &found["result"]["structuredContent"]["results"];
    assert!(
        results
            .as_array()
            .is_some_and(|r| r.iter().any(|a| a["id"] == app.asset)),
        "the app's answer: {found}"
    );

    let info = http.request(
        4,
        "tools/call",
        json!({"name": "get_server_info", "arguments": {}}),
    );
    let mcp = &info["result"]["structuredContent"]["mcp"];
    assert_eq!(mcp["transport"], "http", "{info}");
    assert_eq!(mcp["port"], app.port, "forwarded to the app's port: {info}");

    let left = http.close_and_time_exit();
    assert!(left.is_some(), "the server outlived its stdin");
}

/// No token, or a weak one: the process exits with an error and prints no endpoint — nothing was
/// bound to print.
#[test]
fn refuses_to_start_without_a_strong_token() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    let app = dir.path().join("no-such-app.exe");
    for token in [
        None,
        Some("short"),
        Some("has a space in it, so it is not a token"),
    ] {
        match HttpMcp::spawn(&handshake, &app, token) {
            Ok(_) => panic!("started with token {token:?}"),
            Err(mut child) => {
                let until = Instant::now() + STEP;
                let status = loop {
                    if let Some(status) = child.try_wait().unwrap() {
                        break status;
                    }
                    assert!(Instant::now() < until, "still running with token {token:?}");
                    std::thread::sleep(Duration::from_millis(20));
                };
                assert_eq!(status.code(), Some(2), "token {token:?}");
            }
        }
    }
}
