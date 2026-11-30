//! P7 API gaps 3: a pack's archive entries as the pack browser reads them (`package_entries`'
//! media type, folders and pages) and an `exact_tag` rule written bare. Every engine lives in a
//! temp dir with its own config.

use std::path::Path;
use std::time::Duration;

use lodestash_core::catalog::{Catalog, CrawlRecord, PackageEntryRecord, TagAssignment};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError, Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;

fn engine_over(root: &Path, seed: impl FnOnce(&mut Catalog)) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        seed(&mut c);
    }
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(5)),
        EngineStatus::Ready
    );
    (engine, cfg)
}

fn entry(guid: &str, path: Option<&str>) -> PackageEntryRecord {
    PackageEntryRecord {
        guid: format!("{guid:0>32}"),
        pathname: path.map(str::to_string),
        tar_offset: None,
        size_bytes: Some(10),
        color_space: None,
        measure: Default::default(),
    }
}

/// A pack "Rocks" of eight entries: a model with an asset recorded as a texture (the asset's type
/// wins over the name's), a sound, a script, a prefab, two textures in a nested folder, one at the
/// archive's root and one the manifest did not name.
fn rocks(root: &Path) -> (Engine, i64) {
    let mut package_id = 0;
    let (engine, _) = engine_over(root, |c| {
        let src = c
            .upsert_import_source("Packs", "C:/packs", "folder")
            .unwrap();
        package_id = c
            .upsert_package(src, "C:/packs/Rocks.unitypackage", "Rocks", None, None)
            .unwrap();
        c.record_package_entries(
            package_id,
            &[
                entry("1", Some("Assets/Rocks/Boulder.fbx")),
                entry("2", Some("Assets/Rocks/Crack.wav")),
                entry("3", Some("Assets/Rocks/Scripts/Roll.cs")),
                entry("4", Some("Assets/Rocks/Boulder.prefab")),
                entry("5", Some("Assets/Rocks/Tex/Moss/moss_a.png")),
                entry("6", Some("Assets/Rocks/Tex/Moss/moss_b.tga")),
                entry("7", Some("readme.txt")),
                entry("8", None),
            ],
        )
        .unwrap();
        // An asset minted for entry 1, catalogued (oddly) as a texture: the entry says so.
        c.record_crawl(
            src,
            Some(package_id),
            &[CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: "Rocks/Boulder.fbx".into(),
                name: "Boulder".into(),
                media_type: "texture".into(),
                size_bytes: 10,
                mtime: 1,
            }],
        )
        .unwrap();
        let id = c.assets_for_source(src).unwrap()[0].asset_id;
        c.record_dependencies(id, Some(&format!("{:0>32}", "1")), "uses_texture", &[])
            .unwrap();
    });
    (engine, package_id)
}

fn page(
    engine: &Engine,
    package_id: i64,
    folder: Option<&str>,
    offset: Option<usize>,
    limit: Option<usize>,
) -> PackEntries {
    Operations::package_entries(
        engine,
        &UI,
        PackEntriesArgs {
            package_id,
            folder: folder.map(str::to_string),
            limit,
            offset,
        },
    )
    .expect("entries")
}

#[test]
fn each_entry_says_its_media_type_from_its_asset_or_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, id) = rocks(dir.path());
    let all = page(&engine, id, None, None, None);
    assert_eq!((all.total, all.next_offset), (8, None));
    let types: Vec<(Option<&str>, Option<&str>)> = all
        .entries
        .iter()
        .map(|e| (e.pathname.as_deref(), e.media_type.as_deref()))
        .collect();
    assert_eq!(
        types,
        [
            (None, None),
            (Some("Assets/Rocks/Boulder.fbx"), Some("texture")),
            (Some("Assets/Rocks/Boulder.prefab"), None),
            (Some("Assets/Rocks/Crack.wav"), Some("audio")),
            (Some("Assets/Rocks/Scripts/Roll.cs"), None),
            (Some("Assets/Rocks/Tex/Moss/moss_a.png"), Some("image")),
            (Some("Assets/Rocks/Tex/Moss/moss_b.tga"), Some("image")),
            (Some("readme.txt"), None),
        ]
    );
    assert!(all.entries[1].asset_id.is_some());
}

