//! The Library's reads, held to what they answered when the snapshot answered them (v2 P8,
//! `docs/superpowers/plans/2026-11-22-v2-p8-read-model.md`).
//!
//! Every Library read moved from the read model's snapshot to SQL (`read_sql`), and each move was
//! proven by asking both the same questions and requiring the same JSON (git history: the
//! `*_snapshot` oracles, `screens_agree`). Those answers were then recorded — the fixture catalog
//! and four randomized ones built to disagree where two read paths could
//! (`tests/support/synthetic.rs`: non-ASCII case, dotted names, unknown codes, missing files,
//! lost locators, trashed favourites, kept and stale duplicate groups, near-duplicate hashes,
//! imports, a shared pack name), before and after writes — and the snapshot was deleted. What
//! is here asks the same questions of SQL alone and requires the recorded answer.
//!
//! Only `synthetic-1..4.json` are still snapshot-proven (less their three package questions,
//! re-blessed for the pack-id fix); `fixture.json` was re-recorded after the snapshot was
//! deleted, so it guards against regressions only.
//!
//! AI mode is not asked here: these engines have no query encoder, so it would rank by name.
//! (It once loaded the machine's installed models; since ADR-0037 it uses the engine's encoder,
//! and `ops/tests_ai_match.rs` asks it with a stand-in.)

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
        engine.wait_settled(crate::START_UP_BOUND),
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
    job: crate::read_sql::ThumbJob,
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
        folder: None,
        subtree: None,
    }
}

/// Star ten assets, trash four of them, keep a duplicate group of each kind and tag the ten:
/// the screens' own writes. Answers the ten.
fn write_some(engine: &Engine, synth: &synthetic::Synth) -> Vec<i64> {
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
                        member_id: None,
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
    ids
}

fn package_ids(engine: &Engine) -> Vec<i64> {
    engine
        .package_overview()
        .expect("packs")
        .packages
        .iter()
        .map(|p| p.id)
        .collect()
}

/// The questions asked of the fixture: each facet, each sort's edge, each tag and library.
fn fixture_asks(engine: &Engine) -> Vec<QueryAssetsArgs> {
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
    asks
}

// ── Recorded answers ──────────────────────────────────────────────────────────────────────────
//
// What every Library read answers on the fixture catalog and on four synthetic ones, before and
// after writes — recorded while the snapshot still answered the same (each recorded question was
// first asked of the snapshot too), so the recording *is* the snapshot's contract, kept now the
// snapshot is gone. One digest per question: the whole answers of the fixture alone run to most
// of a megabyte.
//
// A change that moves an answer fails here and names the question. If the move is intended,
// review it and record again: `LODESTASH_BLESS=1 cargo test -p lodestash-engine --lib
// answers_as_recorded` (it writes `tests/golden/read_model/`; nothing else does).

fn golden_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/read_model")
}

/// `v` without what differs between two builds of one catalog: the temp folder it was built in
/// (`<root>`), the path separator, timestamps (`*_at`) and uuids.
fn normalized(v: Value, root: &str) -> Value {
    match v {
        // A path as `Debug` spells it doubles its separators.
        Value::String(s) => Value::String(
            s.replace(&root.replace('\\', "\\\\"), "<root>")
                .replace(root, "<root>")
                .replace(&root.replace('\\', "/"), "<root>")
                .replace("\\\\", "/")
                .replace('\\', "/"),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(|x| normalized(x, root)).collect()),
        Value::Object(m) => Value::Object(
            m.into_iter()
                .filter(|(k, _)| !k.ends_with("_at") && k != "uuid")
                .map(|(k, x)| (k, normalized(x, root)))
                .collect(),
        ),
        other => other,
    }
}

fn answer<T: serde::Serialize>(r: Result<T, lodestash_protocol::ApiError>) -> Value {
    match r {
        Ok(v) => serde_json::json!({ "ok": wire(v) }),
        Err(e) => serde_json::json!({ "err": wire(e) }),
    }
}

