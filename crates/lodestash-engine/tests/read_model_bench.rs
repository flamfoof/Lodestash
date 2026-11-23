//! What a Library read costs on a large catalog (P8 read-model plan,
//! `docs/superpowers/plans/2026-11-22-v2-p8-read-model.md`, "The problem, measured").
//!
//! Ignored: it builds a 100k-asset catalog (about a minute) and is a measurement, not a check.
//!
//! ```text
//! cargo test -p lodestash-engine --release --test read_model_bench -- --ignored --nocapture
//! ```
//!
//! `LODESTASH_BENCH_ASSETS` sets the size (default 100000). Everything is in a temp dir: the
//! catalog, the config, the caches. No model is loaded, nothing is identified or watched.
//!
//! Memory is the heap this process holds, counted by the allocator below — "retained" is what a
//! read leaves behind and "peak" its high-water mark. Only public operations are called, so the
//! same file measures a build from before the snapshot went (the plan's before/after tables).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use lodestash_engine::appraise::Models;
use lodestash_engine::protocol::dto::{
    AssetArgs, DuplicatesArgs, NoInput, QueryAssetsArgs, SetFavoriteArgs,
};
use lodestash_engine::protocol::{Caller, Operations};
use lodestash_engine::{Engine, EngineConfig, EngineStatus};

