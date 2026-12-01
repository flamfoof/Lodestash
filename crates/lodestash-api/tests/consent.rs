//! Agent byte consent over REST (ADR-0032; ENGINE-API §8.2): the master switch, then per-modality
//! consent for each named destination, the most restrictive among them applied to every agent —
//! the engine cannot tell which destination is asking. Every byte path refuses without it, naming
//! the missing consent; the person is never refused; an agent can neither read nor change it.

mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::{sign_in, ui, Fixture, HOST, ORIGIN};
use lodestash_protocol::dto::AgentDestination;
use serde_json::{json, Value};
use tower::ServiceExt;

/// A 1×1 RGBA PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

const SOUND: &[u8] = b"RIFF not really a sound";

type Ids = std::collections::HashMap<String, i64>;

fn seed(cat: &mut lodestash_core::catalog::Catalog, root: &std::path::Path) {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("dot.png"), PNG).unwrap();
    std::fs::write(lib.join("zap.wav"), SOUND).unwrap();
    std::fs::write(lib.join("ball.mat"), b"material").unwrap();
    std::fs::write(lib.join("rock.fbx"), b"not really a model").unwrap();
    let src = cat
        .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
        .unwrap();
    cat.record_crawl(
        src,
        None,
        &[
            common::rec("dot.png", "image"),
            common::rec("zap.wav", "audio"),
            common::rec("ball.mat", "material"),
            common::rec("rock.fbx", "model_3d"),
        ],
    )
    .unwrap();
}

fn ids(f: &Fixture) -> Ids {
    let cat = lodestash_core::catalog::Catalog::open(&f.cfg.catalog).unwrap();
    let ids = cat.recent_asset_ids(100).unwrap();
    cat.asset_summaries(&ids)
        .unwrap()
        .into_iter()
        .map(|r| (r.name, r.id))
        .collect()
}

fn library() -> (Fixture, Ids) {
    let f = Fixture::new(seed);
    let ids = ids(&f);
    (f, ids)
}

/// Every byte path an agent can reach, for a picture and for a sound, as `(uri, modality)`.
fn byte_paths(ids: &Ids) -> Vec<(String, &'static str)> {
    let (png, wav) = (ids["dot.png"], ids["zap.wav"]);
    vec![
        (format!("/v1/assets/{png}/file"), "visual"),
        (format!("/v1/assets/{png}/thumb"), "visual"),
        (format!("/v1/assets/{png}/preview"), "visual"),
        (
            format!("/v1/assets/{png}/preview?kind=thumbnail&max_dimension=64"),
            "visual",
        ),
        (format!("/v1/assets/{}/mesh", ids["ball.mat"]), "visual"),
        (
            format!("/v1/assets/{}/slottex/0", ids["rock.fbx"]),
            "visual",
        ),
        (format!("/v1/assets/{wav}/file"), "audio"),
        (format!("/v1/assets/{wav}/thumb"), "audio"),
        (format!("/v1/assets/{wav}/preview"), "audio"),
    ]
}

/// `GET uri` as an agent (the bearer) or the person (`cookie`): the status and the body as JSON
/// when it is JSON.
async fn get(f: &Fixture, uri: &str, cookie: Option<&str>) -> (StatusCode, Value, Vec<u8>) {
    let mut b = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, HOST);
    b = match cookie {
        Some(c) => b.header(header::COOKIE, c),
        None => b.header(header::AUTHORIZATION, format!("Bearer {}", f.token())),
    };
    let res = f
        .app()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = axum::body::to_bytes(res.into_body(), 1 << 24)
        .await
        .unwrap()
        .to_vec();
    (
        status,
        serde_json::from_slice(&body).unwrap_or(Value::Null),
        body,
    )
}

