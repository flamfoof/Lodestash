//! Sources, the Unity cache and packages (v2 P7 API plan, slice 5) through HTTP as the person.
//! Every folder is a temp dir of this test; the engine is laid out under one, so it looks for a
//! Unity cache nowhere unless the test names a folder — the owner's real cache is never read.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode};
use common::{send, sign_in, ui, write_unitypackage, Fixture, ORIGIN};
use serde_json::{json, Value};

struct Src {
    f: Fixture,
    cookie: String,
}

impl Src {
    async fn new() -> Src {
        let f = Fixture::empty();
        let cookie = sign_in(&f).await;
        Src { f, cookie }
    }

    fn dir(&self, name: &str) -> PathBuf {
        let d = self.f.dir.path().join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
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

    /// Start a job with a POST and wait for it to end.
    async fn job(&self, uri: &str, body: Value) -> Value {
        let (s, started) = self.post(uri, body).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{started}");
        self.f.settle(started["job_id"].as_str().unwrap()).await
    }

    async fn names(&self) -> Vec<String> {
        let (s, page) = self.get("/v1/library/assets?sort=name").await;
        assert_eq!(s, StatusCode::OK, "{page}");
        page["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap().to_string())
            .collect()
    }

    async fn sources(&self) -> Vec<Value> {
        let (s, list) = self.get("/v1/sources").await;
        assert_eq!(s, StatusCode::OK, "{list}");
        list["sources"].as_array().unwrap().clone()
    }
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn code(v: &Value) -> Option<&str> {
    v["error"]["code"].as_str()
}

/// Adding a folder is a job: the request answers at once, the crawl and its write are one
/// record in the tray, and the library is there with its assets when it ends.
#[tokio::test]
async fn adding_a_folder_indexes_it_under_one_job() {
    let s = Src::new().await;
    let forest = s.dir("forest");
    std::fs::write(forest.join("ash.png"), b"ash").unwrap();
    std::fs::create_dir_all(forest.join("deep")).unwrap();
    std::fs::write(forest.join("deep").join("birch.png"), b"birch").unwrap();
    assert!(s.sources().await.is_empty());

    let done = s.job("/v1/sources", json!({ "path": text(&forest) })).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["kind"], "scan");
    assert_eq!(done["result"]["changed"], 2);
    let kinds: Vec<String> =
        s.f.engine
            .jobs()
            .list()
            .iter()
            .map(|j| j.kind.clone())
            .collect();
    assert_eq!(kinds, ["scan"], "one record for the crawl and its write");

    let sources = s.sources().await;
    assert_eq!(sources.len(), 1, "{sources:?}");
    let src = &sources[0];
    assert_eq!(src["name"], "forest");
    assert_eq!(src["root_path"], text(&forest));
    assert_eq!(
        (src["asset_count"].as_u64(), src["state"].as_str()),
        (Some(2), Some("available"))
    );
    assert_eq!(s.names().await.len(), 2);

    // Scanning again changes nothing it should not: the same two assets, no second library.
    let id = src["id"].as_i64().unwrap();
    let again = s.job(&format!("/v1/sources/{id}/rescan"), json!({})).await;
    assert_eq!(again["state"], "done", "{again}");
    assert_eq!(s.sources().await.len(), 1);
    assert_eq!(s.names().await.len(), 2);

    for (path, why) in [
        (text(&forest.join("ash.png")), "a file"),
        ("relative/folder".to_string(), "not absolute"),
        (text(&s.f.dir.path().join("nowhere")), "missing"),
        (String::new(), "empty"),
    ] {
        let (st, e) = s.post("/v1/sources", json!({ "path": path })).await;
        assert_eq!(
            (st, code(&e)),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")),
            "{why}"
        );
    }
    let (st, e) = s.post("/v1/sources/999/rescan", json!({})).await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));

    // A folder with nothing to index: the job says so, and no library appears.
    let empty = s.dir("empty");
    let failed = s.job("/v1/sources", json!({ "path": text(&empty) })).await;
    assert_eq!(failed["state"], "error", "{failed}");
    assert!(failed["error"]
        .as_str()
        .unwrap()
        .contains("nothing indexable"));
    assert_eq!(s.sources().await.len(), 1);
}

