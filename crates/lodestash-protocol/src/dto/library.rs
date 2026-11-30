//! The Library screen's operations (v2 plan P3 Task 3.6): the `Ui`-audience query, counts, writes
//! as the person, history, settings, traits, the desktop's own actions — and the typed
//! `AssetSummary` / `AssetDetail` they answer with (ENGINE-API §3, the UI's view model in
//! `web/src/features/asset/model.ts`).
//!
//! **Every write answers [`WriteAnswer`]** — `{op_id, changed, gen}`: the undo-log row it recorded
//! (`null` when the write is not undoable), how many rows it changed, and the catalog generation
//! it committed at. `undo` / `redo` take that `op_id`. The one exception is `update_settings`,
//! which answers the stored [`super::Settings`]: a write is normalised (size tiers), so what is
//! stored is what the UI must show.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------------------------
// Shapes

/// An asset's pack, as a card names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackageRef {
    pub id: i64,
    pub name: String,
    pub publisher: Option<String>,
}

/// One tag on an asset, with who wrote it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetTag {
    pub namespace: String,
    pub value: String,
    /// 0–1; `null` for a tag a person or an importer wrote.
    pub confidence: Option<f64>,
    /// `manual` | `imported` | `ai:<producer>` (DATA-MODEL §2 `asset_tag.source`).
    pub source: String,
    pub model_id: Option<String>,
    /// When this source wrote the tag, Unix seconds. An asset's tags arrive ordered by source,
    /// then name; order by this for the order they were written, or by `confidence`. The engine
    /// always sends it; it is optional in the schema so shapes built before it existed still fit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_at: Option<i64>,
}

/// Modality-specific metrics. A field that is absent is "not known yet".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetStats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tris: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_s: Option<f64>,
    // The four below are never `null` on the wire — absent or a value — and their schema says
    // so (`schemars(with)`): the web's own model already declares them that way.
    /// Distinct materials a 3D model's meshes use (`0`: none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "i64")]
    pub materials: Option<i64>,
    /// A sound's sample rate, in hertz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "i64")]
    pub sample_rate_hz: Option<i64>,
    /// A sound's channels: 1 mono, 2 stereo…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "i64")]
    pub channels: Option<i64>,
    /// How a picture stores a pixel: `rgba8`, `rgb8`, `l8`, `la8`, `rgba16`, `rgb32f`… — or, for
    /// a DDS, the container's own format name (`bc7_unorm_srgb`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub pixel_format: Option<String>,
    // M39's two, absent or a value like the four above.
    /// Distinct bones that skin a 3D model's meshes (`0`: not skinned).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "i64")]
    pub bones: Option<i64>,
    /// How Unity samples a picture: `srgb` | `linear` — from the Unity `.meta` beside its file,
    /// never from the pixels; absent where there is no `.meta` or it does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub color_space: Option<String>,
}

/// Where an asset was imported (DATA-MODEL §9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportRecord {
    pub project_id: i64,
    /// The in-project path, e.g. `Assets/Wildlife/Beaver.fbx`.
    pub dest_path: String,
    /// The asset's file has changed on disk since that import: the project holds an older copy.
    pub changed_since: bool,
}

/// One asset, as the grid and the list draw it (ENGINE-API §3, with the UI's additions).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetSummary {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    /// model_3d | texture | audio | image | sprite | material | font.
    pub media_type: String,
    /// The primary file's extension, lowercased.
    pub format: String,
    /// discovered | indexed | identified | confirmed.
    pub status: String,
    pub package: Option<PackageRef>,
    pub tags: Vec<AssetTag>,
    /// The grid thumbnail's URL; `null` when there is nothing to draw (a sound draws its waveform,
    /// a model with no traced preview yet).
    pub preview_url: Option<String>,
    pub file_url: String,
    pub source_id: i64,
    pub package_id: Option<i64>,
    pub size_bytes: i64,
    pub stats: AssetStats,
    pub favorite: bool,
    /// In the active staging tray (ENGINE-API §6).
    pub staged: bool,
    pub imported_in: Vec<ImportRecord>,
    /// Removed (in the Trash).
    pub trashed: bool,
    /// The asset belongs to a package and has no file of its own: its bytes are inside a
    /// `.unitypackage`, or in the pack's extracted copy in the workspace.
    pub in_pack: bool,
    /// Why Delete (`delete_asset_files`) would refuse this asset — it lives inside a package and
    /// has no file of its own. Absent when Delete is offered; the delete itself still checks the
    /// file where it is at that moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_blocked: Option<String>,
    /// The appraisal stages that failed on this asset and will not try again by themselves
    /// (`stage_failures` says why; `retry_failed_stages` retries) — what a card marks. Absent
    /// when none has. A model with nothing to draw is not a failure and is not listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_stages: Vec<String>,
    /// Its file cannot be reached now (UI-SPEC §11.1): a card draws `file unavailable` and Quick
    /// Look says why, with what can be done. Absent when nothing is known to be in the way — it is
    /// the catalog's knowledge (a scan's missing mark, the library's checked state) and, for an
    /// asset inside a pack, one look per answer at whether the pack's archive is on disk; never a
    /// look at the disk per asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreachable: Option<Unreachable>,
}

