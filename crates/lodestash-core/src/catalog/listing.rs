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
//! What stays in the engine: the name key (a file stem, Unicode-lowercased), the triangle buckets
//! and size tiers, and the order. Those are Rust functions SQLite does not have; computing them in
//! Rust over narrow rows is what makes the two paths agree byte for byte.

use rusqlite::types::Value as SqlValue;

use super::*;

/// The tables a library row is read from. `p` and `pe` are present only for pack assets.
pub(crate) const ROWS: &str = "asset a
     JOIN asset_file af    ON af.id = a.primary_file_id
     JOIN media_type mt    ON mt.id = a.media_type_id
     JOIN import_source s  ON s.id = a.source_id
     LEFT JOIN package p        ON p.id = a.package_id
     LEFT JOIN package_entry pe ON pe.id = af.package_entry_id";

/// Is this row in the library (live or in the Trash)? A loose file not flagged missing and not
/// deleted from disk; an extracted pack asset (its bytes in the workspace); or an in-pack one (its
/// bytes still inside the archive, at a recorded locator). Anything else — a missing file, a pack
/// asset with neither a workspace copy nor a locator — is not drawn anywhere.
pub(crate) const IN_LIBRARY: &str = "af.missing = 0 AND (
        (a.package_id IS NULL AND a.file_deleted_at IS NULL)
     OR (p.id IS NOT NULL AND af.workspace_rel IS NOT NULL)
     OR (p.id IS NOT NULL AND af.workspace_rel IS NULL AND pe.id IS NOT NULL))";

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
    pub package: String,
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

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

impl Catalog {
    /// The rows a Library query keeps, unordered: the filter's SQL half (see [`ListingFilter`]).
    pub fn listing_keys(&self, f: &ListingFilter) -> Result<Vec<ListingKey>> {
        let mut sql = format!(
            "SELECT a.id, af.rel_path, af.size_bytes, a.tri_count,
                    a.favorite = 1 AND a.deleted_at IS NULL
               FROM {ROWS} WHERE {IN_LIBRARY}"
        );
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
                })
            })
            .map_err(|e| CoreError::Catalog(format!("listing query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("listing row: {e}")))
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
                        a.favorite = 1 AND a.deleted_at IS NULL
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
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND a.content_hash IN (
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

    /// The live library's pack rows (in-pack and extracted), grouped by pack name, media type and
    /// stored status — the Packages screen's per-pack figures. Grouped here rather than by
    /// `GROUP BY`, which sorts every row first (as [`Self::library_tallies`]).
    pub fn library_pack_tallies(&self) -> Result<Vec<PackTally>> {
        let sql = format!(
            "SELECT p.name, a.media_type_id, a.status, af.size_bytes, a.tri_count
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.id IS NOT NULL"
        );
        let codes = self.media_codes_by_id()?;
        let failed = |e: rusqlite::Error| CoreError::Catalog(format!("pack tallies: {e}"));
        let mut stmt = self.conn.prepare(&sql).map_err(failed)?;
        let mut rows = stmt.query([]).map_err(failed)?;
        // pack name -> (media type id, status) -> (count, bytes, triangles)
        type Acc = (usize, i64, i64);
        let mut packs: HashMap<String, Vec<(i64, String, Acc)>> = HashMap::new();
        while let Some(r) = rows.next().map_err(failed)? {
            let name = r
                .get_ref(0)
                .map_err(failed)?
                .as_str()
                .map_err(|e| CoreError::Catalog(format!("pack tallies: {e}")))?;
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
            if !packs.contains_key(name) {
                packs.insert(name.to_owned(), Vec::new());
            }
            let groups = packs.get_mut(name).expect("inserted above");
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
        for (package, groups) in packs {
            for (media, status, (count, bytes, triangles)) in groups {
                out.push(PackTally {
                    package: package.clone(),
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

    /// `(asset id, rel_path, size)` of every live library row in the packs named `package` — what
    /// the pack browser's tree and HEAVIEST IN PACK are drawn from. A missing size reads as 0.
    pub fn library_pack_members(&self, package: &str) -> Result<Vec<(i64, String, i64)>> {
        let sql = format!(
            "SELECT a.id, af.rel_path, COALESCE(af.size_bytes, 0)
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.name = ?1"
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

    /// Each tag value carried by the live library rows of the packs named `package`, with how
    /// many of those assets carry it (an asset tagged one value twice counts once).
    pub fn library_pack_tag_counts(&self, package: &str) -> Result<Vec<(String, usize)>> {
        let sql = format!(
            "SELECT t.name, COUNT(DISTINCT a.id)
               FROM {ROWS}
               JOIN asset_tag x ON x.asset_id = a.id
               JOIN tag t       ON t.id = x.tag_id
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.name = ?1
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

    /// Of the live library rows in the packs named `package`: how many were imported into the
    /// active project, and how many into any project the catalog still lists.
    pub fn library_pack_imports(&self, package: &str) -> Result<(usize, usize)> {
        let sql = format!(
            "SELECT
               COALESCE(SUM(EXISTS (SELECT 1 FROM import_record ir
                                      JOIN project pr ON pr.id = ir.project_id AND pr.is_active = 1
                                     WHERE ir.asset_id = a.id)), 0),
               COALESCE(SUM(EXISTS (SELECT 1 FROM import_record ir
                                      JOIN project pr ON pr.id = ir.project_id
                                     WHERE ir.asset_id = a.id)), 0)
               FROM {ROWS}
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND p.name = ?1"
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
    /// totals and per-type rows — and how many distinct pack names they came out of. One scan,
    /// grouped here rather than by `GROUP BY` (as [`Self::library_tallies`]).
    pub fn library_type_tallies(&self) -> Result<(Vec<TypeTally>, usize)> {
        let sql = format!(
            "SELECT a.media_type_id, a.status, af.size_bytes, a.tri_count, a.duration_ms, p.name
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
        let positive = |v: Option<i64>| v.unwrap_or(0).max(0);
        while let Some(r) = rows.next().map_err(failed)? {
            let media: i64 = r.get(0).map_err(failed)?;
            let status = r.get_ref(1).map_err(failed)?.as_str().map_err(text)?;
            let bytes = positive(r.get(2).map_err(failed)?);
            let tris = positive(r.get(3).map_err(failed)?);
            let duration = positive(r.get(4).map_err(failed)?);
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
        Ok((out, packs.len()))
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
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND af.perceptual_hash IS NOT NULL"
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
              WHERE {IN_LIBRARY} AND a.deleted_at IS NULL AND a.package_id IS NULL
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
