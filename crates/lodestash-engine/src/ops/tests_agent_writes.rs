//! KANBAN R21, ADR-0047: what an agent's request may set going without the person. An agent's
//! `identify_asset` runs local models only — with cloud tagging configured it makes no request to
//! the endpoint and leaves the tags queued for the person's own run — while the person's identify
//! of the same assets still goes to the cloud. The endpoint is a loopback stand-in that counts
//! what it is sent; nothing here reaches a network or the user's config.

use std::path::Path;
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, CrawlRecord};
use lodestash_protocol::dto::IdentifyArgs;
use lodestash_protocol::{Caller, Operations};
use serde_json::Value;

use crate::appraise::tests_cloud::{tagged, Endpoint};
use crate::appraise::Models;
use crate::testkit::SETTLE;
use crate::{Engine, EngineConfig, EngineStatus};

/// An engine over one library of real PNGs (the cloud drain renders what it sends), every asset
/// queued for tags, the idle lane off, no local model; and cloud tagging configured at `url`.
fn engine_with_cloud(root: &Path, names: &[&str], url: &str) -> (Engine, Vec<i64>) {
    engine_with_cloud_and(root, names, url, Models::fixed(None, None))
}

/// [`engine_with_cloud`], with `models` as the local models.
fn engine_with_cloud_and(
    root: &Path,
    names: &[&str],
    url: &str,
    models: Models,
) -> (Engine, Vec<i64>) {
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .unwrap();
    let mut ids = Vec::new();
    {
        let mut c = Catalog::open(&cfg.catalog).unwrap();
        c.seed_media_types().unwrap();
        let src = c
            .upsert_import_source("Lib", lib.to_str().unwrap(), "folder")
            .unwrap();
        let records: Vec<CrawlRecord> = names
            .iter()
            .map(|name| {
                image::RgbaImage::from_pixel(16, 16, image::Rgba([120, 110, 100, 255]))
                    .save(lib.join(name))
                    .unwrap();
                CrawlRecord {
                    workspace_rel: None,
                    content_hash: None,
                    rel_path: (*name).into(),
                    name: (*name).into(),
                    media_type: "image".into(),
                    size_bytes: 16,
                    mtime: 1,
                }
            })
            .collect();
        c.record_crawl(src, None, &records).unwrap();
        ids.extend(
            c.assets_needing_tags(16)
                .unwrap()
                .into_iter()
                .map(|j| j.asset_id),
        );
    }
    let engine = Engine::start_with(cfg, models);
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    engine
        .config_store()
        .update(|c| {
            c.api_tagging_enabled = true;
            c.api_key = "sk-test-not-a-key".into();
            c.api_model = Some("vision-1".into());
            c.api_base_url = url.into();
            c.api_max_per_run = 0;
            c.tagger_model = None;
        })
        .unwrap();
    (engine, ids)
}

/// Run `identify_asset` as `caller` and wait for its job to end `done`.
fn identify_as(engine: &Engine, caller: &Caller, ids: &[i64]) -> Value {
    let started = engine
        .identify_asset(
            caller,
            IdentifyArgs {
                asset_ids: ids.to_vec(),
            },
        )
        .unwrap();
    let deadline = Instant::now() + SETTLE;
    loop {
        let job = engine
            .jobs()
            .get(&started.job_id)
            .expect("the job")
            .to_wire();
        if !matches!(job["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(job["state"], "done", "{job}");
            return job;
        }
        assert!(Instant::now() < deadline, "identify never ended: {job}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every tag the assets carry, as `source` / `value`.
fn tags_of(engine: &Engine, ids: &[i64]) -> Vec<(String, String)> {
    engine
        .with_reader(|cat| {
            let mut all = Vec::new();
            for id in ids {
                for r in cat.asset_tag_rows(*id).map_err(super::core_err)? {
                    all.push((r.source, r.value));
                }
            }
            Ok(all)
        })
        .unwrap()
}

/// S3 of the pre-release review: an agent's identify, with cloud tagging configured and an
/// endpoint that would answer, sends it nothing and writes no tags — the assets wait for the
/// person. The person's identify of the same assets then calls it, once an asset.
#[test]
fn an_agents_identify_never_calls_the_cloud_and_the_persons_still_does() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::answering(&[&tagged("rock")]);
    let (engine, ids) = engine_with_cloud(dir.path(), &["a.png", "b.png"], &endpoint.url);
    assert_eq!(ids.len(), 2);

    for agent in [
        Caller::Agent,
        Caller::Destination(lodestash_protocol::DestinationId::new("d1").unwrap()),
    ] {
        identify_as(&engine, &agent, &ids);
        assert_eq!(
            endpoint.requests(),
            0,
            "{agent:?}: an agent's identify reached the cloud endpoint"
        );
        assert_eq!(tags_of(&engine, &ids), Vec::new(), "{agent:?}: tagged");
    }

    identify_as(&engine, &Caller::Ui, &ids);
    assert_eq!(
        endpoint.requests(),
        2,
        "the person's identify asks the endpoint once an asset"
    );
    let tags = tags_of(&engine, &ids);
    assert_eq!(
        tags.iter().filter(|(_, v)| v == "rock").count(),
        2,
        "the endpoint's tags were written: {tags:?}"
    );
}

/// KANBAN R26; ADR-0028 point 5. An agent's `identify_asset` names its assets as the person's
/// Re-identify does, so it clears their stage failures too: a picture that was missing at its
/// first identify and is back gets its vector on the agent's second. And it is still an agent's
/// (ADR-0047): with cloud tagging configured, neither pass sends the endpoint anything.
#[test]
fn an_agents_identify_of_a_named_asset_clears_its_failures_and_never_calls_the_cloud() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::answering(&[&tagged("rock")]);
    let (engine, ids) = engine_with_cloud_and(
        dir.path(),
        &["a.png"],
        &endpoint.url,
        Models::fixed(Some(crate::appraise::testkit::stub_siglip()), None),
    );
    let (id, file) = (ids[0], dir.path().join("lib").join("a.png"));
    let failed = |engine: &Engine| -> Vec<String> {
        engine
            .with_reader(|cat| {
                let rows = cat.stage_failures_of(id).map_err(super::core_err)?;
                Ok(rows.into_iter().map(|f| f.stage).collect())
            })
            .unwrap()
    };
    let embedded = |engine: &Engine| -> bool {
        engine
            .with_reader(|cat| Ok(cat.embedding_of(id).map_err(super::core_err)?.is_some()))
            .unwrap()
    };

    std::fs::remove_file(&file).unwrap();
    identify_as(&engine, &Caller::Agent, &ids);
    let first = failed(&engine);
    assert!(
        first.iter().any(|stage| stage == "visual_embed"),
        "the missing picture recorded no embed failure: {first:?}"
    );
    assert!(!embedded(&engine));

    // The picture is back, and the agent asks for it again.
    image::RgbaImage::from_pixel(16, 16, image::Rgba([120, 110, 100, 255]))
        .save(&file)
        .unwrap();
    identify_as(&engine, &Caller::Agent, &ids);

    assert_eq!(failed(&engine), Vec::<String>::new());
    assert!(embedded(&engine), "asked for again, and still no vector");
    assert_eq!(
        endpoint.requests(),
        0,
        "an agent's identify reached the cloud endpoint"
    );
}
