//! What a pack entry **says** before it is extracted (UI-SPEC §4's pack browser, plan designs 9):
//! a prefab's GameObject hierarchy, read from its Unity YAML, and a text file's text.
//!
//! Both read bytes the caller pulled out of the archive (`unitypackage::read_entry_payload` /
//! `read_entry_head`, each verified against the archive's own tar header) and nothing else: no
//! file is opened, written or extracted here, nothing is compiled, run or evaluated, and a prefab
//! is not resolved against any other prefab. What is held is bounded by the caller's byte cap and
//! by `max_nodes`, never by what the archive declares.

use std::collections::{HashMap, HashSet};

use crate::deps::{file_id_in, guid_in, logical_lines};

/// Longest name a node keeps (characters); a longer one is cut and ends in `…`.
pub const NAME_MAX_CHARS: usize = 120;

/// One component on a GameObject: its Unity type (`MeshRenderer`, `BoxCollider`,
/// `MonoBehaviour`…) and, for a script, the GUID of its script asset (`m_Script`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentRef {
    pub kind: String,
    pub script: Option<String>,
}

/// One node of a prefab's hierarchy: a GameObject, or a nested prefab instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    /// 0 for a root.
    pub depth: usize,
    /// The GameObject's `m_Name`; for a nested instance, the name its modifications give it
    /// (empty when they give none — the caller may name it after its source).
    pub name: String,
    /// Its components in the GameObject's own order, `Transform` / `RectTransform` left out
    /// (every GameObject has one). Empty for a nested instance: those live in its source.
    pub components: Vec<ComponentRef>,
    /// A nested prefab instance (`PrefabInstance`) — the GUID of its source prefab, when the file
    /// names one.
    pub instance: Option<Option<String>>,
}

/// A prefab's hierarchy, depth-first in the file's own child order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrefabTree {
    /// At most `max_nodes` of them.
    pub nodes: Vec<TreeNode>,
    /// Every node reached, the ones past `max_nodes` included.
    pub total: usize,
}

/// Why a prefab's hierarchy was not read — each a plain line the pack browser shows as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRefusal {
    /// Unity's binary serialization ("Force Binary"): not text at all.
    Binary,
    /// Text, but not Unity's YAML (no `%YAML` head), or not UTF-8.
    NotUnityYaml,
    /// Unity YAML with no GameObject or prefab instance in it.
    NoObjects,
}

impl std::fmt::Display for TreeRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Binary => {
                "This prefab is saved in Unity's binary form — only a text (YAML) prefab's \
                 hierarchy is read from the archive."
            }
            Self::NotUnityYaml => {
                "This prefab is not Unity YAML the app can read — its hierarchy is not shown."
            }
            Self::NoObjects => "This prefab holds no GameObject — there is no hierarchy to show.",
        })
    }
}

/// One `--- !u!<class> &<fileID>` document, as far as a hierarchy needs it.
#[derive(Default)]
struct Doc {
    id: i64,
    stripped: bool,
    kind: String,
    name: Option<String>,
    game_object: Option<i64>,
    father: Option<i64>,
    children: Vec<i64>,
    components: Vec<i64>,
    script: Option<String>,
    prefab_instance: Option<i64>,
    transform_parent: Option<i64>,
    source: Option<String>,
    /// The first `m_Name` a `PrefabInstance`'s modifications set — the instance root's, as Unity
    /// writes it first.
    renamed: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Children,
    Components,
    Modifications,
}

/// A node of the tree under construction: a GameObject by its Transform's fileID, or an instance.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Root,
    Object(i64),
    Instance(i64),
}

/// A YAML scalar as Unity writes one: plain, `'single'` (with `''` for a quote) or `"double"`.
fn scalar(raw: &str) -> String {
    let v = raw.trim();
    if let Some(inner) = v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    if let Some(inner) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    v.to_string()
}

fn cut(name: String) -> String {
    if name.chars().count() <= NAME_MAX_CHARS {
        return name;
    }
    let mut s: String = name.chars().take(NAME_MAX_CHARS - 1).collect();
    s.push('…');
    s
}

