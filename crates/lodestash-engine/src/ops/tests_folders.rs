//! The Folders view's operations (`docs/superpowers/plans/2026-11-23-v2-folders-view.md`):
//! `library_folders`' levels and pages, `query_assets`' `folder` / `subtree`, and the place the
//! view preferences keep. Every engine lives in a temp dir with its own config.

use std::path::Path;
use std::time::Duration;

use lodestash_core::catalog::{Catalog, CrawlRecord};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;
/// A request this operation cannot make sense of (`ops::invalid`).
const BAD: &str = "invalid_argument";

fn rec(rel_path: &str, media: &str) -> CrawlRecord {
    CrawlRecord {
        workspace_rel: None,
        content_hash: None,
        rel_path: rel_path.into(),
        name: rel_path.rsplit('/').next().unwrap_or(rel_path).into(),
        media_type: media.into(),
        size_bytes: 1,
        mtime: 1,
    }
}

/// "Lib": `top.png`, `Props/{rock,tree}.fbx`, `Props/Small/pebble.fbx`, 30 images in `Walls/`;
/// "Other": `alone.png`.
fn engine(root: &Path) -> (Engine, i64, i64) {
    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let (lib, other);
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        lib = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        let mut records = vec![
            rec("top.png", "image"),
            rec("Props/rock.fbx", "model_3d"),
            rec("Props/tree.fbx", "model_3d"),
            rec("Props/Small/pebble.fbx", "model_3d"),
        ];
        records.extend((0..30).map(|i| rec(&format!("Walls/wall {i:02}.png"), "image")));
        c.record_crawl(lib, None, &records).unwrap();
        other = c
            .upsert_import_source("Other", "C:/other", "folder")
            .unwrap();
        c.record_crawl(other, None, &[rec("alone.png", "image")])
            .unwrap();
    }
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(5)),
        EngineStatus::Ready
    );
    (engine, lib, other)
}

fn level(engine: &Engine, library_id: Option<i64>, path: &str) -> LibraryFolders {
    engine
        .library_folders(
            &UI,
            LibraryFoldersArgs {
                library_id,
                path: Some(path.into()),
                ..Default::default()
            },
        )
        .expect("a level")
}

fn rows(l: &LibraryFolders) -> Vec<(i64, &str, &str, usize, usize, bool)> {
    l.folders
        .iter()
        .map(|f| {
            (
                f.library_id,
                f.path.as_str(),
                f.name.as_str(),
                f.direct,
                f.recursive,
                f.has_children,
            )
        })
        .collect()
}

fn names(page: &AssetPage) -> Vec<String> {
    let mut v: Vec<String> = page.assets.iter().map(|a| a.name.clone()).collect();
    v.sort();
    v
}