/// Every page of `args`.
fn walk(engine: &Engine, args: &QueryAssetsArgs) -> Value {
    let mut pages = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let q = QueryAssetsArgs {
            cursor: cursor.clone(),
            ..args.clone()
        };
        let page = engine.library_query(q);
        cursor = page.as_ref().ok().and_then(|p| p.next_cursor.clone());
        pages.push(answer(page));
        if cursor.is_none() || pages.len() > 2_000 {
            return Value::Array(pages);
        }
    }
}

/// What the byte routes read about one asset, spelled out.
fn media_answer(engine: &Engine, id: i64) -> Value {
    let found = engine
        .library_row(id, |cat, row, ws| {
            let job = crate::read_sql::thumb_job(cat, row, Some(ws)).expect("job");
            let slots = cat
                .model_slot_texture_paths(id, Some(ws))
                .unwrap_or_default();
            let svg = cat.vector_preview(id).ok().flatten().map(|(s, _)| s);
            Ok(media_of(job, slots.into_iter().collect(), svg))
        })
        .expect("a row read");
    wire(found.map(|(row, media)| (row.media_type().map(|m| format!("{m:?}")), row.path, media)))
}

/// Every Library read about the catalog at `root`, keyed by question.
fn record(
    engine: &Engine,
    root: &Path,
    ids: &[i64],
    packages: &[i64],
    queries: &[QueryAssetsArgs],
    phase: &str,
    out: &mut std::collections::BTreeMap<String, Value>,
) {
    let root = root.to_string_lossy().into_owned();
    let mut put = |k: &str, v: Value| {
        out.insert(format!("{phase} · {k}"), normalized(v, &root));
    };
    put("library_counts", answer(engine.counts()));
    for (i, q) in queries.iter().enumerate() {
        let ask = serde_json::to_string(q).expect("args");
        put(&format!("query_assets {i:02} {ask}"), walk(engine, q));
    }
    for sort in ["default", "name", "size_desc", "size_asc", "tris"] {
        let q = QueryAssetsArgs {
            sort: Some(sort.into()),
            limit: Some(7),
            ..Default::default()
        };
        put(&format!("query_assets every {sort}"), walk(engine, &q));
    }
    let mut asked = ids.to_vec();
    asked.extend([0, -1, i64::MAX]);
    let each = |f: &dyn Fn(i64) -> Value| Value::Array(asked.iter().map(|&id| f(id)).collect());
    put("asset_detail", each(&|id| answer(engine.ui_detail(id))));
    put("reveal/open", each(&|id| answer(engine.shown_path(id))));
    put("byte routes", each(&|id| media_answer(engine, id)));
    put(
        "Delete's targets",
        Value::String(format!("{:?}", engine.delete_targets(&asked))),
    );
    put("staging_tray", answer(engine.tray()));
    put("list_collections", answer(engine.collections()));
    put("package_overview", answer(engine.package_overview()));
    let mut packs = packages.to_vec();
    packs.push(9_999);
    let per_pack = |f: &dyn Fn(i64) -> Value| Value::Array(packs.iter().map(|&p| f(p)).collect());
    put(
        "package_tree",
        per_pack(&|p| answer(engine.package_tree(p))),
    );
    put(
        "package_details",
        per_pack(&|p| answer(engine.package_details(p))),
    );
    for kind in ["exact", "near"] {
        for dismissed in ["hide", "include", "only"] {
            let args = DuplicatesArgs {
                kind: Some(kind.into()),
                dismissed: Some(dismissed.into()),
            };
            put(
                &format!("duplicate_groups {kind} {dismissed}"),
                answer(engine.duplicate_groups(args)),
            );
        }
    }
    put("library_stats", answer(engine.library_stats()));
    // The graph's asset nodes (API gaps 4) arrived after the snapshot's answers were recorded:
    // they are recorded on their own, so the rest of the graph is still held to the snapshot's.
    let mut graph = answer(engine.tag_graph());
    let assets = graph
        .get_mut("ok")
        .and_then(Value::as_object_mut)
        .and_then(|g| g.remove("assets"))
        .unwrap_or(Value::Null);
    put("tag_graph", graph);
    put("tag_graph assets", assets);
    put("list_sources", answer(engine.sources()));
    let rescans: Vec<Value> = engine
        .source_infos()
        .expect("sources")
        .iter()
        .map(|s| {
            let (known, excludes) = engine
                .known_to_rescan(Path::new(&s.root_path))
                .expect("rescan");
            let mut known: Vec<_> = known.into_iter().collect();
            known.sort();
            Value::String(format!("{}: {known:?} {excludes:?}", s.name))
        })
        .collect();
    put("rescan", Value::Array(rescans));
}

