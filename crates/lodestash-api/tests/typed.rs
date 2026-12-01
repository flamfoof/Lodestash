//! What the wired Library found missing (v2 P7 API plan, slice 2b): answers that were free JSON
//! and are typed now keep every field they had; the additions are there; and every JSON answer —
//! a write's too — carries the catalog generation.

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use common::{get_req, post_req, rec, sign_in, ui, Fixture, ORIGIN};
use serde_json::{json, Value};
use tower::ServiceExt;

/// Send `req`; the status, the `X-Lodestash-Gen` header and the body.
async fn send(f: &Fixture, req: Request<Body>) -> (StatusCode, Option<u64>, Value) {
    let res = f.app().oneshot(req).await.unwrap();
    let status = res.status();
    let gen = res
        .headers()
        .get("x-lodestash-gen")
        .map(|v| v.to_str().unwrap().parse().unwrap());
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        gen,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn fixture() -> Fixture {
    Fixture::new(|cat, _| {
        let src = cat.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        cat.record_crawl(
            src,
            None,
            &[rec("oak.png", "image"), rec("pine.png", "image")],
        )
        .unwrap();
    })
}

fn id(f: &Fixture, name: &str) -> i64 {
    let cat = lodestash_core::catalog::Catalog::open_reader(&f.cfg.catalog).unwrap();
    let ids = cat.recent_asset_ids(100).unwrap();
    cat.asset_summaries_with_trash(&ids)
        .unwrap()
        .into_iter()
        .find(|r| r.name == name)
        .unwrap()
        .id
}

/// The agent reads that gained a type answer exactly the fields they answered before.
#[tokio::test]
async fn the_newly_typed_answers_keep_their_fields() {
    let f = fixture();
    f.open_vocabulary();
    let token = f.token();
    let (oak, pine) = (id(&f, "oak.png"), id(&f, "pine.png"));

    let (s, gen, status) = send(&f, get_req("/v1/status", Some(&token), None)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(gen.is_some());
    assert_eq!(
        status,
        json!({ "state": "ready", "config_recovered": null, "config_unreadable": null, "catalog_damaged": null }),
        "no field appears that the status does not have"
    );

    for (asset, tag) in [(oak, "bark"), (pine, "bark"), (pine, "needle")] {
        let (s, _, b) = send(
            &f,
            post_req(
                &format!("/v1/assets/{asset}/tags"),
                Some(&token),
                json!({ "value": tag }),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }
    let (_, _, tags) = send(&f, get_req("/v1/tags", Some(&token), None)).await;
    assert_eq!(
        tags,
        json!({ "tags": [
            { "namespace": "free", "value": "bark", "count": 2 },
            { "namespace": "free", "value": "needle", "count": 1 },
        ] })
    );

    let path = f.dir.path().join("Game").to_string_lossy().into_owned();
    let (s, _, reg) = send(
        &f,
        post_req(
            "/v1/projects/register",
            Some(&token),
            json!({ "project_path": path, "unity_version": "6000.0.23f1", "pipeline": "urp" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{reg}");
    let (_, _, projects) = send(&f, get_req("/v1/projects", Some(&token), None)).await;
    let p = &projects["projects"][0];
    let mut fields: Vec<&str> = p.as_object().unwrap().keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "color",
            "dest_subfolder",
            "id",
            "imported",
            "is_active",
            "last_seen_at",
            "name",
            "pipeline",
            "project_path",
            "staged",
            "unity_version"
        ]
    );
    assert_eq!(
        (
            p["project_path"].as_str(),
            p["unity_version"].as_str(),
            p["pipeline"].as_str(),
            p["is_active"].as_bool()
        ),
        (
            Some(path.as_str()),
            Some("6000.0.23f1"),
            Some("urp"),
            Some(true)
        )
    );

    // `stage_asset` still says what it changed, and now where the write landed.
    let (s, gen, staged) = send(
        &f,
        post_req("/v1/stage", Some(&token), json!({ "asset_id": oak })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{staged}");
    assert_eq!(staged["changed"], 1);
    assert_eq!(staged["op_id"], Value::Null);
    assert_eq!(
        staged["gen"].as_u64(),
        gen,
        "the body's and the header's agree"
    );
}

/// The Library's additions: the tag facet, when each tag was written, the project's editor
/// version.
#[tokio::test]
async fn the_library_reads_carry_the_tag_facet_tag_times_and_the_editor_version() {
    let f = fixture();
    let cookie = sign_in(&f).await;
    let (oak, pine) = (id(&f, "oak.png"), id(&f, "pine.png"));
    let post = |uri: &'static str, body: Value| {
        let (f, cookie) = (&f, &cookie);
        async move { send(f, ui(Method::POST, uri, cookie, Some(ORIGIN), Some(body))).await }
    };
    post(
        "/v1/tags/assign",
        json!({ "asset_ids": [oak, pine], "value": "bark" }),
    )
    .await;
    post(
        "/v1/tags/assign",
        json!({ "asset_ids": [pine], "value": "needle" }),
    )
    .await;
    // The same value in another namespace is one facet entry.
    f.post(
        &format!("/v1/assets/{oak}/tags"),
        json!({ "namespace": "subject", "value": "needle" }),
    )
    .await;

    let (s, _, counts) = send(
        &f,
        ui(Method::GET, "/v1/library/counts", &cookie, None, None),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{counts}");
    assert_eq!(
        counts["tags"],
        json!([{ "key": "bark", "count": 2 }, { "key": "needle", "count": 1 }])
    );
    let (_, _, page) = send(
        &f,
        ui(
            Method::GET,
            "/v1/library/assets?tags=bark&tags=needle",
            &cookie,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        page["total"], 2,
        "the facet's values match any, as documented"
    );

    let (_, _, detail) = send(
        &f,
        ui(
            Method::GET,
            &format!("/v1/assets/{pine}/detail"),
            &cookie,
            None,
            None,
        ),
    )
    .await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    for tag in detail["tags"].as_array().unwrap() {
        let at = tag["written_at"].as_i64().expect("written_at");
        assert!((now - 60..=now + 1).contains(&at), "{tag}");
    }

    let path = f.dir.path().join("Game").to_string_lossy().into_owned();
    f.post(
        "/v1/projects/register",
        json!({ "project_path": path, "unity_version": "6000.0.23f1" }),
    )
    .await;
    let (_, _, tray) = send(&f, ui(Method::GET, "/v1/stage/tray", &cookie, None, None)).await;
    assert_eq!(tray["project"]["engine"], "unity");
    assert_eq!(tray["project"]["engine_version"], "6000.0.23f1");
}

/// A write whose body is not `{op_id, changed, gen}` still names the generation it is in by.
#[tokio::test]
async fn every_json_answer_carries_the_generation_a_write_too() {
    let f = fixture();
    let cookie = sign_in(&f).await;
    let (_, read_gen, settings) =
        send(&f, ui(Method::GET, "/v1/settings", &cookie, None, None)).await;
    let read_gen = read_gen.expect("a read carries it");

    let (s, gen, stored) = send(
        &f,
        ui(
            Method::PUT,
            "/v1/settings",
            &cookie,
            Some(ORIGIN),
            Some(settings),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert!(
        stored.get("gen").is_none(),
        "the stored settings, unchanged in shape"
    );
    assert!(gen.expect("update_settings carries it") >= read_gen);

    let path = f.dir.path().join("Game").to_string_lossy().into_owned();
    let (_, reg) = f
        .post("/v1/projects/register", json!({ "project_path": path }))
        .await;
    let project = reg["project_id"].as_i64().unwrap();
    let before = f.engine.catalog_generation();
    let (s, gen, p) = send(
        &f,
        ui(
            Method::PUT,
            &format!("/v1/projects/{project}"),
            &cookie,
            Some(ORIGIN),
            Some(json!({ "color": "#c08a3e" })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let gen = gen.expect("update_project carries it");
    assert!(
        gen > before,
        "the write moved the generation, and says where to"
    );
    // A read made now reflects at least that generation, and shows the write.
    let (_, after, tray) = send(&f, ui(Method::GET, "/v1/stage/tray", &cookie, None, None)).await;
    assert!(after.unwrap() >= gen);
    assert_eq!(tray["project"]["color"], "#c08a3e");

    // An error carries none: nothing was read or written.
    let (s, gen, _) = send(
        &f,
        ui(
            Method::PUT,
            "/v1/projects/999",
            &cookie,
            Some(ORIGIN),
            Some(json!({ "color": "#fff" })),
        ),
    )
    .await;
    assert_eq!((s, gen), (StatusCode::NOT_FOUND, None));
}
