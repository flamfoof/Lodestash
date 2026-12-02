//! A failed stage is recorded, not finished (v2 P8; review R8, B6, B9; ADR-0028).
//!
//! Each test reproduces what the review found — work that could not be done recorded as done,
//! and what was already known deleted with it — through the real writer over real files, and
//! reads the result back through a separate read-only connection. Embedders are stand-ins; each
//! engine lives in its own temp dir.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lodestash_core::catalog::{Catalog, CatalogReader, CrawlRecord, HydratedAsset, StageFailure};

use crate::appraise::testkit::{counting_siglip, CLAP_SOURCE, OBJ_TRIANGLES};
use crate::appraise::testkit::{stub_clap, stub_siglip, write_obj, write_png, write_wav};
use crate::appraise::{Models, SharedEmbedder};
use crate::types::PersistBatch;
use crate::writer::Op;
use crate::{Engine, EngineConfig, EngineStatus};

fn start(root: &Path, models: Models) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let engine = Engine::start_with(cfg.clone(), models);
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    (engine, cfg)
}

/// Another engine on the same catalog, once the one before has let go of it. The old writer
/// closes the catalog a moment after its engine is dropped; four seconds is the bound.
fn restart(cfg: &EngineConfig, models: impl Fn() -> Models) -> Engine {
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        let engine = Engine::start_with(cfg.clone(), models());
        match engine.wait_settled(crate::START_UP_BOUND) {
            EngineStatus::Ready => return engine,
            other if std::time::Instant::now() >= deadline => {
                panic!("the catalog was never released: {other:?}")
            }
            _ => std::thread::sleep(Duration::from_millis(25)),
        }
    }
}

fn lib(root: &Path) -> PathBuf {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).expect("lib");
    lib
}

/// Record a crawl of `files` — `(name, media type, size)`. A different size is a changed file.
fn scan(engine: &Engine, root: &Path, files: &[(&str, &str, i64)]) {
    let records = files
        .iter()
        .map(|(name, media_type, size)| CrawlRecord {
            rel_path: (*name).into(),
            name: (*name).into(),
            media_type: (*media_type).into(),
            size_bytes: *size,
            mtime: 1,
            workspace_rel: None,
            content_hash: None,
        })
        .collect();
    engine
        .writer()
        .run(Op::PersistScan {
            batches: vec![PersistBatch {
                root: root.join("lib").to_string_lossy().into_owned(),
                name: "lib".into(),
                excludes_json: None,
                records,
            }],
            packs: Vec::new(),
        })
        .expect("scan");
}

fn reader(cfg: &EngineConfig) -> CatalogReader {
    Catalog::open_reader(&cfg.catalog).expect("reader")
}

fn asset(cfg: &EngineConfig, name: &str) -> HydratedAsset {
    let r = reader(cfg);
    let source = r.source_infos().expect("sources")[0].id;
    r.entries_for_source(source)
        .expect("entries")
        .into_iter()
        .find(|a| a.rel_path == name)
        .unwrap_or_else(|| panic!("{name} is not in the catalog"))
}

fn failures(cfg: &EngineConfig, asset_id: i64) -> Vec<StageFailure> {
    reader(cfg).stage_failures_of(asset_id).expect("failures")
}

/// The one failure `asset_id` has for `stage`.
fn failure(cfg: &EngineConfig, asset_id: i64, stage: &str) -> StageFailure {
    let all = failures(cfg, asset_id);
    all.iter()
        .find(|f| f.stage == stage)
        .cloned()
        .unwrap_or_else(|| panic!("no {stage} failure is recorded: {all:?}"))
}

fn tags(cfg: &EngineConfig, asset_id: i64) -> Vec<(String, String)> {
    reader(cfg)
        .asset_tag_rows(asset_id)
        .expect("tags")
        .into_iter()
        .map(|t| (t.source, t.value))
        .collect()
}

fn identify_all(engine: &Engine) {
    crate::testkit::identify_all(engine).expect("identify all");
}

fn idle(engine: &Engine) {
    engine.writer().run(Op::IdleTurn).expect("an idle turn");
}