/// Why an asset's file cannot be reached, and where the catalog has it (UI-SPEC §11.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Unreachable {
    /// missing (a scan could not find the file — `relink_asset` points it at where it is now) |
    /// library_unavailable (its library's folder cannot be reached — `relink_source` moves the
    /// whole library) | archive_missing (it is still inside its pack, never extracted, and the
    /// pack's `.unitypackage` is not on disk — `retarget_package` points the pack at where it is
    /// now; `AssetSummary.package` names the pack).
    pub why: String,
    /// Where the catalog has the file, absolute: the library's folder joined with its path, or
    /// the archive of an asset still inside a pack.
    pub path: String,
    /// Its library's name.
    pub library: String,
    /// Unix seconds its library's folder last resolved — for `library_unavailable`; `null` for
    /// a missing file (a scan does not record when it last saw one) or a folder never seen.
    pub since: Option<i64>,
}

/// The licence that applies: the asset's own, else its pack's (DATA-MODEL §9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct License {
    pub name: String,
    pub url: Option<String>,
}

/// The library (source) an asset came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryRef {
    pub id: i64,
    pub name: String,
}

/// One dependency edge of an asset (DATA-MODEL §10), as the inspector lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetLink {
    /// The edge's id — what `ignore_link` / `restore_link` take.
    pub id: i64,
    /// uses_texture | uses_material | uses_mesh | …
    pub kind: String,
    /// Where the edge was read from: unity_meta | unity_prefab | fbx_binding | …
    pub source: String,
    /// resolved | library | missing | ignored.
    pub state: String,
    /// The other end lives in the same pack (travels with it).
    pub same_pack: bool,
    /// The other end, when it resolves to an asset.
    pub asset_id: Option<i64>,
    /// The other end's name, or what the edge declared when it resolves to nothing.
    pub name: String,
    pub declared_path: Option<String>,
    /// `true`: this asset uses the other one; `false`: the other one uses this asset.
    pub outbound: bool,
}

/// What an export with dependencies would copy besides the asset itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Dependencies {
    pub count: usize,
    pub asset_ids: Vec<i64>,
}

/// Everything the inspector shows for one asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetDetail {
    #[serde(flatten)]
    pub summary: AssetSummary,
    pub description: Option<String>,
    pub license: Option<License>,
    pub dependencies: Dependencies,
    pub library: LibraryRef,
    pub links: Vec<AssetLink>,
    /// The named collections it is in.
    pub collection_ids: Vec<i64>,
    /// Where its file is on this machine (Copy path); `null` for an asset inside a pack.
    pub abs_path: Option<String>,
    /// The appraisal stages that failed for it and are waiting on a change or a retry
    /// (`retry_failed_stages`). Absent when none has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage_failures: Vec<super::StageFailureInfo>,
}

/// `asset_material_maps` — every texture binding one material declares, for Quick Look's shader
/// ball: which map the ball wears, and the others by name — a binding the catalog cannot resolve
/// is listed too, so a missing map is named rather than dropped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MaterialMaps {
    pub asset_id: i64,
    /// In the order the material declares them.
    pub maps: Vec<MaterialMap>,
}

/// One texture binding of a material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MaterialMap {
    /// The material property it fills (`_BaseMap`, `_BumpMap`, `_MetallicGlossMap`…); `null`
    /// for a binding recorded without one.
    pub property: Option<String>,
    /// The texture's name when it resolves, else what the material declared (a GUID).
    pub texture: String,
    /// The texture's asset when it resolves to one.
    pub texture_id: Option<i64>,
    /// The link's state: resolved | library | missing | ignored (as `AssetLink.state`).
    pub state: String,
    /// The one map the shader ball wears — the albedo the grid's ball is painted with
    /// (`asset_slot_texture` slot 0). The viewer draws no other map.
    pub albedo: bool,
}

