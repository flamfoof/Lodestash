//! Agent asset analysis over `/v1` (ENGINE-API §8.2, §8.5): evidence, the vocabulary, vocabulary
//! proposals, tag review and `write_tags` held to the vocabulary — ported from the v1 branch
//! `mcp-asset-analysis` onto the operation catalog. Every request is a bearer (agent) caller;
//! the person's approvals are the engine's own `approve_job` / `deny_job`.

mod common;

use axum::http::StatusCode;
use common::{get_req, rec, Fixture};
use lodestash_core::catalog::{HistoryOrigin, TagAssignment, TagBatch, TagBatchItem, TagMode};
use serde_json::{json, Value};
use tower::ServiceExt;

const RID_1: &str = "70000000-0000-4000-8000-000000000001";
const RID_2: &str = "70000000-0000-4000-8000-000000000002";
const RID_3: &str = "70000000-0000-4000-8000-000000000003";
const RID_4: &str = "70000000-0000-4000-8000-000000000004";

/// A small closed box with a fin on one corner, as OBJ — not symmetric, so two views differ.
const CUBE: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
v 0 3 0\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 5 1 4 8\nf 1 2 9\n";

fn ai_batch(asset: i64, source: &str, values: &[&str]) -> TagBatch {
    TagBatch {
        items: vec![TagBatchItem {
            asset_id: asset,
            source: source.into(),
            model_id: None,
            mode: TagMode::Append,
            tags: values
                .iter()
                .map(|v| TagAssignment {
                    namespace: "subject".into(),
                    value: (*v).into(),
                    confidence: Some(0.7),
                })
                .collect(),
            description: None,
            expected_revision: None,
        }],
        completes_queue: false,
        history: Some(HistoryOrigin::Background),
        receipt: None,
    }
}

/// One model (`tower.obj`, a real OBJ on disk) carrying a model's `tower` and `wrong` and the
/// person's `wrong`; one picture. `(fixture, model, picture)`.
fn library() -> (Fixture, i64, i64) {
    let (mut model, mut picture) = (0, 0);
    let f = Fixture::new(|c, dir| {
        std::fs::write(dir.join("tower.obj"), CUBE).unwrap();
        std::fs::write(dir.join("wall.png"), b"not really a png").unwrap();
        let src = c
            .upsert_import_source("Lib", dir.to_str().unwrap(), "folder")
            .unwrap();
        c.record_crawl(
            src,
            None,
            &[rec("tower.obj", "model_3d"), rec("wall.png", "image")],
        )
        .unwrap();
        let id = |name: &str| -> i64 {
            c.source_infos().unwrap();
            let rows = c.recent_asset_ids(10).unwrap();
            c.asset_summaries(&rows)
                .unwrap()
                .into_iter()
                .find(|r| r.name == name)
                .unwrap()
                .id
        };
        model = id("tower.obj");
        picture = id("wall.png");
        c.apply_tag_batch(&ai_batch(model, "ai:stub", &["tower", "wrong"]))
            .unwrap();
        c.apply_tag_batch(&TagBatch {
            items: vec![TagBatchItem {
                asset_id: model,
                source: "manual".into(),
                model_id: None,
                mode: TagMode::Append,
                tags: vec![TagAssignment::exact("subject", "wrong")],
                description: None,
                expected_revision: None,
            }],
            completes_queue: false,
            history: Some(HistoryOrigin::User),
            receipt: None,
        })
        .unwrap();
    });
    f.set_producer("codex@test");
    (f, model, picture)
}

