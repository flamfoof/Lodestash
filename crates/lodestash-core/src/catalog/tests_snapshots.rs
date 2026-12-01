//! Resident embedding snapshots (v1 plan S09): one load per generation, shared in the process,
//! invalidated by a fact in the catalog rather than by an event.

use super::snapshots::SnapshotCache;
use super::*;

/// A file-backed catalog — the snapshot cache is keyed by the database's identity, and an
/// in-memory catalog deliberately shares nothing.
fn catalog_on_disk(dir: &std::path::Path, name: &str) -> Catalog {
    let c = Catalog::open(&dir.join(name)).expect("open");
    c.seed_media_types().expect("seed");
    c
}

fn asset(c: &mut Catalog, src: i64, rel: &str, media: &str) -> i64 {
    c.record_crawl(
        src,
        None,
        &[CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: rel.into(),
            name: rel.into(),
            media_type: media.into(),
            size_bytes: 1,
            mtime: 1,
        }],
    )
    .expect("crawl");
    c.conn
        .query_row(
            "SELECT a.id FROM asset a JOIN asset_file af ON af.id = a.primary_file_id
              WHERE af.rel_path = ?1",
            params![rel],
            |r| r.get(0),
        )
        .expect("id")
}

/// KANBAN R24: the cache's lock panicked on poison, and the cache is the process's — a snapshot is
/// built while it is held, so one panic in a build would have failed every semantic search after
/// it until a restart. A poisoned cache still answers, with what it held and with new snapshots.
#[test]
fn a_panic_while_the_cache_is_held_does_not_stop_later_snapshots() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut c = catalog_on_disk(dir.path(), "catalog.db");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let a = asset(&mut c, src, "a.png", "image");
    c.upsert_embedding(a, "m", "image", None, None, &[1.0, 0.0])
        .expect("a");
    let cache = SnapshotCache::private();
    let before = c.embedding_snapshot_in(&cache, "m").expect("snapshot");

    cache.poison();

    let after = c
        .embedding_snapshot_in(&cache, "m")
        .expect("a snapshot after the panic");
    assert!(
        std::sync::Arc::ptr_eq(&before, &after),
        "what the cache held is still served"
    );
    let b = asset(&mut c, src, "b.png", "image");
    c.upsert_embedding(b, "m", "image", None, None, &[0.0, 1.0])
        .expect("b");
    let rebuilt = c
        .embedding_snapshot_in(&cache, "m")
        .expect("a new snapshot");
    assert_eq!(rebuilt.len(), 2, "and a moved generation is rebuilt");
    c.bound_snapshot_rebuilds_in(&cache, std::time::Duration::from_secs(60));
}

/// The snapshot answers exactly what loading the table per query answered, and it is the *same*
/// snapshot until something writes a vector — a tag edit is not something that writes a vector.
#[test]
fn a_snapshot_is_reused_until_an_embedding_write_moves_the_generation() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut c = catalog_on_disk(dir.path(), "catalog.db");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let a = asset(&mut c, src, "a.png", "image");
    let b = asset(&mut c, src, "b.png", "image");
    c.upsert_embedding(a, "m", "image", None, None, &[1.0, 0.0])
        .expect("a");
    c.upsert_embedding(b, "m", "image", None, None, &[0.0, 1.0])
        .expect("b");
    // A cache of its own: the tests beside this one would evict from the process's.
    let cache = SnapshotCache::private();

    let first = c.embedding_snapshot_in(&cache, "m").expect("snapshot");
    assert_eq!(first.len(), 2);
    let again = c.embedding_snapshot_in(&cache, "m").expect("snapshot");
    assert!(
        std::sync::Arc::ptr_eq(&first, &again),
        "a second query rebuilt the index instead of reusing it"
    );

    // A tag write touches no vector, so the resident copy stands — the point of a durable
    // per-model generation rather than "something in the catalog changed".
    c.add_asset_tag(a, "manual", "subject", "rock")
        .expect("tag");
    let after_tag = c.embedding_snapshot_in(&cache, "m").expect("snapshot");
    assert!(
        std::sync::Arc::ptr_eq(&first, &after_tag),
        "a tag edit reloaded the vectors"
    );

    // An embedding write does move it, and the new snapshot carries the new vector.
    let generation = first.generation;
    let third = asset(&mut c, src, "c.png", "image");
    c.upsert_embedding(third, "m", "image", None, None, &[1.0, 1.0])
        .expect("c");
    let fresh = c.embedding_snapshot_in(&cache, "m").expect("snapshot");
    assert!(fresh.generation > generation, "the generation stood still");
    assert_eq!(fresh.len(), 3);

    // Ranked results match what the old per-query index produced, scores included.
    let eligible: std::collections::HashSet<i64> = [a, b, third].into_iter().collect();
    let via_snapshot = fresh.index.knn_eligible(&[1.0, 0.0], 3, &eligible);
    let via_load =
        crate::vector::BruteForceIndex::new(c.embeddings_for_knn("m", None).expect("load"));
    let expected = <crate::vector::BruteForceIndex as crate::vector::VectorIndex>::knn(
        &via_load,
        &[1.0, 0.0],
        3,
    );
    assert_eq!(via_snapshot, expected);
}

