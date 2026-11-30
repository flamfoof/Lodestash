//! M41's stored name key (v2 P8 read model, step 8; DATA-MODEL §2): every writer of a primary
//! file's path keeps `asset.name_key` equal to [`name_key`] of that path, the backfill writes the
//! same key in bounded, resumable slices, and SQLite's comparisons over the stored keys — `ORDER
//! BY`, `instr` — answer what Rust's do over the keys it would compute. Asked of names built to
//! break a lowercase that is not Unicode's: dotted and dotless I, final sigma, ß and ẞ, a
//! titlecase digraph, the Kelvin and Ångström signs, decomposed accents, scripts outside the BMP,
//! leading, trailing and repeated dots, no extension at all.

use super::moves::SUPERSEDED_DIR;
use super::*;

/// splitmix64: deterministic per seed, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

const STEMS: &[&str] = &[
    "İstanbul",
    "ISTANBUL",
    "ıi",
    "I\u{307}",
    "ΣΊΣΥΦΟΣ",
    "ΌΣΟΣ ΑΣ",
    "σς",
    "Straße",
    "STRASSE",
    "ẞ",
    "ǅungla",
    "Ǆǅǆ",
    "\u{212A}elvin",
    "\u{212B}ngström",
    "A\u{308}rger",
    "Ärger",
    "Ⅻ",
    "ﬀ",
    "ŉ",
    "Ꭰ",
    "𐐀𐐨",
    "😀Rock",
    "rock",
    "ROCK",
    "Rock_01",
    "wall pillar",
    "WALL PIL",
    ".hidden",
    "..",
    "a.b",
    "x",
    "Ω",
    "\u{2126}",
    "Ǉ",
    "ᾼ",
];

const FOLDERS: &[&str] = &["", "Props/", "dir.with.dots/", "Ünï/cödé/", "A/B/C/"];
const EXTS: &[&str] = &[".png", ".PNG", "", ".tar.gz", ".", ".fbx"];

/// The key as the engine computed it before it was stored: the card name — the file stem, or the
/// whole path when there is none — lowercased. Written out here, not called, so a change to
/// [`name_key`] cannot also change what it is checked against.
fn the_engines_key(rel_path: &str) -> String {
    Path::new(rel_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel_path.to_string())
        .to_lowercase()
}

/// `n` distinct tricky paths.
fn paths(rng: &mut Rng, n: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    while out.len() < n {
        let mut stem = rng.pick(STEMS).to_string();
        if rng.below(3) == 0 {
            stem.push_str(rng.pick(STEMS));
        }
        if rng.below(4) == 0 {
            stem.push_str(&format!(" {}", rng.below(50)));
        }
        let rel = format!("{}{stem}{}", rng.pick(FOLDERS), rng.pick(EXTS));
        if seen.insert(rel.clone()) {
            out.push(rel);
        }
    }
    out
}

fn record(rel: &str, i: usize) -> CrawlRecord {
    CrawlRecord {
        rel_path: rel.to_string(),
        name: rel.to_string(),
        media_type: "image".into(),
        size_bytes: 10 + i as i64,
        mtime: 1,
        workspace_rel: None,
        content_hash: Some(format!("{i:064x}")),
    }
}

/// `(asset id, stored key, primary file's path)` of every asset with a primary file.
fn stored(c: &Catalog) -> Vec<(i64, Option<String>, String)> {
    let mut stmt = c
        .conn
        .prepare(
            "SELECT a.id, a.name_key, af.rel_path FROM asset a
               JOIN asset_file af ON af.id = a.primary_file_id ORDER BY a.id",
        )
        .expect("prep");
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .expect("query")
        .map(|r| r.expect("row"))
        .collect()
}

fn assert_in_step(c: &Catalog, when: &str) {
    let rows = stored(c);
    assert!(!rows.is_empty());
    for (id, key, rel) in rows {
        assert_eq!(
            key.as_deref(),
            Some(the_engines_key(&rel).as_str()),
            "{when}: asset {id} at {rel:?}"
        );
    }
    assert!(c.name_keys_complete().expect("complete"), "{when}");
}

