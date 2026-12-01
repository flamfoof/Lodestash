//! The Identify screen's operations (v2 P7 API plan, slice 3) through HTTP as the person, on a
//! temp catalog with no model loaded. No test here reaches a network: the one that configures a
//! cloud endpoint only reads the estimate, and never starts a pass.

mod common;

use axum::http::{Method, StatusCode};
use common::{rec, send, sign_in, ui, Fixture, ORIGIN};
use serde_json::{json, Value};

struct Ident {
    f: Fixture,
    cookie: String,
    forest: i64,
    quarry: i64,
}

impl Ident {
    async fn new() -> Ident {
        let (mut forest, mut quarry) = (0, 0);
        let f = Fixture::new(|cat, _| {
            forest = cat
                .upsert_import_source("Forest", "C:/forest", "folder")
                .unwrap();
            cat.record_crawl(
                forest,
                None,
                &[
                    rec("ash.png", "image"),
                    rec("birch.png", "image"),
                    rec("cork.png", "image"),
                ],
            )
            .unwrap();
            quarry = cat
                .upsert_import_source("Quarry", "C:/quarry", "folder")
                .unwrap();
            cat.record_crawl(quarry, None, &[rec("slate.png", "image")])
                .unwrap();
        });
        let cookie = sign_in(&f).await;
        Ident {
            f,
            cookie,
            forest,
            quarry,
        }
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

    async fn status_of(&self, name: &str) -> String {
        let (s, d) = self
            .get(&format!("/v1/assets/{}/detail", self.id(name)))
            .await;
        assert_eq!(s, StatusCode::OK, "{d}");
        d["status"].as_str().unwrap().to_string()
    }
}

/// Progress says what is still unidentified, in all and per library; a removed asset is not part
/// of the backlog.
#[tokio::test]
async fn progress_reads_the_backlog_per_library() {
    let i = Ident::new().await;
    let (s, p) = i.get("/v1/identify/progress").await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["active"], false);
    assert_eq!(p["remaining"], 4);
    assert_eq!(
        p["libraries"],
        json!([
            { "id": i.forest, "name": "Forest", "remaining": 3 },
            { "id": i.quarry, "name": "Quarry", "remaining": 1 },
        ])
    );

    i.post(
        "/v1/assets/trash",
        json!({ "asset_ids": [i.id("slate.png")] }),
    )
    .await;
    i.post(
        "/v1/assets/confirm",
        json!({ "asset_ids": [i.id("ash.png")], "on": true }),
    )
    .await;
    let (_, p) = i.get("/v1/identify/progress").await;
    assert_eq!(p["remaining"], 2, "{p}");
    assert_eq!(p["libraries"][0]["remaining"], 2);
    assert_eq!(
        p["libraries"][1]["remaining"], 0,
        "a cleared library is still listed"
    );
}

/// The backlog is a job: the request answers at once with it, the pass runs to its end under
/// it and says what it changed, and the tray shows the same job. One library's backlog is its
/// own job; a library that does not exist is `404` and starts nothing.
#[tokio::test]
async fn the_backlog_runs_as_a_job_in_the_one_registry() {
    let i = Ident::new().await;
    let (s, started) = i.post("/v1/identify/backlog", json!({})).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{started}");
    assert_eq!(started["kind"], "identify");
    assert_eq!(started["summary"], "Identify the backlog");
    let id = started["job_id"].as_str().unwrap().to_string();

    let done = i.f.settle(&id).await;
    assert_eq!(done["state"], "done", "{done}");
    assert!(done["result"]["changed"].is_u64(), "{done}");
    let (_, tray) = i.get("/v1/jobs").await;
    let row = tray["recent"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["job_id"] == id.as_str())
        .expect("the tray has the same job");
    assert_eq!(
        (row["origin"].as_str(), row["state"].as_str()),
        (Some("user"), Some("done"))
    );
    let (s, polled) = i.get(&format!("/v1/jobs/{id}")).await;
    assert_eq!(
        (s, polled["state"].as_str()),
        (StatusCode::OK, Some("done"))
    );
    let (_, p) = i.get("/v1/identify/progress").await;
    assert_eq!(p["active"], false, "the pass is over: {p}");

    let (s, one) = i
        .post("/v1/identify/backlog", json!({ "library_id": i.quarry }))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{one}");
    assert_eq!(one["summary"], "Identify Quarry");
    assert_ne!(one["job_id"], id.as_str(), "a job of its own");
    let done = i.f.settle(one["job_id"].as_str().unwrap()).await;
    assert_eq!(done["state"], "done", "{done}");

    let before = i.f.engine.jobs().list().len();
    let (s, e) = i
        .post("/v1/identify/backlog", json!({ "library_id": 999 }))
        .await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_found"))
    );
    assert_eq!(i.f.engine.jobs().list().len(), before, "no job was made");
}

