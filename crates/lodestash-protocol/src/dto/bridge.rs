//! Approvals, the engine bridge, relink and retarget, and import / export history (UI-SPEC
//! §11.1, §11.6b, §11.7, §15, §16.1; v2 P7 API plan, slice 6c).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `bridge_status` — what an agent or the Unity plugin can reach.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BridgeStatus {
    /// The API is being served.
    pub live: bool,
    /// The loopback port it answers on (also in the handshake file); `null` when not served.
    pub port: Option<u16>,
    /// A bearer token exists for this session. The token itself is never in an answer.
    pub token_set: bool,
    /// Agent tools switched on, out of `tools_total`.
    pub tools_enabled: usize,
    pub tools_total: usize,
    /// An agent may receive asset bytes, not only metadata.
    pub bytes_released: bool,
    /// The producer agents write tags as; `null` when none is configured.
    pub agent_producer: Option<String>,
}

/// A folder to judge a relink against — `relink_preview`, `relink_source`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RelinkArgs {
    pub source_id: i64,
    /// The library's new folder: an absolute path to a folder that exists.
    pub path: String,
}

/// `missing_files` input: one library, and how many of its missing files to list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingFilesArgs {
    pub source_id: i64,
    /// How many to list, by path (default 50, maximum 500); `total` counts them all.
    pub limit: Option<usize>,
}

/// One asset of a library whose file a scan could not find (`asset_file.missing`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingFileRow {
    pub asset_id: i64,
    pub name: String,
    /// Where the catalog last had it, relative to the library's folder.
    pub rel_path: String,
    /// model_3d | texture | audio | image | sprite | material | font.
    pub media_type: String,
    pub size_bytes: Option<i64>,
}

/// `missing_files` — a library's assets whose files are missing, by path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingFiles {
    pub source_id: i64,
    /// Every missing file of the library, not only those listed.
    pub total: usize,
    pub files: Vec<MissingFileRow>,
}

/// A file — or the folder it is in now — to judge relinking one asset to:
/// `relink_asset_preview`, `relink_asset`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetRelinkArgs {
    pub asset_id: i64,
    /// An absolute path: the file, or a folder holding a file of the asset's file name.
    pub path: String,
}

/// What relinking one asset to a file would do, judged before anything is written. Identity
/// follows content (ADR-0025): only a file with the bytes the asset was catalogued with is the
/// same asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetRelinkVerdict {
    /// same | absorbs — `relink_asset` writes; or why it would not: different | unverified |
    /// held | outside | other_library | not_found | not_missing | in_pack | trashed |
    /// library_unavailable.
    pub verdict: String,
    /// `relink_asset` would write (`same`, `absorbs`).
    pub ok: bool,
    /// One sentence for the person: what would happen, or why not and what to do instead.
    pub message: String,
    /// The file judged — a folder resolves to the asset's file name in it; `null` when none.
    pub path: Option<String>,
    /// Its path inside the asset's library; `null` when it is not inside it.
    pub rel_path: Option<String>,
    /// The asset holding that path (`absorbs`: the untouched duplicate whose entry a relink
    /// removes; `held`: the asset that keeps it).
    pub other_id: Option<i64>,
    pub other_name: Option<String>,
}

/// An archive to judge a retarget against — `retarget_preview`, `retarget_package`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RetargetArgs {
    pub package_id: i64,
    /// The pack's `.unitypackage` now: an absolute path to a file that exists.
    pub path: String,
}

/// How much of what the catalog holds the candidate accounts for. Reported, never a verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MatchCount {
    /// Files (a relink) or entries by GUID (a retarget) the candidate has.
    pub matched: usize,
    /// How many the catalog holds.
    pub total: usize,
}

/// `recent_imports` / `recent_exports` input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BatchesArgs {
    /// How many runs, newest first (default 4, maximum 50).
    pub limit: Option<usize>,
}

/// `recent_imports` input: [`BatchesArgs`] and a project to keep to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportBatchesArgs {
    /// How many runs, newest first (default 4, maximum 50).
    pub limit: Option<usize>,
    /// Only this project's runs (the limit then counts them alone); omit for every project's.
    pub project_id: Option<i64>,
}

/// One import run into a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportBatch {
    pub batch_id: String,
    pub project_id: i64,
    pub project_name: String,
    /// The in-project folder the files landed in, e.g. `Assets/Wildlife`; `""` when not known.
    pub dest: String,
    pub file_count: i64,
    /// Unix seconds.
    pub imported_at: i64,
}

/// `recent_imports`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportBatches {
    pub batches: Vec<ImportBatch>,
}

/// One export run to a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportBatch {
    pub batch_id: String,
    /// The folder the run wrote into.
    pub dest_path: String,
    /// Files written — what an undo would delete.
    pub files: i64,
    /// Unix seconds.
    pub exported_at: i64,
}

/// `recent_exports`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportBatches {
    pub batches: Vec<ExportBatch>,
}

/// One import or export run by id — `undo_import`, `undo_export`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BatchArgs {
    pub batch_id: String,
}

/// What an undo of a run did to the files it had copied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UndoneBatch {
    /// Always `null`: undoing a run is not itself undoable.
    pub op_id: Option<i64>,
    /// Files this undo removed from the project or the export folder. An export's file that was
    /// already gone counts here (gone is what undo wanted); an import's counts in `refused`.
    /// Records are not counted: a run whose files are dealt with is forgotten whole.
    pub changed: usize,
    pub gen: u64,
    /// Files left alone: no longer there, or outside the folder the run recorded.
    pub refused: usize,
    /// Files that should have gone and could not (in use, no permission).
    pub failed: usize,
    /// Files left on disk because they are originals — inside a library source root or the Unity
    /// Asset Store cache (the non-destructive invariant). Their records stay, so the run stays
    /// listed. Absent from an answer older than it: read as 0.
    #[serde(default)]
    pub kept: usize,
}