async fn vocabulary(f: &Fixture) -> Value {
    let (s, v) = f.get("/v1/vocabulary?media_type=model_3d").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

async fn detail(f: &Fixture, id: i64) -> Value {
    let (s, v) = f.get(&format!("/v1/assets/{id}")).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

fn code(v: &Value) -> Option<&str> {
    v["error"]["code"].as_str()
}

async fn approve(f: &Fixture, parked: &Value) -> Value {
    assert_eq!(parked["state"], "awaiting_approval", "{parked}");
    let id = parked["job_id"].as_str().unwrap();
    f.engine.approve_job(id);
    let done = f.settle(id).await;
    assert_eq!(done["state"], "done", "{done}");
    done
}

/// The vocabulary read: one revision for the whole vocabulary whatever the filters, the
/// policy, the namespaces each author may write, and pages that refuse a cursor once the
/// vocabulary moved.
#[tokio::test]
async fn the_vocabulary_is_one_revision_paged_with_the_writable_namespaces() {
    let (f, _, _) = library();
    let v = vocabulary(&f).await;
    assert_eq!(v["policy"], "extend_with_approval", "the default");
    assert_eq!(
        v["writable_namespaces"]["person"],
        json!(lodestash_core::catalog::HUMAN_NAMESPACES),
        "the one list the tag editor reads"
    );
    assert_eq!(
        v["writable_namespaces"]["agent"],
        json!(lodestash_core::catalog::AI_NAMESPACES)
    );
    assert_eq!(v["traits"], json!([]));
    assert_eq!(v["categories"], json!([]), "no taxonomy is no categories");

    for value in ["arch", "tower", "gate"] {
        let (s, r) = f.send_ui_trait(value).await;
        assert_eq!(s, StatusCode::OK, "{r}");
    }
    let (_, all) = f.get("/v1/vocabulary").await;
    let (_, filtered) = f.get("/v1/vocabulary?media_type=audio&prefix=ar").await;
    assert_eq!(
        all["revision"], filtered["revision"],
        "filters never move the revision"
    );
    let (_, page) = f.get("/v1/vocabulary?limit=2").await;
    assert_eq!(page["traits"].as_array().unwrap().len(), 2);
    let cursor = page["next_cursor"].as_str().unwrap().to_string();
    let (s, rest) = f
        .get(&format!("/v1/vocabulary?limit=2&cursor={cursor}"))
        .await;
    assert_eq!(s, StatusCode::OK, "{rest}");
    assert_eq!(rest["traits"].as_array().unwrap().len(), 1);
    assert_eq!(rest["next_cursor"], Value::Null);
    f.send_ui_trait("keep").await;
    let (s, stale) = f
        .get(&format!("/v1/vocabulary?limit=2&cursor={cursor}"))
        .await;
    assert_eq!(
        (s, code(&stale)),
        (StatusCode::BAD_REQUEST, Some("invalid_cursor")),
        "a changed vocabulary invalidates a continuation"
    );
    for bad in ["limit=0", "limit=201", "media_type=video", "taxonomy_id=99"] {
        let (s, e) = f.get(&format!("/v1/vocabulary?{bad}")).await;
        assert_eq!(
            (s, code(&e)),
            (StatusCode::BAD_REQUEST, Some("invalid_argument")),
            "{bad}"
        );
    }
}

impl Fixture {
    /// The person creates a trait (the Traits screen's `upsert_trait`), through the UI session.
    async fn send_ui_trait(&self, value: &str) -> (StatusCode, Value) {
        let session = common::sign_in(self).await;
        let req = common::ui(
            axum::http::Method::POST,
            "/v1/traits",
            &session,
            Some(common::ORIGIN),
            Some(json!({"namespace": "subject", "value": value})),
        );
        common::send(self.app(), req).await
    }
}

/// Proposals: parked, approved, applied with real ids, replayed from their receipt; refused under
/// the controlled policy, on a stale revision, or a reused id with another body.
#[tokio::test]
async fn a_proposal_is_approved_once_and_replays_from_its_receipt() {
    let (f, _, _) = library();
    let v = vocabulary(&f).await;
    let proposal = json!({
        "request_id": RID_1, "expected_revision": v["revision"],
        "changes": [{"kind": "trait", "namespace": "subject", "value": "tower",
                     "scope": "model_3d", "teach": false}],
    });
    let (s, parked) = f.post("/v1/vocabulary/proposals", proposal.clone()).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    assert_eq!(parked["kind"], "propose_vocabulary_changes");
    assert_eq!(parked["detail"]["producer"], "ai:codex@test");
    assert!(
        vocabulary(&f).await["traits"]
            .as_array()
            .unwrap()
            .is_empty(),
        "nothing is written before the person approves"
    );
    let done = approve(&f, &parked).await;
    assert_eq!(done["result"]["changes"][0]["kind"], "trait");
    assert_eq!(done["result"]["changes"][0]["reused"], false);
    let after = vocabulary(&f).await;
    assert_eq!(after["revision"], done["result"]["revision"]);
    assert_eq!(after["traits"][0]["value"], "tower");

    let (s, replay) = f.post("/v1/vocabulary/proposals", proposal.clone()).await;
    assert_eq!(
        (s, replay["replayed"].as_bool()),
        (StatusCode::OK, Some(true))
    );
    assert_eq!(replay["result"], done["result"]);
    let mut other = proposal.clone();
    other["changes"][0]["value"] = json!("spire");
    let (s, e) = f.post("/v1/vocabulary/proposals", other.clone()).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("request_conflict"))
    );

    other["request_id"] = json!(RID_2);
    let (s, e) = f.post("/v1/vocabulary/proposals", other.clone()).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("vocabulary_conflict")),
        "the old revision is stale: {e}"
    );
    f.engine
        .config_store()
        .update(|c| c.mcp_vocabulary_policy = "controlled".into())
        .unwrap();
    other["expected_revision"] = vocabulary(&f).await["revision"].clone();
    let (s, e) = f.post("/v1/vocabulary/proposals", other.clone()).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::FORBIDDEN, Some("vocabulary_policy_denied"))
    );
    other["request_id"] = json!("not-a-uuid");
    let (s, e) = f.post("/v1/vocabulary/proposals", other).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    assert!(
        f.engine.jobs().awaiting_approval().is_empty(),
        "nothing refused was parked"
    );
}

