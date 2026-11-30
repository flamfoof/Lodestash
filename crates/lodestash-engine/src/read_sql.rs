//! The Library's reads answered by SQL against the catalog (v2 P8,
//! `docs/superpowers/plans/2026-11-22-v2-p8-read-model.md`).
//!
//! This is the read model. It replaced a snapshot of the whole catalog that every Library read
//! was answered from, rebuilt whenever the catalog generation moved — about 0.4 s and 100 MB at
//! 100k assets, paid by the first read after any write. Here SQL narrows
//! (`lodestash_core::catalog::listing`), and the parts SQLite has no function for — the name key,
//! the triangle buckets and size tiers, the order, the duplicate groups' union-find — are Rust
//! over narrow rows. Each read was proven to answer what the snapshot answered before it went;
//! those answers are recorded, and `tests_read_sql.rs` holds the reads to them.
//!
//! Nothing here is cached: a read costs what its query costs, and a write costs a read nothing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{
    name_key, CatalogReader, FolderScope, LibraryRowFacts, ListingFilter, ListingSort, TextMatch,
};
use lodestash_core::error::CoreError;
use lodestash_core::types::{AssetStatus, MediaType};

use crate::config::SizeTiers;
use crate::types::{Category, ContentFilter, StatusFilter};

// ── The read model's shapes ───────────────────────────────────────────────────────────────────

/// Where one in-pack payload lives inside its `.unitypackage` — everything
/// `thumbs::ensure_in_pack_scratch` needs to pull it without going back to the catalog.
#[derive(Debug, Clone)]
pub struct InPackLocator {
    pub pack_path: String,
    pub offset: i64,
    pub size: i64,
    /// The asset's own extension, so the pulled scratch file decodes as what it is rather than
    /// as the archive it came out of.
    pub ext: String,
}

/// What the thumbnail handler needs for one asset, read in one go.
pub struct ThumbJob {
    pub path: Option<PathBuf>,
    pub media_type: String,
    /// Only set for materials: the texture its shader ball wears.
    pub albedo: Option<PathBuf>,
    /// For a model: the catalog's albedo per material slot (v1 plan S08). Empty for every other
    /// media type, and for a model the graph paints nothing of.
    pub slot_textures: std::collections::BTreeMap<u32, PathBuf>,
    /// `Some` when the bytes are still inside a pack — the handler decides whether pulling them
    /// is worth it (see `protocol::in_pack_scratch`).
    pub in_pack: Option<InPackLocator>,
}

/// The Library's sort keys (owner decision 2026-11-19: the prototype's five). Each is a total
/// order — ties fall to the lowercased name, then the asset id — so a cursor page is stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySort {
    /// Relevance to the search text, best first; with no text, name order.
    #[default]
    Default,
    /// Name A–Z.
    Name,
    /// Largest file first.
    SizeDesc,
    /// Smallest file first.
    SizeAsc,
    /// Most triangles first; assets with no triangle count last.
    Tris,
}

impl LibrarySort {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "default" => Self::Default,
            "name" => Self::Name,
            "size_desc" => Self::SizeDesc,
            "size_asc" => Self::SizeAsc,
            "tris" => Self::Tris,
            _ => return None,
        })
    }
}

/// Where a page ends: the last asset's place in the sort, `(primary, name, id)`.
pub type SortPosition = (i64, String, i64);

/// One Library query (the `query_assets` operation, v2 plan Task 3.6): the snapshot's filters,
/// sort and a keyset page.
#[derive(Debug, Clone, Default)]
pub struct LibraryQuery {
    pub text: String,
    /// Rank by meaning (falls back to full-text when no model is loaded).
    pub ai: bool,
    /// With `ai`: the text embedded into every space a model answers for (`Engine::embed_query`).
    /// Empty: no model can encode it, and the text is ranked by full-text alone.
    pub spaces: Vec<(String, Vec<f32>)>,
    /// Empty: every media type.
    pub media_types: Vec<MediaType>,
    /// Empty: every status.
    pub statuses: Vec<AssetStatus>,
    /// Empty: every library.
    pub source_ids: Vec<i64>,
    /// A pack's, a collection's or the failed assets.
    pub scope: ListingScope,
    /// A folder of the one library in `source_ids` (the Folders view).
    pub folder: Option<FolderScope>,
    /// Traits, triangle buckets and size tiers — the ⚑ popover's.
    pub filter: ContentFilter,
    pub favorites_only: bool,
    /// The Trash instead of the library.
    pub trashed_only: bool,
    pub sort: LibrarySort,
    /// Start after this place (the previous page's last).
    pub after: Option<SortPosition>,
    pub limit: usize,
    /// Count every match, however many. Otherwise the total is exact up to [`TOTAL_CAP`] and a
    /// lower bound past it ([`IdPage::total_is_lower_bound`]).
    pub exact_total: bool,
}

/// How many matches a page counts before its total becomes a lower bound (owner decision
/// 2026-11-23: "1–100 of 10,000+" is fine). Counting stops one past it, so a page's total costs at
/// most this many rows read, whatever the library's size — about 2 ms at 100k assets.
pub const TOTAL_CAP: usize = 10_000;

/// What a [`LibraryQuery`] is scoped to beyond its facets. Each narrows to live assets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListingScope {
    pub package_id: Option<i64>,
    pub collection_id: Option<i64>,
    /// Only assets a stage failed on with an error.
    pub failed: bool,
}

/// One pack on the Packages screen (UI-SPEC §4), publisher → pack.
#[derive(Debug)]
pub struct PackageRow {
    pub id: i64,
    pub name: String,
    pub publisher: String,
    pub category: Option<String>,
    /// Indexed assets **actually in the catalog** for this pack, not the manifest's claim.
    ///
    /// `package.asset_count` is populated for 1 of 87 packs here, so trusting it would show a
    /// library of blanks. Counting the rows we hold is the number the Browse → link will land on,
    /// which is the only count worth printing next to it.
    pub count: usize,
    pub unidentified: usize,
    pub bytes: i64,
    /// Sum of the package's model triangle counts — the stats sheet's triangles tile.
    pub triangles: i64,
    /// Per-media-type breakdown, same shape as the Stats screen's `TypeStat`.
    pub by_type: Vec<TypeStat>,
    pub pinned: bool,
    /// M23 — its extracted bytes are worth keeping. Separate from `pinned` (Add to Library).
    pub keep_cached: bool,
    /// Where its `.unitypackage` lives — what Retarget… replaces (UI-SPEC §15).
    pub package_path: String,
    /// Its `.unitypackage` still resolves on disk. False ⇒ nothing more can be pulled from it,
    /// and whatever was already extracted is the only copy (UI-SPEC §15 Retarget…).
    pub archive_present: bool,
    /// The pack has been unpacked to the workspace at some point (DATA-MODEL §7).
    pub extracted: bool,
    /// What the pack states about itself (DATA-MODEL §7): its version and licence.
    pub version: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
}