/// A library's exclusions are listed, added and removed — and a rescan honours them: a file
/// that arrives in an excluded folder is not indexed.
#[tokio::test]
async fn a_rescan_honours_the_librarys_exclusions() {
    let s = Src::new().await;
    let lib = s.dir("lib");
    std::fs::write(lib.join("keep.png"), b"k").unwrap();
    s.job("/v1/sources", json!({ "path": text(&lib) })).await;
    let id = s.sources().await[0]["id"].as_i64().unwrap();
    let excludes = format!("/v1/sources/{id}/excludes");

    assert_eq!(s.get(&excludes).await.1, json!({ "excludes": [] }));
    let (st, w) = s
        .post(&excludes, json!({ "kind": "folder", "value": "drafts" }))
        .await;
    assert_eq!(st, StatusCode::OK, "{w}");
    assert_eq!(
        s.get(&excludes).await.1,
        json!({ "excludes": [{ "kind": "folder", "value": "drafts" }] })
    );

    std::fs::create_dir_all(lib.join("drafts")).unwrap();
    std::fs::write(lib.join("drafts").join("wip.png"), b"w").unwrap();
    std::fs::write(lib.join("new.png"), b"n").unwrap();
    let done = s.job(&format!("/v1/sources/{id}/rescan"), json!({})).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(s.names().await, ["keep", "new"], "wip.png is excluded");

    let (st, _) = s
        .call(
            Method::DELETE,
            &format!("{excludes}?kind=folder&value=drafts"),
            json!({}),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(s.get(&excludes).await.1, json!({ "excludes": [] }));
    s.job(&format!("/v1/sources/{id}/rescan"), json!({})).await;
    assert_eq!(s.names().await, ["keep", "new", "wip"]);

    let (st, e) = s
        .post(&excludes, json!({ "kind": "pattern", "value": "*.png" }))
        .await;
    assert_eq!(
        (st, code(&e)),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    let (st, e) = s
        .post(&excludes, json!({ "kind": "asset", "value": " " }))
        .await;
    assert_eq!(
        (st, code(&e)),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    let (st, e) = s.get("/v1/sources/999/excludes").await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}

/// Watching is paused and resumed per library; health is re-derived from disk on request, and
/// a library whose folder went away keeps its assets.
#[tokio::test]
async fn watch_is_per_library_and_health_is_read_from_disk() {
    let s = Src::new().await;
    let lib = s.dir("lib");
    std::fs::write(lib.join("oak.png"), b"o").unwrap();
    s.job("/v1/sources", json!({ "path": text(&lib) })).await;
    let id = s.sources().await[0]["id"].as_i64().unwrap();
    assert_eq!(s.sources().await[0]["watch_enabled"], true);

    let (st, w) = s
        .call(
            Method::PUT,
            &format!("/v1/sources/{id}/watch"),
            json!({ "watch": false }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{w}");
    let src = s.sources().await.remove(0);
    assert_eq!(
        (src["watch_enabled"].as_bool(), src["state"].as_str()),
        (Some(false), Some("paused"))
    );
    s.call(
        Method::PUT,
        &format!("/v1/sources/{id}/watch"),
        json!({ "watch": true }),
    )
    .await;
    let (st, e) = s
        .call(
            Method::PUT,
            "/v1/sources/999/watch",
            json!({ "watch": true }),
        )
        .await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));

    std::fs::remove_dir_all(&lib).unwrap();
    let (st, w) = s.post("/v1/sources/refresh", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{w}");
    let src = s.sources().await.remove(0);
    assert_eq!(src["state"], "unavailable", "{src}");
    assert_eq!(src["asset_count"], 1, "the catalog keeps what it knows");
    assert_eq!(s.names().await, ["oak"]);
}

/// A test engine looks for a Unity cache nowhere. Told where one is, it lists it as a
/// candidate with its pack count, syncs it as a job, and no longer offers it once it is a
/// library.
#[tokio::test]
async fn the_unity_cache_is_found_only_where_the_engine_was_told_to_look() {
    let s = Src::new().await;
    assert_eq!(
        s.get("/v1/unity-cache/candidates").await.1,
        json!({ "candidates": [] }),
        "this engine is not the owner's profile: it reads no real cache"
    );
    let (st, e) = s.post("/v1/unity-cache/sync", json!({})).await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));

    let cache = s.dir("Asset Store-5.x");
    write_unitypackage(
        &cache
            .join("AcmeArt")
            .join("3D ModelsProps")
            .join("Rocks.unitypackage"),
        &[(
            "11111111111111111111111111111111",
            "Assets/Rocks/Rock.png",
            b"rock",
        )],
    );
    s.f.engine
        .set_unity_cache_roots(vec![cache.clone(), s.f.dir.path().join("absent")]);
    assert_eq!(
        s.get("/v1/unity-cache/candidates").await.1,
        json!({ "candidates": [{ "path": text(&cache), "packs": 1 }] })
    );

    let done = s.job("/v1/unity-cache/sync", json!({})).await;
    assert_eq!(done["state"], "done", "{done}");
    let (_, packs) = s.get("/v1/packages/overview").await;
    assert_eq!(packs["packages"][0]["name"], "Rocks", "{packs}");
    assert_eq!(packs["packages"][0]["archive_present"], true);
    assert_eq!(
        s.get("/v1/unity-cache/candidates").await.1,
        json!({ "candidates": [] }),
        "it is a library now"
    );
}

/// The import dialog: a folder is searched for packs as a job, what it found is read back
/// typed, and the ticked packs become pinned libraries — by archive path, with the locators
/// the engine kept. A pack the search did not find, or a folder never searched, is refused.
#[tokio::test]
async fn packs_are_discovered_then_imported_by_path() {
    let s = Src::new().await;
    let folder = s.dir("downloads");
    let stones = folder.join("Quarry").join("Stones.unitypackage");
    write_unitypackage(
        &stones,
        &[
            (
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "Assets/Stones/Slate.png",
                b"slate",
            ),
            (
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "Assets/Stones/Flint.png",
                b"flint",
            ),
            (
                "cccccccccccccccccccccccccccccccc",
                "Assets/Stones/Readme.txt",
                b"hi",
            ),
        ],
    );
    write_unitypackage(
        &folder.join("Hum.unitypackage"),
        &[(
            "dddddddddddddddddddddddddddddddd",
            "Assets/Hum/Hum.wav",
            b"hum",
        )],
    );
    let path = text(&folder);
    let discovered = format!(
        "/v1/packages/discovered?path={}",
        path.replace('\\', "%5C")
            .replace(':', "%3A")
            .replace(' ', "%20")
    );

    let (st, e) = s.get(&discovered).await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
    let (st, e) = s
        .post(
            "/v1/packages/import",
            json!({ "path": path, "packs": [{ "abs_path": text(&stones) }] }),
        )
        .await;
    assert_eq!(
        (st, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "not searched yet"
    );

    let done = s
        .job("/v1/packages/discover", json!({ "path": path }))
        .await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["kind"], "discover");
    let (st, found) = s.get(&discovered).await;
    assert_eq!(st, StatusCode::OK, "{found}");
    let packs = found["packages"].as_array().unwrap();
    assert_eq!(packs.len(), 2, "{found}");
    let stone = packs.iter().find(|p| p["name"] == "Stones").unwrap();
    assert_eq!(
        (
            stone["group"].as_str(),
            stone["publisher"].as_str(),
            stone["assets"].as_u64()
        ),
        (Some("Quarry"), Some("Quarry"), Some(2)),
        "the readme is not an asset: {stone}"
    );
    assert_eq!(stone["abs_path"], text(&stones));
    assert_eq!(stone["duplicate_of"], Value::Null);
    assert!(
        stone.get("entries").is_none(),
        "locators stay in the engine"
    );
    assert!(
        s.get("/v1/packages/overview").await.1["packages"]
            .as_array()
            .unwrap()
            .is_empty(),
        "discovery wrote nothing"
    );

    let (st, e) = s
        .post(
            "/v1/packages/import",
            json!({ "path": path, "packs": [{ "abs_path": text(&folder.join("Other.unitypackage")) }] }),
        )
        .await;
    assert_eq!(
        (st, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "not a pack it found"
    );

    let (st, w) = s
        .post(
            "/v1/packages/import",
            json!({ "path": path, "packs": [{ "abs_path": text(&stones), "category": "Props" }] }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{w}");
    let (_, overview) = s.get("/v1/packages/overview").await;
    let rows = overview["packages"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "only the ticked pack: {overview}");
    let row = &rows[0];
    assert_eq!(
        (
            row["name"].as_str(),
            row["publisher"].as_str(),
            row["category"].as_str()
        ),
        (Some("Stones"), Some("Quarry"), Some("Props"))
    );
    assert_eq!(
        (row["count"].as_u64(), row["pinned"].as_bool()),
        (Some(2), Some(true))
    );
    assert_eq!(row["package_path"], text(&stones));
    assert!(stones.exists(), "the archive is where it was");
    let id = row["id"].as_i64().unwrap();

    let (st, tree) = s.get(&format!("/v1/packages/{id}/tree")).await;
    assert_eq!(st, StatusCode::OK, "{tree}");
    assert!(
        tree["folders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["recursive"] == 2),
        "{tree}"
    );
    let (_, page) = s.get(&format!("/v1/library/assets?package_id={id}")).await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["assets"][0]["in_pack"], true);

    // Pin and keep-cached are the pack's own switches.
    for (uri, body, field, want) in [
        ("pinned", json!({ "pinned": false }), "pinned", false),
        ("keep-cached", json!({ "keep": true }), "keep_cached", true),
    ] {
        let (st, w) = s
            .call(Method::PUT, &format!("/v1/packages/{id}/{uri}"), body)
            .await;
        assert_eq!(st, StatusCode::OK, "{w}");
        let (_, o) = s.get("/v1/packages/overview").await;
        assert_eq!(o["packages"][0][field], want, "{field}");
    }
    let (st, e) = s
        .call(
            Method::PUT,
            "/v1/packages/999/pinned",
            json!({ "pinned": true }),
        )
        .await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
    let (st, e) = s.get("/v1/packages/999/tree").await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));

    // The import used up that search; a new look sees the pack already in the catalog.
    let (st, _) = s.get(&discovered).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    s.job("/v1/packages/discover", json!({ "path": path }))
        .await;
    let (_, found) = s.get(&discovered).await;
    let stone = found["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Stones")
        .unwrap()
        .clone();
    assert_eq!(stone["duplicate_of"], "Stones");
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
    fn pick_file(&self, title: &str, extensions: &[String]) -> Result<Option<PathBuf>, String> {
        self.0
            .lock()
            .unwrap()
            .push(format!("{title} {extensions:?}"));
        Ok((!extensions.is_empty()).then(|| PathBuf::from("C:/Packs/Rocks.unitypackage")))
    }
    fn open_url(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// The file dialog is the shell's, with a filter; a cancel is `null`; an extension that is not
/// one is refused before the shell hears of it.
#[tokio::test]
async fn the_file_dialog_goes_through_the_shell_with_its_filter() {
    let s = Src::new().await;
    let (st, e) = s.post("/v1/system/pick-file", json!({})).await;
    assert_eq!(
        (st, code(&e)),
        (StatusCode::SERVICE_UNAVAILABLE, Some("unavailable"))
    );

    let fake = Arc::new(FakeDesktop(Mutex::default()));
    s.f.engine.set_desktop(fake.clone());
    let (st, picked) = s
        .post(
            "/v1/system/pick-file",
            json!({ "title": "Find this pack", "extensions": [".unitypackage"] }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{picked}");
    assert_eq!(picked["path"], "C:/Packs/Rocks.unitypackage");
    let (st, cancelled) = s.post("/v1/system/pick-file", json!({})).await;
    assert_eq!((st, &cancelled["path"]), (StatusCode::OK, &Value::Null));
    let (st, e) = s
        .post(
            "/v1/system/pick-file",
            json!({ "extensions": ["*.exe;calc"] }),
        )
        .await;
    assert_eq!(
        (st, code(&e)),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
    assert_eq!(
        *fake.0.lock().unwrap(),
        ["Find this pack [\"unitypackage\"]", "Choose a file []"]
    );
}

/// What a pack says about itself — its version, its licence — is on its row, and **↻ Sync**
/// re-reads its archive: new entries become assets, entries that left are counted and left
/// alone, and the archive itself is only read. §15's details list its tags and heaviest.
#[tokio::test]
async fn a_pack_states_its_version_and_sync_rereads_its_archive() {
    let s = Src::new().await;
    let folder = s.dir("packs");
    let rocks = folder.join("Rocks.unitypackage");
    let manifest =
        |v: &str| format!(r#"{{"name":"com.quarry.rocks","version":"{v}","license":"MIT"}}"#);
    let v1 = manifest("1.0.0");
    write_unitypackage(
        &rocks,
        &[
            (
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "Assets/Rocks/Slate.png",
                b"slate-slate",
            ),
            (
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "Assets/Rocks/Flint.png",
                b"flint",
            ),
            (
                "ffffffffffffffffffffffffffffffff",
                "Assets/Rocks/package.json",
                v1.as_bytes(),
            ),
        ],
    );
    let path = text(&folder);
    s.job("/v1/packages/discover", json!({ "path": path }))
        .await;
    let (st, w) = s
        .post(
            "/v1/packages/import",
            json!({ "path": path, "packs": [{ "abs_path": text(&rocks) }] }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{w}");
    let row = s.get("/v1/packages/overview").await.1["packages"][0].clone();
    assert_eq!(
        (row["version"].as_str(), row["license"].as_str()),
        (Some("1.0.0"), Some("MIT")),
        "{row}"
    );
    let id = row["id"].as_i64().unwrap();
    assert_eq!(row["count"], 2);

    // The publisher ships 1.1: Flint is gone, Basalt is new.
    let v2 = manifest("1.1.0");
    write_unitypackage(
        &rocks,
        &[
            (
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "Assets/Rocks/Slate.png",
                b"slate-slate",
            ),
            (
                "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
                "Assets/Rocks/Basalt.png",
                b"basalt",
            ),
            (
                "ffffffffffffffffffffffffffffffff",
                "Assets/Rocks/package.json",
                v2.as_bytes(),
            ),
        ],
    );
    let before = std::fs::read(&rocks).unwrap();
    let done = s.job(&format!("/v1/packages/{id}/sync"), json!({})).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["kind"], "sync");
    assert_eq!(
        done["result"],
        json!({ "entries": 3, "added": 1, "gone": 1 }),
        "{done}"
    );
    assert_eq!(
        std::fs::read(&rocks).unwrap(),
        before,
        "the archive was only read"
    );
    let row = s.get("/v1/packages/overview").await.1["packages"][0].clone();
    assert_eq!(row["version"], "1.1.0");
    assert_eq!(
        row["count"], 3,
        "Flint stays: nothing is removed for an entry that left"
    );
    assert_eq!(s.names().await, ["Basalt", "Flint", "Slate"]);

    // Again: nothing new, and the same entry still gone.
    let again = s.job(&format!("/v1/packages/{id}/sync"), json!({})).await;
    assert_eq!(
        again["result"],
        json!({ "entries": 3, "added": 0, "gone": 1 })
    );

    // §15's details: tags by use, the heaviest first.
    let (_, page) = s
        .get(&format!("/v1/library/assets?package_id={id}&sort=name"))
        .await;
    let ids: Vec<i64> = page["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_i64().unwrap())
        .collect();
    for (value, on) in [("rock", &ids[..]), ("dark", &ids[2..])] {
        let (st, w) = s
            .post(
                "/v1/tags/assign",
                json!({ "asset_ids": on, "value": value }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{w}");
    }
    let (st, d) = s.get(&format!("/v1/packages/{id}/details")).await;
    assert_eq!(st, StatusCode::OK, "{d}");
    assert_eq!(d["package_id"], id);
    let heaviest: Vec<&str> = d["heaviest"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(heaviest, ["Slate", "Basalt", "Flint"], "{d}");
    assert_eq!(
        d["tags"],
        json!([{ "tag": "rock", "count": 3 }, { "tag": "dark", "count": 1 }])
    );
    assert_eq!(
        (
            d["imported_to_active"].as_u64(),
            d["active_project"].as_str()
        ),
        (Some(0), None)
    );

    // An archive that is gone cannot be re-read: Retarget first.
    std::fs::remove_file(&rocks).unwrap();
    let (st, e) = s.post(&format!("/v1/packages/{id}/sync"), json!({})).await;
    assert_eq!(
        (st, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    let (st, e) = s.post("/v1/packages/999/sync", json!({})).await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
    let (st, e) = s.get("/v1/packages/999/details").await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}

/// A source's row says how many exclusions it has — the chip's "1 excluded".
#[tokio::test]
async fn a_source_row_counts_its_exclusions() {
    let s = Src::new().await;
    let lib = s.dir("lib");
    std::fs::write(lib.join("keep.png"), b"k").unwrap();
    s.job("/v1/sources", json!({ "path": text(&lib) })).await;
    let id = s.sources().await[0]["id"].as_i64().unwrap();
    assert_eq!(s.sources().await[0]["excludes"], 0);
    let excludes = format!("/v1/sources/{id}/excludes");
    for (kind, value) in [("folder", "drafts"), ("asset", "keep.png")] {
        let (st, w) = s
            .post(&excludes, json!({ "kind": kind, "value": value }))
            .await;
        assert_eq!(st, StatusCode::OK, "{w}");
    }
    assert_eq!(s.sources().await[0]["excludes"], 2);
}

/// UI-SPEC §0.2's surgical extraction: a pack's entries are listed by folder, and chosen ones are
/// pulled into the workspace — only those, the archive only read, and the pack not recorded as
/// unpacked, since a selection is not the whole of it.
#[tokio::test]
async fn chosen_entries_of_a_pack_are_listed_and_extracted() {
    let s = Src::new().await;
    let folder = s.dir("packs");
    let rocks = folder.join("Rocks.unitypackage");
    write_unitypackage(
        &rocks,
        &[
            (
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "Assets/Rocks/Slate.png",
                b"slate",
            ),
            (
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "Assets/Rocks/Deep/Flint.png",
                b"flint",
            ),
            (
                "cccccccccccccccccccccccccccccccc",
                "Assets/Rocks/Readme.txt",
                b"hi",
            ),
        ],
    );
    let path = text(&folder);
    s.job("/v1/packages/discover", json!({ "path": path }))
        .await;
    s.post(
        "/v1/packages/import",
        json!({ "path": path, "packs": [{ "abs_path": text(&rocks) }] }),
    )
    .await;
    let id = s.get("/v1/packages/overview").await.1["packages"][0]["id"]
        .as_i64()
        .unwrap();

    let (st, all) = s.get(&format!("/v1/packages/{id}/entries")).await;
    assert_eq!(st, StatusCode::OK, "{all}");
    assert_eq!(all["total"], 3);
    let rows = all["entries"].as_array().unwrap();
    let names: Vec<&str> = rows
        .iter()
        .map(|e| e["pathname"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "Assets/Rocks/Deep/Flint.png",
            "Assets/Rocks/Readme.txt",
            "Assets/Rocks/Slate.png"
        ]
    );
    assert!(rows[1]["asset_id"].is_null(), "a readme is not an asset");
    assert!(rows.iter().all(|e| e["extracted"] == false));
    let (_, deep) = s
        .get(&format!(
            "/v1/packages/{id}/entries?folder=Assets/Rocks/Deep&limit=10"
        ))
        .await;
    assert_eq!(deep["total"], 1, "{deep}");
    assert_eq!(
        deep["entries"][0]["guid"],
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    );

    let before = std::fs::read(&rocks).unwrap();
    let done = s
        .job(
            &format!("/v1/packages/{id}/extract"),
            json!({ "guids": ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"] }),
        )
        .await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["summary"], "Extract 1 entry from Rocks");
    assert_eq!(
        std::fs::read(&rocks).unwrap(),
        before,
        "the archive was only read"
    );
    let (_, after) = s.get(&format!("/v1/packages/{id}/entries")).await;
    let extracted: Vec<bool> = after["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["extracted"].as_bool().unwrap())
        .collect();
    assert_eq!(extracted, [false, false, true], "only Slate: {after}");
    let row = s.get("/v1/packages/overview").await.1["packages"][0].clone();
    assert_eq!(row["extracted"], false, "a selection is not the whole pack");

    for (body, want) in [
        (json!({ "guids": [] }), "invalid_argument"),
        (
            json!({ "guids": ["dddddddddddddddddddddddddddddddd"] }),
            "not_found",
        ),
    ] {
        let (st, e) = s.post(&format!("/v1/packages/{id}/extract"), body).await;
        assert_eq!(code(&e), Some(want), "{st} {e}");
    }
    let (st, e) = s.get("/v1/packages/999/entries").await;
    assert_eq!((st, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}