#[path = "support/synthetic.rs"]
mod synthetic;

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            let now = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = System.realloc(ptr, layout, new_size);
        if !p.is_null() {
            if new_size > layout.size() {
                let now = LIVE.fetch_add(new_size - layout.size(), Ordering::Relaxed)
                    + (new_size - layout.size());
                PEAK.fetch_max(now, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn mb(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// Median wall time of `runs` calls, and the heap the last call left behind and peaked at,
/// relative to the live heap before it.
fn measure<T>(runs: usize, mut f: impl FnMut() -> T) -> (Duration, isize, usize) {
    let mut times = Vec::new();
    let mut retained = 0isize;
    let mut peak = 0usize;
    for _ in 0..runs {
        let before = LIVE.load(Ordering::Relaxed);
        PEAK.store(before, Ordering::Relaxed);
        let t = Instant::now();
        let out = f();
        times.push(t.elapsed());
        retained = LIVE.load(Ordering::Relaxed) as isize - before as isize;
        peak = PEAK.load(Ordering::Relaxed) - before;
        drop(out);
    }
    times.sort();
    (times[times.len() / 2], retained, peak)
}

fn report(what: &str, (t, retained, peak): (Duration, isize, usize)) {
    println!(
        "| {what} | {:.1} ms | {:+.1} MB | {:.1} MB |",
        t.as_secs_f64() * 1000.0,
        retained as f64 / (1024.0 * 1024.0),
        mb(peak)
    );
}

#[test]
#[ignore = "a measurement: builds a 100k-asset catalog"]
fn what_a_library_read_costs() {
    let n: usize = std::env::var("LODESTASH_BENCH_ASSETS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let dir = tempfile::tempdir().expect("tmp");
    let cfg = EngineConfig::under(dir.path());
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("config");
    let t = Instant::now();
    let synth = synthetic::build(&cfg.catalog, n, 7);
    println!(
        "built {} assets in {:.1} s ({} bytes on disk)",
        synth.asset_ids.len(),
        t.elapsed().as_secs_f64(),
        std::fs::metadata(&cfg.catalog)
            .map(|m| m.len())
            .unwrap_or(0)
    );

    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(Duration::from_secs(60)),
        EngineStatus::Ready
    );
    let ui = Caller::Ui;
    // The first read after start (a snapshot build, where there was one).
    let cold = measure(1, || {
        engine
            .library_counts(&Caller::Ui, NoInput {})
            .expect("counts")
    });
    let page = |args: QueryAssetsArgs| {
        let e = engine.clone();
        move || e.query_assets(&Caller::Ui, args.clone()).expect("query")
    };
    let first = QueryAssetsArgs::default();
    let by_size = QueryAssetsArgs {
        sort: Some("size_desc".into()),
        ..Default::default()
    };
    let text = QueryAssetsArgs {
        text: Some("rock".into()),
        ..Default::default()
    };
    let models = QueryAssetsArgs {
        media_types: Some(vec!["model_3d".into()]),
        tri_buckets: Some(vec!["ge6k".into()]),
        ..Default::default()
    };
    let tagged = QueryAssetsArgs {
        tags: Some(vec!["stone".into()]),
        sort: Some("name".into()),
        ..Default::default()
    };
    let third_page = {
        let a = engine.query_assets(&ui, first.clone()).expect("p1");
        let b = engine
            .query_assets(
                &ui,
                QueryAssetsArgs {
                    cursor: a.next_cursor,
                    ..Default::default()
                },
            )
            .expect("p2");
        QueryAssetsArgs {
            cursor: b.next_cursor,
            ..Default::default()
        }
    };

    println!("\n| read ({n} assets) | median | heap retained | heap peak |");
    println!("|---|---|---|---|");
    report("first read after start (library_counts)", cold);
    report("query_assets, first page", measure(9, page(first.clone())));
    report(
        "query_assets, third page (cursor)",
        measure(9, page(third_page)),
    );
    report("query_assets, size_desc", measure(9, page(by_size)));
    report("query_assets, text \"rock\"", measure(9, page(text)));
    report("query_assets, models ≥6k tris", measure(9, page(models)));
    report(
        "query_assets, tag \"stone\", by name",
        measure(9, page(tagged)),
    );
    report(
        "library_counts",
        measure(9, || {
            engine.library_counts(&ui, NoInput {}).expect("counts")
        }),
    );

    // The screens that read the snapshot until P8 steps 5–6.
    let star = synth.asset_ids[synth.asset_ids.len() / 2];
    let dups = |kind: &str| DuplicatesArgs {
        kind: Some(kind.into()),
        dismissed: Some("include".into()),
    };
    report(
        "asset_detail",
        measure(9, || {
            engine
                .asset_detail(&ui, AssetArgs { id: star })
                .expect("detail")
        }),
    );
    report(
        "staging_tray",
        measure(9, || engine.staging_tray(&ui, NoInput {}).expect("tray")),
    );
    report(
        "library_stats",
        measure(9, || engine.library_stats(&ui, NoInput {}).expect("stats")),
    );
    report(
        "package_overview",
        measure(9, || {
            engine.package_overview(&ui, NoInput {}).expect("packages")
        }),
    );
    report(
        "duplicate_groups exact",
        measure(9, || {
            engine.duplicate_groups(&ui, dups("exact")).expect("dups")
        }),
    );
    report(
        "duplicate_groups near",
        measure(3, || {
            engine.duplicate_groups(&ui, dups("near")).expect("dups")
        }),
    );
    report(
        "tag_graph",
        measure(9, || engine.tag_graph(&ui, NoInput {}).expect("graph")),
    );

    // What the person waits for: star one asset, then the grid and its counts read again.
    let mut on = false;
    let mut write = || {
        on = !on;
        engine
            .set_favorite(
                &ui,
                SetFavoriteArgs {
                    asset_ids: vec![star],
                    on,
                },
            )
            .expect("star");
    };
    report(
        "after a write: query_assets, first page",
        measure(3, || {
            write();
            engine.query_assets(&ui, first.clone()).expect("query")
        }),
    );
    report(
        "after a write: library_counts",
        measure(3, || {
            write();
            engine.library_counts(&ui, NoInput {}).expect("counts")
        }),
    );
    report(
        "after a write: library_stats",
        measure(3, || {
            write();
            engine.library_stats(&ui, NoInput {}).expect("stats")
        }),
    );
    report(
        "after a write: package_overview",
        measure(3, || {
            write();
            engine.package_overview(&ui, NoInput {}).expect("packages")
        }),
    );
    report(
        "after a write: asset_detail",
        measure(3, || {
            write();
            engine
                .asset_detail(&ui, AssetArgs { id: star })
                .expect("detail")
        }),
    );
    report(
        "after a write: one asset_thumb",
        measure(3, || {
            write();
            // No file is on disk, so this answers an error — after the read it needed.
            engine.asset_thumb(&ui, AssetArgs { id: star }).is_ok()
        }),
    );
}

/// The SQL read path's queries one at a time, with their plans — where its time goes.
/// `LODESTASH_BENCH_KEEP=<dir>` keeps (and reuses) the catalog between runs.
#[test]
#[ignore = "a measurement: profiles the SQL read path's queries one by one"]
fn where_the_sql_read_spends_its_time() {
    let n: usize = std::env::var("LODESTASH_BENCH_ASSETS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let keep = std::env::var("LODESTASH_BENCH_KEEP")
        .ok()
        .map(std::path::PathBuf::from);
    let tmp = tempfile::tempdir().expect("tmp");
    let root = keep.unwrap_or_else(|| tmp.path().to_path_buf());
    let catalog = root.join("catalog.db");
    if !catalog.exists() {
        synthetic::build(&catalog, n, 7);
    }
    let cat = lodestash_core::catalog::Catalog::open_reader(&catalog).expect("reader");
    let raw = rusqlite::Connection::open(&catalog).expect("raw");
    let time = |what: &str, f: &mut dyn FnMut() -> usize| {
        let mut ts = Vec::new();
        let mut size = 0;
        for _ in 0..5 {
            let t = Instant::now();
            size = f();
            ts.push(t.elapsed());
        }
        ts.sort();
        println!(
            "| {what} | {:.1} ms | {size} |",
            ts[2].as_secs_f64() * 1000.0
        );
    };
    println!("| query | median | rows |\n|---|---|---|");
    let live = lodestash_core::catalog::ListingFilter::default();
    time("listing_keys (live)", &mut || {
        cat.listing_keys(&live).expect("keys").len()
    });
    // What a whole-library page is made of: the scan above, the count every page answers (all a
    // stored name key could not take away), and ordering the matches by name in Rust.
    time("library_live_count (a page's total alone)", &mut || {
        cat.library_live_count().expect("count")
    });
    let keys = cat.listing_keys(&live).expect("keys");
    time("name keys + select one page (Rust)", &mut || {
        let matched: Vec<_> = keys
            .iter()
            .map(|k| {
                let name = lodestash_engine::read_sql::grid_name(&k.rel_path).to_lowercase();
                ((0i64, name, k.asset_id), k.asset_id)
            })
            .collect();
        lodestash_engine::read_sql::keyset_page(matched, None, 100)
            .ids
            .len()
    });
    // Step 8 (M41): the same page with the name key stored — read off the index in name order,
    // one bounded scan in the others — and the total, capped and exact.
    use lodestash_core::catalog::ListingSort;
    let complete = cat.name_keys_complete().expect("keys");
    println!("| (name keys complete: {complete}) | | |");
    for (what, sort) in [
        (
            "listing_page, name order, 101 rows",
            ListingSort::Constant(0),
        ),
        ("listing_page, size_desc, 101 rows", ListingSort::SizeDesc),
        ("listing_page, size_asc, 101 rows", ListingSort::SizeAsc),
        ("listing_page, tris, 101 rows", ListingSort::TrisDesc),
    ] {
        time(what, &mut || {
            cat.listing_page(&live, sort, None, 101)
                .expect("page")
                .len()
        });
    }
    let deep = cat
        .listing_page(&live, ListingSort::Constant(0), None, 50_001)
        .expect("deep")
        .pop();
    time("listing_page, name order, page 500 (cursor)", &mut || {
        cat.listing_page(&live, ListingSort::Constant(0), deep.as_ref(), 101)
            .expect("page")
            .len()
    });
    let models_ge6k = lodestash_core::catalog::ListingFilter {
        media_types: vec!["model_3d".into()],
        tri_ranges: vec![(6001, None)],
        ..Default::default()
    };
    time("listing_page, models ≥6k, name order", &mut || {
        cat.listing_page(&models_ge6k, ListingSort::Constant(0), None, 101)
            .expect("page")
            .len()
    });
    time("listing_count, capped at 10,000", &mut || {
        cat.listing_count(&live, Some(10_000)).expect("count")
    });
    time("listing_count, exact", &mut || {
        cat.listing_count(&live, None).expect("count")
    });
    {
        // The backfill's slice, on a writing connection: 5,000 keys taken away, then put back.
        let mut w = lodestash_core::catalog::Catalog::open(&catalog).expect("writer");
        let unkey = rusqlite::Connection::open(&catalog).expect("raw");
        let mut ts = Vec::new();
        for _ in 0..5 {
            unkey
                .execute_batch(
                    "UPDATE asset SET name_key = NULL
                      WHERE id IN (SELECT id FROM asset ORDER BY id LIMIT 5000)",
                )
                .expect("unkey");
            let t = Instant::now();
            assert_eq!(w.backfill_name_keys(5_000).expect("backfill"), 5_000);
            ts.push(t.elapsed());
        }
        ts.sort();
        println!(
            "| backfill_name_keys(5,000), on the writer | {:.1} ms | 5000 |",
            ts[2].as_secs_f64() * 1000.0
        );
    }
    let trash = lodestash_core::catalog::ListingFilter {
        trashed: true,
        ..Default::default()
    };
    time("listing_keys (trash)", &mut || {
        cat.listing_keys(&trash).expect("keys").len()
    });
    let models = lodestash_core::catalog::ListingFilter {
        media_types: vec!["model_3d".into()],
        ..Default::default()
    };
    time("listing_keys (models)", &mut || {
        cat.listing_keys(&models).expect("keys").len()
    });
    let favorites = lodestash_core::catalog::ListingFilter {
        favorites_only: true,
        ..Default::default()
    };
    time("listing_keys (favourites)", &mut || {
        cat.listing_keys(&favorites).expect("keys").len()
    });
    let pack = lodestash_core::catalog::ListingFilter {
        package_id: Some(3),
        ..Default::default()
    };
    time("listing_keys (one pack)", &mut || {
        cat.listing_keys(&pack).expect("keys").len()
    });
    time("library_tallies", &mut || {
        cat.library_tallies().expect("tallies").len()
    });
    time("library_duplicate_members", &mut || {
        cat.library_duplicate_members().expect("dups").len()
    });
    time("source_infos", &mut || {
        cat.source_infos().expect("sources").len()
    });
    time("tag_usage(500)", &mut || {
        cat.tag_usage(500).expect("tags").len()
    });
    time("staged_library_ids", &mut || {
        cat.staged_library_ids().expect("staged").len()
    });
    time("status_codes", &mut || {
        cat.status_codes().expect("codes").len()
    });
    time("search_assets(rock)", &mut || {
        cat.search_assets("rock", 100_000)
            .expect("search")
            .unwrap_or_default()
            .len()
    });
    for sql in [
        "SELECT content_hash FROM asset WHERE content_hash IS NOT NULL AND deleted_at IS NULL
          GROUP BY content_hash HAVING COUNT(*) > 1",
        "SELECT DISTINCT status FROM asset",
    ] {
        let mut stmt = raw
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("plan");
        let plan: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(3))
            .expect("plan rows")
            .map(|r| r.expect("plan row"))
            .collect();
        println!("plan: {sql}\n  {}", plan.join("\n  "));
    }
}
