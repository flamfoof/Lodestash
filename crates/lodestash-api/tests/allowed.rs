//! ALLOWED ACTIONS (UI-SPEC §11.5) over HTTP: the person's switches (`list_agent_tools`,
//! `set_agent_tool`) and the gate every agent caller meets. The MCP transports forward to these
//! routes; `lodestash-mcp/tests/allowed.rs` drives the same switches through stdio and HTTP.

mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::{send, sign_in, ui, Fixture, HOST, ORIGIN};
use serde_json::{json, Value};

/// A bearer-token request with any method and an optional JSON body.
fn bearer(method: Method, uri: &str, token: &str, body: Option<Value>) -> Request<Body> {
    let b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    }
}

/// A PUT as the UI makes it, with a raw body (so a test can send what `json!` cannot build).
fn ui_put_raw(uri: &str, cookie: &str, body: &str) -> Request<Body> {
    Request::put(uri)
        .header(header::HOST, HOST)
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn tool<'a>(tools: &'a Value, name: &str) -> &'a Value {
    tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == name)
        .unwrap_or_else(|| panic!("no row for {name}: {tools}"))
}

/// The person reads every tool (all on by default), switches one off — every agent call to it is
/// `403 tool_disabled` from the next request while its neighbours still answer — and on again.
#[tokio::test]
async fn the_person_switches_a_tool_and_the_agent_gate_follows() {
    let f = Fixture::empty();
    let cookie = sign_in(&f).await;
    let (st, tools) = send(
        f.app(),
        ui(Method::GET, "/v1/settings/mcp/tools", &cookie, None, None),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{tools}");
    let rows = tools["tools"].as_array().unwrap();
    assert_eq!(rows.len(), lodestash_api::agent_tool_names().count());
    assert!(rows.iter().all(|t| t["enabled"] == true), "default all on");
    assert_eq!(tool(&tools, "get_server_info")["effect"], "read");

    let (st, answer) = send(
        f.app(),
        ui(
            Method::PUT,
            "/v1/settings/mcp/tools/get_server_info",
            &cookie,
            Some(ORIGIN),
            Some(json!({ "enabled": false })),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{answer}");
    assert_eq!(tool(&answer, "get_server_info")["enabled"], false);
    let (st, b) = f.get("/v1/server-info").await;
    assert_eq!(
        (st, b["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("tool_disabled"))
    );
    assert_eq!(
        f.get("/v1/search?q=x").await.0,
        StatusCode::OK,
        "neighbours answer"
    );
    let (_, settings) = send(
        f.app(),
        ui(Method::GET, "/v1/settings", &cookie, None, None),
    )
    .await;
    assert_eq!(settings["mcp_disabled_tools"], json!(["get_server_info"]));

    let (st, _) = send(
        f.app(),
        ui(
            Method::PUT,
            "/v1/settings/mcp/tools/get_server_info",
            &cookie,
            Some(ORIGIN),
            Some(json!({ "enabled": true })),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(f.get("/v1/server-info").await.0, StatusCode::OK, "on again");
}

/// A bearer caller can neither read nor flip a switch — not through the switch's own route, nor
/// through a whole Settings write, nor with the tool's name spelled another way — and nothing it
/// sends is saved. Switched off stays off.
#[tokio::test]
async fn an_agent_cannot_switch_a_tool() {
    let f = Fixture::empty();
    f.disable(&["export_asset"]);
    let token = f.token();
    let attempts: Vec<(Method, &str, Option<Value>)> = vec![
        (Method::GET, "/v1/settings/mcp/tools", None),
        (
            Method::PUT,
            "/v1/settings/mcp/tools/export_asset",
            Some(json!({ "enabled": true })),
        ),
        (
            Method::PUT,
            "/v1/settings/mcp/tools/export%5Fasset",
            Some(json!({ "enabled": true })),
        ),
        (
            Method::PUT,
            "/v1/settings/mcp/tools/search_assets",
            Some(json!({ "enabled": false })),
        ),
        (
            Method::PUT,
            "/v1/settings",
            Some({
                let mut s = serde_json::to_value(f.engine.config_store().settings()).unwrap();
                s["mcp_disabled_tools"] = json!([]);
                s
            }),
        ),
    ];
    for (method, uri, body) in attempts {
        let (st, b) = send(f.app(), bearer(method.clone(), uri, &token, body)).await;
        assert_eq!(
            (st, b["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("denied")),
            "{method} {uri}: {b}"
        );
    }
    // Other methods on the switch's route are no way in either.
    for method in [Method::POST, Method::DELETE, Method::PATCH] {
        let (st, _) = send(
            f.app(),
            bearer(
                method.clone(),
                "/v1/settings/mcp/tools/export_asset",
                &token,
                Some(json!({ "enabled": true })),
            ),
        )
        .await;
        assert!(
            st.is_client_error() && st != StatusCode::OK,
            "{method}: {st}"
        );
    }
    let saved = f.cfg.open_config().get().mcp_disabled_tools;
    assert_eq!(saved, ["export_asset"], "nothing an agent sent was saved");
    assert!(f.engine.agent_tool_enabled("search_assets"));
    let (st, b) = f
        .post("/v1/export", json!({ "asset_ids": [1], "dest": "x" }))
        .await;
    assert_eq!(
        (st, b["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("tool_disabled")),
        "still off"
    );
}

/// The switch reads its tool from the path, decoded, exactly once: a body naming another tool, a
/// repeated key or an encoded name never switches a tool the person did not name, and the gate
/// then refuses exactly the tool that was switched.
#[tokio::test]
async fn a_switch_names_one_tool_however_the_request_is_spelled() {
    let f = Fixture::empty();
    let cookie = sign_in(&f).await;

    // The path wins over the body's `name`.
    let (st, b) = send(
        f.app(),
        ui_put_raw(
            "/v1/settings/mcp/tools/get_server_info",
            &cookie,
            r#"{"name": "search_assets", "enabled": false}"#,
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(tool(&b, "get_server_info")["enabled"], false);
    assert_eq!(tool(&b, "search_assets")["enabled"], true);
    assert_eq!(f.get("/v1/search?q=x").await.0, StatusCode::OK);
    assert_eq!(f.get("/v1/server-info").await.0, StatusCode::FORBIDDEN);

    // A repeated key is read once, as JSON reads it: the last.
    let (st, b) = send(
        f.app(),
        ui_put_raw(
            "/v1/settings/mcp/tools/get_server_info",
            &cookie,
            r#"{"enabled": false, "enabled": true}"#,
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(tool(&b, "get_server_info")["enabled"], true);
    assert_eq!(f.get("/v1/server-info").await.0, StatusCode::OK);

    // An encoded name is the name it decodes to — and the gate refuses that same tool.
    let (st, b) = send(
        f.app(),
        ui_put_raw(
            "/v1/settings/mcp/tools/semantic%5Fsearch",
            &cookie,
            r#"{"enabled": false}"#,
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(tool(&b, "semantic_search")["enabled"], false);
    let (st, b) = f.get("/v1/search?m%6Fde=%61i&q=x").await;
    assert_eq!(b["error"]["code"], "tool_disabled", "{st}");

    // A name that is not exactly a tool switches nothing; an absent `enabled` is no answer.
    for (uri, body) in [
        (
            "/v1/settings/mcp/tools/Semantic_Search",
            r#"{"enabled": true}"#,
        ),
        (
            "/v1/settings/mcp/tools/semantic_search%20",
            r#"{"enabled": true}"#,
        ),
        (
            "/v1/settings/mcp/tools/update_settings",
            r#"{"enabled": false}"#,
        ),
        ("/v1/settings/mcp/tools/semantic_search", r#"{}"#),
        (
            "/v1/settings/mcp/tools/semantic_search",
            r#"{"enabled": "true"}"#,
        ),
        (
            "/v1/settings/mcp/tools/semantic_search",
            r#"{"enabled": true, "also": "export_asset"}"#,
        ),
    ] {
        let (st, b) = send(f.app(), ui_put_raw(uri, &cookie, body)).await;
        assert!(st.is_client_error(), "{uri} {body}: {st} {b}");
    }
    assert_eq!(
        f.cfg.open_config().get().mcp_disabled_tools,
        ["semantic_search"]
    );
}

/// A switched-off tool is not reachable by another spelling of its route: a trailing or doubled
/// slash, an encoded or upper-case segment, dot segments, a parameter naming another tool, or a
/// method override header. None of them is a `200` with the tool's answer.
#[tokio::test]
async fn a_disabled_tool_has_no_other_spelling() {
    let f = Fixture::empty();
    f.disable(&["get_server_info"]);
    let token = f.token();
    for uri in [
        "/v1/server-info",
        "/v1/server-info/",
        "/v1//server-info",
        "/v1/server%2Dinfo",
        "/v1/%73erver-info",
        "/v1/Server-Info",
        "/V1/server-info",
        "/v1/./server-info",
        "/v1/x/../server-info",
        "/v1/server-info;x",
        "/v1/server-info%00",
        "/v1/server-info?name=search_assets",
        "/v1/server-info?tool=search_assets&tool=get_server_info",
        "/v1/server-info?mode=ai",
    ] {
        let (st, b) = send(f.app(), bearer(Method::GET, uri, &token, None)).await;
        // A path outside `/v1/` may be the UI's own page (the static fallback, when a web build
        // is present) — a 200, but never a JSON answer.
        assert!(st != StatusCode::OK || !b.is_object(), "{uri}: {st} {b}");
        assert!(b.get("enabled_tools").is_none(), "{uri} answered: {b}");
    }
    for header_name in ["x-http-method-override", "x-method-override"] {
        let req = Request::post("/v1/server-info")
            .header(header::HOST, HOST)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header_name, "GET")
            .body(Body::empty())
            .unwrap();
        let (st, b) = send(f.app(), req).await;
        assert_ne!(st, StatusCode::OK, "{header_name}: {b}");
    }
}
