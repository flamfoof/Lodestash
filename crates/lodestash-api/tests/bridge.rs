//! Approvals, the bridge, relink and retarget, import and export history (v2 P7 API plan, slice
//! 6c) through HTTP — as the person, and as an agent where the point is what an agent may not do.

mod common;

use std::path::{Path, PathBuf};

use axum::http::{Method, StatusCode};
use common::{send, sign_in, ui, write_unitypackage, Fixture, ORIGIN, PORT};
use lodestash_core::catalog::CrawlRecord;
use serde_json::{json, Value};

struct Br {
    f: Fixture,
    cookie: String,
    lib: PathBuf,
}

impl Br {
    /// A library `<dir>/lib` holding `oak.png` and `sub/pine.png`, on disk and in the catalog.
    async fn new() -> Br {
        let f = Fixture::new(|cat, dir| {
            let lib = dir.join("lib");
            std::fs::create_dir_all(lib.join("sub")).unwrap();
            std::fs::write(lib.join("oak.png"), b"oak").unwrap();
            std::fs::write(lib.join("sub").join("pine.png"), b"pine").unwrap();
            let src = cat
                .upsert_import_source("lib", &lib.to_string_lossy(), "folder")
                .unwrap();
            let rec = |rel: &str, name: &str| CrawlRecord {
                rel_path: rel.into(),
                name: name.into(),
                media_type: "image".into(),
                size_bytes: 3,
                mtime: 1,
                workspace_rel: None,
                content_hash: Some(format!("H-{name}")),
            };
            cat.record_crawl(
                src,
                None,
                &[rec("oak.png", "oak.png"), rec("sub/pine.png", "pine.png")],
            )
            .unwrap();
        });
        let cookie = sign_in(&f).await;
        let lib = f.dir.path().join("lib");
        Br { f, cookie, lib }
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

    fn out(&self, name: &str) -> PathBuf {
        self.f.dir.path().join(name)
    }
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn code(v: &Value) -> Option<&str> {
    v["error"]["code"].as_str()
}

fn query(path: &Path) -> String {
    text(path)
        .replace('\\', "%5C")
        .replace(':', "%3A")
        .replace(' ', "%20")
}

/// An agent's export parks on the person's approval and shows in the tray. The agent cannot
/// approve it; the person can, and it then runs. A denial is final, and a job that is not
/// waiting cannot be decided.
#[tokio::test]
async fn only_the_person_decides_a_parked_job() {
    let b = Br::new().await;
    let ask = |dest: &'static str| {
        let (f, oak, out) = (&b.f, b.id("oak.png"), b.out(dest));
        async move {
            let (s, job) = f
                .post(
                    "/v1/export",
                    json!({ "asset_ids": [oak], "dest_path": text(&out) }),
                )
                .await;
            assert_eq!(s, StatusCode::ACCEPTED, "{job}");
            assert_eq!(job["state"], "awaiting_approval");
            job["job_id"].as_str().unwrap().to_string()
        }
    };
    let wanted = ask("wanted").await;
    let unwanted = ask("unwanted").await;

    let (_, tray) = b.get("/v1/jobs").await;
    let waiting: Vec<&str> = tray["active"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|j| j["state"] == "awaiting_approval")
        .map(|j| j["origin"].as_str().unwrap())
        .collect();
    assert_eq!(waiting, ["agent", "agent"], "{tray}");

    // The bearer holder asks to approve its own request.
    let (s, e) =
        b.f.post(&format!("/v1/jobs/{wanted}/approve"), json!({}))
            .await;
    assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, Some("denied")));
    assert!(
        !b.out("wanted").join("oak.png").exists(),
        "nothing was copied"
    );
    assert_eq!(
        b.f.engine.jobs().get(&wanted).unwrap().state().as_str(),
        "awaiting_approval"
    );

    let (s, job) = b
        .post(&format!("/v1/jobs/{wanted}/approve"), json!({}))
        .await;
    assert_eq!(s, StatusCode::OK, "{job}");
    let done = b.f.settle(&wanted).await;
    assert_eq!(done["state"], "done", "{done}");
    assert!(b.out("wanted").join("oak.png").exists());

    let (s, job) = b
        .post(&format!("/v1/jobs/{unwanted}/deny"), json!({}))
        .await;
    assert_eq!(
        (s, job["state"].as_str()),
        (StatusCode::OK, Some("cancelled"))
    );
    assert!(
        !b.out("unwanted").exists(),
        "a denied export copies nothing"
    );
    for verb in ["approve", "deny"] {
        let (s, e) = b
            .post(&format!("/v1/jobs/{unwanted}/{verb}"), json!({}))
            .await;
        assert_eq!(
            (s, code(&e)),
            (StatusCode::CONFLICT, Some("conflict")),
            "{verb}: final"
        );
    }
    let (s, e) = b.post("/v1/jobs/export_nope/approve", json!({})).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::NOT_FOUND, Some("job_not_found"))
    );
}

