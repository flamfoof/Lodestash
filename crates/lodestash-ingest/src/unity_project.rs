//! What a folder's own files say about the Unity project in it (UI-SPEC §17, the Connect
//! wizard), and where Unity Hub keeps its list of recent projects. **Read only**: nothing here
//! writes, creates or moves a file.
//!
//! - A Unity project is a folder with a `ProjectSettings/` folder.
//! - Its editor is `m_EditorVersion` in `ProjectSettings/ProjectVersion.txt`.
//! - Its render pipeline is a guess from `Packages/manifest.json`: the URP or HDRP package listed,
//!   else built-in. A package installed is not proof it is the active pipeline; the editor's own
//!   report (`register_project`) is.
//! - Unity Hub (3.x) lists its projects in `projects-v1.json` in its config folder:
//!   `{"data": {"<path>": {"path": "...", "lastModified": <ms>, ...}}}`.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// A file this module reads is a few hundred bytes; anything over this is not the file it
/// expects, and is not read whole.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// What a folder's files say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectProbe {
    /// It has a `ProjectSettings/` folder.
    pub unity: bool,
    /// `m_EditorVersion` from `ProjectSettings/ProjectVersion.txt`.
    pub unity_version: Option<String>,
    /// `built_in` | `urp` | `hdrp`, from `Packages/manifest.json`; `None` without a readable one.
    pub pipeline: Option<String>,
}

fn read_small(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_FILE {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_FILE).read_to_string(&mut text).ok()?;
    Some(text)
}

