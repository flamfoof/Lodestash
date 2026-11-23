//! Agent asset analysis through the real `lodestash-mcp` binary — stdio and `--http` — against
//! the real `/v1` router on a temp catalog (ENGINE-API §8.2, §8.5; MCP-ASSET-ANALYSIS): select,
//! look, read the vocabulary, propose a term, review the model's tags, write the agent's own,
//! and read every result back independently. The person's approvals are the app's own
//! `approve_job`; identification is a stand-in model's tags written beforehand, never a model run.
//! Nothing here touches the user's catalog, config or `engine.json`.

mod common;

use std::time::Instant;

use base64::Engine as _;
use common::http_mcp::{HttpMcp, TOKEN};
use common::{text_json, App, Mcp, STEP};
use lodestash_core::catalog::{
    CrawlRecord, HistoryOrigin, TagAssignment, TagBatch, TagBatchItem, TagMode,
};
use serde_json::{json, Value};

/// A box with a fin, as OBJ: geometry the CPU rasteriser draws, asymmetric so views differ.
const MODEL: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
v 0 3 0\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 5 1 4 8\nf 1 2 9\n";
const MODELS: usize = 3;

fn tags(asset: i64, source: &str, values: &[&str]) -> TagBatchItem {
    TagBatchItem {
        asset_id: asset,
        source: source.into(),
        model_id: None,
        mode: TagMode::Append,
        tags: values
            .iter()
            .map(|v| TagAssignment {
                namespace: "subject".into(),
                value: (*v).into(),
                confidence: (source != "manual").then_some(0.6),
            })
            .collect(),
        description: None,
        expected_revision: None,
    }
}

/// The app with [`MODELS`] OBJ models in the library, each carrying a stand-in model's `tower`
/// and `wrong` and the person's own `wrong`; the host's producer configured. `(app, model ids)`.
fn analysis_app() -> (App, Vec<i64>) {
    let mut ids = Vec::new();
    let app = App::start_with(|c, dir, src| {
        let records: Vec<CrawlRecord> = (0..MODELS)
            .map(|i| {
                let name = format!("tower{i}.obj");
                std::fs::write(dir.join(&name), MODEL).unwrap();
                CrawlRecord {
                    workspace_rel: None,
                    content_hash: None,
                    rel_path: name.clone(),
                    name,
                    media_type: "model_3d".into(),
                    size_bytes: MODEL.len() as i64,
                    mtime: 1,
                }
            })
            .collect();
        c.record_crawl(src, None, &records).unwrap();
        let recent = c.recent_asset_ids(20).unwrap();
        let mut rows = c.asset_summaries(&recent).unwrap();
        rows.retain(|r| r.media_type == "model_3d");
        rows.sort_by_key(|r| r.id);
        ids = rows.iter().map(|r| r.id).collect();
        for id in &ids {
            c.apply_tag_batch(&TagBatch {
                items: vec![
                    tags(*id, "ai:stub", &["tower", "wrong"]),
                    tags(*id, "manual", &["wrong"]),
                ],
                completes_queue: false,
                history: Some(HistoryOrigin::Background),
                receipt: None,
            })
            .unwrap();
        }
    });
    app.state
        .0
        .config_store()
        .update(|c| c.agent_producer_id = Some("codex@test".into()))
        .unwrap();
    app.publish();
    (app, ids)
}

/// The same operation over REST, with the app's token: `(status, body)`.
fn rest(app: &App, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let req = ureq::request(method, &format!("http://127.0.0.1:{}{path}", app.port))
        .set("Authorization", &format!("Bearer {}", app.token));
    let res = match body {
        Some(b) => req.send_json(b.clone()),
        None => req.call(),
    };
    let res = match res {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(e) => panic!("{path}: {e}"),
    };
    let status = res.status();
    (status, res.into_json().unwrap_or(Value::Null))
}

fn rest_bytes(app: &App, path: &str) -> Vec<u8> {
    let res = ureq::get(&format!("http://127.0.0.1:{}{path}", app.port))
        .set("Authorization", &format!("Bearer {}", app.token))
        .call()
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut res.into_reader(), &mut bytes).unwrap();
    bytes
}

fn ok(result: &Value) -> Value {
    assert_eq!(result["isError"], false, "{result}");
    let body = result["structuredContent"].clone();
    assert_eq!(
        text_json(result),
        body,
        "the JSON text fallback is the same body"
    );
    body
}

