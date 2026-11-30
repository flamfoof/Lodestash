//! The Folders view's reads (UI-SPEC §2, DESIGN-GUIDELINES §7 "Browse views"): a folder scope on
//! a Library query, one level of a library's folders counted, and the libraries at the top.
//! Asked of paths built to trip a prefix test that is not exact — a sibling whose name extends
//! another's (`Props` / `Props2`), non-ASCII segments (SQLite's `substr` counts characters, not
//! bytes), a file at the library's top — and of pack assets, which browse under their pack's name.

use super::*;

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

/// Library "Lib": loose files in nested folders, and a pack "Pack" with two in-pack assets under
/// `Assets/…`. Library "Other": one file at its top.
fn library() -> (Catalog, i64, i64) {
    let mut cat = Catalog::open_in_memory().expect("open");
    cat.seed_media_types().expect("seed");
    let lib = cat
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("source");
    cat.record_crawl(
        lib,
        None,
        &[
            rec("top.png", "image"),
            rec("Props/rock.fbx", "model_3d"),
            rec("Props/tree.fbx", "model_3d"),
            rec("Props/Small/pebble.fbx", "model_3d"),
            rec("Props2/crate.png", "image"),
            rec("Ünï/cödé/ä.png", "image"),
            rec("Ünï/b.png", "image"),
            rec("audio/a.wav", "audio"),
        ],
    )
    .expect("crawl");
    let pack = cat
        .upsert_package(lib, "C:/lib/Pack.unitypackage", "Pack", None, None)
        .expect("package");
    cat.record_package_entries(
        pack,
        &[
            PackageEntryRecord {
                guid: "g1".into(),
                pathname: Some("Assets/Models/crate.fbx".into()),
                tar_offset: Some(512),
                size_bytes: Some(64),
                color_space: None,
                measure: Default::default(),
            },
            PackageEntryRecord {
                guid: "g2".into(),
                pathname: Some("Assets/sky.png".into()),
                tar_offset: Some(1024),
                size_bytes: Some(64),
                color_space: None,
                measure: Default::default(),
            },
        ],
    )
    .expect("entries");
    let classes = HashMap::from([
        (
            "g1".to_string(),
            InPackClass {
                name: "crate".into(),
                media_type: "model_3d".into(),
            },
        ),
        (
            "g2".to_string(),
            InPackClass {
                name: "sky".into(),
                media_type: "image".into(),
            },
        ),
    ]);
    cat.mint_in_pack_assets(pack, &classes).expect("mint");
    let other = cat
        .upsert_import_source("Other", "C:/other", "folder")
        .expect("other");
    cat.record_crawl(other, None, &[rec("alone.png", "image")])
        .expect("crawl other");
    (cat, lib, other)
}

fn in_lib(lib: i64) -> ListingFilter {
    ListingFilter {
        source_ids: vec![lib],
        ..Default::default()
    }
}

/// `(direct, recursive, [(name, direct, recursive, has_children)])`.
type Level = (usize, usize, Vec<(String, usize, usize, bool)>);

fn level(cat: &Catalog, f: &ListingFilter, parent: &str) -> Level {
    let l = cat.library_folder_level(f, parent).expect("level");
    (
        l.direct,
        l.recursive,
        l.folders
            .into_iter()
            .map(|c| (c.name, c.direct, c.recursive, c.has_children))
            .collect(),
    )
}

fn names(cat: &Catalog, f: &ListingFilter) -> Vec<String> {
    let mut v: Vec<String> = cat
        .listing_keys(f)
        .expect("keys")
        .into_iter()
        .map(|k| k.rel_path)
        .collect();
    v.sort();
    v
}

fn s(v: &str) -> String {
    v.to_string()
}

