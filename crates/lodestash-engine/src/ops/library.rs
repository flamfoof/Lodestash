//! The Library screen's operations (v2 plan P3 Task 3.6) — `Ui` audience: the router refuses a
//! bearer caller before any of this runs. Reads are SQL on the Library's reader (`read_sql`, one
//! read transaction per answer); writes go through the one writer as the person, and answer the
//! op they recorded so undo can name it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{AssetSummaryRow, CatalogReader};
use lodestash_core::types::{AssetStatus, MediaType};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, invalid, refusal};
use crate::read_sql::{LibraryQuery, LibrarySort, ListingScope, SortPosition};
use crate::types::{ContentFilter, TriBucket};
use crate::writer::{Op, WriteResult};
use crate::Engine;
use lodestash_core::catalog::FolderScope;

/// Default and largest `query_assets` page.
pub const DEFAULT_PAGE: usize = 100;
pub const MAX_PAGE: usize = 500;

/// Default and largest `library_folders` answer.
pub const DEFAULT_FOLDERS: usize = 200;
pub const MAX_FOLDERS: usize = 1000;

/// Most agent destinations a Settings write may name, and the longest name (ADR-0032).
pub const MAX_AGENT_DESTINATIONS: usize = 16;
pub const MAX_DESTINATION_NAME: usize = 80;

/// A folder path as the Folders view names it: `/`-separated (a `\` read as one), with no `/` at
/// either end, and no empty, `.` or `..` segment — it is a place in the catalog's paths, never one
/// on disk.
fn folder_path(raw: &str) -> Result<String, ApiError> {
    let path = raw.replace('\\', "/");
    let path = path.trim_matches('/');
    if path.is_empty() {
        return Ok(String::new());
    }
    if path
        .split('/')
        .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return Err(invalid(format!(
            "{raw:?} is not a folder path: its segments are names, separated by one /"
        )));
    }
    Ok(path.to_string())
}

fn no_such_asset() -> ApiError {
    refusal(
        codes::NOT_FOUND,
        "No such asset.",
        "The catalog may have moved on since the id was issued.",
    )
}

fn cursor_err(message: &str) -> ApiError {
    ApiError::new("invalid_cursor", message)
}

/// `"name" → MediaType`, as the catalog spells the code — `MediaType::from_code`, not the type's
/// serde form: serde's `snake_case` spells `Model3d` as `model3d`, so the documented `model_3d`
/// was refused and no query could ask for models.
fn media_type(code: &str) -> Option<MediaType> {
    MediaType::from_code(code)
}

/// A status the UI filters by: one of the lifecycle codes, or `unidentified` (both of the first
/// two — DATA-MODEL §8).
fn statuses(codes_in: &[String]) -> Result<Vec<AssetStatus>, ApiError> {
    let mut out = Vec::new();
    for s in codes_in {
        match s.as_str() {
            "unidentified" => out.extend([AssetStatus::Discovered, AssetStatus::Indexed]),
            "discovered" => out.push(AssetStatus::Discovered),
            "indexed" => out.push(AssetStatus::Indexed),
            "identified" => out.push(AssetStatus::Identified),
            "confirmed" => out.push(AssetStatus::Confirmed),
            other => {
                return Err(invalid(format!(
                "unknown status {other:?} — unidentified, identified, confirmed (or discovered, \
                     indexed)"
            )))
            }
        }
    }
    Ok(out)
}

fn parse_each<T: serde::de::DeserializeOwned>(
    what: &str,
    values: &[String],
) -> Result<Vec<T>, ApiError> {
    values
        .iter()
        .map(|v| {
            serde_json::from_value(serde_json::json!(v))
                .map_err(|_| invalid(format!("unknown {what} {v:?}")))
        })
        .collect()
}