/// Compare `got` with what `name` recorded — one BLAKE3 per question — or record it, under
/// `LODESTASH_BLESS`. When answers moved, the moved ones are written out whole beside the temp
/// folder's other files, and the failure says where.
fn recorded(name: &str, got: std::collections::BTreeMap<String, Value>) {
    let digest = |v: &Value| {
        let text = serde_json::to_string(v).expect("json");
        Value::String(blake3::hash(text.as_bytes()).to_hex().to_string())
    };
    let digests: std::collections::BTreeMap<String, Value> =
        got.iter().map(|(k, v)| (k.clone(), digest(v))).collect();
    let path = golden_dir().join(format!("{name}.json"));
    if std::env::var_os("LODESTASH_BLESS").is_some() {
        std::fs::create_dir_all(golden_dir()).expect("golden dir");
        let text = serde_json::to_string_pretty(&digests).expect("json") + "\n";
        std::fs::write(&path, text).expect("record");
        return;
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} is not recorded ({e})", path.display()));
    let want: std::collections::BTreeMap<String, Value> =
        serde_json::from_str(&text).expect("a recording");
    let moved: std::collections::BTreeSet<&String> = want
        .keys()
        .chain(digests.keys())
        .filter(|k| want.get(*k) != digests.get(*k))
        .collect();
    if !moved.is_empty() {
        let now: std::collections::BTreeMap<&String, Option<&Value>> =
            moved.iter().map(|k| (*k, got.get(*k))).collect();
        let dump = std::env::temp_dir().join(format!("lodestash-moved-{name}.json"));
        let _ = std::fs::write(&dump, serde_json::to_string_pretty(&now).expect("json"));
        let first: Vec<&&String> = moved.iter().take(3).collect();
        panic!(
            "{} of {} recorded answers moved in {name}, first {first:?} — now as written to {}",
            moved.len(),
            want.len(),
            dump.display()
        );
    }
}

#[test]
fn the_fixture_catalog_answers_as_recorded() {
    let dir = tempfile::tempdir().expect("tmp");
    let built = fixture::build_with(dir.path(), true).expect("fixture");
    let engine = start(&built.cfg);
    assert!(keyed(&engine), "the recording is asked of the SQL path");
    let mut every: Vec<i64> = built.ids.values().copied().collect();
    every.extend(built.loose.iter().map(|(id, _, _)| *id));
    every.sort_unstable();
    let asks = fixture_asks(&engine);
    let packages = package_ids(&engine);
    let mut got = Default::default();
    record(
        &engine,
        dir.path(),
        &every,
        &packages,
        &asks,
        "as built",
        &mut got,
    );
    let mut trash: Vec<i64> = built.ids.values().copied().collect();
    trash.sort_unstable();
    engine
        .trash_assets(
            &Caller::Ui,
            AssetIdsArgs {
                asset_ids: trash[..2].to_vec(),
            },
        )
        .expect("trash");
    record(
        &engine,
        dir.path(),
        &every,
        &packages,
        &asks,
        "after a trash",
        &mut got,
    );
    recorded("fixture", got);
}

