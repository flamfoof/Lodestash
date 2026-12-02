//! Per-stage failure state (M34, ADR-0028): the table, the queues that read it, and every way a
//! failure row goes.

use super::*;
use crate::testkit::{rec, Record};

/// A catalog with one library holding `files`, and their asset ids in order.
fn library(files: &[(&str, &str)]) -> (Catalog, i64, Vec<i64>) {
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let records: Vec<CrawlRecord> = files.iter().map(|(r, m)| rec(r, m)).collect();
    c.record_crawl(src, None, &records).expect("crawl");
    let ids = files
        .iter()
        .map(|(rel, _)| {
            c.conn
                .query_row(
                    "SELECT asset_id FROM asset_file WHERE rel_path = ?1",
                    params![rel],
                    |r| r.get(0),
                )
                .expect("id")
        })
        .collect();
    (c, src, ids)
}

/// The asset ids in `stage`'s queue.
fn queued(c: &Catalog, stage: StageKey) -> Vec<i64> {
    let mut ids: Vec<i64> = c
        .stage_queue(stage, &[], 100, &AppraiseScope::All)
        .expect("queue")
        .into_iter()
        .map(|j| j.asset_id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn flag(c: &Catalog, id: i64, column: &str) -> bool {
    c.conn
        .query_row(
            &format!("SELECT {column} FROM asset WHERE id = ?1"),
            params![id],
            |r| r.get(0),
        )
        .expect("flag")
}

/// The stages a freshly scanned asset of each kind is queued for.
fn stages_of(media: &str) -> Vec<StageKey> {
    match media {
        "audio" => vec![
            StageKey::Metrics,
            StageKey::Dependencies,
            StageKey::AudioEmbed,
            StageKey::AudioTags,
        ],
        "model_3d" => vec![
            StageKey::Metrics,
            StageKey::Dependencies,
            StageKey::Preview,
            StageKey::VisualEmbed,
            StageKey::Tags,
        ],
        _ => vec![
            StageKey::Metrics,
            StageKey::Dependencies,
            StageKey::VisualEmbed,
            StageKey::Tags,
        ],
    }
}

/// A failed stage is neither done nor retried: the flag stays raised, the asset leaves that
/// stage's queue and no other, and the row says what, why and when.
#[test]
fn a_failure_takes_an_asset_out_of_that_stages_queue_and_leaves_its_flag_raised() {
    for media in ["image", "audio", "model_3d"] {
        for stage in stages_of(media) {
            let (c, _, ids) = library(&[("a.bin", media), ("b.bin", media)]);
            let (a, b) = (ids[0], ids[1]);
            assert_eq!(queued(&c, stage), [a, b], "{media} {stage:?}: before");

            c.record_stage_failure(a, stage, FailureKind::Unreadable, "  could not be decoded ")
                .expect("record");

            assert_eq!(queued(&c, stage), [b], "{media} {stage:?}: still queued");
            for other in stages_of(media).into_iter().filter(|s| *s != stage) {
                assert_eq!(
                    queued(&c, other),
                    [a, b],
                    "{media}: a {stage:?} failure took it out of {other:?}"
                );
            }
            for column in [
                "metrics_dirty",
                "deps_dirty",
                "embedding_dirty",
                "tags_dirty",
            ] {
                assert!(
                    flag(&c, a, column),
                    "{media} {stage:?}: {column} was cleared"
                );
            }
            let rows = c.stage_failures_of(a).expect("failures");
            assert_eq!(rows.len(), 1);
            let f = &rows[0];
            assert_eq!(
                (
                    f.stage.as_str(),
                    f.kind.as_str(),
                    f.reason.as_str(),
                    f.attempts
                ),
                (stage.as_str(), "unreadable", "could not be decoded", 1)
            );
            assert!(f.failed_at > 0);
            assert!(c.stage_failures_of(b).expect("failures").is_empty());
        }
    }
}

#[test]
fn failing_again_counts_the_attempt_and_keeps_the_latest_reason() {
    let (c, _, ids) = library(&[("a.png", "image")]);
    c.record_stage_failure(ids[0], StageKey::Tags, FailureKind::Unreachable, "first")
        .expect("first");
    c.record_stage_failure(ids[0], StageKey::Tags, FailureKind::Failed, "second")
        .expect("second");
    let rows = c.stage_failures_of(ids[0]).expect("failures");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].kind.as_str(),
            rows[0].reason.as_str(),
            rows[0].attempts
        ),
        ("failed", "second", 2)
    );
    // A reason is one line, not a dump.
    c.record_stage_failure(
        ids[0],
        StageKey::Tags,
        FailureKind::Failed,
        &"x".repeat(5_000),
    )
    .expect("long");
    assert_eq!(c.stage_failures_of(ids[0]).expect("f")[0].reason.len(), 300);
}

