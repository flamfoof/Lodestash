//! What a pack entry **says**, read from the archive before it is extracted (plan designs 9;
//! UI-SPEC §4's pack browser): a prefab's GameObject hierarchy (`package_entry_hierarchy`) and a
//! script's, shader's or text file's text (`package_entry_text`).
//!
//! **Read only, bounded by this build, and never evaluated.** Each read is the pack browser's other
//! archive reads over again: the entry's catalogued locator, the payload verified against its own
//! tar header (`read_entry_payload` / `read_entry_head`), refused before the archive is opened when
//! the size the archive declares is over this build's bound, under a heavy-work slot
//! ([`Engine::heavy`]), cached in the preview cache under the archive's stamp. A prefab is a line
//! scan of its YAML (`lodestash_ingest::entry_contents`) — no other prefab is opened, no script
//! resolved past its file's name in the same pack; text is decoded and nothing more. Both are
//! `Ui`-audience (designs 9 *Choices*): no agent tool reads a pack's entries.

use std::collections::HashMap;
use std::path::Path;

use lodestash_core::catalog::{PackageEntryRecord, PackageListing};
use lodestash_ingest::entry_contents::{entry_text, prefab_tree, TreeNode};
use lodestash_ingest::unitypackage::{read_entry_head, read_entry_payload};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::entries::{entry_cache_key, payload_err};
use crate::Engine;

/// The largest prefab whose hierarchy is read (16 MiB, as the archive declares it) — refused
/// before the archive is opened. A city block's prefab is a few MiB; past this it is baked data.
pub(super) const HIERARCHY_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// The most nodes a hierarchy answers; the rest are counted (`total`), not listed.
pub(super) const HIERARCHY_MAX_NODES: usize = 500;
/// The most components one node lists; the rest are counted (`more_components`).
pub(super) const NODE_MAX_COMPONENTS: usize = 12;
/// The most of a text entry read and answered (256 KiB); the rest is never inflated.
pub(super) const TEXT_MAX_BYTES: u64 = 256 * 1024;

/// What `package_entry_text` reads as text, by extension, and what it calls it.
pub(crate) fn text_language(pathname: &str) -> Option<&'static str> {
    let ext = Path::new(pathname)
        .extension()?
        .to_string_lossy()
        .to_lowercase();
    Some(match ext.as_str() {
        "cs" => "C#",
        "js" => "JavaScript",
        "shader" | "hlsl" | "cginc" | "compute" | "glsl" | "shadergraph" | "shadersubgraph" => {
            "shader"
        }
        "json" | "asmdef" | "asmref" | "inputactions" => "JSON",
        "txt" => "text",
        "md" => "Markdown",
        "xml" | "uxml" => "XML",
        "uss" => "USS",
        "yaml" | "yml" => "YAML",
        "csv" => "CSV",
        _ => return None,
    })
}

/// Whether `package_entry_hierarchy` reads the entry at `pathname`.
pub(crate) fn is_prefab(pathname: &str) -> bool {
    Path::new(pathname)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("prefab"))
}

/// The file stem of an entry of this pack, by GUID — how a script or a nested prefab is named.
fn stem_of(entries: &HashMap<String, PackageEntryRecord>, guid: &str) -> Option<String> {
    let path = entries.get(guid)?.pathname.as_deref()?;
    Some(Path::new(path).file_stem()?.to_string_lossy().into_owned())
}

fn prefab_node(n: TreeNode, entries: &HashMap<String, PackageEntryRecord>) -> PrefabNode {
    let more_components = n.components.len().saturating_sub(NODE_MAX_COMPONENTS);
    let components = n
        .components
        .into_iter()
        .take(NODE_MAX_COMPONENTS)
        .map(|c| {
            c.script
                .as_deref()
                .and_then(|g| stem_of(entries, g))
                .unwrap_or(c.kind)
        })
        .collect();
    let source_guid = n
        .instance
        .clone()
        .flatten()
        .filter(|g| entries.contains_key(g));
    let name = if n.name.is_empty() {
        source_guid
            .as_deref()
            .and_then(|g| stem_of(entries, g))
            .unwrap_or_default()
    } else {
        n.name
    };
    PrefabNode {
        depth: n.depth as u32,
        name,
        components,
        more_components,
        instance: n.instance.is_some(),
        source_guid,
    }
}

/// The pack, its entries by GUID, and the entry asked for: its pathname, offset and size.
type Located = (
    PackageListing,
    HashMap<String, PackageEntryRecord>,
    String,
    u64,
    u64,
);

