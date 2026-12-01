//! KANBAN R15 (ADR-0044): a model change, or a first model install, re-queues the library. What
//! the catalog keeps true for that — the walk raises only the pipeline's flags, only for the space
//! whose model changed, a window at a time; a person's and an agent's tags are never touched; a
//! vector of the new model replaces the old one's; and the re-index mark ends when the space owes
//! nothing.

use super::*;

fn crawl(rel: &str, media_type: &str) -> CrawlRecord {
    CrawlRecord {
        rel_path: rel.into(),
        name: rel.into(),
        media_type: media_type.into(),
        size_bytes: 1,
        mtime: 1,
        workspace_rel: None,
        content_hash: None,
    }
}

/// A catalog holding `files`, every flag lowered — a library long finished — with their ids in
/// order.
fn library(files: &[(&str, &str)]) -> (Catalog, Vec<i64>) {
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let records: Vec<CrawlRecord> = files.iter().map(|(n, m)| crawl(n, m)).collect();
    c.record_crawl(src, None, &records).expect("crawl");
    c.conn
        .execute("UPDATE asset SET embedding_dirty = 0, tags_dirty = 0", [])
        .expect("finished");
    let ids = files
        .iter()
        .map(|(name, _)| {
            c.conn
                .query_row("SELECT id FROM asset WHERE name = ?1", [name], |r| r.get(0))
                .expect(name)
        })
        .collect();
    (c, ids)
}

fn flags(c: &Catalog, id: i64) -> (i64, i64) {
    c.conn
        .query_row(
            "SELECT embedding_dirty, tags_dirty FROM asset WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("flags")
}

/// A vector of `model` for `id`, written as a finished appraisal leaves it.
fn vector(c: &Catalog, id: i64, model: &str, modality: &str) {
    c.conn
        .execute(
            "INSERT INTO asset_embedding
                (asset_id, model_id, modality, dim, embedding, created_at)
             VALUES (?1, ?2, ?3, 2, ?4, 0)",
            params![id, model, modality, encode_vector(&[1.0, 0.0])],
        )
        .expect("vector");
}

/// A tag row of `source` (and `model`) on `id`.
fn tag(c: &Catalog, id: i64, name: &str, source: &str, model: Option<&str>) {
    c.conn
        .execute(
            "INSERT OR IGNORE INTO tag (name, norm_name, namespace) VALUES (?1, ?1, 'subject')",
            [name],
        )
        .expect("tag");
    c.conn
        .execute(
            "INSERT INTO asset_tag (asset_id, tag_id, source, confidence, model_id, created_at)
             SELECT ?1, id, ?2, NULL, ?3, 0 FROM tag WHERE norm_name = ?4",
            params![id, source, model, name],
        )
        .expect("asset_tag");
}

fn tag_rows(c: &Catalog) -> Vec<(i64, i64, String, Option<String>)> {
    let mut stmt = c
        .conn
        .prepare("SELECT asset_id, tag_id, source, model_id FROM asset_tag ORDER BY 1, 2, 3")
        .expect("prep");
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .expect("rows");
    rows.map(|r| r.expect("row")).collect()
}

const SIGLIP_ZS: ZeroShotOf<'static> = ZeroShotOf {
    source: "ai:siglip-zeroshot",
    model_id: "siglip-new-zeroshot",
};

fn visual(model_id: &str) -> SpaceModel<'_> {
    SpaceModel {
        space: ModelSpace::Visual,
        model_id,
        zero_shot: Some(SIGLIP_ZS),
    }
}

/// The whole library in one call, as the lane would in several.
fn walk(c: &mut Catalog, now: &SpaceModel<'_>) -> Requeued {
    let last = c.last_asset_id().expect("last");
    c.requeue_window(now, 0, last).expect("window")
}