/// Approve a parked job as the person, then poll it to its end over MCP.
fn approve(app: &App, mcp: &mut Mcp, parked: &Value) -> Value {
    assert_eq!(parked["state"], "awaiting_approval", "{parked}");
    let id = parked["job_id"].as_str().unwrap();
    app.state.approve_job(id);
    let until = Instant::now() + STEP;
    loop {
        let job = ok(&mcp.call("get_job_status", json!({"job_id": id})));
        if !matches!(
            job["state"].as_str(),
            Some("awaiting_approval" | "queued" | "running")
        ) {
            assert_eq!(job["state"], "done", "{job}");
            return job;
        }
        assert!(Instant::now() < until, "job never ended: {job}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The images an evidence result carries, decoded.
fn images(result: &Value) -> Vec<Vec<u8>> {
    result["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["type"] == "image")
        .map(|c| {
            assert_eq!(c["mimeType"], "image/png");
            base64::engine::general_purpose::STANDARD
                .decode(c["data"].as_str().unwrap())
                .unwrap()
        })
        .collect()
}

/// The whole loop over stdio — and every answer the same as REST's for the same call.
#[test]
fn over_stdio_an_agent_looks_proposes_reviews_writes_and_reads_back() {
    let (app, ids) = analysis_app();
    let mut mcp = Mcp::spawn(&app.handshake, &app.no_app());
    mcp.initialize();
    let listed = mcp.request("tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for tool in [
        "get_asset_evidence",
        "get_vocabulary",
        "review_tags",
        "propose_vocabulary_changes",
    ] {
        assert!(names.contains(&tool), "{tool} is a tool");
    }

    // Look: two geometry views per model, the images in the answer and the same bytes REST serves.
    for id in &ids {
        let args = json!({"id": id, "kind": "model_views", "views": 2, "max_dimension": 32});
        let result = mcp.call("get_asset_evidence", args);
        let manifest = ok(&result);
        assert_eq!(manifest["status"], "ready", "{manifest}");
        let (s, over_rest) = rest(
            &app,
            "GET",
            &format!("/v1/assets/{id}/evidence?kind=model_views&views=2&max_dimension=32"),
            None,
        );
        assert_eq!((s, &over_rest), (200, &manifest), "one answer, two planes");
        let delivered = images(&result);
        assert_eq!(delivered.len(), 2, "the images come with the answer");
        for (rep, bytes) in manifest["representations"]
            .as_array()
            .unwrap()
            .iter()
            .zip(&delivered)
        {
            assert_eq!(&rest_bytes(&app, rep["url"].as_str().unwrap()), bytes);
        }
        assert!(manifest["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["code"] == "geometry_only"));
    }

    // The vocabulary, then a proposal the person approves.
    let vocab = ok(&mcp.call("get_vocabulary", json!({"media_type": "model_3d"})));
    let (_, rest_vocab) = rest(&app, "GET", "/v1/vocabulary?media_type=model_3d", None);
    assert_eq!(vocab, rest_vocab);
    assert_eq!(vocab["policy"], "extend_with_approval");
    let proposal = json!({"request_id": "70000000-0000-4000-8000-000000000001",
        "expected_revision": vocab["revision"],
        "changes": [{"kind": "trait", "namespace": "subject", "value": "tower", "scope": "model_3d"}]});
    let parked = ok(&mcp.call("propose_vocabulary_changes", proposal.clone()));
    let approved = approve(&app, &mut mcp, &parked);
    let (_, replay) = rest(&app, "POST", "/v1/vocabulary/proposals", Some(&proposal));
    assert_eq!(
        replay["result"], approved["result"],
        "a retry answers the receipt"
    );

    // Review the stand-in model's tags against the grown vocabulary.
    let vocab = ok(&mcp.call("get_vocabulary", json!({"media_type": "model_3d"})));
    let read = ok(&mcp.call("get_assets", json!({"asset_ids": ids})));
    let review = json!({"request_id": "70000000-0000-4000-8000-000000000002",
        "vocabulary_revision": vocab["revision"],
        "assets": read["assets"].as_array().unwrap().iter().map(|a| json!({
            "asset_id": a["id"], "expected_revision": a["annotation_revision"],
            "decisions": [
                {"namespace": "subject", "value": "tower", "source": "ai:stub",
                 "action": "accept", "reason": "the views show a tower"},
                {"namespace": "subject", "value": "wrong", "source": "ai:stub",
                 "action": "reject", "reason": "nothing in the views supports it"}]
        })).collect::<Vec<_>>()});
    let parked = ok(&mcp.call("review_tags", review.clone()));
    let reviewed = approve(&app, &mut mcp, &parked);
    assert_eq!(reviewed["result"]["reviewed_decisions"], 2 * MODELS);

    // Write the agent's own tag and a short description.
    let fresh = ok(&mcp.call("get_assets", json!({"asset_ids": ids})));
    let write = json!({"request_id": "70000000-0000-4000-8000-000000000003",
        "vocabulary_revision": vocab["revision"],
        "assets": fresh["assets"].as_array().unwrap().iter().map(|a| json!({
            "asset_id": a["id"], "expected_revision": a["annotation_revision"],
            "producer_id": "codex@test", "mode": "replace_producer",
            "tags": [{"namespace": "subject", "value": "tower"}],
            "description": "A box with a fin."
        })).collect::<Vec<_>>()});
    let parked = ok(&mcp.call("write_tags", write));
    approve(&app, &mut mcp, &parked);

    // Read back independently: the catalog file itself, through a reader of its own.
    let db = lodestash_engine::EngineConfig::under(&app.dir.path().join("app")).catalog;
    let reader = lodestash_core::catalog::Catalog::open_reader(&db).unwrap();
    for id in &ids {
        let mut rows: Vec<(String, String)> = reader
            .asset_tag_rows(*id)
            .unwrap()
            .into_iter()
            .map(|r| (r.source, r.value))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            vec![
                ("ai:codex@test".into(), "tower".into()),
                ("ai:stub".into(), "tower".into()),
                ("manual".into(), "wrong".into()),
            ],
            "the rejected AI tag is gone, the person's copy is not"
        );
        assert_eq!(
            reader.asset_description(*id).unwrap().as_deref(),
            Some("A box with a fin.")
        );
        let reviews = reader.tag_reviews(*id).unwrap();
        assert_eq!(reviews.len(), 2);
        assert!(reviews.iter().all(|r| r.reviewer == "ai:codex@test"));
    }
    let after = ok(&mcp.call("get_assets", json!({"asset_ids": ids})));
    for (a, b) in after["assets"]
        .as_array()
        .unwrap()
        .iter()
        .zip(read["assets"].as_array().unwrap())
    {
        assert_eq!(a["status"], b["status"], "an agent never confirms an asset");
        assert_ne!(a["status"], "confirmed");
        // The agent's write came after the review: the decisions are history now.
        assert!(a["tag_reviews"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["matches_current_revision"] == false));
    }
    for i in 0..MODELS {
        let on_disk =
            std::fs::read_to_string(app.dir.path().join(format!("tower{i}.obj"))).unwrap();
        assert_eq!(on_disk, MODEL, "the originals are never touched");
    }
    assert!(mcp.close().success());
}

/// Over `--http` the same tools answer the same way: evidence with its images, the vocabulary,
/// and a refusal as `isError` with the app's code.
#[test]
fn over_http_evidence_images_and_refusals_are_stdios() {
    let (app, ids) = analysis_app();
    let http = HttpMcp::spawn(&app.handshake, &app.no_app(), Some(TOKEN))
        .unwrap_or_else(|_| panic!("the server did not print its endpoint"));
    let init = http.request(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "analysis e2e", "version": "0"}}),
    );
    assert!(init["result"].is_object(), "{init}");

    let call = |id: i64, name: &str, args: Value| {
        http.request(id, "tools/call", json!({"name": name, "arguments": args}))["result"].clone()
    };
    let result = call(
        2,
        "get_asset_evidence",
        json!({"id": ids[0], "kind": "model_views", "views": 3, "max_dimension": 24}),
    );
    let manifest = ok(&result);
    assert_eq!(manifest["representations"].as_array().unwrap().len(), 3);
    assert_eq!(images(&result).len(), 3);

    let vocab = ok(&call(3, "get_vocabulary", json!({})));
    assert_eq!(
        vocab["writable_namespaces"]["person"],
        json!(lodestash_core::catalog::HUMAN_NAMESPACES)
    );
    let detail = ok(&call(4, "get_asset", json!({"id": ids[0]})));
    let refused = call(
        5,
        "review_tags",
        json!({"request_id": "70000000-0000-4000-8000-000000000009",
               "vocabulary_revision": vocab["revision"],
               "assets": [{"asset_id": ids[0], "expected_revision": detail["annotation_revision"],
                           "decisions": [{"namespace": "subject", "value": "wrong",
                                          "source": "manual", "action": "reject",
                                          "reason": "a person's tag"}]}]}),
    );
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(
        refused["structuredContent"]["error"]["code"],
        "protected_assignment"
    );
    assert!(http.close_and_time_exit().is_some());
}

/// Evidence for an agent whose bytes the person has not released: the manifest says `denied`, and
/// no image comes with it.
#[test]
fn without_released_bytes_evidence_is_denied_and_carries_no_image() {
    let (app, ids) = analysis_app();
    app.state
        .0
        .config_store()
        .update(|c| c.mcp_bytes_enabled = false)
        .unwrap();
    let mut mcp = Mcp::spawn(&app.handshake, &app.no_app());
    mcp.initialize();
    let result = mcp.call(
        "get_asset_evidence",
        json!({"id": ids[0], "kind": "model_views", "views": 2}),
    );
    let manifest = ok(&result);
    assert_eq!(manifest["status"], "denied");
    assert!(images(&result).is_empty());
    assert!(mcp.close().success());
}
