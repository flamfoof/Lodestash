//! The SQL read path held to the snapshot (v2 P8, `docs/superpowers/plans/2026-11-22-v2-p8-read-model.md`).
//!
//! `query_assets` and `library_counts` used to be answered from the read model's snapshot; they
//! are answered by SQL now (`read_sql`). The snapshot's answer is kept as the oracle
//! (`Engine::library_query_snapshot`, `Engine::counts_snapshot`), and every test here asks both
//! the same question and requires the same JSON — every page of a cursor walk, every count — on
//! the fixture catalog and on randomized catalogs built to disagree where the two could
//! (`tests/support/synthetic.rs`: non-ASCII case, dotted names, unknown codes, missing files,
//! lost locators, trashed favourites, kept and stale duplicate groups).
//!
//! AI mode is not asked: it would load the machine's installed models. Both paths call the same
//! rank function (`read_sql::ranks_for`), so the mode is not where they could differ.

use std::path::Path;
use std::time::Duration;

use lodestash_protocol::dto::{
    AssetIdsArgs, DuplicateGroupArgs, DuplicatesArgs, NoInput, QueryAssetsArgs, SetFavoriteArgs,
    TagAssetsArgs,
};
use lodestash_protocol::{Caller, Operations};
use serde_json::Value;

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

#[path = "../tests/support/synthetic.rs"]
mod synthetic;

#[allow(dead_code, unused_imports)]
#[path = "../fixture/catalog.rs"]
mod fixture;

use synthetic::Rng;

fn wire<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).expect("serializes")
}

fn start(cfg: &EngineConfig) -> Engine {
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(5)),
        EngineStatus::Ready
    );
    // The two paths read on different connections: a catalog still moving under them would be a
    // difference in time, not in answer. Both catalogs here are built settled; one idle turn
    // proves it, and a generation that stops moving confirms it.
    engine
        .writer()
        .run(crate::writer::Op::IdleTurn)
        .expect("an idle turn");
    let mut last = engine.catalog_generation();
    let mut quiet = std::time::Instant::now();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while quiet.elapsed() < Duration::from_millis(300) {
        assert!(
            std::time::Instant::now() < deadline,
            "the catalog never settled"
        );
        std::thread::sleep(Duration::from_millis(25));
        let now = engine.catalog_generation();
        if now != last {
            (last, quiet) = (now, std::time::Instant::now());
        }
    }
    engine
}

/// An engine over a synthetic catalog of `n` assets.
fn synthetic_engine(root: &Path, n: usize, seed: u64) -> (Engine, synthetic::Synth) {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("config");
    let synth = synthetic::build(&cfg.catalog, n, seed);
    (start(&cfg), synth)
}

/// Walk every page of `args` on both paths; they must agree page for page, cursor for cursor.
/// Answers the number of pages walked.
fn agree(engine: &Engine, args: &QueryAssetsArgs) -> usize {
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let q = QueryAssetsArgs {
            cursor: cursor.clone(),
            ..args.clone()
        };
        let sql = engine.library_query(q.clone()).map(wire).map_err(wire);
        let snap = engine.library_query_snapshot(q).map(wire).map_err(wire);
        assert_eq!(sql, snap, "page {pages} of {args:?}");
        pages += 1;
        cursor = match sql {
            Ok(v) => v["next_cursor"].as_str().map(str::to_owned),
            Err(_) => None,
        };
        if cursor.is_none() || pages > 2_000 {
            return pages;
        }
    }
}

fn counts_agree(engine: &Engine, when: &str) {
    assert_eq!(
        engine.counts().map(wire).map_err(wire),
        engine.counts_snapshot().map(wire).map_err(wire),
        "library_counts {when}"
    );
}

/// What the byte routes (thumb, mesh, slot texture, file, waveform) read about one asset.
type Media = (
    Option<std::path::PathBuf>,
    Option<String>,
    Option<std::path::PathBuf>,
    Vec<(u32, std::path::PathBuf)>,
    Option<(String, i64, i64, String)>,
    Vec<(u32, std::path::PathBuf)>,
    Option<String>,
);

fn media_of(
    job: crate::read_model::ThumbJob,
    slots: Vec<(u32, std::path::PathBuf)>,
    svg: Option<String>,
) -> Media {
    (
        job.path,
        Some(job.media_type),
        job.albedo,
        job.slot_textures.into_iter().collect(),
        job.in_pack.map(|l| (l.pack_path, l.offset, l.size, l.ext)),
        slots,
        svg,
    )
}