/// The bridge says what an agent can reach: the port this server answers on, how many tools are
/// switched on, whether bytes are released — never the token.
#[tokio::test]
async fn the_bridge_reports_what_agents_can_reach() {
    let b = Br::new().await;
    let (s, bridge) = b.get("/v1/bridge").await;
    assert_eq!(s, StatusCode::OK, "{bridge}");
    assert_eq!(
        (
            bridge["live"].as_bool(),
            bridge["port"].as_u64(),
            bridge["token_set"].as_bool()
        ),
        (Some(true), Some(u64::from(PORT)), Some(true))
    );
    let total = bridge["tools_total"].as_u64().unwrap();
    assert_eq!(total, 31);
    assert_eq!(bridge["tools_enabled"], total);
    assert_eq!(bridge["bytes_released"], false);
    assert!(
        !bridge.to_string().contains(&b.f.token()),
        "the token is never in an answer"
    );

    b.f.disable(&["export_asset", "add_tag"]);
    b.f.release_bytes(true);
    b.f.set_producer("codex@test");
    let (_, bridge) = b.get("/v1/bridge").await;
    assert_eq!(bridge["tools_enabled"], total - 2);
    assert_eq!(bridge["bytes_released"], true);
    assert_eq!(bridge["agent_producer"], "codex@test");
}

