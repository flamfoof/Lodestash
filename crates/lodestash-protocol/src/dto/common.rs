use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The input of an operation that takes none. An object, so a host may send `{}` (or nothing).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NoInput {}

/// One asset by id — `get_asset`, `get_asset_preview`, `suggest_tags`, `asset_file`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetArgs {
    /// The asset's catalog id.
    pub id: i64,
}

/// One material slot of one model — `asset_slot_texture`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SlotArgs {
    /// The model's catalog id.
    pub id: i64,
    /// The material slot, as the mesh's slot trailer numbers it.
    pub slot: u32,
}

/// The answer of an operation whose HTTP body is bytes, not JSON — the `/v1/assets/{id}/…` byte
/// routes. The engine names a file on its own disk and its type; the HTTP adapter streams it, with
/// `Range` and an `ETag` taken from the file's stamp (length and modification time). It never
/// travels as JSON: `path` is a location on the app's own disk.
///
/// Generated media (a thumbnail, a viewer mesh, a slot texture) is a file in the engine's cache;
/// an in-pack payload is its verified scratch copy (ENGINE-API §8.2) — a `.unitypackage` is gzip,
/// which has no random access, so a range is served from that copy, never by re-inflating the
/// archive per request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FileAnswer {
    /// The file whose bytes are the answer.
    pub path: std::path::PathBuf,
    /// The body's media type, e.g. `image/png`.
    pub content_type: String,
}

/// One job by id — `get_job_status`, `cancel_job`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JobArgs {
    /// Job id returned by a long-running tool.
    pub job_id: String,
}

/// `get_status` — what the engine is doing, and what the person should be told about its config
/// (the change feed's `status` event carries the same body).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusReport {
    /// starting | migrating | ready | failed.
    pub state: String,
    /// While `migrating`: the schema version the catalog is coming from. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    /// While `migrating`: the schema version it is going to. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u32>,
    /// When `failed`: catalog_locked | schema_too_new | catalog_open_failed | catalog_unreadable
    /// | catalog_damaged | no_catalog_location. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// When `failed`: what to do about it. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Where an unreadable config was set aside at start (its file name only, to an agent);
    /// `null` when it was not, or once dismissed.
    pub config_recovered: Option<String>,
    /// Why the config cannot be loaded, while it cannot; settings are not saved until it can.
    pub config_unreadable: Option<String>,
    /// While `failed` with `catalog_damaged`: what the integrity check found and the backup a
    /// restore would bring in (`restore_catalog_backup`). `null` otherwise. (Optional in the
    /// schema, so a body from before it fits; always sent.)
    #[serde(default)]
    pub catalog_damaged: Option<DamagedCatalog>,
}

/// A catalog that failed `PRAGMA quick_check` at start (DATA-MODEL §13, ADR-0041).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DamagedCatalog {
    /// What SQLite said about the file, its first lines.
    pub problems: Vec<String>,
    /// The newest backup beside the catalog that passes the same check; `null` when there is
    /// none.
    pub backup: Option<CatalogBackup>,
}

/// A backup of the catalog, beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CatalogBackup {
    /// Its file name — what `restore_catalog_backup` names.
    pub file: String,
    /// daily | migration.
    pub kind: String,
    /// When it was taken, seconds since 1970-01-01 UTC.
    pub taken_at: u64,
}

/// `restore_catalog_backup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestoreBackupArgs {
    /// The backup's file name, as `get_status`'s `catalog_damaged.backup.file` gives it.
    pub file: String,
}
