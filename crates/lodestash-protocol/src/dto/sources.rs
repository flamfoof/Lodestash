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
    /// How many folders and assets its scans skip (`list_source_excludes`' length). Optional in
    /// the schema; always sent.
    #[serde(default)]
    pub excludes: usize,
    /// Its assets whose files a scan could not find (`missing_files`). Optional in the schema;
    /// always sent.
    #[serde(default)]
    pub missing: usize,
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
    /// The version the pack states about itself (its `package.json`); absent when it states none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Its licence, as the pack states it or as its origin implies (the Asset Store EULA);
    /// absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Where that licence is published; absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_url: Option<String>,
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

/// One tag in a pack, with how many of the pack's live assets carry it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackTag {
    pub tag: String,
    pub count: usize,
}

/// `package_details` — what §15's modal shows beyond the pack's row: TAGS IN THIS PACK, HEAVIEST
/// IN PACK and where its assets were imported.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackageDetails {
    pub package_id: i64,
    /// The pack's twelve most used tags, most used first (then by name). Empty: nothing in it is
    /// tagged yet.
    pub tags: Vec<PackTag>,
    /// Its three largest live assets, largest first.
    pub heaviest: Vec<super::AssetSummary>,
    /// The active project's name; `null` with none active.
    pub active_project: Option<String>,
    /// The pack's live assets imported into the active project.
    pub imported_to_active: usize,
    /// The pack's live assets imported into any registered project.
    pub imported_anywhere: usize,
}

/// `sync_package`'s job result: what re-reading the pack's archive found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackSynced {
    /// Entries the archive holds now (every one recorded).
    pub entries: usize,
    /// In-pack assets that were new and are in the catalog now.
    pub added: usize,
    /// Entries recorded before that the archive no longer has. Nothing is removed for them: their
    /// assets stay as they are, and the catalog keeps whatever was extracted.
    pub gone: usize,
}

/// One entry of a pack's archive (its manifest locator), as `package_entries` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntry {
    /// The entry's Unity GUID — what `extract_package_entries` takes.
    pub guid: String,
    /// `Assets/…`-relative; `null` for an entry the manifest did not name.
    pub pathname: Option<String>,
    /// The payload's size in the archive; `null` when the manifest did not say.
    pub size_bytes: Option<i64>,
    /// The catalog's asset for it, when it is one Lodestash classifies.
    pub asset_id: Option<i64>,
    /// Its bytes are in the workspace (extracted at some point).
    pub extracted: bool,
    /// What it is (`model_3d` | `texture` | `audio` | `image` | `sprite` | `material` | `font`):
    /// its asset's type when it has one, else what its pathname's extension says, as a scan
    /// classifies a file. `null`: nothing Lodestash catalogues (a script, a prefab, a
    /// `package.json`). Optional in the schema; always sent.
    #[serde(default)]
    pub media_type: Option<String>,
    /// An image's width and height in pixels: as its asset records them once appraised, else as
    /// its payload's header in the archive says — read when the manifest is (M43: PNG, JPEG,
    /// GIF, BMP, WebP, TIFF, PSD, DDS, TGA); `null` when not known (another format, not a
    /// picture). Optional in the schema; always sent.
    #[serde(default)]
    pub width_px: Option<i64>,
    #[serde(default)]
    pub height_px: Option<i64>,
    /// A sound's length in milliseconds: as its asset records it once appraised, else as its
    /// payload says when the manifest is read (M43: WAV, FLAC, Ogg Vorbis and Opus); `null` when
    /// not known. Optional in the schema; always sent.
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// How Unity samples a picture entry — `srgb` | `linear` — as its own `asset.meta` in the
    /// archive says (read with the manifest, M40), else as its asset records it; `null` when not
    /// known or not a picture. Optional in the schema; always sent.
    #[serde(default)]
    pub color_space: Option<String>,
}

/// `package_entry_dependencies` — what one entry of a pack's archive needs from the same archive,
/// read off the archive's own Unity metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntryDependencies {
    pub package_id: i64,
    /// The entry asked about.
    pub guid: String,
    /// The pack's entries it references, directly or through one another, in pathname order —
    /// itself not among them.
    pub entries: Vec<PackEntry>,
    /// GUIDs referenced that are not entries of this pack (a shader, a script, another pack's
    /// asset): counted, not followed.
    pub outside: usize,
    /// Every reference on the way was read. `false`: a bound of the walk was reached, or an
    /// entry's text could not be read within it — `entries` is what was found.
    pub complete: bool,
}