/// The synthetic catalog of `seed`, asked 30 random questions and every screen, before and after
/// [`write_some`]'s writes.
fn synthetic_answers(seed: u64) {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, synth) = synthetic_engine(dir.path(), 300, seed);
    assert!(keyed(&engine), "the recording is asked of the SQL path");
    let mut rng = Rng::new(seed * 31 + 7);
    let asks: Vec<QueryAssetsArgs> = (0..30).map(|_| random_args(&mut rng, &synth)).collect();
    let mut got = Default::default();
    let ids = &synth.asset_ids;
    record(
        &engine,
        dir.path(),
        ids,
        &synth.packages,
        &asks,
        "as built",
        &mut got,
    );
    write_some(&engine, &synth);
    record(
        &engine,
        dir.path(),
        ids,
        &synth.packages,
        &asks,
        "after writes",
        &mut got,
    );
    recorded(&format!("synthetic-{seed}"), got);
}

#[test]
fn a_synthetic_catalog_answers_as_recorded_1() {
    synthetic_answers(1);
}

#[test]
fn a_synthetic_catalog_answers_as_recorded_2() {
    synthetic_answers(2);
}

#[test]
fn a_synthetic_catalog_answers_as_recorded_3() {
    synthetic_answers(3);
}

#[test]
fn a_synthetic_catalog_answers_as_recorded_4() {
    synthetic_answers(4);
}

// ── Step 8: the order in SQL, against the order in Rust ──────────────────────────────────────
//
// With the name key stored (M41), `query_assets` orders, filters and cuts its page in SQL. The
// Rust path it replaced — every matching row's key computed and the page selected in Rust — still
// answers while a catalog from before M41 is being backfilled, so it is kept, and here it is the
// oracle: every page of every question, on catalogs built to disagree where the two could, must be
// the same page (ids, the cursor that ends it, the total). Then the recordings above, which the
// SQL path now answers, hold both to what the snapshot answered.

/// Is the SQL path the one the engine is answering from?
fn keyed(engine: &Engine) -> bool {
    engine
        .with_library_reader(|cat| Ok(cat.name_keys_complete().expect("keys")))
        .expect("reader")
}

/// Every page of each of `asks` from both paths, and from some cursors no walk produces; and the
/// first page again with its total cut at a few small caps, and counted exactly. Answers how many
/// pages were compared.
fn both_paths_agree(engine: &Engine, asks: &[QueryAssetsArgs], phase: &str) -> usize {
    use crate::read_sql::{listing_filter, query_in_rust, query_in_sql, TOTAL_CAP};
    assert!(
        keyed(engine),
        "{phase}: every row is keyed, so `query` takes the SQL path"
    );
    let tiers = engine.config_store().read(|c| c.size_tiers.normalized());
    engine
        .with_library_reader(|cat| {
            let mut pages = 0;
            for args in asks {
                let mut q = engine.parse_query(args).expect("parses").query;
                let Some(filter) = listing_filter(cat, &q).expect("filter") else {
                    continue; // no stored code matches: both answer the empty page before this
                };
                let search = !q.text.trim().is_empty();
                // A cursor before everything, past everything, and inside the name order.
                let mut cursors: Vec<Option<crate::read_sql::SortPosition>> = vec![
                    None,
                    Some((i64::MIN, String::new(), 0)),
                    Some((-1, "m".into(), 0)),
                    Some((0, "m".into(), i64::MAX)),
                    Some((i64::MAX, "m".into(), 0)),
                    Some((i64::MAX, "\u{10FFFF}".into(), i64::MAX)),
                ];
                while let Some(after) = cursors.pop() {
                    q.after = after;
                    let rust = query_in_rust(cat, &q, &tiers, filter.clone()).expect("rust");
                    let sql =
                        query_in_sql(cat, &q, &tiers, filter.clone(), TOTAL_CAP).expect("sql");
                    assert_eq!(sql, rust, "{phase}: {args:?} after {:?}", q.after);
                    // A total does not depend on the cursor: cut it on the first page only.
                    let caps: &[usize] = if q.after.is_none() { &[1, 7, 60] } else { &[] };
                    for &cap in caps {
                        let cut = query_in_sql(cat, &q, &tiers, filter.clone(), cap).expect("cut");
                        assert_eq!((&cut.ids, &cut.next), (&rust.ids, &rust.next), "cap {cap}");
                        let want = if search {
                            (rust.total, false) // a search counts every hit
                        } else {
                            (rust.total.min(cap), rust.total > cap)
                        };
                        assert_eq!(
                            (cut.total, cut.total_is_lower_bound),
                            want,
                            "{phase}: {args:?} cut at {cap}"
                        );
                        q.exact_total = true;
                        let exact =
                            query_in_sql(cat, &q, &tiers, filter.clone(), cap).expect("exact");
                        q.exact_total = false;
                        assert_eq!(exact, rust, "{phase}: {args:?} counted exactly");
                    }
                    pages += 1;
                    // Walk on from the first page only; the made-up cursors are one page each.
                    if cursors.is_empty() {
                        if let Some(next) = rust.next {
                            cursors.push(Some(next));
                        }
                    }
                }
            }
            Ok(pages)
        })
        .expect("reader")
}

