//! Collections, and what the Trash and Favorites screens read (v2 P7 API plan, slice 2), through
//! HTTP as the person on a temp catalog.

mod common;

use axum::http::{Method, StatusCode};
use common::{get_req, send, sign_in, ui, Fixture, ORIGIN};
use lodestash_core::catalog::CrawlRecord;
use serde_json::{json, Value};

const NAMES: [&str; 7] = [
    "a.png", "b.png", "c.png", "d.wav", "e.png", "f.png", "g.png",
];

struct Col {
    f: Fixture,
    cookie: String,
}

impl Col {
    async fn new() -> Col {
        let f = Fixture::new(|cat, dir| {
            let lib = dir.join("lib");
            std::fs::create_dir_all(&lib).unwrap();
            let records: Vec<CrawlRecord> = NAMES
                .iter()
                .map(|n| {
                    std::fs::write(lib.join(n), n.as_bytes()).unwrap();
                    CrawlRecord {
                        rel_path: (*n).into(),
                        name: (*n).into(),
                        media_type: if n.ends_with(".wav") {
                            "audio"
                        } else {
                            "image"
                        }
                        .into(),
                        size_bytes: 10,
                        mtime: 1,
                        workspace_rel: None,
                        content_hash: Some(format!("H-{n}")),
                    }
                })
                .collect();
            let src = cat
                .upsert_import_source("Forest", &lib.to_string_lossy(), "folder")
                .unwrap();
            cat.record_crawl(src, None, &records).unwrap();
        });
        let cookie = sign_in(&f).await;
        Col { f, cookie }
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

    /// The named collections (no tray), by name.
    async fn cards(&self) -> Vec<Value> {
        let (s, list) = self.get("/v1/collections").await;
        assert_eq!(s, StatusCode::OK, "{list}");
        list["collections"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["is_staging"] == false)
            .cloned()
            .collect()
    }

    async fn create(&self, name: &str) -> (StatusCode, Value) {
        self.post("/v1/collections", json!({ "name": name })).await
    }
}

fn code(body: &Value) -> Option<&str> {
    body["error"]["code"].as_str()
}

/// Create → listed empty → members counted and previewed (five at most, in the order added, a
/// removed asset not among them) → rename → delete: gone, and every asset still live.
#[tokio::test]
async fn a_collection_is_created_filled_renamed_and_deleted() {
    let c = Col::new().await;
    assert!(c.cards().await.is_empty());

    let (s, made) = c.create("  Picks ").await;
    assert_eq!(s, StatusCode::OK, "{made}");
    assert_eq!(made["name"], "Picks", "stored trimmed");
    assert!(made["op_id"].is_i64(), "undoable: {made}");
    let picks = made["id"].as_i64().unwrap();
    let cards = c.cards().await;
    assert_eq!(
        cards,
        [
            json!({ "id": picks, "name": "Picks", "is_staging": false, "asset_count": 0, "preview": [] })
        ]
    );

    let order = ["g.png", "d.wav", "a.png", "b.png", "c.png", "e.png"];
    for name in order {
        let (s, b) = c
            .post(
                &format!("/v1/collections/{picks}/add"),
                json!({ "asset_ids": [c.id(name)] }),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }
    let card = c.cards().await.remove(0);
    assert_eq!(card["asset_count"], 6);
    let preview: Vec<&str> = card["preview"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(preview, order[..5], "the first five, in the order added");
    assert_eq!(card["preview"][1]["media_type"], "audio");
    assert_eq!(
        card["preview"][1]["preview_url"],
        Value::Null,
        "a sound has no thumbnail"
    );
    assert_eq!(
        card["preview"][0]["preview_url"],
        format!("/v1/assets/{}/thumb", c.id("g.png"))
    );

    // A removed member is neither counted nor previewed; restoring brings it back.
    let g = c.id("g.png");
    c.post("/v1/assets/trash", json!({ "asset_ids": [g] }))
        .await;
    let card = c.cards().await.remove(0);
    assert_eq!(card["asset_count"], 5);
    assert_eq!(card["preview"][0]["name"], "d.wav");
    assert_eq!(card["preview"].as_array().unwrap().len(), 5);
    c.post("/v1/assets/restore", json!({ "asset_ids": [g] }))
        .await;
    assert_eq!(c.cards().await[0]["asset_count"], 6);

    let (s, w) = c
        .call(
            Method::PUT,
            &format!("/v1/collections/{picks}"),
            json!({ "name": "Keepers" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(c.cards().await[0]["name"], "Keepers");
    // The bearer plane reads the same list.
    let (_, agent) = send(
        c.f.app(),
        get_req("/v1/collections", Some(&c.f.token()), None),
    )
    .await;
    assert_eq!(agent["collections"][0]["name"], "Keepers");
    assert_eq!(agent["collections"][0]["asset_count"], 6);

    let (s, w) = c
        .call(
            Method::DELETE,
            &format!("/v1/collections/{picks}"),
            json!({}),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert!(c.cards().await.is_empty());
    let (_, counts) = c.get("/v1/library/counts").await;
    assert_eq!(counts["total"], 7, "the assets are untouched");
    let (s, e) = c
        .call(
            Method::DELETE,
            &format!("/v1/collections/{picks}"),
            json!({}),
        )
        .await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}

/// A blank, over-long or taken name is refused with its own status and writes nothing; undo of
/// a create removes exactly that collection.
#[tokio::test]
async fn names_are_checked_and_a_create_can_be_undone() {
    let c = Col::new().await;
    let (_, picks) = c.create("Picks").await;
    for (name, status, want) in [
        ("", StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
        ("   ", StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
        ("picks", StatusCode::CONFLICT, "conflict"),
        (" PICKS ", StatusCode::CONFLICT, "conflict"),
    ] {
        let (s, e) = c.create(name).await;
        assert_eq!((s, code(&e)), (status, Some(want)), "{name:?}");
    }
    let (s, e) = c.create(&"n".repeat(81)).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
    let (s, e) = c.post("/v1/collections", json!({})).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    assert_eq!(c.cards().await.len(), 1);

    let (_, other) = c.create("Other").await;
    let other_id = other["id"].as_i64().unwrap();
    let c_ref = &c;
    let rename = |id: i64, name: &'static str| async move {
        c_ref
            .call(
                Method::PUT,
                &format!("/v1/collections/{id}"),
                json!({ "name": name }),
            )
            .await
    };
    let (s, e) = rename(other_id, "Picks").await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, Some("conflict")));
    let (s, _) = rename(other_id, "OTHER").await;
    assert_eq!(
        s,
        StatusCode::OK,
        "its own name in another case is not taken"
    );
    let (s, e) = rename(999, "Nope").await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));

    let (s, w) = c.post("/v1/undo", json!({ "op_id": other["op_id"] })).await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let names: Vec<String> = c
        .cards()
        .await
        .iter()
        .map(|k| k["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Picks"], "only the undone create is gone");
    let _ = picks;
}

/// The staging tray is listed, flagged, and can be neither renamed nor deleted.
#[tokio::test]
async fn the_staging_tray_is_not_a_collection_to_rename_or_delete() {
    let c = Col::new().await;
    let (s, b) =
        c.f.post("/v1/stage", json!({ "asset_id": c.id("a.png") }))
            .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (_, list) = c.get("/v1/collections").await;
    let tray = list["collections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["is_staging"] == true)
        .expect("the tray is listed")
        .clone();
    assert_eq!(tray["asset_count"], 1);
    assert_eq!(tray["preview"][0]["name"], "a.png");
    let id = tray["id"].as_i64().unwrap();

    let (s, e) = c
        .call(
            Method::PUT,
            &format!("/v1/collections/{id}"),
            json!({ "name": "Mine" }),
        )
        .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
    let (s, e) = c
        .call(Method::DELETE, &format!("/v1/collections/{id}"), json!({}))
        .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
    let (_, tray) = c.get("/v1/stage/tray").await;
    assert_eq!(
        tray["assets"].as_array().unwrap().len(),
        1,
        "the pick is still staged"
    );
}

/// The Trash is `query_assets` with `trash`: each row carries what UI-SPEC §7 draws — type, name,
/// library, pack, stats — and whether Delete is offered, with the reason when it is not.
#[tokio::test]
async fn a_trash_row_says_whether_its_file_can_be_deleted_and_why_not() {
    let c = Col::new().await;
    rusqlite::Connection::open(&c.f.cfg.catalog)
        .unwrap()
        .execute_batch(
            "INSERT INTO package (id, uuid, source_id, package_path, name, publisher) VALUES (10, 'p', 1, 'G:/cache/Pack.unitypackage', 'Rock Pack', 'AcmeArt');
             INSERT INTO package_entry (id, package_id, guid, pathname, tar_offset, size_bytes)
                 VALUES (100, 10, 'feedfacefeedfacefeedfacefeedface', 'Assets/Rock.png', 4096, 5);
             INSERT INTO asset (id, uuid, source_id, media_type_id, package_id, name, created_at, updated_at)
                 VALUES (77, 'in-pack', 1, (SELECT id FROM media_type WHERE code = 'image'), 10, 'Rock', 0, 0);
             INSERT INTO asset_file (id, asset_id, rel_path, ext, size_bytes, mtime, package_entry_id, workspace_rel)
                 VALUES (77, 77, 'Rock.png', 'png', 5, 0, 100, NULL);
             UPDATE asset SET primary_file_id = 77 WHERE id = 77;",
        )
        .unwrap();
    c.f.engine.reload();
    let loose = c.id("a.png");
    let (s, w) = c
        .post("/v1/assets/trash", json!({ "asset_ids": [loose, 77] }))
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");

    let (s, page) = c.get("/v1/library/assets?trash=true&sort=name").await;
    assert_eq!(s, StatusCode::OK, "{page}");
    assert_eq!(page["total"], 2);
    let row = |name: &str| {
        page["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap_or_else(|| panic!("no {name} in {page}"))
            .clone()
    };
    let rock = row("Rock");
    assert_eq!(rock["trashed"], true);
    assert_eq!(rock["media_type"], "image");
    assert_eq!(
        (
            rock["package"]["name"].as_str(),
            rock["package"]["publisher"].as_str()
        ),
        (Some("Rock Pack"), Some("AcmeArt"))
    );
    assert_eq!(rock["size_bytes"], 5);
    assert!(
        rock["delete_blocked"]
            .as_str()
            .unwrap()
            .contains("inside a package"),
        "{rock}"
    );
    let a = row("a.png");
    assert!(
        a.get("delete_blocked").is_none(),
        "a loose file can be deleted: {a}"
    );
    assert_eq!(a["package"], Value::Null);
    // The library's name comes from the counts the sidebar already holds.
    let (_, counts) = c.get("/v1/library/counts").await;
    let lib = counts["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == a["source_id"])
        .unwrap();
    assert_eq!(lib["name"], "Forest");
    assert_eq!(counts["trashed"], 2);

    // What the row said is what Delete does.
    let (_, out) = c
        .post(
            "/v1/assets/delete-files",
            json!({ "asset_ids": [77], "confirmed_paths": [""] }),
        )
        .await;
    assert_eq!(out["outcomes"][0]["result"], "refused", "{out}");
    assert_eq!(out["outcomes"][0]["reason"], rock["delete_blocked"]);
}

/// Favorites needs no operation of its own: the query flag, the count and `set_favorite`.
#[tokio::test]
async fn favorites_is_a_query_and_a_count() {
    let c = Col::new().await;
    let (s, _) = c
        .post(
            "/v1/assets/favorite",
            json!({ "asset_ids": [c.id("b.png"), c.id("d.wav")], "on": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, page) = c.get("/v1/library/assets?favorites=true&sort=name").await;
    let names: Vec<&str> = page["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["b.png", "d.wav"]);
    assert_eq!(page["total"], 2);
    let (_, counts) = c.get("/v1/library/counts").await;
    assert_eq!(counts["favorites"], 2);
    // A removed favourite leaves the screen and the badge.
    c.post("/v1/assets/trash", json!({ "asset_ids": [c.id("b.png")] }))
        .await;
    let (_, page) = c.get("/v1/library/assets?favorites=true").await;
    assert_eq!(page["total"], 1);
    assert_eq!(c.get("/v1/library/counts").await.1["favorites"], 1);
}
