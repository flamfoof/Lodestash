//! One asset relinked by hand (`relink.rs`): what the catalog judges and what it writes. The
//! engine's half — the place resolved inside the library, the file hashed — is tested in
//! `lodestash-api/tests/bridge.rs` on real files.

use super::*;

fn rec(rel: &str, hash: &str) -> CrawlRecord {
    CrawlRecord {
        workspace_rel: None,
        content_hash: Some(hash.to_string()),
        rel_path: rel.to_string(),
        name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
        media_type: "image".to_string(),
        size_bytes: 10,
        mtime: 1,
    }
}

/// A library scanned once with `first`, then again with `then` — what goes missing in between.
fn library(first: &[CrawlRecord], then: &[CrawlRecord]) -> (Catalog, i64) {
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    for scan in [first, then] {
        let moved = c.reconcile_moves(src, scan).expect("moves");
        let rest: Vec<CrawlRecord> = scan
            .iter()
            .filter(|r| !moved.consumed.contains(&r.rel_path))
            .cloned()
            .collect();
        c.record_crawl(src, None, &rest).expect("crawl");
        let present: HashSet<String> = scan.iter().map(|r| r.rel_path.clone()).collect();
        c.reconcile_missing(src, &present).expect("missing");
    }
    (c, src)
}

fn id_at(c: &Catalog, src: i64, rel: &str) -> Option<i64> {
    c.assets_for_source(src)
        .expect("read")
        .into_iter()
        .find(|a| a.rel_path == rel)
        .map(|a| a.asset_id)
}

fn place(rel: &str, hash: &str) -> RelinkPlace {
    RelinkPlace {
        rel_path: rel.to_string(),
        size_bytes: 11,
        mtime: 2,
        content_hash: hash.to_string(),
    }
}

/// The two byte-identical tiles renamed together: the scan cannot say which is which (ADR-0025,
/// "Never guess"), so both rows go missing and both places become new assets. The person
/// answers: the starred tile's row takes its new place over, and nothing else changes.
#[test]
fn the_person_answers_what_the_scan_could_not_and_the_identity_is_kept() {
    let (mut c, src) = library(
        &[
            rec("tile_1.png", "h"),
            rec("tile_2.png", "h"),
            rec("rock.png", "r"),
        ],
        &[
            rec("floor_a.png", "h"),
            rec("floor_b.png", "h"),
            rec("rock.png", "r"),
        ],
    );
    let (total, missing) = c.missing_files(src, 10).expect("missing");
    assert_eq!(total, 2, "both tiles went missing");
    assert_eq!(
        missing
            .iter()
            .map(|m| m.rel_path.as_str())
            .collect::<Vec<_>>(),
        ["tile_1.png", "tile_2.png"]
    );
    assert_eq!(c.missing_file_counts().expect("counts").get(&src), Some(&2));
    assert_eq!(
        c.missing_files(src, 1).expect("missing").1.len(),
        1,
        "the limit holds"
    );
    let tile = missing[0].asset_id;
    c.set_favorite(&[tile], true).expect("star");
    let copy = id_at(&c, src, "floor_a.png").expect("the place became an asset");

    // The new place is held by an untouched duplicate of the same bytes: taken over.
    let verdict = c
        .relink_judgement(tile, &place("floor_a.png", "h"))
        .expect("judge");
    assert_eq!(
        verdict,
        RelinkJudgement::Absorbs {
            asset_id: copy,
            name: "floor_a.png".into()
        }
    );
    assert_eq!(
        c.relink_asset(tile, &place("floor_a.png", "h"))
            .expect("relink"),
        verdict
    );
    assert_eq!(
        id_at(&c, src, "floor_a.png"),
        Some(tile),
        "the starred row is at the place"
    );
    assert!(
        c.favorite_ids().expect("stars").contains(&tile),
        "and keeps its star"
    );
    assert!(
        c.relink_subject(copy).expect("read").is_none(),
        "the duplicate's row is gone"
    );
    let subject = c.relink_subject(tile).expect("read").expect("row");
    assert!(!subject.missing);
    assert_eq!(subject.name, "floor_a.png");
    assert_eq!(c.missing_files(src, 10).expect("missing").0, 1);
    assert!(id_at(&c, src, "rock.png").is_some(), "nothing else moved");
}

