//! Status, the change feed, and the generation every read reflects (v2 plan Task 3.3).

mod common;

use std::time::Duration;

use axum::body::{Body, BodyDataStream};
use axum::http::{header, Request, StatusCode};
use common::{rec, send, Fixture, HOST};
use futures_util::StreamExt;
use lodestash_api::EventTiming;
use serde_json::{json, Value};

/// One image asset, and the idle lane off — this test says what changes the catalog.
fn wall() -> (Fixture, i64) {
    std::env::set_var("LODESTASH_NO_PREVIEW_DRAIN", "1");
    let mut id = 0;
    let f = Fixture::new(|c, _| {
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        c.record_crawl(src, None, &[rec("wall.png", "image")])
            .unwrap();
        id = c.assets_needing_tags(1).unwrap()[0].asset_id;
    });
    f.open_vocabulary();
    (f, id)
}

/// The feed, as a bearer caller opens it.
async fn open(f: &Fixture) -> Frames {
    let res = tower::ServiceExt::oneshot(
        f.app(),
        Request::get("/v1/events")
            .header(header::HOST, HOST)
            .header(header::AUTHORIZATION, format!("Bearer {}", f.token()))
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    Frames {
        body: res.into_body().into_data_stream(),
        text: String::new(),
    }
}

struct Frames {
    body: BodyDataStream,
    text: String,
}

/// One SSE frame: its event name (`""` for a comment) and data.
#[derive(Debug, PartialEq)]
enum Frame {
    Event(String, Value),
    Comment,
}

impl Frames {
    /// The next frame within `wait`; `None` when the stream ended, `Err` when nothing came.
    async fn next(&mut self, wait: Duration) -> Result<Option<Frame>, ()> {
        loop {
            if let Some(end) = self.text.find("\n\n") {
                let raw: String = self.text.drain(..end + 2).collect();
                let (mut name, mut data) = (None, String::new());
                for line in raw.lines() {
                    if let Some(v) = line.strip_prefix("event:") {
                        name = Some(v.trim().to_string());
                    } else if let Some(v) = line.strip_prefix("data:") {
                        data.push_str(v.trim());
                    }
                }
                return Ok(Some(match name {
                    Some(name) => Frame::Event(name, serde_json::from_str(&data).unwrap()),
                    None => Frame::Comment,
                }));
            }
            match tokio::time::timeout(wait, self.body.next()).await {
                Err(_) => return Err(()),
                Ok(None) => return Ok(None),
                Ok(Some(chunk)) => self
                    .text
                    .push_str(&String::from_utf8_lossy(&chunk.unwrap())),
            }
        }
    }

    /// The next `name` event within `wait`, skipping comments and other events.
    async fn next_event(&mut self, name: &str, wait: Duration) -> Option<Value> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match self.next(left).await {
                Ok(Some(Frame::Event(n, data))) if n == name => return Some(data),
                Ok(Some(_)) => continue,
                _ => return None,
            }
        }
    }

    /// The next `changed` event within `wait` that announces a catalog change past `catalog_gen`
    /// — skipping the ones that carry only what was already there. Opening the app can publish a
    /// `config_gen` change of its own, and it may arrive after the feed opens, after the test's
    /// write, or between: the generations say which event is which, where waiting for the feed
    /// to go quiet for 600 ms did not (2 runs in 100 of this binary beside two other test loops
    /// heard the opening's `config_gen` as the write's event; KANBAN R16).
    async fn next_change_past(&mut self, catalog_gen: u64, wait: Duration) -> Option<Value> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            let changed = self.next_event("changed", left).await?;
            if changed["catalog_gen"].as_u64().unwrap() > catalog_gen {
                return Some(changed);
            }
        }
    }
}

