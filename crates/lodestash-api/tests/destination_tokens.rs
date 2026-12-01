//! A token per agent destination over REST (ADR-0043; ENGINE-API §8.2): an agent that presents a
//! destination's own token beside the bearer is that destination, and gets its consent alone;
//! one with no such token is told apart from nobody and gets what every destination allows
//! (ADR-0032, unchanged). The tokens are the person's: made, shown, replaced and taken away by the
//! UI's session only; a destination removed takes its token with it; a token no longer held is
//! refused, never read as no token.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::{sign_in, ui, Fixture, HOST, ORIGIN};
use lodestash_protocol::dto::AgentDestination;
use serde_json::{json, Value};
use tower::ServiceExt;

const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];
const SOUND: &[u8] = b"RIFF not really a sound";

/// The test's credential store, standing for the OS one: it can be looked into.
#[derive(Clone, Default)]
struct Vault(Arc<Mutex<BTreeMap<String, String>>>);

impl lodestash_engine::secrets::SecretVault for Vault {
    fn load(&self, name: &str) -> Option<String> {
        self.0.lock().unwrap().get(name).cloned()
    }
    fn store(&self, name: &str, secret: &str) -> bool {
        self.0.lock().unwrap().insert(name.into(), secret.into());
        true
    }
    fn clear(&self, name: &str) {
        self.0.lock().unwrap().remove(name);
    }
}

impl Vault {
    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().keys().cloned().collect()
    }
}

fn seed(cat: &mut lodestash_core::catalog::Catalog, root: &std::path::Path) {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("dot.png"), PNG).unwrap();
    std::fs::write(lib.join("zap.wav"), SOUND).unwrap();
    let src = cat
        .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
        .unwrap();
    cat.record_crawl(
        src,
        None,
        &[
            common::rec("dot.png", "image"),
            common::rec("zap.wav", "audio"),
        ],
    )
    .unwrap();
}

fn destination(id: &str, name: &str, remote: bool, visual: bool, audio: bool) -> AgentDestination {
    AgentDestination {
        id: id.into(),
        name: name.into(),
        remote,
        visual_bytes: visual,
        audio_bytes: audio,
        carried_over: false,
        own_token: false,
    }
}

/// `method uri` as an agent: the bearer, and a destination's own token when given.
async fn agent(f: &Fixture, method: Method, uri: &str, own: Option<&str>) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST)
        .header(header::AUTHORIZATION, format!("Bearer {}", f.token()));
    if let Some(token) = own {
        b = b.header("X-Lodestash-Destination-Token", token);
    }
    let res = f
        .app()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = axum::body::to_bytes(res.into_body(), 1 << 24)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// The person's request: the cookie, the origin on a write.
async fn person(f: &Fixture, cookie: &str, method: Method, uri: &str) -> (StatusCode, Value) {
    let origin = (method != Method::GET).then_some(ORIGIN);
    common::send(f.app(), ui(method, uri, cookie, origin, None)).await
}

fn token_path(id: &str) -> String {
    format!("/v1/settings/mcp/destinations/{id}/token")
}

