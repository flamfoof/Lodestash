//! Packages and the import dialog (v2 P7 API plan, slice 5; UI-SPEC §4, §15, FEATURES §5.2).
//!
//! **Discovery is the engine's memory, not the client's.** Reading a `.unitypackage`'s manifest
//! means decompressing the whole archive, so the folder scan is a job, and what it found — each
//! pack's manifest locators included — is kept here, keyed by the folder. `import_packages` then
//! names packs by their archive path and the locators come from that record: the archive is not
//! read twice, and a client never supplies offsets the writer would trust.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lodestash_core::catalog::PackageEntryRecord;
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, identify::job_status, lock};
use crate::jobs::Outcome;
use crate::writer::{ImportPack, Op};
use crate::Engine;

/// What one discovery of a folder found: each pack as the dialog lists it, with its locators.
pub(crate) type Discovery = Vec<(DiscoveredPackage, Vec<PackageEntryRecord>)>;

/// `package_entries`' page when the request names none, and the most it may ask for. A pack of
/// more entries is paged (`offset` / `next_offset`) or narrowed to a folder from `folders`.
const ENTRIES_PAGE: usize = 500;
const ENTRIES_PAGE_MAX: usize = 5000;

/// The largest archive entry `package_entry_preview` reads (32 MiB) — this build's bound, checked
/// against the size the archive declares before the archive is opened.
pub(super) const ENTRY_PREVIEW_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// The preview's longest side, in pixels.
const ENTRY_PREVIEW_PX: u32 = 512;
/// The largest model entry `package_entry_preview` reads (64 MiB, `mesh::load_untrusted`'s own
/// bound) — checked against the size the archive declares before the archive is opened.
pub(super) const ENTRY_MODEL_MAX_BYTES: u64 = lodestash_ingest::mesh::UNTRUSTED_MODEL_MAX_BYTES;

/// What `package_entry_preview` draws of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawn {
    /// An image or texture (not a PSD): decoded, bounded.
    Picture,
    /// An FBX, OBJ or GLB: parsed from memory, bounded, rendered as a model's thumbnail is.
    Model,
}

/// Whether `package_entry_preview` draws the entry at `pathname` before it is extracted — and if
/// not, why not, in words the pack browser can show (a prefab, a script, a model format read
/// only from disk).
pub(crate) fn entry_drawn(pathname: &str) -> Result<Drawn, String> {
    use lodestash_core::types::MediaType;
    let path = Path::new(pathname);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match lodestash_ingest::detect::by_extension(path) {
        Some(MediaType::Image | MediaType::Texture) if ext != "psd" => Ok(Drawn::Picture),
        Some(MediaType::Model3d) if lodestash_ingest::mesh::untrusted_model_ext(&ext) => {
            Ok(Drawn::Model)
        }
        Some(MediaType::Model3d) => Err(format!(
            "a .{ext} model is drawn once it is extracted — FBX, OBJ and GLB are drawn from the \
             archive"
        )),
        _ => Err(match ext.as_str() {
            "prefab" => "a prefab has no picture of its own before it is extracted — Unity \
                         assembles it from other entries"
                .to_string(),
            "cs" | "js" | "boo" | "shader" | "hlsl" | "cginc" | "compute" | "asmdef" | "dll" => {
                "a script or shader is code — it has no picture".to_string()
            }
            "psd" => "a .psd is drawn once it is extracted".to_string(),
            _ => "it has no preview before it is extracted — only a picture or a model (FBX, OBJ, \
                  GLB) is drawn from the archive"
                .to_string(),
        }),
    }
}

/// One recorded entry as the pack browser lists it: its media type is its asset's, else what a
/// scan would make of its name; its pixel size and length are its asset's once appraised, else what
/// its payload's header said when the manifest was read (M43).
pub(crate) fn pack_entry(r: lodestash_core::catalog::PackageEntryRow) -> PackEntry {
    let media_type = r.media_type.or_else(|| {
        r.pathname.as_deref().and_then(|p| {
            lodestash_ingest::detect::by_extension(Path::new(p)).map(|m| m.code().to_string())
        })
    });
    PackEntry {
        guid: r.guid,
        pathname: r.pathname,
        size_bytes: r.size_bytes,
        asset_id: r.asset_id,
        extracted: r.extracted,
        media_type,
        width_px: r.width_px,
        height_px: r.height_px,
        duration_ms: r.duration_ms,
        color_space: r.color_space,
    }
}