/// Every asset `ids` names — and ids that are no asset — reads the same for the byte routes
/// from SQL as from the snapshot: known or not, its path, type, pack locator, the textures it
/// wears, its stored preview.
/// Answers how many of them wear a texture (a material's albedo or a model's slots), so a caller
/// can tell the comparison reached that far.
fn media_agrees(engine: &Engine, ids: &[i64]) -> usize {
    let mut textured = 0;
    let mut asked = ids.to_vec();
    asked.extend([0, -1, i64::MAX]);
    for &id in &asked {
        let sql = engine
            .library_row(id, |cat, row, ws| {
                let job = crate::read_sql::thumb_job(cat, row, Some(ws)).expect("job");
                let slots = cat
                    .model_slot_texture_paths(id, Some(ws))
                    .unwrap_or_default();
                let svg = cat.vector_preview(id).ok().flatten().map(|(s, _)| s);
                Ok(media_of(job, slots.into_iter().collect(), svg))
            })
            .expect("a row read")
            .map(|(row, media)| (row.path.clone(), row.media_type(), media));
        let lib = engine.read().expect("snapshot");
        let snap = lib.knows(id).then(|| {
            (
                lib.asset_path(id).map(std::path::Path::to_path_buf),
                lib.media_type(id),
                media_of(
                    lib.thumb_job(id).expect("a known asset has a job"),
                    lib.slot_textures(id).into_iter().collect(),
                    lib.preview_svg(id),
                ),
            )
        });
        assert_eq!(sql, snap, "asset {id}");
        textured += sql
            .as_ref()
            .is_some_and(|(_, _, m)| m.2.is_some() || !m.3.is_empty()) as usize;
    }
    textured
}

fn json<T: serde::Serialize>(r: Result<T, lodestash_protocol::ApiError>) -> Result<Value, Value> {
    r.map(wire).map_err(wire)
}

/// How far a [`screens_agree`] comparison reached, so a caller can require that it got there.
#[derive(Debug, Default)]
struct Reach {
    /// Members of near-duplicate groups compared (every `dismissed` mode).
    near_members: usize,
    /// Members of exact-duplicate groups compared.
    exact_members: usize,
    /// Pack-tree folders compared.
    folders: usize,
    /// Packs with assets carrying tags, or imported somewhere.
    pack_details: usize,
    /// Assets whose detail has a file on disk.
    on_disk: usize,
}

