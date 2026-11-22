//! ALLOWED ACTIONS (UI-SPEC §11.5) as a host meets them: the built `lodestash-mcp`, over stdio and
//! over `--http`, forwarding to today's `/v1` router on a temp catalog. The person's switch —
//! `set_agent_tool` on the app's engine, as the Settings card calls it — decides what both
//! transports may call; a switched-off tool stays listed and answers `tool_disabled`
//! (MCP-AND-ENGINES §2); an agent has no way to flip a switch; and no spelling of a call reaches a
//! tool that is off.

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;

use common::http_mcp::HttpMcp;
use common::{text_json, App, Mcp, STEP};
use lodestash_protocol::dto::SetAgentToolArgs;
use lodestash_protocol::{Caller, Operations};
use serde_json::{json, Value};

/// The person flips `name` at the app, as the Settings card does.
fn switch(app: &App, name: &str, enabled: bool) {
    app.state
        .0
        .set_agent_tool(
            &Caller::Ui,
            SetAgentToolArgs {
                name: name.into(),
                enabled,
            },
        )
        .expect("the person switches a tool");
}

/// Both transports, initialized, against `app`.
fn hosts(app: &App) -> (Mcp, HttpMcp) {
    app.publish();
    let mut stdio = Mcp::spawn(&app.handshake, &app.no_app());
    stdio.initialize();
    let http = HttpMcp::spawn(&app.handshake, &app.no_app(), Some(common::http_mcp::TOKEN))
        .unwrap_or_else(|_| panic!("the HTTP server did not print its endpoint"));
    http.request(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "allowed", "version": "0"}}),
    );
    (stdio, http)
}

/// `tools/call` on both transports: each one's JSON-RPC reply, stdio's first.
fn call_both(stdio: &mut Mcp, http: &HttpMcp, tool: &str, arguments: Value) -> [Value; 2] {
    let params = json!({"name": tool, "arguments": arguments});
    [
        stdio.request("tools/call", params.clone()),
        http.request(7, "tools/call", params),
    ]
}

/// The error code of a tool result that is `isError`, or `None` for an answer.
fn refused(reply: &Value) -> Option<String> {
    let result = &reply["result"];
    assert!(reply["error"].is_null(), "a protocol error: {reply}");
    (result["isError"] == true).then(|| {
        text_json(result)["error"]["code"]
            .as_str()
            .unwrap_or("")
            .to_string()
    })
}