/// The questions both paths are asked of a synthetic catalog: random ones, each sort walked
/// whole, and the ⚑ facets alone.
fn step8_asks(rng: &mut Rng, synth: &synthetic::Synth, random: usize) -> Vec<QueryAssetsArgs> {
    let mut asks: Vec<QueryAssetsArgs> = (0..random).map(|_| random_args(rng, synth)).collect();
    for sort in ["default", "name", "size_desc", "size_asc", "tris"] {
        for limit in [13, 50] {
            asks.push(QueryAssetsArgs {
                sort: Some(sort.into()),
                limit: Some(limit),
                ..Default::default()
            });
        }
    }
    let one = |v: &str| Some(vec![v.to_string()]);
    for b in ["le1k", "k1to3", "k3to6", "ge6k"] {
        asks.push(QueryAssetsArgs {
            tri_buckets: one(b),
            sort: Some("tris".into()),
            limit: Some(17),
            ..Default::default()
        });
    }
    for s in ["s", "m", "l", "xl"] {
        asks.push(QueryAssetsArgs {
            sizes: one(s),
            sort: Some("size_asc".into()),
            limit: Some(17),
            ..Default::default()
        });
    }
    asks
}

fn the_sql_order_answers_as_the_rust_order(seed: u64, n: usize, random: usize) {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, synth) = synthetic_engine(dir.path(), n, seed);
    // Triangle counts no measurement writes, which the Rust path reads through `max(0) as u32`:
    // negative, past `u32` (cut to its low 32 bits — into each bucket), and one at `u32::MAX`.
    // Only here: the recordings above are of the catalog as built.
    rusqlite::Connection::open(&EngineConfig::under(dir.path()).catalog)
        .expect("raw")
        .execute_batch(
            "UPDATE asset SET tri_count = CASE id % 7
                 WHEN 0 THEN -id
                 WHEN 1 THEN 4294967296 + id % 1000
                 WHEN 2 THEN 4294967296 + 2000 + id % 2000
                 WHEN 3 THEN 8589934592 + 5000
                 WHEN 4 THEN 4294967295
                 ELSE tri_count END
              WHERE id % 5 = 0",
        )
        .expect("odd triangle counts");
    let mut rng = Rng::new(seed * 131 + 3);
    let asks = step8_asks(&mut rng, &synth, random);
    let before = both_paths_agree(&engine, &asks, "as built");
    write_some(&engine, &synth);
    let after = both_paths_agree(&engine, &asks, "after writes");
    assert!(
        before > asks.len() && after > asks.len(),
        "{before} / {after} pages"
    );
}

#[test]
fn the_sql_order_answers_as_the_rust_order_1() {
    the_sql_order_answers_as_the_rust_order(1, 300, 60);
}

#[test]
fn the_sql_order_answers_as_the_rust_order_2() {
    the_sql_order_answers_as_the_rust_order(2, 300, 60);
}

#[test]
fn the_sql_order_answers_as_the_rust_order_3() {
    the_sql_order_answers_as_the_rust_order(3, 300, 60);
}

#[test]
fn the_sql_order_answers_as_the_rust_order_4() {
    the_sql_order_answers_as_the_rust_order(4, 300, 60);
}