/// The documents of a Unity YAML file — a line scan, as [`crate::deps::prefab_evidence`] reads
/// one: Unity's writer is regular, a prefab runs to megabytes, and a `stripped` document is not
/// valid YAML for a general parser anyway.
fn documents(yaml: &str) -> Vec<Doc> {
    let mut docs: Vec<Doc> = Vec::new();
    let mut list: Option<(List, usize)> = None;
    let mut pending_name = false;
    for line in logical_lines(yaml) {
        if let Some(header) = line.strip_prefix("--- !u!") {
            let mut parts = header.split_whitespace();
            let _class = parts.next();
            let id = parts
                .next()
                .and_then(|a| a.strip_prefix('&'))
                .and_then(|id| id.parse().ok())
                .unwrap_or(0);
            docs.push(Doc {
                id,
                stripped: parts.any(|p| p == "stripped"),
                ..Doc::default()
            });
            list = None;
            pending_name = false;
            continue;
        }
        let Some(doc) = docs.last_mut() else {
            continue; // the `%YAML` / `%TAG` preamble
        };
        if doc.kind.is_empty() {
            if let Some(kind) = line.strip_suffix(':').filter(|k| !k.starts_with(' ')) {
                doc.kind = kind.trim().to_string();
            }
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            match list {
                Some((List::Children, at)) if indent == at => doc.children.extend(file_id_in(item)),
                Some((List::Components, at)) if indent == at => {
                    doc.components.extend(file_id_in(item))
                }
                Some((List::Modifications, at)) if indent == at => {
                    // A new modification: `- target: {…}`, then its own keys below it.
                    pending_name = false;
                }
                _ => {}
            }
            continue;
        }
        if let Some((List::Modifications, at)) = list {
            if indent > at {
                if let Some((key, rest)) = trimmed.split_once(':') {
                    match key {
                        "propertyPath" => pending_name = rest.trim() == "m_Name",
                        "value" if pending_name => {
                            if doc.renamed.is_none() {
                                doc.renamed = Some(scalar(rest));
                            }
                            pending_name = false;
                        }
                        _ => {}
                    }
                }
                continue;
            }
        }
        list = None;
        let Some((key, rest)) = trimmed.split_once(':') else {
            continue;
        };
        let top = indent == 2;
        match key {
            "m_Name" if top => doc.name = Some(scalar(rest)),
            "m_GameObject" if top => doc.game_object = file_id_in(rest),
            "m_Father" if top => doc.father = file_id_in(rest),
            "m_Children" if rest.trim().is_empty() => list = Some((List::Children, indent)),
            "m_Children" => {} // `m_Children: []`
            "m_Component" if rest.trim().is_empty() => list = Some((List::Components, indent)),
            "m_Script" if top => doc.script = guid_in(rest),
            "m_PrefabInstance" if top => doc.prefab_instance = file_id_in(rest),
            "m_TransformParent" => doc.transform_parent = file_id_in(rest),
            "m_Modifications" if rest.trim().is_empty() => {
                list = Some((List::Modifications, indent))
            }
            "m_SourcePrefab" | "m_ParentPrefab" if top => doc.source = guid_in(rest),
            _ => {}
        }
    }
    docs
}

fn is_transform(kind: &str) -> bool {
    kind == "Transform" || kind == "RectTransform"
}