/// A library that moved is previewed against its new folder — how many files are there — and
/// then relinked: the same assets, at the new place.
#[tokio::test]
async fn a_moved_library_is_previewed_then_relinked() {
    let b = Br::new().await;
    let (_, sources) = b.get("/v1/sources").await;
    let id = sources["sources"][0]["id"].as_i64().unwrap();
    let (oak, pine) = (b.id("oak.png"), b.id("pine.png"));

    // The new place has one of the two files.
    let moved = b.out("moved");
    std::fs::create_dir_all(&moved).unwrap();
    std::fs::write(moved.join("oak.png"), b"oak").unwrap();
    let preview = format!("/v1/sources/{id}/relink-preview?path={}", query(&moved));
    let (s, count) = b.get(&preview).await;
    assert_eq!(s, StatusCode::OK, "{count}");
    assert_eq!(count, json!({ "matched": 1, "total": 2 }));
    std::fs::create_dir_all(moved.join("sub")).unwrap();
    std::fs::write(moved.join("sub").join("pine.png"), b"pine").unwrap();
    assert_eq!(b.get(&preview).await.1, json!({ "matched": 2, "total": 2 }));
    assert_eq!(
        b.get("/v1/sources").await.1["sources"][0]["root_path"],
        text(&b.lib),
        "a preview moves nothing"
    );

    let (s, w) = b
        .post(
            &format!("/v1/sources/{id}/relink"),
            json!({ "path": text(&moved) }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    // Not undoable, by design (DATA-MODEL §6.1 "A relink is not undoable"): nothing logged.
    assert_eq!(w["op_id"], Value::Null, "{w}");
    let src = b.get("/v1/sources").await.1["sources"][0].clone();
    assert_eq!(src["root_path"], text(&moved));
    assert_eq!(
        (src["asset_count"].as_u64(), src["state"].as_str()),
        (Some(2), Some("available"))
    );
    assert_eq!(
        (b.id("oak.png"), b.id("pine.png")),
        (oak, pine),
        "the same assets"
    );
    let (_, detail) = b.get(&format!("/v1/assets/{pine}/detail")).await;
    // Compared as a path: the catalog keeps `sub/pine.png` with its own separator.
    assert_eq!(
        Path::new(detail["abs_path"].as_str().unwrap())
            .components()
            .collect::<Vec<_>>(),
        moved
            .join("sub")
            .join("pine.png")
            .components()
            .collect::<Vec<_>>()
    );

    for (uri, body) in [
        (
            format!("/v1/sources/{id}/relink"),
            json!({ "path": text(&moved.join("oak.png")) }),
        ),
        (
            format!("/v1/sources/{id}/relink"),
            json!({ "path": "relative" }),
        ),
    ] {
        let (s, e) = b.post(&uri, body).await;
        assert_eq!(
            (s, code(&e)),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
        );
    }
    let (s, e) = b
        .post("/v1/sources/999/relink", json!({ "path": text(&moved) }))
        .await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}

/// A pack whose archive moved is previewed against a candidate by GUID, then retargeted: only
/// its path changes.
#[tokio::test]
async fn a_moved_archive_is_previewed_then_retargeted() {
    let b = Br::new().await;
    let folder = b.out("packs");
    let entries: &[(&str, &str, &[u8])] = &[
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
    ];
    let original = folder.join("Stones.unitypackage");
    write_unitypackage(&original, entries);
    let (s, started) = b
        .post("/v1/packages/discover", json!({ "path": text(&folder) }))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{started}");
    b.f.settle(started["job_id"].as_str().unwrap()).await;
    let (s, w) = b
        .post(
            "/v1/packages/import",
            json!({ "path": text(&folder), "packs": [{ "abs_path": text(&original) }] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let id = b.get("/v1/packages/overview").await.1["packages"][0]["id"]
        .as_i64()
        .unwrap();

    // One candidate has half the pack, another all of it.
    let half = b.out("elsewhere").join("Half.unitypackage");
    write_unitypackage(&half, &entries[..1]);
    let whole = b.out("elsewhere").join("Stones.unitypackage");
    write_unitypackage(&whole, entries);
    let preview = |p: &Path| format!("/v1/packages/{id}/retarget-preview?path={}", query(p));
    assert_eq!(
        b.get(&preview(&half)).await.1,
        json!({ "matched": 1, "total": 2 })
    );
    assert_eq!(
        b.get(&preview(&whole)).await.1,
        json!({ "matched": 2, "total": 2 })
    );
    let (s, e) = b.get(&preview(&b.lib.join("oak.png"))).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")),
        "not a package"
    );

    let (s, w) = b
        .post(
            &format!("/v1/packages/{id}/retarget"),
            json!({ "path": text(&whole) }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let row = b.get("/v1/packages/overview").await.1["packages"][0].clone();
    assert_eq!(row["package_path"], text(&whole));
    assert_eq!(
        (row["count"].as_u64(), row["archive_present"].as_bool()),
        (Some(2), Some(true))
    );

    let (s, e) = b
        .post(
            &format!("/v1/packages/{id}/retarget"),
            json!({ "path": text(&b.out("elsewhere").join("Gone.unitypackage")) }),
        )
        .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
    let (s, e) = b
        .post("/v1/packages/999/retarget", json!({ "path": text(&whole) }))
        .await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}

/// An export the person makes is in the history with what it wrote; undoing it removes those
/// files and the run — and leaves the originals where they are.
#[tokio::test]
async fn an_export_run_is_listed_and_undone() {
    let b = Br::new().await;
    assert_eq!(
        b.get("/v1/history/exports").await.1,
        json!({ "batches": [] })
    );
    let dest = b.out("exported");
    let (s, job) = b
        .post(
            "/v1/export",
            json!({ "asset_ids": [b.id("oak.png"), b.id("pine.png")], "dest_path": text(&dest) }),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{job}");
    let done = b.f.settle(job["job_id"].as_str().unwrap()).await;
    assert_eq!(
        done["state"], "done",
        "the person's own export is not gated: {done}"
    );

    let (s, runs) = b.get("/v1/history/exports?limit=10").await;
    assert_eq!(s, StatusCode::OK, "{runs}");
    let run = &runs["batches"][0];
    assert_eq!(
        (run["dest_path"].as_str(), run["files"].as_i64()),
        (Some(text(&dest).as_str()), Some(2))
    );
    let batch = run["batch_id"].as_str().unwrap();

    let (s, undone) = b
        .post("/v1/history/exports/undo", json!({ "batch_id": batch }))
        .await;
    assert_eq!(s, StatusCode::OK, "{undone}");
    assert_eq!(
        (undone["changed"].as_u64(), undone["failed"].as_u64()),
        (Some(2), Some(0))
    );
    assert!(!dest.join("oak.png").exists());
    assert!(b.lib.join("oak.png").exists(), "the original is untouched");
    assert_eq!(
        b.get("/v1/history/exports").await.1,
        json!({ "batches": [] })
    );
    let (s, e) = b
        .post("/v1/history/exports/undo", json!({ "batch_id": batch }))
        .await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}

/// An import the plugin acked is in the history; undoing it removes the copied file from the
/// project and the record, and the asset is no longer "imported".
#[tokio::test]
async fn an_import_run_is_listed_and_undone() {
    let b = Br::new().await;
    let project = b.out("Game");
    std::fs::create_dir_all(project.join("Assets").join("Wood")).unwrap();
    let (_, reg) =
        b.f.post(
            "/v1/projects/register",
            json!({ "project_path": text(&project) }),
        )
        .await;
    let project_id = reg["project_id"].as_i64().unwrap();
    // The plugin polls before the import — its heartbeat — so the import is queued for it
    // (Level 2, ADR-0036) rather than copied by the app.
    let (s, _) =
        b.f.get(&format!("/v1/import-queue?project_id={project_id}"))
            .await;
    assert_eq!(s, StatusCode::OK);
    let oak = b.id("oak.png");
    assert_eq!(
        b.get("/v1/history/imports").await.1,
        json!({ "batches": [] })
    );

    let (s, job) = b.post("/v1/import", json!({ "asset_ids": [oak] })).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{job}");
    // The plugin's half: poll, copy, ack.
    let (s, queue) =
        b.f.get(&format!("/v1/import-queue?project_id={project_id}"))
            .await;
    assert_eq!(s, StatusCode::OK, "{queue}");
    let request = queue[0]["request_id"]
        .as_str()
        .expect("a queued request")
        .to_string();
    let copied = project.join("Assets").join("Wood").join("oak.png");
    std::fs::write(&copied, b"oak").unwrap();
    let (s, ack) =
        b.f.post(
            &format!("/v1/import-queue/{request}/ack"),
            json!({ "imported": [{ "asset_id": oak, "dest_path": "Assets/Wood/oak.png" }] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{ack}");

    let (_, runs) = b.get("/v1/history/imports").await;
    let run = &runs["batches"][0];
    assert_eq!(
        (
            run["project_id"].as_i64(),
            run["dest"].as_str(),
            run["file_count"].as_i64()
        ),
        (Some(project_id), Some("Assets/Wood"), Some(1)),
        "{runs}"
    );
    assert_eq!(run["project_name"], "Game");
    let (_, detail) = b.get(&format!("/v1/assets/{oak}/detail")).await;
    assert_eq!(detail["imported_in"][0]["dest_path"], "Assets/Wood/oak.png");
    // The project's row counts it.
    let imported = |list: Value| list["projects"][0]["imported"].as_u64();
    assert_eq!(imported(b.f.get("/v1/projects").await.1), Some(1));

    let (s, undone) = b
        .post(
            "/v1/history/imports/undo",
            json!({ "batch_id": run["batch_id"] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{undone}");
    assert_eq!(undone["changed"], 1);
    assert!(!copied.exists(), "the copy left the project");
    assert_eq!(imported(b.f.get("/v1/projects").await.1), Some(0));
    assert!(
        b.lib.join("oak.png").exists(),
        "the library's file is untouched"
    );
    assert_eq!(
        b.get("/v1/history/imports").await.1,
        json!({ "batches": [] })
    );
    let (_, detail) = b.get(&format!("/v1/assets/{oak}/detail")).await;
    assert_eq!(detail["imported_in"], json!([]));
}

/// One asset whose file went missing, pointed at its file where it is now (UI-SPEC §11.1
/// "Missing files"): the verdict first and nothing written, then the relink keeps the asset. A
/// different file, a file outside the library, a folder without the file, an asset that is not
/// missing — each refused with its reason, at the preview and at the write — and the files on
/// disk are never touched.
#[tokio::test]
async fn a_missing_file_is_judged_then_relinked_to_the_same_bytes_only() {
    let f = Fixture::new(|cat, dir| {
        let lib = dir.join("lib");
        std::fs::create_dir_all(lib.join("moved")).unwrap();
        std::fs::write(lib.join("oak.png"), b"oak").unwrap();
        let rec = |rel: &str, bytes: &[u8]| CrawlRecord {
            rel_path: rel.into(),
            name: rel.rsplit('/').next().unwrap().into(),
            media_type: "image".into(),
            size_bytes: bytes.len() as i64,
            mtime: 1,
            workspace_rel: None,
            content_hash: Some(blake3::hash(bytes).to_hex().to_string()),
        };
        let src = cat
            .upsert_import_source("lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        cat.record_crawl(
            src,
            None,
            &[rec("stone.png", b"stone"), rec("oak.png", b"oak")],
        )
        .unwrap();
        // The scan after `stone.png` left: it is flagged missing, its row kept.
        let present = ["oak.png".to_string()].into_iter().collect();
        cat.reconcile_missing(src, &present).unwrap();
        // Where it went (not scanned since), a different file, and one outside the library.
        std::fs::write(lib.join("moved").join("stone.png"), b"stone").unwrap();
        std::fs::write(lib.join("edited.png"), b"stone, edited").unwrap();
        std::fs::write(dir.join("stone.png"), b"stone").unwrap();
    });
    let cookie = sign_in(&f).await;
    let get = |uri: String| send(f.app(), ui(Method::GET, &uri, &cookie, None, None));
    let post = |uri: String, path: &Path| {
        send(
            f.app(),
            ui(
                Method::POST,
                &uri,
                &cookie,
                Some(ORIGIN),
                Some(json!({ "path": text(path) })),
            ),
        )
    };
    let lib = f.dir.path().join("lib");
    let (_, sources) = get("/v1/sources".into()).await;
    let src = sources["sources"][0]["id"].as_i64().unwrap();
    assert_eq!(sources["sources"][0]["missing"], 1);
    let (s, missing) = get(format!("/v1/sources/{src}/missing")).await;
    assert_eq!(s, StatusCode::OK, "{missing}");
    assert_eq!(missing["total"], 1);
    let stone = &missing["files"][0];
    assert_eq!(
        (stone["rel_path"].as_str(), stone["name"].as_str()),
        (Some("stone.png"), Some("stone.png"))
    );
    let id = stone["asset_id"].as_i64().unwrap();
    let oak = {
        let cat = lodestash_core::catalog::Catalog::open_reader(&f.cfg.catalog).unwrap();
        let ids = cat.recent_asset_ids(10).unwrap();
        cat.asset_summaries_with_trash(&ids)
            .unwrap()
            .into_iter()
            .find(|r| r.name == "oak.png")
            .unwrap()
            .id
    };
    let judge = |asset: i64, path: &Path| {
        get(format!(
            "/v1/assets/{asset}/relink-preview?path={}",
            query(path)
        ))
    };
    let bytes_before: Vec<(PathBuf, Vec<u8>)> = [
        lib.join("oak.png"),
        lib.join("moved").join("stone.png"),
        lib.join("edited.png"),
        f.dir.path().join("stone.png"),
    ]
    .into_iter()
    .map(|p| (p.clone(), std::fs::read(&p).unwrap()))
    .collect();

    for (path, verdict) in [
        (lib.join("edited.png"), "different"),
        (f.dir.path().join("stone.png"), "outside"),
        (lib.clone(), "not_found"),
        (lib.join("nothing.png"), "not_found"),
    ] {
        let (s, v) = judge(id, &path).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(
            (v["verdict"].as_str(), v["ok"].as_bool()),
            (Some(verdict), Some(false)),
            "{path:?}: {v}"
        );
        assert!(!v["message"].as_str().unwrap().is_empty());
        // And the write refuses with the same reason.
        let (s, e) = post(format!("/v1/assets/{id}/relink"), &path).await;
        assert_eq!(
            (s, code(&e)),
            (StatusCode::CONFLICT, Some("conflict")),
            "{e}"
        );
        assert_eq!(e["error"]["message"], v["message"]);
    }
    let (_, v) = judge(oak, &lib.join("oak.png")).await;
    assert_eq!(v["verdict"], "not_missing", "{v}");

    // The folder it moved to: the file of its name in it, the same bytes.
    let (s, v) = judge(id, &lib.join("moved")).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["verdict"].as_str(), v["ok"].as_bool()),
        (Some("same"), Some(true)),
        "{v}"
    );
    assert_eq!(v["rel_path"], "moved/stone.png");
    assert_eq!(
        get(format!("/v1/sources/{src}/missing")).await.1["total"],
        1,
        "a verdict writes nothing"
    );
    let (s, w) = post(format!("/v1/assets/{id}/relink"), &lib.join("moved")).await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["changed"], 1);
    // Not undoable, by design (DATA-MODEL §6.1 "A relink is not undoable"): nothing logged.
    assert_eq!(w["op_id"], Value::Null, "{w}");
    assert_eq!(
        get(format!("/v1/sources/{src}/missing")).await.1["total"],
        0
    );
    let (_, detail) = get(format!("/v1/assets/{id}/detail")).await;
    assert_eq!(detail["id"], id, "the same asset");
    assert_eq!(detail["name"], "stone.png");
    assert_eq!(
        Path::new(detail["abs_path"].as_str().unwrap())
            .components()
            .collect::<Vec<_>>(),
        lib.join("moved")
            .join("stone.png")
            .components()
            .collect::<Vec<_>>()
    );
    for (p, bytes) in bytes_before {
        assert_eq!(std::fs::read(&p).unwrap(), bytes, "{p:?} was touched");
    }
    assert!(!lib.join("stone.png").exists(), "nothing was written back");

    // Unknown asset; a relative path.
    let (s, e) = judge(999, &lib).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
    let (s, e) = get(format!("/v1/assets/{id}/relink-preview?path=relative")).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
}

/// A sub-folder moved by hand inside its library (UI-SPEC §11.1 "Missing files", a folder
/// relink): the verdict counts every missing file under it — the same bytes at the same place
/// under the new folder, at any depth, and why the rest would stay — and writes nothing; Relink
/// points the matching ones at it in one step, each the same asset, the rest left missing; the
/// files on disk are never touched. A folder outside the library, a folder with nothing missing
/// and a path that climbs out are refused.
#[tokio::test]
async fn a_moved_folder_is_judged_then_its_files_relinked_in_one_step() {
    let f = Fixture::new(|cat, dir| {
        let lib = dir.join("lib");
        std::fs::create_dir_all(lib.join("Frames_v2").join("deep")).unwrap();
        std::fs::write(lib.join("oak.png"), b"oak").unwrap();
        let rec = |rel: &str, bytes: &[u8]| CrawlRecord {
            rel_path: rel.into(),
            name: rel.rsplit('/').next().unwrap().into(),
            media_type: "image".into(),
            size_bytes: bytes.len() as i64,
            mtime: 1,
            workspace_rel: None,
            content_hash: Some(blake3::hash(bytes).to_hex().to_string()),
        };
        let src = cat
            .upsert_import_source("lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        cat.record_crawl(
            src,
            None,
            &[
                rec("Frames/gold.png", b"gold"),
                rec("Frames/silver.png", b"silver"),
                rec("Frames/deep/bronze.png", b"bronze"),
                rec("Frames/edited.png", b"edited"),
                rec("Frames/lost.png", b"lost"),
                rec("oak.png", b"oak"),
            ],
        )
        .unwrap();
        let present = ["oak.png".to_string()].into_iter().collect();
        cat.reconcile_missing(src, &present).unwrap();
        // `Frames` was renamed `Frames_v2` with nothing scanned since; one file was edited on the
        // way and one did not come along.
        let v2 = lib.join("Frames_v2");
        std::fs::write(v2.join("gold.png"), b"gold").unwrap();
        std::fs::write(v2.join("silver.png"), b"silver").unwrap();
        std::fs::write(v2.join("deep").join("bronze.png"), b"bronze").unwrap();
        std::fs::write(v2.join("edited.png"), b"edited, saved again").unwrap();
        std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
    });
    let cookie = sign_in(&f).await;
    let get = |uri: String| send(f.app(), ui(Method::GET, &uri, &cookie, None, None));
    let lib = f.dir.path().join("lib");
    let v2 = lib.join("Frames_v2");
    let (_, sources) = get("/v1/sources".into()).await;
    let src = sources["sources"][0]["id"].as_i64().unwrap();
    assert_eq!(sources["sources"][0]["missing"], 5);
    let judge = |from: &str, path: &Path| {
        get(format!(
            "/v1/sources/{src}/relink-folder-preview?from={from}&path={}",
            query(path)
        ))
    };
    let relink = |from: &str, path: &Path| {
        send(
            f.app(),
            ui(
                Method::POST,
                &format!("/v1/sources/{src}/relink-folder"),
                &cookie,
                Some(ORIGIN),
                Some(json!({ "from": from, "path": text(path) })),
            ),
        )
    };
    let on_disk = || -> Vec<(PathBuf, Vec<u8>)> {
        ["gold.png", "silver.png", "deep/bronze.png", "edited.png"]
            .iter()
            .map(|r| v2.join(r))
            .chain([lib.join("oak.png")])
            .map(|p| (p.clone(), std::fs::read(&p).unwrap()))
            .collect()
    };
    let before = on_disk();

    let (s, v) = judge("Frames", &v2).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (
            v["verdict"].as_str(),
            v["ok"].as_bool(),
            v["total"].as_u64(),
            v["matched"].as_u64(),
            v["absorbs"].as_u64()
        ),
        (Some("matched"), Some(true), Some(5), Some(3), Some(0)),
        "{v}"
    );
    assert_eq!(v["rel_path"], "Frames_v2");
    assert_eq!(
        v["left"],
        json!([{ "why": "different", "count": 1 }, { "why": "not_found", "count": 1 }]),
        "{v}"
    );
    let message = v["message"].as_str().unwrap();
    assert!(
        message.starts_with("3 of 5 missing files under Frames are in Frames_v2"),
        "{message}"
    );
    assert!(
        message.contains("2 would stay missing: 1 a different file, 1 not in that folder."),
        "{message}"
    );
    assert_eq!(
        get(format!("/v1/sources/{src}/missing")).await.1["total"],
        5,
        "a verdict writes nothing"
    );

    // Refused: a folder outside the library, a folder with nothing missing, a path that climbs.
    let elsewhere = f.dir.path().join("elsewhere");
    let (_, v) = judge("Frames", &elsewhere).await;
    assert_eq!(
        (v["verdict"].as_str(), v["ok"].as_bool()),
        (Some("outside"), Some(false)),
        "{v}"
    );
    let (s, e) = relink("Frames", &elsewhere).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    assert_eq!(e["error"]["message"], v["message"]);
    let (_, v) = judge("Nowhere", &v2).await;
    assert_eq!(v["verdict"], "nothing_missing", "{v}");
    let (s, e) = judge("../lib", &v2).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")),
        "{e}"
    );
    let (s, e) = judge("Frames", &lib.join("no_such_folder")).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")),
        "{e}"
    );
    let (s, e) = get(format!(
        "/v1/sources/999/relink-folder-preview?from=Frames&path={}",
        query(&v2)
    ))
    .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::NOT_FOUND, Some("not_found")),
        "{e}"
    );

    // Relink: the three, in one step; the edited and the lost one stay missing.
    let moving: Vec<i64> = get(format!("/v1/sources/{src}/missing")).await.1["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| ["gold.png", "silver.png", "bronze.png"].contains(&m["name"].as_str().unwrap()))
        .map(|m| m["asset_id"].as_i64().unwrap())
        .collect();
    assert_eq!(moving.len(), 3);
    let (s, w) = relink("Frames", &v2).await;
    assert_eq!(s, StatusCode::OK, "{w}");
    assert_eq!(w["changed"], 3);
    assert_eq!(w["op_id"], Value::Null, "not undoable, as every relink");
    let (_, left) = get(format!("/v1/sources/{src}/missing")).await;
    let left: Vec<&str> = left["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["rel_path"].as_str().unwrap())
        .collect();
    assert_eq!(left, ["Frames/edited.png", "Frames/lost.png"]);
    for id in moving {
        let (_, detail) = get(format!("/v1/assets/{id}/detail")).await;
        assert_eq!(detail["id"], id, "the same asset");
        let at = PathBuf::from(detail["abs_path"].as_str().unwrap());
        assert!(at.is_file(), "{at:?}");
        assert!(
            std::fs::canonicalize(&at)
                .unwrap()
                .starts_with(std::fs::canonicalize(&v2).unwrap()),
            "{at:?} is under Frames_v2"
        );
    }
    assert_eq!(on_disk(), before, "no file was touched");
    assert!(!lib.join("Frames").exists(), "nothing was written back");

    // Nothing left that matches: refused with the verdict's reason, nothing written.
    let (_, v) = judge("Frames", &v2).await;
    assert_eq!(
        (v["verdict"].as_str(), v["matched"].as_u64()),
        (Some("none"), Some(0)),
        "{v}"
    );
    let (s, e) = relink("Frames", &v2).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    assert_eq!(e["error"]["message"], v["message"]);
}