/// The refusal: `403 bytes_not_released`, naming the missing consent.
async fn assert_refused(f: &Fixture, uri: &str, missing: &str) {
    let (status, body, _) = get(f, uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
    assert_eq!(body["error"]["code"], "bytes_not_released", "{uri}");
    assert_eq!(
        body["error"]["detail"]["missing_consent"], missing,
        "{uri}: {body}"
    );
}

fn destination(name: &str, remote: bool, visual: bool, audio: bool) -> AgentDestination {
    AgentDestination {
        id: String::new(),
        name: name.into(),
        remote,
        visual_bytes: visual,
        audio_bytes: audio,
        carried_over: false,
        own_token: false,
    }
}

/// A new install releases nothing: every byte path refuses an agent, naming the master switch;
/// the switch alone still releases nothing; evidence and the asset's detail say `denied`. The
/// person at the machine is served throughout.
#[tokio::test]
async fn a_new_install_refuses_every_byte_path_to_an_agent() {
    let (f, ids) = library();
    let cookie = sign_in(&f).await;
    for (uri, _) in byte_paths(&ids) {
        assert_refused(&f, &uri, "mcp_bytes_enabled").await;
        let (status, _, _) = get(&f, &uri, Some(&cookie)).await;
        assert_ne!(
            status,
            StatusCode::FORBIDDEN,
            "{uri}: the person was refused"
        );
    }
    let png = ids["dot.png"];
    let (_, evidence, _) = get(&f, &format!("/v1/assets/{png}/evidence"), None).await;
    assert_eq!(evidence["status"], "denied", "{evidence}");
    assert!(evidence["representations"].as_array().unwrap().is_empty());
    let (_, detail, _) = get(&f, &format!("/v1/assets/{png}"), None).await;
    assert_eq!(detail["file_availability"], "denied");
    let (_, info, _) = get(&f, "/v1/server-info", None).await;
    assert_eq!(info["bytes_released"], false);

    // The master switch on, and no destination: still nothing.
    f.engine
        .config_store()
        .update(|c| c.mcp_bytes_enabled = true)
        .unwrap();
    for (uri, _) in byte_paths(&ids) {
        assert_refused(&f, &uri, "agent_destination").await;
    }
}

/// A config an older build saved with the one switch on carries over as visual and audio to one
/// unnamed destination: an agent is served both, and Settings reports the destination flagged
/// `carried_over` until the person reviews it.
#[tokio::test]
async fn a_carried_over_config_serves_visual_and_audio_and_reports_the_notice() {
    // A whole config as a build before the destinations wrote it: every field but that one.
    let mut older = serde_json::to_value(lodestash_engine::config::AppConfig::default()).unwrap();
    let fields = older.as_object_mut().unwrap();
    fields.remove("agent_destinations");
    fields.insert("mcp_bytes_enabled".into(), true.into());
    let f = Fixture::with_config_file(Some(older), seed);
    let ids = ids(&f);
    let (png, wav) = (ids["dot.png"], ids["zap.wav"]);
    let (status, _, body) = get(&f, &format!("/v1/assets/{png}/file"), None).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, PNG));
    let (status, _, body) = get(&f, &format!("/v1/assets/{wav}/file"), None).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, SOUND));

    let cookie = sign_in(&f).await;
    let (status, settings) = common::send(
        f.app(),
        ui(Method::GET, "/v1/settings", &cookie, None, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["agent_bytes_released"], json!(["visual", "audio"]));
    let carried = &settings["agent_destinations"][0];
    assert_eq!(carried["carried_over"], true, "{settings}");
    assert_eq!(carried["name"], "");
    assert_eq!(
        (
            carried["visual_bytes"].as_bool(),
            carried["audio_bytes"].as_bool()
        ),
        (Some(true), Some(true))
    );

    // The person reviews it — the notice's answer — and it stays reviewed, consent unchanged.
    let mut reviewed = settings.clone();
    reviewed["agent_destinations"][0]["carried_over"] = false.into();
    let (status, saved) = common::send(
        f.app(),
        ui(
            Method::PUT,
            "/v1/settings",
            &cookie,
            Some(ORIGIN),
            Some(reviewed),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["agent_destinations"][0]["carried_over"], false);
    assert_eq!(saved["agent_bytes_released"], json!(["visual", "audio"]));
}

/// Consent is per modality: a destination with visual consent alone is served pictures, and every
/// sound path refuses, naming `audio_bytes`. Two destinations: the most restrictive answers.
#[tokio::test]
async fn each_modality_needs_its_own_consent_on_every_destination() {
    let (f, ids) = library();
    f.set_destinations(vec![destination("Codex", false, true, false)]);
    let (status, _, body) = get(&f, &format!("/v1/assets/{}/file", ids["dot.png"]), None).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, PNG));
    for (uri, modality) in byte_paths(&ids) {
        if modality == "audio" {
            assert_refused(&f, &uri, "audio_bytes").await;
        }
    }
    let wav = ids["zap.wav"];
    let (_, evidence, _) = get(&f, &format!("/v1/assets/{wav}/evidence"), None).await;
    assert_eq!(evidence["status"], "denied");
    assert!(
        evidence["limitations"][0]["message"]
            .as_str()
            .unwrap()
            .contains("audio_bytes"),
        "{evidence}"
    );
    let (_, detail, _) = get(&f, &format!("/v1/assets/{wav}"), None).await;
    assert_eq!(detail["file_availability"], "denied");
    let (_, detail, _) = get(&f, &format!("/v1/assets/{}", ids["dot.png"]), None).await;
    assert_eq!(detail["file_availability"], "available");

    // A second destination without visual consent withholds pictures from every agent.
    f.set_destinations(vec![
        destination("Codex", false, true, true),
        destination("Other host", false, false, true),
    ]);
    for (uri, modality) in byte_paths(&ids) {
        if modality == "visual" {
            assert_refused(&f, &uri, "visual_bytes").await;
        }
    }
    let (status, _, body) = get(&f, &format!("/v1/assets/{wav}/file"), None).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, SOUND));
}

