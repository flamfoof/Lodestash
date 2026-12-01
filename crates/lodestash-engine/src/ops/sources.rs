//! Library sources (v2 P7 API plan, slice 5; UI-SPEC §11.1, §1): list, add, rescan, health,
//! watch, the per-source exclusions, and the Unity Asset Store cache.
//!
//! **A crawl is a job.** Adding or rescanning a folder walks a disk — minutes on a real library —
//! so it runs on its own thread under a job (`scan`) and the request answers at once. The old
//! command crawled on its caller's thread and froze the window for as long. The walk is a read;
//! only its finished records go to the writer (ADR-0002).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lodestash_core::types::{Exclude, ExcludeKind};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, identify::job_status, invalid, lock};
use crate::jobs::{Job, Outcome};
use crate::writer::{DiscoveredPack, Op};
use crate::{Engine, Origin};

/// What a rescan of a library need not hash again, and the exclusions it lists.
type Rescan = (
    std::collections::HashMap<String, (u64, i64)>,
    Vec<lodestash_core::catalog::SourceExclude>,
);

fn no_such_source(id: i64) -> ApiError {
    ApiError::new(codes::NOT_FOUND, format!("no library has id {id}"))
}

/// `kind` as the catalog spells an exclusion's: `folder` or `asset`.
fn exclude_kind(kind: &str) -> Result<ExcludeKind, ApiError> {
    match kind {
        "folder" => Ok(ExcludeKind::Folder),
        "asset" => Ok(ExcludeKind::Asset),
        other => Err(invalid(format!(
            "unknown exclusion kind {other:?} — folder or asset"
        ))),
    }
}

impl Engine {
    /// Where this engine looks for a Unity Asset Store cache. The person's own profile looks
    /// where Unity keeps it (`ASSETSTORE_CACHE_PATH`, then the OS default); **any other profile
    /// looks nowhere** unless it was told ([`Self::set_unity_cache_roots`]) — a test or a fixture
    /// engine must never read the owner's real cache.
    pub(crate) fn unity_cache_roots(&self) -> Vec<PathBuf> {
        if let Some(roots) = lock(&self.agents().unity_roots).clone() {
            return roots;
        }
        if !self.config().os_keychain || crate::models::profile_overridden() {
            return Vec::new();
        }
        lodestash_ingest::asset_store::candidate_roots()
    }

    /// Look for the Unity Asset Store cache in `roots` instead (a test's, or a profile's).
    pub fn set_unity_cache_roots(&self, roots: Vec<PathBuf>) {
        *lock(&self.agents().unity_roots) = Some(roots);
    }

    /// Every library, by name — from the catalog (`source_infos`), on the Library's reader.
    pub(crate) fn source_infos(
        &self,
    ) -> Result<Vec<lodestash_core::catalog::SourceInfo>, ApiError> {
        self.with_library_reader(|cat| cat.source_infos().map_err(core_err))
    }

    /// `list_sources`.
    pub(crate) fn sources(&self) -> Result<SourceList, ApiError> {
        let sources = self.source_infos()?;
        // One small read per source: a library has a handful of exclusions, a profile a handful
        // of libraries.
        let excludes: std::collections::HashMap<i64, usize> = self.with_reader(|cat| {
            sources
                .iter()
                .map(|s| {
                    cat.list_source_excludes(s.id)
                        .map(|e| (s.id, e.len()))
                        .map_err(super::core_err)
                })
                .collect()
        })?;
        let missing = self.with_reader(|cat| cat.missing_file_counts().map_err(super::core_err))?;
        Ok(SourceList {
            sources: sources
                .into_iter()
                .map(|s| SourceRow {
                    excludes: excludes.get(&s.id).copied().unwrap_or(0),
                    missing: missing.get(&s.id).copied().unwrap_or(0),
                    id: s.id,
                    name: s.name,
                    kind: s.kind,
                    root_path: s.root_path,
                    state: s.state,
                    watch_enabled: s.watch_enabled,
                    asset_count: s.asset_count.max(0) as usize,
                    last_seen_at: s.last_seen_at,
                    last_scanned_at: s.last_scanned_at,
                })
                .collect(),
        })
    }

    /// The source `id`'s root, or `404`.
    fn source_root(&self, id: i64) -> Result<(String, PathBuf), ApiError> {
        self.source_infos()?
            .into_iter()
            .find(|s| s.id == id)
            .map(|s| (s.name, PathBuf::from(s.root_path)))
            .ok_or_else(|| no_such_source(id))
    }

