//! The Library's reads answered by SQL against the catalog (v2 P8,
//! `docs/superpowers/plans/2026-11-22-v2-p8-read-model.md`).
//!
//! The snapshot in [`crate::read_model`] answers every Library read from a copy of the whole
//! catalog, rebuilt whenever the catalog generation moves — about 0.4 s and 100 MB at 100k assets,
//! paid by the first read after any write. What is here answers the same reads from the catalog
//! itself: SQL narrows (`lodestash_core::catalog::listing`), and the parts SQLite has no function
//! for — the name key, the triangle buckets and size tiers, the order — are the snapshot's own Rust,
//! shared rather than re-written, so the two paths agree byte for byte
//! (`tests_read_sql.rs` holds them to it).
//!
//! Nothing here is cached: a read costs what its query costs, and a write costs a read nothing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{CatalogReader, LibraryRowFacts, ListingFilter};
use lodestash_core::error::CoreError;
use lodestash_core::types::{AssetStatus, MediaType};

use crate::config::SizeTiers;
use crate::read_model::{InPackLocator, LibraryQuery, LibrarySort, SortPosition, ThumbJob};
use crate::types::{Category, StatusFilter};

/// The name a card shows for a file — its stem — and, lowercased, the key name order and the
/// substring search use. One function for both read paths.
pub fn grid_name(rel_path: &str) -> String {
    Path::new(rel_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel_path.to_string())
}

/// Full-text ranks for a search, `asset_id -> position`, best first; `None` without a query.
///
/// A high cap: the query re-scopes by type, status and the rest afterwards, so truncating here
/// would silently drop matches the person *is* filtering to.
pub fn search_ranks(cat: &CatalogReader, needle: &str) -> Option<HashMap<i64, usize>> {
    if needle.is_empty() {
        return None;
    }
    const HIT_CAP: usize = 100_000;
    let ids = cat.search_assets(needle, HIT_CAP).ok().flatten()?;
    Some(ids.into_iter().enumerate().map(|(r, id)| (id, r)).collect())
}

/// AI-mode ranks: full-text fused with the query embedded into every installed text space.
/// `None` when no local model is installed — the caller then falls back to [`search_ranks`].
pub fn ai_ranks(cat: &CatalogReader, needle: &str) -> Option<HashMap<i64, usize>> {
    if needle.is_empty() {
        return None;
    }
    let spaces = crate::appraise::query_spaces(needle);
    if spaces.is_empty() {
        return None;
    }
    let borrowed: Vec<(&str, &[f32])> = spaces
        .iter()
        .map(|(m, v)| (m.as_str(), v.as_slice()))
        .collect();
    const HIT_CAP: usize = 100_000;
    let ids = cat.hybrid_search(needle, &borrowed, None, HIT_CAP).ok()?;
    Some(ids.into_iter().enumerate().map(|(r, id)| (id, r)).collect())
}

/// The ranks a query orders and matches by.
pub fn ranks_for(cat: &CatalogReader, needle: &str, ai: bool) -> Option<HashMap<i64, usize>> {
    if needle.is_empty() {
        None
    } else if ai {
        ai_ranks(cat, needle).or_else(|| search_ranks(cat, needle))
    } else {
        search_ranks(cat, needle)
    }
}

/// A row's place in a query's order: `(primary, lowercased name, id)` — total, so a keyset page
/// is stable.
pub fn sort_position(
    sort: LibrarySort,
    ranks: Option<&HashMap<i64, usize>>,
    asset_id: i64,
    search_key: String,
    size_bytes: i64,
    triangles: Option<i64>,
) -> SortPosition {
    let primary = match sort {
        LibrarySort::Default => ranks
            .and_then(|m| m.get(&asset_id))
            .map_or(i64::MAX, |&rank| rank as i64),
        LibrarySort::Name => 0,
        LibrarySort::SizeDesc => -size_bytes,
        LibrarySort::SizeAsc => size_bytes,
        LibrarySort::Tris => triangles.map_or(i64::MAX, |t| -t),
    };
    (primary, search_key, asset_id)
}

/// A page of a query's ids, before anything is drawn for them.
#[derive(Debug, Clone, PartialEq)]
pub struct IdPage {
    pub ids: Vec<i64>,
    pub total: usize,
    /// The last id's place, when more follow.
    pub next: Option<SortPosition>,
}

