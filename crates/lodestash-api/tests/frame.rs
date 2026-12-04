//! The frame's operations (v2 P7 API plan, slice 1) through HTTP as the person, on a temp
//! catalog and a temp config: the jobs tray, the active project, unstage and clear, the window's
//! view preferences, and links that leave the app (through a fake desktop — nothing is opened).

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode};
use common::{rec, send, sign_in, ui, Fixture, ORIGIN};
use lodestash_engine::jobs::{JobState, Outcome};
use serde_json::{json, Value};

struct Frame {
    f: Fixture,
    cookie: String,
}

impl Frame {
    async fn new() -> Frame {
        let f = Fixture::new(|cat, _| {
            let src = cat.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
            cat.record_crawl(
                src,
                None,
                &[
                    rec("ash.png", "image"),
                    rec("birch.png", "image"),
                    rec("cork.png", "image"),
                ],
            )
            .unwrap();
        });
        let cookie = sign_in(&f).await;
        Frame { f, cookie }
    }

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        send(self.f.app(), ui(Method::GET, uri, &self.cookie, None, None)).await
    }

    async fn call(&self, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
        send(
            self.f.app(),
            ui(method, uri, &self.cookie, Some(ORIGIN), Some(body)),
        )
        .await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, uri, body).await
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

    async fn staged(&self) -> Vec<String> {
        let (s, tray) = self.get("/v1/stage/tray").await;
        assert_eq!(s, StatusCode::OK, "{tray}");
        tray["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap().to_string())
            .collect()
    }

    async fn stage(&self, names: &[&str]) {
        for name in names {
            let (s, b) = self
                .f
                .post("/v1/stage", json!({ "asset_id": self.id(name) }))
                .await;
            assert_eq!(s, StatusCode::OK, "{b}");
        }
    }
}