/// The query, minus its page, as a short digest: a cursor carries it, and one issued for another
/// query is refused rather than paging something else.
fn signature(args: &QueryAssetsArgs) -> String {
    let mut q = args.clone();
    q.cursor = None;
    q.limit = None;
    let text = serde_json::to_string(&q).unwrap_or_default();
    blake3::hash(text.as_bytes()).to_hex()[..16].to_string()
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

fn encode_cursor(at: &SortPosition, sig: &str) -> String {
    format!("q1.{}.{}.{sig}.{}", at.0, at.2, hex(&at.1))
}

fn decode_cursor(cursor: &str, sig: &str) -> Result<SortPosition, ApiError> {
    let parts: Vec<&str> = cursor.split('.').collect();
    let ["q1", primary, id, s, name] = parts.as_slice() else {
        return Err(cursor_err("the cursor is malformed"));
    };
    if *s != sig {
        return Err(cursor_err(
            "the cursor was issued for a different query — start again from the first page",
        ));
    }
    match (primary.parse::<i64>(), id.parse::<i64>(), unhex(name)) {
        (Ok(p), Ok(i), Some(n)) => Ok((p, n, i)),
        _ => Err(cursor_err("the cursor is malformed")),
    }
}

/// The thumbnail URL a card draws, or `None` when it draws something else.
pub(super) fn preview_url_of(id: i64, media_type: &str, has_preview: bool) -> Option<String> {
    match media_type {
        "audio" | "font" => None,
        "model_3d" if !has_preview => None,
        _ => Some(format!("/v1/assets/{id}/thumb")),
    }
}

/// What a summary draws from the asset's library row, beyond the catalog's own summary row.
#[derive(Debug, Clone)]
struct Drawn {
    media_type: String,
    has_preview: bool,
    favorite: bool,
    trashed: bool,
    in_pack: bool,
    /// Its bytes on this machine, when it has its own (`delete_blocked`).
    path: Option<PathBuf>,
    /// Why its file cannot be reached now, if the catalog knows (`AssetSummary.unreachable`).
    unreachable: Option<Unreachable>,
}

/// Why `row`'s file cannot be reached, from what the catalog knows — a scan's missing mark, the
/// library's checked state (UI-SPEC §11.1) — and, for an asset still inside its pack, whether the
/// pack's archive is on disk (`archive_present`, asked once per archive by the caller, never per
/// asset; UI-SPEC §14). A pack's extracted copy is in the workspace, so neither its library being
/// away nor its archive being gone reaches it.
pub(super) fn unreachable_of(
    row: &crate::read_sql::Row,
    archive_present: &mut dyn FnMut(&str) -> bool,
) -> Option<Unreachable> {
    let f = &row.facts;
    let why = if f.package.is_none() && f.missing {
        "missing"
    } else if f.source_state == "unavailable" && f.workspace_rel.is_none() {
        "library_unavailable"
    } else if f.workspace_rel.is_none()
        && f.locator
            .as_ref()
            .is_some_and(|(archive, _, _)| !archive_present(archive))
    {
        "archive_missing"
    } else {
        return None;
    };
    let path = match (&row.path, &f.locator) {
        (Some(p), _) if f.package.is_none() => p.to_string_lossy().into_owned(),
        (_, Some((archive, _, _))) => archive.clone(),
        _ => crate::paths::under(Path::new(&f.source_root), &f.rel_path)
            .to_string_lossy()
            .into_owned(),
    };
    Some(Unreachable {
        why: why.into(),
        path,
        library: f.source_name.clone(),
        since: (why == "library_unavailable")
            .then_some(f.source_last_seen_at)
            .flatten(),
    })
}

/// The library rows a set of summaries is drawn from, and the staging tray's live members.
pub(super) struct Facts {
    rows: HashMap<i64, Drawn>,
    staged: HashSet<i64>,
}

impl Facts {
    /// Where asset `id`'s bytes are on this machine, when it is a library row with its own.
    pub(super) fn path(&self, id: i64) -> Option<&Path> {
        self.rows.get(&id).and_then(|d| d.path.as_deref())
    }

    /// From the catalog (`read_sql`).
    pub(super) fn of_catalog(
        cat: &CatalogReader,
        ids: &[i64],
        workspace: &Path,
    ) -> Result<Facts, ApiError> {
        let rows = crate::read_sql::rows(cat, ids, Some(workspace)).map_err(core_err)?;
        // One look at the disk per archive in the answer, however many of its assets are drawn.
        let mut archives: HashMap<String, bool> = HashMap::new();
        let mut archive_present = |archive: &str| -> bool {
            if let Some(&here) = archives.get(archive) {
                return here;
            }
            let here = Path::new(archive).is_file();
            archives.insert(archive.to_string(), here);
            here
        };
        Ok(Facts {
            rows: rows
                .into_iter()
                .map(|(id, r)| {
                    let in_pack = r.in_pack();
                    let unreachable = unreachable_of(&r, &mut archive_present);
                    (
                        id,
                        Drawn {
                            unreachable,
                            media_type: r.facts.media_type,
                            has_preview: r.facts.has_preview,
                            favorite: r.facts.favorite,
                            trashed: r.facts.trashed,
                            in_pack,
                            path: r.path,
                        },
                    )
                })
                .collect(),
            staged: cat
                .staged_library_ids()
                .map_err(core_err)?
                .into_iter()
                .collect(),
        })
    }
}

/// A `query_assets` request, checked: the parts both read paths take.
pub(crate) struct Parsed {
    pub(crate) query: LibraryQuery,
    sig: String,
}

/// What a summary carries from outside the asset's own row.
struct Beside {
    imports: Vec<lodestash_core::catalog::ImportRecordRow>,
    staged: bool,
    /// The stages that failed on it with an error (`AssetSummary.failed_stages`).
    failed_stages: Vec<String>,
}

impl Engine {
    pub(super) fn answer(&self, r: WriteResult) -> WriteAnswer {
        WriteAnswer {
            op_id: r.op_id,
            changed: r.changed,
            gen: self.catalog_generation(),
        }
    }

    pub(super) fn person(&self, op: Op, failed: (&str, &str)) -> Result<WriteAnswer, ApiError> {
        let r = self.write_as(&lodestash_protocol::Caller::Ui, op, failed)?;
        Ok(self.answer(r))
    }

    /// Summaries for `ids` (in that order), as the UI draws them.
    pub(super) fn ui_summaries(
        &self,
        facts: &Facts,
        cat: &CatalogReader,
        ids: &[i64],
    ) -> Result<Vec<AssetSummary>, ApiError> {
        let rows = cat.asset_summaries_with_trash(ids).map_err(core_err)?;
        let publishers: HashMap<i64, Option<String>> = cat
            .list_packages()
            .map_err(core_err)?
            .into_iter()
            .map(|p| (p.id, p.publisher))
            .collect();
        let mut imports = cat.import_records_for(ids).map_err(core_err)?;
        let mut failed = cat.failed_stages_for(ids).map_err(core_err)?;
        rows.iter()
            .map(|row| {
                let tags = cat
                    .asset_tag_rows_written(row.id)
                    .map_err(core_err)?
                    .into_iter()
                    .map(|(t, written_at)| AssetTag {
                        namespace: t.namespace,
                        value: t.value,
                        confidence: t.confidence,
                        source: t.source,
                        model_id: t.model_id,
                        written_at: Some(written_at),
                    })
                    .collect();
                Ok(self.ui_summary(
                    facts,
                    row,
                    tags,
                    &publishers,
                    Beside {
                        imports: imports.remove(&row.id).unwrap_or_default(),
                        staged: facts.staged.contains(&row.id),
                        failed_stages: failed.remove(&row.id).unwrap_or_default(),
                    },
                ))
            })
            .collect()
    }

    fn ui_summary(
        &self,
        facts: &Facts,
        row: &AssetSummaryRow,
        tags: Vec<AssetTag>,
        publishers: &HashMap<i64, Option<String>>,
        beside: Beside,
    ) -> AssetSummary {
        let Beside {
            imports,
            staged,
            failed_stages,
        } = beside;
        let item = facts.rows.get(&row.id);
        AssetSummary {
            id: row.id,
            uuid: row.uuid.clone(),
            name: row.name.clone(),
            media_type: row.media_type.clone(),
            format: row.format.clone().unwrap_or_default(),
            status: row.status.clone(),
            package: row.package_id.map(|id| PackageRef {
                id,
                name: row.package_name.clone().unwrap_or_default(),
                publisher: publishers.get(&id).cloned().flatten(),
            }),
            tags,
            // A file that cannot be reached has no picture to draw: the card says so (§11.1).
            preview_url: item
                .filter(|d| d.unreachable.is_none())
                .and_then(|d| preview_url_of(row.id, &d.media_type, d.has_preview)),
            file_url: format!("/v1/assets/{}/file", row.id),
            source_id: row.source_id,
            package_id: row.package_id,
            size_bytes: row.size_bytes,
            stats: AssetStats {
                tris: row.metrics.tri_count,
                width: row.metrics.width_px,
                height: row.metrics.height_px,
                duration_s: row.metrics.duration_ms.map(|ms| ms as f64 / 1000.0),
                materials: row.facts.material_count,
                sample_rate_hz: row.facts.sample_rate_hz,
                channels: row.facts.channels,
                pixel_format: row.facts.pixel_format.clone(),
                bones: row.facts.bone_count,
                color_space: row.facts.color_space.clone(),
            },
            favorite: item.is_some_and(|d| d.favorite),
            staged,
            imported_in: imports
                .into_iter()
                .map(|r| ImportRecord {
                    project_id: r.project_id,
                    dest_path: r.dest_path,
                    changed_since: r.changed_since,
                })
                .collect(),
            trashed: item.is_some_and(|d| d.trashed),
            in_pack: item.is_some_and(|d| d.in_pack),
            delete_blocked: self.delete_blocked(item.and_then(|d| d.path.as_deref())),
            failed_stages,
            unreachable: item.and_then(|d| d.unreachable.clone()),
        }
    }

    /// Why Delete would refuse `id` before it looks at the disk: the asset has no file of its
    /// own — it is inside an archive, or it is a pack's extracted copy in the workspace. The
    /// writer's fence (`writer::deletable`) says the same sentence and decides.
    fn delete_blocked(&self, path: Option<&Path>) -> Option<String> {
        let own_file = path.is_some_and(|p| !p.starts_with(&self.config().workspace_dir));
        (!own_file).then(|| crate::writer::IN_PACKAGE.to_string())
    }

    /// A `query_assets` request, checked — what both read paths take.
    pub(crate) fn parse_query(&self, args: &QueryAssetsArgs) -> Result<Parsed, ApiError> {
        let sort = match args.sort.as_deref() {
            None => LibrarySort::Default,
            Some(s) => LibrarySort::parse(s).ok_or_else(|| {
                invalid(format!(
                    "unknown sort {s:?} — default, name, size_desc, size_asc or tris"
                ))
            })?,
        };
        let ai = match args.mode.as_deref() {
            None | Some("tags") => false,
            Some("ai") => true,
            Some(other) => return Err(invalid(format!("unknown mode {other:?} — tags or ai"))),
        };
        let limit = match args.limit {
            None => DEFAULT_PAGE,
            Some(n) if (1..=MAX_PAGE).contains(&n) => n,
            Some(n) => {
                return Err(invalid(format!(
                    "limit must be between 1 and {MAX_PAGE}, not {n}"
                )))
            }
        };
        let media_types = args
            .media_types
            .iter()
            .flatten()
            .map(|c| {
                media_type(c).ok_or_else(|| {
                    invalid(format!(
                        "unknown media type {c:?} — model_3d, texture, audio, image, sprite, \
                         material or font"
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let filter = ContentFilter {
            traits: args.tags.clone().unwrap_or_default().into_iter().collect(),
            tri_buckets: parse_each::<TriBucket>(
                "triangle bucket",
                args.tri_buckets.as_deref().unwrap_or_default(),
            )?
            .into_iter()
            .collect(),
            sizes: parse_each::<crate::config::SizeTier>(
                "size",
                args.sizes.as_deref().unwrap_or_default(),
            )?
            .into_iter()
            .collect(),
            ..Default::default()
        };
        let sig = signature(args);
        let after = args
            .cursor
            .as_deref()
            .map(|c| decode_cursor(c, &sig))
            .transpose()?;
        let folder = match &args.folder {
            None if args.subtree.is_some() => {
                return Err(invalid("subtree is a folder's: name the folder"))
            }
            None => None,
            Some(path) => {
                if args.library_ids.as_ref().map_or(0, Vec::len) != 1 {
                    return Err(invalid(
                        "a folder is one library's: name exactly one library in library_ids",
                    ));
                }
                Some(FolderScope {
                    path: folder_path(path)?,
                    subtree: args.subtree == Some(true),
                })
            }
        };
        let text = args.text.clone().unwrap_or_default();
        // AI mode's text in every space a model answers for, embedded once and before any read:
        // as `semantic_search` embeds it, by the same encoder (ADR-0037).
        let needle = text.trim().to_lowercase();
        let spaces = if ai && !needle.is_empty() {
            self.embed_query(&needle)
        } else {
            Vec::new()
        };
        let query = LibraryQuery {
            text,
            ai,
            spaces,
            media_types,
            statuses: statuses(args.statuses.as_deref().unwrap_or_default())?,
            source_ids: args.library_ids.clone().unwrap_or_default(),
            scope: ListingScope {
                package_id: args.package_id,
                collection_id: args.collection_id,
                failed: args.failed == Some(true),
            },
            folder,
            filter,
            favorites_only: args.favorites.unwrap_or(false),
            trashed_only: args.trash.unwrap_or(false),
            sort,
            after,
            limit,
            exact_total: false,
        };
        Ok(Parsed { query, sig })
    }

    /// `library_folders` — one level of the Folders view, counted under the Library's facets in
    /// SQL (`Catalog::library_folder_level`, `library_folder_roots`): a level costs one grouped
    /// scan of the rows under it, and answers one row per folder, a page of them at a time.
    pub(crate) fn folder_level(
        &self,
        args: LibraryFoldersArgs,
    ) -> Result<LibraryFolders, ApiError> {
        let limit = match args.limit {
            None => DEFAULT_FOLDERS,
            Some(n) if (1..=MAX_FOLDERS).contains(&n) => n,
            Some(n) => {
                return Err(invalid(format!(
                    "limit must be between 1 and {MAX_FOLDERS}, not {n}"
                )))
            }
        };
        let offset = args.offset.unwrap_or(0);
        let path = folder_path(args.path.as_deref().unwrap_or(""))?;
        if args.library_id.is_none() && !path.is_empty() {
            return Err(invalid("a folder is one library's: name its library_id"));
        }
        // The facets read exactly as `query_assets` reads them.
        let facets = QueryAssetsArgs {
            text: args.text,
            mode: args.mode,
            media_types: args.media_types,
            statuses: args.statuses,
            library_ids: args.library_id.map(|id| vec![id]),
            package_id: args.package_id,
            collection_id: args.collection_id,
            tags: args.tags,
            tri_buckets: args.tri_buckets,
            sizes: args.sizes,
            favorites: args.favorites,
            failed: args.failed,
            ..Default::default()
        };
        let Parsed { query, .. } = self.parse_query(&facets)?;
        let tiers = self.config_store().read(|c| c.size_tiers.normalized());
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let names = source_names(cat.source_infos().map_err(core_err)?);
                if let Some(id) = args.library_id {
                    if !names.iter().any(|(known, _)| *known == id) {
                        return Err(refusal(
                            codes::NOT_FOUND,
                            "No such library.",
                            "It may have been removed since the tree was drawn.",
                        ));
                    }
                }
                let filter =
                    crate::read_sql::counted_filter(cat, &query, &tiers).map_err(core_err)?;
                let (direct, recursive, folders) = match (args.library_id, filter) {
                    (_, None) => (0, 0, Vec::new()),
                    (None, Some(filter)) => {
                        let roots = cat.library_folder_roots(&filter).map_err(core_err)?;
                        let recursive = roots.iter().map(|r| r.recursive).sum();
                        let folders = roots
                            .into_iter()
                            .map(|r| FolderNode {
                                library_id: r.source_id,
                                path: String::new(),
                                name: names
                                    .iter()
                                    .find(|(id, _)| *id == r.source_id)
                                    .map(|(_, name)| name.clone())
                                    .unwrap_or_default(),
                                direct: r.direct,
                                recursive: r.recursive,
                                has_children: r.has_children,
                                folders: r.folders,
                            })
                            .collect();
                        (0, recursive, folders)
                    }
                    (Some(library_id), Some(filter)) => {
                        let level = cat.library_folder_level(&filter, &path).map_err(core_err)?;
                        let folders = level
                            .folders
                            .into_iter()
                            .map(|c| FolderNode {
                                library_id,
                                path: if path.is_empty() {
                                    c.name.clone()
                                } else {
                                    format!("{path}/{}", c.name)
                                },
                                name: c.name,
                                direct: c.direct,
                                recursive: c.recursive,
                                has_children: c.has_children,
                                folders: c.folders,
                            })
                            .collect();
                        (level.direct, level.recursive, folders)
                    }
                };
                let total = folders.len();
                let end = offset.saturating_add(limit).min(total);
                Ok(LibraryFolders {
                    library_id: args.library_id,
                    path: path.clone(),
                    direct,
                    recursive,
                    folders: folders.into_iter().skip(offset).take(limit).collect(),
                    total,
                    next_offset: (end < total).then_some(end),
                })
            })
            .map_err(core_err)?
        })
    }

    /// `query_assets`, answered by SQL against the catalog (`read_sql`): no snapshot is read, so a
    /// write costs the next page nothing. The page's keys and the summaries drawn for them come
    /// from one read transaction.
    pub(crate) fn library_query(&self, args: QueryAssetsArgs) -> Result<AssetPage, ApiError> {
        let Parsed { query, sig } = self.parse_query(&args)?;
        let tiers = self.config_store().read(|c| c.size_tiers.normalized());
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let page = crate::read_sql::query(cat, &query, &tiers).map_err(core_err)?;
                let facts = Facts::of_catalog(cat, &page.ids, &workspace)?;
                let assets = self.ui_summaries(&facts, cat, &page.ids)?;
                // A summary is drawn for each id that still has one; its match goes with it.
                let matches = page.matches.map(|m| {
                    let of: std::collections::HashMap<i64, Option<f32>> =
                        page.ids.iter().copied().zip(m).collect();
                    assets
                        .iter()
                        .map(|a| of.get(&a.id).copied().flatten())
                        .collect()
                });
                Ok(AssetPage {
                    assets,
                    total: page.total,
                    total_is_lower_bound: page.total_is_lower_bound,
                    next_cursor: page.next.map(|at| encode_cursor(&at, &sig)),
                    matches,
                })
            })
            .map_err(core_err)?
        })
    }

    /// `library_counts`, answered by SQL against the catalog (`read_sql::counts`).
    pub(crate) fn counts(&self) -> Result<LibraryCounts, ApiError> {
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let c = crate::read_sql::counts(cat).map_err(core_err)?;
                Ok(LibraryCounts {
                    tags: tag_counts(cat)?,
                    total: c.total,
                    unidentified: c.unidentified,
                    identified: c.identified,
                    confirmed: c.confirmed,
                    favorites: c.favorites,
                    trashed: c.trashed,
                    staged: cat.staged_library_ids().map_err(core_err)?.len(),
                    in_pack: c.in_pack,
                    duplicate_groups: c.duplicate_groups,
                    tabs: c
                        .tabs
                        .into_iter()
                        .map(|(key, count)| KeyCount { key, count })
                        .collect(),
                    media_types: c
                        .media_types
                        .into_iter()
                        .map(|(key, count)| KeyCount { key, count })
                        .collect(),
                    libraries: library_counts_of(cat.source_infos().map_err(core_err)?),
                })
            })
            .map_err(core_err)?
        })
    }

    /// `asset_detail` — a live or removed asset; a deleted one is `not_found`. Answered from the
    /// catalog in one read transaction (`read_sql`).
    /// `similar_assets` — Find similar (UI-SPEC §2, IDENTIFICATION-AND-SEARCH §5): cosine KNN in
    /// the asset's own embedding space, over the assets eligible now (a removed one never spends a
    /// slot), the asset itself dropped. Its stored vector is the query, so no model has to be
    /// loaded; an asset with none answers `embedded: false` and nothing else. Bounded by `limit`.
    pub(crate) fn similar_page(&self, id: i64, limit: usize) -> Result<SimilarAssets, ApiError> {
        // One read transaction on the library reader, as a page: the ranking (the resident
        // embedding snapshot over the assets eligible now) and the summaries drawn for it see the
        // same catalog, so an asset removed between the two cannot reach a card. The snapshot's
        // own build joins this transaction (`Catalog::read_txn`; bug sweep 1, item 1).
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                if cat
                    .asset_summaries_with_trash(&[id])
                    .map_err(core_err)?
                    .is_empty()
                {
                    return Err(refusal(
                        codes::NOT_FOUND,
                        "No such asset.",
                        "The catalog may have moved on since the id was issued.",
                    ));
                }
                let Some((model_id, query)) = cat.embedding_of(id).map_err(core_err)? else {
                    return Ok(SimilarAssets {
                        assets: Vec::new(),
                        embedded: false,
                        scores: Vec::new(),
                    });
                };
                let snapshot = cat.embedding_snapshot(&model_id).map_err(core_err)?;
                let eligible = cat.eligible_for_search(None).map_err(core_err)?;
                let ranked = snapshot
                    .index
                    .knn_eligible(&query, limit + 1, &eligible)
                    .into_iter()
                    .filter(|&(other, _)| other != id)
                    .take(limit)
                    .collect::<Vec<(i64, f32)>>();
                let ids: Vec<i64> = ranked.iter().map(|&(other, _)| other).collect();
                let facts = Facts::of_catalog(cat, &ids, &workspace)?;
                let assets = self.ui_summaries(&facts, cat, &ids)?;
                // Each summary's own score, looked up by id: the two lists cannot fall out of step.
                let scores = assets
                    .iter()
                    .map(|a| {
                        ranked
                            .iter()
                            .find(|&&(other, _)| other == a.id)
                            .map_or(0.0, |&(_, score)| score)
                    })
                    .collect();
                Ok(SimilarAssets {
                    assets,
                    embedded: true,
                    scores,
                })
            })
            .map_err(core_err)?
        })
    }

    pub(crate) fn ui_detail(&self, id: i64) -> Result<AssetDetail, ApiError> {
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let facts = Facts::of_catalog(cat, &[id], &workspace)?;
                let sources = source_names(cat.source_infos().map_err(core_err)?);
                self.detail_with(cat, &facts, id, &sources)
            })
            .map_err(core_err)?
        })
    }

    /// `asset_detail` from the asset's library row (`facts`) and the libraries' names.
    fn detail_with(
        &self,
        cat: &CatalogReader,
        facts: &Facts,
        id: i64,
        sources: &[(i64, String)],
    ) -> Result<AssetDetail, ApiError> {
        let abs_path = facts
            .path(id)
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned());
        let library_name = |source_id: i64| {
            sources
                .iter()
                .find(|(id, _)| *id == source_id)
                .map(|(_, name)| name.clone())
                .unwrap_or_default()
        };
        {
            let summary = self
                .ui_summaries(facts, cat, &[id])?
                .into_iter()
                .next()
                .ok_or_else(no_such_asset)?;
            let mut deps = cat.dependency_closure(&[id]).unwrap_or_default();
            deps.retain(|&d| d != id);
            let links = cat
                .related_assets(id)
                .map_err(core_err)?
                .into_iter()
                .map(|r| AssetLink {
                    id: r.edge_id,
                    kind: r.kind,
                    source: r.source,
                    state: r.state,
                    same_pack: r.same_pack.unwrap_or(false),
                    asset_id: r.asset_id,
                    name: r.name.or(r.declared_path.clone()).unwrap_or_default(),
                    declared_path: r.declared_path,
                    outbound: r.outbound,
                })
                .collect();
            let license = cat
                .effective_license(id)
                .map_err(core_err)?
                .map(|(name, url)| License { name, url });
            let library = LibraryRef {
                id: summary.source_id,
                name: library_name(summary.source_id),
            };
            Ok(AssetDetail {
                description: cat.asset_description(id).map_err(core_err)?,
                license,
                dependencies: Dependencies {
                    count: deps.len(),
                    asset_ids: deps,
                },
                library,
                links,
                collection_ids: cat.collections_of(id).map_err(core_err)?,
                abs_path,
                stage_failures: cat
                    .stage_failures_of(id)
                    .map_err(core_err)?
                    .into_iter()
                    .map(super::identify::failure_info)
                    .collect(),
                summary,
            })
        }
    }

    /// `staging_tray`, from the catalog in one read transaction.
    pub(crate) fn tray(&self) -> Result<StagingTray, ApiError> {
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let ids = cat.staged_library_ids().map_err(core_err)?;
                let facts = Facts::of_catalog(cat, &ids, &workspace)?;
                self.tray_with(cat, &facts, &ids)
            })
            .map_err(core_err)?
        })
    }

    /// The tray of `ids` (its live members, in tray order).
    fn tray_with(
        &self,
        cat: &CatalogReader,
        facts: &Facts,
        ids: &[i64],
    ) -> Result<StagingTray, ApiError> {
        {
            let project = cat
                .list_projects()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.is_active)
                .map(project_ref);
            let closure = if ids.is_empty() {
                Vec::new()
            } else {
                cat.dependency_closure(ids).map_err(core_err)?
            };
            let mut files: HashSet<i64> = closure.iter().copied().collect();
            files.extend(ids.iter().copied());
            let mut missing = 0;
            for &member in &files {
                missing += cat
                    .related_assets(member)
                    .map_err(core_err)?
                    .iter()
                    .filter(|r| r.outbound && r.state == "missing")
                    .count();
            }
            Ok(StagingTray {
                project,
                assets: self.ui_summaries(facts, cat, ids)?,
                closure: Closure {
                    files: files.len(),
                    missing,
                },
            })
        }
    }

    /// The asset's own file, readable now: on disk, or an in-pack payload pulled into the cache.
    fn readable_file(&self, id: i64) -> Result<PathBuf, ApiError> {
        let found = self.library_row(id, |cat, row, ws| {
            crate::read_sql::thumb_job(cat, row, Some(ws)).map_err(core_err)
        })?;
        let Some((row, job)) = found else {
            return Err(no_such_asset());
        };
        if let Some(p) = row.path.filter(|p| p.is_file()) {
            return Ok(p);
        }
        let cache = self.config().cache_dir.clone();
        Some(&job)
            .filter(|j| j.in_pack.is_some())
            .and_then(|j| crate::media::in_pack_scratch(j, &cache))
            .ok_or_else(|| {
                ApiError::new(
                    "not_local",
                    "the asset's file is not on this machine — its drive may be disconnected",
                )
            })
    }

    /// `asset_waveform`.
    pub(crate) fn waveform(&self, args: WaveformArgs) -> Result<Waveform, ApiError> {
        let bars = args.bars.unwrap_or(200);
        if !(16..=2000).contains(&bars) {
            return Err(invalid(format!(
                "bars must be between 16 and 2000, not {bars}"
            )));
        }
        let row = self.library_row(args.id, |_, _, _| Ok(()))?;
        if row.as_ref().and_then(|(r, _)| r.media_type()) != Some(MediaType::Audio) {
            return Err(if row.is_some() {
                ApiError::new(codes::INVALID, "only a sound has a waveform")
            } else {
                no_such_asset()
            });
        }
        let path = self.readable_file(args.id)?;
        let meta = crate::audio::load_waveform(&path, bars)
            .map_err(|why| refusal(codes::NOT_FOUND, "This sound could not be decoded.", &why))?;
        Ok(Waveform {
            peaks: meta.peaks,
            duration_s: meta.duration as f64,
        })
    }

    /// `recent_ops`.
    pub(crate) fn history(&self, limit: Option<usize>) -> Result<History, ApiError> {
        let limit = limit.unwrap_or(20).clamp(1, 200);
        let entry = |r: lodestash_core::catalog::OpLogRow| HistoryEntry {
            op_id: r.id,
            kind: r.op_kind,
            created_at: r.created_at,
        };
        self.with_reader(|cat| {
            Ok(History {
                undo: cat
                    .recent_ops(limit)
                    .map_err(core_err)?
                    .into_iter()
                    .map(entry)
                    .collect(),
                redo: cat
                    .redo_candidates(limit)
                    .map_err(core_err)?
                    .into_iter()
                    .map(entry)
                    .collect(),
            })
        })
    }

    /// `list_traits`.
    pub(crate) fn traits(&self) -> Result<Traits, ApiError> {
        let rows = self.with_reader(|cat| cat.list_vocabulary().map_err(core_err))?;
        let scope = |s: Option<&str>| {
            match s {
                None | Some("") => "any",
                Some("model_3d" | "material") => "model",
                Some("audio") => "sound",
                Some(_) => "image",
            }
            .to_string()
        };
        let (mut traits, mut tags) = (Vec::new(), Vec::new());
        for r in rows {
            let is_trait = r.is_trait;
            let row = TraitDef {
                id: r.id,
                scope: scope(r.scope.as_deref()),
                name: r.value,
                namespace: r.namespace,
                usage: r.usage_note.unwrap_or_default(),
                color: r.color,
                icon: r.icon,
                count: r.usage_count,
                manual_count: r.manual_count,
                ai_count: r.ai_count,
                teach: r.teach,
            };
            if is_trait {
                traits.push(row);
            } else if row.count > 0 {
                tags.push(row);
            }
        }
        tags.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        Ok(Traits { traits, tags })
    }

    /// `set_favorite`.
    pub(crate) fn favorite(&self, args: SetFavoriteArgs) -> Result<WriteAnswer, ApiError> {
        self.person(
            Op::SetFavorite {
                ids: args.asset_ids,
                on: args.on,
            },
            ("write_failed", "The favourite was not saved."),
        )
    }

    /// `trash_assets` (Remove) / `restore_assets` (Restore).
    pub(crate) fn trash(&self, ids: Vec<i64>, trashed: bool) -> Result<WriteAnswer, ApiError> {
        self.person(
            Op::SetTrashed { ids, trashed },
            ("write_failed", "The Trash was not changed."),
        )
    }

    /// `tag_assets` / `untag_assets` — as the person (`manual`).
    pub(crate) fn tag(&self, args: TagAssetsArgs, on: bool) -> Result<WriteAnswer, ApiError> {
        if args.value.trim().is_empty() {
            return Err(invalid("value must not be empty"));
        }
        self.person(
            Op::BulkTag {
                asset_ids: args.asset_ids,
                namespace: args.namespace,
                value: args.value,
                on,
            },
            ("write_failed", "The tag was not saved."),
        )
    }

    /// `collection_add` / `collection_remove` — one membership per asset; not undoable.
    pub(crate) fn membership(
        &self,
        args: CollectionAssetsArgs,
        add: bool,
    ) -> Result<WriteAnswer, ApiError> {
        let known = self.with_reader(|cat| {
            Ok(cat
                .list_collections()
                .map_err(core_err)?
                .iter()
                .any(|c| c.id == args.collection_id))
        })?;
        if !known {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("no collection has id {}", args.collection_id),
            ));
        }
        let mut changed = 0;
        for asset_id in args.asset_ids {
            let op = if add {
                Op::CollectionAddAsset {
                    collection_id: args.collection_id,
                    asset_id,
                }
            } else {
                Op::CollectionRemoveAsset {
                    collection_id: args.collection_id,
                    asset_id,
                }
            };
            changed += self
                .write_as(
                    &lodestash_protocol::Caller::Ui,
                    op,
                    ("write_failed", "The collection was not changed."),
                )?
                .changed;
        }
        Ok(WriteAnswer {
            op_id: None,
            changed,
            gen: self.catalog_generation(),
        })
    }

    /// `ignore_link` / `restore_link`.
    pub(crate) fn link(&self, edge_id: i64, ignored: bool) -> Result<WriteAnswer, ApiError> {
        self.person(
            Op::SetLinkIgnored { edge_id, ignored },
            ("write_failed", "The link was not changed."),
        )
    }

    /// `undo` / `redo` — the op named, nothing else.
    pub(crate) fn replay(&self, op_id: i64, undo: bool) -> Result<WriteAnswer, ApiError> {
        let op = if undo {
            Op::RevertOp { op_id }
        } else {
            Op::RedoOp { op_id }
        };
        let mut answer = self.person(op, ("write_failed", "That edit cannot be replayed."))?;
        answer.op_id = Some(op_id);
        Ok(answer)
    }

    /// `update_settings` — saved, applied live, answered as stored.
    pub(crate) fn save_settings(&self, settings: Settings) -> Result<Settings, ApiError> {
        let ports = crate::mcp_server::PORTS;
        if let Some(port) = settings.agents.mcp_http_port.filter(|p| !ports.contains(p)) {
            return Err(super::invalid(format!(
                "mcp_http_port {port} is not one the MCP server may use — choose one from {} to {}",
                ports.start(),
                ports.end()
            )));
        }
        if let Some(policy) = settings.agents.mcp_vocabulary_policy.as_deref() {
            if lodestash_core::catalog::VocabularyPolicy::parse(policy).is_none() {
                return Err(super::invalid(format!(
                    "mcp_vocabulary_policy {policy:?} is not open, controlled or \
                     extend_with_approval"
                )));
            }
        }
        // A blank id clears it; any other is held to the producer rule (R9) — never one of the
        // app's own taggers' names, which a `replace_producer` write would then replace.
        let producer = settings.agents.agent_producer_id.as_deref().map(str::trim);
        if let Some(why) = producer
            .filter(|id| !id.is_empty())
            .and_then(lodestash_core::catalog::agent_producer_problem)
        {
            return Err(super::invalid(format!("agent_producer_id: {why}")));
        }
        if let Some(list) = settings.agents.agent_destinations.as_deref() {
            if list.len() > MAX_AGENT_DESTINATIONS {
                return Err(super::invalid(format!(
                    "{} agent destinations: at most {MAX_AGENT_DESTINATIONS}",
                    list.len()
                )));
            }
            if let Some(d) = list
                .iter()
                .find(|d| d.name.trim().chars().count() > MAX_DESTINATION_NAME)
            {
                return Err(super::invalid(format!(
                    "the agent destination name {:?} is longer than {MAX_DESTINATION_NAME} \
                     characters",
                    d.name.trim()
                )));
            }
        }
        let stored = self.config_store().set_settings(settings).map_err(|e| {
            ApiError::new(
                codes::UNAVAILABLE,
                format!("the settings were not saved: {e}"),
            )
        })?;
        Ok(stored)
    }

    /// `update_project`.
    pub(crate) fn project_prefs(&self, args: UpdateProjectArgs) -> Result<ProjectRef, ApiError> {
        let id = args.project_id;
        let r = self.writer().run_as(
            Op::SetProjectPrefs {
                project_id: id,
                color: args.color,
                dest_subfolder: args.dest_subfolder,
            },
            crate::changes::Origin::User,
        );
        if let Err(e) = r {
            // The writer's refusal carries core's sentence; an unknown project is `not_found`.
            let text = e.to_string();
            return Err(if text.contains("no project has id") {
                ApiError::new(codes::NOT_FOUND, text)
            } else {
                super::write_err(e, ("invalid_argument", "The project was not changed."))
            });
        }
        self.with_reader(|cat| {
            cat.list_projects()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.id == id)
                .map(project_ref)
                .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no project has id {id}")))
        })
    }

    /// `delete_asset_files` (ADR-0027): the files the person confirmed, to the recycle bin.
    pub(crate) fn delete_files(&self, args: DeleteFilesArgs) -> Result<DeleteAnswer, ApiError> {
        if args.asset_ids.is_empty() || args.asset_ids.len() != args.confirmed_paths.len() {
            return Err(invalid(
                "name one confirmed path per asset, in the same order as asset_ids",
            ));
        }
        let (targets, roots) = self.delete_targets(&args.asset_ids)?;
        // What the confirmation showed must be where each file is now; the writer checks again in
        // the turn that deletes (DATA-MODEL §9).
        for (t, shown) in targets.iter().zip(&args.confirmed_paths) {
            let now = t.abs_path.as_deref().map(Path::to_string_lossy);
            if let Some(now) = now.filter(|now| now.as_ref() != shown.as_str()) {
                return Err(ApiError::new(
                    codes::CONFLICT,
                    format!(
                        "asset {} is at {now} now, not at the {shown} that was confirmed — \
                         nothing was deleted",
                        t.asset_id
                    ),
                ));
            }
        }
        let r = self.write_as(
            &lodestash_protocol::Caller::Ui,
            Op::DeleteFromDisk {
                targets,
                roots,
                workspace: Some(self.config().workspace_dir.clone()),
                bin: self.recycle_bin(),
            },
            ("write_failed", "Nothing was deleted."),
        )?;
        Ok(DeleteAnswer {
            op_id: None,
            changed: r.changed,
            gen: self.catalog_generation(),
            outcomes: r
                .outcomes
                .into_iter()
                .map(|o| FileOutcome {
                    asset_id: o.asset_id,
                    result: o.result.to_string(),
                    reason: o.reason,
                })
                .collect(),
        })
    }

    /// What Delete acts on for `ids` (each library row's file and library), and the library
    /// roots that bound it — read from the catalog in one transaction. An id that is no library
    /// row is left out; the writer's fence decides about the rest in the turn that deletes.
    pub(crate) fn delete_targets(
        &self,
        ids: &[i64],
    ) -> Result<(Vec<crate::writer::Target>, Vec<PathBuf>), ApiError> {
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let rows = crate::read_sql::rows(cat, ids, Some(&workspace)).map_err(core_err)?;
                let targets = ids
                    .iter()
                    .filter_map(|id| {
                        let row = rows.get(id)?;
                        Some(crate::writer::Target {
                            asset_id: *id,
                            abs_path: row.path.clone(),
                            source_root: Some(PathBuf::from(&row.facts.source_root)),
                            rel_path: row.facts.rel_path.clone(),
                        })
                    })
                    .collect();
                let roots = cat
                    .source_infos()
                    .map_err(core_err)?
                    .into_iter()
                    .map(|s| PathBuf::from(s.root_path))
                    .collect();
                Ok((targets, roots))
            })
            .map_err(core_err)?
        })
    }

    /// The file `reveal_asset` / `open_asset` act on: the library row's own, on this machine.
    pub(crate) fn shown_path(&self, id: i64) -> Result<PathBuf, ApiError> {
        let Some((row, ())) = self.library_row(id, |_, _, _| Ok(()))? else {
            return Err(no_such_asset());
        };
        row.path.filter(|p| p.is_file()).ok_or_else(not_local_file)
    }

    /// `reveal_asset` / `open_asset` — the file on disk, through the shell's desktop.
    pub(crate) fn show(&self, id: i64, reveal: bool) -> Result<Done, ApiError> {
        let desktop = self.desktop()?;
        let path = self.shown_path(id)?;
        let done = if reveal {
            desktop.reveal(&path)
        } else {
            desktop.open(&path)
        };
        done.map(|_| Done {})
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))
    }

    /// `pick_folder`.
    pub(crate) fn folder_dialog(&self, title: Option<String>) -> Result<PickedFolder, ApiError> {
        let desktop = self.desktop()?;
        let title = title.unwrap_or_else(|| "Choose a folder".into());
        desktop
            .pick_folder(&title)
            .map(|p| PickedFolder {
                path: p.map(|p| p.to_string_lossy().into_owned()),
            })
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))
    }
}

