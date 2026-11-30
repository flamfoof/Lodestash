//! Duplicates and Stats (v2 P7 API plan, slice 4) — reads over the catalog (`read_sql`).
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

/// How much of a heaviest asset's description `library_stats` sends: its line shows fewer.
const HEAVY_DESCRIPTION_CHARS: usize = 160;

/// `part` of `whole` in whole percent, rounded half up; 0 when `whole` is not positive.
fn percent_of(part: i64, whole: i64) -> i64 {
    if whole <= 0 {
        return 0;
    }
    // Integer half-up rounding: no float, and no overflow for any count that fits a catalog.
    ((i128::from(part.max(0)) * 200 + i128::from(whole)) / (2 * i128::from(whole))) as i64
}

/// A description as a heaviest asset's line carries it: trimmed, at most
/// [`HEAVY_DESCRIPTION_CHARS`] characters, `None` when nothing is left.
fn heavy_description(text: Option<String>) -> Option<String> {
    let text = text?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(HEAVY_DESCRIPTION_CHARS).collect())
}

/// The Tag Graph's asset nodes: at most this many, and at most this many tags each — enough to
/// draw (the canvas draws 160 tags), small enough that the answer stays bounded on any library.
const TAG_GRAPH_ASSETS: usize = 400;
const TAG_GRAPH_ASSET_TAGS: usize = 24;