/// `import_package_entries` — ⇢ Add to project from the pack browser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportEntriesArgs {
    pub package_id: i64,
    /// `PackEntry.guid`s of this pack, 1–1000.
    pub guids: Vec<String>,
    /// Bring each entry's dependency closure within the pack — its material, the material's
    /// textures (default true).
    #[serde(default = "yes")]
    pub with_dependencies: bool,
    /// Target project id; omit for the active one.
    #[serde(default)]
    pub project_id: Option<i64>,
    /// Subfolder under `Assets/` to import into (default: the project's own).
    #[serde(default)]
    pub dest_subfolder: Option<String>,
}

fn yes() -> bool {
    true
}

/// `import_package_entries`' job result: what was extracted and handed to the import.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EntriesImported {
    pub project_id: i64,
    /// Entries asked for, with those their references reached.
    pub entries: usize,
    /// Of them, extracted into the workspace by this job (the rest already were).
    pub extracted: usize,
    /// Assets the import took: new to the project. The import's own job waits for the Unity
    /// plugin to ack them.
    pub queued: usize,
    /// Assets the project already has (the import's dup-guard).
    pub already_imported: usize,
    /// The import's job (kind `import`); `null` when the project already had everything.
    pub import_job_id: Option<String>,
    /// Entries the import cannot carry — nothing Lodestash catalogues (a prefab, a script, an
    /// animator), by pathname (by GUID when the manifest named none).
    pub not_importable: Vec<String>,
    /// The same entries by `PackEntry.guid`, in `not_importable`'s order — what the pack browser
    /// marks its rows by. Optional in the schema; always sent.
    #[serde(default)]
    pub not_importable_guids: Vec<String>,
    /// As `PackEntryDependencies.outside`, over every entry asked for.
    pub outside: usize,
    /// As `PackEntryDependencies.complete`.
    pub complete: bool,
}

/// `package_entry_waveform` — a sound entry's waveform, before extraction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntryWaveformArgs {
    pub package_id: i64,
    /// A `PackEntry.guid` of that pack.
    pub guid: String,
    /// Peaks to return (default 200, 16–2000).
    #[serde(default)]
    pub bars: Option<usize>,
}

/// `package_entry_hierarchy` — a prefab entry's GameObject hierarchy, read from its Unity YAML in
/// the archive before it is extracted (UI-SPEC §4's pack browser). Depth-first, in the editor's
/// child order; nothing is evaluated and no other prefab is opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntryHierarchy {
    pub package_id: i64,
    pub guid: String,
    /// At most 500 nodes.
    pub nodes: Vec<PrefabNode>,
    /// Every node in the prefab, the ones past `nodes` included — the pane says "N more".
    pub total: usize,
}

/// One GameObject of a prefab, or a prefab nested in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PrefabNode {
    /// 0 for a root.
    pub depth: u32,
    /// Its `m_Name` (cut to 120 characters); a nested prefab's, as its overrides name it, else its
    /// source's file name where this pack holds the source, else empty.
    pub name: String,
    /// Its components in order, `Transform` left out: Unity's type name (`MeshRenderer`,
    /// `BoxCollider`); a script by its file's name where this pack holds it (`RockSpawner`), else
    /// `MonoBehaviour`. At most 12; empty on a nested prefab, whose own are in its source.
    pub components: Vec<String>,
    /// Components past the 12.
    pub more_components: usize,
    /// A nested prefab instance (its insides are in its source prefab, which is not read).
    pub instance: bool,
    /// A nested prefab's source, as a `PackEntry.guid` of this pack; `null` when the source is
    /// not in this pack, or for a GameObject.
    pub source_guid: Option<String>,
}

/// `package_entry_text` — a text entry's text (a script, a shader, `.txt`, `.json`…), read from
/// the archive before it is extracted, for reading only: nothing is compiled, run or evaluated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntryText {
    pub package_id: i64,
    pub guid: String,
    /// What the file is, in words (`C#`, `shader`, `JSON`, `text`…).
    pub language: String,
    /// The text, line breaks as `\n`: at most 256 KiB of the file, stopping at its last whole
    /// line when cut.
    pub text: String,
    /// Lines in `text`.
    pub lines: usize,
    /// `text` is less than the file: it stops at the 256 KiB cap.
    pub truncated: bool,
    /// The whole entry's size, as the archive records it.
    pub size_bytes: u64,
}

