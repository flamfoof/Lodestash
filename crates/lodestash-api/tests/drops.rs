//! Drag-in (UI-SPEC §0.6) through HTTP as the person: what the desktop shell hands the engine
//! (`Engine::drag_over`, `Engine::take_drop` — the window's own drag-and-drop events), what the
//! UI reads (`dropped_paths`) and answers (`answer_drop`), and what the change feed says.
//!
//! The OS drag itself cannot be driven from a test or from the app gate: the shell's calls are
//! made here directly, on folders and files of this test's temp directory. Nothing outside it is
//! read, and the dropped originals are checked byte for byte afterwards.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, BodyDataStream};
use axum::http::{header, Method, Request, StatusCode};
use common::{send, sign_in, ui, Fixture, HOST, ORIGIN};
use futures_util::StreamExt;
use serde_json::{json, Value};

struct Shell;

impl lodestash_engine::ops::Desktop for Shell {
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
    fn open_url(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Every file under `dir` with its bytes — what "the originals were not touched" compares.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

struct Dropping {
    f: Fixture,
    cookie: String,
    /// `<temp>/disk`: what is dropped. `Synty` is a library already.
    disk: PathBuf,
}

impl Dropping {
    async fn new() -> Dropping {
        std::env::set_var("LODESTASH_NO_PREVIEW_DRAIN", "1");
        let mut disk = PathBuf::new();
        let f = Fixture::new(|c, dir| {
            disk = dir.join("disk");
            let synty = disk.join("Synty");
            std::fs::create_dir_all(synty.join("Props")).unwrap();
            c.upsert_import_source("Synty", &text(&synty), "folder")
                .unwrap();
        });
        let forest = disk.join("Forest");
        std::fs::create_dir_all(forest.join("deep")).unwrap();
        std::fs::write(forest.join("ash.png"), b"ash").unwrap();
        std::fs::write(forest.join("deep").join("birch.png"), b"birch").unwrap();
        std::fs::create_dir_all(disk.join("Empty")).unwrap();
        std::fs::write(disk.join("rock.png"), b"rock").unwrap();
        let cookie = sign_in(&f).await;
        Dropping { f, cookie, disk }
    }

    async fn get(&self) -> (StatusCode, Value) {
        send(
            self.f.app(),
            ui(Method::GET, "/v1/system/drop", &self.cookie, None, None),
        )
        .await
    }

    async fn answer(&self, id: &Value, add: bool) -> (StatusCode, Value) {
        send(
            self.f.app(),
            ui(
                Method::POST,
                &format!("/v1/system/drop/{id}"),
                &self.cookie,
                Some(ORIGIN),
                Some(json!({ "add": add })),
            ),
        )
        .await
    }

    async fn libraries(&self) -> Vec<String> {
        let (s, list) = send(
            self.f.app(),
            ui(Method::GET, "/v1/sources", &self.cookie, None, None),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{list}");
        let mut names: Vec<String> = list["sources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap().to_string())
            .collect();
        names.sort();
        names
    }
}

fn code(v: &Value) -> Option<&str> {
    v["error"]["code"].as_str()
}

/// No shell, no drops: a window-less engine under a profile override is a test, the gate or a
/// fixture, and the desktop seam is shut there (ENGINE-API §1). A drop the shell could not have
/// made is not taken either.
#[tokio::test]
async fn an_engine_with_no_desktop_has_no_drops() {
    let d = Dropping::new().await;
    d.f.engine.take_drop(vec![d.disk.join("Forest")]);
    let (s, e) = d.get().await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::SERVICE_UNAVAILABLE, Some("unavailable")),
        "{e}"
    );
    let (s, e) = d.answer(&json!(1), true).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::SERVICE_UNAVAILABLE, Some("unavailable")),
        "{e}"
    );
    assert_eq!(d.libraries().await, ["Synty"]);
}

/// A drop is listed with a verdict per path; Add makes a library of the new folders alone, as a
/// scan job each — the library, a folder inside it, a file and a path that is gone are said and
/// left alone — and every dropped original is as it was.
#[tokio::test]
async fn a_drop_adds_its_new_folders_and_nothing_else() {
    let d = Dropping::new().await;
    d.f.engine.set_desktop(Arc::new(Shell));
    let before = snapshot(&d.disk);

    let (s, idle) = d.get().await;
    assert_eq!(s, StatusCode::OK, "{idle}");
    assert_eq!(idle, json!({ "over": false, "drop": null }));
    d.f.engine.drag_over(true);
    assert_eq!(d.get().await.1["over"], true);

    let dropped = [
        d.disk.join("Forest"),
        d.disk.join("Synty"),
        d.disk.join("Synty").join("Props"),
        d.disk.join("rock.png"),
        d.disk.join("gone"),
        d.disk.join("Empty"),
    ];
    d.f.engine.take_drop(dropped.to_vec());
    let (s, state) = d.get().await;
    assert_eq!(s, StatusCode::OK, "{state}");
    assert_eq!(state["over"], false, "a drop ends the drag");
    let set = &state["drop"];
    let verdicts: Vec<(String, Value)> = set["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["verdict"].as_str().unwrap().to_string(),
                i["library"].clone(),
            )
        })
        .collect();
    assert_eq!(
        verdicts,
        [
            ("add".to_string(), Value::Null),
            ("library".to_string(), json!("Synty")),
            ("inside".to_string(), json!("Synty")),
            ("file".to_string(), Value::Null),
            ("missing".to_string(), Value::Null),
            ("add".to_string(), Value::Null),
        ]
    );
    assert_eq!(set["items"][0]["path"], text(&dropped[0]));
    assert_eq!(set["more"], 0);

    let id = set["id"].clone();
    let (s, answer) = d.answer(&id, true).await;
    assert_eq!(s, StatusCode::OK, "{answer}");
    let jobs = answer["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 2, "one scan per new folder: {answer}");
    let mut ends = Vec::new();
    for job in jobs {
        assert_eq!(job["kind"], "scan");
        let end = d.f.settle(job["job_id"].as_str().unwrap()).await;
        ends.push(end["state"].as_str().unwrap().to_string());
    }
    ends.sort();
    // A folder with nothing indexable ends its own job `error` and adds no library (add_source).
    assert_eq!(ends, ["done", "error"]);
    assert_eq!(d.libraries().await, ["Forest", "Synty"]);

    assert_eq!(
        d.get().await.1["drop"],
        Value::Null,
        "an answered drop is gone"
    );
    let (s, e) = d.answer(&id, true).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    assert_eq!(
        snapshot(&d.disk),
        before,
        "the dropped originals are untouched"
    );
}