/// Review B6 / R8. A picture whose file is gone by the time the embed stage reaches it was
/// stored as a **zero vector** with its queue flag cleared: recorded as embedded, and promotable.
/// It is recorded as failed instead — once, not once per pass — it survives a restart, and the
/// person's retry runs it again.
#[test]
fn a_file_that_cannot_be_read_is_recorded_as_failed_not_embedded_as_nothing() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), Models::fixed(Some(stub_siglip()), None));
    let file = lib(dir.path()).join("wall.png");
    write_png(&file);
    scan(&engine, dir.path(), &[("wall.png", "image", 1)]);
    let id = asset(&cfg, "wall.png").asset_id;
    std::fs::remove_file(&file).expect("the file goes away");

    identify_all(&engine);

    assert_eq!(
        reader(&cfg).embedding_of(id).expect("embedding"),
        None,
        "a file nobody could read has an embedding"
    );
    let f = failure(&cfg, id, "visual_embed");
    assert_eq!(f.kind, "unreachable", "{f:?}");
    assert!(
        f.reason.contains("wall.png"),
        "the reason names the file: {f:?}"
    );
    assert!(f.failed_at > 0);
    assert_ne!(asset(&cfg, "wall.png").status, "identified");

    // Not retried for ever: two more passes make no further attempt.
    identify_all(&engine);
    idle(&engine);
    assert_eq!(failure(&cfg, id, "visual_embed").attempts, 1);

    // A restart loses nothing: the failure is still there, and still out of the queue.
    drop(engine);
    let engine = restart(&cfg, || Models::fixed(Some(stub_siglip()), None));
    identify_all(&engine);
    assert_eq!(failure(&cfg, id, "visual_embed").attempts, 1);

    // The file is back; the person retries; the next pass does the work.
    write_png(&file);
    let retried = engine
        .writer()
        .run(Op::RetryStageFailures {
            ids: Some(vec![id]),
            stage: None,
        })
        .expect("retry");
    assert!(retried.changed >= 1);
    identify_all(&engine);
    assert!(failures(&cfg, id).is_empty(), "{:?}", failures(&cfg, id));
    let (_, vector) = reader(&cfg)
        .embedding_of(id)
        .expect("embedding")
        .expect("embedded after the retry");
    assert!(vector.iter().any(|x| *x != 0.0));
}

/// Review B6. "Unplug a drive during a drain and the work is recorded as finished." With the
/// whole library folder gone, every stage records `unreachable` — and when the folder is seen
/// again those failures go without anyone asking, and the next pass does the work.
#[test]
fn an_unplugged_library_is_unreachable_and_is_tried_again_when_it_comes_back() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), Models::fixed(Some(stub_siglip()), None));
    let folder = lib(dir.path());
    write_png(&folder.join("wall.png"));
    scan(&engine, dir.path(), &[("wall.png", "image", 1)]);
    let id = asset(&cfg, "wall.png").asset_id;
    std::fs::remove_dir_all(&folder).expect("unplug");
    engine
        .writer()
        .run(Op::RefreshSourceHealth)
        .expect("health");

    identify_all(&engine);

    let stages: Vec<(String, String)> = failures(&cfg, id)
        .into_iter()
        .map(|f| (f.stage, f.kind))
        .collect();
    for stage in ["metrics", "visual_embed"] {
        assert!(
            stages.contains(&(stage.to_string(), "unreachable".to_string())),
            "{stage} did not record the unplugged library: {stages:?}"
        );
    }
    assert_eq!(reader(&cfg).embedding_of(id).expect("embedding"), None);
    assert_eq!(
        asset(&cfg, "wall.png").status,
        "discovered",
        "an asset nobody could measure was promoted"
    );

    // Plugged back in.
    write_png(&lib(dir.path()).join("wall.png"));
    engine
        .writer()
        .run(Op::RefreshSourceHealth)
        .expect("health");
    assert!(failures(&cfg, id).is_empty(), "{:?}", failures(&cfg, id));
    identify_all(&engine);
    assert!(reader(&cfg).embedding_of(id).expect("embedding").is_some());
    assert_eq!(asset(&cfg, "wall.png").metrics.width_px, Some(16));
}

