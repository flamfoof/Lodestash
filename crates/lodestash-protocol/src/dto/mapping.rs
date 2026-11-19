//! Traits and Mapping (UI-SPEC §9; v2 P7 API plan, slice 6a): authoring the trait vocabulary,
//! and the mapping library — taxonomies, their categories and rules.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------------------------
// Traits

/// `upsert_trait` — create a trait, or promote a tag that is already in use (it keeps every
/// assignment and gains first-class status).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UpsertTraitArgs {
    /// Namespace (default "free").
    #[serde(default = "free")]
    pub namespace: String,
    /// The trait's name.
    pub value: String,
    /// any (default) | model | sound | image — the kinds of asset it applies to.
    pub scope: Option<String>,
    /// The note the identifier is taught with.
    pub usage: Option<String>,
    /// Teach it to the identifier (default false).
    #[serde(default)]
    pub teach: bool,
}

fn free() -> String {
    "free".into()
}

/// One trait by id — `demote_trait`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TraitArgs {
    /// A `list_traits` id.
    pub trait_id: i64,
}

/// `update_trait` — only the fields named change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateTraitArgs {
    pub trait_id: i64,
    /// Teach it to the identifier, or pause that.
    pub teach: Option<bool>,
    /// A palette token name or `#RRGGBB`; `""` clears it; absent leaves it.
    pub color: Option<String>,
    /// An icon id; `""` clears it; absent leaves it.
    pub icon: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// The mapping library

/// One taxonomy (mapping library).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaxonomyRow {
    pub id: i64,
    pub name: String,
    /// Bumped whenever its categories or rules change.
    pub version: i64,
    /// The one `apply_mapping` and the inspector use.
    pub is_active: bool,
}

/// `list_taxonomies` — active first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaxonomyList {
    pub taxonomies: Vec<TaxonomyRow>,
}

/// One taxonomy by id — `get_taxonomy`, `set_active_taxonomy`, `delete_taxonomy`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaxonomyArgs {
    pub taxonomy_id: i64,
}

/// One category of a taxonomy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CategoryRow {
    pub id: i64,
    /// What the row reads.
    pub label: String,
    /// The whole chain, `/`-separated: `Environment/Foliage/Trees`. Unique in its taxonomy.
    pub path: String,
}

/// One mapping rule: assets it matches are assigned its category.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RuleRow {
    pub id: i64,
    pub category_id: i64,
    pub category_path: String,
    /// exact_tag | alias | media_type | glob_path | regex | embedding_knn.
    pub match_type: String,
    pub pattern: String,
    /// Lower runs first; the first rule to match an asset claims it.
    pub priority: i64,
    pub enabled: bool,
}

/// `get_taxonomy` — one taxonomy with its categories (by path) and its rules (in the order they
/// run).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaxonomyDetail {
    pub taxonomy: TaxonomyRow,
    pub categories: Vec<CategoryRow>,
    pub rules: Vec<RuleRow>,
}

/// `create_taxonomy`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CreateTaxonomyArgs {
    /// 1–80 characters once trimmed.
    pub name: String,
    /// Make it the active one (default false).
    #[serde(default)]
    pub activate: bool,
}

/// `add_category`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AddCategoryArgs {
    pub taxonomy_id: i64,
    /// The category it nests under; absent: a top-level category.
    pub parent_id: Option<i64>,
    /// 1–80 characters once trimmed, with no `/`. Its path is the parent's path plus this.
    pub label: String,
}

/// `rename_category`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RenameCategoryArgs {
    pub category_id: i64,
    /// As `add_category`'s. The paths of everything under it follow.
    pub label: String,
}

/// One category by id — `delete_category`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CategoryArgs {
    pub category_id: i64,
}

/// `add_rule`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AddRuleArgs {
    pub taxonomy_id: i64,
    /// A category of that taxonomy.
    pub category_id: i64,
    /// exact_tag | alias | media_type | glob_path | regex | embedding_knn.
    pub match_type: String,
    pub pattern: String,
    /// Lower runs first (default 100).
    pub priority: Option<i64>,
}

/// One rule by id — `delete_rule`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RuleArgs {
    pub rule_id: i64,
}
