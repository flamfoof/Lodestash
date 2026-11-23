//! Settings' own operations (UI-SPEC §11; v2 P7 API plan, slice 6b): the AI models, what the app
//! holds on disk, the cloud endpoint presets and its Test action.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------------------------
// Models

/// One downloadable AI component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelRow {
    /// siglip | clap | ort — what `download_model` takes.
    pub id: String,
    pub label: String,
    /// Its files are on disk.
    pub installed: bool,
    /// Approximate download size.
    pub size_mb: u32,
}

/// `models_status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelsStatus {
    /// What inference runs on. `cpu` — the only device this build uses.
    pub device: String,
    /// Where the models are kept; `null` on a profile that has no models folder.
    pub models_dir: Option<String>,
    pub models: Vec<ModelRow>,
}

/// `download_model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DownloadModelArgs {
    /// siglip | clap | ort.
    pub model: String,
}

// ---------------------------------------------------------------------------------------------
// Storage

/// A pack holding extracted bytes in the workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspacePack {
    pub id: i64,
    pub name: String,
    pub package_path: String,
    pub keep_cached: bool,
    pub files: usize,
    /// Its archive still resolves; when not, the extracted copy is the only one and is never
    /// reclaimed.
    pub archive_present: bool,
}

/// `storage_usage` — what the app is holding on disk, and what a reclaim would free. A look:
/// nothing is removed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StorageUsage {
    /// The preview cache: thumbnails and viewer scratch. All of it regenerates.
    pub preview_cache_bytes: u64,
    pub preview_cache_files: usize,
    /// Workspace folders no live asset resolves through — what `reclaim_workspace` would remove.
    pub reclaimable_bytes: u64,
    pub reclaimable_files: usize,
    pub reclaimable_folders: usize,
    /// Workspace folders a live asset still uses.
    pub kept_folders: usize,
    /// Packs with extracted bytes, largest first.
    pub packs: Vec<WorkspacePack>,
}

/// `reclaim_workspace`'s answer: what actually went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Reclaimed {
    /// Folders removed.
    pub removed: usize,
    pub freed_bytes: u64,
    /// The log that lists every folder removed; `null` when it could not be written.
    pub log: Option<String>,
}

/// `clear_preview_cache`'s answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CacheCleared {
    /// Files and cache folders removed.
    pub removed: usize,
}

// ---------------------------------------------------------------------------------------------
// The cloud endpoint

/// One endpoint preset of the CLOUD card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiPreset {
    pub label: String,
    pub base_url: String,
    /// Guidance for the model field, not a model id.
    pub model_hint: String,
    /// A run against it needs no budget confirm.
    pub free: bool,
}

/// `api_presets`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApiPresets {
    pub presets: Vec<ApiPreset>,
}

/// `test_tagger`'s answer: the model's raw reply, or the raw reason there was none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaggerTest {
    pub ok: bool,
    /// The endpoint that was asked; `null` when no request was made.
    pub endpoint: Option<String>,
    /// The assistant's text, unparsed.
    pub reply: Option<String>,
    /// Why there is no reply: nothing configured, or the endpoint's own error.
    pub error: Option<String>,
}
