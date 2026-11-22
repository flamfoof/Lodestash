//! Settings' own operations (v2 P7 API plan, slice 6b): models, storage, the cloud endpoint.
//!
//! **Which folders these touch follows the profile.** The models folder and the ONNX Runtime
//! are the person's; an engine that is not their own profile ([`Engine::models_dir`]) reads,
//! downloads into and removes nothing of theirs.

use std::path::PathBuf;

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, identify::job_status, lock};
use crate::jobs::Outcome;
use crate::{models, Engine};

#[cfg(test)]
fn read_err(e: crate::engine::ReadError) -> ApiError {
    ApiError::new(codes::UNAVAILABLE, e.to_string())
}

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
        let row = |id: &str, label: &str, installed: bool, size_mb: u32| ModelRow {
            id: id.into(),
            label: label.into(),
            installed,
            size_mb,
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
                    70,
                ),
            ],
            models_dir: dir.map(|d| d.to_string_lossy().into_owned()),
        }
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

    /// `storage_usage` as the snapshot answered it — the oracle (`tests_read_sql.rs`).
    #[cfg(test)]
    pub(crate) fn storage_usage_snapshot(&self) -> Result<StorageUsage, ApiError> {
        let plan = crate::storage::workspace_reclaim_plan(self)
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))?;
        let lib = self.read().map_err(read_err)?;
        let (preview_cache_bytes, preview_cache_files) = lib.preview_cache_usage();
        Ok(StorageUsage {
            preview_cache_bytes,
            preview_cache_files,
            reclaimable_bytes: plan.bytes,
            reclaimable_files: plan.files,
            reclaimable_folders: plan.entries.len(),
            kept_folders: plan.kept_dirs,
            packs: lib
                .workspace_packs()
                .into_iter()
                .map(|p| WorkspacePack {
                    id: p.id,
                    name: p.name,
                    package_path: p.package_path,
                    keep_cached: p.keep_cached,
                    files: p.files,
                    archive_present: p.archive_present,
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
