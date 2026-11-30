//! Discovery, selection and detail (ENGINE-API §2, §8.1, v1 plan S12): search, the library walk
//! and its cursors, reads by id, and the summaries every one of them answers with.
//!
//! Validation is strict on purpose — a misspelled media type, a negative id or a limit of 5,000 is
//! an `invalid_argument`, never a silently widened or silently empty result an agent would then
//! report as "the library has none".

use std::path::{Path, PathBuf};

use lodestash_core::catalog::{AssetScope, AssetSummaryRow, CatalogReader, TagState};
use lodestash_protocol::dto::{
    GetAssetsArgs, ListAssetsArgs, ListLibrariesArgs, ProjectInfo, ProjectList, SearchArgs,
    TagCount, TagList,
};
use lodestash_protocol::{ApiError, Caller};
use serde_json::{json, Value};

use super::{core_err, invalid, refusal};
use crate::Engine;

/// Default and maximum page sizes for walks and library listings.
pub const DEFAULT_PAGE: usize = 25;
pub const MAX_PAGE: usize = 200;
/// Most ids one `get_assets` call may name.
pub const MAX_READ: usize = 100;

const STATUSES: &[&str] = &["discovered", "indexed", "identified", "confirmed"];

fn cursor(message: &str) -> ApiError {
    ApiError::new("invalid_cursor", message)
}

fn positive(name: &str, id: Option<i64>) -> Result<Option<i64>, ApiError> {
    match id {
        Some(v) if v <= 0 => Err(invalid(format!("{name} must be a positive id, not {v}"))),
        other => Ok(other),
    }
}

fn page_limit(limit: Option<usize>) -> Result<usize, ApiError> {
    match limit {
        None => Ok(DEFAULT_PAGE),
        Some(n) if (1..=MAX_PAGE).contains(&n) => Ok(n),
        Some(n) => Err(invalid(format!(
            "limit must be between 1 and {MAX_PAGE}, not {n}"
        ))),
    }
}

fn digest16(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..16].to_string()
}

/// The scope fields a request names, before they are checked.
#[derive(Default)]
pub(crate) struct ScopeArgs<'a> {
    pub source_id: Option<i64>,
    pub package_id: Option<i64>,
    pub media_type: Option<&'a str>,
    pub status: Option<&'a str>,
    pub tag_state: Option<&'a str>,
    pub tags: &'a [String],
}

/// Validate every scope field against the catalog and build the scope.
pub(crate) fn build_scope(cat: &CatalogReader, s: &ScopeArgs<'_>) -> Result<AssetScope, ApiError> {
    let source_id = positive("source_id", s.source_id)?;
    let package_id = positive("package_id", s.package_id)?;
    if let Some(source) = source_id {
        if !cat.source_exists(source).map_err(core_err)? {
            return Err(invalid(format!("no library has id {source}")));
        }
    }
    if let Some(package) = package_id {
        match (cat.package_source_id(package).map_err(core_err)?, source_id) {
            (None, _) => return Err(invalid(format!("no package has id {package}"))),
            (Some(owner), Some(source)) if owner != source => {
                return Err(invalid(format!(
                    "package {package} is not in library {source}"
                )));
            }
            _ => {}
        }
    }
    if let Some(code) = s.media_type {
        if cat.media_type_id(code).map_err(core_err)?.is_none() {
            return Err(invalid(format!(
                "unknown media_type {code:?} — one of model_3d, texture, audio, image, sprite, \
                 material, font"
            )));
        }
    }
    if let Some(status) = s.status {
        if !STATUSES.contains(&status) {
            return Err(invalid(format!(
                "unknown status {status:?} — one of {}",
                STATUSES.join(", ")
            )));
        }
    }
    let tag_state = match s.tag_state {
        None => TagState::Any,
        Some(t) => TagState::parse(t)
            .ok_or_else(|| invalid(format!("unknown tag_state {t:?} — any, tagged or untagged")))?,
    };
    let mut pairs = Vec::with_capacity(s.tags.len());
    for tag in s.tags {
        let (namespace, value) = tag
            .split_once(':')
            .ok_or_else(|| invalid(format!("tag {tag:?} is not namespace:value")))?;
        if lodestash_core::catalog::normalize_tag(namespace, value).is_none()
            || namespace.trim().is_empty()
        {
            return Err(invalid(format!("tag {tag:?} is not namespace:value")));
        }
        pairs.push((namespace.to_string(), value.to_string()));
    }
    Ok(AssetScope {
        source_id,
        package_id,
        media_type: s.media_type.map(str::to_string),
        status: s.status.map(str::to_string),
        tag_state,
        tags: pairs,
    })
}

