//! An AI result's match (IDENTIFICATION-AND-SEARCH §5B, ADR-0037): each result's fused score as a
//! share of the best result's — on the Library's `query_assets` and the agents' `semantic_search`,
//! which share one query encoder. The encoder here is a stand-in that puts the text at one point
//! of a two-dimensional space; no model is loaded, none downloaded.

use std::collections::HashMap;
use std::path::Path;

use lodestash_core::catalog::{Catalog, CrawlRecord};
use lodestash_protocol::dto::{QueryAssetsArgs, SearchArgs};
use lodestash_protocol::{Caller, Operations};
use serde_json::Value;

use crate::appraise::Models;
use crate::{Engine, EngineStatus};

/// Ten pictures whose embeddings turn away from the query a step at a time, a model sitting on it,
/// and `rock.png`, which has no embedding — found by name alone when the text is `ock`.
const PLATES: usize = 10;

fn rec(name: &str, media: &str) -> CrawlRecord {
    CrawlRecord {
        workspace_rel: None,
        content_hash: None,
        rel_path: name.into(),
        name: name.into(),
        media_type: media.into(),
        size_bytes: 1,
        mtime: 1,
    }
}

/// The stand-in's space, and where it puts every query.
const SPACE: &str = "stand-in";

fn engine(root: &Path) -> Engine {
    let cfg = crate::EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        let mut records: Vec<CrawlRecord> = (0..PLATES)
            .map(|i| rec(&format!("plate_{i}.png"), "image"))
            .collect();
        records.push(rec("rocky.fbx", "model_3d"));
        records.push(rec("rock.png", "image"));
        c.record_crawl(src, None, &records).unwrap();
        let ids = c.recent_asset_ids(100).unwrap();
        let rows = c.asset_summaries(&ids).unwrap();
        let id = |name: &str| rows.iter().find(|r| r.name == name).unwrap().id;
        let mut embed = |name: &str, degrees: f32| {
            let t = degrees.to_radians();
            c.upsert_embedding(
                id(name),
                SPACE,
                "visual",
                None,
                Some(src),
                &[t.cos(), t.sin()],
            )
            .unwrap();
        };
        embed("rocky.fbx", 0.0);
        for i in 0..PLATES {
            embed(&format!("plate_{i}.png"), 5.0 + 8.0 * i as f32);
        }
    }
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    engine.set_query_embedder(Some(Box::new(|_| {
        vec![(SPACE.to_string(), vec![1.0, 0.0])]
    })));
    engine
}

fn wire<T: serde::Serialize>(answer: T) -> Value {
    serde_json::to_value(answer).expect("an answer serializes")
}

fn ask(text: &str, mode: &str) -> QueryAssetsArgs {
    QueryAssetsArgs {
        text: Some(text.into()),
        mode: Some(mode.into()),
        ..Default::default()
    }
}

/// Every page of `args`, `limit` at a time: each asset's name and match, in the result's order.
fn walk(engine: &Engine, args: QueryAssetsArgs, limit: usize) -> Vec<(String, Option<f64>)> {
    let mut out = Vec::new();
    let mut cursor = None;
    loop {
        let page = wire(
            engine
                .query_assets(
                    &Caller::Ui,
                    QueryAssetsArgs {
                        limit: Some(limit),
                        cursor: cursor.clone(),
                        ..args.clone()
                    },
                )
                .expect("a page"),
        );
        let assets = page["assets"].as_array().unwrap();
        let matches = page["matches"]
            .as_array()
            .unwrap_or_else(|| panic!("an AI ranking carries its matches: {page}"));
        assert_eq!(matches.len(), assets.len(), "one per asset: {page}");
        for (a, m) in assets.iter().zip(matches) {
            out.push((a["name"].as_str().unwrap().to_string(), m.as_f64()));
        }
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => return out,
        }
    }
}

/// RRF's share for one retriever: the best is first (1/61), the n-th (1/(60+n)).
fn share(rank: usize) -> f64 {
    61.0 / (60.0 + rank as f64)
}

#[test]
fn an_ai_result_carries_each_match_as_its_share_of_the_best() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());

    // Three to a page: the measure is the whole result's, not each page's.
    let got = walk(&engine, ask("ock", "ai"), 3);
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    let mut want = vec!["rocky.fbx".to_string()];
    want.extend((0..PLATES).map(|i| format!("plate_{i}.png")));
    want.push("rock.png".into());
    assert_eq!(names, want, "the AI order, then the name-only match");

    // The range: the best is 1, every other is in (0, 1).
    assert_eq!(got[0].1, Some(1.0));
    // Monotone against the order — strictly, each one ranked below the last — and exactly the
    // definition: one retriever answered, so the n-th has 61/(60+n) of the best's score.
    let ranked: Vec<f64> = got[..=PLATES].iter().map(|(_, m)| m.unwrap()).collect();
    for (n, m) in ranked.iter().enumerate() {
        assert!((0.0..=1.0).contains(m), "{m} out of range");
        assert!((m - share(n + 1)).abs() < 1e-6, "rank {}: {m}", n + 1);
    }
    assert!(ranked.windows(2).all(|w| w[1] < w[0]), "{ranked:?}");
    // Found by its name, not placed by the AI ranking: no match is claimed for it.
    assert_eq!(got[PLATES + 1].1, None);

    // Another order changes where a result is shown, not its match.
    let by_name: HashMap<String, Option<f64>> = walk(
        &engine,
        QueryAssetsArgs {
            sort: Some("name".into()),
            ..ask("ock", "ai")
        },
        5,
    )
    .into_iter()
    .collect();
    for (name, m) in &got {
        assert_eq!(by_name[name], *m, "{name}");
    }

    // The filters decide which is the best: among the pictures alone, the first picture is 1.
    let pictures = walk(
        &engine,
        QueryAssetsArgs {
            media_types: Some(vec!["image".into()]),
            ..ask("ock", "ai")
        },
        50,
    );
    assert_eq!(pictures[0], ("plate_0.png".to_string(), Some(1.0)));
    assert!(
        (pictures[1].1.unwrap() - 62.0 / 63.0).abs() < 1e-6,
        "{pictures:?}"
    );
}