/// A larger catalog: many rows to one name key, pages that end inside a run of ties.
#[test]
fn the_sql_order_answers_as_the_rust_order_at_2000() {
    the_sql_order_answers_as_the_rust_order(5, 2_000, 12);
}

/// A catalog from before M41 — every key missing — is backfilled by the idle writer within
/// seconds, unasked, and every page is then the same, read from SQL. The keys it writes are the
/// ones the writers wrote. (Until then the Rust path answers: `query` checks before each page.)
#[test]
fn the_idle_writer_backfills_a_catalog_from_before_m41() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, synth) = synthetic_engine(dir.path(), 300, 6);
    let mut rng = Rng::new(61);
    let asks: Vec<QueryAssetsArgs> = (0..30).map(|_| random_args(&mut rng, &synth)).collect();
    let walk_all = || -> Vec<Value> { asks.iter().map(|q| walk(&engine, q)).collect() };
    let keys = || -> Vec<(i64, Option<String>)> {
        let raw =
            rusqlite::Connection::open(&EngineConfig::under(dir.path()).catalog).expect("raw");
        let mut stmt = raw
            .prepare("SELECT id, name_key FROM asset ORDER BY id")
            .expect("prep");
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("keys")
            .map(|r| r.expect("key"))
            .collect();
        rows
    };
    let from_sql = walk_all();
    let written = keys();
    rusqlite::Connection::open(&EngineConfig::under(dir.path()).catalog)
        .expect("raw")
        .execute_batch("UPDATE asset SET name_key = NULL")
        .expect("as M41 leaves a catalog");
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while !keyed(&engine) {
        assert!(
            std::time::Instant::now() < deadline,
            "the idle writer never backfilled"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(keys(), written, "the backfill writes the writers' keys");
    assert_eq!(walk_all(), from_sql, "every page, from SQL again");
}

/// Two packs of one name are two packs: the Packages screen's figures, the pack browser's tree and
/// its HEAVIEST IN PACK are each pack's own, as the Library's `package_id` filter counts them —
/// not the sum of every pack that shares the name. (They were keyed by name.)
#[test]
fn two_packs_of_one_name_each_count_their_own() {
    let dir = tempfile::tempdir().expect("tmp");
    let (engine, synth) = synthetic_engine(dir.path(), 300, 1);
    let (&first, &last) = (
        synth.packages.first().expect("packs"),
        synth.packages.last().expect("packs"),
    );
    let rows = engine.package_overview().expect("overview").packages;
    let row = |id: i64| rows.iter().find(|r| r.id == id).expect("listed");
    let (a, b) = (row(first), row(last));
    assert_ne!(first, last);
    assert_eq!(a.name, b.name, "the synthetic catalog shares one name");
    let own = |id: i64| {
        engine
            .library_query(QueryAssetsArgs {
                package_id: Some(id),
                limit: Some(1),
                ..Default::default()
            })
            .expect("query")
            .total
    };
    for r in &rows {
        assert_eq!(
            r.count,
            own(r.id),
            "pack {} ({}) counts its own rows",
            r.id,
            r.name
        );
        let typed: usize = r.by_type.iter().map(|t| t.count).sum();
        assert_eq!(
            typed, r.count,
            "pack {}'s per-type rows add up to its count",
            r.id
        );
    }
    assert!(
        a.count > 0 && b.count > 0,
        "both same-named packs have rows"
    );
    for id in [first, last] {
        let tree = engine.package_tree(id).expect("tree").folders;
        let top: usize = tree
            .iter()
            .filter(|n| n.depth == 1)
            .map(|n| n.recursive)
            .sum();
        assert!(top <= own(id), "pack {id}'s tree holds only its own rows");
        let details = engine.package_details(id).expect("details");
        assert!(!details.heaviest.is_empty());
        for s in &details.heaviest {
            assert_eq!(
                s.package.as_ref().map(|p| p.id),
                Some(id),
                "HEAVIEST IN PACK {id} lists only its own assets"
            );
        }
        assert!(details.imported_anywhere <= own(id));
    }
}
