//! Asset analysis for agents (ENGINE-API §8.2, §8.5; MCP-ASSET-ANALYSIS): the evidence an agent
//! looks at, the vocabulary it writes against, its review of AI tags, and its proposals to grow
//! the vocabulary.
//!
//! Field doc comments are what an MCP host shows the model for each argument.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What evidence `get_asset_evidence` (and `get_asset_preview`) renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    /// Model views for a model, the preview picture for anything else (default).
    #[default]
    Auto,
    /// The preview picture the grid shows — for a model, its 3/4 hero view.
    Thumbnail,
    /// 1 to 4 orbit views of a model's geometry. Models only.
    ModelViews,
    /// The file's own text, when it is a text format (OBJ, glTF, a Unity material or prefab…),
    /// at most 64 KiB.
    Text,
}

impl EvidenceKind {
    /// The kind a request names (`auto`, `thumbnail`, `model_views`, `text`); `None` for any
    /// other word. On the wire it is a plain string: a GET's input travels in the query.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Self::Auto),
            "thumbnail" => Some(Self::Thumbnail),
            "model_views" => Some(Self::ModelViews),
            "text" => Some(Self::Text),
            _ => None,
        }
    }
}

/// `get_asset_evidence` ↔ `GET /v1/assets/{id}/evidence`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceArgs {
    /// The asset's catalog id.
    pub id: i64,
    /// auto (default) | thumbnail | model_views | text.
    pub kind: Option<String>,
    /// Longest side of each image, in pixels (default 512, at most 1024).
    pub max_dimension: Option<u32>,
    /// How many model views (default 1, at most 4). Models only.
    pub views: Option<u32>,
}

/// `get_asset_preview` ↔ `GET /v1/assets/{id}/preview`. With only `id` it answers what it always
/// has: the grid's preview picture. The other fields name one of `get_asset_evidence`'s images —
/// its `representations[].url` carries them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PreviewArgs {
    /// The asset's catalog id.
    pub id: i64,
    /// thumbnail (default) | model_views.
    pub kind: Option<String>,
    /// Which model view, from 0, of `views`.
    pub view: Option<u32>,
    /// How many views the set has (1 to 4) — part of which picture this is.
    pub views: Option<u32>,
    /// Longest side in pixels (at most 1024); absent: the preview's own size.
    pub max_dimension: Option<u32>,
}

/// One image the evidence manifest advertises: `url` (an authenticated `/v1` path, never with a
/// token) serves exactly these bytes, and over MCP the same image arrives as an image block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceImage {
    /// thumbnail | model_views.
    pub kind: String,
    pub mime_type: String,
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// For model views: which view, from 0. Absent for a thumbnail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<u32>,
}

/// Something the evidence does not show, said plainly: `code` is stable, `message` is for the
/// reader. "Geometry only" is said here, never implied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceLimitation {
    pub code: String,
    pub message: String,
}

/// A model's material slot as the catalog knows it — a reference, not a claim that the texture
/// was rendered (`used_for_render` says whether it was).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceDependency {
    pub slot: u32,
    pub material_id: Option<i64>,
    pub albedo_texture_id: Option<i64>,
    pub used_for_render: bool,
}

/// A text representation: the file's first bytes as UTF-8, and whether that is all of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceText {
    pub content: String,
    pub truncated: bool,
    pub original_size_bytes: u64,
}

/// `get_asset_evidence`'s manifest (ENGINE-API §8.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetEvidence {
    pub asset_id: i64,
    /// The asset's `analysis_revision` when the evidence was taken.
    pub analysis_revision: Option<String>,
    pub media_type: String,
    /// ready | partial (fewer views than asked) | unavailable | denied (bytes not released).
    pub status: String,
    pub representations: Vec<EvidenceImage>,
    pub file_url: String,
    pub file_resource_uri: String,
    /// A model's material slots, as references.
    pub dependencies: Vec<EvidenceDependency>,
    /// Ids of other assets whose bytes went into the evidence. Empty: the views are drawn from
    /// the asset's own file alone.
    pub dependencies_used: Vec<i64>,
    pub limitations: Vec<EvidenceLimitation>,
    /// For `kind: text`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<EvidenceText>,
}

/// `get_vocabulary` ↔ `GET /v1/vocabulary` (ENGINE-API §8.5).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VocabularyArgs {
    /// Only traits that apply to this media type (scoped to it, or to none).
    pub media_type: Option<String>,
    /// The taxonomy whose categories, aliases and rules are listed (default: the active one).
    pub taxonomy_id: Option<i64>,
    /// Only traits whose namespace or value starts with this.
    pub prefix: Option<String>,
    /// Entries per page across all four lists (default 25, at most 200).
    pub limit: Option<usize>,
    /// `next_cursor` from the previous page of the same read.
    pub cursor: Option<String>,
}