#[test]
fn a_level_counts_each_folder_directly_and_recursively_and_a_pack_browses_under_its_name() {
    let (cat, lib, _) = library();
    let f = in_lib(lib);
    assert_eq!(
        level(&cat, &f, ""),
        (
            1,
            10,
            vec![
                (s("audio"), 1, 1, false),
                (s("Pack"), 0, 2, true),
                (s("Props"), 2, 3, true),
                (s("Props2"), 1, 1, false),
                (s("Ünï"), 1, 2, true),
            ]
        ),
        "the top: one file in no folder, five folders in name order, the pack among them"
    );
    assert_eq!(
        level(&cat, &f, "Props"),
        (2, 3, vec![(s("Small"), 1, 1, false)]),
        "Props2 is not inside Props"
    );
    assert_eq!(
        level(&cat, &f, "Pack/Assets"),
        (1, 2, vec![(s("Models"), 1, 1, false)])
    );
    assert_eq!(
        level(&cat, &f, "Ünï"),
        (1, 2, vec![(s("cödé"), 1, 1, false)]),
        "a non-ASCII prefix is cut where its characters end"
    );
    assert_eq!(level(&cat, &f, "Nowhere"), (0, 0, vec![]));
}

#[test]
fn a_folder_scope_keeps_its_own_rows_or_its_whole_subtree() {
    let (cat, lib, other) = library();
    let at = |path: &str, subtree: bool| ListingFilter {
        folder: Some(FolderScope {
            path: path.into(),
            subtree,
        }),
        ..in_lib(lib)
    };
    assert_eq!(names(&cat, &at("", false)), vec![s("top.png")]);
    assert_eq!(
        names(&cat, &at("Props", false)),
        vec![s("Props/rock.fbx"), s("Props/tree.fbx")]
    );
    assert_eq!(
        names(&cat, &at("Props", true)),
        vec![
            s("Props/Small/pebble.fbx"),
            s("Props/rock.fbx"),
            s("Props/tree.fbx")
        ]
    );
    assert_eq!(
        names(&cat, &at("Pack/Assets", false)),
        vec![s("Assets/sky.png")],
        "a pack's folder holds its in-pack assets, by their path in the pack"
    );
    assert_eq!(
        names(&cat, &at("Ünï/cödé", false)),
        vec![s("Ünï/cödé/ä.png")]
    );
    assert_eq!(cat.listing_count(&at("", true), None).unwrap(), 10);
    // The same scope through the SQL page and its count.
    let page = cat
        .listing_page(&at("Props", true), ListingSort::Constant(0), None, 10)
        .expect("page");
    assert_eq!(page.len(), 3);
    assert_eq!(cat.listing_count(&at("Props", false), Some(1)).unwrap(), 2);
    // Another library's top is its own.
    let theirs = ListingFilter {
        folder: Some(FolderScope::default()),
        ..in_lib(other)
    };
    assert_eq!(names(&cat, &theirs), vec![s("alone.png")]);
}

