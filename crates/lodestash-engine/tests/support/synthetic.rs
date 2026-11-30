//! A synthetic catalog of any size, for the read-model equivalence tests and the rebuild benchmark
//! (P8 read-model plan, `docs/superpowers/plans/2026-11-22-v2-p8-read-model.md`).
//!
//! Built through the catalog's own writing methods where they exist — sources, crawls, packs,
//! in-pack mints, tags, previews, collections, the staging tray, failures, kept duplicate groups —
//! so the rows have the shapes the app writes. Then one raw pass randomises what no single method
//! sets in bulk (status, favourite, trash, metrics, sizes, the missing flag, a deleted file, two
//! media types this build does not know, perceptual hashes near and far apart, imports into the
//! active project and another, two packs of one name), including combinations the app would
//! rarely produce: the point is to find where two read paths disagree, not to look like one
//! person's library.
//!
//! Everything lives under the directory it is given. Nothing on disk is needed beyond the catalog:
//! the library roots are paths, not folders.
//!
//! **Settled.** An engine started on it finds no appraisal work: the dirty flags are clear and
//! measured at this build's version, a `discovered` asset keeps its metrics flag but carries the
//! metrics failure that keeps it off the queue, a model the preview stage would draw has "nothing
//! to draw", and the statuses are promoted already. So the catalog does not move under a test
//! comparing two reads, or under a measurement.

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{
    AssetMetrics, Catalog, CrawlRecord, FailureKind, InPackClass, PackageEntryRecord, StageKey,
    TagAssignment,
};