/// The folders holding `paths` (manifest pathnames, `/`-separated) at or under `under` (all
/// when `None`), in path order, with how many entries are directly in each and at or under it.
/// One pass over the paths; nothing here is quadratic in a pack's size.
pub(crate) fn entry_folders(paths: &[String], under: Option<&str>) -> Vec<PackDirNode> {
    use std::collections::{BTreeMap, HashSet};
    let under = under
        .map(|f| f.trim().trim_end_matches('/'))
        .filter(|f| !f.is_empty());
    let keep = |dir: &str| match under {
        None => true,
        Some(u) => dir == u || dir.strip_prefix(u).is_some_and(|r| r.starts_with('/')),
    };
    // folder -> (direct, recursive)
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for path in paths {
        let Some((parent, _)) = path.rsplit_once('/') else {
            continue; // an entry at the archive's root is in no folder
        };
        if parent.is_empty() {
            continue;
        }
        for (i, _) in parent.match_indices('/').chain([(parent.len(), "")]) {
            let dir = &parent[..i];
            if !dir.is_empty() && keep(dir) {
                counts.entry(dir).or_default().1 += 1;
            }
        }
        if keep(parent) {
            counts.entry(parent).or_default().0 += 1;
        }
    }
    let parents: HashSet<&str> = counts
        .keys()
        .filter_map(|d| d.rsplit_once('/').map(|(p, _)| p))
        .collect();
    counts
        .into_iter()
        .map(|(path, (direct, recursive))| PackDirNode {
            path: path.to_string(),
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            depth: path.matches('/').count() + 1,
            direct,
            recursive,
            has_children: parents.contains(path),
        })
        .collect()
}