/// The tray lists a running job with its counters and a failed one with its reason; the id it
/// gives is the one `cancel_job` takes.
#[tokio::test]
async fn the_tray_lists_running_and_finished_jobs_and_its_id_cancels() {
    let fr = Frame::new().await;
    let (s, empty) = fr.get("/v1/jobs").await;
    assert_eq!(s, StatusCode::OK, "{empty}");
    assert_eq!(empty, json!({ "active": [], "recent": [] }));

    let jobs = fr.f.engine.jobs();
    let (running, guard) = jobs.open("Scan Forest".into(), "import", true);
    running.job.set_total(40);
    running.job.advance();
    let (_, failed) = jobs.open("Unpack Rocks".into(), "extract", false);
    failed.finish(Outcome::Failed("the archive is truncated".into()));
    let parked = jobs.create(
        "export",
        "Export 3 assets".into(),
        lodestash_engine::Origin::Agent,
        JobState::AwaitingApproval,
        false,
    );

    let (_, tray) = fr.get("/v1/jobs").await;
    let active = tray["active"].as_array().unwrap();
    assert_eq!(active.len(), 2, "{tray}");
    let scan = &active[0];
    assert_eq!(
        (
            scan["label"].as_str(),
            scan["kind"].as_str(),
            scan["state"].as_str(),
            scan["origin"].as_str()
        ),
        (
            Some("Scan Forest"),
            Some("import"),
            Some("running"),
            Some("user")
        )
    );
    assert_eq!(
        (scan["done"].as_u64(), scan["total"].as_u64()),
        (Some(1), Some(40))
    );
    assert_eq!(scan["cancellable"], true);
    assert_eq!(scan["finished_at"], Value::Null);
    assert_eq!(
        (active[1]["state"].as_str(), active[1]["origin"].as_str()),
        (Some("awaiting_approval"), Some("agent"))
    );
    assert_eq!(active[1]["job_id"], parked.id.as_str());
    let recent = &tray["recent"][0];
    assert_eq!(recent["state"], "error", "the wire's spelling: {tray}");
    assert_eq!(recent["error"], "the archive is truncated");
    assert!(recent["finished_at"].as_i64().unwrap() > 0);

    // The id the tray gave is the one the job routes take.
    let id = scan["job_id"].as_str().unwrap();
    let (s, one) = fr.get(&format!("/v1/jobs/{id}")).await;
    assert_eq!(
        (s, one["state"].as_str()),
        (StatusCode::OK, Some("running"))
    );
    let (s, _) = fr.post(&format!("/v1/jobs/{id}/cancel"), json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert!(running.job.is_cancelled(), "the worker is asked to stop");
    guard.finish(Outcome::of(Ok(3), true));
    let (_, tray) = fr.get("/v1/jobs").await;
    let done = tray["recent"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["job_id"] == id)
        .unwrap()
        .clone();
    assert_eq!(
        (done["state"].as_str(), done["changed"].as_u64()),
        (Some("cancelled"), Some(3))
    );
    assert_eq!(done["error"], Value::Null);
}

/// Activating a project switches the tray and changes nothing else about either project; an
/// unknown id is `404` and leaves the active project as it was.
#[tokio::test]
async fn activating_a_project_switches_the_tray_and_only_that() {
    let fr = Frame::new().await;
    let register = |name: &'static str, version: &'static str| {
        let path = fr.f.dir.path().join(name).to_string_lossy().into_owned();
        let f = &fr.f;
        async move {
            let (s, b) = f
                .post(
                    "/v1/projects/register",
                    json!({ "project_path": path, "unity_version": version, "pipeline": "urp" }),
                )
                .await;
            assert_eq!(s, StatusCode::OK, "{b}");
            b["project_id"].as_i64().unwrap()
        }
    };
    let a = register("GameA", "6000.0.1f1").await;
    fr.stage(&["ash.png"]).await;
    let b = register("GameB", "2022.3.9f1").await;
    fr.stage(&["birch.png", "cork.png"]).await;
    assert_eq!(fr.staged().await, ["birch.png", "cork.png"]);
    let (_, before) = fr.f.get("/v1/projects").await;
    // Each project's row counts its own tray: A's one pick, B's two; nothing is imported yet.
    let counts = |list: &Value, id: i64| {
        let p = list["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap()
            .clone();
        (p["staged"].as_u64(), p["imported"].as_u64())
    };
    assert_eq!(counts(&before, a), (Some(1), Some(0)), "{before}");
    assert_eq!(counts(&before, b), (Some(2), Some(0)), "{before}");

    let (s, w) = fr
        .post(&format!("/v1/projects/{a}/activate"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert!(w["gen"].as_u64().unwrap() > 0);
    assert_eq!(fr.staged().await, ["ash.png"], "the tray is A's");
    let (_, after) = fr.f.get("/v1/projects").await;
    let row = |list: &Value, id: i64| {
        let mut p = list["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap()
            .clone();
        p.as_object_mut().unwrap().remove("is_active");
        p
    };
    assert_eq!(row(&before, a), row(&after, a), "nothing else moved");
    assert_eq!(row(&before, b), row(&after, b));
    let active: Vec<i64> = after["projects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["is_active"] == true)
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    assert_eq!(active, [a]);

    let (s, e) = fr.post("/v1/projects/999/activate", json!({})).await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_found"))
    );
    assert_eq!(fr.staged().await, ["ash.png"], "A is still active");
}

/// Unstage removes exactly the ids named; an empty list is refused and removes nothing; clear
/// empties the tray.
#[tokio::test]
async fn unstage_removes_what_it_names_and_clear_empties_the_tray() {
    let fr = Frame::new().await;
    fr.stage(&["ash.png", "birch.png", "cork.png"]).await;

    let (s, w) = fr
        .post(
            "/v1/stage/remove",
            json!({ "asset_ids": [fr.id("birch.png")] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["op_id"], Value::Null);
    assert_eq!(w["changed"], 1);
    assert_eq!(fr.staged().await, ["ash.png", "cork.png"]);

    // `changed` is what left the tray: one staged, one already out, one that never existed.
    let (_, w) = fr
        .post(
            "/v1/stage/remove",
            json!({ "asset_ids": [fr.id("cork.png"), fr.id("birch.png"), 987654] }),
        )
        .await;
    assert_eq!(w["changed"], 1, "{w}");
    fr.stage(&["cork.png"]).await;

    let (s, e) = fr
        .post("/v1/stage/remove", json!({ "asset_ids": [] }))
        .await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    let (s, _) = fr.post("/v1/stage/remove", json!({})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "no list is not every pick");
    assert_eq!(fr.staged().await, ["ash.png", "cork.png"]);

    let (s, w) = fr.call(Method::DELETE, "/v1/stage", json!({})).await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["changed"], 2);
    assert!(fr.staged().await.is_empty());
    let (_, counts) = fr.get("/v1/library/counts").await;
    assert_eq!(counts["staged"], 0);
    assert_eq!(counts["total"], 3, "the assets are untouched");
}

/// Preferences default; a write changes only the fields it names, is clamped, and is on disk for
/// the next start; a value or field the type does not have is refused and changes nothing.
#[tokio::test]
async fn view_preferences_change_only_what_a_write_names_and_survive_a_restart() {
    let fr = Frame::new().await;
    let put = |body: Value| fr.call(Method::PUT, "/v1/ui-prefs", body);
    let defaults = json!({
        "inspector_width": 300, "layout": "grid", "grid_size": "cozy", "sort": "default",
        "page_size": 100, "folder": { "library_id": null, "path": "" }, "search_mode": "tags",
        "inspector_hidden": false
    });
    let (s, prefs) = fr.get("/v1/ui-prefs").await;
    assert_eq!((s, &prefs), (StatusCode::OK, &defaults));

    let (s, stored) = put(json!({ "inspector_width": 332 })).await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert_eq!(stored["inspector_width"], 332);
    let (s, stored) = put(json!({ "inspector_hidden": true })).await;
    assert_eq!(
        (s, &stored["inspector_hidden"]),
        (StatusCode::OK, &json!(true)),
        "{stored}"
    );
    let (_, stored) = put(json!({ "inspector_hidden": false })).await;
    assert_eq!(
        stored["inspector_hidden"], false,
        "Hide is undone by the tab"
    );
    let (s, stored) = put(json!({ "layout": "list", "sort": "size_desc" })).await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    let want = json!({
        "inspector_width": 332, "layout": "list", "grid_size": "cozy", "sort": "size_desc",
        "page_size": 100, "folder": { "library_id": null, "path": "" }, "search_mode": "tags",
        "inspector_hidden": false
    });
    assert_eq!(stored, want, "the width written before is still there");
    assert_eq!(fr.get("/v1/ui-prefs").await.1, want);

    // What the next start reads: a new store over the same file.
    let on_disk = fr.f.cfg.open_config().read(|c| c.web.clone());
    assert_eq!(
        (
            on_disk.inspector_width,
            on_disk.row_style.as_str(),
            on_disk.sort.as_str()
        ),
        (332, "list", "size_desc")
    );

    let (_, stored) = put(json!({ "inspector_width": 9000 })).await;
    assert_eq!(stored["inspector_width"], 520, "clamped");
    let (_, stored) = put(json!({ "inspector_width": 1 })).await;
    assert_eq!(stored["inspector_width"], 260);

    // The pager's page size: what `query_assets` takes as `limit`, within that limit's bounds.
    let (s, stored) = put(json!({ "page_size": 75 })).await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert_eq!(
        (stored["page_size"].as_u64(), stored["layout"].as_str()),
        (Some(75), Some("list")),
        "only the page size moved"
    );
    assert_eq!(fr.f.cfg.open_config().read(|c| c.web.page_size), 75);
    let (_, stored) = put(json!({ "page_size": 9000 })).await;
    assert_eq!(
        stored["page_size"], 500,
        "clamped to the largest page there is"
    );
    let (_, stored) = put(json!({ "page_size": 0 })).await;
    assert_eq!(stored["page_size"], 1);
    let (_, stored) = put(json!({ "page_size": 75 })).await;
    assert_eq!(stored["page_size"], 75);

    // The search box's mode (ADR-0029): Tags until changed, and kept apart from the view.
    let (s, stored) = put(json!({ "search_mode": "ai" })).await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert_eq!(
        (stored["search_mode"].as_str(), stored["layout"].as_str()),
        (Some("ai"), Some("list")),
        "only the mode moved"
    );
    assert_eq!(
        fr.f.cfg.open_config().read(|c| c.web.search_mode.clone()),
        "ai"
    );
    let (_, stored) = put(json!({ "search_mode": "tags" })).await;
    assert_eq!(stored["search_mode"], "tags");

    // The Folders stop and its place; the flat view's row style is kept beside it.
    let (s, stored) = put(json!({
        "layout": "folders", "folder": { "library_id": 7, "path": "Props/Small" }
    }))
    .await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert_eq!(
        (stored["layout"].as_str(), &stored["folder"]),
        (
            Some("folders"),
            &json!({ "library_id": 7, "path": "Props/Small" })
        )
    );
    let (_, stored) = put(json!({
        "layout": "list", "folder": { "library_id": null, "path": "" }
    }))
    .await;
    assert_eq!(stored["layout"], "list");
    assert_eq!(
        fr.f.cfg.open_config().read(|c| c.web.row_style.clone()),
        "list"
    );

    for bad in [
        json!({ "folder": { "library_id": "seven", "path": "" } }),
        json!({ "sort": "rating" }),
        json!({ "layout": "mosaic" }),
        json!({ "inspectorWidth": 300 }),
        json!({ "inspector_width": "wide" }),
        json!({ "page_size": "lots" }),
        json!({ "page_size": -5 }),
        json!({ "search_mode": "meaning" }),
    ] {
        let (s, e) = put(bad.clone()).await;
        assert_eq!(
            (s, e["error"]["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_argument")),
            "{bad}"
        );
    }
    let (_, stored) = put(json!({})).await;
    assert_eq!(
        stored,
        json!({
            "inspector_width": 260, "layout": "list", "grid_size": "cozy", "sort": "size_desc",
            "page_size": 75, "folder": { "library_id": null, "path": "" }, "search_mode": "tags",
            "inspector_hidden": false
        }),
        "an empty write and the refused ones changed nothing"
    );

    // Other settings were not touched by any of it.
    let (_, settings) = fr.get("/v1/settings").await;
    assert_eq!(settings["auto_identify"], false);
}

struct FakeDesktop(Mutex<Vec<String>>);

impl lodestash_engine::ops::Desktop for FakeDesktop {
    fn reveal(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn open(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn pick_folder(&self, _: &str) -> Result<Option<PathBuf>, String> {
        Ok(None)
    }
    fn pick_file(&self, _: &str, _: &[String]) -> Result<Option<PathBuf>, String> {
        Ok(None)
    }
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(url.to_string());
        Ok(())
    }
}

/// A link goes to the shell only when it is plain `http`/`https`; everything else is refused
/// before the shell hears of it. With no shell, the answer says so.
#[tokio::test]
async fn only_http_links_reach_the_shell() {
    let fr = Frame::new().await;
    let open = |url: &str| fr.post("/v1/system/open-url", json!({ "url": url }));

    let (s, e) = open("https://unity.com/legal/as-terms").await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("unavailable")),
        "no desktop attached"
    );

    let fake = Arc::new(FakeDesktop(Mutex::default()));
    fr.f.engine.set_desktop(fake.clone());
    let (s, b) = open("https://unity.com/legal/as-terms?a=1&b=2").await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(open("http://example.com/x,y").await.0, StatusCode::OK);

    for bad in [
        "file:///C:/Windows/System32/calc.exe",
        "javascript:alert(1)",
        "ms-settings://privacy",
        "example.com",
        "https://user:pw@example.com/",
        "https://example.com/a b",
        "https://example.com/\" & calc",
        "",
    ] {
        let (s, e) = open(bad).await;
        assert_eq!(
            (s, e["error"]["code"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")),
            "{bad:?}"
        );
    }
    assert_eq!(
        *fake.0.lock().unwrap(),
        [
            "https://unity.com/legal/as-terms?a=1&b=2",
            "http://example.com/x,y"
        ],
        "only the two links that passed were handed over"
    );
}

/// A set is staged in one write, in the order given; `changed` is what joined the tray, so an
/// asset already staged is not counted. `stage_asset` (one asset, the agents') still works.
#[tokio::test]
async fn a_set_is_staged_in_one_write() {
    let fr = Frame::new().await;
    let (ash, birch, cork) = (fr.id("ash.png"), fr.id("birch.png"), fr.id("cork.png"));
    let before = fr.f.engine.catalog_generation();
    let (s, w) = fr
        .post("/v1/stage/add", json!({ "asset_ids": [cork, ash] }))
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["changed"], 2);
    assert_eq!(w["gen"].as_u64(), Some(before + 1), "one write");
    assert_eq!(fr.staged().await, ["cork.png", "ash.png"]);

    let (_, w) = fr
        .post("/v1/stage/add", json!({ "asset_ids": [ash, birch] }))
        .await;
    assert_eq!(w["changed"], 1, "ash was already staged: {w}");
    assert_eq!(fr.staged().await, ["cork.png", "ash.png", "birch.png"]);

    let (s, e) = fr.post("/v1/stage/add", json!({ "asset_ids": [] })).await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );

    // The one-asset operation is unchanged, and now says nothing changed when nothing did.
    let (s, w) = fr.f.post("/v1/stage", json!({ "asset_id": cork })).await;
    assert_eq!((s, w["changed"].as_u64()), (StatusCode::OK, Some(0)));
}