/// Review: protected, missing and out-of-vocabulary targets are refused before anything is
/// parked; an approved review keeps the accepted AI tag, removes only the rejected AI
/// association (the person's copy stays), never confirms the asset, and reads back with whether
/// it still describes the asset — which a re-identification ends.
#[tokio::test]
async fn an_approved_review_keeps_accepts_removes_only_the_rejected_ai_tag_and_reads_back() {
    let (f, model, _) = library();
    let before = detail(&f, model).await;
    let rev = before["annotation_revision"].clone();
    let review = |vocab: &Value, decisions: Value| {
        json!({"request_id": RID_3, "vocabulary_revision": vocab,
               "assets": [{"asset_id": model, "expected_revision": rev, "decisions": decisions}]})
    };
    let accept = json!({"namespace": "subject", "value": "tower", "source": "ai:stub",
                        "action": "accept", "reason": "the views show a tower"});
    let reject = json!({"namespace": "subject", "value": "wrong", "source": "ai:stub",
                        "action": "reject", "reason": "nothing in the views is wrong"});
    let v = vocabulary(&f).await["revision"].clone();
    for (decisions, status, want) in [
        (
            json!([{"namespace": "subject", "value": "wrong", "source": "manual",
                    "action": "reject", "reason": "x"}]),
            StatusCode::FORBIDDEN,
            "protected_assignment",
        ),
        (
            json!([{"namespace": "subject", "value": "lava", "source": "ai:stub",
                    "action": "reject", "reason": "x"}]),
            StatusCode::BAD_REQUEST,
            "review_target_missing",
        ),
        (
            json!([accept.clone()]),
            StatusCode::UNPROCESSABLE_ENTITY,
            "vocabulary_term_unknown",
        ),
        (
            json!([{"namespace": "subject", "value": "tower", "source": "ai:stub",
                    "action": "keep", "reason": "x"}]),
            StatusCode::BAD_REQUEST,
            "invalid_argument",
        ),
    ] {
        let (s, e) = f.post("/v1/tags/review", review(&v, decisions)).await;
        assert_eq!((s, code(&e)), (status, Some(want)), "{e}");
    }
    assert!(f.engine.jobs().awaiting_approval().is_empty());

    // The term becomes a trait the approved way, then the review goes through.
    let (_, parked) = f
        .post(
            "/v1/vocabulary/proposals",
            json!({"request_id": RID_1, "expected_revision": v,
                   "changes": [{"kind": "trait", "namespace": "subject", "value": "tower",
                                "scope": "model_3d"}]}),
        )
        .await;
    approve(&f, &parked).await;
    let v = vocabulary(&f).await["revision"].clone();
    let body = review(&v, json!([accept, reject]));
    let (s, parked) = f.post("/v1/tags/review", body.clone()).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    assert_eq!(parked["detail"]["reviewer"], "ai:codex@test");
    assert_eq!(parked["detail"]["decisions"].as_array().unwrap().len(), 2);
    let done = approve(&f, &parked).await;
    assert_eq!(done["result"]["changed_assets"], json!([model]));
    assert_eq!(done["result"]["reviewed_decisions"], 2);
    let (s, replay) = f.post("/v1/tags/review", body).await;
    assert_eq!((s, &replay["result"]), (StatusCode::OK, &done["result"]));

    let after = detail(&f, model).await;
    let mut tags: Vec<(String, String)> = after["tag_provenance"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["source"].as_str().unwrap().into(),
                t["value"].as_str().unwrap().into(),
            )
        })
        .collect();
    tags.sort();
    assert_eq!(
        tags,
        vec![
            ("ai:stub".into(), "tower".into()),
            ("manual".into(), "wrong".into())
        ]
    );
    assert_eq!(
        after["status"], before["status"],
        "agent review never confirms"
    );
    let reviews = after["tag_reviews"].as_array().unwrap();
    assert_eq!(reviews.len(), 2);
    assert!(reviews
        .iter()
        .all(|r| r["matches_current_revision"] == true));
    assert!(reviews.iter().all(|r| r["reviewer"] == "ai:codex@test"));

    // A model proposes `wrong` again: the review is history now, not a claim.
    f.engine
        .writer()
        .run(lodestash_engine::writer::Op::TagBatch {
            batch: ai_batch(model, "ai:stub", &["wrong"]),
        })
        .unwrap();
    let again = detail(&f, model).await;
    assert!(again["tag_reviews"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["matches_current_revision"] == false));
}

/// `write_tags` is held to the vocabulary: no revision is refused, a stale one is a conflict, a
/// term outside it is unknown — and the first approved write still lands.
#[tokio::test]
async fn write_tags_carries_the_vocabulary_revision_and_its_terms_must_fit() {
    let (f, model, _) = library();
    let rev = detail(&f, model).await["annotation_revision"].clone();
    let v = vocabulary(&f).await["revision"].clone();
    let body = |request: &str, vocab: Value, value: &str| {
        json!({"request_id": request, "vocabulary_revision": vocab, "assets": [{
            "asset_id": model, "expected_revision": rev, "producer_id": "codex@test",
            "mode": "append", "tags": [{"namespace": "subject", "value": value}],
            "description": "A square tower."}]})
    };
    let (s, e) = f
        .post("/v1/tags/batch", body(RID_4, Value::Null, "tower"))
        .await;
    assert_eq!(
        (s, code(&e)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("vocabulary_term_unknown")
        ),
        "no revision is no exemption from the policy: {e}"
    );
    let (s, e) = f
        .post("/v1/tags/batch", body(RID_4, json!("  "), "tower"))
        .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::BAD_REQUEST, Some("invalid_argument")),
        "{e}"
    );
    let (s, e) = f
        .post("/v1/tags/batch", body(RID_4, json!("v2-stale"), "tower"))
        .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("vocabulary_conflict")),
        "{e}"
    );
    let (s, e) = f
        .post("/v1/tags/batch", body(RID_4, v.clone(), "tower"))
        .await;
    assert_eq!(
        (s, code(&e)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("vocabulary_term_unknown")
        ),
        "{e}"
    );
    f.engine
        .config_store()
        .update(|c| c.mcp_vocabulary_policy = "open".into())
        .unwrap();
    let open = vocabulary(&f).await["revision"].clone();
    assert_ne!(open, v, "the policy is part of the revision");
    let (s, parked) = f.post("/v1/tags/batch", body(RID_4, open, "tower")).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    let done = approve(&f, &parked).await;
    assert_eq!(done["result"]["changed_assets"], json!([model]));
    assert_eq!(detail(&f, model).await["description"], "A square tower.");
}