/// A prefab's GameObject hierarchy from its bytes: names, nesting and each object's component
/// types, nested prefab instances as nodes of their own (their insides are in their source prefab,
/// which is not read). At most `max_nodes` are kept; `total` counts every node reached. Nothing
/// is evaluated: a script is a GUID.
pub fn prefab_tree(bytes: &[u8], max_nodes: usize) -> Result<PrefabTree, TreeRefusal> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if !bytes.starts_with(b"%YAML") {
        let head = &bytes[..bytes.len().min(1024)];
        return Err(if head.contains(&0) {
            TreeRefusal::Binary
        } else {
            TreeRefusal::NotUnityYaml
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| TreeRefusal::NotUnityYaml)?;
    let docs = documents(text);

    let by_id: HashMap<i64, &Doc> = docs
        .iter()
        .filter(|d| d.id != 0)
        .map(|d| (d.id, d))
        .collect();
    // A nested instance's stand-in Transform (`stripped`) → the instance it stands for.
    let stand_in: HashMap<i64, i64> = docs
        .iter()
        .filter(|d| d.stripped && is_transform(&d.kind))
        .filter_map(|d| Some((d.id, d.prefab_instance?)))
        .collect();
    let parent_of = |father: Option<i64>| -> Key {
        match father.unwrap_or(0) {
            0 => Key::Root,
            f => match stand_in.get(&f) {
                Some(&instance) => Key::Instance(instance),
                None => Key::Object(f),
            },
        }
    };

    // Each node under its parent, in document order first.
    let mut children: HashMap<Key, Vec<Key>> = HashMap::new();
    for d in &docs {
        if d.stripped {
            continue;
        }
        if is_transform(&d.kind) {
            let has_object = d
                .game_object
                .and_then(|g| by_id.get(&g))
                .is_some_and(|g| g.kind == "GameObject" && !g.stripped);
            if has_object {
                children
                    .entry(parent_of(d.father))
                    .or_default()
                    .push(Key::Object(d.id));
            }
        } else if d.kind == "PrefabInstance" {
            children
                .entry(parent_of(d.transform_parent))
                .or_default()
                .push(Key::Instance(d.id));
        }
    }
    // Then, under a Transform, in its own `m_Children` order (what the editor shows).
    for (parent, kids) in children.iter_mut() {
        let Key::Object(t) = parent else { continue };
        let Some(order) = by_id.get(t).map(|d| &d.children) else {
            continue;
        };
        let rank = |k: &Key| {
            let id = match k {
                Key::Object(id) => Some(*id),
                // An instance is listed by its stand-in Transform, when it is listed at all.
                Key::Instance(i) => stand_in.iter().find(|(_, v)| *v == i).map(|(s, _)| *s),
                Key::Root => None,
            };
            id.and_then(|id| order.iter().position(|c| *c == id))
                .unwrap_or(usize::MAX)
        };
        kids.sort_by_key(rank); // stable: the unlisted keep document order, last
    }

    let mut tree = PrefabTree::default();
    let mut seen: HashSet<Key> = HashSet::new();
    let mut stack: Vec<(Key, usize)> = children
        .get(&Key::Root)
        .map(|r| r.iter().rev().map(|k| (*k, 0)).collect())
        .unwrap_or_default();
    while let Some((key, depth)) = stack.pop() {
        if !seen.insert(key) {
            continue; // a cycle in a malformed file
        }
        tree.total += 1;
        if tree.nodes.len() < max_nodes {
            tree.nodes.push(node(key, depth, &by_id));
        }
        if let Some(kids) = children.get(&key) {
            stack.extend(kids.iter().rev().map(|k| (*k, depth + 1)));
        }
    }
    if tree.total == 0 {
        return Err(TreeRefusal::NoObjects);
    }
    Ok(tree)
}

fn node(key: Key, depth: usize, by_id: &HashMap<i64, &Doc>) -> TreeNode {
    match key {
        Key::Instance(id) => {
            let d = by_id.get(&id);
            TreeNode {
                depth,
                name: cut(d.and_then(|d| d.renamed.clone()).unwrap_or_default()),
                components: Vec::new(),
                instance: Some(d.and_then(|d| d.source.clone())),
            }
        }
        Key::Object(t) => {
            let object = by_id
                .get(&t)
                .and_then(|tr| tr.game_object)
                .and_then(|g| by_id.get(&g));
            let components = object
                .map(|o| {
                    o.components
                        .iter()
                        .filter_map(|c| by_id.get(c))
                        .filter(|c| !is_transform(&c.kind) && !c.stripped)
                        .map(|c| ComponentRef {
                            kind: c.kind.clone(),
                            script: c.script.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            TreeNode {
                depth,
                name: cut(object.and_then(|o| o.name.clone()).unwrap_or_default()),
                components,
                instance: None,
            }
        }
        // The root is never pushed: the walk starts from its children.
        Key::Root => TreeNode {
            depth,
            name: String::new(),
            components: Vec::new(),
            instance: None,
        },
    }
}

/// A text entry's head as the pack browser shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryText {
    pub text: String,
    /// Lines in `text`.
    pub lines: usize,
    /// `text` is less than the entry: it stops at the cap (at the last whole line before it).
    pub truncated: bool,
}

/// Why a text entry is not shown as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotText;

impl std::fmt::Display for NotText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("This file is not text — it holds binary data, so it is not shown.")
    }
}

/// `head` — the first bytes of an entry of `size` bytes, at most the cap — as text: UTF-8 (its
/// byte-order mark dropped), or UTF-16 by its mark; bytes that are not UTF-8 shown as `�`. A NUL
/// in what would be UTF-8 says it is binary ([`NotText`]). Cut short of the whole entry, it stops
/// at its last line break (or its last whole character, on one long line). Only decoded: nothing
/// is compiled, run or evaluated.
pub fn entry_text(head: &[u8], size: u64) -> Result<EntryText, NotText> {
    let truncated = (head.len() as u64) < size;
    let mut text = if let Some(rest) = head.strip_prefix(b"\xFF\xFE") {
        utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = head.strip_prefix(b"\xFE\xFF") {
        utf16(rest, u16::from_be_bytes)
    } else {
        let bytes = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
        if bytes.contains(&0) {
            return Err(NotText);
        }
        // A cut head can end inside a character: keep what is whole.
        let whole = match std::str::from_utf8(bytes) {
            Ok(_) => bytes,
            Err(e) if truncated && e.error_len().is_none() => &bytes[..e.valid_up_to()],
            Err(_) => bytes,
        };
        String::from_utf8_lossy(whole).into_owned()
    };
    if truncated {
        if let Some(end) = text.rfind('\n') {
            text.truncate(end + 1);
        }
    }
    let text = text.replace("\r\n", "\n");
    let lines = if text.is_empty() {
        0
    } else {
        text.lines().count()
    };
    Ok(EntryText {
        text,
        lines,
        truncated,
    })
}

fn utf16(bytes: &[u8], word: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|p| word([p[0], p[1]])).collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A modern prefab: a root with a mesh and a collider, two children (one a script carrier with
    /// a child of its own) in `m_Children` order — the reverse of the documents' — and a nested
    /// prefab instance under the root, renamed by its modifications, with an object added inside it.
    const PREFAB: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &100
GameObject:
  m_ObjectHideFlags: 0
  serializedVersion: 6
  m_Component:
  - component: {fileID: 400}
  - component: {fileID: 3300}
  - component: {fileID: 2300}
  - component: {fileID: 6500}
  m_Layer: 0
  m_Name: SM_Bld_Tower
--- !u!4 &400
Transform:
  m_GameObject: {fileID: 100}
  m_Children:
  - {fileID: 402}
  - {fileID: 401}
  - {fileID: 9000}
  m_Father: {fileID: 0}
--- !u!33 &3300
MeshFilter:
  m_GameObject: {fileID: 100}
  m_Mesh: {fileID: 4300000, guid: 0123456789abcdef0123456789abcdef, type: 3}
--- !u!23 &2300
MeshRenderer:
  m_GameObject: {fileID: 100}
--- !u!65 &6500
BoxCollider:
  m_GameObject: {fileID: 100}
--- !u!1 &101
GameObject:
  m_Component:
  - component: {fileID: 401}
  - component: {fileID: 11400}
  m_Name: 'Spawner ''A'''
--- !u!4 &401
Transform:
  m_GameObject: {fileID: 101}
  m_Children:
  - {fileID: 403}
  m_Father: {fileID: 400}
--- !u!114 &11400
MonoBehaviour:
  m_GameObject: {fileID: 101}
  m_Script: {fileID: 11500000, guid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,
    type: 3}
  m_Name:
--- !u!1 &102
GameObject:
  m_Component:
  - component: {fileID: 402}
  m_Name: LOD0
--- !u!4 &402
Transform:
  m_GameObject: {fileID: 102}
  m_Children: []
  m_Father: {fileID: 400}
--- !u!1 &103
GameObject:
  m_Component:
  - component: {fileID: 403}
  m_Name: Muzzle
--- !u!4 &403
Transform:
  m_GameObject: {fileID: 103}
  m_Father: {fileID: 401}
--- !u!1001 &5000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 400}
    m_Modifications:
    - target: {fileID: 1, guid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, type: 3}
      propertyPath: m_LocalPosition.x
      value: 2
      objectReference: {fileID: 0}
    - target: {fileID: 1, guid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, type: 3}
      propertyPath: m_Name
      value: Streetlight (2)
      objectReference: {fileID: 0}
    m_RemovedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, type: 3}
--- !u!4 &9000 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 4, guid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, type: 3}
  m_PrefabInstance: {fileID: 5000}
--- !u!1 &104
GameObject:
  m_Component:
  - component: {fileID: 404}
  m_Name: Bulb
--- !u!4 &404
Transform:
  m_GameObject: {fileID: 104}
  m_Father: {fileID: 9000}
";

    fn lines(tree: &PrefabTree) -> Vec<String> {
        tree.nodes
            .iter()
            .map(|n| {
                let comps: Vec<String> = n
                    .components
                    .iter()
                    .map(|c| match &c.script {
                        Some(g) => format!("{}<{}>", c.kind, &g[..4]),
                        None => c.kind.clone(),
                    })
                    .collect();
                let inst = match &n.instance {
                    Some(Some(g)) => format!(" @{}", &g[..4]),
                    Some(None) => " @?".to_string(),
                    None => String::new(),
                };
                format!(
                    "{}{} [{}]{inst}",
                    "  ".repeat(n.depth),
                    n.name,
                    comps.join(",")
                )
            })
            .collect()
    }

    #[test]
    fn a_prefab_reads_as_its_hierarchy_in_the_editors_order() {
        let tree = prefab_tree(PREFAB.as_bytes(), 100).unwrap();
        assert_eq!(
            lines(&tree),
            [
                "SM_Bld_Tower [MeshFilter,MeshRenderer,BoxCollider]",
                "  LOD0 []",
                "  Spawner 'A' [MonoBehaviour<aaaa>]",
                "    Muzzle []",
                "  Streetlight (2) [] @bbbb",
                "    Bulb []",
            ]
        );
        assert_eq!(tree.total, 6);
    }

    #[test]
    fn past_the_cap_the_nodes_stop_and_the_total_does_not() {
        let tree = prefab_tree(PREFAB.as_bytes(), 2).unwrap();
        assert_eq!(tree.nodes.len(), 2);
        assert_eq!(tree.total, 6);
    }

    #[test]
    fn a_variant_is_its_instance_at_the_root() {
        let variant = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!1001 &1\nPrefabInstance:\n  m_Modification:\n    m_TransformParent: {fileID: 0}\n    m_Modifications: []\n  m_SourcePrefab: {fileID: 100100000, guid: cccccccccccccccccccccccccccccccc, type: 3}\n";
        let tree = prefab_tree(variant.as_bytes(), 10).unwrap();
        assert_eq!(lines(&tree), [" [] @cccc"]);
    }

    #[test]
    fn binary_malformed_and_empty_prefabs_are_refused_in_plain_words() {
        let binary = [&[0u8, 0, 0, 0x60, 0, 0, 0x11][..], &[0u8; 64][..]].concat();
        assert_eq!(prefab_tree(&binary, 10), Err(TreeRefusal::Binary));
        assert_eq!(
            prefab_tree(b"{\"not\": \"yaml\"}", 10),
            Err(TreeRefusal::NotUnityYaml)
        );
        assert_eq!(
            prefab_tree(b"%YAML 1.1\n\xFF\xFE broken", 10),
            Err(TreeRefusal::NotUnityYaml)
        );
        assert_eq!(
            prefab_tree(b"%YAML 1.1\n--- !u!21 &2\nMaterial:\n  m_Name: M\n", 10),
            Err(TreeRefusal::NoObjects)
        );
        for refusal in [
            TreeRefusal::Binary,
            TreeRefusal::NotUnityYaml,
            TreeRefusal::NoObjects,
        ] {
            assert!(refusal.to_string().ends_with('.'), "{refusal}");
        }
    }

    /// A malformed file whose fathers loop never reaches a root: those objects are not shown, and
    /// the walk ends.
    #[test]
    fn objects_whose_fathers_loop_are_not_reached() {
        let object = |go: i64, t: i64, name: &str, father: i64| {
            format!("--- !u!1 &{go}\nGameObject:\n  m_Name: {name}\n--- !u!4 &{t}\nTransform:\n  m_GameObject: {{fileID: {go}}}\n  m_Father: {{fileID: {father}}}\n")
        };
        let looped = format!(
            "%YAML 1.1\n{}{}{}",
            object(1, 2, "A", 0),
            object(3, 4, "B", 6),
            object(5, 6, "C", 4)
        );
        let tree = prefab_tree(looped.as_bytes(), 10).unwrap();
        assert_eq!(lines(&tree), ["A []"]);
        assert_eq!(tree.total, 1);
    }

    #[test]
    fn a_long_name_is_cut() {
        let long = "x".repeat(500);
        let yaml = format!("%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: {long}\n--- !u!4 &2\nTransform:\n  m_GameObject: {{fileID: 1}}\n  m_Father: {{fileID: 0}}\n");
        let tree = prefab_tree(yaml.as_bytes(), 10).unwrap();
        assert_eq!(tree.nodes[0].name.chars().count(), NAME_MAX_CHARS);
        assert!(tree.nodes[0].name.ends_with('…'));
    }

    #[test]
    fn text_is_decoded_and_a_cut_head_stops_at_its_last_line() {
        let whole = entry_text(b"\xEF\xBB\xBFusing UnityEngine;\r\nclass A {}\n", 31).unwrap();
        assert_eq!(whole.text, "using UnityEngine;\nclass A {}\n");
        assert_eq!((whole.lines, whole.truncated), (2, false));

        let cut = entry_text(b"line one\nline two\nline thr", 1000).unwrap();
        assert_eq!(cut.text, "line one\nline two\n");
        assert_eq!((cut.lines, cut.truncated), (2, true));

        // A head cut inside a character keeps the whole ones (é is two bytes).
        let mid = entry_text("caf\u{e9}".as_bytes().split_last().unwrap().1, 10).unwrap();
        assert_eq!(mid.text, "caf");

        let wide = entry_text(b"\xFF\xFEh\0i\0", 6).unwrap();
        assert_eq!(wide.text, "hi");

        assert_eq!(entry_text(b"PK\x03\x04\0\0binary", 12), Err(NotText));
        assert_eq!(entry_text(b"", 0).unwrap().lines, 0);
    }
}
