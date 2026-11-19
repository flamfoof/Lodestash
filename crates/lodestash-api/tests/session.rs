//! Two kinds of caller (v2 plan Task 3.2): an agent with the bearer token, the person with the UI's
//! session cookie — and the checks every request passes before either (ADR-0024).

mod common;

use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::{send, Fixture, HOST, ORIGIN};
use serde_json::{json, Value};

/// Redeem a fresh code; the session cookie (`name=value`) the server set.
async fn sign_in(f: &Fixture) -> String {
    let code = f.state.mint_ui_code();
    let res = tower::ServiceExt::oneshot(
        f.app(),
        Request::get(format!("/session?code={code}"))
            .header(header::HOST, HOST)
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers()[header::LOCATION], "/");
    let set = res.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_string();
    let attributes: Vec<&str> = set.split("; ").skip(1).collect();
    assert_eq!(
        attributes,
        ["HttpOnly", "SameSite=Strict", "Path=/"],
        "{set}"
    );
    set.split("; ").next().unwrap().to_string()
}

/// A request as the UI makes it: the cookie, and an `Origin` when given.
fn ui(
    method: Method,
    uri: &str,
    cookie: &str,
    origin: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST)
        .header(header::COOKIE, cookie);
    if let Some(o) = origin {
        b = b.header(header::ORIGIN, o);
    }
    match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    }
}

/// `Host` must be `127.0.0.1:<port>` or `localhost:<port>`: anything else — another name that
/// resolves here (DNS rebinding), another port, none at all — is `421`, with the envelope.
#[tokio::test]
async fn a_request_addressed_to_another_host_is_421() {
    let f = Fixture::empty();
    let token = f.token();
    for host in [
        Some("evil.test:51731"),
        Some("127.0.0.1:1"),
        Some("localhost.evil.test:51731"),
        Some("[::1]:51731"),
        Some("127.0.0.1"),
        None,
    ] {
        let mut b = Request::get("/v1/server-info")
            .header(header::AUTHORIZATION, format!("Bearer {token}"));
        if let Some(h) = host {
            b = b.header(header::HOST, h);
        }
        let (s, body) = send(f.app(), b.body(Body::empty()).unwrap()).await;
        assert_eq!(s, StatusCode::MISDIRECTED_REQUEST, "{host:?}");
        assert_eq!(body["error"]["code"], "misdirected_request");
    }
    for host in ["127.0.0.1:51731", "localhost:51731", "LOCALHOST:51731"] {
        let req = Request::get("/v1/server-info")
            .header(header::HOST, host)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(f.app(), req).await.0, StatusCode::OK, "{host}");
    }
    // The sign-in route is checked too.
    let code = f.state.mint_ui_code();
    let req = Request::get(format!("/session?code={code}"))
        .header(header::HOST, "evil.test:51731")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(f.app(), req).await.0, StatusCode::MISDIRECTED_REQUEST);
}

/// A state served on no port answers nothing: the `Host` check has nothing to match.
#[tokio::test]
async fn a_state_with_no_port_answers_nothing() {
    let f = Fixture::empty();
    let unbound = std::sync::Arc::new(lodestash_api::ServerState::new(f.engine.clone()));
    let req = Request::get("/v1/server-info")
        .header(header::HOST, HOST)
        .header(header::AUTHORIZATION, format!("Bearer {}", unbound.token()))
        .body(Body::empty())
        .unwrap();
    let (s, _) = send(lodestash_api::router(unbound), req).await;
    assert_eq!(s, StatusCode::MISDIRECTED_REQUEST);
}