/// Every screen moved off the snapshot in P8 steps 5–6 answers the same from SQL as from the
/// snapshot: asset detail, reveal/open's file, Delete's targets and roots, the tray,
/// collections, Packages (overview, tree, details), Duplicates (both kinds, every `dismissed`
/// mode), Stats, the tag graph, storage usage, the libraries, and a rescan's known sizes and
/// exclusions. `ids` are asked about one by one, with ids that are no asset; `packages` too.
fn screens_agree(engine: &Engine, ids: &[i64], packages: &[i64], when: &str) -> Reach {
    let mut reach = Reach::default();
    let mut asked = ids.to_vec();
    asked.extend([0, -1, i64::MAX]);
    for &id in &asked {
        let sql = json(engine.ui_detail(id));
        reach.on_disk += sql.as_ref().is_ok_and(|v| !v["abs_path"].is_null()) as usize;
        assert_eq!(
            sql,
            json(engine.ui_detail_snapshot(id)),
            "asset_detail {id} {when}"
        );
        assert_eq!(
            json(engine.shown_path(id)),
            json(engine.shown_path_snapshot(id)),
            "reveal/open {id} {when}"
        );
    }
    assert_eq!(
        format!("{:?}", engine.delete_targets(&asked).expect("targets")),
        format!(
            "{:?}",
            engine.delete_targets_snapshot(&asked).expect("targets")
        ),
        "Delete's targets and roots {when}"
    );
    assert_eq!(
        json(engine.tray()),
        json(engine.tray_snapshot()),
        "staging_tray {when}"
    );
    assert_eq!(
        json(engine.collections()),
        json(engine.collections_snapshot()),
        "list_collections {when}"
    );
    assert_eq!(
        json(engine.package_overview()),
        json(engine.package_overview_snapshot()),
        "package_overview {when}"
    );
    let mut packs = packages.to_vec();
    packs.push(9_999);
    for &p in &packs {
        let tree = json(engine.package_tree(p));
        reach.folders += tree
            .as_ref()
            .map_or(0, |v| v["folders"].as_array().map_or(0, Vec::len));
        assert_eq!(
            tree,
            json(engine.package_tree_snapshot(p)),
            "package_tree {p} {when}"
        );
        let details = json(engine.package_details(p));
        reach.pack_details += details.as_ref().is_ok_and(|v| {
            v["tags"].as_array().is_some_and(|t| !t.is_empty())
                || v["imported_anywhere"].as_u64().unwrap_or(0) > 0
        }) as usize;
        assert_eq!(
            details,
            json(engine.package_details_snapshot(p)),
            "package_details {p} {when}"
        );
    }
    for kind in [None, Some("exact"), Some("near"), Some("other")] {
        for dismissed in [None, Some("include"), Some("only"), Some("bogus")] {
            let args = DuplicatesArgs {
                kind: kind.map(str::to_owned),
                dismissed: dismissed.map(str::to_owned),
            };
            let sql = json(engine.duplicate_groups(args.clone()));
            if dismissed == Some("include") {
                let members = sql.as_ref().map_or(0, |v| {
                    v["groups"].as_array().map_or(0, |gs| {
                        gs.iter()
                            .map(|g| g["assets"].as_array().map_or(0, Vec::len))
                            .sum()
                    })
                });
                match kind {
                    Some("near") => reach.near_members += members,
                    Some("exact") => reach.exact_members += members,
                    _ => {}
                }
            }
            assert_eq!(
                sql,
                json(engine.duplicate_groups_snapshot(args)),
                "duplicate_groups {kind:?} {dismissed:?} {when}"
            );
        }
    }
    assert_eq!(
        json(engine.library_stats()),
        json(engine.library_stats_snapshot()),
        "library_stats {when}"
    );
    assert_eq!(
        json(engine.tag_graph()),
        json(engine.tag_graph_snapshot()),
        "tag_graph {when}"
    );
    assert_eq!(
        json(engine.storage_usage()),
        json(engine.storage_usage_snapshot()),
        "storage_usage {when}"
    );
    // The libraries (`list_sources`, a library's root, Connect's and the cache candidates'
    // known roots, the bridge's known library), and what a rescan of each would skip.
    let sources = engine.source_infos().expect("sources");
    let lib = engine.read().expect("snapshot");
    let snap: Vec<String> = lib
        .status()
        .sources
        .iter()
        .map(|s| {
            format!(
                "{} {} {} {} {} {} {:?} {:?} {:?}",
                s.id,
                s.name,
                s.root_path,
                s.kind,
                s.asset_count,
                s.watch_enabled,
                s.state,
                s.last_seen_at,
                s.last_scanned_at
            )
        })
        .collect();
    let sql: Vec<String> = sources
        .iter()
        .map(|s| {
            format!(
                "{} {} {} {} {} {} {:?} {:?} {:?}",
                s.id,
                s.name,
                s.root_path,
                s.kind,
                s.asset_count,
                s.watch_enabled,
                s.state,
                s.last_seen_at,
                s.last_scanned_at
            )
        })
        .collect();
    assert_eq!(sql, snap, "the libraries {when}");
    for s in &sources {
        let (known, excludes) = engine
            .known_to_rescan(Path::new(&s.root_path))
            .expect("known");
        // The snapshot found a library's files by its name; the SQL path by its root.
        let mut a: Vec<_> = known.into_iter().collect();
        let mut b: Vec<_> = lib.known_sizes(&s.name).into_iter().collect();
        a.sort();
        b.sort();
        assert_eq!(a, b, "known sizes of {} {when}", s.name);
        assert_eq!(
            format!("{excludes:?}"),
            format!("{:?}", lib.source_excludes(s.id)),
            "exclusions of {} {when}",
            s.name
        );
    }
    reach
}

fn some<T: Clone>(rng: &mut Rng, pool: &[T], pct: u64) -> Option<Vec<T>> {
    rng.pct(pct).then(|| {
        let n = 1 + rng.below(pool.len().min(3) as u64) as usize;
        (0..n).map(|_| rng.pick(pool).clone()).collect()
    })
}