/// A model id change re-queues every asset of its space — pictures, models, materials, and one in
/// the Trash (so it is re-done if it comes back) — whose vector is the old model's or missing, and
/// nothing of the other space.
#[test]
fn a_model_change_requeues_every_vector_of_its_space_and_no_other() {
    let (mut c, ids) = library(&[
        ("wall.png", "image"),
        ("rock.obj", "model_3d"),
        ("stone.mat", "material"),
        ("boom.wav", "audio"),
        ("done.png", "texture"),
        ("trashed.png", "image"),
    ]);
    let [wall, rock, stone, boom, done, trashed] = ids[..] else {
        unreachable!()
    };
    vector(&c, wall, "siglip-old", "image");
    vector(&c, rock, "siglip-old", "model_3d");
    // `stone` has no vector at all, and its flag is down: "missing" is re-queued too.
    vector(&c, boom, "clap", "audio");
    vector(&c, done, "siglip-new", "image");
    tag(&c, done, "wall", SIGLIP_ZS.source, Some(SIGLIP_ZS.model_id));
    vector(&c, trashed, "siglip-old", "image");
    c.conn
        .execute("UPDATE asset SET deleted_at = 1 WHERE id = ?1", [trashed])
        .expect("trashed");

    let got = walk(&mut c, &visual("siglip-new"));
    assert_eq!(got.vectors, 4, "{got:?}");
    for id in [wall, rock, stone, trashed] {
        assert_eq!(
            flags(&c, id).0,
            1,
            "asset {id} was not re-queued for a vector"
        );
    }
    assert_eq!(
        flags(&c, boom),
        (0, 0),
        "the audio space's model did not change"
    );
    assert_eq!(
        flags(&c, done),
        (0, 0),
        "a current vector and current tags are not re-queued"
    );
    // The old vectors stay until they are replaced.
    let old: i64 = c
        .conn
        .query_row(
            "SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'siglip-old'",
            [],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(old, 3);

    // The same model again finds nothing: the walk is idempotent.
    assert_eq!(walk(&mut c, &visual("siglip-new")), Requeued::default());
}

/// A first SigLIP install over a library tagged by file name: every picture whose tags hold no
/// zero-shot of the installed model is re-queued for tags — and only pictures (a model's and a
/// material's tags are the captioning tagger's, ADR-0043), and not a clip.
#[test]
fn a_first_zero_shot_requeues_pictures_tagged_by_name_alone() {
    let (mut c, ids) = library(&[
        ("by_name.png", "image"),
        ("old_zs.png", "sprite"),
        ("current.png", "texture"),
        ("rock.obj", "model_3d"),
        ("boom.wav", "audio"),
    ]);
    let [by_name, old_zs, current, rock, boom] = ids[..] else {
        unreachable!()
    };
    tag(&c, by_name, "wall", "ai:filename", Some("filename-stub-v1"));
    tag(
        &c,
        old_zs,
        "wall",
        SIGLIP_ZS.source,
        Some("siglip-old-zeroshot"),
    );
    tag(
        &c,
        current,
        "wall",
        SIGLIP_ZS.source,
        Some(SIGLIP_ZS.model_id),
    );
    tag(&c, rock, "rock", "ai:filename", Some("filename-stub-v1"));
    tag(&c, boom, "boom", "ai:clap-zeroshot", Some("clap-zeroshot"));

    let got = walk(&mut c, &visual("siglip-new"));
    assert_eq!(got.tags, 2, "{got:?}");
    assert_eq!(flags(&c, by_name).1, 1, "tagged by name alone");
    assert_eq!(flags(&c, old_zs).1, 1, "another model's zero-shot tags");
    assert_eq!(flags(&c, current).1, 0, "the installed model's own tags");
    assert_eq!(flags(&c, rock).1, 0, "a model is not zero-shot tagged");
    assert_eq!(flags(&c, boom).1, 0, "a clip is the audio space's");

    // With no zero-shot (an embedder that cannot read pictures), no tag is re-queued.
    let (mut c, ids) = library(&[("by_name.png", "image")]);
    let none = SpaceModel {
        zero_shot: None,
        ..visual("siglip-new")
    };
    assert_eq!(walk(&mut c, &none).tags, 0);
    assert_eq!(flags(&c, ids[0]).1, 0);
}

/// The walk raises two flags and writes nothing else: no tag row — a person's, an agent's or a
/// tagger's — is added, changed or removed, and no vector, status or `updated_at` moves.
#[test]
fn the_requeue_never_touches_a_tag_or_anything_but_the_flags() {
    let (mut c, ids) = library(&[("wall.png", "image"), ("boom.wav", "audio")]);
    let [wall, boom] = ids[..] else {
        unreachable!()
    };
    vector(&c, wall, "siglip-old", "image");
    vector(&c, boom, "clap-old", "audio");
    tag(&c, wall, "mine", "manual", None);
    tag(&c, wall, "agents", "ai:codex", Some("gpt"));
    tag(&c, wall, "wall", "ai:filename", Some("filename-stub-v1"));
    tag(
        &c,
        wall,
        "brick",
        SIGLIP_ZS.source,
        Some("siglip-old-zeroshot"),
    );
    tag(&c, boom, "theirs", "ai:claude-desktop", None);
    c.conn
        .execute("UPDATE asset SET status = 'identified', updated_at = 7", [])
        .expect("identified");
    let before = tag_rows(&c);

    walk(&mut c, &visual("siglip-new"));
    let audio = SpaceModel {
        space: ModelSpace::Audio,
        model_id: "clap-new",
        zero_shot: Some(ZeroShotOf {
            source: "ai:clap-zeroshot",
            model_id: "clap-new-zeroshot",
        }),
    };
    walk(&mut c, &audio);

    assert_eq!(tag_rows(&c), before, "a tag row moved");
    assert_eq!(flags(&c, wall), (1, 1));
    assert_eq!(flags(&c, boom), (1, 1));
    let untouched: i64 = c
        .conn
        .query_row(
            "SELECT COUNT(*) FROM asset WHERE status = 'identified' AND updated_at = 7",
            [],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(untouched, 2, "the walk wrote more than the two flags");
    let vectors: i64 = c
        .conn
        .query_row("SELECT COUNT(*) FROM asset_embedding", [], |r| r.get(0))
        .expect("count");
    assert_eq!(vectors, 2, "the walk wrote a vector");
}

/// The walk is batched: one window takes only its ids, so a library is many short transactions
/// rather than one that holds the writer.
#[test]
fn the_requeue_takes_one_window_of_ids_at_a_time() {
    let names: Vec<String> = (0..12).map(|i| format!("p{i:02}.png")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "image")).collect();
    let (mut c, ids) = library(&files);
    for id in &ids {
        vector(&c, *id, "siglip-old", "image");
    }
    let now = visual("siglip-new");
    let cut = ids[4];
    let first = c.requeue_window(&now, 0, cut).expect("window");
    assert_eq!(first.vectors, 5);
    assert!(
        ids.iter()
            .filter(|id| **id > cut)
            .all(|id| flags(&c, *id).0 == 0),
        "the window reached past its last id"
    );
    let rest = c
        .requeue_window(&now, cut, c.last_asset_id().expect("last"))
        .expect("window");
    assert_eq!(rest.vectors, 7);
    assert!(ids.iter().all(|id| flags(&c, *id).0 == 1));
}

/// A vector of the new model replaces the old model's in its space — deleted in the same
/// transaction, the old model's generation moved — and leaves the other space's alone.
#[test]
fn a_vector_of_the_new_model_replaces_the_old_ones_in_its_space_only() {
    let (mut c, ids) = library(&[("wall.png", "image"), ("boom.wav", "audio")]);
    let [wall, boom] = ids[..] else {
        unreachable!()
    };
    vector(&c, wall, "siglip-old", "image");
    vector(&c, boom, "clap", "audio");
    c.conn
        .execute(
            "INSERT INTO embedding_generation (model_id, generation, updated_at)
             VALUES ('siglip-old', 4, 0)",
            [],
        )
        .expect("generation");
    let generation = |c: &Catalog, m: &str| -> i64 {
        c.conn
            .query_row(
                "SELECT generation FROM embedding_generation WHERE model_id = ?1",
                [m],
                |r| r.get(0),
            )
            .expect("generation")
    };

    c.upsert_embeddings(
        "siglip-new",
        &[EmbeddingRow {
            asset_id: wall,
            modality: "image",
            media_type_id: None,
            source_id: None,
            vector: &[0.0, 1.0],
            retags: true,
        }],
    )
    .expect("store");
    let models = |c: &Catalog, id: i64| -> Vec<String> {
        let mut stmt = c
            .conn
            .prepare("SELECT model_id FROM asset_embedding WHERE asset_id = ?1 ORDER BY 1")
            .expect("prep");
        let rows = stmt.query_map([id], |r| r.get(0)).expect("rows");
        rows.map(|r| r.expect("row")).collect()
    };
    assert_eq!(models(&c, wall), vec!["siglip-new".to_string()]);
    assert_eq!(models(&c, boom), vec!["clap".to_string()]);
    assert_eq!(
        generation(&c, "siglip-old"),
        5,
        "a snapshot of the old model could still serve the vector"
    );
    assert_eq!(flags(&c, wall).1, 1, "the new vector re-queues its tags");
}

/// The re-index mark: set by a window that raised something, reported with what the space still
/// owes, and ended — by the lane — once it owes nothing. A model's own tags are not the space's
/// (the captioning tagger's), and a failed asset is not owed.
#[test]
fn the_reindex_mark_lasts_while_the_space_owes_something() {
    let (mut c, ids) = library(&[
        ("wall.png", "image"),
        ("rock.obj", "model_3d"),
        ("bad.png", "image"),
    ]);
    let [wall, rock, bad] = ids[..] else {
        unreachable!()
    };
    assert_eq!(c.requeued_for(ModelSpace::Visual).expect("read"), None);
    // Everything current: the walk raises nothing, and that is no re-index.
    for id in [wall, rock, bad] {
        vector(&c, id, "siglip-new", "image");
    }
    tag(&c, wall, "wall", SIGLIP_ZS.source, Some(SIGLIP_ZS.model_id));
    tag(&c, bad, "wall", SIGLIP_ZS.source, Some(SIGLIP_ZS.model_id));
    assert_eq!(walk(&mut c, &visual("siglip-new")), Requeued::default());
    c.finish_requeue(ModelSpace::Visual, "siglip-new")
        .expect("finish");
    assert_eq!(
        c.requeued_for(ModelSpace::Visual).expect("read").as_deref(),
        Some("siglip-new")
    );
    assert_eq!(
        c.reindexing(ModelSpace::Visual).expect("read"),
        None,
        "a walk that raised nothing is no re-index"
    );

    // A newer model: the window that raises something marks the re-index, in its transaction.
    c.record_stage_failure(bad, StageKey::VisualEmbed, FailureKind::Unreadable, "bad")
        .expect("failure");
    let got = walk(&mut c, &visual("siglip-newer"));
    assert_eq!(got.vectors, 3);
    assert_eq!(
        c.reindexing(ModelSpace::Visual).expect("read").as_deref(),
        Some("siglip-newer")
    );
    // Owed: `wall` (vector and tags) and `rock` (vector). Not `bad` (its embed failed), and not
    // `rock`'s tags (a model's are the captioning tagger's).
    c.conn
        .execute("UPDATE asset SET tags_dirty = 1 WHERE id = ?1", [rock])
        .expect("rock's tags");
    assert_eq!(c.space_owed(ModelSpace::Visual).expect("owed"), 2);
    assert_eq!(c.space_owed(ModelSpace::Audio).expect("owed"), 0);
    assert!(!c.end_reindex_if_done(ModelSpace::Visual).expect("end"));
    c.conn
        .execute("UPDATE asset SET embedding_dirty = 0 WHERE id = ?1", [rock])
        .expect("rock done");
    assert_eq!(c.space_owed(ModelSpace::Visual).expect("owed"), 1);
    assert!(!c.end_reindex_if_done(ModelSpace::Visual).expect("end"));

    c.conn
        .execute(
            "UPDATE asset SET embedding_dirty = 0, tags_dirty = 0 WHERE id = ?1",
            [wall],
        )
        .expect("done");
    assert_eq!(c.space_owed(ModelSpace::Visual).expect("owed"), 0);
    assert!(c.end_reindex_if_done(ModelSpace::Visual).expect("end"));
    assert_eq!(c.reindexing(ModelSpace::Visual).expect("read"), None);
    assert!(
        !c.end_reindex_if_done(ModelSpace::Visual).expect("end"),
        "nothing left to end"
    );
}