#[test]
fn the_tree_reads_libraries_then_their_folders_level_by_level() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, lib, other) = engine(dir.path());

    let top = level(&engine, None, "");
    assert_eq!(
        rows(&top),
        vec![
            (lib, "", "Lib", 1, 34, true),
            (other, "", "Other", 1, 1, false)
        ]
    );
    assert_eq!((top.direct, top.recursive, top.total), (0, 35, 2));

    let inside = level(&engine, Some(lib), "");
    assert_eq!(
        rows(&inside),
        vec![
            (lib, "Props", "Props", 2, 3, true),
            (lib, "Walls", "Walls", 30, 30, false)
        ]
    );
    assert_eq!((inside.direct, inside.recursive), (1, 34));

    let props = level(&engine, Some(lib), "/Props/");
    assert_eq!(
        props.path, "Props",
        "the path is answered as it was understood"
    );
    assert_eq!(
        rows(&props),
        vec![(lib, "Props/Small", "Small", 1, 1, false)]
    );

    // The Library's facets narrow the counts, as they narrow the grid.
    let models = engine
        .library_folders(
            &UI,
            LibraryFoldersArgs {
                library_id: Some(lib),
                media_types: Some(vec!["model_3d".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(rows(&models), vec![(lib, "Props", "Props", 2, 3, true)]);
    let searched = engine
        .library_folders(
            &UI,
            LibraryFoldersArgs {
                library_id: Some(lib),
                text: Some("pebble".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(rows(&searched), vec![(lib, "Props", "Props", 0, 1, true)]);
}

#[test]
fn a_level_is_answered_a_page_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, lib, _) = engine(dir.path());
    let page = |offset| {
        engine
            .library_folders(
                &UI,
                LibraryFoldersArgs {
                    library_id: Some(lib),
                    limit: Some(1),
                    offset,
                    ..Default::default()
                },
            )
            .unwrap()
    };
    let first = page(None);
    assert_eq!(
        (first.folders.len(), first.total, first.next_offset),
        (1, 2, Some(1))
    );
    assert_eq!(first.folders[0].name, "Props");
    let second = page(first.next_offset);
    assert_eq!(
        (second.folders[0].name.as_str(), second.next_offset),
        ("Walls", None)
    );
    let past = page(Some(9));
    assert!(past.folders.is_empty() && past.next_offset.is_none());
}

#[test]
fn a_level_refuses_what_it_cannot_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, lib, _) = engine(dir.path());
    let ask = |args: LibraryFoldersArgs| engine.library_folders(&UI, args).unwrap_err().code;
    assert_eq!(
        ask(LibraryFoldersArgs {
            library_id: Some(9_999),
            ..Default::default()
        }),
        codes::NOT_FOUND
    );
    assert_eq!(
        ask(LibraryFoldersArgs {
            path: Some("Props".into()),
            ..Default::default()
        }),
        BAD,
        "a path without its library"
    );
    for bad in ["a//b", "../x", "Props/./Small"] {
        assert_eq!(
            ask(LibraryFoldersArgs {
                library_id: Some(lib),
                path: Some(bad.into()),
                ..Default::default()
            }),
            BAD,
            "{bad}"
        );
    }
    assert_eq!(
        ask(LibraryFoldersArgs {
            limit: Some(1001),
            ..Default::default()
        }),
        BAD
    );
    assert_eq!(
        ask(LibraryFoldersArgs {
            media_types: Some(vec!["video".into()]),
            ..Default::default()
        }),
        BAD,
        "a facet is read as query_assets reads it"
    );
}

#[test]
fn a_folder_narrows_the_grid_to_what_is_in_it_or_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, lib, other) = engine(dir.path());
    let query = |folder: &str, subtree: Option<bool>| QueryAssetsArgs {
        library_ids: Some(vec![lib]),
        folder: Some(folder.into()),
        subtree,
        sort: Some("name".into()),
        ..Default::default()
    };
    let page = |args| engine.query_assets(&UI, args).expect("a page");
    assert_eq!(names(&page(query("", None))), vec!["top.png"]);
    assert_eq!(
        names(&page(query("Props", None))),
        vec!["rock.fbx", "tree.fbx"]
    );
    assert_eq!(
        names(&page(query("Props", Some(true)))),
        vec!["pebble.fbx", "rock.fbx", "tree.fbx"]
    );

    // Paged by cursor like any query, with the folder in what the cursor names.
    let mut walls = Vec::new();
    let mut cursor = None;
    loop {
        let p = page(QueryAssetsArgs {
            limit: Some(7),
            cursor,
            ..query("Walls", None)
        });
        assert_eq!(p.total, 30);
        walls.extend(p.assets.iter().map(|a| a.id));
        match p.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    walls.sort();
    walls.dedup();
    assert_eq!(walls.len(), 30, "every wall once");
    let props_cursor = page(QueryAssetsArgs {
        limit: Some(1),
        ..query("Props", None)
    })
    .next_cursor
    .unwrap();
    assert_eq!(
        engine
            .query_assets(
                &UI,
                QueryAssetsArgs {
                    cursor: Some(props_cursor),
                    ..query("Walls", None)
                }
            )
            .unwrap_err()
            .code,
        "invalid_cursor",
        "a cursor names its folder"
    );

    let refused = |args| engine.query_assets(&UI, args).unwrap_err().code;
    assert_eq!(
        refused(QueryAssetsArgs {
            library_ids: Some(vec![lib, other]),
            ..query("Props", None)
        }),
        BAD,
        "a folder is one library's"
    );
    assert_eq!(
        refused(QueryAssetsArgs {
            library_ids: None,
            ..query("Props", None)
        }),
        BAD
    );
    assert_eq!(
        refused(QueryAssetsArgs {
            subtree: Some(true),
            ..Default::default()
        }),
        BAD,
        "subtree names no folder"
    );
    // Without a folder the query is the one it always was.
    assert_eq!(
        page(QueryAssetsArgs {
            library_ids: Some(vec![lib]),
            ..Default::default()
        })
        .total,
        34
    );
}

#[test]
fn the_view_preferences_keep_the_folders_stop_and_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, lib, _) = engine(dir.path());
    let saved = engine
        .update_ui_prefs(
            &UI,
            UiPrefsPatch {
                layout: Some(UiLayout::Folders),
                folder: Some(UiFolder {
                    library_id: Some(lib),
                    path: "Props/Small/".into(),
                }),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(saved.layout, UiLayout::Folders);
    let read = engine.get_ui_prefs(&UI, NoInput {}).unwrap();
    assert_eq!(read.layout, UiLayout::Folders);
    assert_eq!(
        read.folder,
        UiFolder {
            library_id: Some(lib),
            path: "Props/Small".into()
        }
    );
    // Back to the list: the place stays for the next visit to Folders.
    let back = engine
        .update_ui_prefs(
            &UI,
            UiPrefsPatch {
                layout: Some(UiLayout::List),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(back.layout, UiLayout::List);
    assert_eq!(back.folder.path, "Props/Small");
    let top = engine
        .update_ui_prefs(
            &UI,
            UiPrefsPatch {
                folder: Some(UiFolder::default()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(top.folder, UiFolder::default());
}

#[test]
fn the_view_preferences_keep_the_search_mode_and_a_write_without_it_leaves_it() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _, _) = engine(dir.path());
    assert_eq!(
        engine.get_ui_prefs(&UI, NoInput {}).unwrap().search_mode,
        UiSearchMode::Tags,
        "never set: Tags"
    );
    let saved = engine
        .update_ui_prefs(
            &UI,
            UiPrefsPatch {
                search_mode: Some(UiSearchMode::Ai),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(saved.search_mode, UiSearchMode::Ai);
    let other = engine
        .update_ui_prefs(
            &UI,
            UiPrefsPatch {
                layout: Some(UiLayout::List),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        other.search_mode,
        UiSearchMode::Ai,
        "a write that does not name it keeps it"
    );
    assert_eq!(
        engine.get_ui_prefs(&UI, NoInput {}).unwrap().search_mode,
        UiSearchMode::Ai
    );
}

#[test]
fn a_folder_counts_the_folders_directly_under_it_that_hold_a_match() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, lib, other) = engine(dir.path());
    let counts = |l: &LibraryFolders| -> Vec<(String, usize)> {
        l.folders
            .iter()
            .map(|f| (f.name.clone(), f.folders))
            .collect()
    };
    // At the top a library's folders are its top-level ones: Lib has Props and Walls.
    assert_eq!(
        counts(&level(&engine, None, "")),
        vec![("Lib".to_string(), 2), ("Other".to_string(), 0)]
    );
    // Props holds Small (Props/Small/pebble.fbx); Walls holds none. Small, deeper, holds none.
    assert_eq!(
        counts(&level(&engine, Some(lib), "")),
        vec![("Props".to_string(), 1), ("Walls".to_string(), 0)]
    );
    assert_eq!(
        counts(&level(&engine, Some(lib), "Props")),
        vec![("Small".to_string(), 0)]
    );
    // Counted under the facets: with only images, Props holds no match, and nothing under it does.
    let images = engine
        .library_folders(
            &UI,
            LibraryFoldersArgs {
                library_id: None,
                media_types: Some(vec!["image".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        counts(&images),
        vec![("Lib".to_string(), 1), ("Other".to_string(), 0)],
        "Props has no image: only Walls is counted"
    );
    let _ = other;
}