/// With the cookie: a GET needs no `Origin`; a write needs this server's own — a cross-origin
/// POST is `403`, and so is one that names no origin at all.
#[tokio::test]
async fn a_cross_origin_or_originless_write_with_the_cookie_is_403() {
    let f = Fixture::empty();
    let cookie = sign_in(&f).await;
    let (s, _) = send(
        f.app(),
        ui(Method::GET, "/v1/server-info", &cookie, None, None),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "a GET with the cookie");

    let write = |origin: Option<&'static str>| {
        ui(
            Method::POST,
            "/v1/status/dismiss-config-recovered",
            &cookie,
            origin,
            None,
        )
    };
    for origin in [
        Some("http://evil.test"),
        Some("http://localhost:51731"),
        Some("null"),
        None,
    ] {
        let (s, body) = send(f.app(), write(origin)).await;
        assert_eq!(
            (s, body["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("forbidden_origin")),
            "{origin:?}"
        );
    }
    let (s, body) = send(f.app(), write(Some(ORIGIN))).await;
    assert_eq!(s, StatusCode::OK, "same origin: {body}");
    assert_eq!(body["state"], "ready", "{body}");
}

/// The UI's own operations are the person's: the bearer token is refused one (`403 denied`), and
/// the cookie is not.
#[tokio::test]
async fn a_bearer_caller_is_refused_a_ui_operation() {
    let f = Fixture::empty();
    let (s, body) = f
        .post("/v1/status/dismiss-config-recovered", json!({}))
        .await;
    assert_eq!(
        (s, body["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("denied"))
    );
    let cookie = sign_in(&f).await;
    let (s, _) = send(
        f.app(),
        ui(
            Method::POST,
            "/v1/status/dismiss-config-recovered",
            &cookie,
            Some(ORIGIN),
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

/// A code works once and for a minute: a reused or expired code is `401`, and no cookie is set.
#[tokio::test]
async fn a_reused_or_expired_code_is_401() {
    let f = Fixture::empty();
    let exchange = |code: String| {
        Request::get(format!("/session?code={code}"))
            .header(header::HOST, HOST)
            .body(Body::empty())
            .unwrap()
    };
    let code = f.state.mint_ui_code();
    let res = tower::ServiceExt::oneshot(f.app(), exchange(code.clone()))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);

    let stale = f.state.mint_ui_code_valid_for(Duration::ZERO);
    for code in [code, stale, "guessed".to_string(), String::new()] {
        let res = tower::ServiceExt::oneshot(f.app(), exchange(code.clone()))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{code:?}");
        assert!(res.headers().get(header::SET_COOKIE).is_none());
        let body: Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), 1 << 16)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["error"]["code"], "unauthorized");
    }
    let req = Request::get("/session")
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send(f.app(), req).await.0,
        StatusCode::UNAUTHORIZED,
        "no code"
    );
}

/// No credentials — or a cookie the server never issued, or a wrong bearer beside a good cookie —
/// is `401` with the envelope, on a route and off one.
#[tokio::test]
async fn no_credentials_is_401_with_the_envelope() {
    let f = Fixture::empty();
    let cookie = sign_in(&f).await;
    let bare = |uri: &str| {
        Request::get(uri)
            .header(header::HOST, HOST)
            .body(Body::empty())
            .unwrap()
    };
    let wrong_bearer = Request::get("/v1/server-info")
        .header(header::HOST, HOST)
        .header(header::COOKIE, &cookie)
        .header(header::AUTHORIZATION, "Bearer nope")
        .body(Body::empty())
        .unwrap();
    for req in [
        bare("/v1/server-info"),
        bare("/v1/no-such-route"),
        ui(
            Method::GET,
            "/v1/server-info",
            "lodestash_session=forged",
            None,
            None,
        ),
        wrong_bearer,
    ] {
        let uri = req.uri().clone();
        let (s, body) = send(f.app(), req).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
        assert!(body["error"]["message"].is_string() && body["error"]["detail"].is_string());
    }
}

/// The person is not an agent: no tool switch applies to them, and their gated operation runs
/// rather than waiting for an approval they would have to give themselves.
#[tokio::test]
async fn the_person_passes_no_agent_gate() {
    let f = Fixture::new(|cat, root| {
        let lib = root.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("a.png"), b"x").unwrap();
        let src = cat
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        cat.record_crawl(src, None, &[common::rec("a.png", "image")])
            .unwrap();
    });
    f.allow_only(&[]);
    let cookie = sign_in(&f).await;
    let (s, _) = send(
        f.app(),
        ui(Method::GET, "/v1/server-info", &cookie, None, None),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "every tool is off for agents, not for the person"
    );
    let (s, b) = send(
        f.app(),
        ui(Method::GET, "/v1/assets/1/file", &cookie, None, None),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "bytes are not released to agents, but are the person's: {b}"
    );

    let dest = f.dir.path().join("out");
    let (s, started) = send(
        f.app(),
        ui(
            Method::POST,
            "/v1/export",
            &cookie,
            Some(ORIGIN),
            Some(json!({ "asset_ids": [1], "dest_path": dest.to_string_lossy() })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{started}");
    assert_ne!(started["state"], "awaiting_approval");
    let done = f.settle(started["job_id"].as_str().unwrap()).await;
    assert_eq!(done["state"], "done", "{done}");
    assert!(dest.join("a.png").exists());
    let job = f
        .engine
        .jobs()
        .get(started["job_id"].as_str().unwrap())
        .unwrap();
    assert_eq!(job.origin, lodestash_engine::Origin::User);
}
