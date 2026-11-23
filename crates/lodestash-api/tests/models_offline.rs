//! `download_model` is a job, and this binary proves it without a network: every outbound
//! request in the process is refused before it is sent (`outbound::deny_all`) and counted.

mod common;

use axum::http::{Method, StatusCode};
use common::{send, sign_in, ui, Fixture, ORIGIN};
use lodestash_engine::egress::outbound;
use serde_json::json;

/// The download runs under a job in the one registry; with the process offline the job ends
/// `error` with the reason, exactly one request was tried and none was sent, and nothing that
/// looks like a model is left on disk.
#[tokio::test]
async fn a_model_download_is_a_job_that_fails_cleanly_offline() {
    outbound::deny_all();
    let f = Fixture::empty();
    let cookie = sign_in(&f).await;
    let models = f.dir.path().join("models");
    f.engine.set_models_dir(models.clone());

    let (s, started) = send(
        f.app(),
        ui(
            Method::POST,
            "/v1/models/download",
            &cookie,
            Some(ORIGIN),
            Some(json!({ "model": "siglip" })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{started}");
    assert_eq!(started["kind"], "download");
    assert_eq!(started["summary"], "Download siglip");

    let ended = f.settle(started["job_id"].as_str().unwrap()).await;
    assert_eq!(ended["state"], "error", "{ended}");
    assert!(
        ended["error"].as_str().unwrap().contains("switched off"),
        "{ended}"
    );
    assert_eq!(
        outbound::attempts(),
        1,
        "one request was tried, and refused"
    );
    let left: Vec<_> = std::fs::read_dir(models.join("siglip"))
        .map(|d| d.flatten().collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "no file, and no half-file: {left:?}");

    let (_, tray) = send(f.app(), ui(Method::GET, "/v1/jobs", &cookie, None, None)).await;
    assert_eq!(tray["recent"][0]["kind"], "download");
    assert_eq!(tray["recent"][0]["state"], "error");
}
