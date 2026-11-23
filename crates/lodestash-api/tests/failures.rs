//! Stage failures on the wire (v2 P8 Task 3, ADR-0028) through HTTP as the person: a stage that
//! failed shows on the asset, in the Identify progress and in the failure list, and the person's
//! retry clears it — each write read back by a separate call. Temp catalog, no model, no network:
//! the library's folder simply is not there.

mod common;

use axum::http::{Method, StatusCode};
use common::{rec, send, sign_in, ui, Fixture, ORIGIN};
use serde_json::{json, Value};

struct Lib {
    f: Fixture,
    cookie: String,
}

impl Lib {
    /// A library whose folder does not exist — a drive that is not plugged in.
    async fn unplugged() -> Lib {
        let f = Fixture::new(|cat, dir| {
            let gone = dir.join("unplugged");
            let src = cat
                .upsert_import_source("Quarry", &gone.to_string_lossy(), "folder")
                .unwrap();
            cat.record_crawl(
                src,
                None,
                &[rec("slate.png", "image"), rec("wall.png", "image")],
            )
            .unwrap();
        });
        let cookie = sign_in(&f).await;
        Lib { f, cookie }
    }

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        send(self.f.app(), ui(Method::GET, uri, &self.cookie, None, None)).await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        send(
            self.f.app(),
            ui(Method::POST, uri, &self.cookie, Some(ORIGIN), Some(body)),
        )
        .await
    }

    fn id(&self, name: &str) -> i64 {
        let cat = lodestash_core::catalog::Catalog::open_reader(&self.f.cfg.catalog).unwrap();
        let ids = cat.recent_asset_ids(100).unwrap();
        cat.asset_summaries_with_trash(&ids)
            .unwrap()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap()
            .id
    }

    /// One appraisal pass over the backlog, to its end.
    async fn identify(&self) {
        let (s, job) = self.post("/v1/identify/backlog", json!({})).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{job}");
        let done = self.f.settle(job["job_id"].as_str().unwrap()).await;
        assert_eq!(done["state"], "done", "{done}");
    }

    async fn detail(&self, name: &str) -> Value {
        let (s, d) = self
            .get(&format!("/v1/assets/{}/detail", self.id(name)))
            .await;
        assert_eq!(s, StatusCode::OK, "{d}");
        d
    }
}