// ---------------------------------------------------------------------------------------------
// Reads

/// `query_assets` — the Library grid's query.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QueryAssetsArgs {
    /// Words to match (name, tags, description).
    pub text: Option<String>,
    /// `tags` (default: full-text) | `ai` (ranked by meaning, each result's match in
    /// `AssetPage.matches`; full-text, with no matches, when no model is loaded).
    pub mode: Option<String>,
    /// Only these media types.
    pub media_types: Option<Vec<String>>,
    /// Only these statuses: unidentified | identified | confirmed (or the lifecycle codes).
    pub statuses: Option<Vec<String>>,
    /// Only these libraries (`library_counts` ids).
    pub library_ids: Option<Vec<i64>>,
    pub package_id: Option<i64>,
    pub collection_id: Option<i64>,
    /// Assets carrying any one of these tag values (UI-SPEC §2.3: chips within a group widen).
    pub tags: Option<Vec<String>>,
    /// le1k | k1to3 | k3to6 | ge6k.
    pub tri_buckets: Option<Vec<String>>,
    /// s | m | l | xl (the person's size tiers).
    pub sizes: Option<Vec<String>>,
    /// Favourites only.
    pub favorites: Option<bool>,
    /// The Trash (removed assets) instead of the library.
    pub trash: Option<bool>,
    /// Only assets an appraisal stage failed on (`AssetSummary.failed_stages` not empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<bool>,
    /// default | name | size_desc | size_asc | tris. Each a total order (ties by id).
    pub sort: Option<String>,
    /// Page size (default 100, maximum 500).
    pub limit: Option<usize>,
    /// `next_cursor` from the previous page of the same query.
    pub cursor: Option<String>,
    /// The Folders view: only assets in this folder of the one library `library_ids` names — a
    /// `library_folders` path, `""` for the library's top. Refused without exactly one library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// With `folder`: every asset at any depth under it, not only those directly in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtree: Option<bool>,
}

/// `library_folders` — one level of the Folders view's tree, counted under the Library's facets
/// (the same names and values as `query_assets`; no sort and no cursor).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryFoldersArgs {
    /// The library to look inside; absent: the libraries themselves.
    pub library_id: Option<i64>,
    /// A folder of that library, `/`-separated, as a `FolderNode.path`; absent or `""`: its top.
    pub path: Option<String>,
    /// Folders per answer (default 200, maximum 1000).
    pub limit: Option<usize>,
    /// Skip this many of the level's folders (`next_offset` of the previous answer).
    pub offset: Option<usize>,
    pub text: Option<String>,
    pub mode: Option<String>,
    pub media_types: Option<Vec<String>>,
    pub statuses: Option<Vec<String>>,
    pub package_id: Option<i64>,
    pub collection_id: Option<i64>,
    pub tags: Option<Vec<String>>,
    pub tri_buckets: Option<Vec<String>>,
    pub sizes: Option<Vec<String>>,
    pub favorites: Option<bool>,
    pub failed: Option<bool>,
}

/// One folder of the Folders view's tree — or, at the top, one library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FolderNode {
    pub library_id: i64,
    /// Its path in the library (`""`: the library itself) — what `library_folders` and
    /// `query_assets`' `folder` take.
    pub path: String,
    /// Its last segment; the library's name for a library.
    pub name: String,
    /// Matching assets directly in it.
    pub direct: usize,
    /// Matching assets at or under it.
    pub recursive: usize,
    /// A folder under it holds a matching asset (the tree draws a chevron).
    pub has_children: bool,
    /// How many folders directly under it hold a matching asset — the tile's `N folders`.
    /// (Optional in the schema so a shape built before it existed still fits; always sent.)
    #[serde(default)]
    pub folders: usize,
}

/// One level of `library_folders`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryFolders {
    /// The library looked inside; `null` at the top.
    pub library_id: Option<i64>,
    /// The folder looked inside, as it was understood.
    pub path: String,
    /// Matching assets directly in it — none at the top, where every asset is in a library.
    pub direct: usize,
    /// Matching assets at or under it.
    pub recursive: usize,
    /// This answer's folders, in name order — at the top, every library holding a match, in id
    /// order.
    pub folders: Vec<FolderNode>,
    /// The level's folders in all.
    pub total: usize,
    /// The `offset` of the rest of the level; `null` when this answer ends it.
    pub next_offset: Option<usize>,
}