/// [`pack_details`].
#[derive(Debug, Default)]
pub struct PackDetails {
    /// `(tag, assets carrying it)`, most used first.
    pub tags: Vec<(String, usize)>,
    /// Asset ids, largest first.
    pub heaviest: Vec<i64>,
    /// Live assets imported into the active project.
    pub imported_to_active: usize,
    /// Live assets imported into any project.
    pub imported_anywhere: usize,
}

/// One folder in the pack browser's left tree (PACK-DIRECTORY-NAV §5).
#[derive(Debug, Clone)]
pub struct PackDirNode {
    /// Pack-relative path, `/`-separated — the value the browse `dir` is set to on click.
    pub path: String,
    /// Last path segment — what the row reads.
    pub name: String,
    /// 1-based depth; the top folders of the pack are depth 1.
    pub depth: usize,
    /// Assets whose parent folder is this one.
    pub direct: usize,
    /// Everything at or under this folder.
    pub recursive: usize,
    /// True when some other folder nests under this one (shows the expand chevron).
    pub has_children: bool,
}

#[derive(Debug)]
pub struct TypeStat {
    /// `media_type.code`, so the frontend reuses its existing colour and icon maps.
    pub media_type: String,
    pub count: usize,
    pub bytes: i64,
    pub triangles: i64,
    pub duration_ms: i64,
}

// ── Rows and order ─────────────────────────────────────────────────────────────────────────────

/// The name a card shows for a file — its stem. Lowercased it is the key name order and the
/// substring search use, [`lodestash_core::catalog::name_key`], which the catalog stores (M41).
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

/// A search's order: each hit's place, best first — and, when it is an AI ranking, each hit's
/// fused score, which its match is measured from (ADR-0037).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ranking {
    /// `asset_id -> position`, best first.
    pub at: HashMap<i64, usize>,
    /// `asset_id -> fused RRF score` for an AI ranking; `None` for full-text, which has no match.
    pub fused: Option<HashMap<i64, f64>>,
}

impl Ranking {
    fn by_name(at: HashMap<i64, usize>) -> Self {
        Self { at, fused: None }
    }

    /// The best fused score among `ids` — every row a query keeps, so the filters decide which
    /// result is the best one. `None` when this is not an AI ranking, or when it placed none of
    /// them — nothing was close (ADR-0038), and what is kept was kept by its name alone.
    pub fn best_among(&self, ids: impl Iterator<Item = i64>) -> Option<f64> {
        let fused = self.fused.as_ref()?;
        ids.filter_map(|id| fused.get(&id).copied())
            .reduce(f64::max)
    }

    /// The match of each of `page` (ADR-0037): its fused score as a share of `best`
    /// ([`Self::best_among`]); `None` for an id the ranking did not place (a name match only).
    /// `None` altogether when this is not an AI ranking.
    pub fn matches(&self, best: f64, page: &[i64]) -> Option<Vec<Option<f32>>> {
        let fused = self.fused.as_ref()?;
        Some(
            page.iter()
                .map(|id| {
                    fused
                        .get(id)
                        .map(|&s| lodestash_core::fusion::relative_match(s, best))
                })
                .collect(),
        )
    }
}

/// AI-mode ranks: full-text fused with the query embedded into every space in `spaces`
/// ([`LibraryQuery::spaces`]), each hit with its fused score; a neighbour under its space's floor
/// is not close and does not rank (ADR-0038). `None` when `spaces` is empty — no
/// model could encode the query; the caller then falls back to [`search_ranks`].
pub fn ai_ranks(
    cat: &CatalogReader,
    needle: &str,
    spaces: &[(String, Vec<f32>)],
) -> Option<Ranking> {
    if needle.is_empty() || spaces.is_empty() {
        return None;
    }
    const HIT_CAP: usize = 100_000;
    let fused = cat
        .hybrid_search_scored(
            needle,
            &crate::appraise::floored_spaces(spaces),
            None,
            HIT_CAP,
        )
        .ok()?;
    Some(Ranking {
        at: fused
            .iter()
            .enumerate()
            .map(|(r, &(id, _))| (id, r))
            .collect(),
        fused: Some(fused.into_iter().collect()),
    })
}

/// The ranks `q` orders and matches by, for its lowercased text `needle`.
pub fn ranks_for(cat: &CatalogReader, needle: &str, q: &LibraryQuery) -> Option<Ranking> {
    if needle.is_empty() {
        None
    } else if q.ai {
        ai_ranks(cat, needle, &q.spaces).or_else(|| search_ranks(cat, needle).map(Ranking::by_name))
    } else {
        search_ranks(cat, needle).map(Ranking::by_name)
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
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IdPage {
    pub ids: Vec<i64>,
    pub total: usize,
    /// `total` is [`TOTAL_CAP`] and there are more matches than that.
    pub total_is_lower_bound: bool,
    /// The last id's place, when more follow.
    pub next: Option<SortPosition>,
    /// For an AI ranking, each id's match in `ids`' order ([`Ranking::matches`]); `None` otherwise.
    pub matches: Option<Vec<Option<f32>>>,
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
        total_is_lower_bound: false,
        next,
        matches: None,
    }
}

/// [`keyset_page`] for a search ranked by `ranking`: the page, with each id's match when the
/// ranking is an AI one — measured against the best of every row `matched` holds, not this page's.
fn ranked_page(
    matched: Vec<(SortPosition, i64)>,
    ranking: Option<&Ranking>,
    after: Option<&SortPosition>,
    limit: usize,
) -> IdPage {
    // The best is read before the page is cut: every page of one result shares it.
    let best = ranking.and_then(|r| r.best_among(matched.iter().map(|(_, id)| *id)));
    let mut page = keyset_page(matched, after, limit);
    if let (Some(r), Some(best)) = (ranking, best) {
        page.matches = r.matches(best, &page.ids);
    }
    page
}

/// Which stored codes parse into one of `wanted` — so SQL compares the codes the catalog really
/// holds, and an unknown code is treated as the snapshot treats it. `None` when nothing is wanted
/// (no constraint); `Some(empty)` when nothing stored can match. The stored codes are read only
/// when something is wanted (the statuses are a scan of every asset).
fn codes_matching<T: PartialEq>(
    stored: impl FnOnce() -> Result<Vec<String>, CoreError>,
    wanted: &[T],
    parse: impl Fn(&str) -> Option<T>,
) -> Result<Option<Vec<String>>, CoreError> {
    if wanted.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        stored()?
            .into_iter()
            .filter(|c| parse(c).is_some_and(|v| wanted.contains(&v)))
            .collect(),
    ))
}