impl Engine {
    /// The pack, its entries, and the one asked for with its locator — or why there is none.
    fn located(&self, args: &PackEntryArgs) -> Result<Located, ApiError> {
        let (pkg, entries) = self.pack_with_entries(args.package_id)?;
        let entry = entries.get(&args.guid).ok_or_else(|| {
            ApiError::new(
                codes::NOT_FOUND,
                format!(
                    "{} is not a recorded entry of {} — Sync the pack first",
                    args.guid, pkg.name
                ),
            )
        })?;
        let pathname = entry.pathname.clone().unwrap_or_default();
        let (Some(offset), Some(size)) = (entry.tar_offset, entry.size_bytes) else {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "{}'s record of {pathname:?} has no locator — Sync the pack first",
                    pkg.name
                ),
            ));
        };
        let (offset, size) = (offset.max(0) as u64, size.max(0) as u64);
        Ok((pkg, entries, pathname, offset, size))
    }

    /// `package_entry_hierarchy` — a prefab entry's GameObject hierarchy, read from its Unity YAML
    /// in the archive before it is extracted: at most [`HIERARCHY_MAX_NODES`] nodes (the rest
    /// counted), [`NODE_MAX_COMPONENTS`] components each; a script named by its file in the same
    /// pack, a nested prefab by its overrides or its source's file. A prefab over
    /// [`HIERARCHY_MAX_BYTES`] is `413`, refused before the archive is opened; a binary or
    /// malformed one `422`, in a plain line the pane shows as it is.
    pub(crate) fn package_entry_hierarchy(
        &self,
        args: PackEntryArgs,
    ) -> Result<PackEntryHierarchy, ApiError> {
        let (pkg, entries, pathname, offset, size) = self.located(&args)?;
        let file = Path::new(&pathname)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| args.guid.clone());
        if !is_prefab(&pathname) {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("{file} is not a prefab — only a prefab has a hierarchy"),
            ));
        }
        if size > HIERARCHY_MAX_BYTES {
            return Err(ApiError::new(
                codes::TOO_LARGE,
                format!(
                    "{file} is {} MiB — a prefab's hierarchy is read from the archive up to {} MiB.",
                    size.div_ceil(1024 * 1024),
                    HIERARCHY_MAX_BYTES / (1024 * 1024)
                ),
            ));
        }
        let key = entry_cache_key(&pkg, &args.guid, offset, size)?;
        let dest = self
            .config()
            .cache_dir
            .join(format!("entry_tree_{key}_{HIERARCHY_MAX_NODES}.json"));
        if let Some(cached) = std::fs::read(&dest)
            .ok()
            .and_then(|b| serde_json::from_slice::<PackEntryHierarchy>(&b).ok())
        {
            return Ok(cached);
        }
        let (archive, guid) = (pkg.package_path.clone(), args.guid.clone());
        let tree = self.heavy(move || {
            let bytes = read_entry_payload(Path::new(&archive), &guid, offset, size)
                .map_err(payload_err)?;
            prefab_tree(&bytes, HIERARCHY_MAX_NODES)
                .map_err(|why| ApiError::new(codes::INVALID, why.to_string()))
        })?;
        let answer = PackEntryHierarchy {
            package_id: args.package_id,
            guid: args.guid,
            nodes: tree
                .nodes
                .into_iter()
                .map(|n| prefab_node(n, &entries))
                .collect(),
            total: tree.total,
        };
        if let Ok(json) = serde_json::to_vec(&answer) {
            let _ = std::fs::create_dir_all(&self.config().cache_dir);
            let _ = std::fs::write(&dest, json);
        }
        Ok(answer)
    }

    /// `package_entry_text` — a script's, shader's or text file's text, read from the archive
    /// before it is extracted: its first [`TEXT_MAX_BYTES`] only (the rest is never inflated), cut
    /// at the last whole line, `truncated` saying so. Decoded and nothing else — a NUL in it is
    /// binary, `422`. Which files are text is [`text_language`]'s list.
    pub(crate) fn package_entry_text(
        &self,
        args: PackEntryArgs,
    ) -> Result<PackEntryText, ApiError> {
        let (pkg, _, pathname, offset, size) = self.located(&args)?;
        let file = Path::new(&pathname)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| args.guid.clone());
        let Some(language) = text_language(&pathname) else {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("{file} is not read as text — only a script, a shader or a text file is"),
            ));
        };
        let key = entry_cache_key(&pkg, &args.guid, offset, size)?;
        let dest = self
            .config()
            .cache_dir
            .join(format!("entry_text_{key}_{TEXT_MAX_BYTES}.json"));
        if let Some(cached) = std::fs::read(&dest)
            .ok()
            .and_then(|b| serde_json::from_slice::<PackEntryText>(&b).ok())
        {
            return Ok(cached);
        }
        let (archive, guid) = (pkg.package_path.clone(), args.guid.clone());
        let read = self.heavy(move || {
            let head = read_entry_head(Path::new(&archive), &guid, offset, size, TEXT_MAX_BYTES)
                .map_err(payload_err)?;
            entry_text(&head, size).map_err(|why| ApiError::new(codes::INVALID, why.to_string()))
        })?;
        let answer = PackEntryText {
            package_id: args.package_id,
            guid: args.guid,
            language: language.to_string(),
            text: read.text,
            lines: read.lines,
            truncated: read.truncated,
            size_bytes: size,
        };
        if let Ok(json) = serde_json::to_vec(&answer) {
            let _ = std::fs::create_dir_all(&self.config().cache_dir);
            let _ = std::fs::write(&dest, json);
        }
        Ok(answer)
    }
}