/// One page of `query_assets`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetPage {
    pub assets: Vec<AssetSummary>,
    /// Every match, not only this page — exactly, unless `total_is_lower_bound`.
    pub total: usize,
    /// Present (and `true`) when there are more matches than the engine counts for a page:
    /// `total` is then a lower bound ("10,000+"). Absent means `total` is exact.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub total_is_lower_bound: bool,
    /// Pass back for the next page; `null` on the last.
    pub next_cursor: Option<String>,
    /// Present only when the page is an AI ranking (`mode` `ai` with a model that encoded the
    /// text): each of `assets`' match, in its order — its fused score as a share of the best
    /// fused score of the whole result (every page, under its filters), so the best result is
    /// `1` and the rest are less, never below `0` (IDENTIFICATION-AND-SEARCH §5B, ADR-0037).
    /// Relative to this result, not a probability. `null` for an asset the AI ranking did not place (its name matched the text).
    /// Absent: not an AI ranking — a Tags search, or AI mode with no model, which ranks by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matches: Option<Vec<Option<f32>>>,
}

/// `similar_assets` — Find similar: the assets nearest one asset in its own embedding space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SimilarAssetsArgs {
    /// The asset to find neighbours for.
    pub id: i64,
    /// Maximum neighbours (default 50; held to 1–200).
    pub limit: Option<usize>,
}

/// `similar_assets`' answer: the nearest first, the asset itself never among them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SimilarAssets {
    pub assets: Vec<AssetSummary>,
    /// Whether the asset has an embedding to compare with. `false`: it has none yet (no model
    /// encoded it), so `assets` is empty for that reason — not because nothing is close.
    pub embedded: bool,
    /// How close each of `assets` is, in its order: the cosine similarity of the two embeddings
    /// (1 is the same vector) — what the inspector's SIMILAR IN YOUR HOARD draws as a match %.
    /// (Optional in the schema; always sent.)
    #[serde(default)]
    pub scores: Vec<f32>,
}

/// A count under a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct KeyCount {
    pub key: String,
    pub count: usize,
}

/// One library in the sidebar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryCount {
    pub id: i64,
    pub name: String,
    /// How it was added: folder | the cache kinds.
    pub kind: String,
    /// available | paused | unavailable.
    pub state: String,
    pub count: usize,
}

/// `library_counts` — the facets and the nav badges, all over the live library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryCounts {
    pub total: usize,
    pub unidentified: usize,
    pub identified: usize,
    pub confirmed: usize,
    pub favorites: usize,
    /// Removed assets (the Trash screen).
    pub trashed: usize,
    pub staged: usize,
    pub in_pack: usize,
    /// Exact-duplicate groups (sets, not assets).
    pub duplicate_groups: usize,
    /// The top bar's tabs: all | models | materials | sounds | images.
    pub tabs: Vec<KeyCount>,
    pub media_types: Vec<KeyCount>,
    pub libraries: Vec<LibraryCount>,
    /// The tag facet: tag values with how many live assets carry each, most used first, the 500
    /// most used at most. A value used in several namespaces is one entry.
    pub tags: Vec<KeyCount>,
}

/// One undo-log row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryEntry {
    pub op_id: i64,
    /// set_trashed | tag_batch | create_collection | …
    pub kind: String,
    /// Unix seconds.
    pub created_at: i64,
}

/// `recent_ops` input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryArgs {
    /// Rows per stack (default 20, maximum 200).
    pub limit: Option<usize>,
}

/// `recent_ops` — what undo and redo would reach, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct History {
    pub undo: Vec<HistoryEntry>,
    pub redo: Vec<HistoryEntry>,
}

/// A trait from the person's vocabulary (UI-SPEC §9.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TraitDef {
    pub id: i64,
    pub name: String,
    pub namespace: String,
    /// any | model | sound | image.
    pub scope: String,
    /// The note the identifier is taught with; `""` when none.
    pub usage: String,
    /// A palette token name or `#RRGGBB`; `null` for the default.
    pub color: Option<String>,
    pub icon: Option<String>,
    /// Live assets carrying it.
    pub count: i64,
    /// Of those, how many a person tagged and how many a model did. (Optional in the schema, as
    /// the fields below are, so a shape built before they existed still fits; always sent.)
    #[serde(default)]
    pub manual_count: i64,
    #[serde(default)]
    pub ai_count: i64,
    /// Taught to the identifier, rather than merely observed.
    #[serde(default)]
    pub teach: bool,
}