/// Review R8. An unreadable clip became an *empty tag set*, written over the audio producer's
/// earlier tags: asking again about a clip that had gone bad deleted what was known about it.
#[test]
fn a_clip_that_becomes_unreadable_keeps_the_tags_it_had() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(
        dir.path(),
        Models::fixed(None, Some(stub_clap("explosion"))),
    );
    let file = lib(dir.path()).join("boom.wav");
    write_wav(&file);
    scan(&engine, dir.path(), &[("boom.wav", "audio", 1)]);
    identify_all(&engine);
    let id = asset(&cfg, "boom.wav").asset_id;
    let tagged = vec![(CLAP_SOURCE.to_string(), "explosion".to_string())];
    assert_eq!(tags(&cfg, id), tagged);

    // The file is still there and no longer a sound.
    std::fs::write(&file, b"not a wav any more").expect("corrupt");
    scan(&engine, dir.path(), &[("boom.wav", "audio", 2)]);
    identify_all(&engine);

    assert_eq!(tags(&cfg, id), tagged, "the clip lost its tags");
    let f = failure(&cfg, id, "audio_tags");
    assert_eq!(f.kind, "unreadable", "{f:?}");
    assert_eq!(failure(&cfg, id, "audio_embed").kind, "unreadable");
}

const TEXTURE_GUID: &str = "dddddddddddddddddddddddddddddddd";

fn meta(path: &Path, guid: &str) {
    let mut name = path.as_os_str().to_owned();
    name.push(".meta");
    std::fs::write(name, format!("fileFormatVersion: 2\nguid: {guid}\n")).expect("meta");
}

/// Review R8. A material that could not be read was "a material with no textures": its edges
/// were deleted and the scan recorded as done.
#[test]
fn a_material_that_becomes_unreadable_keeps_its_texture_edges() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), Models::fixed(None, None));
    let folder = lib(dir.path());
    write_png(&folder.join("rust.png"));
    meta(&folder.join("rust.png"), TEXTURE_GUID);
    let mat = folder.join("rust.mat");
    std::fs::write(
        &mat,
        format!(
            "Material:\n  m_SavedProperties:\n    m_TexEnvs:\n    - _MainTex:\n        \
             m_Texture: {{fileID: 2800000, guid: {TEXTURE_GUID}, type: 3}}\n"
        ),
    )
    .expect("mat");
    meta(&mat, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    scan(
        &engine,
        dir.path(),
        &[("rust.png", "texture", 1), ("rust.mat", "material", 1)],
    );
    idle(&engine);
    idle(&engine);
    let id = asset(&cfg, "rust.mat").asset_id;
    let texture = asset(&cfg, "rust.png").asset_id;
    let uses = |cfg: &EngineConfig| -> Vec<Option<i64>> {
        reader(cfg)
            .related_assets(id)
            .expect("links")
            .into_iter()
            .filter(|r| r.outbound)
            .map(|r| r.asset_id)
            .collect()
    };
    assert_eq!(uses(&cfg), [Some(texture)], "the material uses its texture");

    // Still there, no longer text: reading it fails.
    std::fs::write(&mat, [0xff, 0xfe, 0x00, 0xff]).expect("corrupt");
    scan(&engine, dir.path(), &[("rust.mat", "material", 2)]);
    idle(&engine);

    assert_eq!(uses(&cfg), [Some(texture)], "the material lost its texture");
    let f = failure(&cfg, id, "dependencies");
    assert_eq!(f.kind, "unreadable", "{f:?}");
    idle(&engine);
    assert_eq!(failure(&cfg, id, "dependencies").attempts, 1);
}

/// Review R8. A picture that could not be measured stored *empty* facets — and cleared the
/// perceptual hash near-duplicate review keys on.
#[test]
fn a_picture_that_becomes_unreadable_keeps_its_facets_and_its_perceptual_hash() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), Models::fixed(None, None));
    let file = lib(dir.path()).join("wall.png");
    write_png(&file);
    scan(&engine, dir.path(), &[("wall.png", "image", 1)]);
    idle(&engine);
    let id = asset(&cfg, "wall.png").asset_id;
    assert_eq!(asset(&cfg, "wall.png").metrics.width_px, Some(16));
    let hash = reader(&cfg)
        .perceptual_hashes()
        .expect("hashes")
        .get(&id)
        .copied();
    assert!(hash.is_some(), "measured, so hashed");

    std::fs::write(&file, b"not a png any more").expect("corrupt");
    scan(&engine, dir.path(), &[("wall.png", "image", 2)]);
    idle(&engine);

    assert_eq!(asset(&cfg, "wall.png").metrics.width_px, Some(16));
    assert_eq!(
        reader(&cfg)
            .perceptual_hashes()
            .expect("hashes")
            .get(&id)
            .copied(),
        hash,
        "the perceptual hash was cleared"
    );
    let f = failure(&cfg, id, "metrics");
    assert_eq!(f.kind, "unreadable", "{f:?}");
}