/// A random `query_assets` request over what `synth` holds — and some of what it does not.
fn random_args(rng: &mut Rng, synth: &synthetic::Synth) -> QueryAssetsArgs {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let texts = s(&[
        "rock",
        "ROCK",
        "ärger",
        "STRAS",
        "straße",
        "wall pil",
        "zz",
        "  ",
        "1",
        "barrel_",
        "stone",
        "istanbul",
        "σίσυφος",
        ".hidden",
        "x",
        "émoji",
        "nomatchatall",
    ]);
    let media = s(&[
        "model_3d", "texture", "audio", "image", "sprite", "material", "font",
    ]);
    let statuses = s(&[
        "unidentified",
        "identified",
        "confirmed",
        "discovered",
        "indexed",
    ]);
    let mut tags = synth.tag_values.clone();
    tags.extend(s(&["Stone", "nope"]));
    let buckets = s(&["le1k", "k1to3", "k3to6", "ge6k"]);
    let sizes = s(&["s", "m", "l", "xl"]);
    let sorts = s(&["default", "name", "size_desc", "size_asc", "tris"]);
    let mut libs = synth.sources.clone();
    libs.push(9_999);
    let mut packs = synth.packages.clone();
    packs.push(9_999);
    let mut cols = synth.collections.clone();
    cols.push(9_999);
    QueryAssetsArgs {
        text: rng.pct(35).then(|| rng.pick(&texts).clone()),
        mode: rng.pct(10).then(|| "tags".to_string()),
        media_types: some(rng, &media, 25),
        statuses: some(rng, &statuses, 25),
        library_ids: some(rng, &libs, 20),
        package_id: rng.pct(10).then(|| *rng.pick(&packs)),
        collection_id: rng.pct(10).then(|| *rng.pick(&cols)),
        tags: some(rng, &tags, 20),
        tri_buckets: some(rng, &buckets, 20),
        sizes: some(rng, &sizes, 20),
        favorites: rng.pct(15).then_some(true),
        trash: rng.pct(15).then(|| rng.pct(80)),
        failed: rng.pct(10).then(|| rng.pct(80)),
        sort: rng.pct(80).then(|| rng.pick(&sorts).clone()),
        limit: Some(1 + rng.below(40) as usize),
        cursor: None,
    }
}

fn randomized(seed: u64) {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, synth) = synthetic_engine(dir.path(), 300, seed);
    let mut rng = Rng::new(seed * 31 + 1);
    counts_agree(&engine, "as built");
    media_agrees(&engine, &synth.asset_ids);
    let reach = screens_agree(&engine, &synth.asset_ids, &synth.packages, "as built");
    assert!(
        reach.near_members > 0
            && reach.exact_members > 0
            && reach.folders > 0
            && reach.pack_details > 0,
        "the comparison reached every screen's data: {reach:?}"
    );
    let mut pages = 0;
    for _ in 0..60 {
        pages += agree(&engine, &random_args(&mut rng, &synth));
    }
    // The whole library in one order, every page — the walk most likely to find a tie broken
    // differently.
    for sort in ["default", "name", "size_desc", "size_asc", "tris"] {
        pages += agree(
            &engine,
            &QueryAssetsArgs {
                sort: Some(sort.into()),
                limit: Some(7),
                ..Default::default()
            },
        );
    }
    assert!(
        pages > 60,
        "the walks reached past their first pages ({pages})"
    );

    // A write moves the generation: the snapshot rebuilds, SQL reads it as it is.
    let ui = Caller::Ui;
    let ids: Vec<i64> = synth
        .asset_ids
        .iter()
        .copied()
        .step_by(7)
        .take(10)
        .collect();
    engine
        .set_favorite(
            &ui,
            SetFavoriteArgs {
                asset_ids: ids.clone(),
                on: true,
            },
        )
        .expect("star");
    engine
        .trash_assets(
            &ui,
            AssetIdsArgs {
                asset_ids: ids[..4].to_vec(),
            },
        )
        .expect("trash");
    // Keep a group of each kind, tag what was starred, stage some: the screens' own writes.
    for kind in ["exact", "near"] {
        let shown = engine
            .duplicate_groups(DuplicatesArgs {
                kind: Some(kind.into()),
                dismissed: None,
            })
            .expect("groups");
        if let Some(g) = shown.groups.first() {
            engine
                .keep_duplicate_group(
                    DuplicateGroupArgs {
                        kind: kind.into(),
                        key: g.key.clone(),
                        asset_ids: Some(g.assets.iter().map(|a| a.id).collect()),
                    },
                    true,
                )
                .expect("keep both");
        }
    }
    engine
        .tag(
            TagAssetsArgs {
                asset_ids: ids.clone(),
                namespace: "free".into(),
                value: "written".into(),
            },
            true,
        )
        .expect("tag");
    counts_agree(&engine, "after a write");
    media_agrees(&engine, &ids);
    screens_agree(&engine, &synth.asset_ids, &synth.packages, "after a write");
    for _ in 0..10 {
        agree(&engine, &random_args(&mut rng, &synth));
    }
}