#[test]
fn the_first_page_carries_the_folders_with_entry_counts() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, id) = rocks(dir.path());
    let all = page(&engine, id, None, None, None);
    let folders: Vec<(&str, usize, usize, usize, bool)> = all
        .folders
        .iter()
        .map(|f| {
            (
                f.path.as_str(),
                f.depth,
                f.direct,
                f.recursive,
                f.has_children,
            )
        })
        .collect();
    assert_eq!(
        folders,
        [
            ("Assets", 1, 0, 6, true),
            ("Assets/Rocks", 2, 3, 6, true),
            ("Assets/Rocks/Scripts", 3, 1, 1, false),
            ("Assets/Rocks/Tex", 3, 0, 2, true),
            ("Assets/Rocks/Tex/Moss", 4, 2, 2, false),
        ],
        "readme.txt and the unnamed entry are in no folder"
    );
    assert_eq!(all.folders[4].name, "Moss");

    // A folder: its own subtree, nothing above it.
    let tex = page(&engine, id, Some("Assets/Rocks/Tex/"), None, None);
    assert_eq!(tex.total, 2);
    let paths: Vec<&str> = tex.folders.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["Assets/Rocks/Tex", "Assets/Rocks/Tex/Moss"]);
}

#[test]
fn a_large_pack_is_paged_by_offset_and_later_pages_skip_the_folders() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, id) = rocks(dir.path());
    let first = page(&engine, id, None, None, Some(3));
    assert_eq!(
        (first.entries.len(), first.total, first.next_offset),
        (3, 8, Some(3))
    );
    assert!(!first.folders.is_empty());
    let second = page(&engine, id, None, first.next_offset, Some(3));
    assert_eq!((second.entries.len(), second.next_offset), (3, Some(6)));
    assert!(second.folders.is_empty(), "the folders come once");
    let last = page(&engine, id, None, second.next_offset, Some(3));
    assert_eq!((last.entries.len(), last.next_offset), (2, None));
    let mut seen: Vec<String> = [first, second, last]
        .into_iter()
        .flat_map(|p| p.entries.into_iter().map(|e| e.guid))
        .collect();
    seen.dedup();
    assert_eq!(seen.len(), 8, "every entry once, in order");
    let past = page(&engine, id, None, Some(50), None);
    assert!(past.entries.is_empty() && past.next_offset.is_none());
    // The limit stays bounded whatever is asked.
    let capped = page(&engine, id, None, None, Some(1_000_000));
    assert_eq!(capped.entries.len(), 8);
}

