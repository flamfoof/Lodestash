//! Traits and Mapping (v2 P7 API plan, slice 6a; UI-SPEC §9) — `Ui` audience.
//!
//! Each write is checked against the catalog before it is queued, so the thing it names not
//! existing is `404` and a value that breaks a rule is `422` — the writer's own error is one
//! string. A category's path is composed here from its parent's, never taken from the client:
//! the mapping engine matches on it.

use lodestash_core::catalog::{CatalogReader, MAPPING_MATCH_TYPES};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::core_err;
use crate::writer::Op;
use crate::Engine;

/// The longest a taxonomy's name or a category's label may be, in characters.
const NAME_MAX: usize = 80;

fn not_found(what: &str, id: i64) -> ApiError {
    ApiError::new(codes::NOT_FOUND, format!("no {what} has id {id}"))
}

fn unprocessable(message: impl Into<String>) -> ApiError {
    ApiError::new(codes::INVALID, message)
}

/// `text` as a name: trimmed, 1–80 characters.
fn name(what: &str, text: &str) -> Result<String, ApiError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > NAME_MAX {
        return Err(unprocessable(format!(
            "{what} needs a name of 1 to {NAME_MAX} characters"
        )));
    }
    Ok(text.to_string())
}

/// A category label: a name with no `/` — the path separator.
fn label(text: &str) -> Result<String, ApiError> {
    let text = name("a category", text)?;
    if text.contains('/') {
        return Err(unprocessable(
            "a category's label cannot contain `/` — nest it under a parent instead",
        ));
    }
    Ok(text)
}

/// The scope the UI names (`model`, `sound`, `image`, `any`) as the catalog stores it.
fn scope_code(scope: Option<&str>) -> Result<Option<String>, ApiError> {
    Ok(match scope.map(str::trim) {
        None | Some("" | "any") => None,
        Some("model") => Some("model_3d".into()),
        Some("sound") => Some("audio".into()),
        Some("image") => Some("image".into()),
        Some(other) => {
            return Err(unprocessable(format!(
                "unknown scope {other:?} — any, model, sound or image"
            )))
        }
    })
}

/// The taxonomy holding category `id`, with that category's label and path.
fn category(cat: &CatalogReader, id: i64) -> Result<(i64, String, String), ApiError> {
    for t in cat.list_taxonomies().map_err(core_err)? {
        if let Some((_, label, path)) = cat
            .list_categories(t.id)
            .map_err(core_err)?
            .into_iter()
            .find(|c| c.0 == id)
        {
            return Ok((t.id, label, path));
        }
    }
    Err(not_found("category", id))
}

fn taxonomy(cat: &CatalogReader, id: i64) -> Result<TaxonomyRow, ApiError> {
    cat.list_taxonomies()
        .map_err(core_err)?
        .into_iter()
        .find(|t| t.id == id)
        .map(|t| TaxonomyRow {
            id: t.id,
            name: t.name,
            version: t.version,
            is_active: t.is_active,
        })
        .ok_or_else(|| not_found("taxonomy", id))
}

impl Engine {
    // -----------------------------------------------------------------------------------------
    // Traits

    /// `upsert_trait`.
    pub(crate) fn upsert_trait(&self, args: UpsertTraitArgs) -> Result<WriteAnswer, ApiError> {
        if args.value.trim().is_empty() {
            return Err(unprocessable("a trait needs a name"));
        }
        let namespace = args.namespace.trim();
        self.person(
            Op::UpsertTrait {
                namespace: if namespace.is_empty() {
                    "free".into()
                } else {
                    namespace.to_string()
                },
                value: args.value.trim().to_string(),
                scope: scope_code(args.scope.as_deref())?,
                usage_note: args.usage.filter(|u| !u.trim().is_empty()),
                teach: args.teach,
            },
            ("write_failed", "The trait was not saved."),
        )
    }

    /// The trait `id` as the vocabulary holds it: its colour and icon. `404` for an id that is
    /// not a trait (a plain tag included — promote it first).
    fn trait_style(&self, id: i64) -> Result<(Option<String>, Option<String>), ApiError> {
        self.with_reader(|cat| cat.list_vocabulary().map_err(core_err))?
            .into_iter()
            .find(|t| t.id == id && t.is_trait)
            .map(|t| (t.color, t.icon))
            .ok_or_else(|| not_found("trait", id))
    }

    /// `demote_trait` — back to a plain tag; every assignment on an asset is kept.
    pub(crate) fn demote_trait(&self, id: i64) -> Result<WriteAnswer, ApiError> {
        self.trait_style(id)?;
        self.person(
            Op::UnpromoteTrait { tag_id: id },
            ("write_failed", "The trait was not changed."),
        )
    }

