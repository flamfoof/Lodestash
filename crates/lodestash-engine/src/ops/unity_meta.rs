//! A Level 1 import's GUIDs ([ADR-0040]): each copied file brings its own `.meta`, so its GUID —
//! and every reference to it inside what was copied with it — survives the copy, as Unity's own
//! package import keeps them.
//!
//! - **Where a `.meta` comes from:** beside the file on disk (a library that is a Unity project's
//!   folder), else the pack it came from — a `.unitypackage` entry carries its `asset.meta`, read
//!   for extracted members too (the workspace keeps payloads only).
//! - **What the project already has:** one scan per run of the GUIDs of every `.meta` under the
//!   project's `Assets/`, `Packages/` and `Library/PackageCache/` — folders Unity ignores
//!   (dot-names, `~` suffixes) and links skipped — bounded by [`MAX_PROJECT_METAS`]. A scan that
//!   does not finish carries no `.meta` at all: a GUID cannot be shown free.
//! - **The references it could not keep:** the GUIDs the copied files name (a material's
//!   textures, a prefab's meshes and scripts, a model's material remaps) that nothing in the
//!   project will answer to once the copy is in — neither the project as scanned nor a `.meta`
//!   this run carried.
//!
//! [ADR-0040]: ../../../../docs/decisions/ADR-0040-level-1-carries-each-files-meta.md

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use lodestash_core::catalog::{AssetSummaryRow, InPackEntry};
use lodestash_ingest::unitypackage::{read_entry_metas, TextProbe, DEP_TEXT_CAP, META_CARRY_CAP};

use super::core_err;
use super::discovery::source_path;
use super::entries::{is_unity_yaml, DEP_MAX_TEXT_BYTES};
use crate::Engine;

/// Most `.meta` files one project scan reads. A large project holds a few hundred thousand,
/// its package cache included; past this the scan stops and the run carries no `.meta`.
pub(super) const MAX_PROJECT_METAS: usize = 1_000_000;

/// How much of each project `.meta` the scan reads: its `guid:` line is the second.
const META_HEAD: u64 = 1024;

/// The folders of a Unity project whose `.meta` GUIDs Unity resolves references against: the
/// project's assets, its embedded and local packages, and the registry packages it unpacked.
const GUID_FOLDERS: [&str; 3] = ["Assets", "Packages", "Library/PackageCache"];

/// The GUIDs already in a project.
#[derive(Debug, Default)]
pub(super) struct ProjectGuids {
    pub(super) guids: HashSet<String>,
    /// Every `.meta` was read: false when the bound was reached or the run was stopped.
    pub(super) complete: bool,
}

/// A pick's own `.meta`, as Unity wrote it, and the GUID it gives the file.
#[derive(Debug, Clone)]
pub(super) struct OwnMeta {
    pub(super) bytes: Vec<u8>,
    pub(super) guid: String,
}

/// One file the run wrote, as the reference count reads it.
pub(super) struct Copied {
    pub(super) src: PathBuf,
    /// Its name in the project (its kind is read off the extension).
    pub(super) name: String,
    /// The GUID it has in the project, when the run knows it.
    pub(super) guid: Option<String>,
    /// Its `.meta` text — carried or not — whose remaps (a model's materials) are references too.
    pub(super) meta: Option<Vec<u8>>,
}

/// The GUID a `.meta` gives its file: the top-level `guid:` line's 32 hex digits, lower-cased.
pub(super) fn own_guid(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let hex: String = line
            .strip_prefix("guid:")?
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        (hex.len() == 32).then(|| hex.to_ascii_lowercase())
    })
}