/// A library written by every writer of a primary file's path: a crawl, a pack's mint, a rescan
/// that moves files (repoint), and one whose bytes another file took over (supersede).
fn written(seed: u64) -> (tempfile::TempDir, Catalog) {
    let dir = tempfile::tempdir().expect("tmp");
    let mut c = Catalog::open(&dir.path().join("catalog.db")).expect("open");
    c.seed_media_types().expect("seed");
    let mut rng = Rng(seed);
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let mut loose = paths(&mut rng, 300);
    // The row superseded below has no stem: parked under another folder, its key changes (any
    // other file keeps its stem, and so its key, when it is parked).
    loose[41] = "Odd/..".into();
    let records: Vec<CrawlRecord> = loose
        .iter()
        .enumerate()
        .map(|(i, p)| record(p, i))
        .collect();
    c.record_crawl(src, None, &records).expect("crawl");
    assert_in_step(&c, "after a crawl");

    let pack = c
        .upsert_package(src, "C:/lib/p.unitypackage", "P", None, None)
        .expect("pack");
    let inside = paths(&mut rng, 120);
    let entries: Vec<PackageEntryRecord> = inside
        .iter()
        .enumerate()
        .map(|(i, p)| PackageEntryRecord {
            guid: format!("{i:032x}"),
            // Some entries have no pathname: the guid is then the path.
            pathname: (i % 9 != 0).then(|| format!("Assets/{p}")),
            tar_offset: Some(512 * (i as i64 + 1)),
            size_bytes: Some(10),
            color_space: None,
            measure: Default::default(),
        })
        .collect();
    c.record_package_entries(pack, &entries).expect("entries");
    let classified: HashMap<String, InPackClass> = entries
        .iter()
        .map(|e| {
            let class = InPackClass {
                name: "x".into(),
                media_type: "image".into(),
            };
            (e.guid.clone(), class)
        })
        .collect();
    c.mint_in_pack_assets(pack, &classified).expect("mint");
    assert_in_step(&c, "after a mint");

    // A rescan: forty files moved to new names (same bytes), and the bytes of the 41st are now at
    // the 42nd's path — that row follows them, and the 42nd's own row is superseded.
    let renamed = paths(&mut rng, 340);
    let mut rescan: Vec<CrawlRecord> = Vec::new();
    for (i, rel) in loose.iter().enumerate() {
        match i {
            0..40 => rescan.push(record(&format!("moved/{}", renamed[300 + i]), i)),
            40 => {}
            41 => rescan.push(record(rel, 40)),
            _ => rescan.push(record(rel, i)),
        }
    }
    let matched = c.reconcile_moves(src, &rescan).expect("moves");
    assert!(matched.moved >= 40, "{matched:?}");
    assert!(matched.superseded >= 1, "{matched:?}");
    let parked = stored(&c)
        .into_iter()
        .filter(|(_, _, rel)| rel.starts_with(SUPERSEDED_DIR))
        .count();
    assert!(parked >= 1, "a superseded row is parked");
    assert_in_step(&c, "after moves");
    (dir, c)
}

#[test]
fn every_writer_of_a_primary_path_keeps_the_stored_key_in_step() {
    for seed in 1..=3 {
        written(seed);
    }
}

/// `name_key` is the engine's key — every tricky stem, with and without a folder and extension.
#[test]
fn the_key_is_the_stem_lowercased_by_unicodes_rules() {
    for stem in STEMS {
        for folder in FOLDERS {
            for ext in EXTS {
                let rel = format!("{folder}{stem}{ext}");
                assert_eq!(name_key(&rel), the_engines_key(&rel), "{rel:?}");
            }
        }
    }
    // What an ASCII-only lowercase — SQLite's `lower()` — gets wrong.
    assert_eq!(name_key("İstanbul.png"), "i\u{307}stanbul");
    assert_eq!(name_key("ΌΣΟΣ.png"), "όσος", "a final sigma");
    assert_eq!(name_key("Straße.png"), "straße");
    assert_eq!(name_key("\u{212A}elvin.fbx"), "kelvin");
    assert_eq!(name_key(".hidden"), ".hidden");
    assert_eq!(name_key("a.tar.gz"), "a.tar");
}

