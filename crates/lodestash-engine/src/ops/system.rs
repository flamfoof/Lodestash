//! Settings' own operations (v2 P7 API plan, slice 6b): models, storage, the cloud endpoint —
//! and the ABOUT card's (UI-SPEC §11.8; release review M9): `app_info`, `open_app_place`.
//!
//! **Which folders these touch follows the profile.** The models folder and the ONNX Runtime
//! are the person's; an engine that is not their own profile ([`Engine::models_dir`]) reads,
//! downloads into and removes nothing of theirs.

use std::path::{Path, PathBuf};

use lodestash_core::catalog::ModelSpace;
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, identify::job_status, lock};
use crate::jobs::Outcome;
use crate::{models, Engine};

impl Engine {
    /// Is this the person's own profile — the app's own config, under no override?
    pub(crate) fn own_profile(&self) -> bool {
        self.config().os_keychain && !models::profile_overridden()
    }

    /// Where this engine keeps its AI models. A folder it was told
    /// ([`Self::set_models_dir`], `LODESTASH_MODELS_DIR`), else the person's own — and **none**
    /// for an engine that is not the person's profile.
    pub fn models_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = lock(&self.agents().models_dir).clone() {
            return Some(dir);
        }
        if self.own_profile() {
            return models::models_root();
        }
        // Only what the override names; never the real profile's.
        models::models_root_from(
            |name| {
                (name == models::MODELS_DIR_ENV)
                    .then(|| std::env::var_os(name))
                    .flatten()
            },
            None,
        )
    }

    /// Keep this engine's models in `dir` (a test's, or a profile's).
    pub fn set_models_dir(&self, dir: PathBuf) {
        *lock(&self.agents().models_dir) = Some(dir);
    }

    /// `models_status`.
    pub(crate) fn models_status(&self) -> ModelsStatus {
        let dir = self.models_dir();
        let reindexing = |space| self.reindexing(space);
        let row = |id: &str, label: &str, installed: bool, size_mb: u32| ModelRow {
            id: id.into(),
            label: label.into(),
            installed,
            size_mb,
            reindexing: match id {
                "siglip" => reindexing(ModelSpace::Visual),
                "clap" => reindexing(ModelSpace::Audio),
                _ => None,
            },
        };
        ModelsStatus {
            // One hard-coded CPU-tier model set; no execution provider is configured.
            device: "cpu".into(),
            models: vec![
                row(
                    "siglip",
                    "SigLIP 2 — visual search + tagging",
                    dir.as_deref().is_some_and(models::siglip_installed_in),
                    412,
                ),
                row(
                    "clap",
                    "CLAP — audio search + tagging",
                    dir.as_deref().is_some_and(models::clap_installed_in),
                    163,
                ),
                row(
                    "ort",
                    "ONNX Runtime (native library)",
                    self.own_profile() && models::ort_installed(),
                    // What the download costs: NuGet's package carries every platform (~12 MB
                    // of it is installed).
                    121,
                ),
            ],
            models_dir: dir.map(|d| d.to_string_lossy().into_owned()),
        }
    }

    /// How many assets a re-index of `space` still owes, while one is under way (KANBAN R15,
    /// ADR-0044); `None` when none is, or the catalog cannot say — the row then reads as before.
    fn reindexing(&self, space: ModelSpace) -> Option<u64> {
        self.with_reader(|cat| {
            if cat.reindexing(space).map_err(core_err)?.is_none() {
                return Ok(None);
            }
            let owed = cat.space_owed(space).map_err(core_err)?;
            Ok((owed > 0).then_some(owed as u64))
        })
        .ok()
        .flatten()
    }

    /// `download_model` — a job; the download reports through it and its cancel reaches it.
    pub(crate) fn download_model(&self, model: &str) -> Result<JobStatus, ApiError> {
        if !["siglip", "clap", "ort"].contains(&model) {
            return Err(ApiError::new(
                codes::INVALID,
                format!("unknown model {model:?} — siglip, clap or ort"),
            ));
        }
        let no_folder = || {
            ApiError::new(
                codes::UNAVAILABLE,
                "this profile has no models folder — it is not the app's own, and \
                 LODESTASH_MODELS_DIR names none",
            )
        };
        let dir = match model {
            "ort" if !self.own_profile() => return Err(no_folder()),
            "ort" => None,
            _ => Some(self.models_dir().ok_or_else(no_folder)?),
        };
        let label = format!("Download {model}");
        if let Some(running) = self
            .jobs()
            .list()
            .into_iter()
            .find(|j| j.kind == "download" && j.label == label && !j.state().is_terminal())
        {
            return job_status(&running);
        }
        let (handles, guard) = self.jobs().open(label, "download", true);
        let (job, model) = (handles.job.clone(), model.to_string());
        std::thread::spawn(move || {
            let progress = job.progress_handle().clone();
            let result = match (model.as_str(), dir) {
                ("siglip", Some(dir)) => models::download_siglip_into(&dir, progress),
                ("clap", Some(dir)) => models::download_clap_into(&dir, progress),
                _ => models::download_ort(progress),
            };
            if let Err(e) = &result {
                tracing::error!(%e, %model, "model download failed");
            }
            guard.finish(Outcome::of(result.map(|()| 0), job.is_cancelled()));
        });
        job_status(&handles.job)
    }

    /// `remove_models` — the SigLIP and CLAP folders, so they download clean.
    pub(crate) fn remove_models(&self) -> Result<Done, ApiError> {
        let Some(dir) = self.models_dir() else {
            return Ok(Done {});
        };
        models::remove_models_in(&dir)
            .map(|()| Done {})
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))
    }

    /// `storage_usage` — the dry run. An error, never an empty plan, when the engine cannot say
    /// what is still referenced.
    pub(crate) fn storage_usage(&self) -> Result<StorageUsage, ApiError> {
        let plan = crate::storage::workspace_reclaim_plan(self)
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))?;
        let packs = self.with_library_reader(|cat| cat.workspace_packs().map_err(core_err))?;
        let (preview_cache_bytes, preview_cache_files) =
            crate::storage::preview_cache_usage(&self.config().cache_dir);
        Ok(StorageUsage {
            preview_cache_bytes,
            preview_cache_files,
            reclaimable_bytes: plan.bytes,
            reclaimable_files: plan.files,
            reclaimable_folders: plan.entries.len(),
            kept_folders: plan.kept_dirs,
            packs: packs
                .into_iter()
                .map(|p| WorkspacePack {
                    archive_present: std::path::Path::new(&p.package_path).is_file(),
                    id: p.id,
                    name: p.name,
                    package_path: p.package_path,
                    keep_cached: p.keep_cached,
                    files: p.files,
                })
                .collect(),
        })
    }

    /// `reclaim_workspace` — re-planned on the writer in the turn that deletes; refused, with
    /// nothing removed, while a pack is extracting or when what is referenced cannot be read.
    pub(crate) fn reclaim(&self) -> Result<Reclaimed, ApiError> {
        crate::storage::reclaim_workspace(self)
            .map(|o| Reclaimed {
                removed: o.removed,
                freed_bytes: o.freed,
                log: o.log,
            })
            .map_err(|why| ApiError::new(codes::CONFLICT, why))
    }

    /// `clear_preview_cache` — everything in it regenerates.
    pub(crate) fn clear_previews(&self) -> Result<CacheCleared, ApiError> {
        self.ready()?;
        Ok(CacheCleared {
            removed: crate::storage::clear_preview_cache(&self.config().cache_dir),
        })
    }

    /// `api_presets` — the list the budget guard itself reads.
    pub(crate) fn api_presets(&self) -> ApiPresets {
        ApiPresets {
            presets: lodestash_ai::openai::PRESETS
                .iter()
                .map(|p| ApiPreset {
                    label: p.label.into(),
                    base_url: p.base_url.into(),
                    model_hint: p.model_hint.into(),
                    free: p.free,
                })
                .collect(),
        }
    }

    /// Where one of the app's own places is — never a path from a request. `None` where this
    /// profile has none (no models folder, no log file, no shell to say where it is installed).
    fn place_path(&self, place: AppPlace) -> Option<PathBuf> {
        match place {
            AppPlace::Catalog => self.config().catalog.parent().map(Path::to_path_buf),
            AppPlace::Config => Some(self.config().config_dir.clone()),
            AppPlace::Models => self.models_dir(),
            AppPlace::Logs => self.app_shell().logs_dir,
            AppPlace::Notices => self
                .app_shell()
                .install_dir
                .map(|dir| dir.join(crate::about::NOTICES_FILE)),
        }
    }

    /// `app_info` — read from this process alone; nothing is fetched (ADR-0039).
    pub(crate) fn app_info(&self) -> AppInfo {
        let folders = [
            AppPlace::Catalog,
            AppPlace::Config,
            AppPlace::Models,
            AppPlace::Logs,
        ]
        .into_iter()
        .map(|place| {
            let path = self.place_path(place);
            AppFolder {
                place,
                exists: path.as_deref().is_some_and(Path::is_dir),
                path: path.map(|p| p.to_string_lossy().into_owned()),
            }
        })
        .collect();
        AppInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            build: self.app_shell().build,
            api: "v1".into(),
            schema: self
                .with_reader(|cat| cat.schema_version().map_err(core_err))
                .ok(),
            license: crate::about::LICENSE.into(),
            folders,
            notices: self
                .place_path(AppPlace::Notices)
                .is_some_and(|p| p.is_file()),
            user_guide_url: crate::about::user_guide_url(),
            release_notes_url: crate::about::release_notes_url(),
        }
    }

    /// `open_app_place` — a folder in the file manager, the notices with their default
    /// application, through the shell. `not_found` for a place this profile does not have or that
    /// is not on disk; `unavailable` with no shell.
    pub(crate) fn open_app_place(&self, place: AppPlace) -> Result<Done, ApiError> {
        let missing = |why: &str| ApiError::new(codes::NOT_FOUND, why.to_string());
        let path = self.place_path(place).ok_or_else(|| {
            missing(match place {
                AppPlace::Models => "this profile has no models folder",
                AppPlace::Logs => "this process keeps no log file",
                AppPlace::Notices => "this build has no third-party notices beside it",
                _ => "this profile has no such folder",
            })
        })?;
        let present = match place {
            AppPlace::Notices => path.is_file(),
            _ => path.is_dir(),
        };
        if !present {
            return Err(missing(&format!("{} is not there", path.display())));
        }
        self.desktop()?
            .open(&path)
            .map(|()| Done {})
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))
    }

    /// `test_tagger` — one call to the **saved** endpoint with a generated sample image (never
    /// one of the person's assets), answering the model's raw reply or the raw error.
    pub(crate) fn test_tagger(&self) -> TaggerTest {
        let (endpoint, key, model) = self.config_store().read(|c| {
            (
                c.api_base_url.clone(),
                c.api_key.clone(),
                c.api_model.clone(),
            )
        });
        let unset = |why: &str| TaggerTest {
            ok: false,
            endpoint: None,
            reply: None,
            error: Some(why.into()),
        };
        let Some(model) = model.filter(|m| !m.trim().is_empty()) else {
            return unset("No API model set — fill in the model id first.");
        };
        if key.trim().is_empty() {
            return unset("No API key set.");
        }
        let result = lodestash_ai::openai::OpenAiTagger::new(endpoint.clone(), key, model).probe();
        TaggerTest {
            ok: result.is_ok(),
            endpoint: Some(endpoint),
            reply: result.as_ref().ok().cloned(),
            error: result.err().map(|e| e.to_string()),
        }
    }
}
