//! The Library's operations (v2 plan Task 3.6) through HTTP as the person, on a temp catalog —
//! every result read back by a separate call — and Remove / Delete (ADR-0027). No test here can
//! reach the real recycle bin: the fixture's engine is laid out under a temp dir
//! (`EngineConfig::under`), whose bin is a folder in it, and the first test says so.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode};
use common::{send, sign_in, ui, Fixture, ORIGIN};
use lodestash_core::catalog::CrawlRecord;
use lodestash_engine::types::PersistBatch;
use lodestash_engine::Op;
use serde_json::{json, Value};

struct Lib {
    f: Fixture,
    cookie: String,
    root: PathBuf,
}

/// `(name, media type, size, content hash)` per file of `<dir>/lib`.
const FILES: &[(&str, &str, i64, &str)] = &[
    ("acorn.png", "image", 300, "H-acorn"),
    ("bark.png", "image", 100, "H-bark"),
    ("cedar.png", "image", 500, "H-cedar"),
    ("drum.wav", "audio", 200, "H-drum"),
    ("elm.png", "image", 400, "H-elm"),
    ("fern.png", "image", 600, "H-fern"),
    ("gorse.png", "image", 700, "H-gorse"),
];

fn record(name: &str, media: &str, size: i64, hash: &str) -> CrawlRecord {
    CrawlRecord {
        rel_path: name.into(),
        name: name.into(),
        media_type: media.into(),
        size_bytes: size,
        mtime: 1,
        workspace_rel: None,
        content_hash: Some(hash.into()),
    }
}