/// The key a folder's discovery is kept under: its path, case and separators aside.
fn folder_key(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// An absolute folder that exists, or `422`.
fn folder(path: &str) -> Result<PathBuf, ApiError> {
    let root = PathBuf::from(path);
    if path.trim().is_empty() || !root.is_absolute() || !root.is_dir() {
        return Err(ApiError::new(
            codes::INVALID,
            format!("{path:?} is not an absolute path to a folder"),
        ));
    }
    Ok(root)
}

/// Read every pack under `root` (FEATURES §5.2): its manifest for the locators, the classifiable
/// entry count and the dominant content category; its version; and whether the catalog already
/// has a pack of that name. `keep_going` is asked between packs.
fn discover(
    root: &Path,
    known: &HashMap<String, String>,
    advance: &dyn Fn(),
    keep_going: &dyn Fn() -> bool,
) -> Discovery {
    use lodestash_ingest::unitypackage;
    let mut out = Vec::new();
    for p in lodestash_ingest::asset_store::discover(root) {
        if !keep_going() {
            break;
        }
        let entries: Vec<PackageEntryRecord> = unitypackage::read_manifest(&p.path)
            .map(|m| {
                m.iter()
                    .map(|e| PackageEntryRecord {
                        guid: e.guid.clone(),
                        pathname: e.pathname.clone(),
                        tar_offset: e.asset_offset.map(|o| o as i64),
                        size_bytes: e.asset_size.map(|s| s as i64),
                        color_space: e.meta.color_space.map(|c| c.code().to_string()),
                        measure: e.measure,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let assets = entries
            .iter()
            .filter(|e| {
                e.pathname.as_deref().is_some_and(|pn| {
                    lodestash_ingest::detect::by_extension(Path::new(pn)).is_some()
                })
            })
            .count();
        // The version needs a second, targeted pass; a pack with no `package.json` has none.
        let version = if entries.is_empty() {
            None
        } else {
            let meta_entries: Vec<unitypackage::PackageEntry> = entries
                .iter()
                .map(|e| unitypackage::PackageEntry {
                    guid: e.guid.clone(),
                    pathname: e.pathname.clone(),
                    asset_size: e.size_bytes.map(|s| s as u64),
                    ..Default::default()
                })
                .collect();
            unitypackage::read_package_meta(&p.path, &meta_entries)
                .ok()
                .and_then(|m| m.version)
        };
        let row = DiscoveredPackage {
            category: crate::scan::dominant_content_category(&entries).map(str::to_owned),
            duplicate_of: known
                .get(&crate::scan::normalize_pack_name(&p.name))
                .cloned(),
            group: p.group,
            publisher: p.publisher,
            name: p.name,
            abs_path: p.path.to_string_lossy().into_owned(),
            size_bytes: p.size_bytes,
            version,
            assets,
        };
        out.push((row, entries));
        advance();
    }
    out
}

fn package_row(p: crate::read_sql::PackageRow) -> PackageRow {
    PackageRow {
        id: p.id,
        name: p.name,
        publisher: p.publisher,
        category: p.category,
        count: p.count,
        unidentified: p.unidentified,
        bytes: p.bytes,
        triangles: p.triangles,
        by_type: p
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
        pinned: p.pinned,
        keep_cached: p.keep_cached,
        package_path: p.package_path,
        archive_present: p.archive_present,
        extracted: p.extracted,
        version: p.version,
        license: p.license,
        license_url: p.license_url,
    }
}

fn dir_node(n: crate::read_sql::PackDirNode) -> PackDirNode {
    PackDirNode {
        path: n.path,
        name: n.name,
        depth: n.depth,
        direct: n.direct,
        recursive: n.recursive,
        has_children: n.has_children,
    }
}

impl Engine {
    /// The pack `id` as the catalog lists it, or `404`.
    fn package_name(&self, id: i64) -> Result<String, ApiError> {
        self.with_reader(|cat| cat.list_packages().map_err(core_err))?
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.name)
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no package has id {id}")))
    }

    /// `package_overview`, from grouped counts (`read_sql::packages`).
    pub(crate) fn package_overview(&self) -> Result<PackageOverview, ApiError> {
        let rows =
            self.with_library_reader(|cat| crate::read_sql::packages(cat).map_err(core_err))?;
        Ok(PackageOverview {
            packages: rows.into_iter().map(package_row).collect(),
        })
    }

    /// `package_tree`.
    pub(crate) fn package_tree(&self, id: i64) -> Result<PackageTree, ApiError> {
        let name = self.package_name(id)?;
        let nodes = self.with_library_reader(|cat| {
            crate::read_sql::pack_tree_of(cat, id, &name).map_err(core_err)
        })?;
        Ok(PackageTree {
            folders: nodes.into_iter().map(dir_node).collect(),
        })
    }

    /// `package_details` — UI-SPEC §15's TAGS IN THIS PACK, HEAVIEST IN PACK and imports, from
    /// the catalog in one read transaction.
    pub(crate) fn package_details(&self, id: i64) -> Result<PackageDetails, ApiError> {
        self.package_name(id)?; // 404 for a pack the catalog does not list
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let d = crate::read_sql::pack_details(cat, id, 12, 3).map_err(core_err)?;
                let facts = super::library::Facts::of_catalog(cat, &d.heaviest, &workspace)?;
                self.details_with(cat, id, d, &facts)
            })
            .map_err(core_err)?
        })
    }

    fn details_with(
        &self,
        cat: &lodestash_core::catalog::CatalogReader,
        id: i64,
        d: crate::read_sql::PackDetails,
        facts: &super::library::Facts,
    ) -> Result<PackageDetails, ApiError> {
        let active_project = cat
            .list_projects()
            .map_err(core_err)?
            .into_iter()
            .find(|p| p.is_active)
            .map(|p| p.name);
        Ok(PackageDetails {
            package_id: id,
            tags: d
                .tags
                .into_iter()
                .map(|(tag, count)| PackTag { tag, count })
                .collect(),
            heaviest: self.ui_summaries(facts, cat, &d.heaviest)?,
            active_project,
            imported_to_active: d.imported_to_active,
            imported_anywhere: d.imported_anywhere,
        })
    }

    /// `sync_package` — re-read one pack's archive, as a job (UI-SPEC §4, a Unity card's
    /// **↻ Sync**). The archive is read, never written; the catalog gains the entries it holds
    /// now and the assets that are new, and loses nothing (`PackSynced.gone` counts what left).
    pub(crate) fn sync_package(&self, id: i64) -> Result<JobStatus, ApiError> {
        let pkg = self
            .with_reader(|cat| cat.list_packages().map_err(core_err))?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no package has id {id}")))?;
        let archive = PathBuf::from(&pkg.package_path);
        if !archive.is_file() {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "{}'s archive is missing ({}) — Retarget… it first",
                    pkg.name, pkg.package_path
                ),
            ));
        }
        let label = format!("Sync {}", pkg.name);
        if let Some(running) = self
            .jobs()
            .list()
            .into_iter()
            .find(|j| j.kind == "sync" && j.label == label && !j.state().is_terminal())
        {
            return job_status(&running);
        }
        let (handles, guard) = self.jobs().open(label, "sync", true);
        let (engine, job) = (self.clone(), handles.job.clone());
        std::thread::spawn(move || {
            let report = |done: u64, total: u64| {
                job.set_counts(done, total);
                !job.is_cancelled()
            };
            let read =
                lodestash_ingest::unitypackage::read_manifest_with_progress(&archive, &report);
            if job.is_cancelled() {
                guard.finish(Outcome::Cancelled { changed: 0 });
                return;
            }
            let entries: Vec<PackageEntryRecord> = match read {
                Ok(m) if !m.is_empty() => m
                    .iter()
                    .map(|e| PackageEntryRecord {
                        guid: e.guid.clone(),
                        pathname: e.pathname.clone(),
                        tar_offset: e.asset_offset.map(|o| o as i64),
                        size_bytes: e.asset_size.map(|s| s as i64),
                        color_space: e.meta.color_space.map(|c| c.code().to_string()),
                        measure: e.measure,
                    })
                    .collect(),
                Ok(_) => {
                    guard.finish(Outcome::Failed(format!(
                        "{} holds no entries",
                        archive.display()
                    )));
                    return;
                }
                Err(e) => {
                    guard.finish(Outcome::Failed(format!(
                        "{} could not be read as a package: {e}",
                        archive.display()
                    )));
                    return;
                }
            };
            let written = engine.writer().run_as(
                Op::SyncPack {
                    package_id: id,
                    entries,
                },
                crate::Origin::User,
            );
            match written {
                Ok(r) => {
                    if let Some(report) = r.report {
                        job.set_result(report);
                    }
                    guard.finish(Outcome::Done { changed: r.changed });
                }
                Err(e) => guard.finish(Outcome::Failed(e.to_string())),
            }
        });
        job_status(&handles.job)
    }

    /// `package_entries` — the pack's recorded entries, by folder (UI-SPEC §0.2's pack browser):
    /// one page of them, and on the first page the folders they are in, with counts.
    pub(crate) fn package_entries(&self, args: PackEntriesArgs) -> Result<PackEntries, ApiError> {
        self.package_name(args.package_id)?;
        let limit = args
            .limit
            .unwrap_or(ENTRIES_PAGE)
            .clamp(1, ENTRIES_PAGE_MAX);
        let offset = args.offset.unwrap_or(0);
        let folder = args.folder.as_deref();
        let (rows, total, paths) = self.with_reader(|cat| {
            let (rows, total) = cat
                .package_entry_rows(args.package_id, folder, offset, limit)
                .map_err(core_err)?;
            let paths = if offset == 0 {
                cat.package_entry_pathnames(args.package_id, folder)
                    .map_err(core_err)?
            } else {
                Vec::new()
            };
            Ok((rows, total, paths))
        })?;
        let shown = offset.saturating_add(rows.len());
        Ok(PackEntries {
            package_id: args.package_id,
            entries: rows.into_iter().map(pack_entry).collect(),
            total,
            next_offset: (shown < total).then_some(shown),
            folders: entry_folders(&paths, folder),
        })
    }

    /// `package_entry_preview` — a PNG thumbnail of one picture or model entry, read out of the
    /// archive before anything is extracted (UI-SPEC §0.2's browse view). Read only, and bounded
    /// by this build, never by what the archive declares: an entry over its kind's bound
    /// ([`ENTRY_PREVIEW_MAX_BYTES`] for a picture, [`ENTRY_MODEL_MAX_BYTES`] for a model) is
    /// refused before the archive is opened, the payload read is verified against its own tar
    /// header (`read_entry_payload`), a picture's decode refuses one over 8192 px a side before
    /// allocating it, and a model's parse is `mesh::load_untrusted`'s (memory, triangle and
    /// no-other-file bounds) — drawn the way an extracted model's thumbnail is. The work takes a
    /// heavy-work slot. Nothing is written but the thumbnail, in the preview cache. Anything else
    /// — a prefab, a script — is `404` with the reason it has no picture ([`no_entry_preview`]).
    pub(crate) fn package_entry_preview(
        &self,
        args: PackEntryArgs,
    ) -> Result<FileAnswer, ApiError> {
        use lodestash_ingest::unitypackage::{read_entry_payload, PayloadError};
        let name = self.package_name(args.package_id)?;
        let (pkg, entry) = self.with_reader(|cat| {
            let pkg = cat
                .list_packages()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.id == args.package_id)
                .ok_or_else(|| ApiError::new(codes::NOT_FOUND, "no such package"))?;
            let entry = cat
                .package_entry_locator(args.package_id, &args.guid)
                .map_err(core_err)?;
            Ok((pkg, entry))
        })?;
        let entry = entry.ok_or_else(|| {
            ApiError::new(
                codes::NOT_FOUND,
                format!(
                    "{} is not a recorded entry of {name} — Sync the pack first",
                    args.guid
                ),
            )
        })?;
        let pathname = entry.pathname.clone().unwrap_or_default();
        let ext = Path::new(&pathname)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase());
        let drawn = entry_drawn(&pathname)
            .map_err(|why| ApiError::new(codes::NOT_FOUND, format!("{pathname:?}: {why}")))?;
        let (Some(offset), Some(size)) = (entry.tar_offset, entry.size_bytes) else {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "{name}'s record of {pathname:?} has no locator — it is not in the archive \
                     its last Sync read; Sync the pack"
                ),
            ));
        };
        let (offset, size) = (offset.max(0) as u64, size.max(0) as u64);
        let bound = match drawn {
            Drawn::Picture => ENTRY_PREVIEW_MAX_BYTES,
            Drawn::Model => ENTRY_MODEL_MAX_BYTES,
        };
        if size > bound {
            return Err(ApiError::new(
                codes::TOO_LARGE,
                format!(
                    "{pathname:?} is {size} bytes; an entry like it is previewed up to {bound}"
                ),
            ));
        }
        let archive = PathBuf::from(&pkg.package_path);
        // The archive's own length and time are in the key: a replaced archive is read again.
        let key = super::entries::entry_cache_key(&pkg, &entry.guid, offset, size)?;
        if drawn == Drawn::Model {
            return self.entry_model_preview(archive, entry.guid, offset, size, &key, pathname);
        }
        let dest = self
            .config()
            .cache_dir
            .join(format!("entry_{key}_{ENTRY_PREVIEW_PX}.png"));
        if !dest.is_file() {
            // An inflate up to the entry and a decode: archive work, under the same slots and
            // deadline as every other heavy read (ENGINE-API §8.2), so the browser cannot start
            // an unbounded number of them.
            let (guid, out) = (entry.guid.clone(), dest.clone());
            self.heavy(move || {
                let bytes = read_entry_payload(&archive, &guid, offset, size).map_err(|e| {
                    let code = match e {
                        PayloadError::TooLarge { .. } => codes::TOO_LARGE,
                        PayloadError::Io(_) => codes::UNAVAILABLE,
                        PayloadError::ArchiveMissing(_) | PayloadError::SourceChanged(_) => {
                            codes::CONFLICT
                        }
                    };
                    ApiError::new(code, e.to_string())
                })?;
                lodestash_ingest::thumb::generate_from_untrusted_bytes(
                    &bytes,
                    ext.as_deref(),
                    &out,
                    ENTRY_PREVIEW_PX,
                )
                .map_err(|e| {
                    ApiError::new(
                        codes::INVALID,
                        format!("{pathname:?} could not be read as an image: {e}"),
                    )
                })?;
                Ok(())
            })?;
        }
        Ok(FileAnswer {
            path: dest,
            content_type: "image/png".into(),
        })
    }

    /// [`Self::package_entry_preview`] of a model entry: its payload read and verified, parsed from
    /// memory within `mesh::load_untrusted`'s bounds, drawn as an extracted model's thumbnail is
    /// (`thumb::generate_model_from_untrusted_bytes`: the hero view, the proxy budget of the
    /// person's preview quality), cached under the entry's key and that budget. Under a heavy-work
    /// slot. A model with nothing to draw is `422`; one past the triangle bound `413`.
    fn entry_model_preview(
        &self,
        archive: PathBuf,
        guid: String,
        offset: u64,
        size: u64,
        key: &str,
        pathname: String,
    ) -> Result<FileAnswer, ApiError> {
        use lodestash_ingest::unitypackage::read_entry_payload;
        let budget = self
            .config_store()
            .read(|c| c.preview_quality)
            .proxy_budget();
        let dest = self.config().cache_dir.join(format!(
            "entry_{key}_{ENTRY_PREVIEW_PX}_{}.png",
            budget.tag()
        ));
        if !dest.is_file() {
            let out = dest.clone();
            self.heavy(move || {
                let bytes = read_entry_payload(&archive, &guid, offset, size)
                    .map_err(super::entries::payload_err)?;
                let ext = Path::new(&pathname)
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                lodestash_ingest::thumb::generate_model_from_untrusted_bytes(
                    &bytes,
                    &ext,
                    &out,
                    ENTRY_PREVIEW_PX,
                    budget,
                )
                .map(|_| ())
                .map_err(|why| {
                    let code = if lodestash_ingest::mesh::is_too_many_tris(&why) {
                        codes::TOO_LARGE
                    } else {
                        codes::INVALID
                    };
                    let why = if lodestash_ingest::mesh::is_no_meshes(&why) {
                        "it holds no triangle mesh to draw".to_string()
                    } else {
                        why
                    };
                    ApiError::new(
                        code,
                        format!("{pathname:?} could not be drawn as a model: {why}"),
                    )
                })
            })?;
        }
        Ok(FileAnswer {
            path: dest,
            content_type: "image/png".into(),
        })
    }

    /// `package_entry_mesh` — a model entry's geometry as `LSM1` for the pack browser's orbit view,
    /// read out of the archive **before it is extracted** (designs 14 §3): an entry of a sealed pack
    /// has no asset, so `asset_mesh` cannot name it. Bounded exactly as `asset_mesh`'s in-pack path
    /// is: recorded over [`super::files::VIEW_MODEL_MAX_BYTES`] (64 MiB) it is `413 too_large`
    /// before the archive is opened; the payload is the verified surgical pull (`pull_in_pack`: its
    /// tar header checked against the recorded GUID and size, the archive's identity in the scratch
    /// key) under a heavy-work slot (§8.2: `busy`, `deadline_exceeded`); and it is parsed from
    /// memory by `mesh::load_untrusted_slotted` — no other file opened, the triangle and allocator
    /// bounds. **Untextured:** a slot is painted from the catalog's graph, which only an asset has,
    /// so the viewer asks for no texture. Anything but an FBX, OBJ or GLB entry is `404`, with why;
    /// an entry whose locator a Sync cleared `409`. Nothing is extracted and no asset is minted.
    pub(crate) fn package_entry_mesh(&self, args: PackEntryArgs) -> Result<FileAnswer, ApiError> {
        let name = self.package_name(args.package_id)?;
        let (pkg, entry) = self.with_reader(|cat| {
            let pkg = cat
                .list_packages()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.id == args.package_id)
                .ok_or_else(|| ApiError::new(codes::NOT_FOUND, "no such package"))?;
            let entry = cat
                .package_entry_locator(args.package_id, &args.guid)
                .map_err(core_err)?;
            Ok((pkg, entry))
        })?;
        let entry = entry.ok_or_else(|| {
            ApiError::new(
                codes::NOT_FOUND,
                format!(
                    "{} is not a recorded entry of {name} — Sync the pack first",
                    args.guid
                ),
            )
        })?;
        let pathname = entry.pathname.clone().unwrap_or_default();
        match entry_drawn(&pathname) {
            Ok(Drawn::Model) => {}
            Ok(Drawn::Picture) => {
                return Err(ApiError::new(
                    codes::NOT_FOUND,
                    format!("{pathname:?}: a picture has no mesh — its preview is its picture"),
                ))
            }
            Err(why) => {
                return Err(ApiError::new(
                    codes::NOT_FOUND,
                    format!("{pathname:?}: {why}"),
                ))
            }
        }
        let (Some(offset), Some(size)) = (entry.tar_offset, entry.size_bytes) else {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "{name}'s record of {pathname:?} has no locator — it is not in the archive \
                     its last Sync read; Sync the pack"
                ),
            ));
        };
        let ext = Path::new(&pathname)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let pulled = self.pull_for_view(
            lodestash_core::catalog::InPackEntry {
                package_path: pkg.package_path,
                guid: entry.guid,
                offset,
                size,
                ext: ext.clone(),
            },
            super::files::VIEW_MODEL_MAX_BYTES,
            "model",
        )?;
        crate::media::untrusted_mesh_file(&pulled, &ext, &self.config().cache_dir)
            .map(|path| FileAnswer {
                path,
                content_type: "application/octet-stream".into(),
            })
            .map_err(super::files::media_err)
    }

    /// `extract_package_entries` — pull chosen entries into the workspace, as a job (UI-SPEC
    /// §0.2 surgical extraction). The archive is only read; the pack is not recorded as
    /// unpacked, since a selection is not the whole of it.
    pub(crate) fn extract_entries(
        &self,
        caller: &lodestash_protocol::Caller,
        args: ExtractEntriesArgs,
    ) -> Result<JobStatus, ApiError> {
        let name = self.package_name(args.package_id)?;
        if args.guids.is_empty() || args.guids.len() > 1000 {
            return Err(super::invalid("guids must name 1 to 1000 entries"));
        }
        let pkg = self
            .with_reader(|cat| cat.list_packages().map_err(core_err))?
            .into_iter()
            .find(|p| p.id == args.package_id)
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, "no such package"))?;
        if !Path::new(&pkg.package_path).is_file() {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!("{name}'s archive is missing — Retarget… it first"),
            ));
        }
        // Every GUID must be one of this pack's recorded entries: nothing is guessed.
        let (known, _) = self.with_reader(|cat| {
            cat.package_entry_rows(args.package_id, None, 0, i64::MAX as usize)
                .map_err(core_err)
        })?;
        let known: std::collections::HashSet<&str> =
            known.iter().map(|e| e.guid.as_str()).collect();
        if let Some(stranger) = args.guids.iter().find(|g| !known.contains(g.as_str())) {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("{stranger} is not a recorded entry of {name} — Sync the pack first"),
            ));
        }
        let n = args.guids.len();
        self.unpack_entries(
            caller,
            args.package_id,
            Some(args.guids),
            if n == 1 {
                format!("Extract 1 entry from {name}")
            } else {
                format!("Extract {n} entries from {name}")
            },
        )
    }

    /// `set_package_pinned`.
    pub(crate) fn pin_package(&self, id: i64, pinned: bool) -> Result<WriteAnswer, ApiError> {
        self.package_name(id)?;
        self.person(
            Op::SetPackagePinned { id, pinned },
            ("write_failed", "The package was not changed."),
        )
    }

    /// `set_package_keep_cached`.
    pub(crate) fn keep_package(&self, id: i64, keep: bool) -> Result<WriteAnswer, ApiError> {
        self.package_name(id)?;
        self.person(
            Op::SetPackKeepCached {
                package_id: id,
                keep,
            },
            ("write_failed", "The package was not changed."),
        )
    }

    /// `discover_packages` — read every pack under a folder, as a job. Nothing is written to the
    /// catalog; what was found is kept for `discovered_packages` and `import_packages`.
    pub(crate) fn discover_packages(&self, path: &str) -> Result<JobStatus, ApiError> {
        let root = folder(path)?;
        let label = format!("Look for packs in {}", crate::config::stem_name(&root));
        if let Some(running) = self
            .jobs()
            .list()
            .into_iter()
            .find(|j| j.kind == "discover" && j.label == label && !j.state().is_terminal())
        {
            return job_status(&running);
        }
        // What the catalog already holds, by normalised name (FEATURES §5.6).
        let known: HashMap<String, String> = self
            .with_reader(|cat| cat.list_packages().map_err(core_err))?
            .into_iter()
            .map(|p| (crate::scan::normalize_pack_name(&p.name), p.name))
            .collect();
        let (handles, guard) = self.jobs().open(label, "discover", true);
        let (engine, job, key) = (self.clone(), handles.job.clone(), folder_key(path));
        std::thread::spawn(move || {
            let total = lodestash_ingest::asset_store::discover(&root).len();
            job.set_total(total as u64);
            let found = discover(&root, &known, &|| job.advance(), &|| !job.is_cancelled());
            let result = if job.is_cancelled() {
                Ok(found.len())
            } else if found.is_empty() {
                Err(format!(
                    "no .unitypackage files were found in {}",
                    root.display()
                ))
            } else {
                let n = found.len();
                lock(&engine.agents().discovered).insert(key, found);
                Ok(n)
            };
            guard.finish(Outcome::of(result, job.is_cancelled()));
        });
        job_status(&handles.job)
    }

    /// `discovered_packages` — what the last finished discovery of that folder found.
    pub(crate) fn discovered_packages(&self, path: &str) -> Result<DiscoveredPackages, ApiError> {
        let found = lock(&self.agents().discovered);
        let packs = found.get(&folder_key(path)).ok_or_else(|| {
            ApiError::new(
                codes::NOT_FOUND,
                format!("{path} has not been searched for packs in this session"),
            )
        })?;
        Ok(DiscoveredPackages {
            path: path.to_string(),
            packages: packs.iter().map(|(row, _)| row.clone()).collect(),
        })
    }

    /// `import_packages` — the ticked packs become libraries: a `package` row each, pinned,
    /// their in-pack assets minted; nothing copied, nothing unpacked.
    pub(crate) fn import_packages(
        &self,
        args: ImportPackagesArgs,
    ) -> Result<WriteAnswer, ApiError> {
        if args.packs.is_empty() {
            return Err(super::invalid("packs must name at least one pack"));
        }
        let key = folder_key(&args.path);
        let packs = {
            let found = lock(&self.agents().discovered);
            let discovery = found.get(&key).ok_or_else(|| {
                ApiError::new(
                    codes::CONFLICT,
                    format!(
                        "{} has not been searched for packs in this session — discover it first",
                        args.path
                    ),
                )
            })?;
            let mut packs = Vec::with_capacity(args.packs.len());
            for sel in args.packs {
                let (row, entries) = discovery
                    .iter()
                    .find(|(row, _)| row.abs_path == sel.abs_path)
                    .ok_or_else(|| {
                        ApiError::new(
                            codes::CONFLICT,
                            format!(
                                "{} is not a pack that search found — discover the folder again",
                                sel.abs_path
                            ),
                        )
                    })?;
                let named = |given: Option<String>| given.filter(|s| !s.trim().is_empty());
                packs.push(ImportPack {
                    abs_path: row.abs_path.clone(),
                    name: named(sel.name).unwrap_or_else(|| row.name.clone()),
                    publisher: named(sel.publisher)
                        .or_else(|| Some(row.publisher.clone()).filter(|p| !p.is_empty())),
                    category: named(sel.category).or_else(|| row.category.clone()),
                    entries: entries.clone(),
                });
            }
            packs
        };
        let answer = self.person(
            Op::ImportPacks {
                root: args.path,
                packs,
            },
            ("write_failed", "The packs were not imported."),
        )?;
        // The catalog has them now; a later import of this folder starts from a fresh look.
        lock(&self.agents().discovered).remove(&key);
        Ok(answer)
    }

    /// `pick_file`.
    pub(crate) fn file_dialog(&self, args: PickFileArgs) -> Result<PickedFile, ApiError> {
        let desktop = self.desktop()?;
        let title = args.title.unwrap_or_else(|| "Choose a file".into());
        let extensions: Vec<String> = args
            .extensions
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.trim().trim_start_matches('.').to_string())
            .filter(|e| !e.is_empty())
            .collect();
        if let Some(bad) = extensions
            .iter()
            .find(|e| !e.chars().all(|c| c.is_ascii_alphanumeric()))
        {
            return Err(super::invalid(format!(
                "{bad:?} is not a file extension — letters and digits only"
            )));
        }
        desktop
            .pick_file(&title, &extensions)
            .map(|p| PickedFile {
                path: p.map(|p| p.to_string_lossy().into_owned()),
            })
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))
    }
}
