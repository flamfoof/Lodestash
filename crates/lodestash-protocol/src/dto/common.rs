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

/// The answer of an operation whose HTTP body is bytes, not JSON — `get_asset_preview`,
/// `asset_file`. The engine names the file and its type; the HTTP adapter streams it. It never
/// travels as JSON: `path` is a location on the app's own disk.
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