/// `package_entries` — one page of one folder of a pack's archive, or of all of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntries {
    pub package_id: i64,
    /// Entries in pathname order.
    pub entries: Vec<PackEntry>,
    /// Entries matching the request (`folder`), before `offset` and `limit` cut them.
    pub total: usize,
    /// The `offset` that asks for the next page; `null` on the last one.
    #[serde(default)]
    pub next_offset: Option<usize>,
    /// The folders at or under the requested one that hold matching entries, in path order —
    /// `direct` / `recursive` count **entries** here (`package_tree` counts assets). Sent on the
    /// first page (no `offset`, or `0`) only; empty on later pages, which would repeat it.
    #[serde(default)]
    pub folders: Vec<PackDirNode>,
}

/// `package_entries`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntriesArgs {
    pub package_id: i64,
    /// Only entries at or under this pack-relative folder (`Assets/Forest/Trees`); absent: all.
    pub folder: Option<String>,
    /// At most this many (default 500, at most 5000).
    pub limit: Option<usize>,
    /// Skip this many first (default 0) — with `next_offset`, pages through a large pack.
    #[serde(default)]
    pub offset: Option<usize>,
}

/// One entry of one pack — `package_entry_preview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackEntryArgs {
    pub package_id: i64,
    /// A `PackEntry.guid` of that pack.
    pub guid: String,
}

/// `extract_package_entries` — pull chosen entries of one pack into the workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExtractEntriesArgs {
    pub package_id: i64,
    /// `PackEntry.guid`s of this pack, 1–1000.
    pub guids: Vec<String>,
}

/// One folder inside a pack — of its assets (`package_tree`) or of its archive's entries
/// (`package_entries`, whose paths are the manifest's `Assets/…` pathnames).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PackDirNode {
    /// Pack-relative, `/`-separated.
    pub path: String,
    /// The last segment.
    pub name: String,
    /// 1 for the pack's top folders.
    pub depth: usize,
    /// Assets (or entries) directly in this folder.
    pub direct: usize,
    /// Assets (or entries) at or under it.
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

// ---------------------------------------------------------------------------------------------
// Drag-in (UI-SPEC §0.6): what was dropped on the app's window

/// What one dropped path would become if the drop is added (UI-SPEC §0.6). Only `add` is added;
/// everything else is said and left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DropVerdict {
    /// A folder that is no library and overlaps none: it becomes a new library.
    Add,
    /// The folder is already a library (`library` names it). A rescan is Settings' to start.
    Library,
    /// The folder is inside a library (`library`): what it holds is in that library already.
    Inside,
    /// The folder holds a library (`library`): added, it would list that library's assets twice.
    Contains,
    /// A file, not a folder: a library is a folder.
    File,
    /// Nothing is there any more, or it could not be read.
    Missing,
}

/// One dropped path and what adding it would do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DroppedItem {
    /// The path as the desktop gave it.
    pub path: String,
    pub verdict: DropVerdict,
    /// The library the path is, sits in or holds (`library`, `inside`, `contains`); else `null`.
    pub library: Option<String>,
}

/// A drop waiting for the person's answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DroppedSet {
    /// What `answer_drop` names it by. A later drop replaces this one, with a new id.
    pub id: u64,
    /// The first 64 dropped paths, in the order the desktop gave them.
    pub items: Vec<DroppedItem>,
    /// Paths dropped beyond the first 64: not listed, and never added.
    pub more: usize,
}

/// `dropped_paths` — the window's drag-in state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DropState {
    /// Files or folders are being dragged over the window now.
    pub over: bool,
    /// The drop waiting for an answer; `null` when there is none.
    pub drop: Option<DroppedSet>,
}

/// `answer_drop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AnswerDropArgs {
    /// The drop's id (`DroppedSet.id`).
    pub id: u64,
    /// `true`: add every folder whose verdict is `add` as a library, each scanned as a job.
    /// `false`: forget the drop; nothing is added.
    pub add: bool,
}

/// `answer_drop`'s answer: the scan job each added folder started (none when declined).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DropAnswer {
    pub jobs: Vec<super::JobStatus>,
}