/// splitmix64: deterministic per seed, no dependency.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    /// True with probability `pct`/100.
    pub fn pct(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

/// Stems chosen to stress the name key: case, non-ASCII case folding (`Ä`, `ß`, `İ`, `Σ`), digits,
/// spaces, a leading dot, several dots, a trailing dot, and the same name in many folders.
const WORDS: &[&str] = &[
    "rock",
    "Rock",
    "ROCK",
    "tree",
    "Tree_Oak",
    "wall",
    "wall pillar",
    "Ärger",
    "ärger",
    "Straße",
    "STRASSE",
    "İstanbul",
    "istanbul",
    "Σίσυφος",
    "σίσυφος",
    "crate",
    "Crate",
    "barrel_01",
    "barrel_10",
    "barrel_2",
    "zz",
    "a",
    "A",
    "Ω",
    "émoji_🙂",
    "file.name",
    ".hidden",
    "trailing.",
    "x.tar",
    "noext",
];

/// `(extension, media type)` — an extension per type, and a type the build does not know.
const KINDS: &[(&str, &str)] = &[
    ("fbx", "model_3d"),
    ("png", "texture"),
    ("wav", "audio"),
    ("jpg", "image"),
    ("png", "sprite"),
    ("mat", "material"),
    ("ttf", "font"),
];

const TAGS: &[(&str, &str)] = &[
    ("free", "stone"),
    ("free", "wood"),
    ("material", "stone"),
    ("mood", "free"),
    ("free", "free"),
    ("subject", "rock"),
    ("subject", "tree"),
    ("style", "lowpoly"),
    ("style", "Stylized"),
    ("free", "metal"),
    ("free", "ärger"),
];

/// What was built, for the tests that want to aim at it.
pub struct Synth {
    pub catalog: PathBuf,
    pub sources: Vec<i64>,
    pub packages: Vec<i64>,
    pub collections: Vec<i64>,
    pub asset_ids: Vec<i64>,
    pub tag_values: Vec<String>,
}

fn name(rng: &mut Rng, i: usize) -> String {
    let w = rng.pick(WORDS).to_string();
    // Most stems repeat across folders; some carry a number so the library is not all ties.
    match rng.below(4) {
        0 => w,
        1 => format!("{w}_{}", rng.below(50)),
        2 => format!("{w} {i}"),
        _ => format!("{w}{}", rng.below(5)),
    }
}

fn rel(rng: &mut Rng, i: usize) -> (String, String, &'static str) {
    let (ext, media) = *rng.pick(KINDS);
    let stem = name(rng, i);
    // Folders are unique per index so a crawl's `(source, rel_path)` never collides.
    let dir = format!("d{}/s{}", i % 37, i);
    let file = if stem.ends_with('.') || stem == "noext" {
        stem.clone()
    } else {
        format!("{stem}.{ext}")
    };
    (format!("{dir}/{file}"), stem, media)
}

fn hash(rng: &mut Rng, i: usize) -> Option<String> {
    match rng.below(20) {
        0 => None,
        // A small shared pool: exact-duplicate groups, some across packs.
        1..=3 => Some(format!("dup-{}", rng.below(12))),
        _ => Some(format!("h-{i}")),
    }
}

/// Build a catalog of about `n` assets at `catalog` (which must not exist yet); its library roots
/// and pack paths are named under the catalog's folder.
pub fn build(catalog: &Path, n: usize, seed: u64) -> Synth {
    let catalog = catalog.to_path_buf();
    assert!(
        !catalog.exists(),
        "the synthetic catalog is only built fresh"
    );
    let dir = catalog.parent().expect("a folder").to_path_buf();
    std::fs::create_dir_all(&dir).expect("the catalog's folder");
    let dir = dir.as_path();
    let mut rng = Rng::new(seed);
    let mut cat = Catalog::open(&catalog).expect("open");
    cat.seed_media_types().expect("media types");

    let nsources = 3 + rng.below(3) as usize;
    let mut sources = Vec::new();
    for s in 0..nsources {
        let root = dir.join(format!("lib{s}"));
        let kind = if s == 0 {
            "asset_store_cache"
        } else {
            "folder"
        };
        sources.push(
            cat.upsert_import_source(&format!("Lib {s}"), &root.to_string_lossy(), kind)
                .expect("source"),
        );
    }

    // ~28% loose, ~60% in-pack, ~12% extracted — a real library is 72% in-pack.
    let loose = n * 28 / 100;
    let extracted = n * 12 / 100;
    let in_pack = n - loose - extracted;
    let mut i = 0usize;

    // Ordered, so the assets are minted — and numbered — the same way every build.
    let mut records_by_source: std::collections::BTreeMap<i64, Vec<CrawlRecord>> =
        Default::default();
    for _ in 0..loose {
        let (rel_path, stem, media) = rel(&mut rng, i);
        let src = *rng.pick(&sources);
        records_by_source.entry(src).or_default().push(CrawlRecord {
            rel_path,
            name: stem,
            media_type: media.into(),
            size_bytes: rng.below(50_000_000) as i64,
            mtime: 1_700_000_000 + rng.below(1_000_000) as i64,
            workspace_rel: None,
            content_hash: hash(&mut rng, i),
        });
        i += 1;
    }
    for (src, records) in &records_by_source {
        for chunk in records.chunks(5_000) {
            cat.record_crawl(*src, None, chunk).expect("crawl");
        }
    }

    let per_pack = (n / 40).clamp(5, 2_000);
    let mut packages = Vec::new();
    let new_pack = |cat: &Catalog, rng: &mut Rng, k: usize| -> (i64, i64) {
        let src = *rng.pick(&sources);
        let path = dir.join(format!("lib-pack-{k}.unitypackage"));
        let id = cat
            .upsert_package(
                src,
                &path.to_string_lossy(),
                &format!("Pack {k} {}", rng.pick(WORDS)),
                Some("Publisher"),
                None,
            )
            .expect("package");
        (id, src)
    };
    let mut k = 0;
    let mut left = extracted;
    while left > 0 {
        let (pack, src) = new_pack(&cat, &mut rng, k);
        packages.push(pack);
        k += 1;
        let take = left.min(per_pack);
        let records: Vec<CrawlRecord> = (0..take)
            .map(|_| {
                let (rel_path, stem, media) = rel(&mut rng, i);
                i += 1;
                CrawlRecord {
                    workspace_rel: Some(format!("ws/p{pack}/{rel_path}")),
                    rel_path,
                    name: stem,
                    media_type: media.into(),
                    size_bytes: rng.below(50_000_000) as i64,
                    mtime: 1_700_000_000 + rng.below(1_000_000) as i64,
                    content_hash: hash(&mut rng, i),
                }
            })
            .collect();
        cat.record_crawl(src, Some(pack), &records)
            .expect("extracted crawl");
        left -= take;
    }
    let mut left = in_pack;
    while left > 0 {
        let (pack, _) = new_pack(&cat, &mut rng, k);
        packages.push(pack);
        k += 1;
        let take = left.min(per_pack);
        let mut entries = Vec::new();
        let mut classified = HashMap::new();
        for e in 0..take {
            let (rel_path, stem, media) = rel(&mut rng, i);
            i += 1;
            let guid = format!("{pack:08x}{e:024x}");
            entries.push(PackageEntryRecord {
                guid: guid.clone(),
                pathname: Some(format!("Assets/{rel_path}")),
                tar_offset: Some(rng.below(1 << 30) as i64),
                size_bytes: Some(rng.below(10_000_000) as i64),
                color_space: None,
                measure: Default::default(),
            });
            classified.insert(
                guid,
                InPackClass {
                    name: stem,
                    media_type: media.into(),
                },
            );
        }
        cat.record_package_entries(pack, &entries).expect("entries");
        cat.mint_in_pack_assets(pack, &classified).expect("mint");
        left -= take;
    }

    let asset_ids: Vec<i64> = {
        let mut ids = Vec::new();
        for s in &sources {
            ids.extend(
                cat.assets_for_source(*s)
                    .expect("ids")
                    .into_iter()
                    .map(|a| a.asset_id),
            );
        }
        ids.sort_unstable();
        ids
    };

    // Metrics: triangles for some, across every bucket; none for the rest.
    for &id in &asset_ids {
        if rng.pct(45) {
            let tri = match rng.below(6) {
                0 => 0,
                1 => rng.below(500) as i64,
                2 => rng.below(5_000) as i64,
                3 => rng.below(50_000) as i64,
                4 => rng.below(500_000) as i64,
                _ => 1_000_000 + rng.below(9_000_000) as i64,
            };
            cat.set_metrics(
                id,
                AssetMetrics {
                    tri_count: Some(tri),
                    width_px: rng.pct(50).then(|| rng.below(4096) as i64),
                    height_px: rng.pct(50).then(|| rng.below(4096) as i64),
                    duration_ms: rng.pct(20).then(|| rng.below(600_000) as i64),
                },
            )
            .expect("metrics");
        }
    }

    // Tags: by hand, by the AI, or both (the same value twice on one asset).
    for &id in &asset_ids {
        if !rng.pct(40) {
            continue;
        }
        let pick = |rng: &mut Rng| {
            let (ns, v) = *rng.pick(TAGS);
            TagAssignment {
                namespace: ns.into(),
                value: v.into(),
                confidence: None,
            }
        };
        let manual: Vec<TagAssignment> = (0..1 + rng.below(3)).map(|_| pick(&mut rng)).collect();
        cat.set_tags(id, "manual", None, &manual).expect("tags");
        if rng.pct(30) {
            let mut ai: Vec<TagAssignment> =
                (0..1 + rng.below(2)).map(|_| pick(&mut rng)).collect();
            for t in &mut ai {
                t.confidence = Some(0.5);
            }
            cat.set_tags(id, "ai", Some("synthetic"), &ai)
                .expect("ai tags");
        }
    }

    for &id in &asset_ids {
        if rng.pct(20) {
            cat.set_vector_preview(id, "<svg/>", 1, "synthetic")
                .expect("preview");
        }
    }

    let mut collections = Vec::new();
    for c in 0..2 {
        let col = cat
            .create_collection(&format!("Collection {c}"))
            .expect("collection");
        for _ in 0..(asset_ids.len() / 50).clamp(3, 200) {
            cat.collection_add_asset(col, *rng.pick(&asset_ids))
                .expect("member");
        }
        collections.push(col);
    }
    let project = cat
        .register_project_with(
            &dir.join("Project").to_string_lossy(),
            None,
            None,
            None,
            None,
        )
        .expect("project");
    cat.set_active_project(project).expect("active");
    let tray = cat.ensure_active_staging_tray().expect("tray");
    for _ in 0..(asset_ids.len() / 40).clamp(3, 100) {
        cat.collection_add_asset(tray, *rng.pick(&asset_ids))
            .expect("stage");
    }

    for &id in &asset_ids {
        if rng.pct(3) {
            let stage = *rng.pick(&StageKey::ALL);
            let kind = *rng.pick(&[
                FailureKind::Unreachable,
                FailureKind::Unreadable,
                FailureKind::Failed,
            ]);
            cat.record_stage_failure(id, stage, kind, "synthetic")
                .expect("failure");
        }
    }
    drop(cat);

    // The raw pass: what no single writing method sets in bulk.
    let mut conn = rusqlite::Connection::open(&catalog).expect("raw");
    let tx = conn.transaction().expect("raw tx");
    // Two codes this build does not know: screens that fold by type merge them into one row.
    tx.execute(
        "INSERT OR IGNORE INTO media_type (code, label) VALUES ('video', 'Video'), ('gizmo', 'G')",
        [],
    )
    .expect("unknown media types");
    let code_id = |code: &str| -> i64 {
        tx.query_row("SELECT id FROM media_type WHERE code = ?1", [code], |r| {
            r.get(0)
        })
        .expect("media type id")
    };
    let (video, gizmo) = (code_id("video"), code_id("gizmo"));
    {
        let mut asset = tx
            .prepare(
                "UPDATE asset SET status = ?2, favorite = ?3, deleted_at = ?4,
                        media_type_id = COALESCE(?5, media_type_id) WHERE id = ?1",
            )
            .expect("asset update");
        let mut file = tx
            .prepare(
                "UPDATE asset_file SET size_bytes = ?2, missing = ?3
                  WHERE id = (SELECT primary_file_id FROM asset WHERE id = ?1)",
            )
            .expect("file update");
        for &id in &asset_ids {
            let status = *rng.pick(&[
                "discovered",
                "indexed",
                "identified",
                "confirmed",
                "discovered",
                "identified",
            ]);
            let status = if rng.pct(1) { "bogus" } else { status };
            let favorite = rng.pct(10) as i64;
            let deleted = rng.pct(8).then(|| 1_700_000_000 + rng.below(1000) as i64);
            let media = rng
                .pct(2)
                .then_some(if id % 2 == 0 { video } else { gizmo });
            asset
                .execute(rusqlite::params![id, status, favorite, deleted, media])
                .expect("asset row");
            let size: Option<i64> = match rng.below(50) {
                0 => None,
                1 => Some(-5),
                2 => Some(0),
                _ => Some(rng.below(60_000_000) as i64),
            };
            file.execute(rusqlite::params![id, size, rng.pct(2) as i64])
                .expect("file row");
        }
    }
    // Nothing left for the appraisal lane (see the module note) — measured for this build's facets,
    // so the idle lane's re-measure finds nothing either.
    tx.execute(
        "UPDATE asset SET embedding_dirty = 0, tags_dirty = 0, deps_dirty = 0,
                          metrics_version = ?1, metrics_dirty = (status = 'discovered')",
        [lodestash_core::catalog::METRICS_VERSION],
    )
    .expect("settle the flags");
    // A loose file the person deleted (ADR-0027), and an in-pack asset whose locator is gone:
    // both leave the library's rows.
    tx.execute(
        "UPDATE asset SET file_deleted_at = 1700000000
          WHERE package_id IS NULL AND id % 97 = 3",
        [],
    )
    .expect("deleted files");
    tx.execute(
        "UPDATE asset_file SET package_entry_id = NULL
          WHERE workspace_rel IS NULL AND package_entry_id IS NOT NULL AND id % 89 = 5",
        [],
    )
    .expect("lost locators");
    // Triangle counts no measurement writes, but a column can hold: negative, and past `u32`.
    tx.execute(
        "UPDATE asset SET tri_count = CASE WHEN id % 2 = 0 THEN -7 ELSE 5000000000 END
          WHERE id % 53 = 1",
        [],
    )
    .expect("odd triangle counts");
    // Trashed assets in the tray and a collection: membership outlives a trash.
    tx.execute(
        "INSERT OR IGNORE INTO collection_asset (collection_id, asset_id, added_at)
         SELECT c.id, a.id, 1700000000 FROM collection c
           JOIN (SELECT id FROM asset WHERE deleted_at IS NOT NULL ORDER BY id LIMIT 4) a",
        [],
    )
    .expect("trashed members");
    tx.commit().expect("raw commit");
    drop(conn);

    let cat = Catalog::open(&catalog).expect("reopen");
    {
        let r = rusqlite::Connection::open(&catalog).expect("raw read");
        let ids = |sql: &str| -> Vec<i64> {
            let mut stmt = r.prepare(sql).expect("prep");
            let rows = stmt.query_map([], |row| row.get(0)).expect("query");
            rows.collect::<Result<_, _>>().expect("rows")
        };
        for id in ids("SELECT id FROM asset WHERE metrics_dirty = 1") {
            cat.record_stage_failure(id, StageKey::Metrics, FailureKind::Unreachable, "synthetic")
                .expect("metrics failure");
        }
        for id in ids("SELECT a.id FROM asset a
               JOIN media_type mt ON mt.id = a.media_type_id
               JOIN asset_file af ON af.id = a.primary_file_id
              WHERE mt.code = 'model_3d'
                AND NOT EXISTS (SELECT 1 FROM asset_preview p WHERE p.asset_id = a.id)")
        {
            cat.record_stage_failure(
                id,
                StageKey::Preview,
                FailureKind::NothingToDraw,
                "synthetic",
            )
            .expect("nothing to draw");
        }
    }
    cat.promote_statuses().expect("promote");
    // Every live hash group, whatever kind of row its members are: a kept group is remembered by
    // its whole member set.
    let mut by_hash: HashMap<String, Vec<i64>> = HashMap::new();
    {
        let r = rusqlite::Connection::open(&catalog).expect("raw read");
        let mut stmt = r
            .prepare(
                "SELECT content_hash, id FROM asset
                  WHERE deleted_at IS NULL AND content_hash IS NOT NULL",
            )
            .expect("prep");
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .expect("query");
        for row in rows {
            let (h, id) = row.expect("row");
            by_hash.entry(h).or_default().push(id);
        }
    }
    let mut groups: Vec<Vec<i64>> = by_hash.into_values().filter(|g| g.len() > 1).collect();
    groups.sort();
    // Three kept whole, one kept by a set that is no longer the group's.
    for g in groups.iter().take(3) {
        cat.set_duplicate_dismissed("exact", g, true)
            .expect("keep both");
    }
    if let Some(g) = groups.get(3).filter(|g| g.len() > 2) {
        cat.set_duplicate_dismissed("exact", &g[..2], true)
            .expect("stale keep");
    }
    drop(cat);

    // What the whole-library screens read besides the rows (P8 step 6): perceptual hashes for
    // the near-duplicate review, imports for a pack's figures, and two packs of one name.
    let mut conn = rusqlite::Connection::open(&catalog).expect("raw");
    let tx = conn.transaction().expect("raw tx");
    {
        // Hashes drawn from a small pool with a few bits flipped: groups within 6 bits, pairs
        // just outside, chains that join only through a third. One hash that does not parse.
        let pool: Vec<u64> = (0..12).map(|_| rng.next()).collect();
        let mut phash = tx
            .prepare(
                "UPDATE asset_file SET perceptual_hash = ?2
                  WHERE id = (SELECT primary_file_id FROM asset WHERE id = ?1)",
            )
            .expect("phash update");
        for &id in &asset_ids {
            if !rng.pct(30) {
                continue;
            }
            let mut h = *rng.pick(&pool);
            for _ in 0..rng.below(9) {
                h ^= 1 << rng.below(64);
            }
            phash
                .execute(rusqlite::params![id, format!("{h:016x}")])
                .expect("phash");
        }
        if let Some(&id) = asset_ids.get(1) {
            phash
                .execute(rusqlite::params![id, "zz00000000000000"])
                .expect("bad phash");
        }
        // Imports into the active project and into another, some assets into both.
        tx.execute(
            "INSERT INTO project (uuid, name, project_path, is_active)
             VALUES ('synthetic-other', 'Other', ?1, 0)",
            rusqlite::params![dir.join("Other").to_string_lossy()],
        )
        .expect("another project");
        let other = tx.last_insert_rowid();
        let mut import = tx
            .prepare(
                "INSERT OR IGNORE INTO import_record (asset_id, project_id, dest_path, imported_at)
                 VALUES (?1, ?2, 'Assets/x', 1700000000)",
            )
            .expect("import");
        for &id in &asset_ids {
            if rng.pct(10) {
                import
                    .execute(rusqlite::params![id, project])
                    .expect("import active");
            }
            if rng.pct(8) {
                import
                    .execute(rusqlite::params![id, other])
                    .expect("import other");
            }
        }
    }
    if let [first, .., last] = packages.as_slice() {
        tx.execute(
            "UPDATE package SET name = (SELECT name FROM package WHERE id = ?1) WHERE id = ?2",
            rusqlite::params![first, last],
        )
        .expect("a shared pack name");
    }
    tx.commit().expect("raw commit");
    drop(conn);

    let tag_values = {
        let mut v: Vec<String> = TAGS.iter().map(|(_, v)| v.to_lowercase()).collect();
        v.sort();
        v.dedup();
        v
    };
    Synth {
        catalog,
        sources,
        packages,
        collections,
        asset_ids,
        tag_values,
    }
}