#[test]
fn the_sql_reads_agree_with_the_snapshot_on_a_randomized_catalog_1() {
    randomized(1);
}

#[test]
fn the_sql_reads_agree_with_the_snapshot_on_a_randomized_catalog_2() {
    randomized(2);
}

#[test]
fn the_sql_reads_agree_with_the_snapshot_on_a_randomized_catalog_3() {
    randomized(3);
}

#[test]
fn the_sql_reads_agree_with_the_snapshot_on_a_randomized_catalog_4() {
    randomized(4);
}

/// The fixture catalog the app gate runs on: the prototype's 19 assets (and the loose two).
#[test]
fn the_sql_reads_agree_with_the_snapshot_on_the_fixture_catalog() {
    let dir = tempfile::tempdir().expect("tmp");
    let built = fixture::build_with(dir.path(), true).expect("fixture");
    let engine = start(&built.cfg);
    counts_agree(&engine, "on the fixture");
    let mut every: Vec<i64> = built.ids.values().copied().collect();
    every.extend(built.loose.iter().map(|(id, _, _)| *id));
    assert!(
        media_agrees(&engine, &every) > 0,
        "the fixture's materials and models wear textures"
    );
    let ids: Vec<i64> = built.ids.values().copied().collect();
    let s = |v: &[&str]| Some(v.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    let mut asks = vec![
        QueryAssetsArgs::default(),
        QueryAssetsArgs {
            limit: Some(4),
            ..Default::default()
        },
        QueryAssetsArgs {
            text: Some("oak".into()),
            ..Default::default()
        },
        QueryAssetsArgs {
            media_types: s(&["model_3d"]),
            sort: Some("tris".into()),
            limit: Some(3),
            ..Default::default()
        },
        QueryAssetsArgs {
            statuses: s(&["unidentified"]),
            ..Default::default()
        },
        QueryAssetsArgs {
            favorites: Some(true),
            ..Default::default()
        },
        QueryAssetsArgs {
            trash: Some(true),
            ..Default::default()
        },
        QueryAssetsArgs {
            failed: Some(true),
            ..Default::default()
        },
        QueryAssetsArgs {
            sizes: s(&["xl", "l"]),
            sort: Some("size_desc".into()),
            ..Default::default()
        },
        QueryAssetsArgs {
            tri_buckets: s(&["le1k", "ge6k"]),
            ..Default::default()
        },
    ];
    let ui = Caller::Ui;
    let counts = engine.library_counts(&ui, NoInput {}).expect("counts");
    for t in &counts.tags {
        asks.push(QueryAssetsArgs {
            tags: Some(vec![t.key.clone()]),
            sort: Some("name".into()),
            ..Default::default()
        });
    }
    for l in &counts.libraries {
        asks.push(QueryAssetsArgs {
            library_ids: Some(vec![l.id]),
            limit: Some(2),
            ..Default::default()
        });
    }
    for args in &asks {
        agree(&engine, args);
    }
    let packages: Vec<i64> = engine
        .package_overview()
        .expect("packs")
        .packages
        .iter()
        .map(|p| p.id)
        .collect();
    let reach = screens_agree(&engine, &every, &packages, "on the fixture");
    assert!(
        reach.on_disk > 0 && reach.folders > 0,
        "the fixture's loose files and pack folders were compared: {reach:?}"
    );
    engine
        .trash_assets(
            &ui,
            AssetIdsArgs {
                asset_ids: ids[..2].to_vec(),
            },
        )
        .expect("trash");
    counts_agree(&engine, "after a trash");
    for args in &asks {
        agree(&engine, args);
    }
    screens_agree(&engine, &every, &packages, "after a trash");
}
