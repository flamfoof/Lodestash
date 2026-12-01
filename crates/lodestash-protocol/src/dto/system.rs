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
    /// While the library is re-done for this model — after a model change, or its first install
    /// over a library identified without it (KANBAN R15, ADR-0045): how many assets it still owes
    /// a vector or their zero-shot tags. `null` when no re-index is under way, and for `ort`.
    pub reindexing: Option<u64>,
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

// ---------------------------------------------------------------------------------------------
// About (UI-SPEC §11.8; release review M9)

/// One of the app's own places on disk — all `open_app_place` will open; a path never comes from
/// the request. `catalog`: the folder the catalog file is in; `config`: the folder `config.json`
/// is in; `models`: the AI models folder; `logs`: the log files' folder; `notices`:
/// `THIRD-PARTY-NOTICES.txt`, beside the app's binary.
// The variants carry no doc comments of their own: with them the schema is a `oneOf` of consts,
// not the plain `enum` every other choice in the catalog is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AppPlace {
    Catalog,
    Config,
    Models,
    Logs,
    Notices,
}

/// One data folder on the ABOUT card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AppFolder {
    /// catalog | config | models | logs.
    pub place: AppPlace,
    /// Where it is; `null` when this profile has none (no models folder, or no log file under a
    /// `LODESTASH_*` override).
    pub path: Option<String>,
    /// It is on disk now, so it can be opened.
    pub exists: bool,
}

/// `app_info` — what Settings' ABOUT card shows. Read from this process; nothing is fetched and
/// nothing is checked online (ADR-0039: no background update check).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AppInfo {
    /// The app's version, one number for every part of it (`1.0.0`).
    pub version: String,
    /// The commit it was built from, as git's short hash; `null` when the build did not know it.
    pub build: Option<String>,
    /// The engine API's version (`v1`).
    pub api: String,
    /// The catalog's schema version; `null` while the catalog cannot be read.
    pub schema: Option<u32>,
    /// The licence Lodestash is released under (an SPDX id: `MIT`).
    pub license: String,
    /// Where the person's data is, in the card's order: catalog, config, models, logs.
    pub folders: Vec<AppFolder>,
    /// `THIRD-PARTY-NOTICES.txt` is beside the app's binary — an installed or unzipped release;
    /// a build run from the source tree has none.
    pub notices: bool,
    /// The user guide, on the project's repository. Opened with `open_external`.
    pub user_guide_url: String,
    /// The release page, with every release's notes. Opened with `open_external`.
    pub release_notes_url: String,
}

/// `open_app_place`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AppPlaceArgs {
    /// catalog | config | models | logs | notices.
    pub place: AppPlace,
}
