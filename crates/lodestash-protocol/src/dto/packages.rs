//! Package and export inputs (ENGINE-API §2).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `unpack_package`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UnpackArgs {
    /// The pack to extract into the workspace.
    pub package_id: i64,
}

/// `export_asset` ↔ `POST /v1/export`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportArgs {
    /// Assets to copy out.
    pub asset_ids: Vec<i64>,
    /// Absolute destination folder. Must be outside every library source root.
    pub dest_path: String,
    /// Also copy each asset's dependency closure — its materials and their textures (default
    /// false).
    #[serde(default)]
    pub with_dependencies: bool,
}

/// What an export did, once its job is `done` — the job's `result`. The two skip counts are
/// apart because they have different fixes: an **in-pack** asset needs its pack extracted, an
/// **unreachable** one needs its drive back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportResult {
    /// Files written into the destination.
    pub written: u64,
    /// Of `written`, files saved under another name because theirs was taken in the folder — by a
    /// file, folder or link already there, or by another pick of this export (`Rock.png` →
    /// `Rock 1.png`). An export never writes over anything. Absent from an answer older than it:
    /// read as 0.
    #[serde(default)]
    pub renamed: usize,
    /// Picks that were skipped, for either reason: `in_pack + unreachable`.
    pub missing: usize,
    /// Skipped: the asset's bytes are still inside a `.unitypackage` (an export never unpacks).
    pub in_pack: usize,
    /// Skipped: the catalog knows the file and the disk does not have it.
    pub unreachable: usize,
    pub dest_path: String,
    /// The request asked for dependencies. (`requested_dependencies` is the same value, kept for
    /// clients that read that name.)
    pub dependencies_included: bool,
    pub requested_dependencies: bool,
    /// Extra files the dependency closure pulled in.
    pub dependencies_added: usize,
}

/// `export_asset`'s answer — the export's job (ENGINE-API §3 `Job`), with its `result` typed.
/// `get_job_status` answers the same body for the same job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportJob {
    pub job_id: String,
    /// `export`.
    pub kind: String,
    /// awaiting_approval (an agent's, until the person approves) | queued | running | done |
    /// error | cancelled.
    pub state: String,
    pub summary: String,
    pub progress: f32,
    /// What it did, once `done`; `null` before.
    pub result: Option<ExportResult>,
    /// Why it failed — a string exactly when `state` is `error`.
    pub error: Option<String>,
    pub detail: Option<serde_json::Value>,
}
