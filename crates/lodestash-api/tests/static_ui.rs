//! The app serves its own UI (v2 plan Task 3.5): outside `/v1` authentication, inside the request
//! checks, with the CSP; a client-side route is `index.html`; a path names only files under the
//! UI's root. Also here: what an agent reads of the status (paths redacted), and the activity
//! `--background` measures idleness by.

mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use common::{get_req, send, sign_in, Fixture, HOST};
use lodestash_api::{ServerState, UiSource};
use tower::ServiceExt;

/// A UI build in `<dir>/dist`, and a secret beside it that no path may reach.
fn with_ui(f: &Fixture) {
    let dist = f.dir.path().join("dist");
    std::fs::create_dir_all(dist.join("assets")).unwrap();
    std::fs::write(dist.join("index.html"), "<!doctype html><title>ui</title>").unwrap();
    std::fs::write(dist.join("assets").join("app.js"), "export {};").unwrap();
    std::fs::write(f.dir.path().join("secret.txt"), "do not serve").unwrap();
    f.state.set_ui(UiSource::Dir(dist));
}

async fn fetch(f: &Fixture, uri: &str, host: &str) -> (StatusCode, axum::http::HeaderMap, String) {
    let res = f
        .app()
        .oneshot(
            Request::get(uri)
                .header(header::HOST, host)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn the_ui_is_served_without_a_credential_with_its_csp() {
    let f = Fixture::empty();
    with_ui(&f);

    let (s, h, body) = fetch(&f, "/", HOST).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("<title>ui</title>"));
    assert_eq!(h[header::CONTENT_TYPE], "text/html; charset=utf-8");
    let csp = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    for rule in [
        "default-src 'self'",
        "script-src 'self'",
        "object-src 'none'",
        "frame-ancestors 'none'",
    ] {
        assert!(csp.contains(rule), "{rule} missing from {csp}");
    }
    assert!(
        !csp.contains("unsafe-eval") && !csp.contains("http"),
        "{csp}"
    );
    assert_eq!(h[header::CACHE_CONTROL], "no-cache");

    let (s, h, body) = fetch(&f, "/assets/app.js", HOST).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, "export {};");
    assert_eq!(h[header::CONTENT_TYPE], "text/javascript; charset=utf-8");
    assert!(h[header::CACHE_CONTROL]
        .to_str()
        .unwrap()
        .contains("immutable"));
}

/// The request checks still apply: a rebinding page's `Host` is `421` for the UI too.
#[tokio::test]
async fn the_ui_answers_only_requests_addressed_to_it() {
    let f = Fixture::empty();
    with_ui(&f);
    let (s, _, _) = fetch(&f, "/", "evil.test:51731").await;
    assert_eq!(s, StatusCode::MISDIRECTED_REQUEST);
}

/// A client-side route is `index.html`; a missing file is `404`; a path that would leave the UI's
/// root names nothing.
#[tokio::test]
async fn routes_fall_back_to_index_and_paths_stay_under_the_root() {
    let f = Fixture::empty();
    with_ui(&f);
    for route in ["/library", "/settings/agents", "/library/"] {
        let (s, _, body) = fetch(&f, route, HOST).await;
        assert_eq!(s, StatusCode::OK, "{route}");
        assert!(body.contains("<title>ui</title>"), "{route}");
    }
    let (s, _, _) = fetch(&f, "/assets/gone.js", HOST).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    for hostile in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/assets/..%2f..%2fsecret.txt",
        "/..%5csecret.txt",
    ] {
        let (s, _, body) = fetch(&f, hostile, HOST).await;
        assert_ne!(s, StatusCode::OK, "{hostile}");
        assert!(
            !body.contains("do not serve"),
            "{hostile} reached the secret"
        );
    }
}

/// Signing in lands on the UI; a `/v1` path no route has is `401` without a credential and `404`
/// with one — the UI's fallback never answers under `/v1`.
#[tokio::test]
async fn session_lands_on_the_ui_and_v1_stays_behind_the_check() {
    let f = Fixture::empty();
    with_ui(&f);
    let cookie = sign_in(&f).await;
    let res = f
        .app()
        .oneshot(
            Request::get("/")
                .header(header::HOST, HOST)
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let (s, b) = send(f.app(), get_req("/v1/no-such-thing", None, None)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "{b}");
    let (s, b) = send(
        f.app(),
        get_req("/v1/no-such-thing", Some(&f.token()), None),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b["error"]["code"], "not_found");
}

/// With no UI built, the server says so rather than serving a blank page.
#[tokio::test]
async fn a_build_without_a_ui_says_so() {
    let f = Fixture::empty();
    f.state.set_ui(UiSource::Dir(f.dir.path().join("no-dist")));
    let (s, _, body) = fetch(&f, "/", HOST).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("no web UI"), "{body}");
}

/// The person reads where their unreadable config was set aside; an agent reads only its file
/// name — the path carries the home directory.
#[tokio::test]
async fn an_agent_reads_the_status_without_paths() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = lodestash_engine::EngineConfig::under(dir.path());
    std::fs::create_dir_all(&cfg.config_dir).unwrap();
    std::fs::write(cfg.config_path(), b"{ not json").unwrap();
    let engine = lodestash_engine::Engine::start_with(
        cfg.clone(),
        lodestash_engine::appraise::Models::fixed(None, None),
    );
    engine.wait_settled(lodestash_engine::START_UP_BOUND);
    let state = Arc::new(ServerState::new(engine.clone()));
    state.bind_port(common::PORT);
    let app = || lodestash_api::router(state.clone());

    let (s, agent) = send(app(), get_req("/v1/status", Some(state.token()), None)).await;
    assert_eq!(s, StatusCode::OK);
    let recovered = agent["config_recovered"].as_str().expect("set aside");
    assert!(recovered.starts_with("config.json.corrupt-"), "{agent}");
    assert!(!recovered.contains(['/', '\\']), "{agent}");

    let code = state.mint_ui_code();
    let res = app()
        .oneshot(
            Request::get(format!("/session?code={code}"))
                .header(header::HOST, HOST)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = res.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let (_, person) = send(
        app(),
        common::ui(axum::http::Method::GET, "/v1/status", &cookie, None, None),
    )
    .await;
    let full = person["config_recovered"].as_str().unwrap();
    assert!(
        std::path::Path::new(full).starts_with(&cfg.config_dir),
        "{person}"
    );
}

/// `--background` measures idleness by this: nothing in flight and how long since the last request
/// ended; an open event stream counts as a request for as long as it is open.
#[tokio::test]
async fn an_open_event_stream_is_activity() {
    let f = Fixture::empty();
    let (s, _) = f.get("/v1/server-info").await;
    assert_eq!(s, StatusCode::OK);
    assert!(f.state.idle_for().is_some(), "idle after a request ended");

    let feed = f
        .app()
        .oneshot(get_req("/v1/events", Some(&f.token()), None))
        .await
        .unwrap();
    assert_eq!(feed.status(), StatusCode::OK);
    assert_eq!(f.state.idle_for(), None, "an open stream is activity");
    drop(feed);
    // The stream's task notices the client went away on its next event; the response — the
    // only holder of the activity now — is already gone.
    let deadline = std::time::Instant::now() + common::SETTLE;
    while f.state.idle_for().is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "the closed stream stayed active"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}