/// A folder relink (`missing_files_under`, `relink_assets`): every missing file under the folder,
/// at any depth and nothing beside it; each judged in one transaction, only the same bytes
/// written, the rest left missing as they were — and nothing at all when none may be written.
#[test]
fn a_folder_relink_writes_the_same_bytes_in_one_step_and_leaves_the_rest() {
    let (mut c, src) = library(
        &[
            rec("Rocks/a.png", "ha"),
            rec("Rocks/deep/b.png", "hb"),
            rec("Rocks/c.png", "hc"),
            rec("Rocksalt/d.png", "hd"),
            rec("e.png", "he"),
        ],
        &[],
    );
    let under: Vec<String> = c
        .missing_files_under(src, "Rocks")
        .expect("under")
        .into_iter()
        .map(|m| m.rel_path)
        .collect();
    assert_eq!(
        under,
        ["Rocks/a.png", "Rocks/c.png", "Rocks/deep/b.png"],
        "the folder at any depth; a sibling sharing its name's start is not under it"
    );
    assert_eq!(c.missing_files_under(src, "").expect("root").len(), 5);
    let id = |rel: &str| id_at(&c, src, rel).expect("row");
    let (a, b, cc) = (id("Rocks/a.png"), id("Rocks/deep/b.png"), id("Rocks/c.png"));
    c.set_favorite(&[a], true).expect("star");

    let judged = c
        .relink_assets(&[
            (a, place("Stone/a.png", "ha")),
            (b, place("Stone/deep/b.png", "hb")),
            (cc, place("Stone/c.png", "other bytes")),
        ])
        .expect("relink");
    assert_eq!(
        judged,
        [
            RelinkJudgement::Same,
            RelinkJudgement::Same,
            RelinkJudgement::Different
        ]
    );
    assert_eq!(id_at(&c, src, "Stone/a.png"), Some(a), "the same asset");
    assert!(
        c.favorite_ids().expect("stars").contains(&a),
        "its star kept"
    );
    assert_eq!(id_at(&c, src, "Stone/deep/b.png"), Some(b));
    let left: Vec<String> = c
        .missing_files_under(src, "")
        .expect("left")
        .into_iter()
        .map(|m| m.rel_path)
        .collect();
    assert_eq!(left, ["Rocks/c.png", "Rocksalt/d.png", "e.png"]);

    // None may be written: nothing is.
    let judged = c
        .relink_assets(&[(cc, place("Stone/c.png", "still other"))])
        .expect("relink");
    assert_eq!(judged, [RelinkJudgement::Different]);
    assert_eq!(id_at(&c, src, "Rocks/c.png"), Some(cc));
}

#[test]
fn a_free_path_with_the_same_bytes_is_the_same_asset() {
    let (mut c, src) = library(&[rec("a.png", "h")], &[]);
    let id = c.missing_files(src, 10).expect("missing").1[0].asset_id;
    let v = c
        .relink_asset(id, &place("Moved/a.png", "h"))
        .expect("relink");
    assert_eq!(v, RelinkJudgement::Same);
    assert_eq!(id_at(&c, src, "Moved/a.png"), Some(id));
    assert!(c.missing_file_counts().expect("counts").is_empty());
}

/// Refusals write nothing: other bytes, an asset never read, a path whose holder carries user
/// data.
#[test]
fn a_refused_relink_writes_nothing() {
    let (mut c, src) = library(
        &[
            rec("a.png", "h"),
            rec("kept.png", "k"),
            rec("starred.png", "h"),
        ],
        &[rec("kept.png", "k"), rec("starred.png", "h")],
    );
    let id = id_at(&c, src, "a.png").expect("row");
    let starred = id_at(&c, src, "starred.png").expect("row");
    c.set_favorite(&[starred], true).expect("star");
    let before = c.assets_for_source(src).expect("read");

    assert_eq!(
        c.relink_asset(id, &place("other.png", "x")).expect("j"),
        RelinkJudgement::Different
    );
    assert_eq!(
        c.relink_asset(id, &place("starred.png", "h")).expect("j"),
        RelinkJudgement::Held {
            asset_id: starred,
            name: "starred.png".into()
        }
    );
    c.conn
        .execute(
            "UPDATE asset SET content_hash = NULL WHERE id = ?1",
            params![id],
        )
        .expect("unhash");
    assert_eq!(
        c.relink_asset(id, &place("a2.png", "h")).expect("j"),
        RelinkJudgement::Unverified
    );
    c.conn
        .execute(
            "UPDATE asset SET content_hash = 'h' WHERE id = ?1",
            params![id],
        )
        .expect("rehash");

    let after = c.assets_for_source(src).expect("read");
    let paths = |rows: &[AssetIdentity]| {
        rows.iter()
            .map(|a| (a.rel_path.clone(), a.asset_id))
            .collect::<Vec<_>>()
    };
    assert_eq!(paths(&before), paths(&after));
    assert!(c.relink_subject(id).expect("read").expect("row").missing);
}

/// A trashed asset is not listed as a missing file, and a trashed holder is never taken over.
#[test]
fn only_live_assets_are_listed_and_a_trashed_holder_is_never_taken() {
    let (mut c, src) = library(
        &[rec("a.png", "h"), rec("b.png", "b"), rec("dup.png", "h")],
        &[rec("dup.png", "h")],
    );
    let a = id_at(&c, src, "a.png").expect("row");
    let b = id_at(&c, src, "b.png").expect("row");
    let dup = id_at(&c, src, "dup.png").expect("row");
    c.set_trashed(&[b], true).expect("trash");
    let listed: Vec<i64> = c
        .missing_files(src, 10)
        .expect("missing")
        .1
        .iter()
        .map(|m| m.asset_id)
        .collect();
    assert_eq!(listed, [a]);
    c.set_trashed(&[dup], true).expect("trash");
    assert!(matches!(
        c.relink_asset(a, &place("dup.png", "h")).expect("j"),
        RelinkJudgement::Held { .. }
    ));
    assert!(c.relink_subject(dup).expect("read").is_some());
    assert!(c.relink_subject(b).expect("read").expect("row").trashed);
}