/// `items` in order after `after`, at most `limit`, with the total and where the page ends.
///
/// Selects the page rather than sorting every match: only the rows that land on it are put in
/// order. The positions are unique (they end in the id), so the page is the one a full sort would
/// cut.
pub fn keyset_page(
    mut matched: Vec<(SortPosition, i64)>,
    after: Option<&SortPosition>,
    limit: usize,
) -> IdPage {
    let total = matched.len();
    if let Some(after) = after {
        matched.retain(|(k, _)| k > after);
    }
    let start = total - matched.len();
    let limit = limit.max(1);
    if matched.len() > limit {
        matched.select_nth_unstable_by(limit - 1, |a, b| a.0.cmp(&b.0));
        matched.truncate(limit);
    }
    matched.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let next = (start + matched.len() < total)
        .then(|| matched.last().map(|(k, _)| k.clone()))
        .flatten();
    IdPage {
        ids: matched.into_iter().map(|(_, id)| id).collect(),
        total,
        next,
    }
}

/// Which stored codes parse into one of `wanted` — so SQL compares the codes the catalog really
/// holds, and an unknown code is treated as the snapshot treats it. `None` when nothing is wanted
/// (no constraint); `Some(empty)` when nothing stored can match.
fn codes_matching<T: PartialEq>(
    stored: Vec<String>,
    wanted: &[T],
    parse: impl Fn(&str) -> Option<T>,
) -> Option<Vec<String>> {
    (!wanted.is_empty()).then(|| {
        stored
            .into_iter()
            .filter(|c| parse(c).is_some_and(|v| wanted.contains(&v)))
            .collect()
    })
}

/// [`LibraryQuery`] answered from the catalog.
pub fn query(
    cat: &CatalogReader,
    q: &LibraryQuery,
    tiers: &SizeTiers,
) -> Result<IdPage, CoreError> {
    let empty = IdPage {
        ids: Vec::new(),
        total: 0,
        next: None,
    };
    let media_types = codes_matching(cat.media_type_codes()?, &q.media_types, |c| {
        MediaType::from_code(c)
    });
    // An unknown status reads as the earliest state, as the snapshot hydrates it.
    let statuses = codes_matching(cat.status_codes()?, &q.statuses, |c| {
        Some(AssetStatus::from_code(c).unwrap_or(AssetStatus::Discovered))
    });
    if media_types.as_ref().is_some_and(Vec::is_empty)
        || statuses.as_ref().is_some_and(Vec::is_empty)
    {
        return Ok(empty);
    }
    let filter = ListingFilter {
        trashed: q.trashed_only,
        media_types: media_types.unwrap_or_default(),
        statuses: statuses.unwrap_or_default(),
        source_ids: q.source_ids.clone(),
        package_id: q.scope.package_id,
        collection_id: q.scope.collection_id,
        failed_only: q.scope.failed,
        favorites_only: q.favorites_only || q.filter.favorites_only,
        tag_values: q.filter.traits.iter().cloned().collect(),
    };
    let keys = cat.listing_keys(&filter)?;
    // The filter's Rust half: triangle buckets, size tiers (and the facets no caller sets today,
    // which the snapshot evaluated the same way). Traits were SQL's.
    let mut rest = q.filter.clone();
    rest.traits.clear();
    let needle = q.text.trim().to_lowercase();
    let ranks = ranks_for(cat, &needle, q.ai);
    let matched: Vec<(SortPosition, i64)> = keys
        .into_iter()
        .filter(|k| {
            rest.passes(
                k.size_bytes.max(0) as u64,
                k.tri_count.map(|t| t.max(0) as u32),
                None,
                &[],
                (false, false),
                k.favorite,
                tiers,
            )
        })
        .filter_map(|k| {
            let search_key = grid_name(&k.rel_path).to_lowercase();
            let hit = needle.is_empty()
                || ranks.as_ref().is_some_and(|m| m.contains_key(&k.asset_id))
                || search_key.contains(&needle);
            hit.then(|| {
                (
                    sort_position(
                        q.sort,
                        ranks.as_ref(),
                        k.asset_id,
                        search_key,
                        k.size_bytes,
                        k.tri_count,
                    ),
                    k.asset_id,
                )
            })
        })
        .collect();
    Ok(keyset_page(matched, q.after.as_ref(), q.limit))
}

/// One library row as the engine draws and serves it.
#[derive(Debug, Clone)]
pub struct Row {
    pub facts: LibraryRowFacts,
    /// Where its bytes are on this machine: the library folder for a loose file, the workspace
    /// for an extracted one; `None` for one still inside its pack.
    pub path: Option<PathBuf>,
}

impl Row {
    pub fn media_type(&self) -> Option<MediaType> {
        MediaType::from_code(&self.facts.media_type)
    }

    pub fn in_pack(&self) -> bool {
        self.facts.package.is_some()
    }

    /// The in-pack payload's place in its archive, as the thumbnail and file routes pull it.
    pub fn locator(&self) -> Option<InPackLocator> {
        self.facts
            .locator
            .as_ref()
            .map(|(pack_path, offset, size)| InPackLocator {
                pack_path: pack_path.clone(),
                offset: *offset,
                size: *size,
                ext: Path::new(&self.facts.rel_path)
                    .extension()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            })
    }
}