/// The cost estimate counts what a run would take up — not what the tag stage has given up on.
#[test]
fn the_tag_count_leaves_out_what_the_tag_stage_failed_on() {
    let (c, _, ids) = library(&[("a.png", "image"), ("b.png", "image")]);
    assert_eq!(c.count_needing_tags().expect("count"), 2);
    c.record_stage_failure(ids[0], StageKey::Tags, FailureKind::Unreadable, "no")
        .expect("record");
    assert_eq!(c.count_needing_tags().expect("count"), 1);
}

#[test]
fn a_retry_clears_what_it_names_and_nothing_else() {
    let (c, _, ids) = library(&[("a.png", "image"), ("b.png", "image"), ("c.png", "image")]);
    for id in &ids {
        for stage in [StageKey::Tags, StageKey::VisualEmbed] {
            c.record_stage_failure(*id, stage, FailureKind::Unreadable, "no")
                .expect("record");
        }
    }
    assert_eq!(c.failed_asset_count().expect("count"), 3);

    // One asset, one stage.
    assert_eq!(
        c.retry_stage_failures(Some(&ids[..1]), Some(StageKey::Tags))
            .expect("retry"),
        1
    );
    assert_eq!(queued(&c, StageKey::Tags), [ids[0]]);
    assert_eq!(queued(&c, StageKey::VisualEmbed), Vec::<i64>::new());
    // One asset, every stage.
    assert_eq!(
        c.retry_stage_failures(Some(&ids[1..2]), None)
            .expect("retry"),
        2
    );
    // No assets is no assets — never "all".
    assert_eq!(c.retry_stage_failures(Some(&[]), None).expect("retry"), 0);
    assert_eq!(c.failed_asset_count().expect("count"), 2);
    // Everything, one stage.
    assert_eq!(
        c.retry_stage_failures(None, Some(StageKey::VisualEmbed))
            .expect("retry"),
        2
    );
    assert_eq!(
        c.stage_failure_counts().expect("counts"),
        [("tags".to_string(), "unreadable".to_string(), 1)]
    );
    assert_eq!(c.retry_stage_failures(None, None).expect("retry"), 1);
    assert_eq!(c.failed_asset_count().expect("count"), 0);
}

/// New bytes are a new question; the same bytes are not.
#[test]
fn a_changed_file_clears_its_failures_and_an_unchanged_one_keeps_them() {
    let (mut c, src, ids) = library(&[("a.png", "image"), ("b.png", "image")]);
    for id in &ids {
        c.record_stage_failure(*id, StageKey::Metrics, FailureKind::Unreadable, "no")
            .expect("record");
    }
    // a.png changed size; b.png is as it was.
    c.record_crawl(
        src,
        None,
        &[rec("a.png", "image").sized(2), rec("b.png", "image")],
    )
    .expect("rescan");
    assert!(c.stage_failures_of(ids[0]).expect("a").is_empty());
    assert_eq!(c.stage_failures_of(ids[1]).expect("b").len(), 1);
}

/// What could not be reached is tried again when its library is seen again — by a scan, or by
/// the health check finding a folder that was away. What could not be *read* is not.
#[test]
fn seeing_the_library_again_clears_unreachable_failures_only() {
    let dir = tempfile::tempdir().expect("tmp");
    let root = dir.path().join("lib");
    std::fs::create_dir_all(&root).expect("lib");
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", &root.to_string_lossy(), "folder")
        .expect("src");
    c.record_crawl(src, None, &[rec("a.png", "image"), rec("b.png", "image")])
        .expect("crawl");
    let ids = queued(&c, StageKey::Tags);
    let fail_both = |c: &Catalog| {
        c.record_stage_failure(ids[0], StageKey::Tags, FailureKind::Unreachable, "gone")
            .expect("a");
        c.record_stage_failure(ids[1], StageKey::Tags, FailureKind::Unreadable, "bad")
            .expect("b");
    };
    let failed = |c: &Catalog| {
        (
            c.stage_failures_of(ids[0]).expect("a").len(),
            c.stage_failures_of(ids[1]).expect("b").len(),
        )
    };

    // A scan that found nothing changed still saw the library.
    fail_both(&c);
    c.record_crawl(src, None, &[rec("a.png", "image"), rec("b.png", "image")])
        .expect("rescan");
    assert_eq!(failed(&c), (0, 1), "after a scan");

    // The folder goes away and comes back.
    fail_both(&c);
    c.refresh_source_health().expect("health");
    assert_eq!(
        failed(&c),
        (1, 1),
        "a library that never left clears nothing"
    );
    std::fs::remove_dir_all(&root).expect("unplug");
    c.refresh_source_health().expect("health");
    assert_eq!(failed(&c), (1, 1), "an unreachable library clears nothing");
    std::fs::create_dir_all(&root).expect("replug");
    c.refresh_source_health().expect("health");
    assert_eq!(failed(&c), (0, 1), "after the library came back");
}

