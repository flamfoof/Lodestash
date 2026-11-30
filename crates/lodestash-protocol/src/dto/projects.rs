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
    /// Where under `Assets/` its imports land — a plain relative path, e.g. "Imported". Absent
    /// leaves what is stored; `""` clears it. Written in the same transaction as the
    /// registration, so a project is never left half set up.
    #[serde(default)]
    pub dest_subfolder: Option<String>,
    /// The person's colour for it (a CSS colour). Absent leaves what is stored; `""` clears it.
    #[serde(default)]
    pub color: Option<String>,
}

/// `register_project`'s answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectRegistered {
    pub project_id: i64,
    /// Always `true`: registering makes the project the active one.
    pub is_active: bool,
}

/// `project_candidates` — folders on this machine that look like Unity projects, for the Connect
/// wizard's first step (UI-SPEC §17).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectCandidates {
    /// Most likely first: Unity Hub's recent projects (newest first), then folders beside the
    /// registered projects, then folders at or just under a library's root. Only folders with a
    /// `ProjectSettings/`; registered projects are left out. At most 30.
    pub candidates: Vec<ProjectFolder>,
    /// `false` when this engine did not look — it is not the person's own profile (a
    /// `LODESTASH_*` override), so the owner's Unity Hub data and folders are not read.
    pub searched: bool,
}

/// What a folder's own files say about the Unity project in it — `project_candidates`' rows and
/// `inspect_project_folder`'s answer. Read only; nothing is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectFolder {
    /// The folder's last part — what `register_project` would name it.
    pub name: String,
    /// The folder, absolute.
    pub path: String,
    /// It has a `ProjectSettings/` folder — a Unity project.
    pub unity: bool,
    /// `m_EditorVersion` from `ProjectSettings/ProjectVersion.txt`, e.g. "6000.0.23f1"; `null` when
    /// the file is missing or names none.
    pub unity_version: Option<String>,
    /// built_in | urp | hdrp, from the render-pipeline package `Packages/manifest.json` lists
    /// (`built_in` when it lists neither); `null` when there is no readable manifest. A package
    /// installed is not proof it is the active pipeline — the editor's own report wins.
    pub pipeline: Option<String>,
    /// Where it was found: unity_hub | beside_project | library | chosen (an
    /// `inspect_project_folder` answer).
    pub found_by: String,
}

/// `inspect_project_folder` — a folder the person chose (⌕ Browse).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectFolderArgs {
    /// An absolute folder path (what `pick_folder` answers).
    pub path: String,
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
    /// What to do with assets already in the project (ENGINE-API §5.4): `skip` (default) leaves
    /// them and imports the rest; `overwrite` replaces the copies Lodestash put there; `ask`
    /// starts nothing when any is there and answers which (`ImportConflict`).
    #[serde(default, skip_serializing_if = "ExistingChoice::is_skip")]
    pub existing: ExistingChoice,
}

fn yes() -> bool {
    true
}

/// `import_staged` ↔ `POST /v1/stage/import` (ENGINE-API §6): the active tray, into the active
/// project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportStagedArgs {
    /// What to do with staged assets already in the project — as `import_to_project`'s.
    #[serde(default, skip_serializing_if = "ExistingChoice::is_skip")]
    pub existing: ExistingChoice,
}

/// The dup-guard's choice (ENGINE-API §5.4): what an import does with an asset already in the
/// project — one with an `import_record` there whose file is still on disk. `skip` (the default,
/// what an import did before the choice existed) leaves them and imports the rest; `overwrite`
/// replaces the copies Lodestash itself put there — never an original or the Asset Store cache; a
/// copy not shown to be one is left, as with `skip`; `ask` starts nothing when any is there and
/// answers which (`ImportConflict`), so the person can choose — with none there it is `skip`.
// The variants carry no doc comments of their own: those would make the schema a `oneOf` of
// constants rather than the plain string enum both planes and the web types read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExistingChoice {
    #[default]
    Skip,
    Overwrite,
    Ask,
}

impl ExistingChoice {
    /// The default, left off the wire: a body that does not say is a body that skips.
    pub fn is_skip(&self) -> bool {
        *self == ExistingChoice::Skip
    }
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
    /// Assets asked for that are already in the project and that this import leaves alone
    /// (`skip`, or an `overwrite` that could not be made safe). Absent when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_existing: Vec<i64>,
    /// Assets asked for that are already in the project and whose copies this import replaces
    /// (`overwrite`). Absent when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overwriting: Vec<i64>,
    /// How it lands (UI-SPEC §16.3, ENGINE-API §5.2): `copy` — Lodestash copies the files into
    /// the project itself, and Unity imports them on next editor focus; `plugin` — queued for the
    /// project's Lodestash Unity plugin, which is polling. Decided when the import is set going:
    /// for an agent's import, parked on approval, this is what it would be now — its job's
    /// result says which it took.
    #[serde(default)]
    pub bridge: ImportBridge,
}

/// How an import lands in a project (UI-SPEC §16.3): `copy` is Level 1 — no plugin is polling,
/// so Lodestash copies the files into `Assets/<subfolder>/` itself; `plugin` is Level 2 — the
/// project's plugin heartbeats (polls the queue) and imports them on Unity's main thread.
// No doc comments on the variants: they would make the schema a `oneOf` of constants.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportBridge {
    Copy,
    #[default]
    Plugin,
}

impl ImportBridge {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportBridge::Copy => "copy",
            ImportBridge::Plugin => "plugin",
        }
    }
}

/// An import asked with `existing: "ask"` that found assets already in the project: nothing
/// started. Ask again with `skip` or `overwrite`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportConflict {
    /// Always `null` — the sign that nothing started.
    pub job_id: Option<String>,
    /// The assets asked for that are already in the project.
    pub existing: Vec<i64>,
    /// The assets asked for that are not — what `skip` would import.
    pub new: Vec<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline_mismatch: Vec<PipelineAdvisory>,
}

/// An import with nothing to do: every asset asked for is already in the project (the
/// dup-guard) and none is to be replaced — the choice was `skip`, or no copy could be overwritten
/// safely. No job was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportSkipped {
    /// Always `null` — the sign that nothing started.
    pub job_id: Option<String>,
    /// The assets asked for, all already imported into that project.
    pub imported_existing: Vec<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline_mismatch: Vec<PipelineAdvisory>,
}

/// `import_to_project` / `import_staged`: a job, or — when `job_id` is `null` — why there is none:
/// a choice to make (`existing`), or nothing to do (`imported_existing`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ImportAnswer {
    Started(ImportStarted),
    // Before `Skipped`: its required `existing` is what tells the two `job_id: null` bodies apart.
    Conflict(ImportConflict),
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
