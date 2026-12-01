//! The Library's reads as SQL (v2 P8, `docs/superpowers/plans/2026-11-22-v2-p8-read-model.md`).
//!
//! The engine's read model used to answer the Library from a snapshot of the whole catalog,
//! rebuilt every time the catalog generation moved. These are the queries that answer the same
//! questions without one: which assets are in the library, which of them a query keeps, what one
//! asset needs to be drawn, and what the library counts.
//!
//! **One definition of "the library's rows".** The snapshot was hydrated from three per-source
//! queries — loose files ([`Catalog::entries_for_source`]), in-pack assets
//! ([`Catalog::in_pack_entries_for_source`]) and extracted ones
//! ([`Catalog::extracted_entries_for_source`]). [`ROWS`] and [`IN_LIBRARY`] are their union as one
//! predicate; every query here is over it, so none of them can disagree about whether an asset is
//! there. It was proven to hold the snapshot's row set before the snapshot went.
//!
//! **Step 8 (M41).** The name key — a file stem, Unicode-lowercased, which SQLite has no function
//! for — is computed in Rust ([`name_key`]) but stored, as `asset.name_key`, by every writer of a
//! primary file's path. With it the order, the triangle buckets, the size tiers and the name half
//! of a search are SQL too ([`Catalog::listing_page`], [`Catalog::listing_count`]), and a page
//! in name order reads its own rows off an index. A catalog from before M41 is backfilled by the
//! idle lane ([`Catalog::backfill_name_keys`]); until it is, [`Catalog::name_keys_complete`] says
//! so and the engine answers from [`Catalog::listing_keys`] and Rust, as before.

use rusqlite::types::Value as SqlValue;

use super::*;

/// The tables a library row is read from. `p` and `pe` are present only for pack assets.
pub(crate) const ROWS: &str = "asset a
     JOIN asset_file af    ON af.id = a.primary_file_id
     JOIN media_type mt    ON mt.id = a.media_type_id
     JOIN import_source s  ON s.id = a.source_id
     LEFT JOIN package p        ON p.id = a.package_id
     LEFT JOIN package_entry pe ON pe.id = af.package_entry_id";

/// Is this row in the library (live or in the Trash)? A loose file not deleted from disk — one a
/// scan flagged **missing** included (UI-SPEC §11.1: drawn as `file unavailable`, browsable like any
/// other, relinked from Quick Look; since 2026-11-23); an extracted pack asset (its bytes in the
/// workspace); or an in-pack one (its bytes still inside the archive, at a recorded locator).
/// Anything else — a pack asset with neither a workspace copy nor a locator, or flagged missing —
/// is not drawn anywhere. [`PRESENT`] narrows it to the rows whose file was found.
pub(crate) const IN_LIBRARY: &str = "(
        (a.package_id IS NULL AND a.file_deleted_at IS NULL)
     OR (af.missing = 0 AND p.id IS NOT NULL AND af.workspace_rel IS NOT NULL)
     OR (af.missing = 0 AND p.id IS NOT NULL AND af.workspace_rel IS NULL AND pe.id IS NOT NULL))";

/// With [`IN_LIBRARY`]: only rows whose file the last scan found — what reads that are about the
/// files themselves (exact and near duplicates, a rescan's skip list) keep to.
pub(crate) const PRESENT: &str = "af.missing = 0";

/// What a Library query narrows by in SQL. Every field narrows; the default is the whole live
/// library. The text, the triangle buckets and the size tiers are applied by the caller.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListingFilter {
    /// The Trash instead of the library.
    pub trashed: bool,
    /// `media_type.code` values; empty: every type.
    pub media_types: Vec<String>,
    /// `asset.status` codes as stored; empty: every status.
    pub statuses: Vec<String>,
    /// Empty: every library.
    pub source_ids: Vec<i64>,
    /// A pack's live assets.
    pub package_id: Option<i64>,
    /// A collection's live members.
    pub collection_id: Option<i64>,
    /// Live assets a stage failed on with an error.
    pub failed_only: bool,
    /// Starred and live.
    pub favorites_only: bool,
    /// Live assets carrying any one of these tag values (`tag.name`, exactly).
    pub tag_values: Vec<String>,
    /// Primary-file sizes in any of these byte ranges `[lo, hi)` (`hi` `None`: no end), the size
    /// read as the snapshot read it — a missing one as 0, a negative one as 0. Empty: any size.
    pub size_ranges: Vec<(i64, Option<i64>)>,
    /// Triangle counts in any of these ranges `[lo, hi)`, the count read as the snapshot read it —
    /// a negative one as 0, and cut to its low 32 bits (`as u32`). An asset with no count is in
    /// none of them. Empty: any count, or none.
    pub tri_ranges: Vec<(i64, Option<i64>)>,
    /// A search: rows whose stored name key contains `needle`, or whose id is in `hits`.
    pub text: Option<TextMatch>,
    /// A folder of the library: rows whose browse path ([`BROWSE_PATH`]) lies in it, or at any
    /// depth under it. Meaningful with one library in `source_ids`; the Folders view asks so.
    pub folder: Option<FolderScope>,
}

/// One folder of a library as the Folders view browses it (UI-SPEC §2, DESIGN-GUIDELINES §7
/// "Browse views"): a `/`-separated browse path, `""` for the library's top.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderScope {
    pub path: String,
    /// Everything at any depth under `path`; otherwise only what lies directly in it.
    pub subtree: bool,
}

/// Where a library row is in its library's folders: a loose file's path in its library; an
/// in-pack or extracted asset's path in its pack under a first segment that is the pack's name —
/// every `.unitypackage` lays its contents out under `Assets/…`, so the stored path alone would
/// merge every pack of a library into one `Assets` folder (DESIGN-GUIDELINES §7). Paths are stored
/// `/`-separated (`scan.rs`).
pub const BROWSE_PATH: &str =
    "(CASE WHEN p.id IS NOT NULL THEN p.name || '/' || af.rel_path ELSE af.rel_path END)";