/// `vocabulary_revision` is recommended, not required (a `/v1` request valid before §8.5 shipped
/// stays valid): without it a write whose terms fit the policy is accepted and lands even though
/// the vocabulary moved meanwhile; one whose terms do not fit is refused at the request, and one
/// the policy stopped admitting by the time it is written fails then, writing nothing.
#[tokio::test]
async fn write_tags_without_a_revision_is_held_to_the_policy_as_it_stands() {
    let (f, model, _) = library();
    f.engine
        .config_store()
        .update(|c| c.mcp_vocabulary_policy = "open".into())
        .unwrap();
    let rev = detail(&f, model).await["annotation_revision"].clone();
    // A v1-era body: no `vocabulary_revision` at all.
    let body = |request: &str, value: &str| {
        json!({"request_id": request, "assets": [{
            "asset_id": model, "expected_revision": rev, "producer_id": "codex@test",
            "mode": "append", "tags": [{"namespace": "subject", "value": value}]}]})
    };

    let (s, parked) = f.post("/v1/tags/batch", body(RID_1, "brick")).await;
    assert_eq!(s, StatusCode::ACCEPTED, "fits the policy: {parked}");
    // The vocabulary moves before the person approves: no revision was carried, so no conflict.
    let (s, r) = f.send_ui_trait("gate").await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let done = approve(&f, &parked).await;
    assert_eq!(done["result"]["changed_assets"], json!([model]));
    let tags = detail(&f, model).await["tag_provenance"].to_string();
    assert!(tags.contains("brick"), "{tags}");

    f.engine
        .config_store()
        .update(|c| c.mcp_vocabulary_policy = "controlled".into())
        .unwrap();
    let rev = detail(&f, model).await["annotation_revision"].clone();
    let body = |request: &str, value: &str| {
        json!({"request_id": request, "assets": [{
            "asset_id": model, "expected_revision": rev, "producer_id": "codex@test",
            "mode": "append", "tags": [{"namespace": "subject", "value": value}]}]})
    };
    let (s, e) = f.post("/v1/tags/batch", body(RID_2, "slate")).await;
    assert_eq!(
        (s, code(&e)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("vocabulary_term_unknown")
        ),
        "outside the policy: {e}"
    );

    // Admissible at the request (a trait), no longer at the write (the trait is gone): refused
    // in the writer's transaction, nothing written.
    let (_, r) = f.send_ui_trait("slate").await;
    let (s, parked) = f.post("/v1/tags/batch", body(RID_3, "slate")).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked} {r}");
    let slate = vocabulary(&f).await["traits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["value"] == "slate")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let session = common::sign_in(&f).await;
    let (s, r) = common::send(
        f.app(),
        common::ui(
            axum::http::Method::POST,
            &format!("/v1/traits/{slate}/demote"),
            &session,
            Some(common::ORIGIN),
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let id = parked["job_id"].as_str().unwrap();
    f.engine.approve_job(id);
    let failed = f.settle(id).await;
    assert_eq!(failed["state"], "error", "{failed}");
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("vocabulary_term_unknown"),
        "{failed}"
    );
    assert!(!detail(&f, model).await["tag_provenance"]
        .to_string()
        .contains("slate"));
}

/// A tool switched off while its request waited is refused when approved, and writes nothing.
#[tokio::test]
async fn a_tool_switched_off_before_approval_writes_nothing() {
    let (f, _, _) = library();
    let v = vocabulary(&f).await["revision"].clone();
    let (_, parked) = f
        .post(
            "/v1/vocabulary/proposals",
            json!({"request_id": RID_1, "expected_revision": v,
                   "changes": [{"kind": "trait", "namespace": "subject", "value": "tower"}]}),
        )
        .await;
    f.disable(&["propose_vocabulary_changes"]);
    let id = parked["job_id"].as_str().unwrap();
    f.engine.approve_job(id);
    let failed = f.settle(id).await;
    assert_eq!(failed["state"], "error", "{failed}");
    assert!(failed["error"].as_str().unwrap().contains("tool_disabled"));
    f.disable(&[]);
    assert!(vocabulary(&f).await["traits"]
        .as_array()
        .unwrap()
        .is_empty());
}

/// Evidence: `denied` before any byte is read until bytes are released; then model views whose
/// URLs serve exactly the advertised images, honestly labelled geometry-only; a text file's
/// bounded text; and the kinds that do not fit the asset refused.
#[tokio::test]
async fn evidence_is_denied_then_delivers_the_advertised_views() {
    let (f, model, picture) = library();
    let (s, denied) = f
        .get(&format!(
            "/v1/assets/{model}/evidence?kind=model_views&views=2"
        ))
        .await;
    assert_eq!(s, StatusCode::OK, "{denied}");
    assert_eq!(denied["status"], "denied");
    assert_eq!(denied["representations"], json!([]));
    assert_eq!(denied["limitations"][0]["code"], "bytes_not_released");
    assert_eq!(denied["file_resource_uri"], format!("asset://{model}/file"));

    f.release_bytes(true);
    let (s, m) = f
        .get(&format!(
            "/v1/assets/{model}/evidence?kind=model_views&views=2&max_dimension=32"
        ))
        .await;
    assert_eq!(s, StatusCode::OK, "{m}");
    assert_eq!(m["status"], "ready", "{m}");
    assert_eq!(
        m["analysis_revision"],
        detail(&f, model).await["analysis_revision"]
    );
    let reps = m["representations"].as_array().unwrap();
    assert_eq!(reps.len(), 2);
    assert!(m["limitations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["code"] == "geometry_only"));
    let mut seen = Vec::new();
    for r in reps {
        assert_eq!(
            (r["width"].as_u64(), r["height"].as_u64()),
            (Some(32), Some(32))
        );
        let res = f
            .app()
            .oneshot(get_req(r["url"].as_str().unwrap(), Some(&f.token()), None))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{}", r["url"]);
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "a real PNG");
        let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!(
            (side(16), side(20)),
            (32, 32),
            "the IHDR says what the manifest said"
        );
        seen.push(bytes);
    }
    assert_ne!(seen[0], seen[1], "two views are two pictures");
    // The same request draws nothing new: the files are the cache's.
    let (_, again) = f
        .get(&format!(
            "/v1/assets/{model}/evidence?kind=model_views&views=2&max_dimension=32"
        ))
        .await;
    assert_eq!(again["representations"], m["representations"]);

    let (_, text) = f
        .get(&format!("/v1/assets/{model}/evidence?kind=text"))
        .await;
    assert_eq!(text["text"]["content"], CUBE);
    assert_eq!(text["text"]["truncated"], false);

    for (uri, status, want) in [
        (
            format!("/v1/assets/{picture}/evidence?kind=model_views"),
            StatusCode::UNPROCESSABLE_ENTITY,
            "unsupported_evidence",
        ),
        (
            format!("/v1/assets/{model}/evidence?views=5"),
            StatusCode::BAD_REQUEST,
            "invalid_argument",
        ),
        (
            format!("/v1/assets/{model}/evidence?max_dimension=2048"),
            StatusCode::BAD_REQUEST,
            "invalid_argument",
        ),
        (
            format!("/v1/assets/{model}/evidence?kind=video"),
            StatusCode::BAD_REQUEST,
            "invalid_argument",
        ),
        (
            "/v1/assets/999999/evidence".to_string(),
            StatusCode::NOT_FOUND,
            "asset_not_found",
        ),
    ] {
        let (s, e) = f.get(&uri).await;
        assert_eq!((s, code(&e)), (status, Some(want)), "{uri}: {e}");
    }
    let original = std::fs::read_to_string(f.dir.path().join("tower.obj")).unwrap();
    assert_eq!(original, CUBE, "the original is never touched");
}

fn add(value: &str) -> Value {
    json!({"namespace": "subject", "value": value})
}

/// The `(source, value)` tags `id` carries whose value is `value`.
async fn holders(f: &Fixture, id: i64, value: &str) -> Vec<String> {
    sorted_tags(&detail(f, id).await)
        .into_iter()
        .filter(|(_, v)| v == value)
        .map(|(s, _)| s)
        .collect()
}

/// The `add_tag` jobs the engine holds.
fn add_tag_jobs(f: &Fixture) -> usize {
    f.engine
        .jobs()
        .list()
        .iter()
        .filter(|j| j.kind == "add_tag")
        .count()
}

/// KANBAN R21, ADR-0047 (pre-release review S2): an agent's `add_tag` is a write the person
/// approves. With no producer it is refused and parks nothing; with one it answers `202` with a
/// job `awaiting_approval` and writes nothing; the prompt previews the one tag it adds, credited
/// to the producer; denied, nothing is written; approved, exactly that tag is written as
/// `ai:<producer>` — never `ai:legacy-agent`, never the person — and the asset is not confirmed.
/// An asset that changed while it waited is stale in the preview and refused at approval; a tool
/// switched off while it waited writes nothing.
#[tokio::test]
async fn an_agents_add_tag_waits_for_approval_and_writes_as_its_producer() {
    use axum::http::Method;
    let (f, model, _) = library();
    f.open_vocabulary();
    let uri = format!("/v1/assets/{model}/tags");
    let before = detail(&f, model).await;

    // No producer: nobody to credit, so nothing is asked of the person.
    f.engine
        .config_store()
        .update(|c| c.agent_producer_id = None)
        .unwrap();
    let (s, e) = f.post(&uri, add("brick")).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("producer_not_configured")),
        "{e}"
    );
    assert_eq!(add_tag_jobs(&f), 0, "a refused request parked a job");
    f.set_producer("codex@test");

    // Parked: 202, a job waiting on the person, nothing written.
    let (s, parked) = f.post(&uri, add("brick")).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    assert_eq!(
        (&parked["kind"], &parked["state"]),
        (&json!("add_tag"), &json!("awaiting_approval")),
        "{parked}"
    );
    assert_eq!(holders(&f, model, "brick").await, Vec::<String>::new());
    assert_eq!(
        detail(&f, model).await["annotation_revision"],
        before["annotation_revision"]
    );
    let id = parked["job_id"].as_str().unwrap().to_string();

    // The prompt's preview: the one tag, added, as the producer's.
    let (s, p) = as_person(&f, Method::GET, &format!("/v1/jobs/{id}/preview"), None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(
        (&p["kind"], &p["producer"], &p["assets_total"]),
        (&json!("add_tag"), &json!("ai:codex@test"), &json!(1)),
        "{p}"
    );
    let a = &p["assets"][0];
    assert_eq!(
        (&a["asset_id"], &a["mode"], &a["stale"]),
        (&json!(model), &json!("append"), &json!(false))
    );
    assert_eq!(
        a["tags"],
        json!([{"namespace": "subject", "value": "brick", "source": "ai:codex@test",
                "change": "add", "reason": null}])
    );

    // Denied: nothing written, for good.
    let (_, denied) = f.post(&uri, add("granite")).await;
    f.engine.deny_job(denied["job_id"].as_str().unwrap());
    assert_eq!(
        f.settle(denied["job_id"].as_str().unwrap()).await["state"],
        "cancelled"
    );
    assert_eq!(holders(&f, model, "granite").await, Vec::<String>::new());

    // Approved: exactly that tag, as the producer's, and nothing confirmed.
    let done = approve(&f, &parked).await;
    assert_eq!(done["result"]["changed_assets"], json!([model]), "{done}");
    assert_eq!(holders(&f, model, "brick").await, vec!["ai:codex@test"]);
    let after = detail(&f, model).await;
    assert!(!after.to_string().contains("ai:legacy-agent"), "{after}");
    assert_eq!(
        after["status"], before["status"],
        "approving never confirms"
    );

    // Changed while it waited: stale in the preview, refused at approval.
    let (_, parked) = f.post(&uri, add("basalt")).await;
    let id = parked["job_id"].as_str().unwrap().to_string();
    let (s, w) = as_person(
        &f,
        Method::POST,
        "/v1/tags/assign",
        Some(json!({"asset_ids": [model], "value": "mine"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let (_, p) = as_person(&f, Method::GET, &format!("/v1/jobs/{id}/preview"), None).await;
    assert_eq!(p["assets"][0]["stale"], true, "{p}");
    f.engine.approve_job(&id);
    let refused = f.settle(&id).await;
    assert_eq!(refused["state"], "error", "{refused}");
    assert!(
        refused["error"].as_str().unwrap().contains("revision"),
        "{refused}"
    );
    assert_eq!(holders(&f, model, "basalt").await, Vec::<String>::new());

    // Switched off while it waited: the person's later "no" wins.
    let (_, parked) = f.post(&uri, add("marble")).await;
    f.disable(&["add_tag"]);
    let id = parked["job_id"].as_str().unwrap();
    f.engine.approve_job(id);
    let off = f.settle(id).await;
    assert_eq!(off["state"], "error", "{off}");
    assert!(
        off["error"].as_str().unwrap().contains("tool_disabled"),
        "{off}"
    );
    assert_eq!(holders(&f, model, "marble").await, Vec::<String>::new());
    // And switched off, the request is refused at the door.
    let (s, e) = f.post(&uri, add("marble")).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::FORBIDDEN, Some("tool_disabled"))
    );
}

/// An agent's `add_tag` is held to the vocabulary policy as `write_tags` is (ENGINE-API §8.5,
/// ADR-0033, ADR-0047): under `controlled` and `extend_with_approval` a term that is not an
/// applicable trait is `vocabulary_term_unknown` at the request — no job, nothing to approve —
/// and a trait that applies parks, and once approved is written as the producer's.
#[tokio::test]
async fn add_tag_is_held_to_the_vocabulary_policy() {
    let (f, model, _) = library();
    let uri = format!("/v1/assets/{model}/tags");
    for policy in ["controlled", "extend_with_approval"] {
        f.engine
            .config_store()
            .update(|c| c.mcp_vocabulary_policy = policy.into())
            .unwrap();
        let (s, e) = f.post(&uri, add("slate")).await;
        assert_eq!(
            (s, code(&e)),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Some("vocabulary_term_unknown")
            ),
            "{policy}: {e}"
        );
        assert_eq!(add_tag_jobs(&f), 0, "{policy}: a refused term parked a job");
    }

    let (s, r) = f.send_ui_trait("slate").await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, parked) = f.post(&uri, add("slate")).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    assert_eq!(holders(&f, model, "slate").await, Vec::<String>::new());
    approve(&f, &parked).await;
    assert_eq!(holders(&f, model, "slate").await, vec!["ai:codex@test"]);
}

/// The person's own `add_tag` is unchanged by ADR-0047: written at once (`200`, `{changed}`), no
/// job and no prompt, as `ai:legacy-agent` as before — and still held to the policy (ADR-0033).
#[tokio::test]
async fn the_persons_add_tag_is_immediate() {
    use axum::http::Method;
    let (f, model, _) = library();
    f.open_vocabulary();
    let uri = format!("/v1/assets/{model}/tags");
    let (s, r) = as_person(&f, Method::POST, &uri, Some(add("brick"))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r, json!({"changed": 1}));
    assert_eq!(holders(&f, model, "brick").await, vec!["ai:legacy-agent"]);
    assert_eq!(add_tag_jobs(&f), 0, "the person's write parked a job");

    f.engine
        .config_store()
        .update(|c| c.mcp_vocabulary_policy = "controlled".into())
        .unwrap();
    let (s, e) = as_person(&f, Method::POST, &uri, Some(add("slate"))).await;
    assert_eq!(
        (s, code(&e)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("vocabulary_term_unknown")
        ),
        "{e}"
    );
}

/// A request as the person's own session makes it (the UI's cookie, the app's origin).
async fn as_person(
    f: &Fixture,
    method: axum::http::Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let session = common::sign_in(f).await;
    let origin = (method != axum::http::Method::GET).then_some(common::ORIGIN);
    common::send(f.app(), common::ui(method, uri, &session, origin, body)).await
}

fn sorted_tags(detail: &Value) -> Vec<(String, String)> {
    let mut tags: Vec<(String, String)> = detail["tag_provenance"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["source"].as_str().unwrap().into(),
                t["value"].as_str().unwrap().into(),
            )
        })
        .collect();
    tags.sort();
    tags
}