#[test]
fn a_bare_exact_tag_rule_is_stored_with_its_namespace_and_nothing_is_refused_late() {
    let dir = tempfile::tempdir().unwrap();
    let (mut tax, mut cat) = (0, 0);
    let (engine, cfg) = engine_over(dir.path(), |c| {
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        c.record_crawl(
            src,
            None,
            &[CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: "rock.png".into(),
                name: "rock".into(),
                media_type: "image".into(),
                size_bytes: 1,
                mtime: 1,
            }],
        )
        .unwrap();
        let id = c.assets_for_source(src).unwrap()[0].asset_id;
        c.set_tags(
            id,
            "manual",
            None,
            &[TagAssignment::exact("material", "granite")],
        )
        .unwrap();
        tax = c.create_taxonomy("Default", true).unwrap();
        cat = c.add_category(tax, None, "Stone", "Stone").unwrap();
    });
    let rule = |pattern: &str| AddRuleArgs {
        taxonomy_id: tax,
        category_id: cat,
        match_type: "exact_tag".into(),
        pattern: pattern.into(),
        priority: None,
    };
    Operations::add_rule(&engine, &UI, rule("Granite")).expect("added");
    Operations::add_rule(&engine, &UI, rule("pebble")).expect("added");
    let refused = Operations::add_rule(&engine, &UI, rule("mood: _")).expect_err("names nothing");
    assert_eq!(refused.code, codes::INVALID, "{refused:?}");

    let reader = Catalog::open_reader(&cfg.catalog).unwrap();
    let patterns: Vec<String> = reader
        .list_rules(tax)
        .unwrap()
        .into_iter()
        .map(|r| r.4)
        .collect();
    assert_eq!(patterns, ["material:granite", "free:pebble"]);
    let applied =
        Operations::apply_mapping(&engine, &UI, MappingArgs { taxonomy_id: tax }).expect("apply");
    assert_eq!(
        applied.assigned, 1,
        "the bare rule now matches the tag it named"
    );
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([90, 120, 60, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode");
    out.into_inner()
}

/// A real archive "Cliffs" on disk with a texture, a picture too wide to decode, a sound — and
/// one entry the catalog records with a size far over the preview's bound.
fn cliffs(root: &Path) -> (Engine, i64, std::path::PathBuf, Vec<PackageEntryRecord>) {
    let archive = root.join("Cliffs.unitypackage");
    let (small, wide) = (png(1024, 256), png(9000, 1));
    let files: Vec<(String, &str, &[u8])> = vec![
        (format!("{:0>32}", "a"), "Assets/Cliffs/T_Cliff.png", &small),
        (format!("{:0>32}", "b"), "Assets/Cliffs/T_Wide.png", &wide),
        (
            format!("{:0>32}", "c"),
            "Assets/Cliffs/Rockfall.wav",
            b"RIFF....WAVE",
        ),
        (format!("{:0>32}", "d"), "Assets/Cliffs/T_Huge.png", &small),
    ];
    let refs: Vec<(&str, &str, &[u8])> =
        files.iter().map(|(g, p, b)| (g.as_str(), *p, *b)).collect();
    lodestash_ingest::unitypackage::write_package(&archive, &refs).expect("archive");
    let mut entries: Vec<PackageEntryRecord> =
        lodestash_ingest::unitypackage::read_manifest(&archive)
            .expect("manifest")
            .into_iter()
            .map(|e| PackageEntryRecord {
                guid: e.guid,
                pathname: e.pathname,
                tar_offset: e.asset_offset.map(|o| o as i64),
                size_bytes: e.asset_size.map(|s| s as i64),
                color_space: e.meta.color_space.map(|c| c.code().to_string()),
                measure: e.measure,
            })
            .collect();
    for e in &mut entries {
        if e.pathname.as_deref() == Some("Assets/Cliffs/T_Huge.png") {
            e.size_bytes = Some(5 * 1024 * 1024 * 1024); // what a hostile manifest might say
        }
    }
    let mut package_id = 0;
    let recorded = entries.clone();
    let (engine, _) = engine_over(root, |c| {
        let src = c
            .upsert_import_source("Packs", &root.to_string_lossy(), "folder")
            .unwrap();
        package_id = c
            .upsert_package(src, &archive.to_string_lossy(), "Cliffs", None, None)
            .unwrap();
        c.record_package_entries(package_id, &recorded).unwrap();
    });
    (engine, package_id, archive, entries)
}

fn guid_of(entries: &[PackageEntryRecord], file: &str) -> String {
    let path = format!("Assets/Cliffs/{file}");
    entries
        .iter()
        .find(|e| e.pathname.as_deref() == Some(path.as_str()))
        .expect("entry")
        .guid
        .clone()
}

fn preview(engine: &Engine, package_id: i64, guid: String) -> Result<FileAnswer, ApiError> {
    Operations::package_entry_preview(engine, &UI, PackEntryArgs { package_id, guid })
}

#[test]
fn an_image_entry_is_previewed_before_extraction_and_the_archive_is_only_read() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, id, archive, entries) = cliffs(dir.path());
    let before = std::fs::read(&archive).unwrap();
    let answer = preview(&engine, id, guid_of(&entries, "T_Cliff.png")).expect("a preview");
    assert_eq!(answer.content_type, "image/png");
    let thumb = image::open(&answer.path).expect("a png");
    assert_eq!(
        (thumb.width(), thumb.height()),
        (512, 128),
        "fit into 512 px"
    );
    // Asked again: the same file.
    let again = preview(&engine, id, guid_of(&entries, "T_Cliff.png")).expect("again");
    assert_eq!(again.path, answer.path);

    assert_eq!(
        std::fs::read(&archive).unwrap(),
        before,
        "the archive is only read"
    );
    let listed = page(&engine, id, None, None, None);
    assert!(
        listed
            .entries
            .iter()
            .all(|e| !e.extracted && e.asset_id.is_none()),
        "nothing extracted"
    );
}

#[test]
fn a_preview_is_bounded_by_this_build_not_by_what_the_archive_declares() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, id, _, entries) = cliffs(dir.path());
    let refused = |file: &str| {
        preview(&engine, id, guid_of(&entries, file))
            .expect_err("refused")
            .code
    };
    // A declared 5 GiB: refused before the archive is opened.
    assert_eq!(refused("T_Huge.png"), codes::TOO_LARGE);
    // 9000 px wide: refused by the decoder's bound, before the pixels are allocated.
    assert_eq!(refused("T_Wide.png"), codes::INVALID);
    // Not an image; not an entry of this pack.
    assert_eq!(refused("Rockfall.wav"), codes::NOT_FOUND);
    let stranger = preview(&engine, id, "f".repeat(32)).expect_err("unknown");
    assert_eq!(stranger.code, codes::NOT_FOUND);
}

#[test]
fn a_preview_from_a_locator_the_archive_no_longer_matches_is_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, id, archive, entries) = cliffs(dir.path());
    // The archive replaced since it was read: same name, other bytes at the recorded places.
    std::fs::remove_file(&archive).unwrap();
    let other = png(8, 8);
    lodestash_ingest::unitypackage::write_package(
        &archive,
        &[(&"e".repeat(32), "Assets/Other/x.png", &other)],
    )
    .unwrap();
    let stale = preview(&engine, id, guid_of(&entries, "T_Cliff.png")).expect_err("stale");
    assert_eq!(stale.code, codes::CONFLICT, "{stale:?}");
    // The archive gone altogether.
    std::fs::remove_file(&archive).unwrap();
    let gone = preview(&engine, id, guid_of(&entries, "T_Cliff.png")).expect_err("missing");
    assert_eq!(gone.code, codes::CONFLICT, "{gone:?}");
}
