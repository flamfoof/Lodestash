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
