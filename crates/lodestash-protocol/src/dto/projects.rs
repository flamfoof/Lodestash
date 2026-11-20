//! Unity project, import and staging inputs (ENGINE-API §5, §6).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `register_project` ↔ `POST /v1/projects/register` (ENGINE-API §5.1).
///
/// The plugin also sends `can_execute_main_thread`; it is read and ignored, as v1 does, until the
/// import-queue drain uses it — so it is not offered to agents as an argument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RegisterProjectArgs {
    /// Absolute path to the Unity project root.
    pub project_path: String,
    /// Editor version, e.g. "6000.0.23f1".
    pub unity_version: Option<String>,
    /// Render pipeline: "built_in" | "urp" | "hdrp".
    pub pipeline: Option<String>,
}

/// `import_to_project` ↔ `POST /v1/import` (ENGINE-API §5.2). `project_id` omitted ⇒ the active
/// editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportRequest {
    /// Assets to import into the project.
    pub asset_ids: Vec<i64>,
    /// Target project id; omit to use the active editor.
    pub project_id: Option<i64>,
    /// Subfolder under `Assets/` to import into (default "Lodestash").
    pub dest_subfolder: Option<String>,
    /// Bring each asset's dependency closure — materials, textures (default true).
    // v1 disagreed with itself: the MCP tool, the staged import and the desktop all meant true,
    // the REST body alone read an absent field as false. The operation means true.
    #[serde(default = "yes")]
    pub with_dependencies: bool,
}

fn yes() -> bool {
    true
}

/// A render-pipeline advisory (ENGINE-API §5.4): assets of a pack built for one pipeline are
/// going into a project on another. Advice, never a refusal — the import still runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PipelineAdvisory {
    pub package_id: i64,
    pub package: String,
    /// built_in | urp | hdrp.
    pub package_pipeline: String,
    pub project_pipeline: String,
    /// The requested assets that come from that pack.
    pub asset_ids: Vec<i64>,
}

/// An import that started: its job (ENGINE-API §3 `Job`) — `awaiting_approval` for an agent,
/// `running` and already in the plugin's queue for the person — with any advisories.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportStarted {
    #[serde(flatten)]
    pub job: super::JobStatus,
    /// Absent when there is nothing to advise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline_mismatch: Vec<PipelineAdvisory>,
}

/// An import with nothing to do: every asset asked for is already in the project (the
/// dup-guard). No job was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportSkipped {
    /// Always `null` — the sign that nothing started.
    pub job_id: Option<String>,
    /// The assets asked for, all already imported into that project.
    pub imported_existing: Vec<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline_mismatch: Vec<PipelineAdvisory>,
}

/// `import_to_project` / `import_staged`: a job, or — when `job_id` is `null` — why there is none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ImportAnswer {
    Started(ImportStarted),
    Skipped(ImportSkipped),
}

/// `stage_asset` ↔ `POST /v1/stage` (ENGINE-API §6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageArgs {
    /// The asset to add to the active project's staging tray.
    pub asset_id: i64,
}

/// `import_queue` ↔ `GET /v1/import-queue` — the Unity plugin's poll (ENGINE-API §5.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportQueueArgs {
    /// The registered project whose pending imports to hand out.
    pub project_id: i64,
}

/// One asset the Unity plugin reports it imported (ENGINE-API §5.3 ack) — the real in-project path
/// and GUID Unity assigned, from which the durable `import_record` is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AckAsset {
    pub asset_id: i64,
    pub dest_path: String,
    #[serde(default)]
    pub unity_guid: Option<String>,
}

/// `import_queue_ack` ↔ `POST /v1/import-queue/{request_id}/ack` (ENGINE-API §5.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AckRequest {
    /// The `request_id` the poll handed out (a path field).
    pub request_id: String,
    /// What was imported; empty when nothing was.
    pub imported: Vec<AckAsset>,
}

/// One registered editor, as `list_projects` answers it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectInfo {
    pub id: i64,
    pub name: String,
    /// The project's root on this machine.
    pub project_path: String,
    /// The editor version the plugin reported, e.g. "6000.0.23f1"; `null` when it did not.
    pub unity_version: Option<String>,
    /// built_in | urp | hdrp; `null` when not reported.
    pub pipeline: Option<String>,
    pub is_active: bool,
    /// Unix seconds of the last registration; `null` when never seen.
    pub last_seen_at: Option<i64>,
    /// The person's colour for it; `null` until set.
    pub color: Option<String>,
    /// Where under `Assets/` its imports land; `null` is the import default.
    pub dest_subfolder: Option<String>,
    /// Live assets in this project's staging tray. (Optional in the schema, as the next field
    /// is, so a shape built before they existed still fits; always sent.)
    #[serde(default)]
    pub staged: usize,
    /// Live assets that have been imported into this project.
    #[serde(default)]
    pub imported: usize,
}

/// `list_projects` — active first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectList {
    pub projects: Vec<ProjectInfo>,
}