/// The tag facet: one entry per value, most used first — the facet filters by value
/// (`query_assets.tags`).
fn tag_counts(cat: &CatalogReader) -> Result<Vec<KeyCount>, ApiError> {
    let mut tags: Vec<KeyCount> = Vec::new();
    for (_, value, count) in cat.tag_usage(500).map_err(core_err)? {
        let count = count.max(0) as usize;
        match tags.iter_mut().find(|t| t.key == value) {
            Some(seen) => seen.count = seen.count.max(count),
            None => tags.push(KeyCount { key: value, count }),
        }
    }
    Ok(tags)
}

/// `(id, name)` of each library.
fn source_names(sources: Vec<lodestash_core::catalog::SourceInfo>) -> Vec<(i64, String)> {
    sources.into_iter().map(|s| (s.id, s.name)).collect()
}

fn not_local_file() -> ApiError {
    ApiError::new(
        "not_local",
        "the asset has no file of its own on this machine (inside a pack, or its drive is \
         disconnected)",
    )
}

/// The libraries facet, by name.
fn library_counts_of(sources: Vec<lodestash_core::catalog::SourceInfo>) -> Vec<LibraryCount> {
    sources
        .into_iter()
        .map(|src| LibraryCount {
            id: src.id,
            name: src.name,
            kind: src.kind,
            state: src.state,
            count: src.asset_count.max(0) as usize,
        })
        .collect()
}

fn project_ref(p: lodestash_core::catalog::ProjectRow) -> ProjectRef {
    ProjectRef {
        id: p.id,
        name: p.name,
        engine: "unity".into(),
        engine_version: p.unity_version,
        dest_subfolder: p.dest_subfolder,
        color: p.color,
        is_active: p.is_active,
    }
}