/// ENGINE-API §3 `AssetSummary` — the shape the import queue hands the Unity plugin, and the base
/// of every other summary.
pub(crate) fn summary_json(r: &AssetSummaryRow) -> Value {
    json!({
        "id": r.id,
        "uuid": r.uuid,
        "name": r.name,
        "media_type": r.media_type,
        "format": r.format,
        "status": r.status,
        "package": r.package_id.map(|id| json!({ "id": id, "name": r.package_name })),
        "tags": r.tags.iter().map(|t| json!({
            "namespace": t.namespace,
            "value": t.value,
            "confidence": t.confidence,
        })).collect::<Vec<_>>(),
        "preview_url": format!("/v1/assets/{}/preview", r.id),
        "file_url": format!("/v1/assets/{}/file", r.id),
    })
}

/// ENGINE-API §3 `Package`. `pipeline: null` is "could not tell", not Built-in.
pub(crate) fn package_json(p: &lodestash_core::catalog::PackageListing) -> Value {
    json!({
        "id": p.id,
        "name": p.name,
        "publisher": p.publisher,
        "category": p.category,
        "asset_count": p.asset_count,
        "unpacked_at": p.unpacked_at,
        "version": p.version,
        "license": p.license,
        "license_url": p.license_url,
        "attribution": p.attribution,
        "pipeline": p.pipeline,
    })
}

/// Where an asset's bytes live: an on-disk source file, or a payload extracted into the workspace.
pub(crate) fn source_path(workspace: &Path, row: &AssetSummaryRow) -> Option<PathBuf> {
    if let Some(p) = &row.disk_path {
        return Some(PathBuf::from(p));
    }
    row.workspace_rel.as_ref().map(|rel| workspace.join(rel))
}

impl Engine {
    /// An asset summary as the agent operations answer it: the §3 shape plus the §8.1 additions —
    /// which library and pack it is in, a resource reference for the file, and whether the file
    /// can be had right now *by this caller*.
    pub(crate) fn summary(&self, released: bool, r: &AssetSummaryRow) -> Value {
        let mut v = summary_json(r);
        v["source_id"] = json!(r.source_id);
        v["package_id"] = json!(r.package_id);
        v["file_resource_uri"] = json!(format!("asset://{}/file", r.id));
        v["file_availability"] = json!(self.file_availability(released, r));
        v
    }

