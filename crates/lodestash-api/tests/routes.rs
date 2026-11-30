//! The `/v1` surface through the derived router (v2 plan Task 3.1): each test here was a test of
//! the hand-written router, and asserts the same statuses and shapes against the derived one.

mod common;

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use common::{get_req, rec, send, Fixture};
use lodestash_protocol::{dispatch, Caller};
use serde_json::{json, Value};

/// The guard's whole job, one case per rejection reason plus the accept.
#[tokio::test]
async fn guard_accepts_only_a_loopback_request_with_the_session_token() {
    let f = Fixture::empty();
    let token = f.token();
    let (s, _) = send(f.app(), get_req("/v1/server-info", Some(&token), None)).await;
    assert_eq!(s, StatusCode::OK, "loopback + right token");

    let (s, b) = send(f.app(), get_req("/v1/server-info", None, None)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "no token");
    assert_eq!(b["error"]["code"], "unauthorized");

    let (s, _) = send(f.app(), get_req("/v1/server-info", Some("wrong"), None)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "wrong token");

    let (s, b) = send(
        f.app(),
        get_req("/v1/server-info", Some(&token), Some("http://evil.test")),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "off-origin, even with the token");
    assert_eq!(b["error"]["code"], "forbidden_origin");

    let (s, _) = send(
        f.app(),
        get_req(
            "/v1/server-info",
            Some(&token),
            Some("http://127.0.0.1:51731"),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "loopback origin is fine");
}

/// Three embedded images in one library; their ids in name order. `c` sits nearer `a` than `b`.
fn embedded() -> (Fixture, Vec<i64>) {
    let mut ids = Vec::new();
    let f = Fixture::new(|cat, _| {
        let src = cat.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        cat.record_crawl(
            src,
            None,
            &[
                rec("a.png", "image"),
                rec("b.png", "image"),
                rec("c.png", "image"),
            ],
        )
        .unwrap();
        let recent = cat.recent_asset_ids(10).unwrap();
        let rows = cat.asset_summaries(&recent).unwrap();
        ids = ["a.png", "b.png", "c.png"]
            .iter()
            .map(|n| rows.iter().find(|r| r.name == *n).unwrap().id)
            .collect();
        for (id, v) in [
            (ids[0], [1.0, 0.0, 0.0]),
            (ids[1], [0.0, 1.0, 0.0]),
            (ids[2], [0.9, 0.1, 0.0]),
        ] {
            cat.upsert_embedding(id, "m", "image", None, None, &v)
                .unwrap();
        }
    });
    (f, ids)
}

/// The discovery routes are the operations: each body is exactly what the engine answers for the
/// same input, refusals carry their code, and the allow-list gates them like any other.
#[tokio::test]
async fn discovery_routes_are_the_operations() {
    let (f, ids) = embedded();
    let (s, libs) = f.get("/v1/libraries").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(libs["libraries"][0]["asset_count"], 3);
    let source = libs["libraries"][0]["id"].as_i64().unwrap();

    let (s, page) = f
        .get(&format!("/v1/assets?source_id={source}&limit=2"))
        .await;
    assert_eq!(s, StatusCode::OK);
    let direct = dispatch(
        &f.engine,
        "list_assets",
        &Caller::Agent,
        json!({ "source_id": source, "limit": 2 }),
    )
    .unwrap();
    assert_eq!(page, direct, "REST and the operation disagree");
    let cursor = page["next_cursor"].as_str().unwrap();
    let (_, rest) = f
        .get(&format!(
            "/v1/assets?source_id={source}&limit=2&cursor={cursor}"
        ))
        .await;
    let walked: Vec<i64> = page["assets"]
        .as_array()
        .unwrap()
        .iter()
        .chain(rest["assets"].as_array().unwrap())
        .map(|a| a["id"].as_i64().unwrap())
        .collect();
    assert_eq!(walked, ids, "two pages visit the library in id order");
    assert!(rest["next_cursor"].is_null());

    for (uri, code) in [
        ("/v1/assets".to_string(), "invalid_argument"),
        (
            format!("/v1/assets?source_id={source}&limit=abc"),
            "invalid_argument",
        ),
        (
            format!("/v1/assets?source_id={source}&cursor=nope"),
            "invalid_cursor",
        ),
        (
            "/v1/search?q=a&tags=untagged".to_string(),
            "invalid_argument",
        ),
        (
            "/v1/search?q=a&media_type=mesh".to_string(),
            "invalid_argument",
        ),
    ] {
        let (s, body) = f.get(&uri).await;
        assert_eq!(
            (s, body["error"]["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some(code)),
            "{uri}"
        );
    }

    let (s, read) = f
        .post("/v1/assets/read", json!({"asset_ids": [ids[1], 999]}))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        read,
        dispatch(
            &f.engine,
            "get_assets",
            &Caller::Agent,
            json!({"asset_ids": [ids[1], 999]})
        )
        .unwrap()
    );
    let (s, body) = f
        .post("/v1/assets/read", json!({"asset_ids": [1], "extra": true}))
        .await;
    assert_eq!(
        (s, body["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );

    // A scoped search ranks within its scope, and a summary carries the §8.1 additions.
    let (_, found) = f
        .get(&format!(
            "/v1/search?q=png&source_id={source}&media_type=image"
        ))
        .await;
    let first = &found["results"][0];
    assert_eq!(first["source_id"], source);
    assert_eq!(first["file_availability"], "denied", "bytes not released");
    assert!(first["file_resource_uri"]
        .as_str()
        .unwrap()
        .starts_with("asset://"));

    f.allow_only(&["search_assets"]);
    for uri in [
        "/v1/libraries".to_string(),
        format!("/v1/assets?source_id={source}"),
    ] {
        let (s, body) = f.get(&uri).await;
        assert_eq!(
            (s, body["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("tool_disabled")),
            "{uri}"
        );
    }
}

/// find_similar ranks by cosine, never returns the query asset, and answers an unembedded asset
/// with an empty list rather than an error.
#[tokio::test]
async fn similar_ranks_neighbours_and_excludes_the_query() {
    let (f, ids) = embedded();
    let (s, b) = f.get(&format!("/v1/assets/{}/similar", ids[0])).await;
    assert_eq!(s, StatusCode::OK);
    let got: Vec<i64> = b["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(got, vec![ids[2], ids[1]], "nearest first, query excluded");

    let empty = Fixture::empty();
    let (s, b) = empty.get("/v1/assets/1/similar").await;
    assert_eq!(s, StatusCode::OK);
    assert!(b["results"].as_array().unwrap().is_empty());
}

/// One model on disk, in a library at `<root>/lib`; its id.
fn beaver() -> (Fixture, i64) {
    let mut id = 0;
    let f = Fixture::new(|cat, root| {
        let lib = root.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("beaver.fbx"), b"mesh").unwrap();
        let src = cat
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        cat.record_crawl(src, None, &[rec("beaver.fbx", "model_3d")])
            .unwrap();
        id = cat.assets_for_source(src).unwrap()[0].asset_id;
    });
    (f, id)
}

/// The **wire** the Unity plugin is written against (ENGINE-API §5.3), end to end over HTTP and
/// asserted field by field: every one of these names is compiled into the plugin.
#[tokio::test]
async fn the_plugin_transport_works_over_http_exactly_as_specified() {
    let (f, asset_id) = beaver();
    let (s, body) = f
        .post(
            "/v1/projects/register",
            json!({ "project_path": "C:/dev/Game", "engine_version": "6000.0.23f1" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "register: {body}");
    let project_id = body["project_id"].as_i64().expect("project_id");

    let (s, _) = send(
        f.app(),
        get_req(
            &format!("/v1/import-queue?project_id={project_id}"),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::UNAUTHORIZED,
        "the queue is readable without a token"
    );
    // The plugin's first poll is its heartbeat: from here the import is queued for it (Level 2,
    // ADR-0036), not copied by the app.
    let (s, first) = f
        .get(&format!("/v1/import-queue?project_id={project_id}"))
        .await;
    assert_eq!((s, first), (StatusCode::OK, json!([])));

    let job = match f
        .engine
        .request_import(lodestash_protocol::dto::ImportRequest {
            project_id: Some(project_id),
            asset_ids: vec![asset_id],
            dest_subfolder: Some("Wildlife".into()),
            with_dependencies: false,
            existing: Default::default(),
        }) {
        Ok(lodestash_engine::ops::ImportKickoff::Started { job, .. }) => job,
        _ => panic!("expected a parked job"),
    };
    f.engine.approve_job(&job.id);

    let mut queued = Value::Null;
    for _ in 0..200 {
        let (s, body) = f
            .get(&format!("/v1/import-queue?project_id={project_id}"))
            .await;
        assert_eq!(s, StatusCode::OK);
        assert!(body.is_array(), "§5.3 specifies a bare array, got: {body}");
        if !body.as_array().unwrap().is_empty() {
            queued = body;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let reqs = queued.as_array().expect("nothing was ever queued");
    assert_eq!(reqs.len(), 1);
    let r = &reqs[0];
    let request_id = r["request_id"].as_str().expect("request_id").to_string();
    assert!(r["job_id"].is_string(), "job_id missing: {r}");
    assert_eq!(r["dest_subfolder"], "Wildlife");
    let assets = r["assets"].as_array().expect("assets array");
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0]["id"], asset_id, "the plugin acks by this id");
    assert!(assets[0]["file_url"].is_string(), "{}", assets[0]);

    let (_, again) = f
        .get(&format!("/v1/import-queue?project_id={project_id}"))
        .await;
    assert_eq!(again.as_array().unwrap().len(), 0, "a re-poll re-served it");

    let (s, body) = f
        .post(
            &format!("/v1/import-queue/{request_id}/ack"),
            json!({ "imported": [{
                "asset_id": asset_id,
                "dest_path": "Assets/Wildlife/beaver.fbx",
                "unity_guid": "8e1cdeadbeef"
            }]}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "ack rejected: {body}");

    let (s, body) = f
        .post(
            &format!("/v1/import-queue/{request_id}/ack"),
            json!({ "imported": [] }),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found", "{body}");

    let (s, replay) = f
        .post(
            "/v1/import",
            json!({ "project_id": project_id, "asset_ids": [asset_id], "with_dependencies": false }),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "the dup-guard left nothing to start: {replay}"
    );
    assert_eq!(replay["imported_existing"], json!([asset_id]));
    assert!(replay["job_id"].is_null());
}

/// R.4: an ack whose `dest_path` is not inside the project is `422 invalid` naming the path, and
/// the request stays queued for a corrected ack.
#[tokio::test]
async fn an_ack_with_a_path_outside_the_project_is_422_with_the_envelope() {
    let (f, asset_id) = beaver();
    let (_, body) = f
        .post(
            "/v1/projects/register",
            json!({ "project_path": "C:/dev/Game" }),
        )
        .await;
    let project_id = body["project_id"].as_i64().unwrap();
    // The plugin is polling (Level 2, ADR-0036).
    f.get(&format!("/v1/import-queue?project_id={project_id}"))
        .await;
    let (s, parked) = f
        .post(
            "/v1/import",
            json!({ "project_id": project_id, "asset_ids": [asset_id], "with_dependencies": false }),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    f.engine.approve_job(parked["job_id"].as_str().unwrap());
    let mut request_id = String::new();
    for _ in 0..200 {
        if let Some(r) = f.engine.poll_import_queue(project_id).unwrap().first() {
            request_id = r.request_id.clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!request_id.is_empty(), "never queued");
    let ack =
        |dest_path: &str| json!({ "imported": [{ "asset_id": asset_id, "dest_path": dest_path }] });
    let uri = format!("/v1/import-queue/{request_id}/ack");
    let (s, body) = f.post(&uri, ack("../outside.txt")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "invalid", "{body}");
    assert!(body["error"]["message"]
        .as_str()
        .is_some_and(|m| m.contains("../outside.txt")));
    let (s, body) = f.post(&uri, ack("Assets/beaver.fbx")).await;
    assert_eq!(
        s,
        StatusCode::OK,
        "the refused ack consumed the request: {body}"
    );
}

/// Every error code maps to its documented status, with the envelope (ENGINE-API §4): a catalog
/// error by its kind, a writer refusal by its variant.
#[tokio::test]
async fn an_error_answers_the_status_of_its_code() {
    use lodestash_core::error::CoreError;
    use lodestash_engine::ops::{core_err, write_err};
    use lodestash_engine::WriteError;

    async fn parts(e: lodestash_protocol::ApiError) -> (StatusCode, Value) {
        let res = lodestash_api::routes::envelope(e);
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }
    for (e, status, code) in [
        (
            CoreError::NotFound("no project has id 9".into()),
            StatusCode::NOT_FOUND,
            "not_found",
        ),
        (
            CoreError::Invalid("dest_path is not inside the project".into()),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid",
        ),
        (
            CoreError::Conflict("the tray changed".into()),
            StatusCode::CONFLICT,
            "conflict",
        ),
        (
            CoreError::SchemaTooOld {
                found: 3,
                supported: 32,
            },
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
        ),
    ] {
        let said = e.to_string();
        let (s, body) = parts(core_err(e)).await;
        assert_eq!((s, body["error"]["code"].as_str()), (status, Some(code)));
        assert_eq!(body["error"]["message"], said, "the reason is the message");
    }
    let (s, body) = parts(core_err(CoreError::Catalog(
        "no such table: asset_file".into(),
    )))
    .await;
    assert_eq!(
        (s, body["error"]["code"].as_str()),
        (StatusCode::INTERNAL_SERVER_ERROR, Some("job_failed"))
    );
    assert!(!body.to_string().contains("asset_file"), "{body}");

    let failed = ("write_failed", "The tag write failed.");
    for (e, status, code) in [
        (WriteError::Busy, StatusCode::TOO_MANY_REQUESTS, "busy"),
        (
            WriteError::StillRunning,
            StatusCode::TOO_MANY_REQUESTS,
            "busy",
        ),
        (
            WriteError::Conflict("the asset moved".into()),
            StatusCode::CONFLICT,
            "conflict",
        ),
        (
            WriteError::Unavailable("no catalog".into()),
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
        ),
        (
            WriteError::Internal("a panic".into()),
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
        ),
        (
            WriteError::Failed("asset 7 does not exist".into()),
            StatusCode::BAD_REQUEST,
            "write_failed",
        ),
    ] {
        let (s, body) = parts(write_err(e, failed)).await;
        assert_eq!((s, body["error"]["code"].as_str()), (status, Some(code)));
        assert!(body["error"]["message"].is_string());
        assert!(body["error"].get("detail").is_some(), "{body}");
    }
}

/// The export sandbox's refusal when the roots cannot be read is `503 unavailable` — the path was
/// never judged — and no job is queued.
#[tokio::test]
async fn an_export_with_unreadable_roots_is_503_not_a_queued_job() {
    let f = Fixture::empty();
    rusqlite::Connection::open(&f.cfg.catalog)
        .unwrap()
        .execute_batch(
            "INSERT INTO import_source (uuid, name, root_path, kind)
             VALUES ('damaged', 'Damaged', x'00ff', 'folder');",
        )
        .unwrap();
    let out = f.dir.path().join("out");
    let (s, body) = f
        .post(
            "/v1/export",
            json!({ "asset_ids": [1], "dest_path": out.to_string_lossy() }),
        )
        .await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "unavailable", "{body}");
    assert!(f.engine.jobs().awaiting_approval().is_empty());
}

#[tokio::test]
async fn unknown_asset_is_a_not_found_envelope() {
    let f = Fixture::empty();
    let (s, b) = f.get("/v1/assets/999").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b["error"]["code"], "not_found");
}

/// An authenticated request to a path no operation has is 404, not 500.
#[tokio::test]
async fn unknown_path_is_404_not_500() {
    let f = Fixture::empty();
    let (s, _) = f.get("/v1/definitely-not-a-route").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

/// The per-tool allow-list: a disabled tool is `403 tool_disabled`, a still-enabled one works,
/// and `search_assets`/`semantic_search` gate independently on the shared `/v1/search` route.
/// Bytes are their own permission.
#[tokio::test]
async fn disabled_tools_are_403_and_the_search_route_splits_by_mode() {
    let f = Fixture::empty();
    f.disable(&["get_server_info", "semantic_search"]);
    let (s, b) = f.get("/v1/server-info").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(b["error"]["code"], "tool_disabled");
    let (s, _) = f.get("/v1/search").await;
    assert_eq!(s, StatusCode::OK, "search_assets still enabled");
    let (s, b) = f.get("/v1/search?mode=ai&q=dog").await;
    assert_eq!(s, StatusCode::FORBIDDEN, "semantic_search disabled");
    assert_eq!(b["error"]["code"], "tool_disabled");

    for uri in ["/v1/assets/999/file", "/v1/assets/999/preview"] {
        let (s, b) = f.get(uri).await;
        assert_eq!(
            s,
            StatusCode::FORBIDDEN,
            "{uri}: bytes served without consent"
        );
        assert_eq!(b["error"]["code"], "bytes_not_released");
    }
    f.release_bytes(true);
    let (s, _) = f.get("/v1/assets/999/file").await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "released: 404 for a missing asset"
    );
}

/// The allow-list and the dispatch read the query the same way: the decoded, last `mode`.
#[tokio::test]
async fn the_search_gate_and_the_handler_agree_on_which_tool_a_query_is() {
    let f = Fixture::empty();
    let call = |query: &'static str| {
        let req = get_req(&format!("/v1/search?{query}"), Some(&f.token()), None);
        let app = f.app();
        async move {
            let (status, body) = send(app, req).await;
            (status, body["error"]["code"].as_str().map(str::to_string))
        }
    };
    let disabled = (StatusCode::FORBIDDEN, Some("tool_disabled".to_string()));
    let semantic = (
        StatusCode::NOT_IMPLEMENTED,
        Some("ai_unavailable".to_string()),
    );
    let plain = (StatusCode::OK, None);

    f.disable(&["semantic_search"]);
    for query in [
        "mode=ai&q=dog",
        "mode=%61i&q=dog",
        "mode=a%69&q=dog",
        "m%6Fde=ai&q=dog",
        "q=dog&mode=text&mode=ai",
        "mode=text&mode=%61%69",
        // V2-P8 ALLOWED ACTIONS: every spelling of the key and value, and repeats.
        "%6D%6F%64%65=%61%69&q=dog",
        "mode=ai&mode=ai&q=dog",
        "MODE=text&mode=ai&q=dog",
        "q=dog&mode=text&q=cat&mode=ai",
    ] {
        assert_eq!(
            call(query).await,
            disabled,
            "{query} reached semantic search"
        );
    }
    for query in [
        "q=dog",
        "mode=text&q=dog",
        "mode=ai&mode=text&q=dog",
        "mode=AI&q=dog",
        "q=mode%3Dai",
        "mode=ai&mode=&q=dog",
        "mode=%2561i&q=dog",
        "mode=text%26mode%3Dai&q=dog",
        "mode=ai;mode=text&q=dog",
        "mode=a+i&q=dog",
        "mode%5B%5D=ai&q=dog",
        "mode=ai&mode=text&MODE=ai&q=dog",
    ] {
        assert_eq!(call(query).await, plain, "{query} is a plain search");
    }
    f.disable(&["search_assets"]);
    for query in [
        "mode=ai&q=dog",
        "mode=%61i&q=dog",
        "mode=text&mode=ai&q=dog",
    ] {
        assert_eq!(call(query).await, semantic, "{query}");
    }
    for query in ["q=dog", "mode=ai&mode=text&q=dog", "q=mode%3Dai"] {
        assert_eq!(call(query).await, disabled, "{query}");
    }
}

/// Review S2: a Settings write reaches the agent surface at once — the allow-list closes and
/// re-opens a tool and byte release follows its switch, each seen by the next request.
#[tokio::test]
async fn the_agent_surface_follows_settings_changes_live() {
    let f = Fixture::empty();
    assert_eq!(f.get("/v1/server-info").await.0, StatusCode::OK);
    assert_eq!(
        f.get("/v1/assets/999/file").await.1["error"]["code"],
        "bytes_not_released"
    );
    let store = f.engine.config_store();
    let mut s = store.settings();
    s.agents.mcp_disabled_tools = vec!["get_server_info".into()];
    s.agents.mcp_bytes_enabled = true;
    s.agents.agent_destinations = Some(vec![common::test_destination()]);
    store.set_settings(s).expect("settings");
    let (code, body) = f.get("/v1/server-info").await;
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("tool_disabled"))
    );
    assert_eq!(f.get("/v1/assets/999/file").await.0, StatusCode::NOT_FOUND);

    let mut s = store.settings();
    s.agents.mcp_disabled_tools.clear();
    s.agents.mcp_bytes_enabled = false;
    store.set_settings(s).expect("settings");
    assert_eq!(
        f.get("/v1/server-info").await.0,
        StatusCode::OK,
        "re-opened"
    );
    assert_eq!(
        f.get("/v1/assets/999/file").await.1["error"]["code"],
        "bytes_not_released"
    );
}

/// The server is one current-thread runtime. A slow operation — a preview that takes a second and
/// a half — must not stop a quick question from being answered meanwhile.
#[tokio::test]
async fn a_slow_operation_does_not_stall_the_others() {
    let (f, ids) = embedded();
    f.engine.set_preview_renderer(Box::new(|_| {
        std::thread::sleep(Duration::from_millis(1500));
        None
    }));
    f.release_bytes(true);
    let started = std::time::Instant::now();
    let preview = format!("/v1/assets/{}/preview", ids[0]);
    let slow = f.get(&preview);
    let quick = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let answer = f.get("/v1/server-info").await;
        (answer, started.elapsed())
    };
    let ((slow_status, _), ((quick_status, _), quick_at)) = tokio::join!(slow, quick);
    assert_eq!(quick_status, StatusCode::OK);
    assert_eq!(
        slow_status,
        StatusCode::NOT_FOUND,
        "the render produced nothing"
    );
    assert!(
        quick_at < Duration::from_millis(1000),
        "waited {quick_at:?}"
    );
}

#[tokio::test]
async fn empty_search_falls_back_to_recent_and_ai_mode_is_refused() {
    let f = Fixture::empty();
    let (s, b) = f.get("/v1/search").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["results"].as_array().unwrap().len(), 0, "empty catalog");
    let (s, b) = f.get("/v1/search?mode=ai&q=dog").await;
    assert_eq!(s, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(b["error"]["code"], "ai_unavailable");
}

/// One image asset; its id.
fn wall() -> (Fixture, i64) {
    let mut id = 0;
    let f = Fixture::new(|c, _| {
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        c.record_crawl(src, None, &[rec("wall.png", "image")])
            .unwrap();
        id = c.assets_needing_tags(1).unwrap()[0].asset_id;
    });
    // These tests are about the batch contract, not the vocabulary (`analysis.rs` is): any
    // in-schema term is admitted.
    f.engine
        .config_store()
        .update(|c| c.mcp_vocabulary_policy = "open".into())
        .unwrap();
    (f, id)
}

/// The revision of an empty vocabulary under `open` — the wall fixture's: no trait, no taxonomy.
fn open_vocabulary() -> String {
    lodestash_core::catalog::Catalog::open_in_memory()
        .unwrap()
        .vocabulary_revision(lodestash_core::catalog::VocabularyPolicy::Open)
        .unwrap()
}

fn batch_body(
    request_id: &str,
    asset_id: i64,
    revision: &str,
    producer: &str,
    value: &str,
) -> Value {
    json!({
        "request_id": request_id,
        "vocabulary_revision": open_vocabulary(),
        "assets": [{
            "asset_id": asset_id,
            "expected_revision": revision,
            "producer_id": producer,
            "model_id": "gpt-5-codex",
            "mode": "append",
            "tags": [{ "namespace": "subject", "value": value, "confidence": 0.8 }],
        }],
    })
}

async fn revision(f: &Fixture, id: i64) -> String {
    f.get(&format!("/v1/assets/{id}")).await.1["annotation_revision"]
        .as_str()
        .unwrap()
        .to_string()
}

const RID_A: &str = "0b4ad2c7-6c1a-4c5e-9a0f-1f2b3c4d5e6a";
const RID_B: &str = "1c5be3d8-7d2b-4d6f-8b10-2a3c4d5e6f7b";

/// Everything that can be refused is refused before a request is parked.
#[tokio::test]
async fn write_tags_refuses_before_it_parks() {
    let (f, id) = wall();
    let rev = revision(&f, id).await;
    let (s, v) = f
        .post(
            "/v1/tags/batch",
            batch_body(RID_A, id, &rev, "codex@test", "stone"),
        )
        .await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("producer_not_configured"))
    );
    f.set_producer("codex@test");

    let mut unknown = batch_body(RID_A, id, &rev, "codex@test", "stone");
    unknown["assets"][0]["confirmed"] = json!(true);
    let mut many = batch_body(RID_A, id, &rev, "codex@test", "stone");
    many["assets"] = json!((0..101)
        .map(|i| json!({"asset_id": i, "expected_revision": "r", "producer_id": "codex@test", "mode": "append"}))
        .collect::<Vec<_>>());
    let mut no_revision = batch_body(RID_A, id, &rev, "codex@test", "stone");
    no_revision["assets"][0]
        .as_object_mut()
        .unwrap()
        .remove("expected_revision");
    for (body, status, code) in [
        (unknown, StatusCode::BAD_REQUEST, "invalid_argument"),
        (
            batch_body("not-a-uuid", id, &rev, "codex@test", "stone"),
            StatusCode::BAD_REQUEST,
            "invalid_argument",
        ),
        (
            batch_body(RID_A, id, &rev, "someone-else", "stone"),
            StatusCode::FORBIDDEN,
            "producer_mismatch",
        ),
        (many, StatusCode::BAD_REQUEST, "invalid_argument"),
        (no_revision, StatusCode::BAD_REQUEST, "invalid_argument"),
        (
            batch_body(RID_A, id, &rev, "codex@test", "0.93"),
            StatusCode::BAD_REQUEST,
            "invalid_argument",
        ),
        (
            batch_body(RID_A, 999_999, &rev, "codex@test", "stone"),
            StatusCode::NOT_FOUND,
            "asset_not_found",
        ),
    ] {
        let (s, v) = f.post("/v1/tags/batch", body).await;
        assert_eq!(
            (s, v["error"]["code"].as_str()),
            (status, Some(code)),
            "{v}"
        );
    }
    assert!(
        f.engine.jobs().awaiting_approval().is_empty(),
        "a refused request was parked"
    );
}

/// The whole contract end to end: parked with its diff, written once on approval as the agent's
/// producer, answered from its receipt on retry, refused on a reused id, refused when the asset
/// moved under it — and a denial writes nothing.
#[tokio::test]
async fn an_approved_batch_writes_once_and_a_retry_gets_the_same_answer() {
    let (f, id) = wall();
    f.set_producer("codex@test");
    let first = revision(&f, id).await;
    let body = batch_body(RID_A, id, &first, "codex@test", "stone");

    let (s, parked) = f.post("/v1/tags/batch", body.clone()).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    assert_eq!(parked["state"], "awaiting_approval");
    assert_eq!(
        parked["detail"]["assets"][0]["proposed"],
        json!(["subject:stone"])
    );
    let job_id = parked["job_id"].as_str().unwrap().to_string();
    let (_, again) = f.post("/v1/tags/batch", body.clone()).await;
    assert_eq!(
        again["job_id"], parked["job_id"],
        "a parked request answers with its job"
    );

    f.engine.approve_job(&job_id);
    let done = f.settle(&job_id).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["result"]["changed_assets"], json!([id]));
    let (_, detail) = f.get(&format!("/v1/assets/{id}")).await;
    assert_eq!(detail["tag_provenance"][0]["source"], "ai:codex@test");
    assert_eq!(detail["tag_provenance"][0]["model_id"], "gpt-5-codex");

    let (s, replay) = f.post("/v1/tags/batch", body).await;
    assert_eq!(
        (s, replay["replayed"].as_bool()),
        (StatusCode::OK, Some(true))
    );
    assert_eq!(
        replay["result"], done["result"],
        "a retry gets the original answer"
    );
    let (s, conflict) = f
        .post(
            "/v1/tags/batch",
            batch_body(RID_A, id, &first, "codex@test", "moss"),
        )
        .await;
    assert_eq!(
        (s, conflict["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("request_conflict"))
    );

    let (_, stale) = f
        .post(
            "/v1/tags/batch",
            batch_body(RID_B, id, &first, "codex@test", "moss"),
        )
        .await;
    let stale_id = stale["job_id"].as_str().unwrap().to_string();
    f.engine.approve_job(&stale_id);
    let failed = f.settle(&stale_id).await;
    assert_eq!(failed["state"], "error");
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("revision_conflict"),
        "{failed}"
    );

    let rev = revision(&f, id).await;
    let (_, denied) = f
        .post(
            "/v1/tags/batch",
            batch_body(
                "2d6cf4e9-8e3c-4e70-9c21-3b4d5e6f7a8c",
                id,
                &rev,
                "codex@test",
                "ivy",
            ),
        )
        .await;
    let denied_id = denied["job_id"].as_str().unwrap().to_string();
    f.engine.deny_job(&denied_id);
    assert_eq!(
        f.engine.jobs().get(&denied_id).unwrap().to_wire()["state"],
        "cancelled"
    );
    let (_, detail) = f.get(&format!("/v1/assets/{id}")).await;
    let values: Vec<&str> = detail["tag_provenance"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["value"].as_str().unwrap())
        .collect();
    assert_eq!(values, vec!["stone"], "only the approved write landed");
}

/// `get_job_status` answers any job of the session by its id — the app's own too — with why it
/// failed, and a job asked to stop says `cancelled` once its worker has stopped.
#[tokio::test]
async fn get_job_status_answers_why_a_job_failed_and_that_one_was_cancelled() {
    use lodestash_engine::jobs::Outcome;
    let f = Fixture::empty();
    let registry = f.engine.jobs().clone();

    let (unpack, guard) = registry.open("Extract Rocks".into(), "extract", true);
    let (s, running) = f.get(&format!("/v1/jobs/{}", unpack.job.id)).await;
    assert_eq!(
        (s, running["state"].as_str()),
        (StatusCode::OK, Some("running"))
    );
    assert!(running["error"].is_null());
    guard.finish(Outcome::Failed(
        "the archive is truncated at byte 512".into(),
    ));
    let (s, failed) = f.get(&format!("/v1/jobs/{}", unpack.job.id)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        failed["state"], "error",
        "ENGINE-API §3 spells a failure `error`"
    );
    assert_eq!(failed["error"], "the archive is truncated at byte 512");
    assert_eq!(failed["kind"], "extract");

    let (scan, guard) = registry.open("Extract Trees".into(), "extract", true);
    let (s, asked) = f
        .post(&format!("/v1/jobs/{}/cancel", scan.job.id), json!({}))
        .await;
    assert_eq!(
        (s, asked["state"].as_str()),
        (StatusCode::OK, Some("running"))
    );
    assert!(scan.job.is_cancelled(), "the worker was not told to stop");
    guard.finish(Outcome::of(
        Err("interrupted".into()),
        scan.job.is_cancelled(),
    ));
    let (_, cancelled) = f.get(&format!("/v1/jobs/{}", scan.job.id)).await;
    assert_eq!(cancelled["state"], "cancelled");
    assert!(cancelled["error"].is_null(), "a cancel is not a failure");

    let (lost, guard) = registry.open("Import Lib".into(), "import", false);
    drop(guard);
    let (_, abandoned) = f.get(&format!("/v1/jobs/{}", lost.job.id)).await;
    assert_eq!(abandoned["state"], "error");
    assert!(abandoned["error"]
        .as_str()
        .is_some_and(|e| e.contains("without reporting")));

    // ENGINE-API §8.4's code for a job this session never issued.
    let (s, b) = f.get("/v1/jobs/nope").await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("job_not_found"))
    );
    let (s, b) = f.post("/v1/jobs/nope/cancel", json!({})).await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("job_not_found"))
    );
}

/// One registry: a job the writer starts answers `get_job_status`; a job an agent starts through
/// the API is in the shell's tray.
#[tokio::test]
async fn a_writer_job_is_on_the_api_and_an_api_job_is_in_the_tray() {
    use lodestash_engine::types::PersistBatch;
    use lodestash_engine::Op;
    let f = Fixture::empty();
    f.engine
        .writer()
        .run(Op::PersistScan {
            batches: vec![PersistBatch {
                root: f.dir.path().join("lib").to_string_lossy().into_owned(),
                name: "lib".into(),
                excludes_json: None,
                records: Vec::new(),
            }],
            packs: Vec::new(),
        })
        .unwrap();
    let scan = f
        .engine
        .jobs()
        .list()
        .into_iter()
        .find(|j| j.kind == "import")
        .expect("the writer's job");
    let (s, body) = f.get(&format!("/v1/jobs/{}", scan.id)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (body["state"].as_str(), body["summary"].as_str()),
        (Some("done"), Some("Import lib"))
    );

    let dest = f.dir.path().join("out");
    let (s, parked) = f
        .post(
            "/v1/export",
            json!({"asset_ids": [1], "dest_path": dest.to_string_lossy()}),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    let job_id = parked["job_id"].as_str().unwrap();
    let tray = f.engine.jobs().snapshot();
    let row = tray
        .active
        .iter()
        .find(|j| j.job_id == job_id)
        .expect("the agent's job is in the tray");
    assert_eq!(
        (row.kind.as_str(), row.state, row.origin),
        ("export", "awaiting_approval", "agent")
    );
}

/// Every byte path goes through one resolver (v1 plan S12b): an in-pack asset is served from the
/// payload the engine pulls — handed the entry with its guid, offset and size — and a refusal
/// keeps its code. With bytes not released nothing is pulled at all.
#[tokio::test]
async fn an_in_pack_file_is_served_through_the_payload_resolver() {
    let f = Fixture::new(|_, _| {});
    rusqlite::Connection::open(&f.cfg.catalog)
        .unwrap()
        .execute_batch(
            "INSERT INTO import_source (id, uuid, name, root_path, kind) VALUES (1, 's', 's', '/nowhere', 'folder');
             INSERT INTO package (id, uuid, source_id, package_path, name) VALUES (10, 'p', 1, 'G:/cache/Pack.unitypackage', 'Pack');
             INSERT INTO package_entry (id, package_id, guid, pathname, tar_offset, size_bytes)
                 VALUES (100, 10, 'feedfacefeedfacefeedfacefeedface', 'Assets/Rock.fbx', 4096, 5);
             INSERT INTO asset (id, uuid, source_id, media_type_id, package_id, name, created_at, updated_at)
                 VALUES (1, 'a', 1, (SELECT id FROM media_type WHERE code = 'model_3d'), 10, 'Rock', 0, 0);
             INSERT INTO asset_file (id, asset_id, rel_path, ext, size_bytes, mtime, package_entry_id, workspace_rel)
                 VALUES (1, 1, 'Rock.fbx', 'fbx', 5, 0, 100, NULL);
             UPDATE asset SET primary_file_id = 1 WHERE id = 1;",
        )
        .unwrap();
    let pulled = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = pulled.clone();
    let payload = f.dir.path().join("payload.fbx");
    std::fs::write(&payload, b"bytes").unwrap();
    f.engine.set_payload_resolver(Box::new(move |entry| {
        seen.lock().unwrap().push(entry.clone());
        match entry.guid.as_str() {
            "feedfacefeedfacefeedfacefeedface" => Ok(payload.clone()),
            _ => Err(lodestash_protocol::ApiError::new(
                "source_changed",
                "the pack changed",
            )),
        }
    }));
    let fetch = || async {
        let res = tower::ServiceExt::oneshot(
            f.app(),
            get_req("/v1/assets/1/file", Some(&f.token()), None),
        )
        .await
        .unwrap();
        let status = res.status();
        (
            status,
            axum::body::to_bytes(res.into_body(), 1 << 20)
                .await
                .unwrap(),
        )
    };

    let (status, body) = fetch().await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(String::from_utf8_lossy(&body).contains("bytes_not_released"));
    assert!(
        pulled.lock().unwrap().is_empty(),
        "pulled for a refused request"
    );

    f.release_bytes(true);
    let (status, body) = fetch().await;
    assert_eq!(
        (status, body.as_ref()),
        (StatusCode::OK, b"bytes".as_slice())
    );
    let entry = pulled.lock().unwrap()[0].clone();
    assert_eq!(
        (
            entry.guid.as_str(),
            entry.offset,
            entry.size,
            entry.ext.as_str()
        ),
        ("feedfacefeedfacefeedfacefeedface", 4096, 5, "fbx")
    );

    rusqlite::Connection::open(&f.cfg.catalog)
        .unwrap()
        .execute_batch("UPDATE package_entry SET guid = 'other' WHERE id = 100;")
        .unwrap();
    let (status, body) = fetch().await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(String::from_utf8_lossy(&body).contains("source_changed"));
}

/// The derived router assembles input from the query by the input schema: a list field collects
/// every value (`tags=a` is a one-element list), a number field refuses text, and a repeated scalar
/// keeps its last value — as the v1 handlers read them.
#[tokio::test]
async fn the_query_is_read_by_the_input_schema() {
    let (f, _) = embedded();
    // One `tags` value is a list of one: refused for its content (not namespace:value), which
    // shows it reached the operation as a list rather than failing to decode.
    let (s, b) = f.get("/v1/search?tags=untagged").await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    assert!(
        b["error"]["message"]
            .as_str()
            .unwrap()
            .contains("namespace:value"),
        "{b}"
    );
    let (s, b) = f.get("/v1/search?tags=subject:wall").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (s, b) = f.get("/v1/search?limit=lots").await;
    assert_eq!(
        (s, b["error"]["message"].as_str()),
        (
            StatusCode::BAD_REQUEST,
            Some("limit must be a number, not \"lots\"")
        )
    );
    let (_, b) = f.get("/v1/search?q=zzz&q=a").await;
    assert_eq!(
        b["results"].as_array().unwrap().len(),
        1,
        "the last q wins: {b}"
    );
    // A path parameter is typed too.
    let (s, b) = f.get("/v1/assets/seven").await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    // A body is JSON, sent as JSON.
    let res = tower::ServiceExt::oneshot(
        f.app(),
        axum::http::Request::post("/v1/stage")
            .header(axum::http::header::HOST, common::HOST)
            .header(
                axum::http::header::AUTHORIZATION,
                format!("Bearer {}", f.token()),
            )
            .header(axum::http::header::CONTENT_TYPE, "text/plain")
            .body(axum::body::Body::from("asset_id=1"))
            .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

/// Carry-over from Task 2.5, over HTTP: `unpack_package` answers `202` with **its** job, and that
/// job — not a second one — carries the unpack's outcome.
#[tokio::test]
async fn unpack_answers_202_with_the_one_job_that_carries_the_outcome() {
    let f = Fixture::empty();
    let (s, started) = f
        .post("/v1/packages/unpack", json!({ "package_id": 4242 }))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{started}");
    let job_id = started["job_id"].as_str().unwrap();
    let ended = f.settle(job_id).await;
    assert_eq!(ended["state"], "error", "{ended}");
    assert!(ended["error"].as_str().unwrap().contains("4242"));
    assert_eq!(
        f.engine.jobs().list().len(),
        1,
        "one record for one piece of work"
    );
}