/// Asking for an asset again asks every stage again — of that asset, and of no other.
#[test]
fn identifying_an_asset_again_clears_its_failures_and_no_other_assets() {
    let (c, _, ids) = library(&[("a.png", "image"), ("b.png", "image")]);
    for id in &ids {
        c.record_stage_failure(*id, StageKey::VisualEmbed, FailureKind::Unreadable, "no")
            .expect("record");
    }
    assert_eq!(c.failed_asset_count().expect("count"), 2);
    c.flag_identify_assets(&ids[..1]).expect("one");
    assert!(c.stage_failures_of(ids[0]).expect("a").is_empty());
    assert_eq!(c.stage_failures_of(ids[1]).expect("b").len(), 1);
}

/// The two flags an Identify kick has (KANBAN R26): a named asset's failures go, of every kind
/// — "nothing to draw" too, as on a retry that names it; the flag a library's Appraise uses
/// keeps them, because a whole-library kick does not clear failures (ADR-0028 point 5).
#[test]
fn the_named_flag_forgets_every_kind_and_the_backlog_flag_forgets_none() {
    let (c, _, ids) = library(&[("walk.fbx", "model_3d"), ("run.fbx", "model_3d")]);
    for id in &ids {
        c.record_stage_failure(
            *id,
            StageKey::Preview,
            FailureKind::NothingToDraw,
            "no mesh",
        )
        .expect("record");
        c.record_stage_failure(*id, StageKey::Tags, FailureKind::Failed, "no")
            .expect("record");
    }
    let (named, backlog) = (ids[0], ids[1]);

    c.mark_for_identify(backlog).expect("the backlog flag");
    assert_eq!(c.stage_failures_of(backlog).expect("backlog").len(), 2);

    assert_eq!(c.flag_identify_assets(&[named]).expect("named"), 1);
    assert!(c.stage_failures_of(named).expect("named").is_empty());
    assert_eq!(c.stage_failures_of(backlog).expect("backlog").len(), 2);
}

/// A stage that succeeds — by whatever route — ends its own failure and no other stage's.
#[test]
fn a_stage_that_succeeds_clears_its_own_failure() {
    let (mut c, _, ids) = library(&[("a.png", "image"), ("clip.wav", "audio")]);
    let (pic, clip) = (ids[0], ids[1]);
    for stage in StageKey::ALL {
        for id in [pic, clip] {
            c.record_stage_failure(id, stage, FailureKind::Failed, "no")
                .expect("record");
        }
    }
    let left = |c: &Catalog, id: i64| -> Vec<String> {
        c.stage_failures_of(id)
            .expect("failures")
            .into_iter()
            .map(|f| f.stage)
            .collect()
    };

    c.set_metrics(pic, AssetMetrics::default())
        .expect("metrics");
    c.record_dependencies(pic, None, "uses_texture", &[])
        .expect("deps");
    c.set_vector_preview(pic, "<svg/>", 1, "k")
        .expect("preview");
    c.upsert_embedding(pic, "m", "image", None, None, &[1.0])
        .expect("embed");
    assert_eq!(left(&c, pic), ["audio_embed", "audio_tags", "tags"]);
    c.upsert_embedding(clip, "m", "audio", None, None, &[1.0])
        .expect("embed");
    assert!(!left(&c, clip).contains(&"audio_embed".to_string()));
    assert!(left(&c, clip).contains(&"visual_embed".to_string()));

    c.apply_tag_batch(&TagBatch {
        items: vec![TagBatchItem {
            asset_id: pic,
            source: ai_source("test"),
            model_id: None,
            mode: TagMode::ReplaceSource,
            tags: Vec::new(),
            description: None,
            expected_revision: None,
        }],
        completes_queue: true,
        history: None,
        receipt: None,
    })
    .expect("tags");
    assert_eq!(
        left(&c, pic),
        ["audio_embed"],
        "the tag stages' failures went"
    );
}