    /// `available`, `in_pack`, `missing` or `denied` (ENGINE-API §8.1). Policy first: with bytes
    /// not released the file is `denied` wherever it is.
    fn file_availability(&self, released: bool, r: &AssetSummaryRow) -> &'static str {
        if !released {
            return "denied";
        }
        if r.package_id.is_some() && r.workspace_rel.is_none() {
            return "in_pack";
        }
        match source_path(&self.config().workspace_dir, r) {
            Some(p) if p.is_file() => "available",
            _ => "missing",
        }
    }

    fn summaries(&self, caller: &Caller, rows: &[AssetSummaryRow]) -> Vec<Value> {
        rows.iter()
            .map(|r| self.summary(self.agent_bytes(caller, &r.media_type).is_ok(), r))
            .collect()
    }

    /// `search_assets` / `semantic_search` — with the §8.1 scope applied before ranking; the
    /// historical default (50) and cap (500).
    pub(crate) fn search(
        &self,
        caller: &Caller,
        args: &SearchArgs,
        semantic: bool,
    ) -> Result<Value, ApiError> {
        let limit = args.limit.unwrap_or(50).clamp(1, 500);
        let tags = args.tags.clone().unwrap_or_default();
        let scope = self.with_reader(|cat| {
            build_scope(
                cat,
                &ScopeArgs {
                    source_id: args.source_id,
                    package_id: args.package_id,
                    media_type: args.media_type.as_deref(),
                    tags: &tags,
                    ..Default::default()
                },
            )
        })?;
        if semantic {
            let (rows, matches) = self.semantic_rows(&args.query, limit, &scope)?;
            let results: Vec<Value> = self
                .summaries(caller, &rows)
                .into_iter()
                .zip(&rows)
                .map(|(mut v, r)| {
                    // Each result's share of the best result's fused score (ADR-0037).
                    v["match"] = json!(matches.get(&r.id).copied().unwrap_or(0.0));
                    v
                })
                .collect();
            return Ok(json!({ "results": results }));
        }
        let rows = self.with_reader(|cat| {
            let ids = match cat
                .search_assets_scoped(&args.query, &scope, limit)
                .map_err(core_err)?
            {
                Some(ids) => ids,
                // An empty or punctuation-only query: the most recent assets, so a client
                // that just connected sees the library rather than nothing.
                None => cat
                    .recent_scoped_asset_ids(&scope, limit)
                    .map_err(core_err)?,
            };
            cat.asset_summaries(&ids).map_err(core_err)
        })?;
        Ok(json!({ "results": self.summaries(caller, &rows) }))
    }

    /// The hybrid search (BM25 + per-space KNN, RRF) the desktop grid runs, scoped before it
    /// ranks, with each result's match — its fused score as a share of the first's (ADR-0037).
    /// Each space is held to its floor (ADR-0038), so nothing close is an empty answer.
    /// `ai_unavailable` when no embedder can encode the query.
    fn semantic_rows(
        &self,
        query: &str,
        limit: usize,
        scope: &AssetScope,
    ) -> Result<(Vec<AssetSummaryRow>, std::collections::HashMap<i64, f32>), ApiError> {
        let spaces = self.embed_query(query);
        if spaces.is_empty() {
            return Err(refusal(
                "ai_unavailable",
                "No embedding model is loaded.",
                "Download the AI models in Settings, then retry.",
            ));
        }
        self.with_reader(|cat| {
            let fused = cat
                .hybrid_search_scoped_scored(
                    query,
                    &crate::appraise::floored_spaces(&spaces),
                    scope,
                    limit,
                )
                .map_err(core_err)?;
            let best = fused.first().map_or(0.0, |&(_, s)| s);
            let matches = fused
                .iter()
                .map(|&(id, s)| (id, lodestash_core::fusion::relative_match(s, best)))
                .collect();
            let ids: Vec<i64> = fused.into_iter().map(|(id, _)| id).collect();
            Ok((cat.asset_summaries(&ids).map_err(core_err)?, matches))
        })
    }

    /// `list_libraries` — libraries in id order, paged.
    pub(crate) fn libraries(&self, req: &ListLibrariesArgs) -> Result<Value, ApiError> {
        let limit = page_limit(req.limit)?;
        self.with_reader(|cat| {
            let catalog_id = cat.catalog_id().map_err(core_err)?;
            let after = match &req.cursor {
                None => 0,
                Some(c) => {
                    let parts: Vec<&str> = c.split('.').collect();
                    match parts.as_slice() {
                        ["l1", last, cat_id] if *cat_id == catalog_id => last
                            .parse::<i64>()
                            .ok()
                            .filter(|v| *v >= 0)
                            .ok_or_else(|| cursor("the cursor is malformed"))?,
                        ["l1", _, _] => {
                            return Err(cursor("the cursor belongs to another catalog"))
                        }
                        _ => return Err(cursor("the cursor is malformed")),
                    }
                }
            };
            let mut rows = cat.libraries_page(after, limit + 1).map_err(core_err)?;
            let next = (rows.len() > limit).then(|| {
                rows.truncate(limit);
                format!("l1.{}.{catalog_id}", rows.last().map_or(after, |r| r.id))
            });
            Ok(json!({ "libraries": rows, "next_cursor": next }))
        })
    }

    /// `list_assets` — an ordered keyset walk of one library, or a random sample of it.
    ///
    /// The ordered cursor carries its version, the last id returned, the upper id the walk
    /// captured, the catalog's identity and a digest of the filters, so a cursor from another
    /// catalog, scope or selection is refused rather than quietly walking something else.
    pub(crate) fn walk(&self, caller: &Caller, req: &ListAssetsArgs) -> Result<Value, ApiError> {
        let limit = page_limit(req.limit)?;
        let random = match req.selection.as_deref() {
            None | Some("ordered") => false,
            Some("random") => true,
            Some(other) => {
                return Err(invalid(format!(
                    "unknown selection {other:?} — ordered or random"
                )))
            }
        };
        let (rows, next, upper) = self.with_reader(|cat| {
            let scope = build_scope(
                cat,
                &ScopeArgs {
                    source_id: Some(req.source_id),
                    package_id: req.package_id,
                    media_type: req.media_type.as_deref(),
                    status: req.status.as_deref(),
                    tag_state: req.tag_state.as_deref(),
                    tags: &[],
                },
            )?;
            if random {
                if req.cursor.is_some() {
                    return Err(cursor(
                        "a random selection has no pages — each request is a fresh sample",
                    ));
                }
                let ids = cat.sample_asset_ids(&scope, limit).map_err(core_err)?;
                return Ok((cat.asset_summaries(&ids).map_err(core_err)?, None, None));
            }
            let catalog_id = cat.catalog_id().map_err(core_err)?;
            let signature = digest16(&scope.signature());
            let (after, upper) = match &req.cursor {
                None => (0, cat.max_asset_id().map_err(core_err)?),
                Some(c) => {
                    let parts: Vec<&str> = c.split('.').collect();
                    let ["w1", last, upper, cat_id, sig] = parts.as_slice() else {
                        return Err(cursor("the cursor is malformed"));
                    };
                    if *cat_id != catalog_id {
                        return Err(cursor("the cursor belongs to another catalog"));
                    }
                    if *sig != signature {
                        return Err(cursor(
                            "the cursor was issued for different filters — start a new walk",
                        ));
                    }
                    match (last.parse::<i64>(), upper.parse::<i64>()) {
                        (Ok(l), Ok(u)) if l >= 0 && u >= l => (l, u),
                        _ => return Err(cursor("the cursor is malformed")),
                    }
                }
            };
            let mut ids = cat
                .browse_asset_ids(&scope, after, upper, limit + 1)
                .map_err(core_err)?;
            let next = (ids.len() > limit).then(|| {
                ids.truncate(limit);
                format!(
                    "w1.{}.{upper}.{catalog_id}.{signature}",
                    ids.last().copied().unwrap_or(after)
                )
            });
            Ok((
                cat.asset_summaries(&ids).map_err(core_err)?,
                next,
                Some(upper),
            ))
        })?;
        Ok(json!({
            "assets": self.summaries(caller, &rows),
            "next_cursor": next,
            "selection": if random { "random" } else { "ordered" },
            "upper_id": upper,
        }))
    }

    /// One asset's row, or `None`.
    pub(crate) fn asset_row(&self, id: i64) -> Result<Option<AssetSummaryRow>, ApiError> {
        self.with_reader(|cat| {
            Ok(cat
                .asset_summaries(&[id])
                .map_err(core_err)?
                .into_iter()
                .next())
        })
    }

    /// ENGINE-API §3 asset detail, carrying each tag's provenance and the `annotation_revision` a
    /// `write_tags` item must name. `None` for an asset that does not exist.
    pub(crate) fn asset_detail(&self, caller: &Caller, id: i64) -> Result<Option<Value>, ApiError> {
        self.with_reader(|cat| {
            let Some(row) = cat
                .asset_summaries(&[id])
                .map_err(core_err)?
                .into_iter()
                .next()
            else {
                return Ok(None);
            };
            // The same closure an export with dependencies copies, the asset itself removed.
            let mut deps = cat.dependency_closure(&[id]).unwrap_or_default();
            deps.retain(|&d| d != id);
            let released = self.agent_bytes(caller, &row.media_type).is_ok();
            let mut body = self.summary(released, &row);
            body["size_bytes"] = json!(row.size_bytes);
            body["stats"] = json!({
                "tris": row.metrics.tri_count, "width_px": row.metrics.width_px,
                "height_px": row.metrics.height_px, "duration_ms": row.metrics.duration_ms,
            });
            body["dependencies"] = json!({ "count": deps.len(), "asset_ids": deps });
            let annotation = cat.annotation_revision(id).map_err(core_err)?;
            body["analysis_revision"] = json!(cat.analysis_revision(id).map_err(core_err)?);
            body["description"] = json!(cat.asset_description(id).map_err(core_err)?);
            body["tag_provenance"] =
                serde_json::to_value(cat.asset_tag_rows(id).map_err(core_err)?)
                    .map_err(|e| core_err(e.into()))?;
            // The review decisions kept for it (M42), each saying whether it still describes the
            // asset's assignments — a stale decision is history, not a claim about now.
            body["tag_reviews"] = cat
                .tag_reviews(id)
                .map_err(core_err)?
                .into_iter()
                .map(|r| {
                    json!({
                        "operation_id": r.op_id,
                        "reviewer": r.reviewer,
                        "namespace": r.namespace,
                        "value": r.value,
                        "source": r.source,
                        "action": r.action,
                        "reason": r.reason,
                        "reviewed_revision": r.reviewed_revision,
                        "reviewed_at": r.created_at,
                        "matches_current_revision": r.reviewed_revision == annotation,
                    })
                })
                .collect();
            body["annotation_revision"] = json!(annotation);
            Ok(Some(body))
        })
    }

    /// `get_assets` — full detail for 1–100 named assets, in the order asked, with the ones that
    /// cannot be returned listed separately. An asset outside `source_id` is reported like one
    /// that does not exist: a scoped read must not become a way to learn what another library
    /// holds.
    pub(crate) fn read_assets(
        &self,
        caller: &Caller,
        req: &GetAssetsArgs,
    ) -> Result<Value, ApiError> {
        if req.asset_ids.is_empty() || req.asset_ids.len() > MAX_READ {
            return Err(invalid(format!(
                "asset_ids must name 1 to {MAX_READ} assets, not {}",
                req.asset_ids.len()
            )));
        }
        let mut seen = std::collections::HashSet::new();
        for &id in &req.asset_ids {
            positive("asset_ids", Some(id))?;
            if !seen.insert(id) {
                return Err(invalid(format!("asset {id} is named twice")));
            }
        }
        let source_id = positive("source_id", req.source_id)?;
        let mut assets = Vec::new();
        let mut unavailable = Vec::new();
        for &id in &req.asset_ids {
            let in_scope = match (self.asset_row(id)?, source_id) {
                (Some(row), Some(source)) => row.source_id == source,
                (Some(_), None) => true,
                (None, _) => false,
            };
            match in_scope
                .then(|| self.asset_detail(caller, id))
                .transpose()?
            {
                Some(Some(detail)) => assets.push(detail),
                _ => unavailable.push(json!({ "id": id, "code": "asset_not_found" })),
            }
        }
        Ok(json!({ "assets": assets, "unavailable": unavailable }))
    }

    /// "More like this": cosine KNN in the asset's own embedding space, the asset itself dropped.
    /// Empty when it has no embedding yet — an un-encoded library is not an error.
    pub(crate) fn similar(
        &self,
        caller: &Caller,
        id: i64,
        limit: usize,
    ) -> Result<Value, ApiError> {
        let rows = self.with_reader(|cat| {
            let Some((model_id, query)) = cat.embedding_of(id).map_err(core_err)? else {
                return Ok(Vec::new());
            };
            // Scored over the assets eligible *now* — a trashed asset must not spend a slot.
            let snapshot = cat.embedding_snapshot(&model_id).map_err(core_err)?;
            let eligible = cat.eligible_for_search(None).map_err(core_err)?;
            let ids: Vec<i64> = snapshot
                .index
                .knn_eligible(&query, limit + 1, &eligible)
                .into_iter()
                .map(|(id, _)| id)
                .filter(|&other| other != id)
                .take(limit)
                .collect();
            cat.asset_summaries(&ids).map_err(core_err)
        })?;
        Ok(json!({ "results": self.summaries(caller, &rows) }))
    }

    /// `list_tags` — the vocabulary with usage counts, most-used first.
    pub(crate) fn tag_list(&self, prefix: &str, limit: usize) -> Result<TagList, ApiError> {
        let rows = self.with_reader(|cat| cat.tag_usage(limit).map_err(core_err))?;
        let tags = rows
            .into_iter()
            .filter(|(ns, v, _)| {
                prefix.is_empty() || ns.starts_with(prefix) || v.starts_with(prefix)
            })
            .map(|(namespace, value, count)| TagCount {
                namespace,
                value,
                count,
            })
            .collect();
        Ok(TagList { tags })
    }

    /// `suggest_tags` — the asset's current tags with confidences (`[]` for an untagged asset).
    pub(crate) fn suggested_tags(&self, id: i64) -> Result<Value, ApiError> {
        let tags = self.with_reader(|cat| cat.tags_for_asset(id).map_err(core_err))?;
        let tags: Vec<Value> = tags
            .into_iter()
            .map(|t| json!({ "namespace": t.namespace, "value": t.value, "confidence": t.confidence }))
            .collect();
        Ok(json!({ "tags": tags }))
    }

    /// `list_packages` (ENGINE-API §3 `Package`).
    pub(crate) fn packages(&self) -> Result<Value, ApiError> {
        let rows = self.with_reader(|cat| cat.list_packages().map_err(core_err))?;
        Ok(json!({ "packages": rows.iter().map(package_json).collect::<Vec<_>>() }))
    }

    /// `list_projects` — registered editors, active first.
    pub(crate) fn projects(&self) -> Result<ProjectList, ApiError> {
        let (rows, counts) = self.with_reader(|cat| {
            Ok((
                cat.list_projects().map_err(core_err)?,
                cat.project_counts().map_err(core_err)?,
            ))
        })?;
        let count = |id: i64| {
            let (staged, imported) = counts.get(&id).copied().unwrap_or_default();
            (staged.max(0) as usize, imported.max(0) as usize)
        };
        Ok(ProjectList {
            projects: rows
                .into_iter()
                .map(|p| ProjectInfo {
                    staged: count(p.id).0,
                    imported: count(p.id).1,
                    id: p.id,
                    name: p.name,
                    project_path: p.project_path,
                    unity_version: p.unity_version,
                    pipeline: p.pipeline,
                    is_active: p.is_active,
                    last_seen_at: p.last_seen_at,
                    color: p.color,
                    dest_subfolder: p.dest_subfolder,
                })
                .collect(),
        })
    }

    /// The current staging tray's assets — the active project's, or the project-less one (M20).
    pub(crate) fn staged_rows(&self) -> Result<Vec<AssetSummaryRow>, ApiError> {
        self.with_reader(|cat| {
            let Some(tray) = cat.active_staging_tray_id().map_err(core_err)? else {
                return Ok(Vec::new());
            };
            let ids = cat.collection_members(tray).map_err(core_err)?;
            cat.asset_summaries(&ids).map_err(core_err)
        })
    }

    /// `list_staged`.
    pub(crate) fn staged(&self, caller: &Caller) -> Result<Value, ApiError> {
        let rows = self.staged_rows()?;
        Ok(json!({ "assets": self.summaries(caller, &rows) }))
    }
}
