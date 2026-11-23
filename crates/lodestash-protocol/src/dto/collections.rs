//! Collections (UI-SPEC §6; v2 P7 API plan, slice 2): the list both planes read, and the person's
//! create, rename and delete.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One member of a collection, as a card's thumb strip draws it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CollectionThumb {
    pub id: i64,
    pub name: String,
    /// model_3d | texture | audio | image | sprite | material | font.
    pub media_type: String,
    /// The thumbnail's URL; `null` when there is nothing to draw (a sound, a font, a model with
    /// no traced preview yet).
    pub preview_url: Option<String>,
}

/// One collection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CollectionCard {
    pub id: i64,
    pub name: String,
    /// The active project's staging tray, listed so a client can render it apart (ADR-0010).
    pub is_staging: bool,
    /// Live members: a removed asset is not counted.
    pub asset_count: i64,
    /// The first members in the order they were added, five at most.
    pub preview: Vec<CollectionThumb>,
}

/// `list_collections`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CollectionList {
    pub collections: Vec<CollectionCard>,
}

/// `create_collection`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CreateCollectionArgs {
    /// 1–80 characters once trimmed; not the name of another collection (case is ignored).
    pub name: String,
}

/// `rename_collection`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RenameCollectionArgs {
    pub collection_id: i64,
    /// As `create_collection`'s.
    pub name: String,
}

/// One collection by id — `delete_collection`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CollectionArgs {
    pub collection_id: i64,
}

/// `create_collection`'s answer: a write's answer, and the collection it made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CollectionCreated {
    /// What `undo` takes to remove the collection again.
    pub op_id: Option<i64>,
    pub changed: usize,
    pub gen: u64,
    /// The new collection's id.
    pub id: i64,
    /// Its name as stored (trimmed).
    pub name: String,
}
