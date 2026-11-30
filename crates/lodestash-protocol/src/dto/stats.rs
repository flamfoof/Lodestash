//! Duplicates and Stats (UI-SPEC §5, §8; v2 P7 API plan, slice 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::AssetSummary;

/// `duplicate_groups`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DuplicatesArgs {
    /// `exact` (default: the same bytes) | `near` (the same picture in different bytes).
    pub kind: Option<String>,
    /// Groups the person kept (*Keep both*): `hide` (default) | `include` | `only`.
    pub dismissed: Option<String>,
}

/// `dismiss_duplicate_group` / `restore_duplicate_group` — one group, as `duplicate_groups`
/// showed it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DuplicateGroupArgs {
    /// exact | near.
    pub kind: String,
    /// The group's `key` as `duplicate_groups` answered it.
    pub key: String,
    /// The members the person was shown. When given, they must be exactly the group's members
    /// now, or the request is `409` — the group changed since it was shown.
    pub asset_ids: Option<Vec<i64>>,
    /// One member of the group, not its keeper: keep (or un-keep) **just it** beside the keeper —
    /// *Keep both* on the member shown of a group of three or more (UI-SPEC §5). Remembered as
    /// the pair; the group is listed without it, and once no member is left beside the keeper
    /// the group is kept. Without it the whole group is kept (or, restoring, un-kept with every
    /// member kept apart in it).
    pub member_id: Option<i64>,
}

/// One group of duplicates. A review queue — nothing here is ever resolved for the person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DuplicateGroup {
    /// The group's identity: the shared content hash, or a member's perceptual hash.
    pub key: String,
    /// exact | near.
    pub kind: String,
    /// One mono line saying why these are a group, e.g. `byte-identical · different packs` or
    /// `perceptual hash · 96% similar · same pack`.
    pub reason: String,
    /// A near group's similarity, in whole percent: the least alike member listed against the
    /// keeper, `100 × (64 − d) / 64` for `d` differing bits of their 64-bit perceptual hashes,
    /// rounded down (IDENTIFICATION-AND-SEARCH §8). `null` for an exact group. (Optional in the
    /// schema; always sent.)
    #[serde(default)]
    pub similarity: Option<u32>,
    /// The keeper's size.
    pub size_bytes: i64,
    /// The member to keep: the highest status, then the earliest indexed. It is `assets[0]`.
    pub keeper_id: i64,
    /// The members come from different packs.
    pub cross_pack: bool,
    /// The members, keeper first.
    pub assets: Vec<AssetSummary>,
    /// The person kept this group (*Keep both*) — listed only when asked for. (Optional in the
    /// schema; always sent.)
    #[serde(default)]
    pub dismissed: bool,
}

/// `duplicate_groups` — the groups whose removal would free the most first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DuplicateGroups {
    pub groups: Vec<DuplicateGroup>,
}

/// One media type's share of the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TypeStat {
    pub media_type: String,
    pub count: usize,
    pub bytes: i64,
    pub triangles: i64,
    pub duration_ms: i64,
}

/// One pack's share of the disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackStat {
    /// The pack's id, for its stats and for browsing it. Always present: packs are grouped by
    /// id, so two that share a name are two rows.
    pub package_id: Option<i64>,
    pub name: String,
    pub count: usize,
    pub bytes: i64,
}

/// `library_stats` — the Stats overview, over the live library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryStats {
    pub total_assets: usize,
    pub libraries: usize,
    /// Distinct packs the live assets came out of.
    pub packs: usize,
    pub bytes_total: i64,
    pub triangles_total: i64,
    /// Every sound's length, summed.
    pub duration_ms_total: i64,
    pub models: usize,
    pub identified: usize,
    pub unidentified: usize,
    /// In the order of the type tabs.
    pub by_type: Vec<TypeStat>,
    /// The twelve heaviest packs, heaviest first.
    pub by_pack: Vec<PackStat>,
    /// The five largest assets, largest first.
    pub heaviest: Vec<AssetSummary>,
    /// Exact-duplicate groups.
    pub duplicate_groups: usize,
    /// Each of `heaviest`'s descriptions (DATA-MODEL §2 `asset.description`), one per entry and
    /// in its order — the line under its name (UI-SPEC §8.1); `null` where it has none. At most
    /// its first 160 characters: the line shows fewer. Optional in the schema; always sent.
    #[serde(default)]
    pub heaviest_descriptions: Vec<Option<String>>,
    /// The live model with the most triangles and its share of `triangles_total` — the insight
    /// "<model> alone is N% of all triangles in the library" (UI-SPEC §8.1). `null` when no live
    /// model has a triangle count. Optional in the schema; always sent.
    #[serde(default)]
    pub most_triangles: Option<TriangleLeader>,
}

/// `LibraryStats.most_triangles`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TriangleLeader {
    /// The model: the most triangles, the lower id on a tie.
    pub asset: AssetSummary,
    /// Its triangle count.
    pub triangles: i64,
    /// `triangles` of `LibraryStats.triangles_total`, in whole percent, rounded half up (0–100).
    pub percent: i64,
}

/// A tag in the graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TagNode {
    pub id: i64,
    pub namespace: String,
    pub value: String,
    /// Live assets carrying it.
    pub count: i64,
}

/// Two tags that appear together: `weight` assets carry both. Each pair appears once (`a < b`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TagLink {
    pub a: i64,
    pub b: i64,
    pub weight: i64,
}

/// One asset using another (DATA-MODEL §10) — the graph's dashed arcs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DependencyEdge {
    pub from: i64,
    pub to: i64,
    /// uses_texture | uses_material | uses_mesh | …
    pub kind: String,
}

/// `tag_graph` (UI-SPEC §8.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TagGraph {
    pub tags: Vec<TagNode>,
    pub links: Vec<TagLink>,
    pub dependency_edges: Vec<DependencyEdge>,
    /// Live assets carrying at least one tag.
    pub asset_count: i64,
    /// Resolved dependency links between live assets.
    pub link_count: i64,
    /// Live assets with no tags yet — not in the graph (the amber footnote).
    pub unidentified: usize,
    /// The asset nodes: tagged live assets, each with its type and the tags it carries — at most
    /// 400 of them, those carrying the most tags first (then by id); `asset_count` says how many
    /// there are in all. Optional in the schema; always sent.
    #[serde(default)]
    pub assets: Vec<GraphAsset>,
}

/// One asset node of the tag graph (UI-SPEC §8.2): drawn in its type's colour, joined to its tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GraphAsset {
    pub id: i64,
    pub name: String,
    /// DATA-MODEL §2's `media_type`.
    pub media_type: String,
    /// `TagNode.id`s it carries — at most 24, the most used tags first.
    pub tags: Vec<i64>,
}
