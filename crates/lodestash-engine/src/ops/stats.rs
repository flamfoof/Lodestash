//! Duplicates and Stats (v2 P7 API plan, slice 4) — reads over the snapshot and the catalog.
//!
//! A read that fails is an error here. The old shell's tag graph answered an *empty* graph when
//! the catalog query failed, which reads as "this library has no tags".

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, invalid};
use crate::read_sql::DupGroup;
use crate::writer::Op;
use crate::Engine;

/// How many packs the overview's "disk weight by pack" lists.
const HEAVIEST_PACKS: usize = 12;

#[cfg(test)]
fn read_err(e: crate::engine::ReadError) -> ApiError {
    ApiError::new(codes::UNAVAILABLE, e.to_string())
}

/// `exact` (the default) or `near`: is it `near`?
fn near_kind(kind: Option<&str>) -> Result<bool, ApiError> {
    match kind {
        None | Some("exact") => Ok(false),
        Some("near") => Ok(true),
        Some(other) => Err(invalid(format!("unknown kind {other:?} — exact or near"))),
    }
}

/// Every group of that kind, kept or not, as the snapshot found them — the oracle.
#[cfg(test)]
fn groups_of(lib: &crate::read_model::Library, near: bool) -> Vec<DupGroup> {
    if near {
        lib.near_duplicates()
    } else {
        lib.duplicates()
    }
}

/// Every group of that kind, kept or not.
fn groups_in(
    cat: &lodestash_core::catalog::CatalogReader,
    near: bool,
) -> Result<Vec<DupGroup>, ApiError> {
    if near {
        crate::read_sql::near_groups(cat)
    } else {
        crate::read_sql::exact_groups(cat)
    }
    .map_err(core_err)
}

/// `dismissed` as `duplicate_groups` takes it: `(hide kept groups, only kept groups)`.
fn dismissed_mode(dismissed: Option<&str>) -> Result<(bool, bool), ApiError> {
    match dismissed {
        None | Some("hide") => Ok((true, false)),
        Some("include") => Ok((false, false)),
        Some("only") => Ok((false, true)),
        Some(other) => Err(invalid(format!(
            "unknown dismissed {other:?} — hide, include or only"
        ))),
    }
}