/// Trashed assets keep their rows but are not in what the person is shown.
#[test]
fn the_listing_and_the_counts_are_of_live_assets() {
    let (c, _, ids) = library(&[("a.png", "image"), ("b.png", "image")]);
    c.record_stage_failure(ids[0], StageKey::Tags, FailureKind::Unreadable, "no")
        .expect("a");
    c.record_stage_failure(ids[1], StageKey::Metrics, FailureKind::Unreachable, "gone")
        .expect("b");
    let listed = c.list_stage_failures(None, 10).expect("list");
    assert_eq!(listed.len(), 2);
    assert!(listed
        .iter()
        .any(|(f, name)| f.asset_id == ids[0] && name == "a.png"));
    assert_eq!(
        c.list_stage_failures(Some(StageKey::Metrics), 10)
            .expect("list")
            .len(),
        1
    );
    c.set_trashed(&ids[..1], true).expect("trash");
    assert_eq!(c.failed_asset_count().expect("count"), 1);
    assert_eq!(c.list_stage_failures(None, 10).expect("list").len(), 1);
    assert_eq!(
        c.stage_failure_counts().expect("counts"),
        [("metrics".to_string(), "unreachable".to_string(), 1)]
    );
}

/// M34's data step (review B9): a zero vector is what a stage that could not read a file used
/// to store. It is deleted and its asset queued again; a real vector is left alone.
#[test]
fn the_migration_deletes_zero_vectors_and_requeues_their_assets() {
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    c.record_crawl(
        src,
        None,
        &[rec("unread.png", "image"), rec("real.png", "image")],
    )
    .expect("crawl");
    let ids = queued(&c, StageKey::VisualEmbed);
    c.upsert_embedding(ids[0], "m", "image", None, None, &[0.0, 0.0, 0.0])
        .expect("zero");
    c.upsert_embedding(ids[1], "m", "image", None, None, &[0.0, 0.5, 0.0])
        .expect("real");
    assert!(
        !flag(&c, ids[0], "embedding_dirty"),
        "as the old stage left it"
    );

    // Back to M33 as far as this data goes, then the step again.
    c.conn
        .execute_batch("DROP TABLE asset_stage_failure; PRAGMA user_version = 33;")
        .expect("rewind");
    c.apply_migrations_up_to(34).expect("migrate");
    c.conn
        .execute_batch("PRAGMA user_version = 35;")
        .expect("back to the current schema");

    assert!(c.embedding_of(ids[0]).expect("unread").is_none());
    assert!(flag(&c, ids[0], "embedding_dirty"));
    assert_eq!(
        c.embedding_of(ids[1]).expect("real").map(|(_, v)| v),
        Some(vec![0.0, 0.5, 0.0])
    );
    assert!(!flag(&c, ids[1], "embedding_dirty"));
    assert_eq!(queued(&c, StageKey::VisualEmbed), [ids[0]]);
}

/// "Nothing to draw" (M37) is recorded — the drawing stage does not ask again — and is not a
/// failure: no count, no listing, no card marker, not in the failed filter, and retrying every
/// asset leaves it alone. Naming the asset retries it whole.
#[test]
fn nothing_to_draw_is_recorded_and_counted_nowhere() {
    let (c, _, ids) = library(&[("walk.fbx", "model_3d"), ("rock.png", "image")]);
    let (clip, rock) = (ids[0], ids[1]);
    c.record_stage_failure(
        clip,
        StageKey::VisualEmbed,
        FailureKind::NothingToDraw,
        "the model has no geometry to draw",
    )
    .expect("record");
    c.record_stage_failure(rock, StageKey::VisualEmbed, FailureKind::Unreadable, "bad")
        .expect("record");

    assert_eq!(
        queued(&c, StageKey::VisualEmbed),
        Vec::<i64>::new(),
        "neither is asked again"
    );
    assert_eq!(
        c.stage_failures_of(clip).expect("detail")[0].kind,
        "nothing_to_draw"
    );
    assert_eq!(c.failed_asset_count().expect("count"), 1);
    assert_eq!(c.stopped_asset_count().expect("stopped"), 2);
    assert_eq!(
        c.stage_failure_counts().expect("counts"),
        vec![("visual_embed".to_string(), "unreadable".to_string(), 1)]
    );
    let listed: Vec<i64> = c
        .list_stage_failures(None, 10)
        .expect("list")
        .into_iter()
        .map(|(f, _)| f.asset_id)
        .collect();
    assert_eq!(listed, [rock]);
    assert_eq!(c.failed_asset_ids().expect("ids"), [rock]);
    let marked = c.failed_stages_for(&[clip, rock]).expect("marker");
    assert_eq!(marked.get(&rock), Some(&vec!["visual_embed".to_string()]));
    assert!(!marked.contains_key(&clip));

    assert_eq!(c.retry_stage_failures(None, None).expect("retry all"), 1);
    assert_eq!(
        c.stage_failures_of(clip).expect("kept").len(),
        1,
        "retry-all left it"
    );
    assert_eq!(
        c.retry_stage_failures(Some(&[clip]), None).expect("named"),
        1
    );
    assert!(c.stage_failures_of(clip).expect("gone").is_empty());
}