/// One folder of a level, counted ([`Catalog::library_folder_level`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderCount {
    /// Its last segment: the folder is `<parent>/<name>`.
    pub name: String,
    /// Rows directly in it.
    pub direct: usize,
    /// Rows at or under it.
    pub recursive: usize,
    /// Some row lies in a folder under it (the tree draws a chevron).
    pub has_children: bool,
    /// The folders directly under it that hold a row (a tile's `N folders`).
    pub folders: usize,
}

/// One level of a library's folders ([`Catalog::library_folder_level`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderLevel {
    /// Rows directly in the folder asked about.
    pub direct: usize,
    /// Rows at or under it.
    pub recursive: usize,
    /// Its folders, every one, in name order (Unicode-lowercased, then as written).
    pub folders: Vec<FolderCount>,
}

/// One library at the Folders view's top ([`Catalog::library_folder_roots`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRoot {
    pub source_id: i64,
    /// Rows at its top, in no folder.
    pub direct: usize,
    pub recursive: usize,
    pub has_children: bool,
    /// Its top-level folders that hold a row.
    pub folders: usize,
}

/// `path` as a browse path's prefix: `"a/b"` → `"a/b/"`, and its length in characters (SQLite's
/// `substr` counts characters). `None` for the library's top.
fn folder_prefix(path: &str) -> Option<(String, i64)> {
    if path.is_empty() {
        return None;
    }
    let prefix = format!("{path}/");
    let chars = prefix.chars().count() as i64;
    Some((prefix, chars))
}

/// The SQL half of a Library search ([`ListingFilter::text`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextMatch {
    /// Lowercased as [`name_key`] lowercases, so a substring of a key is a match.
    pub needle: String,
    /// The full-text (or AI) hits, matched whatever their names.
    pub hits: Vec<i64>,
}

/// A Library order's primary key, in SQL ([`Catalog::listing_page`]). Ties fall to the name key,
/// then the id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingSort {
    /// Every row the same: name order.
    Constant(i64),
    /// `-size` (a missing size as 0): largest first.
    SizeDesc,
    /// `size` (a missing size as 0): smallest first.
    SizeAsc,
    /// `-triangles`, a missing count `i64::MAX`: most first, none last.
    TrisDesc,
}

impl ListingSort {
    /// The primary as an SQL expression over [`ROWS`].
    fn sql(self) -> String {
        match self {
            Self::Constant(c) => c.to_string(),
            Self::SizeDesc => "-COALESCE(af.size_bytes, 0)".into(),
            Self::SizeAsc => "COALESCE(af.size_bytes, 0)".into(),
            Self::TrisDesc => {
                "(CASE WHEN a.tri_count IS NULL THEN 9223372036854775807 ELSE -a.tri_count END)"
                    .into()
            }
        }
    }
}

/// The size a size range reads (see [`ListingFilter::size_ranges`]).
const LISTING_SIZE: &str = "MAX(COALESCE(af.size_bytes, 0), 0)";
/// The triangle count a triangle range reads (see [`ListingFilter::tri_ranges`]): `NULL` stays
/// `NULL`, so it is in no range.
const LISTING_TRIS: &str = "(MAX(a.tri_count, 0) & 4294967295)";

/// `AND (expr in any of ranges)`, nothing when there are none.
fn ranges(sql: &mut String, params: &mut Vec<SqlValue>, expr: &str, ranges: &[(i64, Option<i64>)]) {
    if ranges.is_empty() {
        return;
    }
    let any: Vec<String> = ranges
        .iter()
        .map(|&(lo, hi)| {
            params.push(lo.into());
            match hi {
                Some(hi) => {
                    params.push(hi.into());
                    format!("({expr} >= ? AND {expr} < ?)")
                }
                None => format!("{expr} >= ?"),
            }
        })
        .collect();
    sql.push_str(&format!(" AND ({})", any.join(" OR ")));
}

/// A row count as SQLite takes it.
fn sql_count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The name a Library row is ordered and searched by: its file's stem, lowercased by Unicode's
/// rules (`str::to_lowercase` — SQLite's `lower()` folds ASCII only), or the whole path lowercased
/// when it has no stem. Stored as `asset.name_key` (M41) by every writer of a primary file's
/// path, and by the backfill — this one function, so the stored key and the key Rust would
/// compute cannot differ.
pub fn name_key(rel_path: &str) -> String {
    std::path::Path::new(rel_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel_path.to_string())
        .to_lowercase()
}

/// One row a Library query keeps, with what its order and the caller's own filters need.
#[derive(Debug, Clone, PartialEq)]
pub struct ListingKey {
    pub asset_id: i64,
    pub rel_path: String,
    /// The primary file's size; 0 when unknown, as the snapshot had it.
    pub size_bytes: i64,
    pub tri_count: Option<i64>,
    /// Starred and live.
    pub favorite: bool,
    /// The stored name key (M41); `None` until the backfill reaches the row.
    pub name_key: Option<String>,
}

/// Everything the engine draws one library row from — the snapshot's row, read for one asset.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryRowFacts {
    pub asset_id: i64,
    pub rel_path: String,
    /// `media_type.code`.
    pub media_type: String,
    pub size_bytes: i64,
    pub mtime: i64,
    /// `asset.status` as stored.
    pub status: String,
    pub trashed: bool,
    pub metrics: AssetMetrics,
    pub content_hash: Option<String>,
    pub source_id: i64,
    pub source_name: String,
    pub source_root: String,
    /// The pack's name, for an in-pack or extracted asset.
    pub package: Option<String>,
    /// For an extracted asset: its path in the workspace.
    pub workspace_rel: Option<String>,
    /// For an in-pack asset: `(archive path, tar offset, payload size)`.
    pub locator: Option<(String, i64, i64)>,
    pub has_preview: bool,
    /// Starred — and live: a trashed asset is never drawn starred.
    pub favorite: bool,
    /// A scan could not find its file (`asset_file.missing`): a loose file drawn unavailable.
    pub missing: bool,
    /// Its library's `import_source.state`: `available | paused | unavailable`.
    pub source_state: String,
    /// Unix seconds its library's folder last resolved; `None` when never.
    pub source_last_seen_at: Option<i64>,
}