/// The approval prompt's preview (UI-SPEC §11.6b, R9): what a waiting `write_tags` would do —
/// per asset, the tags of the one producer it writes as that it adds, removes and keeps, the
/// caption it writes, and how many other sources' tags it leaves — worked out against what is
/// stored **now**. Reading it writes nothing and decides nothing; it is the person's alone; a
/// decided job has none. An asset that changed since the agent read it says so.
#[tokio::test]
async fn a_waiting_writes_preview_is_its_diff_against_what_is_stored_and_applies_nothing() {
    use axum::http::Method;
    let (f, model, picture) = library();
    f.open_vocabulary();
    // The producer already holds `old` and `tower` on the model.
    f.engine
        .writer()
        .run(lodestash_engine::writer::Op::TagBatch {
            batch: ai_batch(model, "ai:codex@test", &["old", "tower"]),
        })
        .unwrap();
    let (model_before, picture_before) = (detail(&f, model).await, detail(&f, picture).await);
    let body = json!({"request_id": RID_1, "assets": [
        {"asset_id": model, "expected_revision": model_before["annotation_revision"],
         "producer_id": "codex@test", "mode": "replace_producer",
         "tags": [{"namespace": "subject", "value": "tower"},
                  {"namespace": "Subject", "value": "Stone_Arch"},
                  {"namespace": "subject", "value": " stone arch "}],
         "description": "A square tower."},
        {"asset_id": picture, "expected_revision": picture_before["annotation_revision"],
         "producer_id": "codex@test", "mode": "append",
         "tags": [{"namespace": "material", "value": "brick"}]}]});
    let (s, parked) = f.post("/v1/tags/batch", body).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    let id = parked["job_id"].as_str().unwrap().to_string();
    let uri = format!("/v1/jobs/{id}/preview");

    let (s, p) = as_person(&f, Method::GET, &uri, None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(
        (&p["kind"], &p["producer"], &p["origin"], &p["assets_total"]),
        (
            &json!("write_tags"),
            &json!("ai:codex@test"),
            &json!("agent"),
            &json!(2)
        )
    );
    let changes = |a: &Value| -> Vec<(String, String)> {
        a["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                assert_eq!(t["source"], "ai:codex@test", "{t}");
                (
                    t["change"].as_str().unwrap().into(),
                    format!(
                        "{}:{}",
                        t["namespace"].as_str().unwrap(),
                        t["value"].as_str().unwrap()
                    ),
                )
            })
            .collect()
    };
    let m = &p["assets"][0];
    assert_eq!(
        (&m["asset_id"], &m["name"]),
        (&json!(model), &json!("tower.obj"))
    );
    assert_eq!(
        changes(m),
        vec![
            ("keep".into(), "subject:tower".into()),
            ("add".into(), "subject:Stone Arch".into()),
            ("remove".into(), "subject:old".into()),
        ],
        "two spellings of one label are one; replace_producer drops `old`"
    );
    assert_eq!(
        m["other_tags"], 3,
        "ai:stub's two and the person's one stay"
    );
    assert_eq!(
        m["description"],
        json!({"before": null, "after": "A square tower."})
    );
    assert_eq!(
        (&m["mode"], &m["stale"]),
        (&json!("replace_producer"), &json!(false))
    );
    let pic = &p["assets"][1];
    assert_eq!(changes(pic), vec![("add".into(), "material:brick".into())]);
    assert_eq!(
        (&pic["description"], &pic["stale"]),
        (&Value::Null, &json!(false))
    );

    // Nothing was applied: the tags and revisions as they were, the job still waiting.
    let model_now = detail(&f, model).await;
    assert_eq!(sorted_tags(&model_now), sorted_tags(&model_before));
    assert_eq!(
        model_now["annotation_revision"],
        model_before["annotation_revision"]
    );
    assert_eq!(model_now["description"], model_before["description"]);
    assert_eq!(
        detail(&f, picture).await["annotation_revision"],
        picture_before["annotation_revision"]
    );
    let (_, status) = f.get(&format!("/v1/jobs/{id}")).await;
    assert_eq!(status["state"], "awaiting_approval", "{status}");

    // The agent cannot read it: approving is the person's business.
    let (s, e) = f.get(&uri).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{e}");

    // Approved, exactly that is written — and approval confirms nothing.
    let done = approve(&f, &parked).await;
    assert_eq!(done["result"]["changed_assets"], json!([model, picture]));
    let after = detail(&f, model).await;
    let tags = sorted_tags(&after);
    assert!(
        tags.contains(&("ai:codex@test".into(), "Stone Arch".into())),
        "{tags:?}"
    );
    assert!(
        !tags.contains(&("ai:codex@test".into(), "old".into())),
        "{tags:?}"
    );
    assert_eq!(after["description"], "A square tower.");
    assert_eq!(
        after["status"], model_before["status"],
        "approving never confirms"
    );

    // A decided job has nothing to preview; an unknown one is not found.
    let (s, e) = as_person(&f, Method::GET, &uri, None).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    let (s, e) = as_person(&f, Method::GET, "/v1/jobs/write_tags_00/preview", None).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::NOT_FOUND, Some("job_not_found")),
        "{e}"
    );

    // Against what is stored now: the producer's `brick` written since the request is kept, not
    // added — and the picture changed since the agent read it, so approving would be refused.
    let rev = detail(&f, picture).await["annotation_revision"].clone();
    let (_, parked) = f
        .post(
            "/v1/tags/batch",
            json!({"request_id": RID_2, "assets": [
                {"asset_id": picture, "expected_revision": rev, "producer_id": "codex@test",
                 "mode": "append", "tags": [{"namespace": "material", "value": "brick"},
                                            {"namespace": "material", "value": "clay"}]}]}),
        )
        .await;
    let id = parked["job_id"].as_str().unwrap().to_string();
    f.engine
        .writer()
        .run(lodestash_engine::writer::Op::TagBatch {
            batch: ai_batch(picture, "ai:codex@test", &["clay"]),
        })
        .unwrap();
    let (s, p) = as_person(&f, Method::GET, &format!("/v1/jobs/{id}/preview"), None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let pic = &p["assets"][0];
    assert_eq!(
        changes(pic),
        vec![
            ("keep".into(), "material:brick".into()),
            ("add".into(), "material:clay".into()),
        ],
        "`clay` was written under `subject`, so the proposal's `material:clay` is still new"
    );
    assert_eq!(pic["stale"], true, "{pic}");
    let (s, denied) = as_person(
        &f,
        Method::POST,
        &format!("/v1/jobs/{id}/deny"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        (s, &denied["state"]),
        (StatusCode::OK, &json!("cancelled")),
        "{denied}"
    );
}

/// A review and a proposal preview as what they would do: a rejection removes the one
/// association it names (with its reason), an acceptance keeps it; a proposal's changes are
/// listed with where a category would go.
#[tokio::test]
async fn a_waiting_review_and_proposal_preview_their_decisions_and_changes() {
    use axum::http::Method;
    let (f, model, _) = library();
    f.open_vocabulary();
    let v = vocabulary(&f).await["revision"].clone();
    let rev = detail(&f, model).await["annotation_revision"].clone();
    let (s, parked) = f
        .post(
            "/v1/tags/review",
            json!({"request_id": RID_3, "vocabulary_revision": v, "assets": [{
                "asset_id": model, "expected_revision": rev, "decisions": [
                    {"namespace": "subject", "value": "tower", "source": "ai:stub",
                     "action": "accept", "reason": "the views show a tower"},
                    {"namespace": "subject", "value": "wrong", "source": "ai:stub",
                     "action": "reject", "reason": "nothing is wrong"}]}]}),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    let id = parked["job_id"].as_str().unwrap();
    let (s, p) = as_person(&f, Method::GET, &format!("/v1/jobs/{id}/preview"), None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(
        (&p["kind"], &p["producer"]),
        (&json!("review_tags"), &json!("ai:codex@test"))
    );
    let a = &p["assets"][0];
    let got: Vec<(&str, &str, &str, &str)> = a["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["change"].as_str().unwrap(),
                t["value"].as_str().unwrap(),
                t["source"].as_str().unwrap(),
                t["reason"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ("keep", "tower", "ai:stub", "the views show a tower"),
            ("remove", "wrong", "ai:stub", "nothing is wrong"),
        ]
    );
    assert_eq!(
        (&a["other_tags"], &a["stale"]),
        (&json!(1), &json!(false)),
        "the person's `wrong` stays"
    );
    f.engine.deny_job(id);

    let (s, created) = as_person(
        &f,
        Method::POST,
        "/v1/taxonomies",
        Some(json!({"name": "Kit"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{created}");
    let (_, list) = as_person(&f, Method::GET, "/v1/taxonomies", None).await;
    let taxonomy = list["taxonomies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Kit")
        .and_then(|t| t["id"].as_i64())
        .expect("the taxonomy");
    let v = vocabulary(&f).await["revision"].clone();
    let (s, parked) = f
        .post(
            "/v1/vocabulary/proposals",
            json!({"request_id": RID_4, "expected_revision": v, "changes": [
                {"kind": "trait", "namespace": "subject", "value": "tower", "scope": "model_3d",
                 "usage_note": "a tall narrow building", "teach": true},
                {"kind": "category", "taxonomy_id": taxonomy, "parent_id": null, "label": "Ruins",
                 "reason": "broken buildings"}]}),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
    let id = parked["job_id"].as_str().unwrap();
    let (s, p) = as_person(&f, Method::GET, &format!("/v1/jobs/{id}/preview"), None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(
        p["vocabulary"],
        json!([
            {"kind": "trait", "term": "subject:tower", "scope": "model_3d", "teach": true,
             "note": "a tall narrow building", "parent": null},
            {"kind": "category", "term": "Ruins", "scope": null, "teach": false,
             "note": "broken buildings", "parent": "Kit"},
        ])
    );
    assert!(p["assets"].as_array().unwrap().is_empty());
    assert!(
        vocabulary(&f).await["traits"]
            .as_array()
            .unwrap()
            .is_empty(),
        "nothing applied"
    );
}

/// The agent producer is the person's setting (R9): set through `update_settings`, refused when
/// it is one of the app's own taggers' names, read back by the bridge status — and checked again
/// when a waiting write is approved: renamed meanwhile, the write fails and nothing is written.
#[tokio::test]
async fn the_agent_producer_is_set_in_settings_and_checked_again_at_approval() {
    use axum::http::Method;
    let (f, model, _) = library();
    f.open_vocabulary();
    let (_, settings) = as_person(&f, Method::GET, "/v1/settings", None).await;
    assert_eq!(settings["agent_producer_id"], "codex@test");
    let with = |id: Value| {
        let mut s = settings.clone();
        s["agent_producer_id"] = id;
        s
    };
    for bad in [
        "siglip-zeroshot",
        "ollama@localhost:11434",
        "codex on my pc",
    ] {
        let (s, e) = as_person(&f, Method::PUT, "/v1/settings", Some(with(json!(bad)))).await;
        assert_eq!(
            (s, code(&e)),
            (StatusCode::BAD_REQUEST, Some("invalid_argument")),
            "{bad}: {e}"
        );
    }
    let (s, stored) = as_person(
        &f,
        Method::PUT,
        "/v1/settings",
        Some(with(json!(" codex@pc "))),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert_eq!(stored["agent_producer_id"], "codex@pc");
    let (_, bridge) = as_person(&f, Method::GET, "/v1/bridge", None).await;
    assert_eq!(bridge["agent_producer"], "codex@pc");

    let rev = detail(&f, model).await["annotation_revision"].clone();
    let body = |producer: &str| {
        json!({"request_id": RID_1, "assets": [{"asset_id": model, "expected_revision": rev,
               "producer_id": producer, "mode": "append",
               "tags": [{"namespace": "subject", "value": "keep"}]}]})
    };
    let (s, e) = f.post("/v1/tags/batch", body("codex@test")).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::FORBIDDEN, Some("producer_mismatch")),
        "{e}"
    );
    let (s, parked) = f.post("/v1/tags/batch", body("codex@pc")).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{parked}");

    let (s, _) = as_person(
        &f,
        Method::PUT,
        "/v1/settings",
        Some(with(json!("claude@pc"))),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let id = parked["job_id"].as_str().unwrap();
    f.engine.approve_job(id);
    let failed = f.settle(id).await;
    assert_eq!(failed["state"], "error", "{failed}");
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("producer_mismatch"),
        "{failed}"
    );
    assert!(!sorted_tags(&detail(&f, model).await)
        .iter()
        .any(|(s, _)| s == "ai:codex@pc"));

    // Cleared, no agent can write.
    let (s, cleared) = as_person(&f, Method::PUT, "/v1/settings", Some(with(json!("")))).await;
    assert_eq!(
        (s, &cleared["agent_producer_id"]),
        (StatusCode::OK, &Value::Null)
    );
    let (s, e) = f
        .post(
            "/v1/tags/batch",
            json!({"request_id": RID_2, "assets": [{"asset_id": model,
              "expected_revision": rev, "producer_id": "claude@pc", "mode": "append",
              "tags": [{"namespace": "subject", "value": "keep"}]}]}),
        )
        .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("producer_not_configured")),
        "{e}"
    );
}