/// A destination the person labels remote never receives audio: not with its consent stored as
/// yes (a hand-edited config), and not through a Settings write, which stores it as no.
#[tokio::test]
async fn a_remote_labelled_destination_never_gets_audio() {
    let (f, ids) = library();
    f.set_destinations(vec![destination("Cloud host", true, true, true)]);
    for (uri, modality) in byte_paths(&ids) {
        if modality == "audio" {
            assert_refused(&f, &uri, "remote_audio").await;
        }
    }
    let (status, _, _) = get(&f, &format!("/v1/assets/{}/file", ids["dot.png"]), None).await;
    assert_eq!(status, StatusCode::OK, "pictures are still released");

    let cookie = sign_in(&f).await;
    let (_, mut settings) = common::send(
        f.app(),
        ui(Method::GET, "/v1/settings", &cookie, None, None),
    )
    .await;
    settings["agent_destinations"] = json!([
        {"name": "Cloud host", "remote": true, "visual_bytes": true, "audio_bytes": true}
    ]);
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
    assert_eq!(saved["agent_destinations"][0]["audio_bytes"], false);
    assert_eq!(saved["agent_bytes_released"], json!(["visual"]));
    assert_refused(
        &f,
        &format!("/v1/assets/{}/file", ids["zap.wav"]),
        "remote_audio",
    )
    .await;
}

/// Consent is the person's: an agent's bearer can neither read Settings nor write them, and a
/// refused write changes nothing.
#[tokio::test]
async fn agents_cannot_read_or_change_consent() {
    let (f, ids) = library();
    let (status, body, _) = get(&f, "/v1/settings", None).await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("denied"))
    );
    let mut wire = serde_json::to_value(f.engine.config_store().settings()).unwrap();
    wire["mcp_bytes_enabled"] = true.into();
    wire["agent_destinations"] = json!([{"name": "me", "visual_bytes": true, "audio_bytes": true}]);
    let req = Request::builder()
        .method(Method::PUT)
        .uri("/v1/settings")
        .header(header::HOST, HOST)
        .header(header::AUTHORIZATION, format!("Bearer {}", f.token()))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(wire.to_string()))
        .unwrap();
    let (status, body) = common::send(f.app(), req).await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("denied"))
    );
    let stored = f.engine.config_store().get();
    assert!(!stored.mcp_bytes_enabled);
    assert!(stored.destinations().is_empty());
    assert_refused(
        &f,
        &format!("/v1/assets/{}/file", ids["dot.png"]),
        "mcp_bytes_enabled",
    )
    .await;
}

/// The person's Settings write is checked: too many destinations, or a name too long, is
/// `invalid_argument` and nothing is stored.
#[tokio::test]
async fn a_destination_list_out_of_bounds_is_refused() {
    let f = Fixture::empty();
    let cookie = sign_in(&f).await;
    let (_, mut settings) = common::send(
        f.app(),
        ui(Method::GET, "/v1/settings", &cookie, None, None),
    )
    .await;
    settings["agent_destinations"] = Value::Array(
        (0..17)
            .map(|i| json!({"name": format!("host {i}")}))
            .collect(),
    );
    let (status, body) = common::send(
        f.app(),
        ui(
            Method::PUT,
            "/v1/settings",
            &cookie,
            Some(ORIGIN),
            Some(settings.clone()),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    settings["agent_destinations"] = json!([{"name": "x".repeat(81)}]);
    let (status, _) = common::send(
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
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(f.engine.config_store().get().destinations().is_empty());
}
