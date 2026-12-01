//! KANBAN R13 (ADR-0043): a picture's and a clip's zero-shot tags are read off its stored vector.
//! What the catalog keeps true for that — the tag queues wait for the vector, only a current
//! vector of the asking model is handed out, and a vector that replaces another re-queues the tags
//! read off the old one.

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

/// A catalog holding a picture, a clip and a model, in that order.
fn library() -> (Catalog, [i64; 3]) {
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    c.record_crawl(
        src,
        None,
        &[
            crawl("wall.png", "image"),
            crawl("boom.wav", "audio"),
            crawl("rock.obj", "model_3d"),
        ],
    )
    .expect("crawl");
    let id = |name: &str| -> i64 {
        c.conn
            .query_row("SELECT id FROM asset WHERE name = ?1", [name], |r| r.get(0))
            .expect(name)
    };
    let ids = [id("wall.png"), id("boom.wav"), id("rock.obj")];
    (c, ids)
}

fn tags_dirty(c: &Catalog, id: i64) -> i64 {
    c.conn
        .query_row("SELECT tags_dirty FROM asset WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .expect("flag")
}

fn tags_done(c: &Catalog, id: i64) {
    c.conn
        .execute("UPDATE asset SET tags_dirty = 0 WHERE id = ?1", [id])
        .expect("done");
}

fn store(c: &mut Catalog, model: &str, id: i64, modality: &str, v: &[f32], retags: bool) {
    c.upsert_embeddings(
        model,
        &[EmbeddingRow {
            asset_id: id,
            modality,
            media_type_id: None,
            source_id: None,
            vector: v,
            retags,
        }],
    )
    .expect("store");
}

/// The queued ids, sorted: the queue's own order is the focus order's business.
fn ids(jobs: Vec<VisualEmbedJob>) -> Vec<i64> {
    let mut ids: Vec<i64> = jobs.into_iter().map(|j| j.asset_id).collect();
    ids.sort_unstable();
    ids
}

/// "A re-embed must re-tag": the zero-shot tags were read off the vector that is going.
#[test]
fn a_vector_that_replaces_another_requeues_the_tags_read_off_it() {
    let (mut c, [picture, ..]) = library();
    tags_done(&c, picture);

    store(&mut c, "a", picture, "image", &[1.0, 0.0], true);
    assert_eq!(
        tags_dirty(&c, picture),
        0,
        "a first vector replaced nothing"
    );
    store(&mut c, "a", picture, "image", &[1.0, 0.0], true);
    assert_eq!(
        tags_dirty(&c, picture),
        0,
        "the same vector again changes nothing"
    );

    store(&mut c, "a", picture, "image", &[0.0, 1.0], true);
    assert_eq!(
        tags_dirty(&c, picture),
        1,
        "new bytes' vector: the tags are stale"
    );

    tags_done(&c, picture);
    store(&mut c, "b", picture, "image", &[0.0, 1.0], true);
    assert_eq!(
        tags_dirty(&c, picture),
        1,
        "another model's vector: the tags are stale"
    );

    tags_done(&c, picture);
    store(&mut c, "b", picture, "image", &[0.6, 0.8], false);
    assert_eq!(
        tags_dirty(&c, picture),
        0,
        "a vector nothing reads tags off (a model's, or the tag stage's own) re-queues nothing"
    );
}

/// The tag queues hold a picture or a clip back while its embed stage still owes it a vector —
/// and only then: a model's tags never wait, an embed that failed is not owed, and with no
/// zero-shot the plain queue is unchanged.
#[test]
fn a_tag_queue_waits_for_the_vector_its_tags_are_read_off() {
    let (mut c, [picture, clip, model]) = library();
    let all = AppraiseScope::All;
    let tags = |c: &Catalog| ids(c.tag_queue_after_vectors(StageKey::Tags, 10, &all).unwrap());
    let audio = |c: &Catalog| {
        ids(c
            .tag_queue_after_vectors(StageKey::AudioTags, 10, &all)
            .unwrap())
    };

    assert_eq!(
        tags(&c),
        vec![model],
        "the picture waits; the model does not"
    );
    assert!(audio(&c).is_empty(), "the clip waits");
    assert_eq!(
        ids(c.assets_needing_tags_within(10, &all).unwrap()),
        vec![picture, model],
        "the plain queue — no zero-shot — waits for nothing"
    );

    store(&mut c, "siglip", picture, "image", &[1.0, 0.0], true);
    assert_eq!(tags(&c), vec![picture, model]);

    c.record_stage_failure(clip, StageKey::AudioEmbed, FailureKind::Unreadable, "no")
        .expect("fail");
    assert_eq!(
        audio(&c),
        vec![clip],
        "a clip its embed failed on is owed nothing"
    );
}

/// Only a current vector of the asking model is handed to the zero-shot: one whose bytes have
/// changed since (its `embedding_dirty` raised by the scan) is not, nor another model's.
#[test]
fn only_a_current_vector_of_the_asking_model_is_handed_out() {
    let (mut c, [picture, clip, _]) = library();
    store(&mut c, "siglip", picture, "image", &[1.0, 0.0], true);
    store(&mut c, "clap", clip, "audio", &[0.0, 1.0], true);

    let got = c.current_vectors("siglip", &[picture, clip]).expect("read");
    assert_eq!(got.len(), 1);
    assert_eq!(got[&picture], vec![1.0, 0.0], "read back bit for bit");
    assert!(c.current_vectors("other", &[picture]).unwrap().is_empty());

    c.conn
        .execute(
            "UPDATE asset SET embedding_dirty = 1 WHERE id = ?1",
            [picture],
        )
        .expect("stale");
    assert!(
        c.current_vectors("siglip", &[picture]).unwrap().is_empty(),
        "a stale vector was handed out"
    );
}