/// One group of the library's live rows, counted: what `library_counts` folds.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryTally {
    pub media_type: String,
    pub status: String,
    pub trashed: bool,
    pub in_pack: bool,
    pub favorite: bool,
    pub count: usize,
}

/// One pack's live rows of one media type and status, counted and summed: what the Packages
/// screen folds. Keyed by the pack's **name**, as the screen has always grouped them.
#[derive(Debug, Clone, PartialEq)]
pub struct PackTally {
    /// `package.id` — a pack's figures are its own, whatever other pack shares its name.
    pub package_id: i64,
    pub media_type: String,
    /// `asset.status` as stored.
    pub status: String,
    pub count: usize,
    /// Sizes, a negative one counted as 0.
    pub bytes: i64,
    /// Triangle counts as stored, a missing one counted as 0.
    pub triangles: i64,
}

/// The live library's rows of one media type and status, counted and summed: what Stats folds.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeTally {
    pub media_type_id: i64,
    pub media_type: String,
    /// `asset.status` as stored.
    pub status: String,
    pub count: usize,
    /// Sizes, a negative one counted as 0.
    pub bytes: i64,
    /// Triangle counts, a missing or negative one counted as 0.
    pub triangles: i64,
    /// Durations, a missing or negative one counted as 0.
    pub duration_ms: i64,
}

/// [`Catalog::library_type_tallies`]' answer: the Stats overview's per-type figures, read in one
/// scan of the live library.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TypeTallies {
    pub tallies: Vec<TypeTally>,
    /// Distinct pack names the rows came out of.
    pub packs: usize,
    /// `(asset id, triangles)` of the live model with the most triangles — the lower id on a tie;
    /// `None` when no live model has a positive count.
    pub most_triangles: Option<(i64, i64)>,
}

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

