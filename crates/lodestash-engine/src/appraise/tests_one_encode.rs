//! KANBAN R13 (ADR-0043): each picture and clip goes through its model once. Its zero-shot tags
//! are scored off the vector the embed stage stored — the encoder calls are counted with the
//! stand-in — and that vector is used only while it is current and of the tagger's own model.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use lodestash_core::catalog::{Catalog, CrawlRecord};

use super::testkit::{counting_clap, counting_siglip, write_wav, StubEmbedder};
use super::*;
use crate::changes::Origin;
use crate::config::AppConfig;
use crate::jobs::JobProgress;

const RED: [u8; 3] = [200, 40, 30];
const GREEN: [u8; 3] = [30, 190, 40];
const GREY: [u8; 3] = [90, 90, 90];

/// A library folder with its catalog.
struct Lib {
    dir: tempfile::TempDir,
    cat: Catalog,
    source: i64,
}

impl Lib {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let cat = Catalog::open_in_memory().expect("open");
        cat.seed_media_types().expect("seed");
        let source = cat
            .upsert_import_source("Lib", dir.path().to_str().expect("utf-8"), "folder")
            .expect("source");
        Self { dir, cat, source }
    }

    /// Index `name` the way a scan does; a later call with another `mtime` is a changed file.
    fn index(&mut self, name: &str, media_type: &str, mtime: i64) -> i64 {
        self.cat
            .record_crawl(
                self.source,
                None,
                &[CrawlRecord {
                    rel_path: name.into(),
                    name: name.into(),
                    media_type: media_type.into(),
                    size_bytes: mtime,
                    mtime,
                    workspace_rel: None,
                    content_hash: None,
                }],
            )
            .expect("crawl");
        self.id(name)
    }

    fn id(&self, name: &str) -> i64 {
        self.cat
            .entries_for_source(self.source)
            .expect("entries")
            .into_iter()
            .find(|a| a.rel_path == name)
            .map(|a| a.asset_id)
            .unwrap_or_else(|| panic!("{name} is not indexed"))
    }

    /// A 24×24 picture of one colour; `mtime` > 1 repaints a picture already indexed.
    fn picture(&mut self, name: &str, rgb: [u8; 3], mtime: i64) -> i64 {
        let [r, g, b] = rgb;
        image::RgbaImage::from_pixel(24, 24, image::Rgba([r, g, b, 255]))
            .save(self.dir.path().join(name))
            .expect("png");
        self.index(name, "image", mtime)
    }

    fn clip(&mut self, name: &str) -> i64 {
        write_wav(&self.dir.path().join(name));
        self.index(name, "audio", 1)
    }

    /// One ✦ Identify kick with these two towers (no tagger model: the filename tagger).
    fn kick(&mut self, visual: &Arc<StubEmbedder>, audio: &Arc<StubEmbedder>) {
        let cache = self.dir.path().join("cache");
        let config = AppConfig::default();
        let (progress, graph_due) = (JobProgress::default(), AtomicBool::new(false));
        let env = Env {
            workspace_dir: None,
            cache_dir: Some(&cache),
            config: &config,
            embedder: Some(visual.clone()),
            audio_embedder: Some(audio.clone()),
            progress: &progress,
            graph_due: &graph_due,
            ctl: PassCtl::NONE,
        };
        run(
            &mut self.cat,
            &AppraisePlan::kick(Scope::All, Origin::User),
            &env,
            None,
        );
    }

    /// The `(value, model_id)` of each tag `source` holds on `id`.
    fn tags(&self, id: i64, source: &str) -> Vec<(String, Option<String>)> {
        self.cat
            .asset_tag_rows(id)
            .expect("tags")
            .into_iter()
            .filter(|t| t.source == source)
            .map(|t| (t.value, t.model_id))
            .collect()
    }

    fn vector(&self, model: &str, id: i64) -> Option<Vec<f32>> {
        self.cat
            .current_vectors(model, &[id])
            .expect("vectors")
            .remove(&id)
    }
}

const PICTURE_SOURCE: &str = "ai:siglip-zeroshot";
const CLIP_SOURCE: &str = "ai:clap-zeroshot";

fn images(e: &StubEmbedder) -> usize {
    e.images.load(Ordering::SeqCst)
}

fn clips(e: &StubEmbedder) -> usize {
    e.clips.load(Ordering::SeqCst)
}

/// The card's measure: one pass through its model per picture and per clip, for the vector and
/// the tags together. Before R13 it was two of each — the vector, then the zero-shot tags on a
/// second encode of a 384 px preview, and a second decode and pass for every clip.
#[test]
fn each_picture_and_clip_goes_through_its_model_once_per_pass() {
    let mut lib = Lib::new();
    let pictures = [
        lib.picture("wall.png", RED, 1),
        lib.picture("lawn.png", GREEN, 1),
        lib.picture("plank.png", GREY, 1),
    ];
    let sounds = [lib.clip("boom.wav"), lib.clip("bang.wav")];
    let (visual, audio) = (counting_siglip("vis"), counting_clap("aud", "explosion"));

    lib.kick(&visual, &audio);

    assert_eq!(images(&visual), 3, "a picture went through the model twice");
    assert_eq!(clips(&audio), 2, "a clip went through the model twice");
    for (id, word) in pictures.into_iter().zip(["brick", "grass", "wood"]) {
        assert!(lib.vector("vis", id).is_some(), "{word}: no vector");
        assert_eq!(
            lib.tags(id, PICTURE_SOURCE),
            vec![(word.to_string(), Some("vis-zeroshot".to_string()))],
            "the zero-shot read the stored vector"
        );
    }
    for id in sounds {
        assert!(lib.vector("aud", id).is_some());
        assert_eq!(
            lib.tags(id, CLIP_SOURCE),
            vec![("explosion".to_string(), Some("aud-zeroshot".to_string()))]
        );
    }
    assert!(
        lib.cat.assets_needing_tags(10).expect("queue").is_empty()
            && lib
                .cat
                .audio_assets_needing_tags(10)
                .expect("queue")
                .is_empty(),
        "every picture and clip was tagged in the one pass"
    );
}

