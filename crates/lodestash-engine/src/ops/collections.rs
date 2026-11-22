//! Collections (v2 P7 API plan, slice 2): `list_collections` — the one read both planes share —
//! and the person's create, rename and delete.
//!
//! A name is checked against the catalog before the write is queued, so a blank or taken name
//! answers its own status (`422`, `409`); the writer checks again in its turn, which is what
//! actually holds.

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::core_err;
use crate::writer::Op;
use crate::Engine;

/// How many members a collection's card previews.
const PREVIEW: usize = 5;

fn no_such_collection(id: i64) -> ApiError {
    ApiError::new(codes::NOT_FOUND, format!("no collection has id {id}"))
}

impl Engine {
    /// `list_collections` — the named collections plus the active project's staging tray,
    /// flagged so a client can render it apart (ADR-0010).
    pub(crate) fn collections(&self) -> Result<CollectionList, ApiError> {
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                self.collections_with(cat, |cat, ids| {
                    let rows =
                        crate::read_sql::rows(cat, ids, Some(&workspace)).map_err(core_err)?;
                    Ok(rows
                        .into_iter()
                        .map(|(id, r)| (id, (r.facts.media_type, r.facts.has_preview)))
                        .collect())
                })
            })
            .map_err(core_err)?
        })
    }

    /// `list_collections` as the snapshot answered it — the oracle (`tests_read_sql.rs`).
    #[cfg(test)]
    pub(crate) fn collections_snapshot(&self) -> Result<CollectionList, ApiError> {
        let lib = self
            .read()
            .map_err(|e| ApiError::new(codes::UNAVAILABLE, e.to_string()))?;
        self.with_reader(|cat| {
            self.collections_with(cat, |_, ids| {
                Ok(ids
                    .iter()
                    .filter_map(|&id| {
                        let (item, _) = lib.item(id)?;
                        Some((id, (item.media_type.clone(), item.has_preview)))
                    })
                    .collect())
            })
        })
    }

    /// The collections, each previewing its first members; `drawn` answers, for those members
    /// that are library rows, `(media type, has a stored preview)` — what their picture is.
    fn collections_with(
        &self,
        cat: &lodestash_core::catalog::CatalogReader,
        drawn: impl Fn(
            &lodestash_core::catalog::CatalogReader,
            &[i64],
        ) -> Result<std::collections::HashMap<i64, (String, bool)>, ApiError>,
    ) -> Result<CollectionList, ApiError> {
        {
            let preview = |id: i64| -> Result<(Vec<CollectionThumb>, usize), ApiError> {
                let members = cat.collection_members(id).map_err(core_err)?;
                let first: Vec<i64> = members.iter().copied().take(PREVIEW).collect();
                let drawn = drawn(cat, &first)?;
                // The name is the asset's (as a summary gives it), not the file's stem.
                let thumbs = cat
                    .asset_summaries_with_trash(&first)
                    .map_err(core_err)?
                    .into_iter()
                    .map(|row| CollectionThumb {
                        preview_url: drawn.get(&row.id).and_then(|(media, has_preview)| {
                            super::library::preview_url_of(row.id, media, *has_preview)
                        }),
                        id: row.id,
                        name: row.name,
                        media_type: row.media_type,
                    })
                    .collect();
                Ok((thumbs, members.len()))
            };
            let mut collections = Vec::new();
            for row in cat.list_collections().map_err(core_err)? {
                collections.push(CollectionCard {
                    preview: preview(row.id)?.0,
                    id: row.id,
                    name: row.name,
                    is_staging: false,
                    asset_count: row.asset_count,
                });
            }
            if let Some(tray) = cat.active_staging_tray_id().map_err(core_err)? {
                let (preview, count) = preview(tray)?;
                collections.push(CollectionCard {
                    id: tray,
                    name: "Staging".into(),
                    is_staging: true,
                    asset_count: count as i64,
                    preview,
                });
            }
            Ok(CollectionList { collections })
        }
    }

    /// `create_collection` — undoable; answers the collection it made.
    pub(crate) fn create_collection(&self, name: &str) -> Result<CollectionCreated, ApiError> {
        let name = self.with_reader(|cat| cat.collection_name(name, None).map_err(core_err))?;
        let w = self.person(
            Op::CreateCollection { name: name.clone() },
            ("write_failed", "The collection was not created."),
        )?;
        let id = self
            .with_reader(|cat| cat.collection_id_by_name(&name).map_err(core_err))?
            .ok_or_else(|| {
                ApiError::new(
                    codes::CONFLICT,
                    format!("the collection {name:?} was removed as it was created"),
                )
            })?;
        Ok(CollectionCreated {
            op_id: w.op_id,
            changed: w.changed,
            gen: w.gen,
            id,
            name,
        })
    }

    /// The collection `id`, as one the person may rename or delete: it exists and is not a tray.
    fn own_collection(&self, id: i64, verb: &str) -> Result<(), ApiError> {
        match self.with_reader(|cat| cat.collection_is_staging(id).map_err(core_err))? {
            None => Err(no_such_collection(id)),
            Some(true) => Err(ApiError::new(
                codes::INVALID,
                format!("the staging tray cannot be {verb}"),
            )),
            Some(false) => Ok(()),
        }
    }

    /// `rename_collection`.
    pub(crate) fn rename_collection(
        &self,
        args: RenameCollectionArgs,
    ) -> Result<WriteAnswer, ApiError> {
        let id = args.collection_id;
        self.own_collection(id, "renamed")?;
        let name =
            self.with_reader(|cat| cat.collection_name(&args.name, Some(id)).map_err(core_err))?;
        self.person(
            Op::RenameCollection { id, name },
            ("write_failed", "The collection was not renamed."),
        )
    }

    /// `delete_collection` — memberships go with it; no asset is touched.
    pub(crate) fn delete_collection(&self, id: i64) -> Result<WriteAnswer, ApiError> {
        self.own_collection(id, "deleted")?;
        self.person(
            Op::DeleteCollection { id },
            ("write_failed", "The collection was not deleted."),
        )
    }
}