/// `exact` (the default) or `near`: is it `near`?
fn near_kind(kind: Option<&str>) -> Result<bool, ApiError> {
    match kind {
        None | Some("exact") => Ok(false),
        Some("near") => Ok(true),
        Some(other) => Err(invalid(format!("unknown kind {other:?} — exact or near"))),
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
                    .map(|g| crate::read_sql::review_view(&dismissed, kind, g))
                    .filter(|(_, kept)| !(hidden && *kept) && (!kept_only || *kept))
                    .collect();
                let ids: Vec<i64> = found.iter().flat_map(|(g, _)| g.ids.clone()).collect();
                let facts = super::library::Facts::of_catalog(cat, &ids, &workspace)?;
                self.groups_with(cat, near, found, |_| &facts)
            })
            .map_err(core_err)?
        })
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
            // A near group says how alike its members are (UI-SPEC §5), as the drawing reads it.
            let similarity = if near {
                crate::read_sql::near_similarity(&g)
            } else {
                None
            };
            let what = match (near, similarity) {
                (false, _) => "byte-identical".to_string(),
                (true, Some(pct)) => format!("perceptual hash · {pct}% similar"),
                (true, None) => "perceptual hash".to_string(),
            };
            let packs = if g.cross_pack {
                "different packs"
            } else {
                "same pack"
            };
            groups.push(DuplicateGroup {
                kind: if near { "near" } else { "exact" }.into(),
                reason: format!("{what} · {packs}"),
                similarity,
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
        let kind = if near { "near" } else { "exact" };
        // The hashes, the members and the dismissals are three queries; one read transaction
        // keeps a write from landing between them.
        let (group, (listed, kept)) = self
            .with_library_reader(|cat| {
                cat.consistent(|cat| {
                    let dismissed = crate::read_sql::dismissed(cat).map_err(core_err)?;
                    let group = groups_in(cat, near)?
                        .into_iter()
                        .find(|g| g.hash == args.key)
                        .ok_or_else(|| {
                            ApiError::new(
                                codes::CONFLICT,
                                "That duplicate group is not there any more — it changed since it was shown.",
                            )
                        })?;
                    let view = crate::read_sql::review_view(&dismissed, kind, group.clone());
                    Ok::<_, ApiError>((group, (view.0, view.1)))
                })
                .map_err(core_err)?
            })?;
        // What the person was shown is the group as the review lists it: a member kept apart is
        // not in it (a kept group is listed whole).
        let shown_now: &[i64] = if kept { &group.ids } else { &listed.ids };
        if let Some(shown) = &args.asset_ids {
            use lodestash_core::catalog::duplicate_member_key as key;
            if key(shown) != key(shown_now) {
                return Err(ApiError::new(
                    codes::CONFLICT,
                    "That duplicate group changed since it was shown: its members are not the ones named.",
                )
                .with_detail(serde_json::json!({ "asset_ids": shown_now })));
            }
        }
        let keeper = group.keeper;
        let sets: Vec<Vec<i64>> = match args.member_id {
            // One member beside the keeper: the pair is what is kept, or un-kept.
            Some(m) => {
                if m == keeper {
                    return Err(invalid(
                        "member_id is the group's keeper — keep a member that is not",
                    ));
                }
                if !group.ids.contains(&m) || (on && !shown_now.contains(&m)) {
                    return Err(ApiError::new(
                        codes::CONFLICT,
                        "That duplicate group changed since it was shown: the member is not in it.",
                    )
                    .with_detail(serde_json::json!({ "asset_ids": shown_now })));
                }
                vec![vec![keeper, m]]
            }
            // The group as listed now — or, un-keeping, every set it may be kept by: its members,
            // the members it was listed with, and each member's pair with the keeper.
            None if on => vec![shown_now.to_vec()],
            None => std::iter::once(group.ids.clone())
                .chain(std::iter::once(listed.ids.clone()))
                .chain(
                    group
                        .ids
                        .iter()
                        .filter(|&&m| m != keeper)
                        .map(|&m| vec![keeper, m]),
                )
                .collect(),
        };
        self.person(
            Op::SetDuplicateDismissed {
                kind: kind.into(),
                sets,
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
                let mut ids = o.heaviest.clone();
                ids.extend(o.most_triangles.map(|(id, _)| id));
                let facts = super::library::Facts::of_catalog(cat, &ids, &workspace)?;
                self.stats_with(cat, o, &facts)
            })
            .map_err(core_err)?
        })
    }

    fn stats_with(
        &self,
        cat: &lodestash_core::catalog::CatalogReader,
        s: crate::read_sql::Overview,
        facts: &super::library::Facts,
    ) -> Result<LibraryStats, ApiError> {
        let heaviest_descriptions = s
            .heaviest
            .iter()
            .map(|&id| Ok(heavy_description(cat.asset_description(id)?)))
            .collect::<Result<Vec<_>, lodestash_core::error::CoreError>>()
            .map_err(core_err)?;
        // The heaviest assets and the model with the most triangles, drawn together — the model
        // is often one of the heaviest too, and is drawn once.
        let mut ids = s.heaviest.clone();
        if let Some((id, _)) = s.most_triangles.filter(|(id, _)| !ids.contains(id)) {
            ids.push(id);
        }
        let mut drawn: std::collections::HashMap<i64, AssetSummary> = self
            .ui_summaries(facts, cat, &ids)?
            .into_iter()
            .map(|a| (a.id, a))
            .collect();
        let most_triangles = s.most_triangles.and_then(|(id, triangles)| {
            drawn.get(&id).cloned().map(|asset| TriangleLeader {
                asset,
                triangles,
                percent: percent_of(triangles, s.triangles_total),
            })
        });
        let heaviest = s
            .heaviest
            .iter()
            .filter_map(|id| drawn.remove(id))
            .collect();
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
            heaviest,
            duplicate_groups: s.duplicate_groups,
            heaviest_descriptions,
            most_triangles,
        })
    }

    /// `tag_graph`.
    pub(crate) fn tag_graph(&self) -> Result<TagGraph, ApiError> {
        self.with_library_reader(|cat| {
            cat.consistent(|cat| self.tag_graph_with(cat, None))
                .map_err(core_err)?
        })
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
            let assets = cat
                .tag_graph_assets(TAG_GRAPH_ASSETS, TAG_GRAPH_ASSET_TAGS)
                .map_err(core_err)?;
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
                assets: assets
                    .into_iter()
                    .map(|a| GraphAsset {
                        id: a.id,
                        name: a.name,
                        media_type: a.media_type,
                        tags: a.tags,
                    })
                    .collect(),
            })
        }
    }
}