#[test]
fn only_an_ai_ranking_claims_a_match() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let matches = |args: QueryAssetsArgs| {
        let page = wire(engine.query_assets(&Caller::Ui, args).expect("a page"));
        assert!(!page["assets"].as_array().unwrap().is_empty(), "{page}");
        page.get("matches").cloned()
    };
    // A Tags search ranks by name: it has no match to give, and the field is absent.
    assert_eq!(matches(ask("plate", "tags")), None);
    // No text: nothing is ranked.
    assert_eq!(matches(ask("", "ai")), None);
    // AI mode with no model to encode the text falls back to names — and says nothing of a match.
    engine.set_query_embedder(None);
    assert_eq!(matches(ask("plate", "ai")), None);
}

#[test]
fn the_agents_semantic_search_carries_the_same_match() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let found = engine
        .semantic_search(
            &Caller::Agent,
            SearchArgs {
                query: "ock".into(),
                limit: Some(5),
                ..Default::default()
            },
        )
        .expect("a search");
    let results = found["results"].as_array().unwrap();
    assert_eq!(results.len(), 5, "{found}");
    assert_eq!(results[0]["name"], "rocky.fbx");
    for (n, r) in results.iter().enumerate() {
        let m = r["match"]
            .as_f64()
            .unwrap_or_else(|| panic!("no match: {r}"));
        assert!((m - share(n + 1)).abs() < 1e-6, "rank {}: {r}", n + 1);
    }
    // The text search ranks by name: no match there.
    let plain = engine
        .search_assets(
            &Caller::Agent,
            SearchArgs {
                query: "plate".into(),
                ..Default::default()
            },
        )
        .expect("a search");
    assert!(plain["results"][0].get("match").is_none(), "{plain}");
}

/// IDENTIFICATION-AND-SEARCH §5B's *or nothing* (ADR-0038), on SigLIP's own space: pictures at
/// cosines 0.10, 0.072 and 0.05 from where the stand-in puts the query, and one turned away. A
/// neighbour under [`crate::appraise::SIGLIP_NEAR_FLOOR`] is not close and does not rank — on the
/// Library's `query_assets` and the agents' `semantic_search` alike.
#[test]
fn an_ai_search_with_nothing_close_finds_nothing() {
    use crate::appraise::SIGLIP_NEAR_FLOOR;
    use crate::paths::SIGLIP_MODEL_ID;
    assert_eq!(SIGLIP_NEAR_FLOOR, 0.07);
    let dir = tempfile::tempdir().unwrap();
    let cfg = crate::EngineConfig::under(dir.path());
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        let placed = [
            ("near.png", 0.10f32),
            ("edge.png", 0.072),
            ("far.png", 0.05),
            ("away.png", -1.0),
        ];
        let records: Vec<CrawlRecord> = placed.iter().map(|(n, _)| rec(n, "image")).collect();
        c.record_crawl(src, None, &records).unwrap();
        let ids = c.recent_asset_ids(10).unwrap();
        let rows = c.asset_summaries(&ids).unwrap();
        for (name, cosine) in placed {
            let id = rows.iter().find(|r| r.name == name).unwrap().id;
            let v = [cosine, (1.0 - cosine * cosine).max(0.0).sqrt()];
            c.upsert_embedding(id, SIGLIP_MODEL_ID, "visual", None, Some(src), &v)
                .unwrap();
        }
    }
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    let aim = |at: [f32; 2]| {
        engine.set_query_embedder(Some(Box::new(move |_| {
            vec![(SIGLIP_MODEL_ID.to_string(), at.to_vec())]
        })));
    };
    let library = |text: &str| {
        let page = wire(
            engine
                .query_assets(&Caller::Ui, ask(text, "ai"))
                .expect("a page"),
        );
        let names: Vec<String> = page["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap().to_string())
            .collect();
        (names, page)
    };
    let agents = |text: &str| {
        let found = engine
            .semantic_search(
                &Caller::Agent,
                SearchArgs {
                    query: text.into(),
                    limit: Some(10),
                    ..Default::default()
                },
            )
            .expect("a search");
        found["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };

    // Close: the two at or over the floor rank and the best reads 1; the two under it do not.
    aim([1.0, 0.0]);
    let (names, page) = library("zzz");
    assert_eq!(names, ["near.png", "edge.png"], "{page}");
    assert_eq!(page["matches"][0], 1.0, "{page}");
    assert_eq!(agents("zzz"), ["near.png", "edge.png"]);

    // Nothing close: no neighbour reaches the floor and no name holds the text — nothing at all,
    // on both planes, rather than the least far one reading 100 %.
    aim([0.0, -1.0]);
    let (names, page) = library("zzz");
    assert!(names.is_empty(), "{page}");
    assert_eq!(page["total"], 0, "{page}");
    assert!(
        page.get("matches").is_none_or(Value::is_null),
        "nothing ranked, nothing claimed: {page}"
    );
    assert!(agents("zzz").is_empty());

    // Words still find what holds them: the full text ranks its own hits, close or not.
    let (names, page) = library("far");
    assert_eq!(names, ["far.png"], "{page}");
    assert_eq!(agents("far"), ["far.png"]);
}