/// At most `cap` bytes of a regular file (never through a link); `None` when it is not one, or is
/// larger than `cap` and `whole` is asked.
fn read_file(path: &Path, cap: u64, whole: bool) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || (whole && meta.len() > cap) {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(cap)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// The GUID of the `.meta` at `path`, if there is a regular file there that names one.
pub(super) fn guid_at(path: &Path) -> Option<String> {
    own_guid(&String::from_utf8_lossy(&read_file(
        path, META_HEAD, false,
    )?))
}

/// The GUIDs of every `.meta` under the project's [`GUID_FOLDERS`], read once per run.
pub(super) fn scan_project(root: &Path, cancelled: &dyn Fn() -> bool) -> ProjectGuids {
    let mut out = ProjectGuids {
        complete: true,
        ..Default::default()
    };
    let mut read = 0usize;
    let mut stack: Vec<PathBuf> = GUID_FOLDERS.iter().map(|f| root.join(f)).collect();
    while let Some(dir) = stack.pop() {
        if cancelled() {
            out.complete = false;
            return out;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue; // no such folder (a project without packages), or unreadable
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Unity's own skip rule: these never become assets, so their GUIDs are no one's.
            if name.starts_with('.') || name.ends_with('~') {
                continue;
            }
            // Not followed: a link's type is a link's, neither a folder nor a file.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".meta") {
                read += 1;
                if read > MAX_PROJECT_METAS {
                    tracing::warn!(root = %root.display(), "import copy: the project holds more .meta files than one scan reads; no .meta is carried");
                    out.complete = false;
                    return out;
                }
                if let Some(guid) = guid_at(&entry.path()) {
                    out.guids.insert(guid);
                }
            }
        }
    }
    out
}

/// How many distinct GUIDs the copied files reference that `answers` does not hold — the
/// references the copy could not keep. Unity's built-in resources are not counted, nor a file's
/// reference to itself. Bounded as a pack walk is: a payload over [`DEP_TEXT_CAP`] is not read,
/// and no more than [`DEP_MAX_TEXT_BYTES`] in all.
pub(super) fn unanswered(copied: &[Copied], answers: &HashSet<String>) -> usize {
    let mut missing: HashSet<String> = HashSet::new();
    let mut budget = DEP_MAX_TEXT_BYTES;
    for c in copied {
        let mut texts: Vec<String> = Vec::new();
        if is_unity_yaml(&c.name) {
            let size = fs::metadata(&c.src).map(|m| m.len()).unwrap_or(u64::MAX);
            if size <= DEP_TEXT_CAP && size <= budget {
                if let Some(bytes) = read_file(&c.src, DEP_TEXT_CAP, true) {
                    budget -= bytes.len() as u64;
                    texts.push(String::from_utf8_lossy(&bytes).into_owned());
                }
            }
        }
        if let Some(meta) = &c.meta {
            texts.push(String::from_utf8_lossy(meta).into_owned());
        }
        for text in &texts {
            for guid in lodestash_ingest::deps::referenced_guids(text) {
                let guid = guid.to_ascii_lowercase();
                if c.guid.as_deref() != Some(guid.as_str()) && !answers.contains(&guid) {
                    missing.insert(guid);
                }
            }
        }
    }
    missing.len()
}