/// Scoring the stored vector is the same arithmetic as scoring a fresh encode of the same input:
/// the vector reads back bit for bit, and so do the tags.
#[test]
fn zero_shot_off_the_stored_vector_equals_zero_shot_off_a_fresh_encode() {
    let mut lib = Lib::new();
    let id = lib.picture("wall.png", RED, 1);
    let emb = counting_siglip("vis");
    let (jobs, albedo) = visual_embed_batch(&lib.cat, 8, &Scope::All);
    let done = compute_visual_embeddings(jobs, &albedo, emb.as_ref(), None, None);
    store_embeddings(&mut lib.cat, "vis", &done);

    let zs = lodestash_ai::image_tags::ImageZeroShot::new(emb.clone(), &[]).expect("zero-shot");
    let job = tag_batch(&lib.cat, 8, &Scope::All, true).remove(0);
    let stored = stored_picture_vectors(&lib.cat, "vis", std::slice::from_ref(&job));
    let source = lib.dir.path().join("wall.png");
    let before = images(&emb);

    let (from_stored, kept) = picture_zero_shot(&zs, &job, &stored, Some(&source));
    assert_eq!(images(&emb), before, "the stored vector was not used");
    assert!(kept.is_none(), "nothing new to keep");

    let (fresh_tags, fresh) = picture_zero_shot(&zs, &job, &StoredVectors::new(), Some(&source));
    assert_eq!(images(&emb), before + 1);
    assert_eq!(from_stored, fresh_tags);
    assert_eq!(from_stored[0].value, "brick");
    assert_eq!(
        fresh.expect("a fresh encode is kept").vector,
        stored[&id],
        "the embed stage and the zero-shot encode the same input the same way"
    );
}

/// A vector its bytes have moved away from is never scored: the repainted picture waits for its
/// new vector, then is tagged off it — one encode for the change.
#[test]
fn a_stale_vector_is_never_used_for_tags() {
    let mut lib = Lib::new();
    let id = lib.picture("wall.png", RED, 1);
    let (visual, audio) = (counting_siglip("vis"), counting_clap("aud", "explosion"));
    lib.kick(&visual, &audio);
    assert_eq!(lib.tags(id, PICTURE_SOURCE)[0].0, "brick");

    lib.picture("wall.png", GREEN, 2); // repainted: the scan raises both flags
    assert!(
        lib.vector("vis", id).is_none(),
        "the red vector is still handed out"
    );
    assert!(
        tag_batch(&lib.cat, 8, &Scope::All, true).is_empty(),
        "the picture did not wait for its new vector"
    );
    assert_eq!(tag_batch(&lib.cat, 8, &Scope::All, false).len(), 1);

    lib.kick(&visual, &audio);
    assert_eq!(
        images(&visual),
        2,
        "one encode for the first look, one for the change"
    );
    assert_eq!(
        lib.tags(id, PICTURE_SOURCE),
        vec![("grass".to_string(), Some("vis-zeroshot".to_string()))],
        "tagged off the stale red vector"
    );
}

/// A model change re-does both — with one encode. Asked about again under a new model, an asset
/// whose only vector is the old model's is encoded once by the new one: the vector is stored, and
/// the tags read off it carry the new model.
#[test]
fn a_model_change_redoes_both_with_one_encode() {
    let mut lib = Lib::new();
    let picture = lib.picture("wall.png", RED, 1);
    let clip = lib.clip("boom.wav");
    lib.kick(
        &counting_siglip("vis-a"),
        &counting_clap("aud-a", "explosion"),
    );
    assert!(lib.vector("vis-a", picture).is_some());

    lib.cat.mark_for_identify(picture).expect("flag");
    lib.cat.mark_for_identify(clip).expect("flag");
    let (visual, audio) = (counting_siglip("vis-b"), counting_clap("aud-b", "thunder"));
    lib.kick(&visual, &audio);

    assert_eq!((images(&visual), clips(&audio)), (1, 1), "one encode each");
    assert!(
        lib.vector("vis-b", picture).is_some(),
        "the new model's vector"
    );
    assert!(lib.vector("aud-b", clip).is_some());
    assert_eq!(
        lib.tags(picture, PICTURE_SOURCE),
        vec![("brick".to_string(), Some("vis-b-zeroshot".to_string()))]
    );
    assert_eq!(
        lib.tags(clip, CLIP_SOURCE),
        vec![("thunder".to_string(), Some("aud-b-zeroshot".to_string()))],
        "the old model's tags stayed"
    );
}

/// The other way a model change arrives: new bytes embedded by the new model. Its vector replaces
/// the old model's, and the tags follow it — the old model's are never scored again.
#[test]
fn a_vector_of_the_new_model_retags_what_the_old_one_tagged() {
    let mut lib = Lib::new();
    let picture = lib.picture("wall.png", RED, 1);
    lib.kick(
        &counting_siglip("vis-a"),
        &counting_clap("aud", "explosion"),
    );
    lib.picture("wall.png", GREEN, 2);
    let visual = counting_siglip("vis-b");
    lib.kick(&visual, &counting_clap("aud", "explosion"));
    assert_eq!(images(&visual), 1);
    assert_eq!(
        lib.tags(picture, PICTURE_SOURCE),
        vec![("grass".to_string(), Some("vis-b-zeroshot".to_string()))]
    );
}
