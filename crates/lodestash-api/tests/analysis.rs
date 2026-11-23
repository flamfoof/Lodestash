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

/// The legacy `add_tag` is held to the same vocabulary policy as `write_tags` (ENGINE-API §8.5,
/// ADR-0033): under `open` it writes as it always has; under `controlled` and
/// `extend_with_approval` a term that is not an applicable trait is `vocabulary_term_unknown`
/// and nothing is written — the one-tag path is not a way around the vocabulary — and a trait
/// that applies is written at once, still as `ai:legacy-agent`.
#[tokio::test]
async fn add_tag_is_held_to_the_vocabulary_policy() {
    let (f, model, _) = library();
    let add = |value: &str| json!({"namespace": "subject", "value": value});
    let tags_of = |v: Value| v["tag_provenance"].to_string();
    let uri = format!("/v1/assets/{model}/tags");

    f.engine
        .config_store()
        .update(|c| c.mcp_vocabulary_policy = "open".into())
        .unwrap();
    let (s, r) = f.post(&uri, add("brick")).await;
    assert_eq!((s, &r["changed"]), (StatusCode::OK, &json!(1)), "{r}");
    assert!(tags_of(detail(&f, model).await).contains("brick"));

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
        assert!(
            !tags_of(detail(&f, model).await).contains("slate"),
            "{policy}: refused, yet written"
        );
    }

    let (s, r) = f.send_ui_trait("slate").await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, r) = f.post(&uri, add("slate")).await;
    assert_eq!((s, &r["changed"]), (StatusCode::OK, &json!(1)), "{r}");
    let tags = tags_of(detail(&f, model).await);
    assert!(
        tags.contains("slate") && tags.contains("ai:legacy-agent"),
        "{tags}"
    );
}