/// [`LibraryQuery`] answered from the catalog.
///
/// In SQL, once every library row carries its stored name key (M41): the filters, the order and
/// the page cut, so a page in name order reads about its own rows, and a total that stops
/// counting at [`TOTAL_CAP`] unless the query asks for an exact one. A search ranks its hits in
/// Rust (the full-text ranks are Rust's) over the rows SQL kept, and counts them all. While the
/// idle lane is still backfilling the keys, [`query_in_rust`] answers — the step-1 path, which
/// the SQL path was proven against, page for page.
pub fn query(
    cat: &CatalogReader,
    q: &LibraryQuery,
    tiers: &SizeTiers,
) -> Result<IdPage, CoreError> {
    let Some(filter) = listing_filter(cat, q)? else {
        return Ok(IdPage::default());
    };
    if !cat.name_keys_complete()? {
        return query_in_rust(cat, q, tiers, filter);
    }
    query_in_sql(cat, q, tiers, filter, TOTAL_CAP)
}

/// The SQL half of `q` that both paths share — `None` when no stored code can match it.
pub(crate) fn listing_filter(
    cat: &CatalogReader,
    q: &LibraryQuery,
) -> Result<Option<ListingFilter>, CoreError> {
    let media_types = codes_matching(
        || cat.media_type_codes(),
        &q.media_types,
        MediaType::from_code,
    )?;
    // An unknown status reads as the earliest state, as the snapshot hydrates it.
    let statuses = codes_matching(
        || cat.status_codes(),
        &q.statuses,
        |c| Some(AssetStatus::from_code(c).unwrap_or(AssetStatus::Discovered)),
    )?;
    if media_types.as_ref().is_some_and(Vec::is_empty)
        || statuses.as_ref().is_some_and(Vec::is_empty)
    {
        return Ok(None);
    }
    Ok(Some(ListingFilter {
        trashed: q.trashed_only,
        media_types: media_types.unwrap_or_default(),
        statuses: statuses.unwrap_or_default(),
        source_ids: q.source_ids.clone(),
        package_id: q.scope.package_id,
        collection_id: q.scope.collection_id,
        failed_only: q.scope.failed,
        favorites_only: q.favorites_only || q.filter.favorites_only,
        tag_values: q.filter.traits.iter().cloned().collect(),
        folder: q.folder.clone(),
        ..Default::default()
    }))
}

/// All of `q`'s narrowing as SQL — facets, triangle buckets, size tiers and a search's matches —
/// for the reads that count rows rather than page them (the Folders view's levels); `None` when
/// nothing can match. A search matches its full-text hits and the stored name keys: while M41's
/// backfill is still filling a catalog older than it, a name not yet keyed is found by its hits
/// alone.
pub fn counted_filter(
    cat: &CatalogReader,
    q: &LibraryQuery,
    tiers: &SizeTiers,
) -> Result<Option<ListingFilter>, CoreError> {
    let Some(mut filter) = listing_filter(cat, q)? else {
        return Ok(None);
    };
    if q.filter.min_rating.is_some_and(|m| m > 0) || q.filter.link.is_some() {
        return Ok(None);
    }
    filter.size_ranges = q
        .filter
        .sizes
        .iter()
        .map(|&t| tiers.byte_range(t))
        .collect();
    filter.tri_ranges = q.filter.tri_buckets.iter().map(|b| b.range()).collect();
    let needle = q.text.trim().to_lowercase();
    if !needle.is_empty() {
        let ranks = ranks_for(cat, &needle, q);
        filter.text = Some(TextMatch {
            needle,
            hits: ranks
                .as_ref()
                .map(|m| m.at.keys().copied().collect())
                .unwrap_or_default(),
        });
    }
    Ok(Some(filter))
}