/// `m_EditorVersion: 6000.0.23f1` → `6000.0.23f1`.
pub fn editor_version(project_version_txt: &str) -> Option<String> {
    project_version_txt.lines().find_map(|line| {
        let value = line.trim().strip_prefix("m_EditorVersion:")?.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// The render pipeline a `Packages/manifest.json` implies: HDRP or URP when its package is a
/// dependency, else built-in. `None` when the text is not a manifest.
pub fn manifest_pipeline(manifest_json: &str) -> Option<String> {
    let manifest: serde_json::Value = serde_json::from_str(manifest_json).ok()?;
    let deps = manifest.get("dependencies")?.as_object()?;
    let pipeline = if deps.contains_key("com.unity.render-pipelines.high-definition") {
        "hdrp"
    } else if deps.contains_key("com.unity.render-pipelines.universal") {
        "urp"
    } else {
        "built_in"
    };
    Some(pipeline.to_string())
}

/// Read what `folder`'s files say. A folder that is not there, or not a project, is
/// `unity: false` with nothing else known.
pub fn probe(folder: &Path) -> ProjectProbe {
    let unity = folder.join("ProjectSettings").is_dir();
    if !unity {
        return ProjectProbe {
            unity,
            unity_version: None,
            pipeline: None,
        };
    }
    ProjectProbe {
        unity,
        unity_version: read_small(&folder.join("ProjectSettings").join("ProjectVersion.txt"))
            .as_deref()
            .and_then(editor_version),
        pipeline: read_small(&folder.join("Packages").join("manifest.json"))
            .as_deref()
            .and_then(manifest_pipeline),
    }
}

/// Unity Hub's projects file under its config folder (`%APPDATA%\UnityHub` on Windows,
/// `~/Library/Application Support/UnityHub` on macOS, `~/.config/UnityHub` on Linux) — the
/// caller supplies the OS config folder.
pub fn hub_projects_file(config_dir: &Path) -> PathBuf {
    config_dir.join("UnityHub").join("projects-v1.json")
}

/// The project folders a Unity Hub `projects-v1.json` lists, most recently opened first. Entries
/// with no path are skipped; an unreadable or unexpected file lists none.
pub fn hub_projects(file: &Path) -> Vec<PathBuf> {
    let Some(text) = read_small(file) else {
        return Vec::new();
    };
    hub_projects_from(&text)
}

/// [`hub_projects`] over the file's text.
pub fn hub_projects_from(text: &str) -> Vec<PathBuf> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(data) = json.get("data").and_then(|d| d.as_object()) else {
        return Vec::new();
    };
    let mut rows: Vec<(i64, PathBuf)> = data
        .iter()
        .filter_map(|(key, entry)| {
            let path = entry
                .get("path")
                .and_then(|p| p.as_str())
                .filter(|p| !p.is_empty())
                .unwrap_or(key.as_str());
            if path.is_empty() {
                return None;
            }
            let when = entry
                .get("lastModified")
                .and_then(|t| t.as_i64())
                .unwrap_or(0);
            Some((when, PathBuf::from(path)))
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    rows.into_iter().map(|(_, p)| p).collect()
}

/// The folders directly inside `dir`, by name, at most `limit` of them looked at (a library root
/// can hold thousands of entries; this is a hint, not a crawl). Hidden folders are skipped.
pub fn child_folders(dir: &Path, limit: usize) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .take(limit)
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_version_is_read_from_project_version_txt() {
        let txt = "m_EditorVersion: 6000.0.23f1\nm_EditorVersionWithRevision: 6000.0.23f1 (1c4764c07fb4)\n";
        assert_eq!(editor_version(txt).as_deref(), Some("6000.0.23f1"));
        assert_eq!(editor_version("m_EditorVersion:   \n"), None);
        assert_eq!(editor_version("nothing"), None);
    }

    #[test]
    fn the_pipeline_is_the_render_pipeline_package_listed() {
        let urp = r#"{"dependencies":{"com.unity.render-pipelines.universal":"17.0.3"}}"#;
        let hdrp = r#"{"dependencies":{"com.unity.render-pipelines.high-definition":"17.0.3","com.unity.render-pipelines.core":"17.0.3"}}"#;
        let none = r#"{"dependencies":{"com.unity.ugui":"2.0.0"}}"#;
        assert_eq!(manifest_pipeline(urp).as_deref(), Some("urp"));
        assert_eq!(manifest_pipeline(hdrp).as_deref(), Some("hdrp"));
        assert_eq!(manifest_pipeline(none).as_deref(), Some("built_in"));
        assert_eq!(manifest_pipeline("not json"), None);
    }

    #[test]
    fn a_folder_is_probed_from_its_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("SpaceMiner");
        fs::create_dir_all(project.join("ProjectSettings")).unwrap();
        fs::create_dir_all(project.join("Packages")).unwrap();
        fs::write(
            project.join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 2022.3.10f1\n",
        )
        .unwrap();
        fs::write(
            project.join("Packages/manifest.json"),
            r#"{"dependencies":{"com.unity.render-pipelines.universal":"14.0.8"}}"#,
        )
        .unwrap();
        let p = probe(&project);
        assert!(p.unity);
        assert_eq!(p.unity_version.as_deref(), Some("2022.3.10f1"));
        assert_eq!(p.pipeline.as_deref(), Some("urp"));

        let plain = dir.path().join("Textures");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(
            probe(&plain),
            ProjectProbe {
                unity: false,
                unity_version: None,
                pipeline: None
            }
        );
        assert!(!probe(&dir.path().join("gone")).unity);
    }

    #[test]
    fn hub_projects_are_listed_newest_first() {
        let text = r#"{"schema_version":"v1","data":{
            "C:/dev/Old":{"title":"Old","path":"C:/dev/Old","lastModified":100},
            "C:/dev/New":{"title":"New","path":"C:/dev/New","lastModified":300},
            "C:/dev/NoPath":{"lastModified":200}
        }}"#;
        assert_eq!(
            hub_projects_from(text),
            vec![
                PathBuf::from("C:/dev/New"),
                PathBuf::from("C:/dev/NoPath"),
                PathBuf::from("C:/dev/Old")
            ]
        );
        assert!(hub_projects_from("[]").is_empty());
        assert!(hub_projects_from("garbage").is_empty());
    }
}
