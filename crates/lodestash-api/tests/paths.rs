//! A file's path as the person is shown it (v2 P8 Task 9): one separator, the platform's. A
//! library folder joined to a `/`-separated relative path read `…\lib\sub/deep/pine.png` on
//! Windows — in Copy path, in the Delete confirmation, in the jobs tray.

mod common;

use axum::http::{Method, StatusCode};
use common::{rec, send, sign_in, ui, Fixture, ORIGIN};
use serde_json::{json, Value};

#[tokio::test]
async fn a_nested_files_path_uses_one_separator_and_delete_accepts_it() {
    let f = Fixture::new(|cat, dir| {
        let lib = dir.join("lib");
        std::fs::create_dir_all(lib.join("sub").join("deep")).unwrap();
        std::fs::write(lib.join("sub").join("deep").join("pine.png"), b"pine").unwrap();
        let src = cat
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        // Relative paths are stored `/`-separated on every platform.
        cat.record_crawl(src, None, &[rec("sub/deep/pine.png", "image")])
            .unwrap();
    });
    let cookie = sign_in(&f).await;
    let file = f
        .dir
        .path()
        .join("lib")
        .join("sub")
        .join("deep")
        .join("pine.png");
    let id = {
        let cat = lodestash_core::catalog::Catalog::open_reader(&f.cfg.catalog).unwrap();
        cat.recent_asset_ids(10).unwrap()[0]
    };

    let (s, detail): (StatusCode, Value) = send(
        f.app(),
        ui(
            Method::GET,
            &format!("/v1/assets/{id}/detail"),
            &cookie,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{detail}");
    let shown = detail["abs_path"].as_str().expect("a path").to_string();

    assert_eq!(
        shown,
        file.to_string_lossy(),
        "the path as the platform writes it"
    );
    let foreign = if std::path::MAIN_SEPARATOR == '\\' {
        '/'
    } else {
        '\\'
    };
    assert!(
        !shown.contains(foreign),
        "the path mixes separators: {shown}"
    );

    // The path the detail showed is the path Delete is confirmed with.
    let (s, out) = send(
        f.app(),
        ui(
            Method::POST,
            "/v1/assets/delete-files",
            &cookie,
            Some(ORIGIN),
            Some(json!({ "asset_ids": [id], "confirmed_paths": [shown] })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["outcomes"][0]["result"], "deleted", "{out}");
    assert!(!file.exists());
}