    /// `update_trait` — teaching, colour, icon: only what the input names.
    pub(crate) fn update_trait(&self, args: UpdateTraitArgs) -> Result<WriteAnswer, ApiError> {
        let id = args.trait_id;
        let (color, icon) = self.trait_style(id)?;
        let mut last = None;
        if let Some(teach) = args.teach {
            last = Some(self.person(
                Op::SetTraitTeach { tag_id: id, teach },
                ("write_failed", "The trait was not changed."),
            )?);
        }
        if args.color.is_some() || args.icon.is_some() {
            // `""` clears; absent keeps what is stored — the writer sets both together.
            let merged = |given: Option<String>, stored: Option<String>| match given {
                None => stored,
                Some(v) if v.trim().is_empty() => None,
                Some(v) => Some(v.trim().to_string()),
            };
            last = Some(self.person(
                Op::SetTraitStyle {
                    tag_id: id,
                    color: merged(args.color, color),
                    icon: merged(args.icon, icon),
                },
                (codes::INVALID, "The trait's style was not saved."),
            )?);
        }
        Ok(last.unwrap_or(WriteAnswer {
            op_id: None,
            changed: 0,
            gen: self.catalog_generation(),
        }))
    }

    // -----------------------------------------------------------------------------------------
    // The mapping library

    /// `apply_mapping` — the run, and what it did (UI-SPEC §9.2's toast).
    pub(crate) fn apply_mapping_counted(
        &self,
        caller: &lodestash_protocol::Caller,
        taxonomy_id: i64,
    ) -> Result<MappingApplied, ApiError> {
        let r = self.write_as(
            caller,
            Op::ApplyMapping { taxonomy_id },
            ("write_failed", "The mapping run failed."),
        )?;
        let count = |key: &str| {
            r.report
                .as_ref()
                .and_then(|v| v.get(key))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize
        };
        Ok(MappingApplied {
            op_id: r.op_id,
            changed: r.changed,
            gen: self.catalog_generation(),
            assigned: r.changed,
            pinned_kept: count("pinned_kept"),
            unassigned: count("unassigned"),
            rules_applied: count("rules_applied"),
            rules_skipped: count("rules_skipped"),
        })
    }

    /// `list_taxonomies`.
    pub(crate) fn taxonomies(&self) -> Result<TaxonomyList, ApiError> {
        let mut rows: Vec<TaxonomyRow> = self
            .with_reader(|cat| cat.list_taxonomies().map_err(core_err))?
            .into_iter()
            .map(|t| TaxonomyRow {
                id: t.id,
                name: t.name,
                version: t.version,
                is_active: t.is_active,
            })
            .collect();
        rows.sort_by_key(|t| (!t.is_active, t.name.to_lowercase(), t.id));
        Ok(TaxonomyList { taxonomies: rows })
    }

    /// `get_taxonomy`.
    pub(crate) fn taxonomy_detail(&self, id: i64) -> Result<TaxonomyDetail, ApiError> {
        self.with_reader(|cat| {
            Ok(TaxonomyDetail {
                taxonomy: taxonomy(cat, id)?,
                categories: cat
                    .list_categories(id)
                    .map_err(core_err)?
                    .into_iter()
                    .map(|(id, label, path)| CategoryRow { id, label, path })
                    .collect(),
                rules: cat
                    .list_rules(id)
                    .map_err(core_err)?
                    .into_iter()
                    .map(
                        |(
                            id,
                            category_id,
                            category_path,
                            match_type,
                            pattern,
                            priority,
                            enabled,
                        )| {
                            RuleRow {
                                id,
                                category_id,
                                category_path,
                                match_type,
                                pattern,
                                priority,
                                enabled,
                            }
                        },
                    )
                    .collect(),
            })
        })
    }