#[test]
fn the_counts_follow_the_query_and_leave_the_trash_out() {
    let (cat, lib, _) = library();
    let models = ListingFilter {
        media_types: vec!["model_3d".into()],
        ..in_lib(lib)
    };
    assert_eq!(
        level(&cat, &models, ""),
        (
            0,
            4,
            vec![(s("Pack"), 0, 1, true), (s("Props"), 2, 3, true)]
        ),
        "a folder with nothing the query keeps is not listed"
    );
    let rock: i64 = cat
        .conn
        .query_row(
            "SELECT a.id FROM asset a JOIN asset_file af ON af.id = a.primary_file_id
              WHERE af.rel_path = 'Props/rock.fbx'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    cat.set_trashed(&[rock], true).unwrap();
    assert_eq!(
        level(&cat, &in_lib(lib), "Props"),
        (1, 2, vec![(s("Small"), 1, 1, false)])
    );
}

#[test]
fn the_top_lists_each_library_with_what_it_holds() {
    let (cat, lib, other) = library();
    let roots: Vec<(i64, usize, usize, bool)> = cat
        .library_folder_roots(&ListingFilter::default())
        .unwrap()
        .into_iter()
        .map(|r| (r.source_id, r.direct, r.recursive, r.has_children))
        .collect();
    assert_eq!(roots, vec![(lib, 1, 10, true), (other, 1, 1, false)]);
    let sounds = ListingFilter {
        media_types: vec!["audio".into()],
        // Ignored: the top is every library.
        source_ids: vec![other],
        ..Default::default()
    };
    let roots: Vec<(i64, usize)> = cat
        .library_folder_roots(&sounds)
        .unwrap()
        .into_iter()
        .map(|r| (r.source_id, r.recursive))
        .collect();
    assert_eq!(
        roots,
        vec![(lib, 1)],
        "a library the query keeps nothing of is absent"
    );
}

/// What a level costs at 100k assets — measured, not held to a number (it is `#[ignore]`d: the
/// machine is whoever's). Run with
/// `cargo test -p lodestash-core --release --lib -- --ignored a_level_at_100k --nocapture`.
#[test]
#[ignore]
fn a_level_at_100k_assets_costs_its_subtree() {
    let mut cat = Catalog::open_in_memory().expect("open");
    cat.seed_media_types().expect("seed");
    let lib = cat
        .upsert_import_source("Big", "C:/big", "folder")
        .expect("source");
    // 10 top folders × 10 × 10, 100 files each: 100,000 assets.
    let records: Vec<CrawlRecord> = (0..100_000)
        .map(|i| {
            rec(
                &format!(
                    "t{}/m{}/l{}/f{i:06}.png",
                    i % 10,
                    (i / 10) % 10,
                    (i / 100) % 10
                ),
                "image",
            )
        })
        .collect();
    cat.record_crawl(lib, None, &records).expect("crawl");
    let f = in_lib(lib);
    let time = |what: &str, run: &dyn Fn() -> usize| {
        let at = std::time::Instant::now();
        let n = run();
        println!(
            "{what}: {:.1} ms ({n})",
            at.elapsed().as_secs_f64() * 1000.0
        );
    };
    time("roots", &|| cat.library_folder_roots(&f).unwrap().len());
    time("top level (100k under it)", &|| {
        cat.library_folder_level(&f, "").unwrap().folders.len()
    });
    time("t3 (10k under it)", &|| {
        cat.library_folder_level(&f, "t3").unwrap().folders.len()
    });
    time("t3/m4/l5 (100 under it)", &|| {
        cat.library_folder_level(&f, "t3/m4/l5").unwrap().direct
    });
    let leaf = ListingFilter {
        folder: Some(FolderScope {
            path: "t3/m4/l5".into(),
            subtree: false,
        }),
        ..in_lib(lib)
    };
    time("a leaf's first page of 100", &|| {
        cat.listing_page(&leaf, ListingSort::Constant(0), None, 100)
            .unwrap()
            .len()
    });
    time("a leaf's count", &|| {
        cat.listing_count(&leaf, Some(10_000)).unwrap()
    });
}

#[test]
fn a_folder_counts_each_folder_directly_under_it_once() {
    let (cat, lib, other) = library();
    let folders = |parent: &str| -> Vec<(String, usize)> {
        cat.library_folder_level(&in_lib(lib), parent)
            .unwrap()
            .folders
            .into_iter()
            .map(|c| (c.name, c.folders))
            .collect()
    };
    // Props holds Small (once, whatever it holds); Props2 and audio hold none; a pack holds its
    // `Assets`; a non-ASCII folder's own folder is cut at the right character.
    assert_eq!(
        folders(""),
        vec![
            (s("audio"), 0),
            (s("Pack"), 1),
            (s("Props"), 1),
            (s("Props2"), 0),
            (s("Ünï"), 1),
        ]
    );
    assert_eq!(folders("Pack"), vec![(s("Assets"), 1)]);
    assert_eq!(folders("Ünï"), vec![(s("cödé"), 0)]);
    let roots: Vec<(i64, usize)> = cat
        .library_folder_roots(&ListingFilter::default())
        .unwrap()
        .into_iter()
        .map(|r| (r.source_id, r.folders))
        .collect();
    assert_eq!(
        roots,
        vec![(lib, 5), (other, 0)],
        "a library's own folders, its top's files not among them"
    );
    // Under a facet: only the folders that still hold a match.
    let models = ListingFilter {
        media_types: vec!["model_3d".into()],
        ..in_lib(lib)
    };
    let level = cat.library_folder_level(&models, "").unwrap();
    let counted: Vec<(String, usize)> = level
        .folders
        .into_iter()
        .map(|c| (c.name, c.folders))
        .collect();
    assert_eq!(counted, vec![(s("Pack"), 1), (s("Props"), 1)]);
}