fn tool_names(reply: &Value) -> Vec<String> {
    reply["result"]["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("no tools: {reply}"))
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

/// Did a reply carry `get_server_info`'s answer?
fn is_server_info(reply: &Value) -> bool {
    let text = reply.to_string();
    text.contains("enabled_tools") || text.contains("catalog_id")
}

/// A switched-off tool is refused on both transports while its neighbours answer, and answers
/// again once switched on — each from the next call, with no restart of either server.
#[test]
fn a_switched_off_tool_is_refused_over_stdio_and_http_and_answers_when_on() {
    let app = App::start();
    let (mut stdio, http) = hosts(&app);
    for reply in call_both(&mut stdio, &http, "get_server_info", json!({})) {
        assert_eq!(refused(&reply), None, "on by default: {reply}");
    }

    switch(&app, "get_server_info", false);
    for reply in call_both(&mut stdio, &http, "get_server_info", json!({})) {
        assert_eq!(refused(&reply).as_deref(), Some("tool_disabled"), "{reply}");
        assert!(!is_server_info(&reply), "{reply}");
    }
    for reply in call_both(
        &mut stdio,
        &http,
        "search_assets",
        json!({"query": "mossy"}),
    ) {
        assert_eq!(refused(&reply), None, "a neighbour still answers: {reply}");
    }
    // Still listed: the list is the catalog's, and a host that cached it is told why at the call.
    let listed = [
        stdio.request("tools/list", json!({})),
        http.request(8, "tools/list", json!({})),
    ];
    for reply in &listed {
        assert!(
            tool_names(reply).iter().any(|n| n == "get_server_info"),
            "{reply}"
        );
    }

    switch(&app, "get_server_info", true);
    for reply in call_both(&mut stdio, &http, "get_server_info", json!({})) {
        assert_eq!(refused(&reply), None, "on again: {reply}");
        assert!(is_server_info(&reply));
    }
    assert!(stdio.close().success());
}

/// The switches are the person's: no MCP tool reads or flips them (they are not listed, and a
/// call is a protocol error on both transports), and the token the MCP server forwards with is
/// refused by the switch's REST route. Nothing an agent sent is saved.
#[test]
fn an_agent_cannot_switch_a_tool_over_either_transport() {
    let app = App::start();
    switch(&app, "export_asset", false);
    let (mut stdio, http) = hosts(&app);

    let listed = tool_names(&stdio.request("tools/list", json!({})));
    for name in [
        "set_agent_tool",
        "list_agent_tools",
        "update_settings",
        "get_settings",
    ] {
        assert!(!listed.iter().any(|n| n == name), "{name} is a tool");
    }
    let attempts = [
        (
            "set_agent_tool",
            json!({"name": "export_asset", "enabled": true}),
        ),
        ("list_agent_tools", json!({})),
        ("update_settings", json!({"mcp_disabled_tools": []})),
    ];
    for (tool, arguments) in attempts {
        let params = json!({"name": tool, "arguments": arguments});
        let over_stdio = stdio.request("tools/call", params.clone());
        assert!(over_stdio["error"].is_object(), "{tool}: {over_stdio}");
        let over_http = http.request(9, "tools/call", params);
        assert!(over_http["error"].is_object(), "{tool}: {over_http}");
    }

    // The app's bearer token — what the MCP server holds — at the switch's own route.
    let body = json!({"enabled": true}).to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", app.port)).unwrap();
    stream.set_read_timeout(Some(STEP)).unwrap();
    write!(
        stream,
        "PUT /v1/settings/mcp/tools/export_asset HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\
         Authorization: Bearer {}\r\nContent-Type: application/json\r\nConnection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        app.port,
        app.token,
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(answer.contains("\"denied\""), "{answer}");

    // A well-formed export, so the refusal is the gate's and not the input check's.
    let out = app.dir.path().join("out").to_string_lossy().into_owned();
    let export = json!({"asset_ids": [app.asset], "dest_path": out});
    let [over_stdio, over_http] = call_both(&mut stdio, &http, "export_asset", export);
    for reply in [over_stdio, over_http] {
        assert_eq!(
            refused(&reply).as_deref(),
            Some("tool_disabled"),
            "still off: {reply}"
        );
    }
    assert!(!app.state.0.agent_tool_enabled("export_asset"));
    assert!(stdio.close().success());
}

/// No spelling of a call reaches a tool that is off: arguments that would pick the other search
/// are dropped or decide nothing (the operation is the tool's, not the arguments'), a repeated
/// `name` in the call never yields the switched-off tool's answer, and an escaped name is the
/// tool it spells — refused like it.
#[test]
fn a_disabled_tool_is_not_reached_by_duplicated_or_encoded_arguments() {
    let app = App::start();
    let (mut stdio, http) = hosts(&app);

    // semantic_search off: asking for text mode does not turn it into the plain search.
    switch(&app, "semantic_search", false);
    for arguments in [
        json!({"query": "mossy"}),
        json!({"query": "mossy", "mode": "text"}),
        json!({"query": "mossy", "mode": ["text", "text"]}),
    ] {
        for reply in call_both(&mut stdio, &http, "semantic_search", arguments.clone()) {
            assert_eq!(
                refused(&reply).as_deref(),
                Some("tool_disabled"),
                "{arguments}: {reply}"
            );
        }
    }
    // search_assets off, semantic on: asking it for AI mode does not reach the semantic search,
    // and it is still the switched-off tool.
    switch(&app, "semantic_search", true);
    switch(&app, "search_assets", false);
    for arguments in [
        json!({"query": "mossy", "mode": "ai"}),
        json!({"query": "mossy", "mode": "%61i"}),
    ] {
        for reply in call_both(&mut stdio, &http, "search_assets", arguments.clone()) {
            assert_eq!(
                refused(&reply).as_deref(),
                Some("tool_disabled"),
                "{arguments}: {reply}"
            );
        }
    }

    // get_server_info off, search_assets on again: a call naming both, in either order.
    switch(&app, "search_assets", true);
    switch(&app, "get_server_info", false);
    let doubled = [
        r#"{"jsonrpc":"2.0","id":41,"method":"tools/call","params":{"name":"search_assets","arguments":{"query":"mossy"},"name":"get_server_info"}}"#,
        r#"{"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"get_server_info","arguments":{},"name":"search_assets"}}"#,
        r#"{"jsonrpc":"2.0","id":43,"method":"tools/call","params":{"name":"get_server_info","arguments":{}},"params":{"name":"search_assets","arguments":{"query":"mossy"}}}"#,
    ];
    for (id, line) in (41..).zip(doubled) {
        let replies = stdio.send_raw(line, id);
        assert!(!replies.is_empty(), "stdio dropped {line}");
        for reply in replies {
            assert!(!is_server_info(&reply), "stdio {line}: {reply}");
            if reply["result"]["isError"] == true {
                let code = text_json(&reply["result"])["error"]["code"].clone();
                assert_eq!(code, "tool_disabled", "stdio {line}: {reply}");
            }
        }
        let (status, reply) = http.request_raw("tools/call", line);
        let reply = reply.unwrap_or(Value::Null);
        assert!(!is_server_info(&reply), "http {status} {line}: {reply}");
    }

    // A JSON escape spells the same name: refused as that tool. A near-miss is no tool at all.
    let escaped = r#"{"jsonrpc":"2.0","id":44,"method":"tools/call","params":{"name":"get_server_info","arguments":{}}}"#
        .replace("get_server_info", &{
            // JSON's escape for `_`: a backslash (written as its code, 92), then u005f.
            let e = format!("{}u005f", char::from(92u8));
            format!("get{e}server{e}info")
        });
    assert!(!escaped.contains("get_server_info"), "{escaped}");
    let replies = stdio.send_raw(&escaped, 44);
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert_eq!(refused(&replies[0]).as_deref(), Some("tool_disabled"));
    let (_, reply) = http.request_raw("tools/call", &escaped);
    let reply = reply.expect("a JSON reply");
    assert_eq!(refused(&reply).as_deref(), Some("tool_disabled"), "{reply}");
    for name in ["get_server_info ", "Get_Server_Info", "get-server-info"] {
        let params = json!({"name": name, "arguments": {}});
        let over_stdio = stdio.request("tools/call", params.clone());
        assert!(over_stdio["error"].is_object(), "{name:?}: {over_stdio}");
        let over_http = http.request(45, "tools/call", params);
        assert!(over_http["error"].is_object(), "{name:?}: {over_http}");
    }
    assert!(stdio.close().success());
}