/// The rest of review B3. A model that cannot be drawn writes no preview, so it never left the
/// preview queue: every pass parsed it again. It is tried once.
#[test]
fn a_model_that_cannot_be_drawn_is_tried_once_not_once_per_pass() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), Models::fixed(None, None));
    let folder = lib(dir.path());
    std::fs::write(
        folder.join("broken.fbx"),
        b"Kaydara FBX Binary  \0 and nothing more",
    )
    .expect("fbx");
    write_obj(&folder.join("crate.obj"));
    scan(
        &engine,
        dir.path(),
        &[("broken.fbx", "model_3d", 1), ("crate.obj", "model_3d", 1)],
    );

    for _ in 0..3 {
        idle(&engine);
    }

    let broken = asset(&cfg, "broken.fbx").asset_id;
    let f = failure(&cfg, broken, "preview");
    assert_eq!((f.kind.as_str(), f.attempts), ("unreadable", 1), "{f:?}");
    assert_eq!(failure(&cfg, broken, "metrics").attempts, 1);
    // The model beside it is untouched by any of this.
    let good = asset(&cfg, "crate.obj");
    assert_eq!(good.metrics.tri_count, Some(OBJ_TRIANGLES));
    assert!(failures(&cfg, good.asset_id).is_empty());
    assert!(reader(&cfg)
        .assets_with_preview()
        .expect("previews")
        .contains(&good.asset_id));
}

/// A model with nothing to draw — an animation clip's skeleton with no mesh, an empty model —
/// is not a failure (M37): it is measured (no triangles), the drawing stages record
/// `nothing_to_draw` once, and no count, card marker or failed filter carries it.
#[test]
fn a_model_with_nothing_to_draw_is_recorded_but_not_a_failure() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), Models::fixed(Some(stub_siglip()), None));
    // Points and no faces: it parses, and there is nothing to draw.
    std::fs::write(
        lib(dir.path()).join("walk.obj"),
        "v 0 0 0\nv 1 0 0\nv 1 1 0\n",
    )
    .expect("obj");
    scan(&engine, dir.path(), &[("walk.obj", "model_3d", 1)]);

    identify_all(&engine);
    identify_all(&engine);
    for _ in 0..2 {
        idle(&engine);
    }

    let id = asset(&cfg, "walk.obj").asset_id;
    let all = failures(&cfg, id);
    // It used to fail to load ("no triangle meshes in file") and be recorded `unreadable` by
    // metrics, preview and visual embed alike — three failures for a file that is fine.
    let stages: Vec<&str> = all.iter().map(|f| f.stage.as_str()).collect();
    assert_eq!(stages, ["preview", "visual_embed"], "{all:?}");
    assert_eq!(
        asset(&cfg, "walk.obj").metrics.tri_count,
        None,
        "measured: no triangles"
    );
    for f in &all {
        assert_eq!(
            (f.kind.as_str(), f.attempts),
            ("nothing_to_draw", 1),
            "{all:?}"
        );
    }
    let r = reader(&cfg);
    assert_eq!(r.failed_asset_count().expect("count"), 0);
    assert!(r.failed_asset_ids().expect("ids").is_empty());
    assert!(r.failed_stages_for(&[id]).expect("marker").is_empty());
}

/// A picture scanned, gone by its first Identify — so every stage that reads it has recorded a
/// failure and it has no vector — and then put back, with no scan in between. Returns its id.
fn a_picture_that_failed_and_is_back(engine: &Engine, cfg: &EngineConfig, root: &Path) -> i64 {
    let file = lib(root).join("wall.png");
    write_png(&file);
    scan(engine, root, &[("wall.png", "image", 1)]);
    let id = asset(cfg, "wall.png").asset_id;
    std::fs::remove_file(&file).expect("the file goes away");
    crate::testkit::identify(engine, &[id]).expect("the first identify");
    let failed = failed_stages(cfg, id);
    for stage in ["metrics", "visual_embed"] {
        assert!(
            failed
                .iter()
                .any(|(s, attempts)| s == stage && *attempts == 1),
            "{stage} did not record the missing file: {failed:?}"
        );
    }
    assert_eq!(reader(cfg).embedding_of(id).expect("embedding"), None);
    write_png(&file);
    id
}