async fn make_token(f: &Fixture, cookie: &str, id: &str) -> String {
    let (status, body) = person(
        f,
        cookie,
        Method::POST,
        &format!("{}/regenerate", token_path(id)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = person(f, cookie, Method::POST, &token_path(id)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["token"].as_str().unwrap().to_string()
}

fn ids(f: &Fixture) -> (i64, i64) {
    let cat = lodestash_core::catalog::Catalog::open(&f.cfg.catalog).unwrap();
    let ids = cat.recent_asset_ids(10).unwrap();
    let rows = cat.asset_summaries(&ids).unwrap();
    let id = |name: &str| rows.iter().find(|r| r.name == name).unwrap().id;
    (id("dot.png"), id("zap.wav"))
}

/// Two hosts: Codex on this machine (pictures and sound) and a host the person marks remote
/// (pictures only). Without tokens of their own, every agent gets the intersection — no sound.
/// Codex given its own token gets sound; the remote host given one gets pictures and never sound;
/// the shared bearer alone still gets the intersection.
#[tokio::test]
async fn a_destinations_own_token_gets_that_destinations_consent() {
    let f = Fixture::new(seed);
    let vault = Vault::default();
    f.engine
        .set_destination_token_vault(Box::new(vault.clone()));
    f.set_destinations(vec![
        destination("d1", "Codex", false, true, true),
        destination("d2", "Cloud host", true, true, false),
    ]);
    let (png, wav) = ids(&f);
    let png_file = format!("/v1/assets/{png}/file");
    let wav_file = format!("/v1/assets/{wav}/file");

    let (status, body) = agent(&f, Method::GET, &wav_file, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["detail"]["missing_consent"], "remote_audio");

    let cookie = sign_in(&f).await;
    let codex = make_token(&f, &cookie, "d1").await;
    assert!(
        codex.starts_with("lode-dst-") && codex.len() == 73,
        "{codex}"
    );
    assert_eq!(vault.names(), ["d1"], "kept where the person's tokens rest");

    let (status, _) = agent(&f, Method::GET, &wav_file, Some(&codex)).await;
    assert_eq!(status, StatusCode::OK, "Codex, told apart, gets sound");
    let (status, info) = agent(&f, Method::GET, "/v1/server-info", Some(&codex)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["agent_destination"], "d1", "{info}");
    let (_, shared) = agent(&f, Method::GET, "/v1/server-info", None).await;
    assert!(shared.get("agent_destination").is_none(), "{shared}");
    let (status, _) = agent(&f, Method::GET, &wav_file, None).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the shared token is unchanged"
    );

    let cloud = make_token(&f, &cookie, "d2").await;
    assert_ne!(cloud, codex);
    let (status, _) = agent(&f, Method::GET, &png_file, Some(&cloud)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = agent(&f, Method::GET, &wav_file, Some(&cloud)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["detail"]["missing_consent"], "remote_audio");

    // Codex's consent narrowed to sound alone: its pictures go, whatever the others allow.
    f.set_destinations(vec![
        AgentDestination {
            own_token: true,
            ..destination("d1", "Codex", false, false, true)
        },
        AgentDestination {
            own_token: true,
            ..destination("d2", "Cloud host", true, true, false)
        },
    ]);
    let (status, body) = agent(&f, Method::GET, &png_file, Some(&codex)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["detail"]["missing_consent"], "visual_bytes");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("its agent destination"),
        "{body}"
    );
}

/// Taken away, replaced, or its destination removed: the old token is `401` — not read as an
/// agent with no token of its own — the shared bearer keeps working, and the entry is gone from
/// the credential store.
#[tokio::test]
async fn a_token_taken_away_or_replaced_is_refused_and_leaves_the_store() {
    let f = Fixture::new(seed);
    let vault = Vault::default();
    f.engine
        .set_destination_token_vault(Box::new(vault.clone()));
    f.set_destinations(vec![
        destination("d1", "Codex", false, true, true),
        destination("d2", "Claude Code", false, true, true),
    ]);
    let cookie = sign_in(&f).await;
    let first = make_token(&f, &cookie, "d1").await;
    let second = make_token(&f, &cookie, "d1").await;
    assert_ne!(first, second, "regenerated");
    let (status, body) = agent(&f, Method::GET, "/v1/server-info", Some(&first)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["code"], "unauthorized");
    assert!(!body.to_string().contains(&first), "never echoed");
    let (status, _) = agent(&f, Method::GET, "/v1/server-info", Some(&second)).await;
    assert_eq!(status, StatusCode::OK);

    let (status, settings) = person(&f, &cookie, Method::GET, "/v1/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["agent_destinations"][0]["own_token"], true);
    assert_eq!(settings["agent_destinations"][1]["own_token"], false);
    assert!(
        !settings.to_string().contains(&second),
        "Settings never carry a token"
    );

    // A Settings write can neither raise nor clear the flag.
    let mut wire = settings.clone();
    wire["agent_destinations"][0]["own_token"] = false.into();
    wire["agent_destinations"][1]["own_token"] = true.into();
    let (status, saved) = common::send(
        f.app(),
        ui(
            Method::PUT,
            "/v1/settings",
            &cookie,
            Some(ORIGIN),
            Some(wire),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["agent_destinations"][0]["own_token"], true);
    assert_eq!(saved["agent_destinations"][1]["own_token"], false);
    let (status, _) = agent(&f, Method::GET, "/v1/server-info", Some(&second)).await;
    assert_eq!(status, StatusCode::OK);

    // Taken away: refused, its entry cleared; the destination stays.
    let (status, body) = person(&f, &cookie, Method::DELETE, &token_path("d1")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = agent(&f, Method::GET, "/v1/server-info", Some(&second)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(vault.names().is_empty(), "{:?}", vault.names());
    let (status, body) = person(&f, &cookie, Method::POST, &token_path("d1")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "nothing to show: {body}");
    let (status, _) = agent(&f, Method::GET, "/v1/server-info", None).await;
    assert_eq!(status, StatusCode::OK, "the shared bearer keeps working");

    // Its destination removed: the token goes with it.
    let claude = make_token(&f, &cookie, "d2").await;
    assert_eq!(vault.names(), ["d2"]);
    let (_, mut settings) = person(&f, &cookie, Method::GET, "/v1/settings").await;
    settings["agent_destinations"] = json!([settings["agent_destinations"][0].clone()]);
    let (status, saved) = common::send(
        f.app(),
        ui(
            Method::PUT,
            "/v1/settings",
            &cookie,
            Some(ORIGIN),
            Some(settings),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, _) = agent(&f, Method::GET, "/v1/server-info", Some(&claude)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(vault.names().is_empty(), "{:?}", vault.names());

    // Re-added, the new destination gets a fresh id and no token: nothing is inherited.
    let (_, mut settings) = person(&f, &cookie, Method::GET, "/v1/settings").await;
    settings["agent_destinations"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "Claude Code", "own_token": true}));
    let (_, saved) = common::send(
        f.app(),
        ui(
            Method::PUT,
            "/v1/settings",
            &cookie,
            Some(ORIGIN),
            Some(settings),
        ),
    )
    .await;
    assert_eq!(
        saved["agent_destinations"][1]["own_token"], false,
        "{saved}"
    );
}

/// The tokens are the person's: an agent's bearer cannot make, show or take one away, and an
/// unknown destination, a token without the bearer, or the person's session with a token are
/// answered as what they are.
#[tokio::test]
async fn only_the_person_handles_the_tokens() {
    let f = Fixture::new(seed);
    f.set_destinations(vec![destination("d1", "Codex", false, true, true)]);
    for (method, uri) in [
        (Method::POST, token_path("d1")),
        (Method::POST, format!("{}/regenerate", token_path("d1"))),
        (Method::DELETE, token_path("d1")),
    ] {
        let (status, body) = agent(&f, method.clone(), &uri, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {body}");
        assert_eq!(body["error"]["code"], "denied");
    }
    let cookie = sign_in(&f).await;
    let own = make_token(&f, &cookie, "d1").await;
    // Not even as the destination it names.
    let (status, _) = agent(&f, Method::POST, &token_path("d1"), Some(&own)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = person(
        &f,
        &cookie,
        Method::POST,
        &format!("{}/regenerate", token_path("d9")),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // A destination's token alone is no credential: the bearer is still required.
    let res = f
        .app()
        .oneshot(
            Request::builder()
                .uri("/v1/server-info")
                .header(header::HOST, HOST)
                .header("X-Lodestash-Destination-Token", &own)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let res = f
        .app()
        .oneshot(
            Request::builder()
                .uri("/v1/server-info")
                .header(header::HOST, HOST)
                .header(header::AUTHORIZATION, format!("Bearer {own}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "not a bearer token");
}