/// The write a GUI process makes has to be visible to a headless one, which cannot be notified.
/// Two handles on one database stand in for two processes: the generation is the whole mechanism.
#[test]
fn another_handle_sees_the_write_and_reloads() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut writer = catalog_on_disk(dir.path(), "shared.db");
    let src = writer
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let a = asset(&mut writer, src, "a.png", "image");
    writer
        .upsert_embedding(a, "m", "image", None, None, &[1.0, 0.0])
        .expect("a");

    let reader = Catalog::open(&dir.path().join("shared.db")).expect("second handle");
    let before = reader.embedding_snapshot("m").expect("snapshot");
    assert_eq!(before.len(), 1);

    let b = asset(&mut writer, src, "b.png", "image");
    writer
        .upsert_embedding(b, "m", "image", None, None, &[0.0, 1.0])
        .expect("b");

    let after = reader.embedding_snapshot("m").expect("snapshot");
    assert_eq!(after.len(), 2, "the other handle kept a stale snapshot");
    assert!(after.generation > before.generation);
}

/// Scoring happens over the eligible set, so a trashed or filtered asset cannot spend a slot in the
/// top K — and a vector stored at the wrong dimension is no candidate, and no panic.
#[test]
fn only_eligible_assets_are_scored_and_a_bad_dimension_cannot_panic() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut c = catalog_on_disk(dir.path(), "filter.db");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let near = asset(&mut c, src, "near.png", "image");
    let far = asset(&mut c, src, "far.png", "image");
    let odd = asset(&mut c, src, "odd.png", "image");
    c.upsert_embedding(near, "m", "image", None, None, &[1.0, 0.0])
        .expect("near");
    c.upsert_embedding(far, "m", "image", None, None, &[0.0, 1.0])
        .expect("far");
    // A vector of another dimension entirely — a model swapped under a stale row.
    c.upsert_embedding(odd, "m", "image", None, None, &[1.0, 0.0, 0.0, 0.0])
        .expect("odd");

    let snapshot = c.embedding_snapshot("m").expect("snapshot");
    let all: std::collections::HashSet<i64> = [near, far, odd].into_iter().collect();
    let ranked = snapshot.index.knn_eligible(&[1.0, 0.0], 3, &all);
    assert_eq!(
        ranked.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [near, far],
        "nearest first; the vector of another dimension is not in this space (review B9)"
    );

    // Exclude the nearest: the answer is the next eligible asset, not an empty slot.
    let without: std::collections::HashSet<i64> = [far, odd].into_iter().collect();
    let ranked = snapshot.index.knn_eligible(&[1.0, 0.0], 2, &without);
    assert!(
        ranked.iter().all(|(id, _)| *id != near),
        "an ineligible asset reached the results"
    );
    assert_eq!(ranked.len(), 1);

    // Soft-deleting is the library's trash: the eligible set follows it without a rebuild.
    c.set_trashed(&[far], true).expect("trash");
    let eligible = c.eligible_for_search(None).expect("eligible");
    assert!(!eligible.contains(&far), "a trashed asset stayed eligible");
    let ranked = snapshot.index.knn_eligible(&[1.0, 0.0], 3, &eligible);
    assert!(ranked.iter().all(|(id, _)| *id != far));
}