/// Asking for the backlog again while its job waits or runs answers that job — one piece of
/// work, one record.
#[tokio::test]
async fn a_second_request_answers_the_job_already_there() {
    let i = Ident::new().await;
    // A job standing where the backlog's would: queued, not yet taken by the writer.
    let standing = i.f.engine.jobs().create(
        "identify",
        "Identify the backlog".into(),
        lodestash_engine::Origin::User,
        lodestash_engine::jobs::JobState::Queued,
        false,
    );
    let before = i.f.engine.jobs().list().len();
    let (s, again) = i.post("/v1/identify/backlog", json!({})).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{again}");
    assert_eq!(again["job_id"], standing.id.as_str());
    assert_eq!(i.f.engine.jobs().list().len(), before, "no second job");
    standing.cancel();

    // Once it has ended, the next request is new work.
    let (_, fresh) = i.post("/v1/identify/backlog", json!({})).await;
    assert_ne!(fresh["job_id"], standing.id.as_str());
    i.f.settle(fresh["job_id"].as_str().unwrap()).await;
}

/// Confirm is the person's: it sets `confirmed`, and clearing it returns the asset to the status
/// its appraisal earned, not to a fixed one.
#[tokio::test]
async fn confirm_sets_the_status_and_clearing_restores_what_was_earned() {
    let i = Ident::new().await;
    let earned = i.status_of("birch.png").await;
    assert_ne!(earned, "confirmed");
    let ids = json!([i.id("birch.png"), i.id("cork.png")]);

    let (s, w) = i
        .post(
            "/v1/assets/confirm",
            json!({ "asset_ids": ids, "on": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["changed"], 2);
    assert_eq!(i.status_of("birch.png").await, "confirmed");
    let (_, page) = i
        .get("/v1/library/assets?statuses=confirmed&sort=name")
        .await;
    assert_eq!(page["total"], 2);
    let (_, counts) = i.get("/v1/library/counts").await;
    assert_eq!(counts["confirmed"], 2);

    let (s, _) = i
        .post(
            "/v1/assets/confirm",
            json!({ "asset_ids": [i.id("birch.png")], "on": false }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(i.status_of("birch.png").await, earned);
    assert_eq!(
        i.status_of("cork.png").await,
        "confirmed",
        "only the one named"
    );
}

/// R8: Confirm is undoable (DESIGN-GUIDELINES §7) — its answer names the op, undo returns each
/// asset it changed to the status its appraisal earned, redo confirms them again; an asset that
/// was confirmed already is not part of the op, and asking for what is already so logs nothing.
#[tokio::test]
async fn confirm_is_undone_and_redone_by_its_op() {
    let i = Ident::new().await;
    let earned = i.status_of("ash.png").await;
    i.post(
        "/v1/assets/confirm",
        json!({ "asset_ids": [i.id("cork.png")], "on": true }),
    )
    .await;

    let (s, w) = i
        .post(
            "/v1/assets/confirm",
            json!({ "asset_ids": [i.id("ash.png"), i.id("cork.png")], "on": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["changed"], 1, "cork was confirmed already: {w}");
    let op = w["op_id"].as_i64().expect("an undoable op");

    let (s, u) = i.post("/v1/undo", json!({ "op_id": op })).await;
    assert_eq!(s, StatusCode::OK, "{u}");
    assert_eq!(i.status_of("ash.png").await, earned);
    assert_eq!(i.status_of("cork.png").await, "confirmed", "not the op's");

    let (s, r) = i.post("/v1/redo", json!({ "op_id": op })).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(i.status_of("ash.png").await, "confirmed");

    let (_, again) = i
        .post(
            "/v1/assets/confirm",
            json!({ "asset_ids": [i.id("ash.png")], "on": true }),
        )
        .await;
    assert_eq!(
        (again["changed"].clone(), again["op_id"].clone()),
        (json!(0), Value::Null)
    );
}

/// R8: the Library's focus (UI-SPEC §3) is the person's operation over HTTP — it answers, writes
/// nothing, and has no MCP tool. Its lists are bounded, and a malformed one is refused.
#[tokio::test]
async fn the_appraise_focus_is_set_by_the_ui_and_writes_nothing() {
    let i = Ident::new().await;
    let (_, before) = i.get("/v1/identify/progress").await;
    let (s, d) = i
        .post(
            "/v1/identify/focus",
            json!({ "visible": [i.id("slate.png")], "filtered": [i.id("ash.png")] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(d, json!({}));
    let (s, _) = i.post("/v1/identify/focus", json!({})).await;
    assert_eq!(
        s,
        StatusCode::OK,
        "both lists may be empty: newest first again"
    );
    let (s, _) = i
        .post("/v1/identify/focus", json!({ "visible": "slate" }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, after) = i.get("/v1/identify/progress").await;
    assert_eq!(
        before["remaining"], after["remaining"],
        "the focus changed the backlog"
    );
    let op = lodestash_protocol::find_op("set_appraise_focus").expect("in the catalog");
    assert_eq!(
        op.audience,
        lodestash_protocol::Audience::Ui,
        "never an agent's"
    );
}

/// KANBAN R10 (ADR-0042): a request is someone using the app, and the backlog lane slows for it —
/// but not a read the change feed made the window ask again (it says so), the Library's focus
/// report, or a heartbeat. Otherwise the lane's own writes would slow it down.
#[tokio::test]
async fn a_request_is_someone_using_the_app_but_a_refetch_the_feed_caused_is_not() {
    let i = Ident::new().await;
    let activity = i.f.engine.activity();
    let t0 = std::time::Instant::now();

    let mut refetch = ui(Method::GET, "/v1/identify/progress", &i.cookie, None, None);
    refetch.headers_mut().insert(
        lodestash_engine::pace::FEED_CAUSE,
        axum::http::HeaderValue::from_static("feed"),
    );
    let (s, _) = send(i.f.app(), refetch).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!activity.since(t0), "a refetch the feed caused is nobody");
    let (s, _) = i.post("/v1/identify/focus", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        !activity.since(t0),
        "the Library's own focus report is nobody"
    );

    let (s, _) = i.get("/v1/identify/progress").await;
    assert_eq!(s, StatusCode::OK);
    assert!(activity.since(t0), "the person's own read is someone");

    let t1 = std::time::Instant::now();
    let token = i.f.state.token().to_string();
    let (s, _) = send(
        i.f.app(),
        common::get_req("/v1/server-info", Some(&token), None),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(activity.since(t1), "an agent's request is someone");
}

/// The estimate asks for a confirm only when a run would be billed: cloud tagging configured,
/// at an endpoint not known to be free. Its call count is the queue under the per-run cap, and
/// the key is never in it.
#[tokio::test]
async fn the_cloud_estimate_honours_the_cap_and_names_the_endpoint() {
    // Offline, and provably: from here every outbound request in this process is refused before
    // it is sent, and counted. The end of the test asserts none was even attempted.
    use lodestash_engine::egress::outbound;
    outbound::deny_all();
    let i = Ident::new().await;
    let none = json!({
        "confirm": false, "queued": 0, "calls": 0, "capped": false,
        "endpoint": null, "model": null
    });
    let (s, e) = i.get("/v1/identify/cloud-estimate").await;
    assert_eq!((s, &e), (StatusCode::OK, &none), "cloud tagging is off");

    let configure = |url: &'static str, cap: u32| {
        i.f.engine
            .config_store()
            .update(|c| {
                c.api_tagging_enabled = true;
                c.api_key = "sk-test-not-a-key".into();
                c.api_model = Some("vision-1".into());
                c.api_base_url = url.into();
                c.api_max_per_run = cap;
            })
            .unwrap();
    };
    // A loopback endpoint costs nothing: no confirm.
    configure("http://127.0.0.1:9/v1", 2);
    assert_eq!(i.get("/v1/identify/cloud-estimate").await.1, none);

    // A remote endpoint nobody vouches for is treated as paid.
    configure("https://billing.invalid/v1", 2);
    let (s, e) = i.get("/v1/identify/cloud-estimate").await;
    assert_eq!(s, StatusCode::OK, "{e}");
    assert_eq!(e["confirm"], true);
    let queued = e["queued"].as_u64().unwrap();
    assert_eq!(queued, 4, "every asset is waiting for tags: {e}");
    assert_eq!(
        (e["calls"].as_u64(), e["capped"].as_bool()),
        (Some(2), Some(true))
    );
    assert_eq!(e["endpoint"], "https://billing.invalid/v1");
    assert_eq!(e["model"], "vision-1");
    assert!(
        !e.to_string().contains("sk-test"),
        "the key is never in an answer"
    );

    // `0` is uncapped: the queue is the ceiling.
    configure("https://billing.invalid/v1", 0);
    let (_, e) = i.get("/v1/identify/cloud-estimate").await;
    assert_eq!(
        (e["calls"].as_u64(), e["capped"].as_bool()),
        (Some(4), Some(false))
    );

    // Cloud tagging has been configured at a paid endpoint for the length of this test. Nothing
    // — not the estimate, not a lane reacting to the config change — tried to reach it, here or
    // in any other test of this binary. Long enough for a lane's next turn; well under 5 s.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert_eq!(
        outbound::attempts(),
        0,
        "an outbound request was attempted while the estimate was being read"
    );
}

/// An Identify job counts the assets it has work for, and its label counts them in English. It
/// used to report `total: 0` for its whole life, under the label "Identify 1 assets".
#[tokio::test]
async fn an_identify_job_says_how_many_assets_it_has_and_says_it_in_english() {
    let i = Ident::new().await;
    let one = vec![i.id("ash.png")];
    let two = vec![i.id("birch.png"), i.id("cork.png")];
    for (ids, label, total) in [(one, "Identify 1 asset", 1), (two, "Identify 2 assets", 2)] {
        let (s, started) = i.f.post("/v1/identify", json!({ "asset_ids": ids })).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{started}");
        assert_eq!(started["summary"], label);
        let id = started["job_id"].as_str().unwrap().to_string();
        let done = i.f.settle(&id).await;
        assert_eq!(done["state"], "done", "{done}");
        let (_, tray) = i.get("/v1/jobs").await;
        let row = tray["recent"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["job_id"] == id.as_str())
            .unwrap_or_else(|| panic!("the tray lacks {id}: {tray}"));
        assert_eq!(row["label"], label);
        assert_eq!(row["total"], total, "the pass counted its assets: {row}");
        assert!(row["done"].as_u64().unwrap() <= total, "{row}");
    }
}

/// Pause and resume are the person's, over HTTP (v2 P8 Task 7): each answers the progress, with
/// `paused`; while paused, a new pass — the person's backlog or an agent's `identify_asset` —
/// is `409`, and starts nothing; resume lifts it. Throughput and the estimate say "unknown"
/// (`null`) until there is a basis — and no pass ran here.
#[tokio::test]
async fn identify_can_be_paused_and_resumed_and_a_paused_engine_starts_no_pass() {
    let i = Ident::new().await;
    let (_, p) = i.get("/v1/identify/progress").await;
    assert_eq!(p["paused"], false, "{p}");
    assert_eq!(p["throughput_per_min"], Value::Null, "{p}");
    assert_eq!(p["eta_seconds"], Value::Null, "{p}");

    let (s, p) = i.post("/v1/identify/pause", json!({})).await;
    assert_eq!((s, &p["paused"]), (StatusCode::OK, &json!(true)), "{p}");
    assert_eq!(p["remaining"], 4, "it answers the whole progress: {p}");
    let before = i.f.engine.jobs().list().len();
    let (s, e) = i.post("/v1/identify/backlog", json!({})).await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    let (s, e) =
        i.f.post("/v1/identify", json!({ "asset_ids": [i.id("ash.png")] }))
            .await;
    assert_eq!(s, StatusCode::CONFLICT, "an agent's pass while paused: {e}");
    assert_eq!(
        i.f.engine.jobs().list().len(),
        before,
        "a refused pass made a job"
    );
    let (_, p) = i.get("/v1/identify/progress").await;
    assert_eq!(p["paused"], true);

    let (s, p) = i.post("/v1/identify/resume", json!({})).await;
    assert_eq!((s, &p["paused"]), (StatusCode::OK, &json!(false)), "{p}");
    let (s, started) = i.post("/v1/identify/backlog", json!({})).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{started}");
    let id = started["job_id"].as_str().unwrap();
    assert!(
        i.f.engine.jobs().get(id).unwrap().cancellable,
        "an identify job offers Stop"
    );
    let done = i.f.settle(id).await;
    assert_eq!(done["state"], "done", "{done}");
}