/// A short mono 16-bit PCM WAV.
fn wav() -> Vec<u8> {
    let samples: Vec<i16> = (0..800)
        .map(|i| ((i as f32 * 0.2).sin() * 12000.0) as i16)
        .collect();
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&16000u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

impl Lib {
    async fn new() -> Lib {
        let f = Fixture::new(|cat, dir| {
            let lib = dir.join("lib");
            std::fs::create_dir_all(&lib).unwrap();
            for (name, ..) in FILES {
                let bytes = if name.ends_with(".wav") {
                    wav()
                } else {
                    format!("bytes of {name}").into_bytes()
                };
                std::fs::write(lib.join(name), bytes).unwrap();
            }
            let src = cat
                .upsert_import_source("Forest", &lib.to_string_lossy(), "folder")
                .unwrap();
            let records: Vec<CrawlRecord> = FILES
                .iter()
                .map(|(n, m, s, h)| record(n, m, *s, h))
                .collect();
            cat.record_crawl(src, None, &records).unwrap();
            cat.create_collection("Picks").unwrap();
            cat.upsert_trait("free", "mossy", Some("image"), Some("green growth"), false)
                .unwrap();
        });
        let cookie = sign_in(&f).await;
        let root = f.dir.path().join("lib");
        Lib { f, cookie, root }
    }

    fn id(&self, name: &str) -> i64 {
        let cat = lodestash_core::catalog::Catalog::open_reader(&self.f.cfg.catalog).unwrap();
        let ids = cat.recent_asset_ids(1000).unwrap();
        cat.asset_summaries_with_trash(&ids)
            .unwrap()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no asset {name}"))
            .id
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

    async fn put(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        send(
            self.f.app(),
            ui(Method::PUT, uri, &self.cookie, Some(ORIGIN), Some(body)),
        )
        .await
    }

    /// The library page's names, in order.
    async fn names(&self, query: &str) -> Vec<String> {
        let (s, page) = self.get(&format!("/v1/library/assets?{query}")).await;
        assert_eq!(s, StatusCode::OK, "{page}");
        page["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// A scan of `<dir>/lib` reporting `files`, through the writer as a crawl sends it.
    fn scan(&self, files: &[(&str, &str, i64, &str)]) {
        self.f
            .engine
            .writer()
            .run(Op::PersistScan {
                batches: vec![PersistBatch {
                    root: self.root.to_string_lossy().into_owned(),
                    name: "Forest".into(),
                    excludes_json: None,
                    records: files
                        .iter()
                        .map(|(n, m, s, h)| record(n, m, *s, h))
                        .collect(),
                }],
                packs: Vec::new(),
            })
            .expect("scan");
    }

    fn bin(&self) -> PathBuf {
        self.f.dir.path().join("recycle-bin")
    }
}

/// The fixture's engine sends deleted files to a folder under its own temp dir — never the OS bin.
#[tokio::test]
async fn the_test_engine_never_reaches_the_real_recycle_bin() {
    let l = Lib::new().await;
    assert_eq!(
        l.f.engine.config().recycle,
        lodestash_engine::recycle::Recycle::Folder(l.bin())
    );
}

/// The vocabulary policy is the person's Settings field (ENGINE-API §2, §8.5): a new config reads
/// `extend_with_approval`; the person sets another of the three; a word that is not one is `400`
/// and changes nothing; a write that leaves it out keeps it; and an agent's bearer cannot set it.
#[tokio::test]
async fn the_vocabulary_policy_is_the_persons_setting() {
    let l = Lib::new().await;
    let (s, settings) = l.get("/v1/settings").await;
    assert_eq!(s, StatusCode::OK, "{settings}");
    assert_eq!(settings["mcp_vocabulary_policy"], "extend_with_approval");

    let mut change = settings.clone();
    change["mcp_vocabulary_policy"] = json!("controlled");
    let (s, stored) = l.put("/v1/settings", change).await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert_eq!(stored["mcp_vocabulary_policy"], "controlled");

    let mut bad = settings.clone();
    bad["mcp_vocabulary_policy"] = json!("loose");
    let (s, e) = l.put("/v1/settings", bad).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");
    assert_eq!(e["error"]["code"], "invalid_argument", "{e}");

    let mut without = settings.clone();
    without
        .as_object_mut()
        .unwrap()
        .remove("mcp_vocabulary_policy");
    let (s, stored) = l.put("/v1/settings", without).await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    assert_eq!(
        stored["mcp_vocabulary_policy"], "controlled",
        "absent keeps it"
    );

    let mut agent = settings;
    agent["mcp_vocabulary_policy"] = json!("open");
    let bearer = axum::http::Request::put("/v1/settings")
        .header(axum::http::header::HOST, common::HOST)
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .header(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {}", l.f.token()),
        )
        .body(axum::body::Body::from(agent.to_string()))
        .unwrap();
    let (s, _) = send(l.f.app(), bearer).await;
    assert!(s.is_client_error(), "a bearer set the policy: {s}");
    let (_, again) = l.get("/v1/settings").await;
    assert_eq!(again["mcp_vocabulary_policy"], "controlled");
}

/// The five sort keys are total orders over the snapshot; filters narrow; counts agree.
#[tokio::test]
async fn query_sorts_filters_and_counts() {
    let l = Lib::new().await;
    assert_eq!(
        l.names("sort=name").await,
        [
            "acorn.png",
            "bark.png",
            "cedar.png",
            "drum.wav",
            "elm.png",
            "fern.png",
            "gorse.png"
        ]
    );
    assert_eq!(
        l.names("sort=size_desc").await[..3],
        ["gorse.png", "fern.png", "cedar.png"]
    );
    assert_eq!(
        l.names("sort=size_asc").await[..2],
        ["bark.png", "drum.wav"]
    );
    assert_eq!(
        l.names("sort=tris").await.len(),
        7,
        "no triangle counts: name order"
    );
    assert_eq!(l.names("").await.len(), 7);
    assert_eq!(l.names("text=cedar").await, ["cedar.png"]);
    assert_eq!(l.names("media_types=audio").await, ["drum.wav"]);
    assert_eq!(
        l.names("media_types=audio&media_types=image&sort=name&limit=2")
            .await,
        ["acorn.png", "bark.png"]
    );
    // Every code of the enum is accepted as the catalog spells it — `model_3d`, with its
    // underscore — and nothing else is.
    for code in [
        "model_3d", "texture", "audio", "image", "sprite", "material", "font",
    ] {
        let (s, page) = l
            .get(&format!("/v1/library/assets?media_types={code}"))
            .await;
        assert_eq!(s, StatusCode::OK, "{code}: {page}");
    }
    assert_eq!(l.names("media_types=model_3d").await.len(), 0);
    let (s, bad) = l.get("/v1/library/assets?media_types=model3d").await;
    assert_eq!(
        (s, bad["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    assert_eq!(l.names("statuses=unidentified").await.len(), 7);
    assert_eq!(l.names("statuses=confirmed").await.len(), 0);
    let (s, bad) = l.get("/v1/library/assets?sort=rating").await;
    assert_eq!(
        (s, bad["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );

    let (s, page) = l.get("/v1/library/assets?sort=name&limit=1").await;
    assert_eq!(s, StatusCode::OK);
    let a = &page["assets"][0];
    assert_eq!(page["total"], 7);
    assert_eq!(a["size_bytes"], 300);
    assert_eq!(a["preview_url"], format!("/v1/assets/{}/thumb", a["id"]));
    assert_eq!(a["favorite"], false);
    assert_eq!(a["staged"], false);
    assert_eq!(a["imported_in"], json!([]));

    let (s, counts) = l.get("/v1/library/counts").await;
    assert_eq!(s, StatusCode::OK, "{counts}");
    assert_eq!(counts["total"], 7);
    assert_eq!(counts["unidentified"], 7);
    assert_eq!(counts["libraries"][0]["name"], "Forest");
    let audio = counts["media_types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["key"] == "audio")
        .unwrap()
        .clone();
    assert_eq!(audio["count"], 1);
}

/// Cursor paging returns every asset that was there exactly once, though an asset that sorts
/// first is added and another starred between pages.
#[tokio::test]
async fn paging_returns_every_asset_once_under_a_concurrent_write() {
    let l = Lib::new().await;
    std::fs::write(l.root.join("aaa.png"), b"new").unwrap();
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/v1/library/assets?sort=name&limit=2&cursor={c}"),
            None => "/v1/library/assets?sort=name&limit=2".to_string(),
        };
        let (s, page) = l.get(&uri).await;
        assert_eq!(s, StatusCode::OK, "{page}");
        for a in page["assets"].as_array().unwrap() {
            seen.push(a["name"].as_str().unwrap().to_string());
        }
        pages += 1;
        if pages == 1 {
            // The concurrent writes: a new asset that sorts before the cursor, and a star.
            let mut files = FILES.to_vec();
            files.push(("aaa.png", "image", 3, "H-aaa"));
            l.scan(&files);
            let (s, _) = l
                .post(
                    "/v1/assets/favorite",
                    json!({ "asset_ids": [l.id("elm.png")], "on": true }),
                )
                .await;
            assert_eq!(s, StatusCode::OK);
        }
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => break,
        }
    }
    let mut want: Vec<String> = FILES.iter().map(|f| f.0.to_string()).collect();
    want.sort();
    let mut got = seen.clone();
    got.sort();
    got.dedup();
    assert_eq!(got.len(), seen.len(), "an asset came twice: {seen:?}");
    assert_eq!(got, want, "every asset that was there, once: {seen:?}");

    // A cursor is for its own query.
    let (_, first) = l.get("/v1/library/assets?sort=name&limit=2").await;
    let first = first["next_cursor"].as_str().unwrap().to_string();
    let (s, b) = l
        .get(&format!(
            "/v1/library/assets?sort=size_asc&limit=2&cursor={first}"
        ))
        .await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_cursor"))
    );
    let _ = cursor;
    let (s, b) = l.get("/v1/library/assets?cursor=q1.0.1.ffff.61").await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_cursor"))
    );
}

/// Favourite, tag, untag, collections, links, settings, project, traits: each written as the
/// person and read back by a separate call.
#[tokio::test]
async fn each_write_reads_back() {
    let l = Lib::new().await;
    let (acorn, bark) = (l.id("acorn.png"), l.id("bark.png"));

    let (s, w) = l
        .post(
            "/v1/assets/favorite",
            json!({ "asset_ids": [acorn], "on": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["changed"], 1);
    assert!(w["gen"].as_u64().unwrap() > 0);
    assert_eq!(l.names("favorites=true").await, ["acorn.png"]);

    let (s, w) = l
        .post(
            "/v1/tags/assign",
            json!({ "asset_ids": [acorn, bark], "value": "mossy" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert!(w["op_id"].is_i64(), "a tag write is undoable: {w}");
    assert_eq!(
        l.names("tags=mossy&sort=name").await,
        ["acorn.png", "bark.png"]
    );
    let (_, detail) = l.get(&format!("/v1/assets/{acorn}/detail")).await;
    let tag = &detail["tags"][0];
    assert_eq!(
        (tag["value"].as_str(), tag["source"].as_str()),
        (Some("mossy"), Some("manual"))
    );
    assert_eq!(detail["library"]["name"], "Forest");
    assert!(detail["abs_path"].as_str().unwrap().ends_with("acorn.png"));

    let (s, _) = l
        .post(
            "/v1/tags/unassign",
            json!({ "asset_ids": [bark], "value": "mossy" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(l.names("tags=mossy").await, ["acorn.png"]);

    let picks = {
        let (_, c) = send(
            l.f.app(),
            common::get_req("/v1/collections", Some(&l.f.token()), None),
        )
        .await;
        c["collections"][0]["id"].as_i64().unwrap()
    };
    let (s, _) = l
        .post(
            &format!("/v1/collections/{picks}/add"),
            json!({ "asset_ids": [acorn, bark] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        l.names(&format!("collection_id={picks}&sort=name")).await,
        ["acorn.png", "bark.png"]
    );
    let (_, detail) = l.get(&format!("/v1/assets/{acorn}/detail")).await;
    assert_eq!(detail["collection_ids"], json!([picks]));
    let (s, _) = l
        .post(
            &format!("/v1/collections/{picks}/remove"),
            json!({ "asset_ids": [bark] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        l.names(&format!("collection_id={picks}")).await,
        ["acorn.png"]
    );

    // A dependency edge acorn → bark, then ignored and restored.
    rusqlite::Connection::open(&l.f.cfg.catalog)
        .unwrap()
        .execute(
            "INSERT INTO asset_relationship (id, from_asset_id, to_asset_id, kind, source, state)
             VALUES (900, ?1, ?2, 'uses_texture', 'unity_meta', 'resolved')",
            [acorn, bark],
        )
        .unwrap();
    let (_, detail) = l.get(&format!("/v1/assets/{acorn}/detail")).await;
    let link = &detail["links"][0];
    assert_eq!(
        (link["id"].as_i64(), link["name"].as_str()),
        (Some(900), Some("bark.png"))
    );
    let (s, w) = l.post("/v1/links/900/ignore", json!({})).await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let (_, detail) = l.get(&format!("/v1/assets/{acorn}/detail")).await;
    assert_eq!(detail["links"][0]["state"], "ignored", "{detail}");
    let (s, _) = l.post("/v1/links/900/restore", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    let (_, detail) = l.get(&format!("/v1/assets/{acorn}/detail")).await;
    assert_ne!(detail["links"][0]["state"], "ignored");

    let (s, mut settings) = l.get("/v1/settings").await;
    assert_eq!(s, StatusCode::OK);
    assert!(settings.get("api_key").is_none(), "the key is write-only");
    settings["confirm_before_trash"] = json!(!settings["confirm_before_trash"].as_bool().unwrap());
    let (s, stored) = l.put("/v1/settings", settings.clone()).await;
    assert_eq!(s, StatusCode::OK, "{stored}");
    let (_, again) = l.get("/v1/settings").await;
    assert_eq!(
        again["confirm_before_trash"],
        settings["confirm_before_trash"]
    );

    let (_, traits) = l.get("/v1/traits").await;
    let mossy = &traits["traits"][0];
    assert_eq!(
        (mossy["name"].as_str(), mossy["scope"].as_str()),
        (Some("mossy"), Some("image"))
    );
    assert_eq!(mossy["usage"], "green growth");

    let (s, reg) =
        l.f.post(
            "/v1/projects/register",
            json!({ "project_path": l.f.dir.path().join("Game").to_string_lossy() }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{reg}");
    let project = reg["project_id"].as_i64().unwrap();
    let (s, p) = l
        .put(
            &format!("/v1/projects/{project}"),
            json!({ "color": "#c08a3e", "dest_subfolder": "Art/Props" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let (_, projects) = l.f.get("/v1/projects").await;
    assert_eq!(projects["projects"][0]["color"], "#c08a3e", "{projects}");
    assert_eq!(projects["projects"][0]["dest_subfolder"], "Art/Props");
    let (s, b) = l
        .put(
            &format!("/v1/projects/{project}"),
            json!({ "dest_subfolder": "../out" }),
        )
        .await;
    assert!(s.is_client_error(), "{b}");
    let (s, _) = l.put("/v1/projects/999", json!({ "color": "#fff" })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The tray: staged in order, with what importing it would copy.
    for name in ["cedar.png", "acorn.png"] {
        let (s, b) =
            l.f.post("/v1/stage", json!({ "asset_id": l.id(name) }))
                .await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }
    let (s, tray) = l.get("/v1/stage/tray").await;
    assert_eq!(s, StatusCode::OK, "{tray}");
    let order: Vec<&str> = tray["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["cedar.png", "acorn.png"], "staged order");
    // The link acorn → bark was ignored and restored: a restored link resolves again by what it
    // declared, and this one declared nothing — so it is a missing dependency now.
    assert_eq!(tray["closure"]["files"], 2, "{tray}");
    assert_eq!(tray["closure"]["missing"], 1, "{tray}");
    assert_eq!(tray["project"]["color"], "#c08a3e");
    assert_eq!(tray["assets"][0]["staged"], true);

    let (s, wave) = l
        .get(&format!("/v1/assets/{}/waveform?bars=32", l.id("drum.wav")))
        .await;
    assert_eq!(s, StatusCode::OK, "{wave}");
    assert_eq!(wave["peaks"].as_array().unwrap().len(), 32);
    assert!(wave["duration_s"].as_f64().unwrap() > 0.09);
}

/// Undo by op id reverts that op — the person's — and not a newer one an agent made.
#[tokio::test]
async fn undo_by_op_id_reverts_that_op_not_a_newer_agent_op() {
    let l = Lib::new().await;
    l.f.open_vocabulary();
    let acorn = l.id("acorn.png");
    let (_, w) = l
        .post(
            "/v1/tags/assign",
            json!({ "asset_ids": [acorn], "value": "oak" }),
        )
        .await;
    let mine = w["op_id"].as_i64().unwrap();
    let (s, b) =
        l.f.post(
            &format!("/v1/assets/{acorn}/tags"),
            json!({ "value": "pine" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (_, history) = l.get("/v1/history").await;
    assert_ne!(
        history["undo"][0]["op_id"], mine,
        "the agent's op is newer: {history}"
    );

    let (s, w) = l.post("/v1/undo", json!({ "op_id": mine })).await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let values = |d: &Value| -> Vec<String> {
        d["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["value"].as_str().unwrap().to_string())
            .collect()
    };
    let (_, detail) = l.get(&format!("/v1/assets/{acorn}/detail")).await;
    assert_eq!(values(&detail), ["pine"], "{detail}");
    let (_, history) = l.get("/v1/history").await;
    assert_eq!(history["redo"][0]["op_id"], mine);

    let (s, _) = l.post("/v1/redo", json!({ "op_id": mine })).await;
    assert_eq!(s, StatusCode::OK);
    let (_, detail) = l.get(&format!("/v1/assets/{acorn}/detail")).await;
    let mut v = values(&detail);
    v.sort();
    assert_eq!(v, ["oak", "pine"]);
}

/// Remove: out of the library and into the Trash, a rescan does not bring it back nor add a row;
/// Restore brings it back with its tags and favourite. Undo of the remove also restores it.
#[tokio::test]
async fn remove_holds_through_a_rescan_and_restore_brings_everything_back() {
    let l = Lib::new().await;
    let elm = l.id("elm.png");
    l.post(
        "/v1/assets/favorite",
        json!({ "asset_ids": [elm], "on": true }),
    )
    .await;
    l.post(
        "/v1/tags/assign",
        json!({ "asset_ids": [elm], "value": "tall" }),
    )
    .await;

    let (s, w) = l
        .post("/v1/assets/trash", json!({ "asset_ids": [elm] }))
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let removed = w["op_id"].as_i64().expect("undoable");
    l.scan(FILES);
    assert!(!l.names("").await.contains(&"elm.png".to_string()));
    assert_eq!(l.names("trash=true").await, ["elm.png"]);
    let rows: i64 = rusqlite::Connection::open(&l.f.cfg.catalog)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM asset_file WHERE rel_path = 'elm.png'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 1, "the scan made no second row");
    let (_, counts) = l.get("/v1/library/counts").await;
    assert_eq!(
        (counts["total"].as_i64(), counts["trashed"].as_i64()),
        (Some(6), Some(1))
    );

    let (s, _) = l
        .post("/v1/assets/restore", json!({ "asset_ids": [elm] }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, detail) = l.get(&format!("/v1/assets/{elm}/detail")).await;
    assert_eq!(detail["favorite"], true, "{detail}");
    assert_eq!(detail["tags"][0]["value"], "tall");
    assert_eq!(detail["trashed"], false);

    // Removed again, and undone instead.
    let (_, w) = l
        .post("/v1/assets/trash", json!({ "asset_ids": [elm] }))
        .await;
    let (s, _) = l.post("/v1/undo", json!({ "op_id": w["op_id"] })).await;
    assert_eq!(s, StatusCode::OK);
    assert!(l.names("").await.contains(&"elm.png".to_string()));
    let _ = removed;
}

/// Delete (ADR-0027): the file goes to the (test) bin; the asset is in neither the library nor the
/// Trash and cannot be restored; the file put back at its path → the next scan makes the same asset
/// live with its tags; different content there is a new asset. An in-pack asset is refused.
#[tokio::test]
async fn delete_sends_the_file_to_the_bin_and_a_scan_brings_it_back() {
    let l = Lib::new().await;
    let fern = l.id("fern.png");
    let file = l.root.join("fern.png");
    l.post(
        "/v1/tags/assign",
        json!({ "asset_ids": [fern], "value": "frond" }),
    )
    .await;

    // A confirmation that names another path refuses everything.
    let (s, b) = l
        .post(
            "/v1/assets/delete-files",
            json!({ "asset_ids": [fern], "confirmed_paths": ["C:/elsewhere/fern.png"] }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert!(file.exists());

    let (s, out) = l
        .post(
            "/v1/assets/delete-files",
            json!({ "asset_ids": [fern], "confirmed_paths": [file.to_string_lossy()] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["outcomes"][0]["result"], "deleted", "{out}");
    assert_eq!(out["op_id"], Value::Null, "not undoable");
    assert!(!file.exists(), "the file left its folder");
    let binned: Vec<_> = std::fs::read_dir(l.bin()).unwrap().flatten().collect();
    assert_eq!(binned.len(), 1, "it is in the test bin");
    assert!(!l.names("").await.contains(&"fern.png".to_string()));
    assert!(
        l.names("trash=true").await.is_empty(),
        "not in the Trash either"
    );
    let (s, _) = l.get(&format!("/v1/assets/{fern}/detail")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, w) = l
        .post("/v1/assets/restore", json!({ "asset_ids": [fern] }))
        .await;
    assert_eq!(w["changed"], 0, "Restore cannot bring back a deleted file");

    // Put back from the bin: the next scan finds the same content at its path.
    std::fs::rename(binned[0].path(), &file).unwrap();
    l.scan(FILES);
    let (s, detail) = l.get(&format!("/v1/assets/{fern}/detail")).await;
    assert_eq!(s, StatusCode::OK, "the same asset id, live: {detail}");
    assert_eq!(detail["tags"][0]["value"], "frond", "tags intact");
    assert!(l.names("").await.contains(&"fern.png".to_string()));

    // Deleted again; this time other content arrives at the path: a new asset.
    let (_, out) = l
        .post(
            "/v1/assets/delete-files",
            json!({ "asset_ids": [fern], "confirmed_paths": [file.to_string_lossy()] }),
        )
        .await;
    assert_eq!(out["outcomes"][0]["result"], "deleted");
    std::fs::write(&file, b"another fern").unwrap();
    let mut files = FILES.to_vec();
    files[5] = ("fern.png", "image", 12, "H-other");
    l.scan(&files);
    let (s, _) = l.get(&format!("/v1/assets/{fern}/detail")).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "the deleted asset stays deleted");
    let (_, page) = l.get("/v1/library/assets?text=fern").await;
    let new_id = page["assets"][0]["id"].as_i64().unwrap();
    assert_ne!(new_id, fern, "a new asset");
    assert_eq!(page["assets"][0]["tags"], json!([]));
}

/// Nothing inside a package is deleted — its "file" is part of an archive; the answer says why.
#[tokio::test]
async fn an_in_pack_asset_is_refused_with_its_reason() {
    let l = Lib::new().await;
    rusqlite::Connection::open(&l.f.cfg.catalog)
        .unwrap()
        .execute_batch(
            "INSERT INTO package (id, uuid, source_id, package_path, name) VALUES (10, 'p', 1, 'G:/cache/Pack.unitypackage', 'Pack');
             INSERT INTO package_entry (id, package_id, guid, pathname, tar_offset, size_bytes)
                 VALUES (100, 10, 'feedfacefeedfacefeedfacefeedface', 'Assets/Rock.png', 4096, 5);
             INSERT INTO asset (id, uuid, source_id, media_type_id, package_id, name, created_at, updated_at)
                 VALUES (77, 'in-pack', 1, (SELECT id FROM media_type WHERE code = 'image'), 10, 'Rock', 0, 0);
             INSERT INTO asset_file (id, asset_id, rel_path, ext, size_bytes, mtime, package_entry_id, workspace_rel)
                 VALUES (77, 77, 'Rock.png', 'png', 5, 0, 100, NULL);
             UPDATE asset SET primary_file_id = 77 WHERE id = 77;",
        )
        .unwrap();
    let (s, out) = l
        .post(
            "/v1/assets/delete-files",
            json!({ "asset_ids": [77], "confirmed_paths": [""] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["outcomes"][0]["result"], "refused");
    assert!(
        out["outcomes"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("package"),
        "{out}"
    );
    assert!(!l.bin().exists() || std::fs::read_dir(l.bin()).unwrap().next().is_none());
}

/// A volume with no recycle bin refuses the file; nothing falls back to unlinking it.
#[tokio::test]
async fn no_recycle_bin_is_a_refusal_not_a_permanent_delete() {
    let l = Lib::new().await;
    l.f.engine
        .set_recycle_bin(Arc::new(lodestash_engine::recycle::NoBin));
    let gorse = l.root.join("gorse.png");
    let (_, out) = l
        .post("/v1/assets/delete-files", json!({ "asset_ids": [l.id("gorse.png")], "confirmed_paths": [gorse.to_string_lossy()] }))
        .await;
    assert_eq!(out["outcomes"][0]["result"], "refused", "{out}");
    assert!(gorse.exists(), "the file is where it was");
    assert!(l.names("").await.contains(&"gorse.png".to_string()));
}

/// The desktop's actions run in the shell that attached them; with none, the answer says so.
#[tokio::test]
async fn reveal_open_and_the_folder_dialog_go_through_the_shell() {
    struct Fake(Mutex<Vec<String>>);
    impl lodestash_engine::ops::Desktop for Fake {
        fn reveal(&self, path: &Path) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .push(format!("reveal {}", path.display()));
            Ok(())
        }
        fn open(&self, path: &Path) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .push(format!("open {}", path.display()));
            Ok(())
        }
        fn pick_folder(&self, title: &str) -> Result<Option<PathBuf>, String> {
            self.0.lock().unwrap().push(format!("pick {title}"));
            Ok(Some(PathBuf::from("C:/Exports")))
        }
        fn pick_file(&self, _: &str, _: &[String]) -> Result<Option<PathBuf>, String> {
            Ok(None)
        }
        fn open_url(&self, url: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("url {url}"));
            Ok(())
        }
    }
    let l = Lib::new().await;
    let acorn = l.id("acorn.png");
    let (s, b) = l
        .post(&format!("/v1/assets/{acorn}/reveal"), json!({}))
        .await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("unavailable"))
    );

    let fake = Arc::new(Fake(Mutex::default()));
    l.f.engine.set_desktop(fake.clone());
    assert_eq!(
        l.post(&format!("/v1/assets/{acorn}/reveal"), json!({}))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        l.post(&format!("/v1/assets/{acorn}/open"), json!({}))
            .await
            .0,
        StatusCode::OK
    );
    let (s, picked) = l
        .post("/v1/system/pick-folder", json!({ "title": "Export to" }))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(picked["path"], "C:/Exports");
    let calls = fake.0.lock().unwrap().clone();
    assert!(
        calls[0].starts_with("reveal ") && calls[0].ends_with("acorn.png"),
        "{calls:?}"
    );
    assert!(calls[1].starts_with("open "));
    assert_eq!(calls[2], "pick Export to");
}

/// The four facets M35 added reach the inspector: a sound's sample rate and channels are in
/// `asset_detail.stats` once it has been measured, and absent — not zero, not null — before.
#[tokio::test]
async fn a_measured_sounds_rate_and_channels_are_in_its_stats() {
    let l = Lib::new().await;
    let drum = l.id("drum.wav");
    let (_, before) = l.get(&format!("/v1/assets/{drum}/detail")).await;
    for facet in [
        "sample_rate_hz",
        "channels",
        "materials",
        "pixel_format",
        "bones",
        "color_space",
    ] {
        assert!(before["stats"].get(facet).is_none(), "{facet}: {before}");
    }

    let (s, job) = l.post("/v1/identify", json!({ "asset_ids": [drum] })).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{job}");
    l.f.settle(job["job_id"].as_str().unwrap()).await;

    let (_, after) = l.get(&format!("/v1/assets/{drum}/detail")).await;
    let stats = &after["stats"];
    // The fixture's clip is 800 samples of 8 kHz mono PCM.
    assert_eq!(
        (stats["sample_rate_hz"].as_i64(), stats["channels"].as_i64()),
        (Some(8000), Some(1)),
        "{after}"
    );
    assert!(stats["duration_s"].as_f64().is_some(), "{after}");
    assert!(stats.get("materials").is_none(), "a sound has no materials");
    assert!(stats.get("pixel_format").is_none());
    assert!(stats.get("bones").is_none(), "a sound has no bones");
    assert!(stats.get("color_space").is_none());
}

/// M39's two reach the inspector and the grid as `stats.bones` and `stats.color_space`, from
/// the catalog's columns — whatever measured them (the engine's facet tests prove the measuring).
#[tokio::test]
async fn bones_and_color_space_are_in_an_assets_stats() {
    let l = Lib::new().await;
    let drum = l.id("drum.wav");
    rusqlite::Connection::open(&l.f.cfg.catalog)
        .unwrap()
        .execute(
            "UPDATE asset SET bone_count = 24, color_space = 'linear' WHERE id = ?1",
            [drum],
        )
        .unwrap();
    let (s, detail) = l.get(&format!("/v1/assets/{drum}/detail")).await;
    assert_eq!(s, StatusCode::OK, "{detail}");
    assert_eq!(detail["stats"]["bones"], 24, "{detail}");
    assert_eq!(detail["stats"]["color_space"], "linear", "{detail}");
    let (_, page) = l.get("/v1/library/assets").await;
    let row = page["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == drum)
        .expect("in the page");
    assert_eq!(row["stats"]["bones"], 24, "{row}");
}

/// Find similar (`similar_assets`): the nearest first in the asset's own space, the asset itself
/// and removed assets never among them, bounded by `limit`; an asset with no embedding says so
/// (`embedded: false`) rather than answering "nothing close"; an unknown id is `404`. The vectors
/// are written straight into the catalog — no model is loaded.
#[tokio::test]
async fn similar_assets_ranks_the_neighbours_and_says_when_it_cannot() {
    let l = Lib::new().await;
    let [acorn, bark, cedar, elm, fern] =
        ["acorn.png", "bark.png", "cedar.png", "elm.png", "fern.png"].map(|n| l.id(n));
    {
        let mut cat = lodestash_core::catalog::Catalog::open(&l.f.cfg.catalog).unwrap();
        for (id, v) in [
            (acorn, [1.0, 0.0, 0.0]),
            (bark, [0.0, 1.0, 0.0]),
            (cedar, [0.9, 0.1, 0.0]),
            (elm, [0.7, 0.3, 0.0]),
            (fern, [0.95, 0.05, 0.0]),
        ] {
            cat.upsert_embedding(id, "m", "image", None, None, &v)
                .unwrap();
        }
    }
    let ids = |b: &Value| -> Vec<i64> {
        b["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_i64().unwrap())
            .collect()
    };

    let (s, b) = l.get(&format!("/v1/library/similar/{acorn}")).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["embedded"], true);
    assert_eq!(
        ids(&b),
        [fern, cedar, elm, bark],
        "nearest first, itself left out"
    );
    assert_eq!(
        b["assets"][0]["name"], "fern.png",
        "the grid's summary: {b}"
    );

    let (_, b) = l.get(&format!("/v1/library/similar/{acorn}?limit=2")).await;
    assert_eq!(ids(&b), [fern, cedar], "bounded by limit");

    let (s, _) = l
        .post("/v1/assets/trash", json!({ "asset_ids": [fern] }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, b) = l.get(&format!("/v1/library/similar/{acorn}?limit=2")).await;
    assert_eq!(ids(&b), [cedar, elm], "a removed asset spends no slot");

    let drum = l.id("drum.wav");
    let (s, b) = l.get(&format!("/v1/library/similar/{drum}")).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!((b["embedded"].clone(), ids(&b)), (json!(false), vec![]));

    let (s, b) = l.get("/v1/library/similar/999999").await;
    assert_eq!(
        (s, b["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_found"))
    );
}

/// An AI result's match over HTTP (ADR-0037): `mode=ai` with a model that encoded the text answers
/// `matches`, one per asset in its order — the best result's `1`, the rest its share of the best's
/// fused score. A Tags search answers none. The query encoder is a stand-in, and the vectors are
/// written straight into the catalog — no model is loaded.
#[tokio::test]
async fn an_ai_page_answers_each_results_match() {
    let l = Lib::new().await;
    let [acorn, cedar, elm] = ["acorn.png", "cedar.png", "elm.png"].map(|n| l.id(n));
    {
        let mut cat = lodestash_core::catalog::Catalog::open(&l.f.cfg.catalog).unwrap();
        for (id, v) in [(cedar, [1.0, 0.0]), (elm, [0.8, 0.6]), (acorn, [0.0, 1.0])] {
            cat.upsert_embedding(id, "m", "image", None, None, &v)
                .unwrap();
        }
    }
    l.f.engine
        .set_query_embedder(Some(Box::new(|_| vec![("m".to_string(), vec![1.0, 0.0])])));

    let (s, b) = l
        .get("/v1/library/assets?text=a%20tall%20tree&mode=ai&limit=2")
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let names: Vec<&str> = b["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["cedar.png", "elm.png"], "{b}");
    let matches: Vec<f64> = b["matches"]
        .as_array()
        .unwrap_or_else(|| panic!("an AI page carries its matches: {b}"))
        .iter()
        .map(|m| m.as_f64().unwrap())
        .collect();
    assert_eq!(matches[0], 1.0, "{b}");
    assert!((matches[1] - 61.0 / 62.0).abs() < 1e-6, "{b}");

    // The next page is measured against the same best.
    let cursor = b["next_cursor"].as_str().expect("a next page").to_string();
    let (_, b) = l
        .get(&format!(
            "/v1/library/assets?text=a%20tall%20tree&mode=ai&limit=2&cursor={cursor}"
        ))
        .await;
    assert_eq!(b["assets"][0]["name"], "acorn.png", "{b}");
    assert!(
        (b["matches"][0].as_f64().unwrap() - 61.0 / 63.0).abs() < 1e-6,
        "{b}"
    );

    let (_, b) = l.get("/v1/library/assets?text=cedar&mode=tags").await;
    assert!(b.get("matches").is_none(), "a Tags search has none: {b}");
}