/// `list_traits`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Traits {
    pub traits: Vec<TraitDef>,
    /// The rest of the vocabulary: tags in use that are not traits — what **promote** offers
    /// (`upsert_trait` with the tag's namespace and name). Most used first.
    #[serde(default)]
    pub tags: Vec<TraitDef>,
}

/// The import closure of the staging tray: what importing it would copy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Closure {
    /// Assets the import would copy — the staged ones and their dependencies.
    pub files: usize,
    /// Dependency links that resolve to nothing.
    pub missing: usize,
}

/// A registered project, as the switcher and the tray show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectRef {
    pub id: i64,
    pub name: String,
    /// The engine the project is for. `unity` — the only one a project can be registered for.
    pub engine: String,
    /// The editor version the plugin reported (e.g. "6000.0.23f1"); `null` when it did not.
    pub engine_version: Option<String>,
    /// Where under `Assets/` imports land; `null` is the import default.
    pub dest_subfolder: Option<String>,
    /// The person's colour for it; `null` until set.
    pub color: Option<String>,
    pub is_active: bool,
}

/// `staging_tray` — the active project's shortlist, in the order it was staged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StagingTray {
    /// `null` for the project-less tray.
    pub project: Option<ProjectRef>,
    pub assets: Vec<AssetSummary>,
    pub closure: Closure,
}

/// `asset_waveform` input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WaveformArgs {
    pub id: i64,
    /// Peaks to return (default 200, 16–2000).
    pub bars: Option<usize>,
}

/// A sound's waveform: normalised peaks, loudest 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Waveform {
    pub peaks: Vec<f32>,
    pub duration_s: f64,
}

// ---------------------------------------------------------------------------------------------
// Writes

/// What every write answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WriteAnswer {
    /// The undo-log row this write recorded — what `undo` takes; `null` when it is not undoable.
    pub op_id: Option<i64>,
    /// Rows the write changed.
    pub changed: usize,
    /// The catalog generation the write committed at.
    pub gen: u64,
}

/// Some assets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetIdsArgs {
    pub asset_ids: Vec<i64>,
}

/// `set_favorite`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SetFavoriteArgs {
    pub asset_ids: Vec<i64>,
    pub on: bool,
}

/// `tag_assets` / `untag_assets` — one tag on many assets, as the person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TagAssetsArgs {
    pub asset_ids: Vec<i64>,
    /// Namespace (default "free").
    #[serde(default = "free")]
    pub namespace: String,
    pub value: String,
}

fn free() -> String {
    "free".into()
}

/// `collection_add` / `collection_remove`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CollectionAssetsArgs {
    pub collection_id: i64,
    pub asset_ids: Vec<i64>,
}

/// `ignore_link` / `restore_link`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LinkArgs {
    /// `AssetLink.id`.
    pub link_id: i64,
}

/// `undo` / `redo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OpArgs {
    /// A `WriteAnswer.op_id`, or a `recent_ops` entry's.
    pub op_id: i64,
}

/// `delete_asset_files` — the person's Delete (ADR-0027).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DeleteFilesArgs {
    pub asset_ids: Vec<i64>,
    /// The paths the confirmation showed, one per asset, in order. Any asset whose file is
    /// elsewhere now refuses the whole command, nothing deleted.
    pub confirmed_paths: Vec<String>,
}

/// What became of one file a Delete named.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FileOutcome {
    pub asset_id: i64,
    /// deleted | refused | failed.
    pub result: String,
    pub reason: Option<String>,
}

/// `delete_asset_files`' answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DeleteAnswer {
    /// Always `null`: a Delete is not undoable (the recycle bin is the way back).
    pub op_id: Option<i64>,
    pub changed: usize,
    pub gen: u64,
    pub outcomes: Vec<FileOutcome>,
}

/// `update_project` — the person's preferences for one project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateProjectArgs {
    pub project_id: i64,
    /// A CSS colour; `""` clears it; absent leaves it.
    pub color: Option<String>,
    /// A plain relative path under `Assets/`; `""` clears it; absent leaves it.
    pub dest_subfolder: Option<String>,
}

/// `pick_folder`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickFolderArgs {
    /// The dialog's title.
    pub title: Option<String>,
}

/// The folder the person chose; `null` when they cancelled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickedFolder {
    pub path: Option<String>,
}

/// An action that answers nothing but that it was done.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Done {}