/// The stages `asset_id` has a failure row for, each with its attempt count.
fn failed_stages(cfg: &EngineConfig, asset_id: i64) -> Vec<(String, i64)> {
    failures(cfg, asset_id)
        .into_iter()
        .map(|f| (f.stage, f.attempts))
        .collect()
}

/// A library's ✦ Appraise, as the Identify screen sends it; returns when its job has ended.
fn appraise_library(engine: &Engine, cfg: &EngineConfig) {
    let library = reader(cfg).source_infos().expect("sources")[0].id;
    let started = engine
        .identify_backlog(lodestash_protocol::dto::IdentifyBacklogArgs {
            library_id: Some(library),
        })
        .expect("appraise the library");
    let job = engine.jobs().get(&started.job_id).expect("the job");
    let deadline = std::time::Instant::now() + crate::testkit::SETTLE;
    while !job.state().is_terminal() {
        assert!(
            std::time::Instant::now() < deadline,
            "the library's appraise never ended"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(job.state(), crate::jobs::JobState::Done);
}

/// KANBAN R26; ADR-0028 point 5. Identifying an asset again asks every stage to try it again:
/// its failure rows go with the flag, and the pass does the work. It used to flag the asset and
/// leave the rows, so every stage queue still skipped it — the picture kept its failures and
/// never got a vector, whatever the person pressed short of *Retry failed*.
#[test]
fn identifying_a_named_asset_again_clears_its_failures_and_does_the_work() {
    let dir = tempfile::tempdir().expect("tmp");
    // A stand-in that places a picture by its colour, so the zero-shot tagger has a label for it.
    let siglip: SharedEmbedder = counting_siglip("stub-siglip");
    let (engine, cfg) = start(dir.path(), Models::fixed(Some(siglip), None));
    let id = a_picture_that_failed_and_is_back(&engine, &cfg, dir.path());

    crate::testkit::identify(&engine, &[id]).expect("identify it again");

    assert!(failures(&cfg, id).is_empty(), "{:?}", failures(&cfg, id));
    let (_, vector) = reader(&cfg)
        .embedding_of(id)
        .expect("embedding")
        .expect("embedded once it was asked for again");
    assert!(vector.iter().any(|x| *x != 0.0));
    let tagged = tags(&cfg, id);
    assert!(
        tagged.contains(&("ai:siglip-zeroshot".to_string(), "brick".to_string())),
        "the picture was not tagged off its vector: {tagged:?}"
    );
    let wall = asset(&cfg, "wall.png");
    assert_eq!(wall.status, "identified");
    assert_eq!(wall.metrics.width_px, Some(16), "measured too");
}

/// KANBAN R26; ADR-0028 point 5. A whole-library kick does not clear failures — it would re-run
/// every broken file on each press — and that holds for both of them: ✦ Identify all, and a
/// library's ✦ Appraise, which reaches the writer as a list of ids like the named act does.
/// *Retry failed* is the act for those, and still clears.
#[test]
fn a_whole_library_kick_keeps_the_failures_and_retry_failed_still_clears_them() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, cfg) = start(dir.path(), Models::fixed(Some(stub_siglip()), None));
    let id = a_picture_that_failed_and_is_back(&engine, &cfg, dir.path());
    let before = failed_stages(&cfg, id);

    appraise_library(&engine, &cfg);
    assert_eq!(
        failed_stages(&cfg, id),
        before,
        "a library's Appraise retried the asset's failed stages"
    );
    assert_eq!(reader(&cfg).embedding_of(id).expect("embedding"), None);

    identify_all(&engine);
    assert_eq!(
        failed_stages(&cfg, id),
        before,
        "Identify all retried the asset's failed stages"
    );
    assert_eq!(reader(&cfg).embedding_of(id).expect("embedding"), None);

    // Retry failed, as before: the rows go, and the next whole-library kick does the work.
    let retried = engine
        .writer()
        .run(Op::RetryStageFailures {
            ids: None,
            stage: None,
        })
        .expect("retry");
    assert_eq!(retried.changed, before.len());
    appraise_library(&engine, &cfg);
    assert!(failures(&cfg, id).is_empty(), "{:?}", failures(&cfg, id));
    assert!(reader(&cfg).embedding_of(id).expect("embedding").is_some());
    assert_eq!(asset(&cfg, "wall.png").status, "identified");
}