/// M37 widens the kinds without losing a row, and moves the drawing stages' "no geometry" rows
/// — recorded as `failed` before it — to `nothing_to_draw`. Other failures keep their kind.
#[test]
fn m37_moves_no_geometry_rows_to_nothing_to_draw_and_keeps_the_rest() {
    let (mut c, _, ids) = library(&[
        ("walk.fbx", "model_3d"),
        ("rock.png", "image"),
        ("run.fbx", "model_3d"),
    ]);
    c.conn
        .execute_batch(
            "DROP TABLE asset_stage_failure;
             PRAGMA user_version = 33;",
        )
        .expect("rewind");
    c.apply_migrations_up_to(34).expect("to M34");
    const LOAD: &str = "the model could not be loaded: no triangle meshes in file";
    for (id, stage, kind, reason) in [
        (
            ids[0],
            "preview",
            "failed",
            "the model has no geometry to draw",
        ),
        (
            ids[0],
            "visual_embed",
            "failed",
            "the model has no geometry to draw",
        ),
        (
            ids[1],
            "visual_embed",
            "failed",
            "the model produced no vector",
        ),
        (
            ids[1],
            "metrics",
            "unreadable",
            "the model has no geometry to draw",
        ),
        // An FBX with no mesh failed to *load*, in all three stages.
        (ids[2], "metrics", "unreadable", LOAD),
        (ids[2], "preview", "unreadable", LOAD),
        (ids[2], "visual_embed", "unreadable", LOAD),
    ] {
        c.conn
            .execute(
                "INSERT INTO asset_stage_failure (asset_id, stage, kind, reason, attempts, failed_at)
                 VALUES (?1, ?2, ?3, ?4, 2, 7)",
                params![id, stage, kind, reason],
            )
            .expect("an M34 row");
    }
    c.conn
        .execute_batch("PRAGMA user_version = 36;")
        .expect("to M36");
    c.apply_migrations_up_to(37).expect("M37");

    let kinds = |id: i64| -> Vec<(String, String, i64)> {
        c.stage_failures_of(id)
            .expect("rows")
            .into_iter()
            .map(|f| (f.stage, f.kind, f.attempts))
            .collect()
    };
    assert_eq!(
        kinds(ids[0]),
        [
            ("preview".into(), "nothing_to_draw".into(), 2),
            ("visual_embed".into(), "nothing_to_draw".into(), 2)
        ]
    );
    assert_eq!(
        kinds(ids[1]),
        [
            ("metrics".into(), "unreadable".into(), 2),
            ("visual_embed".into(), "failed".into(), 2)
        ]
    );
    assert_eq!(
        kinds(ids[2]),
        [
            ("preview".into(), "nothing_to_draw".into(), 2),
            ("visual_embed".into(), "nothing_to_draw".into(), 2)
        ],
        "its metrics row is gone: a model with no mesh is measured, and will be"
    );
    assert_eq!(
        c.stage_failures_of(ids[2]).expect("rows")[0].reason,
        "the model has no geometry to draw"
    );
    assert_eq!(c.failed_asset_count().expect("count"), 1);
    // The rebuilt table still refuses a kind it does not know, and still keys by asset and stage.
    assert!(c
        .conn
        .execute(
            "INSERT INTO asset_stage_failure (asset_id, stage, kind, reason, failed_at)
             VALUES (?1, 'tags', 'odd', 'x', 1)",
            params![ids[0]],
        )
        .is_err());
}