impl Engine {
    /// Each pick's own `.meta`: beside its file on disk, else its pack entry's `asset.meta`
    /// (one forward pass per archive, stopped by `cancelled`). A pick with neither — a raw export,
    /// an entry whose meta is missing, unreadable or over [`META_CARRY_CAP`] — is not in the map:
    /// Unity gives its copy a new GUID, as before.
    pub(super) fn own_metas(
        &self,
        rows: &[AssetSummaryRow],
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> HashMap<i64, OwnMeta> {
        let workspace = self.config().workspace_dir.clone();
        let mut out = HashMap::new();
        let mut from_packs = Vec::new();
        for row in rows {
            let beside = source_path(&workspace, row)
                .filter(|p| p.is_file())
                .map(|p| lodestash_ingest::deps::meta_sidecar(&p))
                .and_then(|m| read_file(&m, META_CARRY_CAP, true));
            match beside.and_then(|bytes| {
                own_guid(&String::from_utf8_lossy(&bytes)).map(|guid| OwnMeta { bytes, guid })
            }) {
                Some(m) => {
                    out.insert(row.id, m);
                }
                None => from_packs.push(row.id),
            }
        }
        if from_packs.is_empty() {
            return out;
        }
        let located: Vec<(i64, InPackEntry)> = match self.with_reader(|cat| {
            from_packs
                .iter()
                .filter_map(|&id| {
                    cat.pack_entry_locator(id)
                        .transpose()
                        .map(|l| l.map(|l| (id, l)))
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(core_err)
        }) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(error = %e.message, "import copy: pack locators could not be read; no pack .meta is carried");
                return out;
            }
        };
        let mut by_pack: BTreeMap<String, Vec<(i64, InPackEntry)>> = BTreeMap::new();
        for (id, entry) in located {
            by_pack
                .entry(entry.package_path.clone())
                .or_default()
                .push((id, entry));
        }
        for (archive, entries) in by_pack {
            if cancelled() {
                break;
            }
            let probes: Vec<TextProbe> = entries
                .iter()
                .map(|(_, e)| TextProbe {
                    guid: e.guid.clone(),
                    offset: e.offset.max(0) as u64,
                    size: e.size.max(0) as u64,
                    payload: false,
                    meta: true,
                })
                .collect();
            let texts = match read_entry_metas(Path::new(&archive), &probes, &|_, _| !cancelled()) {
                Ok(t) => t,
                Err(e) => {
                    tracing::info!(%archive, %e, "import copy: the pack's .meta files could not be read");
                    continue;
                }
            };
            for text in texts {
                let Some(meta) = text.meta else { continue };
                // The entry's folder is its GUID: a meta that names another is not this entry's.
                if own_guid(&meta) != Some(text.guid.to_ascii_lowercase()) {
                    continue;
                }
                for (id, _) in entries.iter().filter(|(_, e)| e.guid == text.guid) {
                    out.insert(
                        *id,
                        OwnMeta {
                            bytes: meta.clone().into_bytes(),
                            guid: text.guid.to_ascii_lowercase(),
                        },
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: &str = "0123456789abcdef0123456789ABCDEF";

    #[test]
    fn a_metas_own_guid_is_its_top_level_line() {
        let meta = format!("fileFormatVersion: 2\nguid: {G}\nModelImporter:\n  externalObjects:\n    second: {{fileID: 2, guid: cccccccccccccccccccccccccccccccc}}\n");
        assert_eq!(
            own_guid(&meta).as_deref(),
            Some(G.to_ascii_lowercase().as_str())
        );
        assert_eq!(own_guid("guid: 1234"), None, "not 32 digits");
        assert_eq!(
            own_guid("  guid: 0123456789abcdef0123456789abcdef"),
            None,
            "not top-level"
        );
    }

    #[test]
    fn the_project_scan_reads_unitys_folders_and_skips_what_unity_skips() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let put = |rel: &str, guid: char| {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(
                p,
                format!(
                    "fileFormatVersion: 2\nguid: {}\n",
                    guid.to_string().repeat(32)
                ),
            )
            .unwrap();
        };
        put("Assets/Art/Rock.png.meta", 'a');
        put("Packages/com.x/Runtime/A.cs.meta", 'b');
        put("Library/PackageCache/com.y@1.0/Shader.shader.meta", 'c');
        put("Assets/.hidden/Skip.png.meta", 'd');
        put("Assets/Samples~/Skip.png.meta", 'e');
        put("Library/Other/Skip.meta", 'f');
        put("Elsewhere/Skip.png.meta", '9');
        let scan = scan_project(root, &|| false);
        assert!(scan.complete);
        let mut got: Vec<char> = scan
            .guids
            .iter()
            .map(|g| g.chars().next().unwrap())
            .collect();
        got.sort();
        assert_eq!(got, ['a', 'b', 'c']);
        assert!(
            !scan_project(root, &|| true).complete,
            "a stopped scan is not complete"
        );
    }

    #[test]
    fn references_nothing_answers_are_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        let mat = dir.path().join("Rock.mat");
        let a = "a".repeat(32);
        let b = "b".repeat(32);
        let c = "c".repeat(32);
        fs::write(
            &mat,
            format!("m_Texture: {{fileID: 2800000, guid: {a}, type: 3}}\nm_Texture: {{fileID: 2800000, guid: {b}, type: 3}}\nm_Shader: {{fileID: 46, guid: 0000000000000000f000000000000000, type: 0}}\n"),
        )
        .unwrap();
        let png = dir.path().join("Rock.png");
        fs::write(&png, format!("not yaml guid: {c}")).unwrap();
        let d = "d".repeat(32);
        let copied = [
            Copied {
                src: mat,
                name: "Rock.mat".into(),
                guid: Some(a.clone()),
                meta: None,
            },
            Copied {
                src: png,
                name: "Rock.png".into(),
                guid: Some(d.clone()),
                meta: Some(format!("guid: {d}\n").into_bytes()),
            },
        ];
        let answers: HashSet<String> = HashSet::new();
        // b: nothing answers it. a: the material's own GUID; d: the picture's meta names itself.
        // The built-in shader is Unity's. The picture's bytes are not read: it is not YAML (c).
        assert_eq!(unanswered(&copied, &answers), 1);
        let answers: HashSet<String> = [b].into_iter().collect();
        assert_eq!(
            unanswered(&copied, &answers),
            0,
            "b answered by the project"
        );
    }
}
