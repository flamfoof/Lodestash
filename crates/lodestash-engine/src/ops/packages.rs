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

fn read_err(e: crate::engine::ReadError) -> ApiError {
    ApiError::new(codes::UNAVAILABLE, e.to_string())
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

impl Engine {
    /// The pack `id` as the read model lists it, or `404`.
    fn package_name(&self, id: i64) -> Result<String, ApiError> {
        self.with_reader(|cat| cat.list_packages().map_err(core_err))?
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.name)
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no package has id {id}")))
    }

    /// `package_overview`.
    pub(crate) fn package_overview(&self) -> Result<PackageOverview, ApiError> {
        // Asked of the catalog first: the snapshot answers "no packs" when its query fails.
        self.with_reader(|cat| cat.list_packages().map_err(core_err))?;
        let lib = self.read().map_err(read_err)?;
        Ok(PackageOverview {
            packages: lib
                .packages()
                .into_iter()
                .map(|p| PackageRow {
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
                })
                .collect(),
        })
    }

    /// `package_tree`.
    pub(crate) fn package_tree(&self, id: i64) -> Result<PackageTree, ApiError> {
        let name = self.package_name(id)?;
        let lib = self.read().map_err(read_err)?;
        Ok(PackageTree {
            folders: lib
                .pack_tree(&name)
                .into_iter()
                .map(|n| PackDirNode {
                    path: n.path,
                    name: n.name,
                    depth: n.depth,
                    direct: n.direct,
                    recursive: n.recursive,
                    has_children: n.has_children,
                })
                .collect(),
        })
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