    /// What a crawl of `root` need not hash again (the library at that root's live loose files,
    /// by rel_path) and the exclusions that library lists — both empty when no library has that
    /// root yet.
    pub(crate) fn known_to_rescan(&self, root: &Path) -> Result<Rescan, ApiError> {
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let id = cat
                    .source_infos()
                    .map_err(core_err)?
                    .into_iter()
                    .find(|s| Path::new(&s.root_path) == root)
                    .map(|s| s.id);
                let Some(id) = id else {
                    return Ok(Default::default());
                };
                Ok((
                    crate::read_sql::known_sizes(cat, id).map_err(core_err)?,
                    cat.list_source_excludes(id).map_err(core_err)?,
                ))
            })
            .map_err(core_err)?
        })
    }

    /// Crawl `root` and record what it holds, as the job `job`: incrementally (a file the catalog
    /// knows at the same size and time is not re-hashed), honouring every exclusion that applies
    /// to it — the config's, and the source's own list in the catalog — and surfacing any
    /// `.unitypackage` as a browsable pack. Answers how many assets it recorded.
    fn crawl_into_catalog(&self, root: &Path, job: &Arc<Job>) -> Result<usize, String> {
        let root_text = root.to_string_lossy().into_owned();
        if !root.is_dir() {
            return Err(format!("{root_text} is not a folder"));
        }
        let config = self.config_store().get();
        let (mut excludes, pack_only) = match config.last_project_name.as_deref() {
            Some(project) => (
                config.source_excludes(project, root),
                config.is_pack_only(project, root),
            ),
            None => (Vec::new(), false),
        };
        if pack_only {
            return Err(format!(
                "{root_text} is marked pack-only — its packs are indexed from their archives, \
                 not by walking it"
            ));
        }
        // The source's own exclusions (the editor in Settings writes these to the catalog). The
        // old crawl read only the config's, so an exclusion added there never reached a rescan.
        let (known, listed) = self.known_to_rescan(root).map_err(|e| e.message)?;
        for e in listed {
            let kind = match e.kind.as_str() {
                "folder" => ExcludeKind::Folder,
                _ => ExcludeKind::Asset,
            };
            let exclude = Exclude {
                kind,
                value: e.value,
            };
            if !excludes.contains(&exclude) {
                excludes.push(exclude);
            }
        }
        // The job's cancel is heard at every directory the walk enters (v2 P8 Task 9): a stopped
        // scan writes nothing, and a large library is not walked to its end first.
        let keep_going = |#[cfg_attr(not(test), allow(unused_variables))] path: &Path| {
            #[cfg(test)]
            if let Some(visit) = super::lock(&self.agents().scan_visit).clone() {
                visit(path);
            }
            !job.is_cancelled()
        };
        let crawled = crate::scan::crawl_source_while(0, root, &excludes, &known, &keep_going);
        if job.is_cancelled() {
            return Ok(0);
        }
        if crawled.entries.is_empty() && crawled.pending_packages.is_empty() {
            return Err(format!("nothing indexable in {root_text}"));
        }
        let records = crate::persist::crawl_records(crawled.entries.iter().map(|(_, f)| f));
        job.set_total(records.len() as u64);
        let batch = crate::types::PersistBatch {
            root: root_text.clone(),
            name: crate::config::stem_name(root),
            excludes_json: None,
            records,
        };
        let packs: Vec<DiscoveredPack> = crawled
            .pending_packages
            .into_iter()
            .filter(|p| p.source_idx == 0)
            .map(|p| DiscoveredPack {
                root: root_text.clone(),
                abs_path: p.abs_path.to_string_lossy().into_owned(),
                display_name: p.display_name,
                entries: p.entries,
            })
            .collect();
        let found_packs = packs.len();
        let written = self
            .writer()
            .run_as(
                Op::PersistScanFor {
                    batches: vec![batch],
                    packs,
                },
                Origin::User,
            )
            .map_err(|e| e.to_string())?;
        tracing::info!(root = %root_text, indexed = written.changed, packs = found_packs, "scanned");
        Ok(written.changed)
    }

    /// Start a `scan` job over `roots`, one after another. A root that fails does not stop the
    /// rest when `skip_failures` (the cache sync); otherwise the first failure is the job's.
    fn scan_job(
        &self,
        label: String,
        roots: Vec<PathBuf>,
        skip_failures: bool,
    ) -> Result<JobStatus, ApiError> {
        // One job per piece of work: asking again while it runs answers that job.
        if let Some(running) = self
            .jobs()
            .list()
            .into_iter()
            .find(|j| j.kind == "scan" && j.label == label && !j.state().is_terminal())
        {
            return job_status(&running);
        }
        let (handles, guard) = self.jobs().open(label, "scan", true);
        let (engine, job) = (self.clone(), handles.job.clone());
        std::thread::spawn(move || {
            let mut changed = 0;
            let mut scanned = 0;
            let mut failure = None;
            for root in &roots {
                if job.is_cancelled() {
                    break;
                }
                match engine.crawl_into_catalog(root, &job) {
                    Ok(n) => {
                        changed += n;
                        scanned += 1;
                    }
                    Err(why) if skip_failures => {
                        tracing::info!(root = %root.display(), %why, "scan root skipped")
                    }
                    Err(why) => {
                        failure = Some(why);
                        break;
                    }
                }
            }
            let result = match failure {
                Some(why) => Err(why),
                None if scanned == 0 && !job.is_cancelled() => {
                    Err("nothing was scanned — no folder could be indexed".to_string())
                }
                None => Ok(changed),
            };
            guard.finish(Outcome::of(result, job.is_cancelled()));
        });
        job_status(&handles.job)
    }

    /// `add_source` — a folder becomes a library and is indexed, as a job.
    pub(crate) fn add_source(&self, path: &str) -> Result<JobStatus, ApiError> {
        let root = PathBuf::from(path);
        if path.trim().is_empty() || !root.is_absolute() {
            return Err(ApiError::new(
                codes::INVALID,
                "a library is an absolute folder path",
            ));
        }
        if !root.is_dir() {
            return Err(ApiError::new(
                codes::INVALID,
                format!("{path} is not a folder"),
            ));
        }
        self.scan_job(
            format!("Scan {}", crate::config::stem_name(&root)),
            vec![root],
            false,
        )
    }

    /// `rescan_source` — the same crawl over a library that is already there.
    pub(crate) fn rescan_source(&self, id: i64) -> Result<JobStatus, ApiError> {
        let (name, root) = self.source_root(id)?;
        self.scan_job(format!("Scan {name}"), vec![root], false)
    }

    /// `refresh_source_health` — re-derive every library's availability from disk.
    pub(super) fn refresh_sources(&self) -> Result<WriteAnswer, ApiError> {
        self.person(
            Op::RefreshSourceHealth,
            ("write_failed", "The libraries could not be checked."),
        )
    }

    /// `set_source_watch`.
    pub(crate) fn watch_source(&self, id: i64, watch: bool) -> Result<WriteAnswer, ApiError> {
        self.source_root(id)?;
        let saved = self.person(
            Op::SetSourceWatch { id, watch },
            ("write_failed", "The library's watch setting was not saved."),
        )?;
        // `paused` is a derived state (M18): re-derive it now, so the list a client reads next
        // says what was just set instead of waiting for the next health check.
        let refreshed = self.refresh_sources()?;
        Ok(WriteAnswer {
            gen: refreshed.gen,
            ..saved
        })
    }

    /// `list_source_excludes`.
    pub(crate) fn source_excludes(&self, id: i64) -> Result<SourceExcludes, ApiError> {
        self.source_root(id)?;
        let rows = self.with_reader(|cat| cat.list_source_excludes(id).map_err(core_err))?;
        Ok(SourceExcludes {
            excludes: rows
                .into_iter()
                .map(|e| SourceExcludeRow {
                    kind: e.kind,
                    value: e.value,
                })
                .collect(),
        })
    }

    /// `add_source_exclude` / `remove_source_exclude`.
    pub(crate) fn edit_source_exclude(
        &self,
        args: SourceExcludeArgs,
        add: bool,
    ) -> Result<WriteAnswer, ApiError> {
        self.source_root(args.source_id)?;
        exclude_kind(&args.kind)?;
        let value = args.value.trim().to_string();
        if value.is_empty() {
            return Err(invalid("value must not be empty"));
        }
        let (source_id, kind) = (args.source_id, args.kind);
        let op = if add {
            Op::AddSourceExclude {
                source_id,
                kind,
                value,
            }
        } else {
            Op::RemoveSourceExclude {
                source_id,
                kind,
                value,
            }
        };
        self.person(op, ("write_failed", "The exclusion was not saved."))
    }

    /// `unity_cache_candidates` — cache roots that exist and are not libraries yet, each with how
    /// many packs it holds. A look, never a crawl.
    pub(crate) fn unity_cache_candidates(&self) -> Result<CacheCandidates, ApiError> {
        let known: Vec<String> = self
            .source_infos()?
            .iter()
            .map(|s| s.root_path.to_lowercase())
            .collect();
        Ok(CacheCandidates {
            candidates: self
                .unity_cache_roots()
                .into_iter()
                .filter(|r| r.is_dir())
                .filter(|r| !known.contains(&r.to_string_lossy().to_lowercase()))
                .map(|r| CacheCandidate {
                    packs: lodestash_ingest::asset_store::discover(&r).len(),
                    path: r.to_string_lossy().into_owned(),
                })
                .collect(),
        })
    }

    /// `sync_unity_cache` — crawl every cache root there is, as one job.
    pub(crate) fn sync_unity_cache(&self) -> Result<JobStatus, ApiError> {
        let roots: Vec<PathBuf> = self
            .unity_cache_roots()
            .into_iter()
            .filter(|r| r.is_dir())
            .collect();
        if roots.is_empty() {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                "no Unity Asset Store cache was found — install Unity or set ASSETSTORE_CACHE_PATH",
            ));
        }
        self.scan_job("Sync the Unity Asset Store cache".into(), roots, true)
    }
}