/// `q` with the order, the triangle buckets, the size tiers and the name search in SQL over the
/// stored name keys (see [`query`]). Without a search, the total stops counting past `cap` unless
/// the query asks for an exact one.
pub(crate) fn query_in_sql(
    cat: &CatalogReader,
    q: &LibraryQuery,
    tiers: &SizeTiers,
    mut filter: ListingFilter,
    cap: usize,
) -> Result<IdPage, CoreError> {
    // The facets no caller sets today, as `ContentFilter::passes` reads them for a row with no
    // rating and no links: a minimum rating or a link constraint keeps nothing.
    if q.filter.min_rating.is_some_and(|m| m > 0) || q.filter.link.is_some() {
        return Ok(IdPage::default());
    }
    filter.size_ranges = q
        .filter
        .sizes
        .iter()
        .map(|&t| tiers.byte_range(t))
        .collect();
    filter.tri_ranges = q.filter.tri_buckets.iter().map(|b| b.range()).collect();
    let limit = q.limit.max(1);
    let needle = q.text.trim().to_lowercase();
    if !needle.is_empty() {
        // A search: SQL keeps the rows whose name holds the text or that the full-text search
        // hit; their order is by rank, which is Rust's.
        let ranks = ranks_for(cat, &needle, q);
        filter.text = Some(TextMatch {
            needle,
            hits: ranks
                .as_ref()
                .map(|m| m.at.keys().copied().collect())
                .unwrap_or_default(),
        });
        let matched: Vec<(SortPosition, i64)> = cat
            .listing_keys(&filter)?
            .into_iter()
            .map(|k| {
                let key = k.name_key.unwrap_or_default();
                let at = sort_position(
                    q.sort,
                    ranks.as_ref().map(|r| &r.at),
                    k.asset_id,
                    key,
                    k.size_bytes,
                    k.tri_count,
                );
                (at, k.asset_id)
            })
            .collect();
        return Ok(ranked_page(
            matched,
            ranks.as_ref(),
            q.after.as_ref(),
            limit,
        ));
    }
    let sort = match q.sort {
        // With no text every row ranks last: name order.
        LibrarySort::Default => ListingSort::Constant(i64::MAX),
        LibrarySort::Name => ListingSort::Constant(0),
        LibrarySort::SizeDesc => ListingSort::SizeDesc,
        LibrarySort::SizeAsc => ListingSort::SizeAsc,
        LibrarySort::Tris => ListingSort::TrisDesc,
    };
    // One row past the page says whether another follows.
    let mut rows = cat.listing_page(&filter, sort, q.after.as_ref(), limit + 1)?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next = more.then(|| rows.last().cloned()).flatten();
    let (total, total_is_lower_bound) = if q.exact_total {
        (cat.listing_count(&filter, None)?, false)
    } else {
        let n = cat.listing_count(&filter, Some(cap))?;
        (n.min(cap), n > cap)
    };
    Ok(IdPage {
        ids: rows.into_iter().map(|(_, _, id)| id).collect(),
        total,
        total_is_lower_bound,
        next,
        matches: None,
    })
}