/// SQLite orders and searches the stored keys as Rust orders and searches the keys it computes:
/// `ORDER BY name_key, id` is `(String, i64)` order (UTF-8 bytes either way), and `instr` is
/// `str::contains` — for substrings of real keys and for the lowercase forms that trip a fold.
#[test]
fn sqlite_compares_the_stored_keys_as_rust_compares_the_computed_ones() {
    let (_dir, c) = written(7);
    let rows = stored(&c);
    let mut want: Vec<(String, i64)> = rows
        .iter()
        .map(|(id, _, rel)| (the_engines_key(rel), *id))
        .collect();
    want.sort();
    let mut stmt = c
        .conn
        .prepare("SELECT name_key, id FROM asset WHERE primary_file_id IS NOT NULL ORDER BY name_key, id")
        .expect("prep");
    let got: Vec<(String, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("order")
        .map(|r| r.expect("row"))
        .collect();
    assert_eq!(got, want, "ORDER BY name_key, id");

    let mut rng = Rng(11);
    let mut needles: Vec<String> = [
        "i",
        "ı",
        "i\u{307}",
        "σ",
        "ς",
        "ß",
        "ss",
        "k",
        "å",
        "rock",
        "roc",
        ".",
        " ",
        "ǆ",
        "ⅻ",
        "\u{1f600}",
        "𐐨",
        "ꭰ",
        "pil",
        "a.b",
        "..",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for _ in 0..200 {
        let key = &want[rng.below(want.len())].0;
        let chars: Vec<char> = key.chars().collect();
        if chars.is_empty() {
            continue;
        }
        let from = rng.below(chars.len());
        let to = from + 1 + rng.below(chars.len() - from);
        needles.push(chars[from..to].iter().collect());
    }
    let mut search = c
        .conn
        .prepare(
            "SELECT id FROM asset WHERE primary_file_id IS NOT NULL AND instr(name_key, ?1) > 0
              ORDER BY id",
        )
        .expect("prep");
    for needle in needles {
        let got: Vec<i64> = search
            .query_map([&needle], |r| r.get(0))
            .expect("search")
            .map(|r| r.expect("row"))
            .collect();
        let mut expect: Vec<i64> = want
            .iter()
            .filter(|(k, _)| k.contains(&needle))
            .map(|(_, id)| *id)
            .collect();
        expect.sort_unstable();
        assert_eq!(got, expect, "instr {needle:?}");
    }

    // And a page walk in name order is the sorted listing, cut where the cursor says.
    let mut keys: Vec<(String, i64)> = c
        .listing_keys(&ListingFilter::default())
        .expect("keys")
        .into_iter()
        .map(|k| (the_engines_key(&k.rel_path), k.asset_id))
        .collect();
    keys.sort();
    let mut walked = Vec::new();
    let mut after: Option<(i64, String, i64)> = None;
    loop {
        let page = c
            .listing_page(
                &ListingFilter::default(),
                ListingSort::Constant(0),
                after.as_ref(),
                13,
            )
            .expect("page");
        if page.is_empty() {
            break;
        }
        walked.extend(page.iter().map(|(_, k, id)| (k.clone(), *id)));
        after = page.last().cloned();
    }
    assert_eq!(walked, keys, "name order, page by page");
}

/// The backfill fills what is missing in slices of the size asked, resumes where it stopped, writes
/// the key the writers wrote, and says when it is done.
#[test]
fn the_backfill_fills_bounded_slices_until_none_is_missing() {
    let (_dir, mut c) = written(5);
    let before = stored(&c);
    c.conn
        .execute_batch("UPDATE asset SET name_key = NULL")
        .expect("as M41 leaves a catalog");
    assert!(!c.name_keys_complete().expect("complete"));
    let mut slices = Vec::new();
    loop {
        let n = c.backfill_name_keys(97).expect("slice");
        if n == 0 {
            break;
        }
        slices.push(n);
        assert!(n <= 97);
    }
    let total: usize = slices.iter().sum();
    assert_eq!(total, before.len(), "each asset once");
    assert!(slices[..slices.len() - 1].iter().all(|&n| n == 97));
    assert_eq!(stored(&c), before, "the keys the writers wrote");
    assert!(c.name_keys_complete().expect("complete"));
    assert_eq!(c.backfill_name_keys(97).expect("nothing"), 0);
}

/// What makes a page cost its own size: in name order SQLite walks `idx_asset_name_key` and
/// sorts nothing — before and after a cursor — on a file with rows in it and no statistics, as
/// the app's catalog has none (it never runs `ANALYZE`). Without the index the same query sorts
/// every row, which is what proves the assertion can fail.
#[test]
fn a_page_in_name_order_is_read_off_the_index() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut c = Catalog::open(&dir.path().join("catalog.db")).expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let mut rng = Rng(3);
    let records: Vec<CrawlRecord> = paths(&mut rng, 3_000)
        .iter()
        .enumerate()
        .map(|(i, p)| record(p, i))
        .collect();
    c.record_crawl(src, None, &records).expect("crawl");
    let plan = |c: &Catalog, after: Option<&(i64, String, i64)>| -> String {
        let (sql, params) = Catalog::listing_page_sql(
            &ListingFilter::default(),
            ListingSort::Constant(0),
            after,
            101,
        )
        .expect("a page");
        let mut stmt = c
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("plan");
        let lines: Vec<String> = stmt
            .query_map(rusqlite::params_from_iter(params), |r| r.get(3))
            .expect("plan rows")
            .map(|r| r.expect("plan row"))
            .collect();
        lines.join("\n")
    };
    let cursor = (0, "m".to_string(), 0);
    for after in [None, Some(&cursor)] {
        let p = plan(&c, after);
        assert!(p.contains("idx_asset_name_key"), "{p}");
        assert!(!p.contains("TEMP B-TREE"), "{p}");
    }
    c.conn
        .execute_batch("DROP INDEX idx_asset_name_key")
        .expect("drop");
    assert!(
        plan(&c, None).contains("TEMP B-TREE"),
        "the assertion can fail"
    );
}

/// M41 adds the column and its index and changes no row: a catalog at M40 is backed up first,
/// every asset's key starts missing (the reads take the Rust path), and the backfill catches it
/// up. A catalog whose version says 41 without the column gets it back, index and all.
#[test]
fn m41_adds_the_key_unfilled_and_the_backfill_catches_up() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = dir.path().join("catalog.db");
    {
        let conn = Connection::open(&db).expect("open");
        configure_connection(&conn).expect("pragmas");
        let mut c = Catalog {
            conn,
            db_path: Some(db.clone()),
            appraise_focus: AppraiseFocus::default(),
        };
        c.apply_migrations_up_to(40).expect("to M40");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", "C:/lib", "folder")
            .expect("library");
        // M40's build: `record_crawl` writes no key at v40.
        let recs: Vec<CrawlRecord> = ["Ärger.png", "rock.fbx", "ΣΊΣΥΦΟΣ.wav"]
            .iter()
            .enumerate()
            .map(|(i, p)| record(p, i))
            .collect();
        c.record_crawl(src, None, &recs).expect("crawl at v40");
    }
    let mut c = Catalog::open(&db).expect("migrates");
    assert_eq!(c.schema_version().expect("version"), SCHEMA_VERSION);
    let bak = dir.path().join("catalog.db.v40.bak");
    assert!(bak.is_file(), "backed up before the step");
    assert!(
        stored(&c).iter().all(|(_, k, _)| k.is_none()),
        "no row changed"
    );
    assert!(!c.name_keys_complete().expect("complete"));
    let index: String = c
        .conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name = 'idx_asset_name_key'",
            [],
            |r| r.get(0),
        )
        .expect("the index");
    assert!(index.contains("asset(name_key)"), "{index}");
    assert_eq!(c.backfill_name_keys(10).expect("backfill"), 3);
    assert_in_step(&c, "after the backfill");
    drop(c);

    // The version says 41; the column is not there.
    let raw = Connection::open(&db).expect("raw");
    raw.execute_batch("DROP INDEX idx_asset_name_key; ALTER TABLE asset DROP COLUMN name_key;")
        .expect("without M41's column");
    drop(raw);
    let err = Catalog::open_reader(&db)
        .err()
        .expect("a reader refuses it");
    assert!(err.to_string().contains("asset.name_key"), "{err}");
    let c = Catalog::open(&db).expect("the writing open repairs it");
    assert!(
        !c.name_keys_complete().expect("complete"),
        "re-added unfilled"
    );
    let indexed: bool = c
        .conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'idx_asset_name_key')",
            [],
            |r| r.get(0),
        )
        .expect("index");
    assert!(indexed, "with its index");
}