/// The stages a failure list or a detail names.
fn stages(rows: &Value) -> Vec<&str> {
    rows.as_array()
        .map(|rows| rows.iter().filter_map(|r| r["stage"].as_str()).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_failed_stage_is_on_the_asset_in_the_progress_and_in_the_list() {
    let lib = Lib::unplugged().await;
    // Nothing has run: nothing has failed, and the detail does not carry the field at all.
    assert!(lib
        .detail("slate.png")
        .await
        .get("stage_failures")
        .is_none());
    let (_, progress) = lib.get("/v1/identify/progress").await;
    assert_eq!(progress["failed_assets"], 0, "{progress}");
    assert_eq!(progress["stage_failures"], json!([]));

    lib.identify().await;

    // On the asset: which stage, what kind, why, when.
    let detail = lib.detail("slate.png").await;
    let failures = &detail["stage_failures"];
    assert!(stages(failures).contains(&"metrics"), "{detail}");
    let metrics = failures
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["stage"] == "metrics")
        .unwrap();
    assert_eq!(metrics["kind"], "unreachable", "{metrics}");
    assert!(
        metrics["reason"]
            .as_str()
            .unwrap()
            .contains("library folder"),
        "{metrics}"
    );
    assert_eq!(metrics["attempts"], 1);
    assert!(metrics["failed_at"].as_i64().unwrap() > 0);
    // Not promoted on work nobody did.
    assert_eq!(detail["status"], "discovered", "{detail}");

    // In the progress: both assets, still in the backlog.
    let (s, progress) = lib.get("/v1/identify/progress").await;
    assert_eq!(s, StatusCode::OK, "{progress}");
    assert_eq!(progress["failed_assets"], 2, "{progress}");
    assert_eq!(progress["remaining"], 2, "{progress}");
    let metrics_count = progress["stage_failures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["stage"] == "metrics" && c["kind"] == "unreachable")
        .unwrap_or_else(|| panic!("no metrics count: {progress}"));
    assert_eq!(metrics_count["count"], 2);

    // In the list: every failure, with the asset's name; one stage on request.
    let (s, list) = lib.get("/v1/identify/failures").await;
    assert_eq!(s, StatusCode::OK, "{list}");
    assert_eq!(list["failed_assets"], 2, "{list}");
    assert_eq!(list["counts"], progress["stage_failures"]);
    let rows = list["failures"].as_array().unwrap();
    assert!(rows
        .iter()
        .any(|r| r["name"] == "wall.png" && r["stage"] == "metrics" && r["asset_id"].is_i64()));
    let (_, only) = lib.get("/v1/identify/failures?stage=metrics&limit=1").await;
    assert_eq!(stages(&only["failures"]), ["metrics"], "{only}");
    assert_eq!(only["failed_assets"], 2, "the total is not the page");
    let (s, e) = lib.get("/v1/identify/failures?stage=mystery").await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");

    // A second pass does not try again.
    lib.identify().await;
    let again = lib.detail("slate.png").await;
    assert!(again["stage_failures"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["attempts"] == 1));
}

#[tokio::test]
async fn the_person_retries_what_they_name_and_nothing_else() {
    let lib = Lib::unplugged().await;
    lib.identify().await;
    let slate = lib.id("slate.png");
    let before = stages(&lib.detail("slate.png").await["stage_failures"]).len();
    assert!(before >= 2, "more than one stage failed");

    // Which assets is said outright: an absent field never means "all".
    for body in [
        json!({}),
        json!({ "asset_ids": [] }),
        json!({ "all": false }),
        json!({ "stage": "metrics" }),
        json!({ "asset_ids": [slate], "all": true }),
        json!({ "asset_ids": [slate], "stage": "mystery" }),
    ] {
        let (s, e) = lib.post("/v1/identify/retry-failed", body.clone()).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{body} → {e}");
    }
    assert_eq!(
        stages(&lib.detail("slate.png").await["stage_failures"]).len(),
        before,
        "a refused retry cleared something"
    );

    // One asset, one stage.
    let (s, a) = lib
        .post(
            "/v1/identify/retry-failed",
            json!({ "asset_ids": [slate], "stage": "metrics" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(
        (a["changed"].as_u64(), a["op_id"].is_null()),
        (Some(1), true)
    );
    let detail = lib.detail("slate.png").await;
    assert!(
        !stages(&detail["stage_failures"]).contains(&"metrics"),
        "{detail}"
    );
    assert_eq!(stages(&detail["stage_failures"]).len(), before - 1);
    assert!(stages(&lib.detail("wall.png").await["stage_failures"]).contains(&"metrics"));

    // Everything.
    let (s, a) = lib
        .post("/v1/identify/retry-failed", json!({ "all": true }))
        .await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert!(a["changed"].as_u64().unwrap() >= 2, "{a}");
    assert!(lib.detail("wall.png").await.get("stage_failures").is_none());
    let (_, progress) = lib.get("/v1/identify/progress").await;
    assert_eq!(progress["failed_assets"], 0, "{progress}");

    // The retry only forgot: the next pass tries again, and — the folder is still not there —
    // fails again, once.
    lib.identify().await;
    let detail = lib.detail("slate.png").await;
    assert!(
        stages(&detail["stage_failures"]).contains(&"metrics"),
        "{detail}"
    );
}

/// A card can show that an asset failed without a detail read: `AssetSummary.failed_stages`
/// names the stages (absent when none), and `query_assets` with `failed: true` lists only such
/// assets. A retry clears both.
#[tokio::test]
async fn a_card_marks_its_failed_stages_and_the_library_filters_by_them() {
    let lib = Lib::unplugged().await;
    let page = |v: &Value| -> Vec<(String, Option<Value>)> {
        v["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                (
                    a["name"].as_str().unwrap().to_string(),
                    a.get("failed_stages").cloned(),
                )
            })
            .collect()
    };
    let (_, before) = lib.get("/v1/library/assets").await;
    assert!(
        page(&before).iter().all(|(_, f)| f.is_none()),
        "nothing has failed: the field is absent: {before}"
    );
    let (_, none) = lib.get("/v1/library/assets?failed=true").await;
    assert_eq!(none["total"], 0, "{none}");

    lib.identify().await;
    // Only slate's failures are kept; wall's are retried away.
    let (s, _) = lib
        .post(
            "/v1/identify/retry-failed",
            json!({ "asset_ids": [lib.id("wall.png")] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);

    let (s, failed) = lib.get("/v1/library/assets?failed=true").await;
    assert_eq!(s, StatusCode::OK, "{failed}");
    let rows = page(&failed);
    assert_eq!(rows.len(), 1, "{failed}");
    assert_eq!(rows[0].0, "slate.png");
    let marked = rows[0].1.clone().expect("the card is marked");
    assert!(
        marked.as_array().unwrap().contains(&json!("metrics")),
        "{marked}"
    );
    let (_, all) = lib.get("/v1/library/assets").await;
    let wall = page(&all)
        .into_iter()
        .find(|(n, _)| n == "wall.png")
        .unwrap();
    assert_eq!(wall.1, None, "a retried asset is not marked");

    lib.post("/v1/identify/retry-failed", json!({ "all": true }))
        .await;
    let (_, after) = lib.get("/v1/library/assets?failed=true").await;
    assert_eq!(after["total"], 0, "{after}");
}