/// The library rows of `ids`, by id. `workspace` is where extracted payloads live.
pub fn rows(
    cat: &CatalogReader,
    ids: &[i64],
    workspace: Option<&Path>,
) -> Result<HashMap<i64, Row>, CoreError> {
    Ok(cat
        .library_rows(ids)?
        .into_iter()
        .map(|facts| {
            let path = match (&facts.package, &facts.workspace_rel) {
                (None, _) => Some(crate::paths::under(
                    Path::new(&facts.source_root),
                    &facts.rel_path,
                )),
                (Some(_), Some(ws_rel)) => workspace.map(|ws| crate::paths::under(ws, ws_rel)),
                (Some(_), None) => None,
            };
            (facts.asset_id, Row { facts, path })
        })
        .collect())
}

/// One library row, or `None` when `id` is not one.
pub fn row(
    cat: &CatalogReader,
    id: i64,
    workspace: Option<&Path>,
) -> Result<Option<Row>, CoreError> {
    Ok(rows(cat, &[id], workspace)?.remove(&id))
}

/// Everything the thumbnail route needs for one asset — the snapshot's `thumb_job`.
pub fn thumb_job(
    cat: &CatalogReader,
    row: &Row,
    workspace: Option<&Path>,
) -> Result<ThumbJob, CoreError> {
    let id = row.facts.asset_id;
    // A material has no pixels of its own: it wears the texture its graph reaches, if that
    // texture is a library row with bytes on this machine.
    let albedo = if row.facts.media_type == "material" {
        match cat.material_albedo_texture(id).ok().flatten() {
            Some(tex) => self::row(cat, tex, workspace)?.and_then(|r| r.path),
            None => None,
        }
    } else {
        None
    };
    let slot_textures = if row.facts.media_type == "model_3d" {
        cat.model_slot_texture_paths(id, workspace)
            .unwrap_or_default()
    } else {
        Default::default()
    };
    Ok(ThumbJob {
        path: row.path.clone(),
        media_type: row.facts.media_type.clone(),
        albedo,
        slot_textures,
        in_pack: row.locator(),
    })
}

/// What `library_counts` says about the library's rows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counts {
    pub total: usize,
    pub in_pack: usize,
    pub favorites: usize,
    pub trashed: usize,
    pub unidentified: usize,
    pub identified: usize,
    pub confirmed: usize,
    pub duplicate_groups: usize,
    /// `(tab id, count)` in the tabs' order.
    pub tabs: Vec<(String, usize)>,
    /// Live rows per `media_type.code`, in code order.
    pub media_types: Vec<(String, usize)>,
}

/// The library's counts, from grouped counts rather than a pass over every row.
pub fn counts(cat: &CatalogReader) -> Result<Counts, CoreError> {
    let tallies = cat.library_tallies()?;
    let mut c = Counts::default();
    let mut by_code: std::collections::BTreeMap<String, usize> = Default::default();
    let mut tabs: Vec<(Category, usize)> = Category::TABS.iter().map(|(t, _)| (*t, 0)).collect();
    for t in &tallies {
        if t.trashed {
            c.trashed += t.count;
            continue;
        }
        c.total += t.count;
        c.in_pack += if t.in_pack { t.count } else { 0 };
        c.favorites += if t.favorite { t.count } else { 0 };
        let status = AssetStatus::from_code(&t.status).unwrap_or(AssetStatus::Discovered);
        for (f, n) in [
            (StatusFilter::Unidentified, &mut c.unidentified),
            (StatusFilter::Identified, &mut c.identified),
            (StatusFilter::Confirmed, &mut c.confirmed),
        ] {
            if f.matches(status) {
                *n += t.count;
            }
        }
        let media = MediaType::from_code(&t.media_type);
        for (tab, n) in tabs.iter_mut() {
            if tab.matches(media) {
                *n += t.count;
            }
        }
        *by_code.entry(t.media_type.clone()).or_default() += t.count;
    }
    c.tabs = tabs
        .into_iter()
        .map(|(t, n)| (t.id().to_string(), n))
        .collect();
    c.media_types = by_code.into_iter().collect();

    // Exact-duplicate groups the person has not kept: a group is remembered by its member set.
    let dismissed: HashSet<(String, String)> = cat.duplicate_dismissals()?.into_iter().collect();
    let mut groups: HashMap<String, Vec<i64>> = HashMap::new();
    for (hash, id) in cat.library_duplicate_members()? {
        groups.entry(hash).or_default().push(id);
    }
    c.duplicate_groups = groups
        .values()
        .filter(|ids| ids.len() > 1)
        .filter(|ids| {
            !dismissed.contains(&(
                "exact".to_string(),
                lodestash_core::catalog::duplicate_member_key(ids),
            ))
        })
        .count();
    Ok(c)
}