fn generation(res: &axum::http::HeaderMap) -> u64 {
    res.get("x-lodestash-gen")
        .expect("a read carries the generation")
        .to_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn read_asset(f: &Fixture, id: i64) -> u64 {
    let res = tower::ServiceExt::oneshot(
        f.app(),
        common::get_req(&format!("/v1/assets/{id}"), Some(&f.token()), None),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    generation(res.headers())
}

/// A write is one `changed` event, at a higher generation than the read before it, naming who
/// wrote — and the next read carries a generation at least the event's.
#[tokio::test]
async fn a_write_is_one_changed_event_and_the_next_read_is_at_least_its_generation() {
    let (f, id) = wall();
    let before = read_asset(&f, id).await;
    let mut feed = open(&f).await;
    let status = feed
        .next_event("status", Duration::from_secs(2))
        .await
        .expect("the status, first");
    assert_eq!(status["state"], "ready");

    let gen = f.engine.catalog_generation();
    // An agent write that lands at once (an agent's `add_tag` waits for the person: ADR-0047).
    let (s, w) = f.post("/v1/stage", json!({ "asset_id": id })).await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let changed = feed
        .next_change_past(gen, Duration::from_secs(2))
        .await
        .expect("the write was announced");
    let keys: Vec<&str> = changed
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["catalog_gen", "config_gen", "jobs_gen", "origins"],
        "generations and origins, nothing else: {changed}"
    );
    let at = changed["catalog_gen"].as_u64().unwrap();
    assert!(at > before, "{at} after {before}");
    assert_eq!(changed["origins"], json!(["agent"]));
    assert!(
        feed.next_change_past(at, Duration::from_millis(700))
            .await
            .is_none(),
        "one write, one event"
    );
    assert!(read_asset(&f, id).await >= at);
}

/// A saved setting is a change too: `config_gen` climbs.
#[tokio::test]
async fn a_settings_change_moves_the_config_generation() {
    let (f, _) = wall();
    let mut feed = open(&f).await;
    feed.next_event("status", Duration::from_secs(2)).await;
    f.release_bytes(true);
    let changed = feed
        .next_event("changed", Duration::from_secs(2))
        .await
        .expect("the save was announced");
    assert!(changed["config_gen"].as_u64().unwrap() >= 1, "{changed}");
}

/// Creating a mapping library is a catalog change like any other: another window hears it as
/// one `changed` event from the person, and its next read of the libraries lists the new one.
/// (P7 Screens B saw it unannounced once within 6 s; this pins that the engine announces it.)
#[tokio::test]
async fn creating_a_taxonomy_is_announced() {
    let (f, _) = wall();
    let cookie = common::sign_in(&f).await;
    let mut feed = open(&f).await;
    feed.next_event("status", Duration::from_secs(2)).await;
    let before = f.engine.catalog_generation();
    let (s, w) = send(
        f.app(),
        common::ui(
            axum::http::Method::POST,
            "/v1/taxonomies",
            &cookie,
            Some(common::ORIGIN),
            Some(json!({ "name": "Biomes" })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let changed = feed
        .next_change_past(before, Duration::from_secs(2))
        .await
        .expect("the new taxonomy was announced");
    assert!(
        changed["catalog_gen"].as_u64().unwrap() > before,
        "{changed}"
    );
    assert_eq!(changed["origins"], json!(["user"]));
    let (s, list) = send(
        f.app(),
        common::ui(
            axum::http::Method::GET,
            "/v1/taxonomies",
            &cookie,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{list}");
    assert!(
        list["taxonomies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "Biomes"),
        "{list}"
    );
}

/// A client that stops reading is dropped once its small queue is full: the stream ends rather
/// than buffer for it. One that keeps reading is not — not even after the process stalled for
/// many heartbeats, which come back as one, not as a burst.
///
/// On the runtime's paused clock (KANBAN R16): the feed and the test share one thread, and on
/// the wall clock a loaded machine that left it unscheduled for ~100 ms let five 20 ms heartbeats
/// fall due at once — the reading client was dropped (reproduced with a 150 ms
/// `std::thread::sleep` between two reads). Here time moves only when the runtime has nothing to
/// do, or when the test says so.
#[tokio::test(start_paused = true)]
async fn a_client_that_stops_reading_is_disconnected() {
    let (f, _) = wall();
    f.state.set_event_timing(EventTiming {
        heartbeat: Duration::from_millis(20),
        queue: 4,
    });

    let mut reading = open(&f).await;
    for i in 0..20 {
        if i == 10 {
            // A stall: ten heartbeats fall due while nothing runs.
            tokio::time::advance(Duration::from_millis(200)).await;
        }
        assert!(
            matches!(reading.next(Duration::from_secs(1)).await, Ok(Some(_))),
            "a reading client was dropped"
        );
    }

    let mut stalled = open(&f).await;
    assert!(matches!(
        stalled.next(Duration::from_secs(1)).await,
        Ok(Some(_))
    ));
    // Not reading while a few dozen heartbeats fall due.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let mut seen = 0;
    loop {
        match stalled.next(Duration::from_secs(1)).await {
            Ok(None) => break,
            Ok(Some(_)) => seen += 1,
            Err(()) => panic!("the stalled client is still connected"),
        }
        assert!(
            seen <= 4,
            "more than the queue was kept for a stalled client"
        );
    }
}

/// `GET /v1/status` answers either caller with the engine's status and the config's, and carries
/// the generation like any read. The feed needs credentials like any `/v1` route.
#[tokio::test]
async fn status_answers_the_engines_state_and_the_feed_needs_credentials() {
    let (f, _) = wall();
    let res = tower::ServiceExt::oneshot(
        f.app(),
        common::get_req("/v1/status", Some(&f.token()), None),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    generation(res.headers());
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        body,
        json!({ "state": "ready", "config_recovered": null, "config_unreadable": null, "catalog_damaged": null })
    );
    // Not a tool: switching every agent tool off does not hide it.
    f.allow_only(&[]);
    assert_eq!(f.get("/v1/status").await.0, StatusCode::OK);

    let (s, b) = send(
        f.app(),
        Request::get("/v1/events")
            .header(header::HOST, HOST)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("unauthorized"))
    );
}
