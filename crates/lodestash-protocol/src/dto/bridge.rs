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
    /// Files removed.
    pub changed: usize,
    pub gen: u64,
    /// Files left alone: no longer there, or outside the folder the run recorded.
    pub refused: usize,
    /// Files that should have gone and could not (in use, no permission).
    pub failed: usize,
}