impl Catalog {
    /// The `WHERE` clause after [`IN_LIBRARY`] that `f` narrows to, and its parameters — one
    /// definition for the listing, the page and the count.
    fn listing_where(f: &ListingFilter) -> (String, Vec<SqlValue>) {
        let mut sql = String::new();
        let mut params: Vec<SqlValue> = Vec::new();
        sql.push_str(if f.trashed {
            " AND a.deleted_at IS NOT NULL"
        } else {
            " AND a.deleted_at IS NULL"
        });
        // Each scope below holds only live assets, as the snapshot's `only` sets did — so with the
        // Trash they keep nothing.
        let live = " AND a.deleted_at IS NULL";
        if !f.media_types.is_empty() {
            sql.push_str(&format!(
                " AND mt.code IN ({})",
                placeholders(f.media_types.len())
            ));
            params.extend(f.media_types.iter().map(|c| SqlValue::from(c.clone())));
        }
        if !f.statuses.is_empty() {
            sql.push_str(&format!(
                " AND a.status IN ({})",
                placeholders(f.statuses.len())
            ));
            params.extend(f.statuses.iter().map(|c| SqlValue::from(c.clone())));
        }
        if !f.source_ids.is_empty() {
            sql.push_str(&format!(
                " AND a.source_id IN ({})",
                placeholders(f.source_ids.len())
            ));
            params.extend(f.source_ids.iter().map(|&id| SqlValue::from(id)));
        }
        if let Some(id) = f.package_id {
            sql.push_str(live);
            sql.push_str(" AND a.package_id = ?");
            params.push(id.into());
        }
        if let Some(id) = f.collection_id {
            sql.push_str(live);
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM collection_asset ca
                               WHERE ca.collection_id = ? AND ca.asset_id = a.id)",
            );
            params.push(id.into());
        }
        if f.failed_only {
            sql.push_str(live);
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM asset_stage_failure f
                               WHERE f.asset_id = a.id AND {})",
                super::failures::IS_ERROR
            ));
        }
        if f.favorites_only {
            sql.push_str(" AND a.favorite = 1 AND a.deleted_at IS NULL");
        }
        if !f.tag_values.is_empty() {
            sql.push_str(live);
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM asset_tag x JOIN tag t ON t.id = x.tag_id
                               WHERE x.asset_id = a.id AND t.name IN ({}))",
                placeholders(f.tag_values.len())
            ));
            params.extend(f.tag_values.iter().map(|v| SqlValue::from(v.clone())));
        }
        ranges(&mut sql, &mut params, LISTING_SIZE, &f.size_ranges);
        ranges(&mut sql, &mut params, LISTING_TRIS, &f.tri_ranges);
        if let Some(t) = &f.text {
            // The name half of a search: the stored key holds the stem lowercased as Rust does,
            // so `instr` on it is `str::contains` on that key (a byte search either way).
            sql.push_str(" AND (instr(a.name_key, ?) > 0");
            params.push(SqlValue::from(t.needle.clone()));
            if !t.hits.is_empty() {
                sql.push_str(" OR a.id IN (SELECT value FROM json_each(?))");
                let ids: Vec<String> = t.hits.iter().map(i64::to_string).collect();
                params.push(SqlValue::from(format!("[{}]", ids.join(","))));
            }
            sql.push(')');
        }
        if let Some(folder) = &f.folder {
            match folder_prefix(&folder.path) {
                None if folder.subtree => {}
                None => sql.push_str(&format!(" AND instr({BROWSE_PATH}, '/') = 0")),
                Some((prefix, chars)) => {
                    sql.push_str(&format!(" AND substr({BROWSE_PATH}, 1, ?) = ?"));
                    params.extend([SqlValue::from(chars), SqlValue::from(prefix)]);
                    if !folder.subtree {
                        sql.push_str(&format!(" AND instr(substr({BROWSE_PATH}, ?), '/') = 0"));
                        params.push(SqlValue::from(chars + 1));
                    }
                }
            }
        }
        (sql, params)
    }

    /// The rows a Library query keeps, unordered: the filter's SQL half (see [`ListingFilter`]).
    pub fn listing_keys(&self, f: &ListingFilter) -> Result<Vec<ListingKey>> {
        let (filter, params) = Self::listing_where(f);
        let sql = format!(
            "SELECT a.id, af.rel_path, af.size_bytes, a.tri_count,
                    a.favorite = 1 AND a.deleted_at IS NULL, a.name_key
               FROM {ROWS} WHERE {IN_LIBRARY}{filter}"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("listing prep: {e}")))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params), |r| {
                Ok(ListingKey {
                    asset_id: r.get(0)?,
                    rel_path: r.get(1)?,
                    size_bytes: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    tri_count: r.get(3)?,
                    favorite: r.get(4)?,
                    name_key: r.get(5)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("listing query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("listing row: {e}")))
    }

    /// One page of the rows `f` keeps, in `sort`'s order after `after`, at most `limit`: each
    /// row's place `(primary, name key, id)` — a total order, so a keyset page is stable. Reads
    /// the stored name keys: a caller checks [`Self::name_keys_complete`] first.
    ///
    /// Ordered and cut by SQLite. In name order the page is read off `idx_asset_name_key` and
    /// stops after `limit` rows, whatever the library's size (M41); in the other orders SQLite
    /// reads the matches once and keeps only the best `limit`.
    pub fn listing_page(
        &self,
        f: &ListingFilter,
        sort: ListingSort,
        after: Option<&(i64, String, i64)>,
        limit: usize,
    ) -> Result<Vec<(i64, String, i64)>> {
        let Some((sql, params)) = Self::listing_page_sql(f, sort, after, limit) else {
            return Ok(Vec::new());
        };
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("listing page prep: {e}")))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| CoreError::Catalog(format!("listing page query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("listing page row: {e}")))
    }

    /// [`Self::listing_page`]'s statement and parameters; `None` when the cursor is past every row.
    pub(crate) fn listing_page_sql(
        f: &ListingFilter,
        sort: ListingSort,
        after: Option<&(i64, String, i64)>,
        limit: usize,
    ) -> Option<(String, Vec<SqlValue>)> {
        let (filter, mut params) = Self::listing_where(f);
        let primary = sort.sql();
        let mut sql =
            format!("SELECT {primary}, a.name_key, a.id FROM {ROWS} WHERE {IN_LIBRARY}{filter}");
        let constant = matches!(sort, ListingSort::Constant(_));
        if let Some((p, name, id)) = after {
            match sort {
                // Every row shares one primary: a cursor past it ends the walk, one before it
                // starts it, and one at it leaves the name and the id to compare.
                ListingSort::Constant(c) if *p > c => return None,
                ListingSort::Constant(c) if *p < c => {}
                ListingSort::Constant(_) => {
                    sql.push_str(" AND (a.name_key, a.id) > (?, ?)");
                    params.extend([SqlValue::from(name.clone()), SqlValue::from(*id)]);
                }
                _ => {
                    sql.push_str(&format!(" AND ({primary}, a.name_key, a.id) > (?, ?, ?)"));
                    params.extend([
                        SqlValue::from(*p),
                        SqlValue::from(name.clone()),
                        SqlValue::from(*id),
                    ]);
                }
            }
        }
        if constant {
            sql.push_str(" ORDER BY a.name_key, a.id LIMIT ?");
        } else {
            sql.push_str(&format!(" ORDER BY {primary}, a.name_key, a.id LIMIT ?"));
        }
        params.push(SqlValue::from(sql_count(limit)));
        Some((sql, params))
    }

    /// How many rows `f` keeps — all of them, or with `cap` at most `cap + 1`: the count stops one
    /// past the cap, so an answer above `cap` means "more than `cap`", and costs no more than
    /// reading that many rows.
    pub fn listing_count(&self, f: &ListingFilter, cap: Option<usize>) -> Result<usize> {
        let (filter, mut params) = Self::listing_where(f);
        let sql = match cap {
            None => format!("SELECT COUNT(*) FROM {ROWS} WHERE {IN_LIBRARY}{filter}"),
            Some(cap) => {
                params.push(SqlValue::from(sql_count(cap.saturating_add(1))));
                format!(
                    "SELECT COUNT(*) FROM (SELECT 1 FROM {ROWS} WHERE {IN_LIBRARY}{filter} LIMIT ?)"
                )
            }
        };
        self.conn
            .query_row(&sql, rusqlite::params_from_iter(params), |r| {
                r.get::<_, i64>(0)
            })
            .map(|n| n.max(0) as usize)
            .map_err(|e| CoreError::Catalog(format!("listing count: {e}")))
    }

    /// One level of a library's folders under `parent` (`""`: the library's top), counted under
    /// `f` (whose own `folder` is ignored): how many rows `f` keeps directly in `parent` and at
    /// or under it, and each folder in it with its `direct (recursive)` counts and whether a
    /// folder nests under it.
    ///
    /// One grouped scan of the rows under `parent` — what a level costs is its subtree's rows,
    /// read once, and the answer is one row per folder of the level, never per asset. Every
    /// folder is answered; the caller pages them.
    pub fn library_folder_level(&self, f: &ListingFilter, parent: &str) -> Result<FolderLevel> {
        let scoped = ListingFilter {
            folder: Some(FolderScope {
                path: parent.to_string(),
                subtree: true,
            }),
            ..f.clone()
        };
        let (filter, mut params) = Self::listing_where(&scoped);
        let start = folder_prefix(parent).map_or(1, |(_, chars)| chars + 1);
        // `rest` is the path below `parent`; `k` where its first segment ends (0: a file in
        // `parent` itself). `sub` is the path below that folder, `j` where its first segment ends
        // (0: a file directly in the folder). A folder's own rows are those with `j` 0; the
        // others lie in one of its folders, `child`, counted once each.
        let sql = format!(
            "SELECT name, SUM(here), COUNT(*), MAX(deeper), COUNT(DISTINCT child) FROM (
               SELECT CASE WHEN k = 0 THEN NULL ELSE substr(rest, 1, k - 1) END AS name,
                      CASE WHEN k = 0 THEN 1 ELSE j = 0 END AS here,
                      CASE WHEN k = 0 THEN 0 ELSE j > 0 END AS deeper,
                      CASE WHEN k = 0 OR j = 0 THEN NULL ELSE substr(sub, 1, j - 1) END AS child
                 FROM (SELECT rest, k, sub, instr(sub, '/') AS j
                         FROM (SELECT rest, k,
                                      CASE WHEN k = 0 THEN '' ELSE substr(rest, k + 1) END AS sub
                                 FROM (SELECT rest, instr(rest, '/') AS k
                                         FROM (SELECT substr({BROWSE_PATH}, ?) AS rest
                                                 FROM {ROWS} WHERE {IN_LIBRARY}{filter})))))
             GROUP BY name"
        );
        params.insert(0, SqlValue::from(start));
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("folder level prep: {e}")))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params), |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })
            .map_err(|e| CoreError::Catalog(format!("folder level query: {e}")))?;
        let mut level = FolderLevel::default();
        for row in rows {
            let (name, here, all, deeper, children) =
                row.map_err(|e| CoreError::Catalog(format!("folder level row: {e}")))?;
            let all = all.max(0) as usize;
            level.recursive += all;
            match name {
                None => level.direct = all,
                Some(name) => level.folders.push(FolderCount {
                    name,
                    direct: here.max(0) as usize,
                    recursive: all,
                    has_children: deeper > 0,
                    folders: children.max(0) as usize,
                }),
            }
        }
        level
            .folders
            .sort_by_cached_key(|c| (c.name.to_lowercase(), c.name.clone()));
        Ok(level)
    }

    /// The Folders view's top: each library `f` keeps rows of (its `source_ids` and `folder` are
    /// ignored), with how many it keeps at the library's top and in all, and whether any of them
    /// lies in a folder. A library `f` keeps nothing of is absent. One grouped scan.
    pub fn library_folder_roots(&self, f: &ListingFilter) -> Result<Vec<FolderRoot>> {
        let every = ListingFilter {
            source_ids: Vec::new(),
            folder: None,
            ..f.clone()
        };
        let (filter, params) = Self::listing_where(&every);
        let sql = format!(
            "SELECT a.source_id, SUM(instr({BROWSE_PATH}, '/') = 0), COUNT(*),
                    MAX(instr({BROWSE_PATH}, '/') > 0),
                    COUNT(DISTINCT CASE WHEN instr({BROWSE_PATH}, '/') > 0
                                        THEN substr({BROWSE_PATH}, 1, instr({BROWSE_PATH}, '/') - 1)
                                   END)
               FROM {ROWS} WHERE {IN_LIBRARY}{filter}
              GROUP BY a.source_id ORDER BY a.source_id"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("folder roots prep: {e}")))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params), |r| {
                Ok(FolderRoot {
                    source_id: r.get(0)?,
                    direct: r.get::<_, i64>(1)?.max(0) as usize,
                    recursive: r.get::<_, i64>(2)?.max(0) as usize,
                    has_children: r.get::<_, i64>(3)? > 0,
                    folders: r.get::<_, i64>(4)?.max(0) as usize,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("folder roots query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("folder roots row: {e}")))
    }

    /// Does every library row carry its stored name key (M41)? Not while the idle lane's backfill
    /// is still filling a catalog that existed before M41, nor after a writer that does not keep
    /// the key (a test's raw insert): the reads that order by it take the Rust path until then.
    /// Answered from `idx_asset_name_key`: a missing key is a lookup of `NULL` in it, and there
    /// is none once the keys are in.
    pub fn name_keys_complete(&self) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM asset a
                                      JOIN asset_file af ON af.id = a.primary_file_id
                                     WHERE a.name_key IS NULL)",
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("name keys complete: {e}")))
    }

    /// M41's backfill: store the name key of up to `limit` assets that lack one, in one
    /// transaction, and answer how many were filled. Bounded and resumable — a `NULL` key is the
    /// bookmark — so the idle lane catches a large catalog up a slice at a time, never at startup.
    /// The key is [`name_key`], the one Rust definition every writer uses: SQLite's `lower()` is
    /// ASCII-only.
    pub fn backfill_name_keys(&mut self, limit: usize) -> Result<usize> {
        // Read and written under the write lock, so no writer can move a path in between.
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| CoreError::Catalog(format!("name key backfill begin: {e}")))?;
        let pending: Vec<(i64, String)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT a.id, af.rel_path FROM asset a
                       JOIN asset_file af ON af.id = a.primary_file_id
                      WHERE a.name_key IS NULL
                      LIMIT ?1",
                )
                .map_err(|e| CoreError::Catalog(format!("name key backfill prep: {e}")))?;
            let rows = stmt
                .query_map(params![sql_count(limit)], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| CoreError::Catalog(format!("name key backfill query: {e}")))?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(|e| CoreError::Catalog(format!("name key backfill row: {e}")))?
        };
        if pending.is_empty() {
            return Ok(0);
        }
        {
            let mut update = tx
                .prepare("UPDATE asset SET name_key = ?2 WHERE id = ?1")
                .map_err(|e| CoreError::Catalog(format!("name key backfill update: {e}")))?;
            for (id, rel_path) in &pending {
                update
                    .execute(params![id, name_key(rel_path)])
                    .map_err(|e| CoreError::Catalog(format!("name key backfill {id}: {e}")))?;
            }
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("name key backfill commit: {e}")))?;
        Ok(pending.len())
    }

    /// The library rows of `ids`, in no particular order; an id that is not a library row is
    /// absent.
    pub fn library_rows(&self, ids: &[i64]) -> Result<Vec<LibraryRowFacts>> {
        let mut out = Vec::with_capacity(ids.len());
        // SQLite's default limit on bound parameters is far above a page; chunk anyway so a
        // caller handing over a whole tray or group cannot hit it.
        for chunk in ids.chunks(500) {
            let sql = format!(
                "SELECT a.id, af.rel_path, mt.code, af.size_bytes, af.mtime, a.status,
                        a.deleted_at IS NOT NULL, a.tri_count, a.width_px, a.height_px,
                        a.duration_ms, a.content_hash, s.id, s.name, s.root_path,
                        p.name, af.workspace_rel, p.package_path, pe.tar_offset, pe.size_bytes,
                        EXISTS (SELECT 1 FROM asset_preview v WHERE v.asset_id = a.id),
                        a.favorite = 1 AND a.deleted_at IS NULL,
                        af.missing <> 0, s.state, s.last_seen_at
                   FROM {ROWS}
                  WHERE {IN_LIBRARY} AND a.id IN ({})",
                placeholders(chunk.len())
            );
            let mut stmt = self
                .conn
                .prepare(&sql)
                .map_err(|e| CoreError::Catalog(format!("library rows prep: {e}")))?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
                    let package: Option<String> = r.get(15)?;
                    let workspace_rel: Option<String> = r.get(16)?;
                    // In-pack: a pack asset with no workspace copy (the predicate guarantees its
                    // locator row exists).
                    let in_pack = package.is_some() && workspace_rel.is_none();
                    let locator = if in_pack {
                        Some((
                            r.get::<_, String>(17)?,
                            r.get::<_, Option<i64>>(18)?.unwrap_or(0),
                            r.get::<_, Option<i64>>(19)?.unwrap_or(0),
                        ))
                    } else {
                        None
                    };
                    Ok(LibraryRowFacts {
                        asset_id: r.get(0)?,
                        rel_path: r.get(1)?,
                        media_type: r.get(2)?,
                        size_bytes: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                        mtime: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        status: r.get(5)?,
                        trashed: r.get(6)?,
                        metrics: AssetMetrics::from_row(r, 7)?,
                        content_hash: r.get(11)?,
                        source_id: r.get(12)?,
                        source_name: r.get(13)?,
                        source_root: r.get(14)?,
                        package,
                        workspace_rel,
                        locator,
                        has_preview: r.get(20)?,
                        favorite: r.get(21)?,
                        missing: r.get(22)?,
                        source_state: r.get(23)?,
                        source_last_seen_at: r.get(24)?,
                    })
                })
                .map_err(|e| CoreError::Catalog(format!("library rows query: {e}")))?;
            for row in rows {
                out.push(row.map_err(|e| CoreError::Catalog(format!("library rows row: {e}")))?);
            }
        }
        Ok(out)
    }

    /// The library's rows counted by everything `library_counts` folds them by.
    ///
    /// Counted here rather than by `GROUP BY`: SQLite groups by sorting every row into a temporary
    /// B-tree, which measured ~110 ms at 100k assets against ~45 ms for the scan alone. The groups
    /// number in the dozens, so a short list is the whole aggregate.
    pub fn library_tallies(&self) -> Result<Vec<LibraryTally>> {
        let sql = format!(
            "SELECT a.media_type_id, a.status, a.deleted_at IS NOT NULL, a.package_id IS NOT NULL,
                    a.favorite = 1 AND a.deleted_at IS NULL
               FROM {ROWS}
              WHERE {IN_LIBRARY}"
        );
        let codes = self.media_codes_by_id()?;
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("tallies prep: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| CoreError::Catalog(format!("tallies query: {e}")))?;
        // Keyed by everything but the status, which has a handful of values: no allocation per row.
        type Key = (i64, bool, bool, bool);
        let mut groups: HashMap<Key, Vec<(String, usize)>> = HashMap::new();
        let failed = |e: rusqlite::Error| CoreError::Catalog(format!("tallies row: {e}"));
        while let Some(r) = rows.next().map_err(failed)? {
            let key: Key = (
                r.get(0).map_err(failed)?,
                r.get(2).map_err(failed)?,
                r.get(3).map_err(failed)?,
                r.get(4).map_err(failed)?,
            );
            let status = r
                .get_ref(1)
                .map_err(failed)?
                .as_str()
                .map_err(|e| CoreError::Catalog(format!("tallies row: {e}")))?;
            let statuses = groups.entry(key).or_default();
            match statuses.iter_mut().find(|(s, _)| s == status) {
                Some((_, n)) => *n += 1,
                None => statuses.push((status.to_string(), 1)),
            }
        }
        let mut out = Vec::new();
        for ((media_type_id, trashed, in_pack, favorite), statuses) in groups {
            let media_type = codes.get(&media_type_id).cloned().unwrap_or_default();
            for (status, count) in statuses {
                out.push(LibraryTally {
                    media_type: media_type.clone(),
                    status,
                    trashed,
                    in_pack,
                    favorite,
                    count,
                });
            }
        }
        Ok(out)
    }

    /// `(content hash, asset id)` for every live library row whose hash another live asset shares —
    /// the members of the exact-duplicate groups, ungrouped. Rows without a hash are not here: "not
    /// hashed yet" is not a duplicate of anything.
    pub fn library_duplicate_members(&self) -> Result<Vec<(String, i64)>> {
        let sql = format!(
            "SELECT a.content_hash, a.id
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND {PRESENT} AND a.deleted_at IS NULL AND a.content_hash IN (
                    SELECT content_hash FROM asset
                     WHERE content_hash IS NOT NULL AND deleted_at IS NULL
                     GROUP BY content_hash HAVING COUNT(*) > 1)"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("duplicate members prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("duplicate members query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("duplicate members row: {e}")))
    }

    /// The staging tray's members that are live library rows, in tray order.
    pub fn staged_library_ids(&self) -> Result<Vec<i64>> {
        let Some(tray) = self.active_staging_tray_id()? else {
            return Ok(Vec::new());
        };
        let sql = format!(
            "SELECT a.id
               FROM {ROWS}
               JOIN collection_asset ca ON ca.asset_id = a.id
              WHERE ca.collection_id = ?1 AND a.deleted_at IS NULL AND {IN_LIBRARY}
              ORDER BY ca.added_at, ca.rowid"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("staged prep: {e}")))?;
        let rows = stmt
            .query_map(params![tray], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("staged query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("staged row: {e}")))
    }

    /// Every `media_type.code` the catalog holds, known to this build or not.
    pub fn media_type_codes(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT code FROM media_type ORDER BY code")
            .map_err(|e| CoreError::Catalog(format!("media codes prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("media codes query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("media codes row: {e}")))
    }

    /// Every `asset.status` value stored, including ones this build does not know.
    pub fn status_codes(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT status FROM asset ORDER BY status")
            .map_err(|e| CoreError::Catalog(format!("status codes prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("status codes query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("status codes row: {e}")))
    }

    /// How many live rows the library holds.
    pub fn library_live_count(&self) -> Result<usize> {
        let sql =
            format!("SELECT COUNT(*) FROM {ROWS} WHERE {IN_LIBRARY} AND a.deleted_at IS NULL");
        self.conn
            .query_row(&sql, [], |r| r.get::<_, i64>(0))
            .map(|n| n.max(0) as usize)
            .map_err(|e| CoreError::Catalog(format!("live count: {e}")))
    }

    /// `media_type.id -> code`.
    fn media_codes_by_id(&self) -> Result<HashMap<i64, String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, code FROM media_type")
            .map_err(|e| CoreError::Catalog(format!("media codes: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("media codes: {e}")))?;
        rows.collect::<std::result::Result<_, _>>()
            .map_err(|e| CoreError::Catalog(format!("media codes: {e}")))
    }

    /// The live library's pack rows (in-pack and extracted), grouped by pack id, media type and
    /// stored status — the Packages screen's per-pack figures. Grouped by id, not name: two packs
    /// of one name are two packs. Grouped here rather than by `GROUP BY`, which sorts every row
    /// first (as [`Self::library_tallies`]).
    pub fn library_pack_tallies(&self) -> Result<Vec<PackTally>> {
        let sql = format!(
            "SELECT p.id, a.media_type_id, a.status, af.size_bytes, a.tri_count
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.id IS NOT NULL"
        );
        let codes = self.media_codes_by_id()?;
        let failed = |e: rusqlite::Error| CoreError::Catalog(format!("pack tallies: {e}"));
        let mut stmt = self.conn.prepare(&sql).map_err(failed)?;
        let mut rows = stmt.query([]).map_err(failed)?;
        // pack id -> (media type id, status) -> (count, bytes, triangles)
        type Acc = (usize, i64, i64);
        let mut packs: HashMap<i64, Vec<(i64, String, Acc)>> = HashMap::new();
        while let Some(r) = rows.next().map_err(failed)? {
            let package: i64 = r.get(0).map_err(failed)?;
            let media: i64 = r.get(1).map_err(failed)?;
            let status = r
                .get_ref(2)
                .map_err(failed)?
                .as_str()
                .map_err(|e| CoreError::Catalog(format!("pack tallies: {e}")))?;
            let bytes = r
                .get::<_, Option<i64>>(3)
                .map_err(failed)?
                .unwrap_or(0)
                .max(0);
            let tris = r.get::<_, Option<i64>>(4).map_err(failed)?.unwrap_or(0);
            let groups = packs.entry(package).or_default();
            match groups
                .iter_mut()
                .find(|(m, s, _)| *m == media && s == status)
            {
                Some((_, _, acc)) => {
                    acc.0 += 1;
                    acc.1 += bytes;
                    acc.2 += tris;
                }
                None => groups.push((media, status.to_string(), (1, bytes, tris))),
            }
        }
        let mut out = Vec::new();
        for (package_id, groups) in packs {
            for (media, status, (count, bytes, triangles)) in groups {
                out.push(PackTally {
                    package_id,
                    media_type: codes.get(&media).cloned().unwrap_or_default(),
                    status,
                    count,
                    bytes,
                    triangles,
                });
            }
        }
        Ok(out)
    }

    /// `(asset id, rel_path, size)` of every live library row in pack `package` — what the pack
    /// browser's tree and HEAVIEST IN PACK are drawn from. A missing size reads as 0.
    pub fn library_pack_members(&self, package: i64) -> Result<Vec<(i64, String, i64)>> {
        let sql = format!(
            "SELECT a.id, af.rel_path, COALESCE(af.size_bytes, 0)
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.id = ?1"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("pack members prep: {e}")))?;
        let rows = stmt
            .query_map(params![package], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| CoreError::Catalog(format!("pack members query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("pack members row: {e}")))
    }

    /// Each tag value carried by the live library rows of pack `package`, with how many of those
    /// assets carry it (an asset tagged one value twice counts once).
    pub fn library_pack_tag_counts(&self, package: i64) -> Result<Vec<(String, usize)>> {
        let sql = format!(
            "SELECT t.name, COUNT(DISTINCT a.id)
               FROM {ROWS}
               JOIN asset_tag x ON x.asset_id = a.id
               JOIN tag t       ON t.id = x.tag_id
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.id = ?1
              GROUP BY t.name"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("pack tags prep: {e}")))?;
        let rows = stmt
            .query_map(params![package], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as usize))
            })
            .map_err(|e| CoreError::Catalog(format!("pack tags query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("pack tags row: {e}")))
    }

    /// Of the live library rows in pack `package`: how many were imported into the active
    /// project, and how many into any project the catalog still lists.
    pub fn library_pack_imports(&self, package: i64) -> Result<(usize, usize)> {
        let sql = format!(
            "SELECT
               COALESCE(SUM(EXISTS (SELECT 1 FROM import_record ir
                                      JOIN project pr ON pr.id = ir.project_id AND pr.is_active = 1
                                     WHERE ir.asset_id = a.id)), 0),
               COALESCE(SUM(EXISTS (SELECT 1 FROM import_record ir
                                      JOIN project pr ON pr.id = ir.project_id
                                     WHERE ir.asset_id = a.id)), 0)
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.id = ?1"
        );
        self.conn
            .query_row(&sql, params![package], |r| {
                Ok((
                    r.get::<_, i64>(0)?.max(0) as usize,
                    r.get::<_, i64>(1)?.max(0) as usize,
                ))
            })
            .map_err(|e| CoreError::Catalog(format!("pack imports: {e}")))
    }

    /// The live library's rows grouped by media type and stored status — the Stats overview's
    /// totals and per-type rows — how many distinct pack names they came out of, and the model
    /// with the most triangles. One scan, grouped here rather than by `GROUP BY` (as
    /// [`Self::library_tallies`]).
    pub fn library_type_tallies(&self) -> Result<TypeTallies> {
        let sql = format!(
            "SELECT a.media_type_id, a.status, af.size_bytes, a.tri_count, a.duration_ms, p.name,
                    a.id
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL"
        );
        let codes = self.media_codes_by_id()?;
        let failed = |e: rusqlite::Error| CoreError::Catalog(format!("type tallies: {e}"));
        let text =
            |e: rusqlite::types::FromSqlError| CoreError::Catalog(format!("type tallies: {e}"));
        let mut stmt = self.conn.prepare(&sql).map_err(failed)?;
        let mut rows = stmt.query([]).map_err(failed)?;
        // media type id -> status -> (count, bytes, triangles, duration)
        type Acc = (usize, i64, i64, i64);
        let mut groups: HashMap<i64, Vec<(String, Acc)>> = HashMap::new();
        let mut packs: HashSet<String> = HashSet::new();
        let model = codes
            .iter()
            .find(|(_, code)| code.as_str() == crate::types::MediaType::Model3d.code())
            .map(|(id, _)| *id);
        let mut most: Option<(i64, i64)> = None;
        let positive = |v: Option<i64>| v.unwrap_or(0).max(0);
        while let Some(r) = rows.next().map_err(failed)? {
            let media: i64 = r.get(0).map_err(failed)?;
            let status = r.get_ref(1).map_err(failed)?.as_str().map_err(text)?;
            let bytes = positive(r.get(2).map_err(failed)?);
            let tris = positive(r.get(3).map_err(failed)?);
            let duration = positive(r.get(4).map_err(failed)?);
            if tris > 0 && Some(media) == model {
                let id: i64 = r.get(6).map_err(failed)?;
                let better = match most {
                    None => true,
                    Some((best, n)) => tris > n || (tris == n && id < best),
                };
                if better {
                    most = Some((id, tris));
                }
            }
            if let Some(name) = r
                .get_ref(5)
                .map_err(failed)?
                .as_str_or_null()
                .map_err(text)?
            {
                if !packs.contains(name) {
                    packs.insert(name.to_owned());
                }
            }
            let statuses = groups.entry(media).or_default();
            match statuses.iter_mut().find(|(s, _)| s == status) {
                Some((_, acc)) => {
                    acc.0 += 1;
                    acc.1 += bytes;
                    acc.2 += tris;
                    acc.3 += duration;
                }
                None => statuses.push((status.to_string(), (1, bytes, tris, duration))),
            }
        }
        let mut out = Vec::new();
        for (media_type_id, statuses) in groups {
            for (status, (count, bytes, triangles, duration_ms)) in statuses {
                out.push(TypeTally {
                    media_type_id,
                    media_type: codes.get(&media_type_id).cloned().unwrap_or_default(),
                    status,
                    count,
                    bytes,
                    triangles,
                    duration_ms,
                });
            }
        }
        Ok(TypeTallies {
            tallies: out,
            packs: packs.len(),
            most_triangles: most,
        })
    }

    /// The `n` largest live library rows, largest first, ties to the lower id. A missing size
    /// reads as 0.
    pub fn library_heaviest(&self, n: usize) -> Result<Vec<i64>> {
        let sql = format!(
            "SELECT a.id FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL
              ORDER BY COALESCE(af.size_bytes, 0) DESC, a.id
              LIMIT ?1"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("heaviest prep: {e}")))?;
        let rows = stmt
            .query_map(params![n as i64], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("heaviest query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("heaviest row: {e}")))
    }

    /// `(asset id, rel_path, perceptual hash)` of every live library row that has one — the
    /// near-duplicate review's input.
    pub fn library_perceptual_rows(&self) -> Result<Vec<(i64, String, [u8; 8])>> {
        let sql = format!(
            "SELECT a.id, af.rel_path, af.perceptual_hash FROM {ROWS}
              WHERE {IN_LIBRARY} AND {PRESENT} AND a.deleted_at IS NULL
                AND af.perceptual_hash IS NOT NULL"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("perceptual rows prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                let hex: String = r.get(2)?;
                Ok((r.get(0)?, r.get(1)?, parse_perceptual_hash(&hex)))
            })
            .map_err(|e| CoreError::Catalog(format!("perceptual rows query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("perceptual rows row: {e}")))
    }

    /// `(rel_path, size, mtime)` of a source's live loose files in the library — what a rescan
    /// of it need not hash again. A missing size or time reads as 0.
    pub fn library_loose_sizes(&self, source_id: i64) -> Result<Vec<(String, i64, i64)>> {
        let sql = format!(
            "SELECT af.rel_path, COALESCE(af.size_bytes, 0), COALESCE(af.mtime, 0) FROM {ROWS}
              WHERE {IN_LIBRARY} AND {PRESENT} AND a.deleted_at IS NULL AND a.package_id IS NULL
                AND a.source_id = ?1"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("loose sizes prep: {e}")))?;
        let rows = stmt
            .query_map(params![source_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| CoreError::Catalog(format!("loose sizes query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("loose sizes row: {e}")))
    }
}
