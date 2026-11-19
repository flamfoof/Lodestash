//! Duplicates and Stats (v2 P7 API plan, slice 4) — reads over the snapshot and the catalog.
//!
//! A read that fails is an error here. The old shell's tag graph answered an *empty* graph when
//! the catalog query failed, which reads as "this library has no tags".

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, invalid};
use crate::read_model::DupGroup;
use crate::Engine;

/// How many packs the overview's "disk weight by pack" lists.
const HEAVIEST_PACKS: usize = 12;

fn read_err(e: crate::engine::ReadError) -> ApiError {
    ApiError::new(codes::UNAVAILABLE, e.to_string())
}

impl Engine {
    /// `duplicate_groups`.
    pub(crate) fn duplicate_groups(
        &self,
        args: DuplicatesArgs,
    ) -> Result<DuplicateGroups, ApiError> {
        let near = match args.kind.as_deref() {
            None | Some("exact") => false,
            Some("near") => true,
            Some(other) => return Err(invalid(format!("unknown kind {other:?} — exact or near"))),
        };
        let lib = self.read().map_err(read_err)?;
        let found: Vec<DupGroup> = if near {
            lib.near_duplicates()
        } else {
            lib.duplicates()
        };
        self.with_reader(|cat| {
            let mut groups = Vec::with_capacity(found.len());
            for g in found {
                let ids: Vec<i64> = g.items.iter().map(|i| i.asset_id).collect();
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
                    key: g.hash,
                    kind: if near { "near" } else { "exact" }.into(),
                    reason: format!("{what} · {packs}"),
                    size_bytes: g.size_bytes,
                    keeper_id: g.keeper,
                    cross_pack: g.cross_pack,
                    assets: self.ui_summaries(&lib, cat, &ids)?,
                });
            }
            Ok(DuplicateGroups { groups })
        })
    }

    /// `library_stats`.
    pub(crate) fn library_stats(&self) -> Result<LibraryStats, ApiError> {
        let lib = self.read().map_err(read_err)?;
        let s = lib.stats();
        self.with_reader(|cat| {
            let heaviest: Vec<i64> = s.heaviest.iter().map(|i| i.asset_id).collect();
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
                // Grouped by the pack's id in the catalog, not by its name in the snapshot: two
                // packs may share a name, and each is its own row.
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
                heaviest: self.ui_summaries(&lib, cat, &heaviest)?,
                duplicate_groups: s.duplicate_groups,
            })
        })
    }

    /// `tag_graph`.
    pub(crate) fn tag_graph(&self) -> Result<TagGraph, ApiError> {
        let lib = self.read().map_err(read_err)?;
        let total = lib.status().total_assets;
        self.with_reader(|cat| {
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
        })
    }
}