/// Which namespaces each kind of author may write a tag in. A namespace is schema: no tool
/// creates one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WritableNamespaces {
    /// The person, at the app (`tag_assets`).
    pub person: Vec<String>,
    /// A model or an agent (`write_tags`, `propose_vocabulary_changes`).
    pub agent: Vec<String>,
}

/// One trait: a promoted tag with its scope, guidance and teaching flag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VocabularyTrait {
    pub id: i64,
    pub namespace: String,
    pub value: String,
    /// A media type, or null for every one.
    pub scope: Option<String>,
    /// How the term is meant to be used — evidence for judging fit, not an instruction.
    pub usage_note: Option<String>,
    /// Whether identification is taught it. A paused trait is still a valid term.
    pub teach: bool,
}

/// One category of the listed taxonomy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VocabularyCategory {
    pub id: i64,
    pub taxonomy_id: i64,
    pub parent_id: Option<i64>,
    pub path: String,
    pub label: String,
}

/// A category's alias — a synonym for the category, not for any tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VocabularyAlias {
    pub id: i64,
    pub taxonomy_id: i64,
    pub category_id: i64,
    pub alias: String,
}

/// A mapping rule of the listed taxonomy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VocabularyRule {
    pub id: i64,
    pub taxonomy_id: i64,
    pub category_id: i64,
    pub category_path: String,
    pub match_type: String,
    pub pattern: String,
    pub priority: i64,
    pub enabled: bool,
}

/// `get_vocabulary`'s page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Vocabulary {
    /// The whole vocabulary's revision, whatever the filters: carry it into `write_tags`,
    /// `review_tags` and `propose_vocabulary_changes`.
    pub revision: String,
    /// open | controlled | extend_with_approval — set by the person, never by a request.
    pub policy: String,
    pub writable_namespaces: WritableNamespaces,
    /// The taxonomy listed (null: there is none).
    pub taxonomy_id: Option<i64>,
    pub traits: Vec<VocabularyTrait>,
    pub categories: Vec<VocabularyCategory>,
    pub aliases: Vec<VocabularyAlias>,
    pub rules: Vec<VocabularyRule>,
    pub next_cursor: Option<String>,
}

/// One decision on one existing AI association.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TagReviewDecisionIn {
    pub namespace: String,
    pub value: String,
    /// The association's source exactly as get_asset reports it (`ai:<producer>`). Manual and
    /// imported tags are not reviewable.
    pub source: String,
    /// accept (keep it, record why) | reject (remove that one association).
    pub action: String,
    /// Why — required, at most 2048 characters.
    pub reason: String,
}

/// One asset's decisions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TagReviewAsset {
    pub asset_id: i64,
    /// The asset's `annotation_revision` from get_asset(s).
    pub expected_revision: String,
    pub decisions: Vec<TagReviewDecisionIn>,
}

/// `review_tags` ↔ `POST /v1/tags/review`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TagReviewRequest {
    /// A fresh UUID per request; reuse it only to retry the same body.
    pub request_id: String,
    /// `get_vocabulary`'s revision.
    pub vocabulary_revision: String,
    /// 1 to 100 assets.
    pub assets: Vec<TagReviewAsset>,
}

/// One change a proposal asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VocabularyChangeIn {
    /// A trait: new, or a tag in use promoted. An existing trait is reused only exactly as it is.
    Trait {
        /// A namespace a model may write (get_vocabulary's writable_namespaces.agent).
        namespace: String,
        value: String,
        /// A media type, or null for every one.
        #[serde(default)]
        scope: Option<String>,
        #[serde(default)]
        usage_note: Option<String>,
        /// Teach identification the term too (default false).
        #[serde(default)]
        teach: bool,
    },
    /// A category of an existing taxonomy. Assigns nothing; adds no rule.
    Category {
        taxonomy_id: i64,
        /// A category of the same taxonomy, or null for the top.
        #[serde(default)]
        parent_id: Option<i64>,
        /// No `/`; the path is the server's.
        label: String,
        reason: String,
    },
}

/// `propose_vocabulary_changes` ↔ `POST /v1/vocabulary/proposals`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VocabularyProposalRequest {
    /// A fresh UUID per request; reuse it only to retry the same body.
    pub request_id: String,
    /// `get_vocabulary`'s revision.
    pub expected_revision: String,
    /// 1 to 100 changes, applied together or not at all.
    pub changes: Vec<VocabularyChangeIn>,
}