/// Declining forgets the drop and adds nothing; a later drop replaces an unanswered one, and the
/// old id is refused; past 64 paths the rest are counted and never added.
#[tokio::test]
async fn a_declined_or_replaced_drop_adds_nothing() {
    let d = Dropping::new().await;
    d.f.engine.set_desktop(Arc::new(Shell));
    d.f.engine.take_drop(vec![d.disk.join("Forest")]);
    let first = d.get().await.1["drop"]["id"].clone();
    let (s, answer) = d.answer(&first, false).await;
    assert_eq!((s, answer), (StatusCode::OK, json!({ "jobs": [] })));
    assert_eq!(d.libraries().await, ["Synty"]);

    d.f.engine.take_drop(vec![d.disk.join("Forest")]);
    let old = d.get().await.1["drop"]["id"].clone();
    let many: Vec<PathBuf> = (0..70).map(|i| d.disk.join(format!("n{i}"))).collect();
    d.f.engine.take_drop(many);
    let set = d.get().await.1["drop"].clone();
    assert_ne!(set["id"], old);
    assert_eq!(
        (set["items"].as_array().unwrap().len(), &set["more"]),
        (64, &json!(6))
    );
    let (s, e) = d.answer(&old, true).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    assert_eq!(d.libraries().await, ["Synty"]);
}

/// The operations are the person's: an agent's bearer token is refused them.
#[tokio::test]
async fn an_agent_cannot_read_or_answer_a_drop() {
    let d = Dropping::new().await;
    d.f.engine.set_desktop(Arc::new(Shell));
    d.f.engine.take_drop(vec![d.disk.join("Forest")]);
    let (s, _) = d.f.get("/v1/system/drop").await;
    assert!(s.is_client_error(), "{s}");
    let (s, _) = d.f.post("/v1/system/drop/1", json!({ "add": true })).await;
    assert!(s.is_client_error(), "{s}");
    assert_eq!(d.libraries().await, ["Synty"]);
}

/// The feed's `drop` events — whether a drag is over the window, the pending drop's id, never a
/// path — and only on the UI session's stream.
async fn feed(f: &Fixture, cookie: Option<&str>) -> BodyDataStream {
    let mut b = Request::get("/v1/events").header(header::HOST, HOST);
    b = match cookie {
        Some(c) => b.header(header::COOKIE, c),
        None => b.header(header::AUTHORIZATION, format!("Bearer {}", f.token())),
    };
    let res = tower::ServiceExt::oneshot(f.app(), b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    res.into_body().into_data_stream()
}

/// The `drop` events among what `body` sends within `wait`.
async fn drop_events(body: &mut BodyDataStream, wait: Duration) -> Vec<Value> {
    let mut text = String::new();
    let deadline = tokio::time::Instant::now() + wait;
    while let Ok(Some(Ok(chunk))) = tokio::time::timeout_at(deadline, body.next()).await {
        text.push_str(&String::from_utf8_lossy(&chunk));
    }
    text.split("\n\n")
        .filter(|frame| {
            frame
                .lines()
                .any(|l| l.trim() == "event: drop" || l.trim() == "event:drop")
        })
        .map(|frame| {
            let data = frame
                .lines()
                .find_map(|l| l.strip_prefix("data:"))
                .unwrap()
                .trim();
            serde_json::from_str(data).unwrap()
        })
        .collect()
}

#[tokio::test]
async fn the_feed_tells_the_ui_session_and_no_agent() {
    let d = Dropping::new().await;
    d.f.engine.set_desktop(Arc::new(Shell));
    let mut person = feed(&d.f, Some(&d.cookie)).await;
    let mut agent = feed(&d.f, None).await;
    d.f.engine.drag_over(true);
    tokio::time::sleep(Duration::from_millis(50)).await;
    d.f.engine.take_drop(vec![d.disk.join("Forest")]);
    let id = d.get().await.1["drop"]["id"].clone();

    let heard = drop_events(&mut person, Duration::from_millis(600)).await;
    assert_eq!(
        heard.first(),
        Some(&json!({ "over": true, "id": null })),
        "{heard:?}"
    );
    assert_eq!(
        heard.last(),
        Some(&json!({ "over": false, "id": id })),
        "{heard:?}"
    );
    assert!(
        drop_events(&mut agent, Duration::from_millis(300))
            .await
            .is_empty(),
        "an agent's stream never hears of a drop"
    );

    // A UI session that connects while a drop waits hears of it first.
    let mut late = feed(&d.f, Some(&d.cookie)).await;
    let heard = drop_events(&mut late, Duration::from_millis(300)).await;
    assert_eq!(
        heard.first(),
        Some(&json!({ "over": false, "id": id })),
        "{heard:?}"
    );
}