/// `q` with the order, the triangle buckets and the size tiers in Rust over every row the SQL
/// filter keeps, each row's name key computed from its path: the read model's path before M41,
/// and its answer while the keys are being backfilled. The SQL path is held to it, query for
/// query (`tests_read_sql`).
pub fn query_in_rust(
    cat: &CatalogReader,
    q: &LibraryQuery,
    tiers: &SizeTiers,
    filter: ListingFilter,
) -> Result<IdPage, CoreError> {
    let keys = cat.listing_keys(&filter)?;
    // The filter's Rust half: triangle buckets, size tiers (and the facets no caller sets today,
    // which the snapshot evaluated the same way). Traits were SQL's.
    let mut rest = q.filter.clone();
    rest.traits.clear();
    let needle = q.text.trim().to_lowercase();
    let ranks = ranks_for(cat, &needle, q);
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
            let search_key = name_key(&k.rel_path);
            let hit = needle.is_empty()
                || ranks
                    .as_ref()
                    .is_some_and(|m| m.at.contains_key(&k.asset_id))
                || search_key.contains(&needle);
            hit.then(|| {
                (
                    sort_position(
                        q.sort,
                        ranks.as_ref().map(|r| &r.at),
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
    Ok(ranked_page(
        matched,
        ranks.as_ref(),
        q.after.as_ref(),
        q.limit,
    ))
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

    c.duplicate_groups = open_exact_groups(cat)?;
    Ok(c)
}

/// The exact-duplicate groups the person has not kept — what the nav badge and Stats count. A
/// group is remembered by its member set, a member kept apart by its pair with the keeper
/// ([`review_view`]), so the count is the review's own.
fn open_exact_groups(cat: &CatalogReader) -> Result<usize, CoreError> {
    let dismissed = dismissed(cat)?;
    if dismissed.is_empty() {
        // Nothing kept: no keeper is needed to count, and the members' rows are not read.
        let mut groups: HashMap<String, usize> = HashMap::new();
        for (hash, _) in cat.library_duplicate_members()? {
            *groups.entry(hash).or_default() += 1;
        }
        return Ok(groups.values().filter(|&&n| n > 1).count());
    }
    Ok(exact_groups(cat)?
        .into_iter()
        .filter(|g| !review_view(&dismissed, "exact", g.clone()).1)
        .count())
}

// ── Duplicates (P8 step 6) ────────────────────────────────────────────────────────────────────

/// One duplicate group (UI-SPEC §5) — never auto-resolved: a review queue.
#[derive(Debug, Clone, PartialEq)]
pub struct DupGroup {
    /// The exact group's content hash, or the near group's first member's perceptual hash in
    /// hex. It is also the group's identity.
    pub hash: String,
    /// The keeper's size.
    pub size_bytes: i64,
    /// Highest status, ties to the lowest id (earliest indexed) — always `ids[0]`.
    pub keeper: i64,
    /// The members come from different packs — the interesting case.
    pub cross_pack: bool,
    /// Members, keeper first.
    pub ids: Vec<i64>,
    /// A near group's members' perceptual hashes, by asset id ([`near_similarity`]); empty for an
    /// exact group.
    pub perceptual: Vec<(i64, [u8; 8])>,
}

/// What a duplicate group's keeper and figures are chosen from, per member.
#[derive(Debug, Clone)]
pub struct DupMember {
    pub id: i64,
    pub status: AssetStatus,
    pub size_bytes: i64,
    pub package: Option<String>,
}

/// Lifecycle order, for picking a keeper: the most-appraised copy carries the work someone
/// already did on it (DATA-MODEL §8).
pub fn status_rank(s: AssetStatus) -> u8 {
    match s {
        AssetStatus::Confirmed => 3,
        AssetStatus::Identified => 2,
        AssetStatus::Indexed => 1,
        AssetStatus::Discovered => 0,
    }
}

/// One group from its members: keeper first, its size, whether the members span packs. `None`
/// when fewer than two members are left — a group whose rows went between the read of its hashes
/// and the read of its members is no group, and must not be drawn (or panic) as one.
pub fn dup_group(hash: String, mut members: Vec<DupMember>) -> Option<DupGroup> {
    if members.len() < 2 {
        return None;
    }
    members.sort_by_key(|m| (std::cmp::Reverse(status_rank(m.status)), m.id));
    let keeper = &members[0];
    let first_pack = keeper.package.as_deref();
    Some(DupGroup {
        size_bytes: keeper.size_bytes,
        keeper: keeper.id,
        cross_pack: members.iter().any(|m| m.package.as_deref() != first_pack),
        ids: members.iter().map(|m| m.id).collect(),
        hash,
        perceptual: Vec::new(),
    })
}

/// Biggest reclaimable bytes first; the hash breaks ties (groups never share one).
pub fn sort_groups(groups: &mut [DupGroup]) {
    groups.sort_by(|a, b| {
        let waste = |g: &DupGroup| g.size_bytes * (g.ids.len() as i64 - 1);
        waste(b).cmp(&waste(a)).then_with(|| a.hash.cmp(&b.hash))
    });
}

/// Near-duplicates: perceptual hashes at most this many bits apart join one group.
pub const NEAR_HAMMING: u32 = 6;
/// The pairwise comparison is n², so only the first this many hashed rows (in name order) are
/// compared — the honest shape for a review screen that pages.
pub const NEAR_CAP: usize = 4_000;

/// How many of two perceptual hashes' 64 bits differ.
pub fn hamming(a: &[u8; 8], b: &[u8; 8]) -> u32 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x ^ y).count_ones())
        .sum()
}

/// A near group's similarity, in whole percent (UI-SPEC §5's `near-identical · 96%`;
/// IDENTIFICATION-AND-SEARCH §8): each member listed against the
/// keeper by the measure the group was found by — `100 × (64 − d) / 64` for `d` differing bits
/// of their perceptual hashes — and the least alike member's figure, rounded down, so the number
/// never says more than the hashes do. `None` for an exact group, or where the keeper's hash is
/// not known.
pub fn near_similarity(g: &DupGroup) -> Option<u32> {
    let of = |id: i64| g.perceptual.iter().find(|(m, _)| *m == id).map(|(_, h)| h);
    let keeper = of(g.keeper)?;
    g.ids
        .iter()
        .filter(|&&id| id != g.keeper)
        .filter_map(|&id| of(id))
        .map(|h| 100 * (64 - hamming(keeper, h)) / 64)
        .min()
}

/// The connected groups of `hashes` within [`NEAR_HAMMING`] bits (union-find), each a list of
/// indices into `hashes` in input order, groups ordered by their first index. Singletons too.
pub fn near_components(hashes: &[[u8; 8]]) -> Vec<Vec<usize>> {
    fn root(parent: &[usize], mut i: usize) -> usize {
        while parent[i] != i {
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<usize> = (0..hashes.len()).collect();
    for i in 0..hashes.len() {
        for j in i + 1..hashes.len() {
            if hamming(&hashes[i], &hashes[j]) <= NEAR_HAMMING {
                let (ri, rj) = (root(&parent, i), root(&parent, j));
                parent[ri] = rj;
            }
        }
    }
    let mut by_root: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..hashes.len() {
        by_root.entry(root(&parent, i)).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = by_root.into_values().collect();
    out.sort_by_key(|g| g[0]);
    out
}

/// A perceptual hash as the group key spells it.
pub fn hex8(h: &[u8; 8]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// The kept groups (*Keep both*, M36): `(kind, member key)`.
pub fn dismissed(cat: &CatalogReader) -> Result<HashSet<(String, String)>, CoreError> {
    Ok(cat.duplicate_dismissals()?.into_iter().collect())
}

fn member_key(ids: &[i64]) -> String {
    lodestash_core::catalog::duplicate_member_key(ids)
}

/// The group as the review lists it, and whether the person has kept it.
///
/// A group is kept when its member set was kept (*Keep both* on the group, M36). A member is kept
/// apart from its keeper when the pair `{keeper, member}` was (*Keep both* on the member shown of
/// a larger group, UI-SPEC §5): the group is listed without it, and once no member is left beside
/// the keeper the group counts as kept. A kept group is answered whole.
pub fn review_view(
    dismissed: &HashSet<(String, String)>,
    kind: &str,
    g: DupGroup,
) -> (DupGroup, bool) {
    let kept = |ids: &[i64]| dismissed.contains(&(kind.to_string(), member_key(ids)));
    if kept(&g.ids) {
        return (g, true);
    }
    let left: Vec<i64> = g
        .ids
        .iter()
        .copied()
        .filter(|&m| m == g.keeper || !kept(&[g.keeper, m]))
        .collect();
    if left.len() < 2 || kept(&left) {
        return (g, true);
    }
    (DupGroup { ids: left, ..g }, false)
}

/// The members of `ids` as groups are built from them.
fn dup_members(cat: &CatalogReader, ids: &[i64]) -> Result<HashMap<i64, DupMember>, CoreError> {
    Ok(cat
        .library_rows(ids)?
        .into_iter()
        .map(|f| {
            (
                f.asset_id,
                DupMember {
                    id: f.asset_id,
                    status: AssetStatus::from_code(&f.status).unwrap_or(AssetStatus::Discovered),
                    size_bytes: f.size_bytes,
                    package: f.package,
                },
            )
        })
        .collect())
}

/// Exact-duplicate groups: live assets sharing a content hash (DATA-MODEL §5), kept or not.
pub fn exact_groups(cat: &CatalogReader) -> Result<Vec<DupGroup>, CoreError> {
    let mut by_hash: HashMap<String, Vec<i64>> = HashMap::new();
    for (hash, id) in cat.library_duplicate_members()? {
        by_hash.entry(hash).or_default().push(id);
    }
    by_hash.retain(|_, ids| ids.len() > 1);
    let all: Vec<i64> = by_hash.values().flatten().copied().collect();
    let mut members = dup_members(cat, &all)?;
    let mut groups: Vec<DupGroup> = by_hash
        .into_iter()
        .filter_map(|(hash, ids)| {
            let m = ids.iter().filter_map(|id| members.remove(id)).collect();
            dup_group(hash, m)
        })
        .collect();
    sort_groups(&mut groups);
    Ok(groups)
}

/// Near-duplicate groups (DATA-MODEL §5): the same picture in other bytes. The first
/// [`NEAR_CAP`] hashed live rows in name order are compared.
pub fn near_groups(cat: &CatalogReader) -> Result<Vec<DupGroup>, CoreError> {
    let mut rows: Vec<((String, i64), [u8; 8])> = cat
        .library_perceptual_rows()?
        .into_iter()
        .map(|(id, rel, h)| ((name_key(&rel), id), h))
        .collect();
    rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    rows.truncate(NEAR_CAP);
    let hashes: Vec<[u8; 8]> = rows.iter().map(|(_, h)| *h).collect();
    let comps: Vec<Vec<usize>> = near_components(&hashes)
        .into_iter()
        .filter(|g| g.len() > 1)
        .collect();
    let all: Vec<i64> = comps.iter().flatten().map(|&i| rows[i].0 .1).collect();
    let mut members = dup_members(cat, &all)?;
    let mut groups: Vec<DupGroup> = comps
        .into_iter()
        .filter_map(|g| {
            let hash = hex8(&rows[g[0]].1);
            let m = g
                .iter()
                .filter_map(|&i| members.remove(&rows[i].0 .1))
                .collect();
            let perceptual = g.iter().map(|&i| (rows[i].0 .1, rows[i].1)).collect();
            dup_group(hash, m).map(|d| DupGroup { perceptual, ..d })
        })
        .collect();
    sort_groups(&mut groups);
    Ok(groups)
}

// ── Packages (P8 step 6) ──────────────────────────────────────────────────────────────────────

/// Every pack, as `list_packages` orders them, with the counts of its own live rows — the
/// Packages screen (UI-SPEC §4). Keyed by pack id: two packs of one name each count their own
/// rows. Packs with no rows are kept, at 0.
pub fn packages(cat: &CatalogReader) -> Result<Vec<PackageRow>, CoreError> {
    let listings = cat.list_packages()?;
    // id -> (count, unidentified, bytes, triangles), and id -> type -> (count, bytes, tris).
    let mut counts: HashMap<i64, (usize, usize, i64, i64)> = HashMap::new();
    let mut by_type: HashMap<i64, HashMap<String, (usize, i64, i64)>> = HashMap::new();
    for t in cat.library_pack_tallies()? {
        let e = counts.entry(t.package_id).or_insert((0, 0, 0, 0));
        e.0 += t.count;
        let status = AssetStatus::from_code(&t.status).unwrap_or(AssetStatus::Discovered);
        if !matches!(status, AssetStatus::Identified | AssetStatus::Confirmed) {
            e.1 += t.count;
        }
        e.2 += t.bytes;
        e.3 += t.triangles;
        let ty = by_type
            .entry(t.package_id)
            .or_default()
            .entry(t.media_type)
            .or_insert((0, 0, 0));
        ty.0 += t.count;
        ty.1 += t.bytes;
        ty.2 += t.triangles;
    }
    Ok(listings
        .into_iter()
        .map(|p| {
            let (count, unidentified, bytes, triangles) =
                counts.get(&p.id).copied().unwrap_or((0, 0, 0, 0));
            let types = type_stats(by_type.remove(&p.id).unwrap_or_default());
            PackageRow {
                id: p.id,
                // The column is nullable; an unlabelled pack still has to land somewhere.
                publisher: p.publisher.unwrap_or_else(|| "Unknown publisher".into()),
                category: p.category,
                count,
                unidentified,
                bytes,
                triangles,
                by_type: types,
                pinned: p.pinned,
                keep_cached: p.keep_cached,
                archive_present: Path::new(&p.package_path).is_file(),
                package_path: p.package_path,
                extracted: p.unpacked_at.is_some(),
                version: p.version,
                license: p.license,
                license_url: p.license_url,
                name: p.name,
            }
        })
        .collect())
}

/// A pack's per-type rows, most assets first, then by type code.
pub fn type_stats(by_type: HashMap<String, (usize, i64, i64)>) -> Vec<TypeStat> {
    let mut types: Vec<TypeStat> = by_type
        .into_iter()
        .map(|(media_type, (count, bytes, triangles))| TypeStat {
            media_type,
            count,
            bytes,
            triangles,
            duration_ms: 0,
        })
        .collect();
    types.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.media_type.cmp(&b.media_type))
    });
    types
}

/// The pack browser's left tree (PACK-DIRECTORY-NAV §5) from the browse paths of a pack's live
/// rows (`<pack>/<rel_path>`): every folder with its `direct (recursive)` counts. The pack root
/// is not a node, nor is a file's own name.
pub fn pack_tree<'a>(package: &str, browse: impl Iterator<Item = &'a Path>) -> Vec<PackDirNode> {
    use std::collections::BTreeMap;
    let mut direct: BTreeMap<String, usize> = BTreeMap::new();
    let mut recursive: BTreeMap<String, usize> = BTreeMap::new();
    for path in browse {
        let Ok(rel) = path.strip_prefix(package) else {
            continue;
        };
        let rel = rel.to_string_lossy();
        let Some(parent) = Path::new(&*rel).parent() else {
            continue;
        };
        if parent.as_os_str().is_empty() {
            continue; // a pack-root file (e.g. readme.txt) is shown by the contents list
        }
        // Every ancestor directory of this file — the dirs the tree can navigate to.
        let mut acc = String::new();
        for comp in parent.components() {
            let std::path::Component::Normal(c) = comp else {
                continue;
            };
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(&c.to_string_lossy());
            *recursive.entry(acc.clone()).or_insert(0) += 1;
        }
        *direct
            .entry(parent.to_string_lossy().into_owned())
            .or_insert(0) += 1;
    }
    let mut paths: Vec<String> = direct.keys().chain(recursive.keys()).cloned().collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .map(|path| {
            let depth = path.matches('/').count() + 1;
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            let has_children = recursive.keys().any(|p| p.starts_with(&format!("{path}/")));
            PackDirNode {
                direct: *direct.get(&path).unwrap_or(&0),
                recursive: *recursive.get(&path).unwrap_or(&0),
                path,
                name,
                depth,
                has_children,
            }
        })
        .collect()
}

/// [`pack_tree`] for pack `id` (named `name`, its browse paths' root), from the catalog.
pub fn pack_tree_of(
    cat: &CatalogReader,
    id: i64,
    name: &str,
) -> Result<Vec<PackDirNode>, CoreError> {
    let browse: Vec<PathBuf> = cat
        .library_pack_members(id)?
        .into_iter()
        .map(|(_, rel, _)| PathBuf::from(name).join(rel))
        .collect();
    Ok(pack_tree(name, browse.iter().map(PathBuf::as_path)))
}

/// Pack `package`'s TAGS IN THIS PACK (the `tags` most used, then by name), HEAVIEST IN PACK (the
/// `heaviest` largest live assets, largest first, ties to the lower id) and its imports
/// (UI-SPEC §15).
pub fn pack_details(
    cat: &CatalogReader,
    package: i64,
    tags: usize,
    heaviest: usize,
) -> Result<PackDetails, CoreError> {
    let mut top = cat.library_pack_tag_counts(package)?;
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top.truncate(tags);
    let mut members = cat.library_pack_members(package)?;
    members.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let (imported_to_active, imported_anywhere) = cat.library_pack_imports(package)?;
    Ok(PackDetails {
        tags: top,
        heaviest: members.iter().take(heaviest).map(|m| m.0).collect(),
        imported_to_active,
        imported_anywhere,
    })
}

// ── Stats (P8 step 6) ─────────────────────────────────────────────────────────────────────────

/// The Stats overview's figures (UI-SPEC §8.1) — `by_pack` is the catalog's `pack_weights`.
#[derive(Debug)]
pub struct Overview {
    pub total_assets: usize,
    pub sources: usize,
    /// Distinct pack names the live rows came out of.
    pub packs: usize,
    pub bytes_total: i64,
    pub triangles_total: i64,
    pub models: usize,
    pub unidentified: usize,
    /// In the media types' own order; codes this build does not know last, as one row.
    pub by_type: Vec<TypeStat>,
    /// The five largest live assets, largest first, ties to the lower id.
    pub heaviest: Vec<i64>,
    pub duplicate_groups: usize,
    /// `(asset id, triangles)` of the live model with the most triangles, ties to the lower id.
    pub most_triangles: Option<(i64, i64)>,
}

/// [`Overview`], from grouped counts.
pub fn overview(cat: &CatalogReader) -> Result<Overview, CoreError> {
    use std::collections::BTreeMap;
    let tallies = cat.library_type_tallies()?;
    let mut o = Overview {
        total_assets: 0,
        sources: cat.source_infos()?.len(),
        packs: tallies.packs,
        most_triangles: tallies.most_triangles,
        bytes_total: 0,
        triangles_total: 0,
        models: 0,
        unidentified: 0,
        by_type: Vec::new(),
        heaviest: cat.library_heaviest(5)?,
        duplicate_groups: open_exact_groups(cat)?,
    };
    let mut by_type: BTreeMap<u8, TypeStat> = BTreeMap::new();
    let mut unknown_codes: Vec<String> = Vec::new();
    for t in tallies.tallies {
        let media = MediaType::from_code(&t.media_type);
        let status = AssetStatus::from_code(&t.status).unwrap_or(AssetStatus::Discovered);
        o.total_assets += t.count;
        o.bytes_total += t.bytes;
        o.triangles_total += t.triangles;
        if media == Some(MediaType::Model3d) {
            o.models += t.count;
        }
        if !matches!(status, AssetStatus::Identified | AssetStatus::Confirmed) {
            o.unidentified += t.count;
        }
        if media.is_none() && !unknown_codes.contains(&t.media_type) {
            unknown_codes.push(t.media_type.clone());
        }
        let e = by_type
            .entry(crate::grid::media_key(media))
            .or_insert_with(|| TypeStat {
                media_type: t.media_type.clone(),
                count: 0,
                bytes: 0,
                triangles: 0,
                duration_ms: 0,
            });
        e.count += t.count;
        e.bytes += t.bytes;
        e.triangles += t.triangles;
        e.duration_ms += t.duration_ms;
    }
    // Codes this build does not know share one row, named after the first such row in name
    // order — as a pass over the library in name order meets them.
    if unknown_codes.len() > 1 {
        let mut first: Option<((String, i64), String)> = None;
        for code in unknown_codes {
            let keys = cat.listing_keys(&ListingFilter {
                media_types: vec![code.clone()],
                ..Default::default()
            })?;
            let least = keys
                .iter()
                .map(|k| (name_key(&k.rel_path), k.asset_id))
                .min();
            if let Some(k) = least {
                if first.as_ref().is_none_or(|(f, _)| &k < f) {
                    first = Some((k, code));
                }
            }
        }
        let row = by_type.get_mut(&crate::grid::media_key(None));
        if let (Some((_, code)), Some(row)) = (first, row) {
            row.media_type = code;
        }
    }
    o.by_type = by_type.into_values().collect();
    Ok(o)
}

// ── Sources (P8 step 5) ───────────────────────────────────────────────────────────────────────

/// What a rescan of the library `source_id` need not hash again: its live loose files'
/// `(size, mtime)` by `/`-separated rel_path (`crawler::needs_rehash`, DATA-MODEL §6).
pub fn known_sizes(
    cat: &CatalogReader,
    source_id: i64,
) -> Result<HashMap<String, (u64, i64)>, CoreError> {
    Ok(cat
        .library_loose_sizes(source_id)?
        .into_iter()
        .map(|(rel, size, mtime)| (rel.replace('\\', "/"), (size as u64, mtime)))
        .collect())
}

/// The folds that were the snapshot's unit-tested rules, kept as rules of their own.
#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: i64, status: AssetStatus, size: i64, pack: Option<&str>) -> DupMember {
        DupMember {
            id,
            status,
            size_bytes: size,
            package: pack.map(str::to_owned),
        }
    }

    #[test]
    fn the_keeper_is_the_most_appraised_copy_then_the_earliest() {
        let g = dup_group(
            "h".into(),
            vec![
                member(9, AssetStatus::Identified, 10, None),
                member(3, AssetStatus::Confirmed, 10, None),
                member(1, AssetStatus::Discovered, 10, None),
                member(5, AssetStatus::Confirmed, 10, None),
            ],
        )
        .expect("four members are a group");
        assert_eq!(g.keeper, 3);
        assert_eq!(g.ids, [3, 5, 9, 1], "keeper first, then by status and id");
        assert!(!g.cross_pack);
    }

    #[test]
    fn a_group_spanning_packs_says_so() {
        let g = dup_group(
            "h".into(),
            vec![
                member(1, AssetStatus::Indexed, 10, Some("A")),
                member(2, AssetStatus::Indexed, 10, Some("B")),
            ],
        )
        .expect("a group");
        assert!(g.cross_pack);
        let loose_and_packed = dup_group(
            "h".into(),
            vec![
                member(1, AssetStatus::Indexed, 10, None),
                member(2, AssetStatus::Indexed, 10, Some("A")),
            ],
        )
        .expect("a group");
        assert!(loose_and_packed.cross_pack);
    }

    /// The members are read after the hashes; a row gone in between must not panic the fold
    /// (review-fixes-1 #1) nor leave a "group" of one.
    #[test]
    fn a_group_with_fewer_than_two_members_left_is_no_group() {
        assert_eq!(dup_group("h".into(), vec![]), None);
        assert_eq!(
            dup_group("h".into(), vec![member(1, AssetStatus::Indexed, 10, None)]),
            None
        );
    }

    #[test]
    fn groups_lead_with_the_most_reclaimable_bytes_then_the_key() {
        let g = |hash: &str, size: i64, n: i64| DupGroup {
            hash: hash.into(),
            size_bytes: size,
            keeper: 1,
            cross_pack: false,
            ids: (1..=n).collect(),
            perceptual: Vec::new(),
        };
        let mut groups = vec![g("a", 100, 2), g("b", 40, 6), g("c", 200, 2), g("d", 40, 6)];
        sort_groups(&mut groups);
        let order: Vec<&str> = groups.iter().map(|g| g.hash.as_str()).collect();
        assert_eq!(
            order,
            ["b", "c", "d", "a"],
            "200 each (ties by key), then 100"
        );
    }

    /// A near group's percentage is the least alike listed member against the keeper, by the
    /// differing bits of their perceptual hashes, rounded down: 2 bits of 64 is 96 (96.875), not
    /// 97; a member no longer listed (kept apart) no longer counts; an exact group has none.
    #[test]
    fn a_near_groups_similarity_is_its_least_alike_member_against_the_keeper_rounded_down() {
        let keeper = [0u8; 8];
        let two_bits = [0b11, 0, 0, 0, 0, 0, 0, 0];
        let one_bit = [0, 0, 0, 0, 0, 0, 0, 0b1000_0000];
        let eight_bits = [0xFF, 0, 0, 0, 0, 0, 0, 0];
        let g = DupGroup {
            hash: "near".into(),
            size_bytes: 10,
            keeper: 1,
            cross_pack: true,
            ids: vec![1, 2, 3],
            perceptual: vec![(3, one_bit), (1, keeper), (2, two_bits)],
        };
        assert_eq!(hamming(&keeper, &two_bits), 2);
        assert_eq!(near_similarity(&g), Some(96), "the least alike: 2 bits");
        let chained = DupGroup {
            ids: vec![1, 2, 3, 4],
            perceptual: [g.perceptual.clone(), vec![(4, eight_bits)]].concat(),
            ..g.clone()
        };
        assert_eq!(
            near_similarity(&chained),
            Some(87),
            "a member joined through another is as far from the keeper as it is (8 bits: 87.5)"
        );
        let pair = DupGroup {
            ids: vec![1, 3],
            ..g.clone()
        };
        assert_eq!(near_similarity(&pair), Some(98), "1 bit: 98.4");
        let same = DupGroup {
            ids: vec![1, 2],
            perceptual: vec![(1, keeper), (2, keeper)],
            ..g.clone()
        };
        assert_eq!(
            near_similarity(&same),
            Some(100),
            "the same hash, other bytes"
        );
        let exact = DupGroup {
            perceptual: Vec::new(),
            ..g
        };
        assert_eq!(near_similarity(&exact), None);
    }

    #[test]
    fn near_hashes_join_through_a_third_and_far_ones_do_not() {
        let h = |bits: u64| bits.to_be_bytes();
        // b is 4 bits from a, c is 4 bits from b (8 from a): one group through b. d is far.
        let a = 0u64;
        let b = 0b1111;
        let c = 0b1111_0000_1111;
        let d = u64::MAX;
        let comps = near_components(&[h(a), h(d), h(b), h(c)]);
        assert_eq!(comps, vec![vec![0, 2, 3], vec![1]]);
        assert_eq!(hex8(&h(0xab)), "00000000000000ab");
    }

    #[test]
    fn the_pack_tree_counts_each_folder_directly_and_recursively() {
        let paths: Vec<PathBuf> = [
            "Assets/Props/rock.fbx",
            "Assets/Props/tree.fbx",
            "Assets/Env/sky.png",
            "readme.txt",
        ]
        .iter()
        .map(|rel| PathBuf::from("PolygonCity").join(rel))
        .collect();
        let tree = pack_tree("PolygonCity", paths.iter().map(PathBuf::as_path));
        let nodes: Vec<(&str, &str, usize, usize, usize, bool)> = tree
            .iter()
            .map(|n| {
                (
                    n.path.as_str(),
                    n.name.as_str(),
                    n.depth,
                    n.direct,
                    n.recursive,
                    n.has_children,
                )
            })
            .collect();
        assert_eq!(
            nodes,
            [
                ("Assets", "Assets", 1, 0, 3, true),
                ("Assets/Env", "Env", 2, 1, 1, false),
                ("Assets/Props", "Props", 2, 2, 2, false),
            ],
            "folders, their direct (recursive) counts, and whether a chevron shows"
        );
        assert!(
            pack_tree("PolygonFarm", paths.iter().map(PathBuf::as_path)).is_empty(),
            "another pack's paths are not this pack's tree"
        );
    }

    #[test]
    fn a_page_is_the_one_a_full_sort_would_cut_and_walks_without_repeats() {
        let rows: Vec<(SortPosition, i64)> = (0..50)
            .map(|i| ((i % 7, format!("n{}", i % 5), i), i))
            .collect();
        let mut sorted = rows.clone();
        sorted.sort();
        let mut seen = Vec::new();
        let mut after: Option<SortPosition> = None;
        loop {
            let page = keyset_page(rows.clone(), after.as_ref(), 8);
            assert_eq!(page.total, 50);
            seen.extend(page.ids.iter().copied());
            match page.next {
                Some(at) => after = Some(at),
                None => break,
            }
        }
        let want: Vec<i64> = sorted.into_iter().map(|(_, id)| id).collect();
        assert_eq!(seen, want, "every row once, in the sort's order");
    }
}