    /// `create_taxonomy`.
    pub(crate) fn create_taxonomy(
        &self,
        args: CreateTaxonomyArgs,
    ) -> Result<WriteAnswer, ApiError> {
        let name = name("a taxonomy", &args.name)?;
        let taken = self.with_reader(|cat| {
            Ok(cat
                .list_taxonomies()
                .map_err(core_err)?
                .iter()
                .any(|t| t.name.eq_ignore_ascii_case(&name)))
        })?;
        if taken {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!("a taxonomy is already called {name:?}"),
            ));
        }
        self.person(
            Op::CreateTaxonomy {
                name,
                activate: args.activate,
            },
            ("write_failed", "The taxonomy was not created."),
        )
    }

    /// `set_active_taxonomy`.
    pub(crate) fn activate_taxonomy(&self, id: i64) -> Result<WriteAnswer, ApiError> {
        self.with_reader(|cat| taxonomy(cat, id))?;
        self.person(
            Op::SetActiveTaxonomy { id },
            ("write_failed", "The active taxonomy was not changed."),
        )
    }

    /// `delete_taxonomy` — with its categories, rules and the assignments they made.
    pub(crate) fn delete_taxonomy(&self, id: i64) -> Result<WriteAnswer, ApiError> {
        self.with_reader(|cat| taxonomy(cat, id))?;
        self.person(
            Op::DeleteTaxonomy { id },
            ("write_failed", "The taxonomy was not deleted."),
        )
    }

    /// `add_category` — its path is its parent's plus its label.
    pub(crate) fn add_category(&self, args: AddCategoryArgs) -> Result<WriteAnswer, ApiError> {
        let label = label(&args.label)?;
        let (taxonomy_id, parent_id) = (args.taxonomy_id, args.parent_id);
        let path = self.with_reader(|cat| {
            taxonomy(cat, taxonomy_id)?;
            let path = match parent_id {
                None => label.clone(),
                Some(parent) => {
                    let (owner, _, parent_path) = category(cat, parent)?;
                    if owner != taxonomy_id {
                        return Err(unprocessable(format!(
                            "category {parent} belongs to another taxonomy"
                        )));
                    }
                    format!("{parent_path}/{label}")
                }
            };
            let taken = cat
                .list_categories(taxonomy_id)
                .map_err(core_err)?
                .iter()
                .any(|c| c.2.eq_ignore_ascii_case(&path));
            if taken {
                return Err(ApiError::new(
                    codes::CONFLICT,
                    format!("this taxonomy already has a category at {path:?}"),
                ));
            }
            Ok(path)
        })?;
        self.person(
            Op::AddCategory {
                taxonomy_id,
                parent_id,
                pref_label: label,
                path,
            },
            ("write_failed", "The category was not added."),
        )
    }

    /// `rename_category`.
    pub(crate) fn rename_category(
        &self,
        args: RenameCategoryArgs,
    ) -> Result<WriteAnswer, ApiError> {
        let label = label(&args.label)?;
        self.with_reader(|cat| category(cat, args.category_id))?;
        self.person(
            Op::RenameCategory {
                id: args.category_id,
                label,
            },
            (codes::CONFLICT, "The category was not renamed."),
        )
    }

    /// `delete_category` — with everything under it.
    pub(crate) fn delete_category(&self, id: i64) -> Result<WriteAnswer, ApiError> {
        self.with_reader(|cat| category(cat, id))?;
        self.person(
            Op::DeleteCategory { id },
            ("write_failed", "The category was not deleted."),
        )
    }

    /// `add_rule`.
    pub(crate) fn add_rule(&self, args: AddRuleArgs) -> Result<WriteAnswer, ApiError> {
        if !MAPPING_MATCH_TYPES.contains(&args.match_type.as_str()) {
            return Err(unprocessable(format!(
                "unknown match type {:?} — {}",
                args.match_type,
                MAPPING_MATCH_TYPES.join(", ")
            )));
        }
        let pattern = args.pattern.trim().to_string();
        if pattern.is_empty() {
            return Err(unprocessable("a rule needs a pattern"));
        }
        // An `exact_tag` pattern is the tag's stored name, namespace included (ENGINE-API §2):
        // a bare value is given its namespace here, so the rule matches what it names.
        let pattern = self.with_reader(|cat| {
            taxonomy(cat, args.taxonomy_id)?;
            let (owner, _, _) = category(cat, args.category_id)?;
            if owner != args.taxonomy_id {
                return Err(unprocessable(format!(
                    "category {} belongs to another taxonomy",
                    args.category_id
                )));
            }
            if args.match_type == "exact_tag" {
                return cat.exact_tag_pattern(&pattern).map_err(core_err);
            }
            Ok(pattern)
        })?;
        self.person(
            Op::AddRule {
                taxonomy_id: args.taxonomy_id,
                category_id: args.category_id,
                match_type: args.match_type,
                pattern,
                priority: args.priority.unwrap_or(100),
            },
            ("write_failed", "The rule was not added."),
        )
    }

    /// `delete_rule`.
    pub(crate) fn delete_rule(&self, id: i64) -> Result<WriteAnswer, ApiError> {
        self.with_reader(|cat| {
            for t in cat.list_taxonomies().map_err(core_err)? {
                if cat
                    .list_rules(t.id)
                    .map_err(core_err)?
                    .iter()
                    .any(|r| r.0 == id)
                {
                    return Ok(());
                }
            }
            Err(not_found("rule", id))
        })?;
        self.person(
            Op::DeleteRule { rule_id: id },
            ("write_failed", "The rule was not deleted."),
        )
    }
}