/// Several queries arriving at once on a cold cache share one load: every thread comes back
/// holding the very same snapshot, not four copies of the same table.
///
/// In a cache of its own (KANBAN R16): in the process's, the tests running beside this one
/// inserted their own snapshots while its threads were still opening their handles, and three of
/// those evict this one — the next thread then built a second, correctly, and the test failed
/// (1 run in 100 of the core catalog tests at 16 threads beside the engine suite).
#[test]
fn concurrent_misses_load_one_snapshot() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("busy.db");
    let mut c = catalog_on_disk(dir.path(), "busy.db");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    for name in ["a.png", "b.png", "c.png"] {
        let id = asset(&mut c, src, name, "image");
        c.upsert_embedding(id, "m", "image", None, None, &[1.0, 0.0])
            .expect("embed");
    }
    drop(c);
    let cache = SnapshotCache::private();

    let snapshots: Vec<std::sync::Arc<EmbeddingSnapshot>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let path = path.clone();
                let cache = &cache;
                s.spawn(move || {
                    let cat = Catalog::open(&path).expect("open");
                    cat.embedding_snapshot_in(cache, "m").expect("snapshot")
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("join"))
            .collect()
    });
    assert!(
        snapshots
            .windows(2)
            .all(|w| std::sync::Arc::ptr_eq(&w[0], &w[1])),
        "four concurrent misses built more than one snapshot"
    );
    assert_eq!(snapshots[0].len(), 3);
    // The process-wide cache is the same code over a shared set: this database becomes one key
    // in it.
    let cat = Catalog::open(&path).expect("open");
    cat.embedding_snapshot("m").expect("snapshot");
    assert!(resident_snapshot_count() >= 1);
}

/// Both retrievers answer out of the same hard-filter set: a trashed asset whose *name* matches the
/// query must not come back through BM25 while the vector side is excluding it.
#[test]
fn the_keyword_side_of_a_hybrid_search_honours_the_same_filter() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut c = catalog_on_disk(dir.path(), "hybrid.db");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let keep = asset(&mut c, src, "rock_keep.png", "image");
    let trashed = asset(&mut c, src, "rock_trashed.png", "image");
    c.upsert_embedding(keep, "m", "image", None, None, &[1.0, 0.0])
        .expect("keep");
    c.upsert_embedding(trashed, "m", "image", None, None, &[1.0, 0.0])
        .expect("trashed");

    let query = [1.0f32, 0.0];
    let spaces: Vec<(&str, &[f32])> = vec![("m", &query)];
    let hits = c.hybrid_search("rock", &spaces, None, 10).expect("search");
    assert!(hits.contains(&keep) && hits.contains(&trashed), "{hits:?}");

    c.set_trashed(&[trashed], true).expect("trash");
    let hits = c.hybrid_search("rock", &spaces, None, 10).expect("search");
    assert!(
        hits.contains(&keep),
        "the live asset stopped matching: {hits:?}"
    );
    assert!(
        !hits.contains(&trashed),
        "a trashed asset came back through the keyword side: {hits:?}"
    );

    // Same query, narrowed to images: a model named the same way matches the keywords and must
    // still be excluded, because the media filter applies to both retrievers.
    let model = asset(&mut c, src, "rock_model.fbx", "model_3d");
    c.upsert_embedding(model, "m", "image", None, None, &[1.0, 0.0])
        .expect("model");
    let images = c
        .media_type_id("image")
        .expect("lookup")
        .expect("image media type");
    let hits = c
        .hybrid_search("rock", &spaces, Some(images), 10)
        .expect("search");
    assert!(hits.contains(&keep), "{hits:?}");
    assert!(
        !hits.contains(&model),
        "a model reached an image-only search through the keyword side: {hits:?}"
    );
}

