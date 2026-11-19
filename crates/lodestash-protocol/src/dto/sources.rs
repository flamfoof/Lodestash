//! Library sources, the Unity Asset Store cache and packages (UI-SPEC §1, §4, §11.1, §15;
//! v2 P7 API plan, slice 5).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::stats::TypeStat;

// ---------------------------------------------------------------------------------------------
// Sources

/// One library source, as Settings and onboarding list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceRow {
    pub id: i64,
    pub name: String,
    /// How it was added: folder | the cache kinds.
    pub kind: String,
    /// The folder on this machine.
    pub root_path: String,
    /// available | paused | unavailable.
    pub state: String,
    pub watch_enabled: bool,
    /// Live assets.
    pub asset_count: usize,
    /// Unix seconds the folder last resolved ("unavailable since …"); `null` when never.
    pub last_seen_at: Option<i64>,
    /// Unix seconds of the last completed scan; `null` when never rescanned.
    pub last_scanned_at: Option<i64>,
}

/// `list_sources`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceList {
    pub sources: Vec<SourceRow>,
}

/// `add_source`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AddSourceArgs {
    /// An absolute folder path (what `pick_folder` answers).
    pub path: String,
}

/// One source by id — `rescan_source`, `list_source_excludes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceArgs {
    pub source_id: i64,
}

/// `set_source_watch`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceWatchArgs {
    pub source_id: i64,
    /// `false` pauses watching; the library stays cataloged.
    pub watch: bool,
}

/// One exclusion of a source: a folder (and everything under it) or one asset, by a path
/// relative to the source's root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceExcludeRow {
    /// folder | asset.
    pub kind: String,
    pub value: String,
}

/// `list_source_excludes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceExcludes {
    pub excludes: Vec<SourceExcludeRow>,
}

/// `add_source_exclude` / `remove_source_exclude`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceExcludeArgs {
    pub source_id: i64,
    /// folder | asset.
    pub kind: String,
    /// A path relative to the source's root, or (for an asset) a file name.
    pub value: String,
}

/// A Unity Asset Store cache folder on this machine that is not a library yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CacheCandidate {
    pub path: String,
    /// `.unitypackage` files in it.
    pub packs: usize,
}

/// `unity_cache_candidates`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CacheCandidates {
    pub candidates: Vec<CacheCandidate>,
}

// ---------------------------------------------------------------------------------------------
// Packages

/// One pack, as the Packages and Unity Assets screens list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackageRow {
    pub id: i64,
    pub name: String,
    pub publisher: String,
    pub category: Option<String>,
    /// Assets of this pack in the catalog — what **Browse →** lands on, not the manifest's claim.
    pub count: usize,
    pub unidentified: usize,
    pub bytes: i64,
    pub triangles: i64,
    pub by_type: Vec<TypeStat>,
    /// Added to the library as its own entry (the sidebar's LIBRARIES facet).
    pub pinned: bool,
    /// Its extracted bytes are kept in the workspace.
    pub keep_cached: bool,
    /// Where its `.unitypackage` is.
    pub package_path: String,
    /// That file still resolves; `false` means nothing more can be pulled from it.
    pub archive_present: bool,
    /// It has been unpacked to the workspace at some point.
    pub extracted: bool,
}

/// `package_overview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackageOverview {
    pub packages: Vec<PackageRow>,
}

/// One pack by id — `package_tree`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackageArgs {
    pub package_id: i64,
}

/// One folder inside a pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackDirNode {
    /// Pack-relative, `/`-separated.
    pub path: String,
    /// The last segment.
    pub name: String,
    /// 1 for the pack's top folders.
    pub depth: usize,
    /// Assets directly in this folder.
    pub direct: usize,
    /// Assets at or under it.
    pub recursive: usize,
    pub has_children: bool,
}

/// `package_tree` — the pack's folders, in tree order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackageTree {
    pub folders: Vec<PackDirNode>,
}

/// `set_package_pinned`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackagePinnedArgs {
    pub package_id: i64,
    pub pinned: bool,
}

/// `set_package_keep_cached`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackageKeepArgs {
    pub package_id: i64,
    pub keep: bool,
}

/// A folder to look for packs in — `discover_packages`, `discovered_packages`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoverArgs {
    /// An absolute folder path.
    pub path: String,
}

/// One `.unitypackage` a discovery found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredPackage {
    /// The folder it sits in, relative to the folder searched (`""` for the top).
    pub group: String,
    pub publisher: String,
    pub name: String,
    /// The archive — what `import_packages` names it by.
    pub abs_path: String,
    pub size_bytes: u64,
    pub version: Option<String>,
    /// Entries Lodestash can classify.
    pub assets: usize,
    /// The kind of content most of it is, when that can be told.
    pub category: Option<String>,
    /// A pack already in the catalog with the same name, punctuation and case aside.
    pub duplicate_of: Option<String>,
}

/// `discovered_packages` — what the last discovery of that folder found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredPackages {
    pub path: String,
    pub packages: Vec<DiscoveredPackage>,
}

/// One pack to import, by its archive path, with what the dialog may override.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportSelection {
    /// A `DiscoveredPackage.abs_path` of this folder's discovery.
    pub abs_path: String,
    /// Absent: the discovered name.
    pub name: Option<String>,
    /// Absent: the discovered publisher.
    pub publisher: Option<String>,
    /// Absent: the discovered category.
    pub category: Option<String>,
}

/// `import_packages`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportPackagesArgs {
    /// The folder that was discovered.
    pub path: String,
    pub packs: Vec<ImportSelection>,
}

// ---------------------------------------------------------------------------------------------
// The file dialog

/// `pick_file`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickFileArgs {
    /// The dialog's title.
    pub title: Option<String>,
    /// Only files with these extensions, without the dot (`["unitypackage"]`); absent: any file.
    pub extensions: Option<Vec<String>>,
}

/// The file the person chose; `null` when they cancelled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickedFile {
    pub path: Option<String>,
}
