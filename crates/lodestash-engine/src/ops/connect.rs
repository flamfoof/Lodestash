//! The Connect wizard's reads (UI-SPEC §17): likely Unity project folders on this machine, and
//! what a chosen folder's own files say. **Read only** — `ProjectVersion.txt`, `manifest.json`,
//! Unity Hub's `projects-v1.json` and folder listings; nothing is written, created or moved.
//!
//! **Whose folders follow the profile.** Only the person's own profile looks at their Unity Hub
//! data and folders. An engine under a `LODESTASH_*` override (a test, the gate's fixture) looks
//! nowhere unless told ([`Engine::set_unity_hub_file`]) and answers `searched: false` — the way
//! the Asset Store cache and the models folder are kept from such an engine (`sources.rs`,
//! `system.rs`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use lodestash_ingest::unity_project;
use lodestash_protocol::dto::{ProjectCandidates, ProjectFolder, ProjectFolderArgs};
use lodestash_protocol::{codes, ApiError};

use super::{core_err, invalid, lock};
use crate::Engine;

/// At most this many candidates are answered.
const MAX_CANDIDATES: usize = 30;
/// At most this many entries of one folder are looked at for project folders inside it.
const MAX_CHILDREN: usize = 200;

/// A folder's identity for "already listed / already registered": slashes one way, no trailing
/// one, no case (Windows and macOS folders are case-insensitive).
fn key(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// What `path`'s files say, as the wire has it.
fn folder(path: &Path, found_by: &str) -> ProjectFolder {
    let probe = unity_project::probe(path);
    ProjectFolder {
        name: folder_name(path),
        path: path.to_string_lossy().into_owned(),
        unity: probe.unity,
        unity_version: probe.unity_version,
        pipeline: probe.pipeline,
        found_by: found_by.into(),
    }
}

impl Engine {
    /// Read Unity Hub's projects from `file` (a test's) instead of the person's — and look for
    /// candidates at all, which an engine that is not the person's profile otherwise does not.
    /// `None` looks without a Hub file.
    pub fn set_unity_hub_file(&self, file: Option<PathBuf>) {
        *lock(&self.agents().unity_hub) = Some(file);
    }

    /// Where to read Unity Hub's projects, or `Err(())` when this engine must not look at all.
    fn hub_file(&self) -> Result<Option<PathBuf>, ()> {
        if let Some(told) = lock(&self.agents().unity_hub).clone() {
            return Ok(told);
        }
        if !self.own_profile() {
            return Err(());
        }
        Ok(dirs::config_dir().map(|dir| unity_project::hub_projects_file(&dir)))
    }

    /// `project_candidates`.
    pub(crate) fn find_project_folders(&self) -> Result<ProjectCandidates, ApiError> {
        let Ok(hub) = self.hub_file() else {
            return Ok(ProjectCandidates {
                candidates: Vec::new(),
                searched: false,
            });
        };
        let registered = self.with_reader(|cat| cat.list_projects().map_err(core_err))?;
        let roots: Vec<PathBuf> = self
            .source_infos()?
            .into_iter()
            .map(|s| PathBuf::from(s.root_path))
            .collect();

        let mut seen: HashSet<String> = registered.iter().map(|p| key(&p.project_path)).collect();
        let mut out: Vec<ProjectFolder> = Vec::new();
        let mut offer = |path: &Path, found_by: &str, out: &mut Vec<ProjectFolder>| {
            if out.len() >= MAX_CANDIDATES || !seen.insert(key(&path.to_string_lossy())) {
                return;
            }
            let found = folder(path, found_by);
            if found.unity {
                out.push(found);
            }
        };

        // 1. Unity Hub's recent projects, newest first.
        for path in hub
            .map(|f| unity_project::hub_projects(&f))
            .unwrap_or_default()
        {
            offer(&path, "unity_hub", &mut out);
        }
        // 2. Beside each registered project — the person keeps projects together.
        let mut parents: Vec<PathBuf> = Vec::new();
        for p in &registered {
            if let Some(parent) = Path::new(&p.project_path).parent() {
                if !parent.as_os_str().is_empty() && !parents.iter().any(|q| q == parent) {
                    parents.push(parent.to_path_buf());
                }
            }
        }
        for parent in parents {
            for child in unity_project::child_folders(&parent, MAX_CHILDREN) {
                offer(&child, "beside_project", &mut out);
            }
        }
        // 3. A library root that is a project, or a project directly inside one.
        for root in roots {
            offer(&root, "library", &mut out);
            for child in unity_project::child_folders(&root, MAX_CHILDREN) {
                offer(&child, "library", &mut out);
            }
        }
        Ok(ProjectCandidates {
            candidates: out,
            searched: true,
        })
    }

    /// `inspect_project_folder` — a folder the person chose. Reading it is the point, so it is
    /// read under any profile: the path came from them.
    pub(crate) fn read_project_folder(
        &self,
        args: ProjectFolderArgs,
    ) -> Result<ProjectFolder, ApiError> {
        let path = PathBuf::from(args.path.trim());
        if !path.is_absolute() {
            return Err(invalid("path must be an absolute folder path"));
        }
        if !path.is_dir() {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("there is no folder at {}", path.display()),
            ));
        }
        Ok(folder(&path, "chosen"))
    }
}