/// A read that opens its own transaction must join a [`CatalogReader::consistent`] one rather than
/// begin a second (bug sweep 1, item 1). `similar_page` ranked inside the library reader's
/// `consistent` and answered "The catalog query failed": on a cache miss the snapshot build issued
/// `BEGIN`, and SQLite refuses a transaction inside a transaction. A hit took no transaction, so
/// it failed only on the first query after an embedding write — the reason it looked unexplained.
/// `analysis_revision` had the same shape.
#[test]
fn a_read_with_its_own_transaction_joins_a_consistent_one() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut writer = catalog_on_disk(dir.path(), "joined.db");
    let src = writer
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let a = asset(&mut writer, src, "a.png", "image");
    writer
        .upsert_embedding(a, "m", "image", None, None, &[1.0, 0.0])
        .expect("a");
    let reader = Catalog::open_reader(&dir.path().join("joined.db")).expect("reader");

    // A miss — this database has never been loaded in the process — so the build runs.
    let (snapshot, revision) = reader
        .consistent(|r| (r.embedding_snapshot("m"), r.analysis_revision(a)))
        .expect("begin");
    assert_eq!(snapshot.expect("snapshot inside consistent").len(), 1);
    assert!(revision.expect("revision inside consistent").is_some());
    assert!(
        reader.conn().is_autocommit(),
        "a joined read ended or leaked the outer transaction"
    );

    // Joining means reading the outer snapshot: a write landing mid-read is not seen by it.
    let b = asset(&mut writer, src, "b.png", "image");
    let seen = reader
        .consistent(|r| {
            let before = r.embedding_snapshot("m").expect("snapshot").len();
            writer
                .upsert_embedding(b, "m", "image", None, None, &[0.0, 1.0])
                .expect("b");
            (before, r.embedding_snapshot("m").expect("snapshot").len())
        })
        .expect("begin");
    assert_eq!(seen, (1, 1), "a joined read straddled a write");
    assert_eq!(reader.embedding_snapshot("m").expect("after").len(), 2);
}

/// S9 (M12). Under a rebuild bound, a query inside the bound is answered from the snapshot it
/// already has although a vector was written since; the first query after the bound rebuilds.
/// Eligibility stays exact all along: an asset taken out of the library leaves the results at
/// once, stale vectors or not. Without a bound — the default — every write is seen by the next
/// query.
///
/// No wall-clock race (KANBAN R16): inside the bound it is an hour, which no write outlasts; then
/// the bound is cut to a millisecond, which the snapshot is already older than. (It was 400 ms
/// across a vector write, which a loaded machine can outlast.) And a cache of its own, as above.
#[test]
fn a_rebuild_bound_serves_the_last_snapshot_until_it_has_passed() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut c = catalog_on_disk(dir.path(), "catalog.db");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let a = asset(&mut c, src, "a.png", "image");
    let b = asset(&mut c, src, "b.png", "image");
    c.upsert_embedding(a, "m", "image", None, None, &[1.0, 0.0])
        .expect("a");
    let reader = Catalog::open_reader(&dir.path().join("catalog.db")).expect("reader");
    let cache = SnapshotCache::private();
    reader.bound_snapshot_rebuilds_in(&cache, std::time::Duration::from_secs(3600));

    let first = reader.embedding_snapshot_in(&cache, "m").expect("snapshot");
    assert_eq!(first.len(), 1);
    c.upsert_embedding(b, "m", "image", None, None, &[0.0, 1.0])
        .expect("b");
    let served = reader
        .embedding_snapshot_in(&cache, "m")
        .expect("inside the bound");
    assert!(
        std::sync::Arc::ptr_eq(&first, &served),
        "rebuilt inside the bound"
    );
    // Which assets may be returned is read fresh, not from the snapshot.
    c.conn
        .execute("UPDATE asset SET deleted_at = 1 WHERE id = ?1", params![a])
        .expect("trash");
    let eligible = reader.eligible_for_search(None).expect("eligible");
    assert!(
        served
            .index
            .knn_eligible(&[1.0, 0.0], 5, &eligible)
            .is_empty(),
        "a removed asset was ranked from a stale snapshot"
    );

    let bound = std::time::Duration::from_millis(1);
    std::thread::sleep(bound * 5);
    reader.bound_snapshot_rebuilds_in(&cache, bound);
    let after = reader
        .embedding_snapshot_in(&cache, "m")
        .expect("after the bound");
    assert_eq!(after.len(), 2, "the first query after the bound rebuilds");
    assert!(after.generation > first.generation);

    // Taken off: the next write is seen by the next query.
    reader.bound_snapshot_rebuilds_in(&cache, std::time::Duration::ZERO);
    let d = asset(&mut c, src, "d.png", "image");
    c.upsert_embedding(d, "m", "image", None, None, &[1.0, 1.0])
        .expect("d");
    assert_eq!(
        reader
            .embedding_snapshot_in(&cache, "m")
            .expect("fresh")
            .len(),
        3
    );
}