impl Engine {
    /// `duplicate_groups`, from the catalog in one read transaction (`read_sql`).
    pub(crate) fn duplicate_groups(
        &self,
        args: DuplicatesArgs,
    ) -> Result<DuplicateGroups, ApiError> {
        let near = near_kind(args.kind.as_deref())?;
        let kind = if near { "near" } else { "exact" };
        // Groups the person kept (*Keep both*): hidden unless asked for.
        let (hidden, kept_only) = dismissed_mode(args.dismissed.as_deref())?;
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let dismissed = crate::read_sql::dismissed(cat).map_err(core_err)?;
                let found: Vec<(DupGroup, bool)> = groups_in(cat, near)?
                    .into_iter()
                    .map(|g| {
                        let kept = crate::read_sql::is_dismissed(&dismissed, kind, &g);
                        (g, kept)
                    })
                    .filter(|(_, kept)| !(hidden && *kept) && (!kept_only || *kept))
                    .collect();
                let ids: Vec<i64> = found.iter().flat_map(|(g, _)| g.ids.clone()).collect();
                let facts = super::library::Facts::of_catalog(cat, &ids, &workspace)?;
                self.groups_with(cat, near, found, |_| &facts)
            })
            .map_err(core_err)?
        })
    }

    /// `duplicate_groups` as the snapshot answered it — the oracle (`tests_read_sql.rs`).
    #[cfg(test)]
    pub(crate) fn duplicate_groups_snapshot(
        &self,
        args: DuplicatesArgs,
    ) -> Result<DuplicateGroups, ApiError> {
        let near = near_kind(args.kind.as_deref())?;
        let kind = if near { "near" } else { "exact" };
        let (hidden, kept_only) = dismissed_mode(args.dismissed.as_deref())?;
        let lib = self.read().map_err(read_err)?;
        let found: Vec<(DupGroup, bool)> = groups_of(&lib, near)
            .into_iter()
            .map(|g| {
                let kept = lib.is_dismissed(kind, &g);
                (g, kept)
            })
            .filter(|(_, kept)| !(hidden && *kept) && (!kept_only || *kept))
            .collect();
        let facts: Vec<super::library::Facts> = found
            .iter()
            .map(|(g, _)| super::library::Facts::of_library(&lib, &g.ids))
            .collect();
        self.with_reader(|cat| self.groups_with(cat, near, found, |i| &facts[i]))
    }

    /// The groups as the screen draws them; `facts(i)` holds the rows of group `i`'s members.
    fn groups_with<'f>(
        &self,
        cat: &lodestash_core::catalog::CatalogReader,
        near: bool,
        found: Vec<(DupGroup, bool)>,
        facts: impl Fn(usize) -> &'f super::library::Facts,
    ) -> Result<DuplicateGroups, ApiError> {
        let mut groups = Vec::with_capacity(found.len());
        for (i, (g, dismissed)) in found.into_iter().enumerate() {
            let what = if near {
                "perceptual hash within 6 bits"
            } else {
                "byte-identical"
            };
            let packs = if g.cross_pack {
                "different packs"
            } else {
                "same pack"
            };
            groups.push(DuplicateGroup {
                kind: if near { "near" } else { "exact" }.into(),
                reason: format!("{what} · {packs}"),
                size_bytes: g.size_bytes,
                keeper_id: g.keeper,
                cross_pack: g.cross_pack,
                assets: self.ui_summaries(facts(i), cat, &g.ids)?,
                key: g.hash,
                dismissed,
            });
        }
        Ok(DuplicateGroups { groups })
    }

    /// `dismiss_duplicate_group` (`on`) and `restore_duplicate_group` — *Keep both*, and its
    /// undo (v2 P8 Task 8). The group is found as `duplicate_groups` shows it now, by kind and
    /// key, and remembered by its member set. A group that is no longer there — or whose members
    /// are not the ones the person was shown, when the request names them — is `409`: it changed
    /// since it was shown, and the person decided about something else.
    pub(crate) fn keep_duplicate_group(
        &self,
        args: DuplicateGroupArgs,
        on: bool,
    ) -> Result<WriteAnswer, ApiError> {
        let near = near_kind(Some(args.kind.as_str()))?;
        let group = self
            .with_library_reader(|cat| groups_in(cat, near))?
            .into_iter()
            .find(|g| g.hash == args.key)
            .ok_or_else(|| {
                ApiError::new(
                    codes::CONFLICT,
                    "That duplicate group is not there any more — it changed since it was shown.",
                )
            })?;
        let members: Vec<i64> = group.ids;
        if let Some(shown) = &args.asset_ids {
            use lodestash_core::catalog::duplicate_member_key as key;
            if key(shown) != key(&members) {
                return Err(ApiError::new(
                    codes::CONFLICT,
                    "That duplicate group changed since it was shown: its members are not the ones named.",
                )
                .with_detail(serde_json::json!({ "asset_ids": members })));
            }
        }
        self.person(
            Op::SetDuplicateDismissed {
                kind: if near { "near" } else { "exact" }.into(),
                asset_ids: members,
                on,
            },
            (
                "write_failed",
                "The duplicate group's review was not saved.",
            ),
        )
    }

    /// `library_stats`, from grouped counts in one read transaction (`read_sql::overview`).
    pub(crate) fn library_stats(&self) -> Result<LibraryStats, ApiError> {
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let o = crate::read_sql::overview(cat).map_err(core_err)?;
                let facts = super::library::Facts::of_catalog(cat, &o.heaviest, &workspace)?;
                self.stats_with(cat, o, &facts)
            })
            .map_err(core_err)?
        })
    }

    /// `library_stats` as the snapshot answered it — the oracle (`tests_read_sql.rs`).
    #[cfg(test)]
    pub(crate) fn library_stats_snapshot(&self) -> Result<LibraryStats, ApiError> {
        let lib = self.read().map_err(read_err)?;
        let s = lib.stats();
        let o = crate::read_sql::Overview {
            total_assets: s.total_assets,
            sources: s.sources,
            packs: s.packs,
            bytes_total: s.bytes_total,
            triangles_total: s.triangles_total,
            models: s.models,
            unidentified: s.unidentified,
            by_type: s.by_type,
            heaviest: s.heaviest.iter().map(|i| i.asset_id).collect(),
            duplicate_groups: s.duplicate_groups,
        };
        let facts = super::library::Facts::of_library(&lib, &o.heaviest);
        self.with_reader(|cat| self.stats_with(cat, o, &facts))
    }

    fn stats_with(
        &self,
        cat: &lodestash_core::catalog::CatalogReader,
        s: crate::read_sql::Overview,
        facts: &super::library::Facts,
    ) -> Result<LibraryStats, ApiError> {
        Ok(LibraryStats {
            total_assets: s.total_assets,
            libraries: s.sources,
            packs: s.packs,
            bytes_total: s.bytes_total,
            triangles_total: s.triangles_total,
            duration_ms_total: s.by_type.iter().map(|t| t.duration_ms).sum(),
            models: s.models,
            identified: s.total_assets.saturating_sub(s.unidentified),
            unidentified: s.unidentified,
            by_type: s
                .by_type
                .into_iter()
                .map(|t| TypeStat {
                    media_type: t.media_type,
                    count: t.count,
                    bytes: t.bytes,
                    triangles: t.triangles,
                    duration_ms: t.duration_ms,
                })
                .collect(),
            // Grouped by the pack's id in the catalog, not by its name: two packs may share a
            // name, and each is its own row.
            by_pack: cat
                .pack_weights(HEAVIEST_PACKS)
                .map_err(core_err)?
                .into_iter()
                .map(|(id, name, count, bytes)| PackStat {
                    package_id: Some(id),
                    name,
                    count: count.max(0) as usize,
                    bytes,
                })
                .collect(),
            heaviest: self.ui_summaries(facts, cat, &s.heaviest)?,
            duplicate_groups: s.duplicate_groups,
        })
    }

    /// `tag_graph`.
    pub(crate) fn tag_graph(&self) -> Result<TagGraph, ApiError> {
        self.with_library_reader(|cat| {
            cat.consistent(|cat| self.tag_graph_with(cat, None))
                .map_err(core_err)?
        })
    }

    /// `tag_graph` as the snapshot answered it — the oracle (`tests_read_sql.rs`).
    #[cfg(test)]
    pub(crate) fn tag_graph_snapshot(&self) -> Result<TagGraph, ApiError> {
        let total = self.read().map_err(read_err)?.status().total_assets;
        self.with_reader(|cat| self.tag_graph_with(cat, Some(total)))
    }

    /// The tag graph; `total` is the live library's size, counted here when not given.
    fn tag_graph_with(
        &self,
        cat: &lodestash_core::catalog::CatalogReader,
        total: Option<usize>,
    ) -> Result<TagGraph, ApiError> {
        let total = match total {
            Some(n) => n,
            None => cat.library_live_count().map_err(core_err)?,
        };
        {
            let g = cat.tag_graph().map_err(core_err)?;
            let edges = cat.asset_edges().map_err(core_err)?;
            Ok(TagGraph {
                tags: g
                    .nodes
                    .into_iter()
                    .map(|n| TagNode {
                        id: n.tag_id,
                        namespace: n.namespace,
                        value: n.value,
                        count: n.usage_count,
                    })
                    .collect(),
                links: g
                    .edges
                    .into_iter()
                    .map(|e| TagLink {
                        a: e.tag_a,
                        b: e.tag_b,
                        weight: e.weight,
                    })
                    .collect(),
                dependency_edges: edges
                    .into_iter()
                    .map(|e| DependencyEdge {
                        from: e.from,
                        to: e.to,
                        kind: e.kind,
                    })
                    .collect(),
                asset_count: g.asset_count,
                link_count: g.link_count,
                unidentified: total.saturating_sub(g.asset_count.max(0) as usize),
            })
        }
    }
}
