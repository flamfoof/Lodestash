// The Unity Assets screen's view model (UI-SPEC §0.2, §4 note, §19): the packs that are their own
// library, as cards; and what a discovery found, as the import dialog lists it. Pure — the
// gallery's fixture and the engine's answers go through the same functions.

import type { DiscoveredPackage, EntriesImported, PackageRow, PackDirNode, PackEntry, PackEntryDependencies, PackEntryHierarchy, PackEntryText, PackSynced, SourceRow } from "../../api/generated";
import type { IconName, TypeTone } from "../../ui";
import { MEDIA_TYPES, type MediaType } from "../asset/model";
import { colorSpaceLabel, formatBytes, typeLabel, typeTone } from "../asset/present";
import { plural } from "../packages/packages";

export interface Kind {
  label: string;
  tone: TypeTone;
  icon: IconName;
}

const KINDS: Record<string, Kind> = {
  model_3d: { label: "3D Models", tone: "model", icon: "type-model" },
  audio: { label: "Audio", tone: "sound", icon: "type-sound" },
  image: { label: "Images", tone: "image", icon: "type-image" },
  texture: { label: "Textures", tone: "texture", icon: "type-texture" },
  material: { label: "Materials", tone: "material", icon: "type-material" },
  sprite: { label: "Sprites", tone: "sprite", icon: "type-sprite" },
};

/**
 * What a pack mostly is: the media type with the most assets, in that type's colour. The words are
 * the pack's own category when the discovery named one, else the type's.
 */
export function kindOf(row: Pick<PackageRow, "by_type" | "category">): Kind | null {
  const top = [...row.by_type].filter((t) => t.count > 0 && KINDS[t.media_type]).sort((a, b) => b.count - a.count)[0];
  if (!top) return null;
  const kind = KINDS[top.media_type];
  return row.category ? { ...kind, label: row.category } : kind;
}

export interface UnityCard {
  pack: PackageRow;
  title: string;
  sub: string;
  path: string;
  figures: string;
  kind: Kind | null;
}

/** A card's line under its name: `publisher · v<version>` — the publisher alone when the pack states no version. */
export const packLine = (pack: Pick<PackageRow, "publisher" | "version">): string => (pack.version ? `${pack.publisher} · v${pack.version.replace(/^v/i, "")}` : pack.publisher);

/** The cards: every pack added to the library as its own entry (`pinned`), in the engine's order. */
export function unityCards(rows: readonly PackageRow[]): UnityCard[] {
  return rows
    .filter((r) => r.pinned)
    .map((pack) => ({ pack, title: pack.name, sub: packLine(pack), path: pack.package_path, figures: `${pack.count} assets · ${formatBytes(pack.bytes)}`, kind: kindOf(pack) }));
}

/**
 * What a ↻ Sync found, as its toast says it (the prototype's words, state `unity+pack+synced`): the entries the archive holds now, how many of them
 * are new assets, and — apart, since nothing is removed — how many entries the archive no longer
 * has (their assets and extracted bytes stay). `changed` when anything was added or gone.
 */
export function syncLine(name: string, r: PackSynced): { line: string; changed: boolean } {
  const n = (v: number) => v.toLocaleString("en-US");
  const parts = [`${n(r.entries)} ${r.entries === 1 ? "entry" : "entries"}`, r.added ? `${n(r.added)} new` : "nothing new"];
  const gone = r.gone ? ` · ${n(r.gone)} no longer in the archive — kept, nothing removed` : "";
  return { line: `↻ Synced ${name}: ${parts.join(" · ")}${gone}`, changed: r.added > 0 || r.gone > 0 };
}

/** An entry's type mark: its media type's tone and word; null for what Lodestash does not catalogue. */
export interface EntryKind {
  tone: TypeTone;
  label: string;
}

/** `PackEntry.media_type` as a mark (the prototype's coloured glyph); null for a script, a prefab, a `package.json`, or a type this build does not know. */
export function entryKind(entry: Pick<PackEntry, "media_type">): EntryKind | null {
  const media = entry.media_type;
  if (!media || !(MEDIA_TYPES as readonly string[]).includes(media)) return null;
  return { tone: typeTone(media as MediaType), label: typeLabel(media as MediaType) };
}

/** An entry's file extension, lower case ("" for none). */
const extOf = (entry: Pick<PackEntry, "pathname">): string => {
  const name = (entry.pathname ?? "").slice((entry.pathname ?? "").lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
};

/** The model formats `package_entry_preview` draws out of the archive (`mesh::untrusted_model_ext`). */
const DRAWN_MODELS = new Set(["fbx", "obj", "glb"]);

/** A model entry `package_entry_preview` draws before extraction: an FBX, OBJ or GLB. */
export const drawnModel = (entry: Pick<PackEntry, "media_type" | "pathname">): boolean => entry.media_type === "model_3d" && DRAWN_MODELS.has(extOf(entry));

/**
 * A model entry the pane can orbit: one `package_entry_preview` draws. An entry the catalog holds as
 * an asset is read as the asset's mesh (`asset_mesh`, designs 11), its slots painted from the graph;
 * one a sealed pack holds, never extracted and no asset, as the entry's own (`package_entry_mesh`,
 * designs 14 §3), untextured. Either way the archive is only read, by the engine's verified pull.
 */
export const orbitableEntry = (entry: Pick<PackEntry, "media_type" | "pathname">): boolean => drawnModel(entry);

/** The orbitable entry's caption, by what its viewport reports (null: not orbitable). */
export function orbitCaption(view: { state: "loading" } | { state: "ready" } | { state: "failed"; why: string }): string {
  if (view.state === "ready") return "drag to orbit · scroll zooms · double-click fits";
  if (view.state === "failed") return `still · no 3D view: ${view.why}`;
  return "still · loading the 3D view";
}

/**
 * What `package_entry_preview` draws before extraction: an image or texture entry (not a PSD), and
 * a model in a format it reads from the archive. Everything else says why it has no preview.
 */
export const previewable = (entry: Pick<PackEntry, "media_type" | "pathname">): boolean =>
  ((entry.media_type === "image" || entry.media_type === "texture") && extOf(entry) !== "psd") || drawnModel(entry);

/**
 * Why the pack browser draws no picture of an entry before it is extracted — the engine's own
 * reasons (`package_entry_preview`'s refusal): a prefab is assembled by Unity from other entries,
 * a script is code, a model in another format is drawn once extracted. Null for what is drawn
 * (a picture, a model it reads, a sound's waveform).
 */
export function noPreviewReason(entry: Pick<PackEntry, "media_type" | "pathname">): string | null {
  if (previewable(entry) || entry.media_type === "audio" || listed(entry)) return null;
  const ext = extOf(entry);
  if (["boo", "dll"].includes(ext)) return "No preview — a script or shader is code; it has no picture.";
  if (entry.media_type === "model_3d") return `No preview before extraction for a .${ext} model — FBX, OBJ and GLB are drawn from the archive; extract it and the Library draws it.`;
  if (ext === "psd") return "No preview before extraction for a .psd — extract it and the Library draws it.";
  return "No preview before extraction for this kind of file — extract it to see it.";
}

/**
 * The extensions `package_entry_text` reads as text — the engine's own list (`text_language`,
 * designs 9): scripts, shaders, and text and data files.
 */
const TEXT_EXTENSIONS = ["cs", "js", "shader", "hlsl", "cginc", "compute", "glsl", "shadergraph", "shadersubgraph", "json", "asmdef", "asmref", "inputactions", "txt", "md", "xml", "uxml", "uss", "yaml", "yml", "csv"];

/** A prefab: the pane lists its hierarchy (`package_entry_hierarchy`) where a picture would be. */
export const hasHierarchy = (entry: Pick<PackEntry, "pathname">): boolean => extOf(entry) === "prefab";

/** A script, shader or text file: the pane shows its text (`package_entry_text`). */
export const readableText = (entry: Pick<PackEntry, "pathname">): boolean => TEXT_EXTENSIONS.includes(extOf(entry));

/** The pane lists what the entry says (its hierarchy or its text) in the stage's place. */
export const listed = (entry: Pick<PackEntry, "pathname">): boolean => hasHierarchy(entry) || readableText(entry);

/**
 * Each node's lead in a hierarchy drawn as text (the prototype's `pbLeads`): `├ ` or `└ ` before
 * a node below the root — `└ ` when no later sibling follows — after `│ ` (or two spaces) for each
 * ancestor below the root that has (or has not) a sibling still to come. `depths` in depth-first
 * order.
 */
export function treeLeads(depths: readonly number[]): string[] {
  const last = depths.map((d, i) => {
    for (let j = i + 1; j < depths.length; j++) {
      if (depths[j] < d) return true;
      if (depths[j] === d) return false;
    }
    return true;
  });
  const open: boolean[] = [];
  return depths.map((d, i) => {
    let lead = "";
    for (let k = 1; k < d; k++) lead += open[k] ? "│ " : "  ";
    if (d > 0) lead += last[i] ? "└ " : "├ ";
    open[d] = !last[i];
    return lead;
  });
}

/** One row of a hierarchy as the pane draws it: its lead, its name, what is on it. */
export interface TreeRow {
  lead: string;
  name: string;
  /** `  MeshFilter · MeshRenderer`, `  prefab` for a nested one, empty for an empty object. */
  parts: string;
}

/** What the pane lists for a prefab or a text file: a caption, the rows or the text, and what the cap left out. */
export interface Listing {
  head: string;
  rows: TreeRow[] | null;
  code: { gutter: string; text: string } | null;
  /** `+ N more objects — …` or `Truncated at 256 KiB — …`; null when everything is listed. */
  more: string | null;
}

/** `package_entry_hierarchy`'s answer as the pane lists it (UI-SPEC §4; contract state `unity+pack+prefab`). */
export function hierarchyListing(h: Pick<PackEntryHierarchy, "nodes" | "total">): Listing {
  const n = (v: number) => v.toLocaleString("en-US");
  const leads = treeLeads(h.nodes.map((node) => node.depth));
  const rows = h.nodes.map((node, i) => ({
    lead: leads[i],
    name: node.name || (node.instance ? "(nested prefab)" : "(unnamed)"),
    parts: node.instance
      ? "  prefab"
      : node.components.length
        ? `  ${[...node.components, ...(node.more_components ? [`+${node.more_components}`] : [])].join(" · ")}`
        : "",
  }));
  const left = h.total - h.nodes.length;
  return {
    head: `HIERARCHY · ${n(h.total)} ${h.total === 1 ? "OBJECT" : "OBJECTS"}`,
    rows,
    code: null,
    more: left > 0 ? `+ ${n(left)} more ${left === 1 ? "object" : "objects"} — the list stops at ${n(h.nodes.length)}` : null,
  };
}

/** `package_entry_text`'s answer as the pane lists it — read only, numbered (contract state `unity+pack+script`). */
export function textListing(t: Pick<PackEntryText, "language" | "text" | "lines" | "truncated">): Listing {
  const text = t.text.endsWith("\n") ? t.text.slice(0, -1) : t.text;
  return {
    head: `${t.language.toUpperCase()} · ${t.lines.toLocaleString("en-US")} ${t.lines === 1 ? "LINE" : "LINES"}`,
    rows: null,
    code: { gutter: Array.from({ length: t.lines }, (_, i) => i + 1).join("\n"), text },
    more: t.truncated ? "Truncated at 256 KiB — the rest is in the archive." : null,
  };
}

/** What the pane says while a listing is read, or why it could not be. */
export function listingWait(entry: Pick<PackEntry, "pathname">, error: string | null): string {
  if (error) return error;
  return hasHierarchy(entry) ? "Reading its hierarchy from the archive…" : "Reading its text from the archive…";
}

/** A picture entry's import colour space in the stat block's words ("sRGB", "linear"); null when not known. */
export const entryColorSpace = (entry: Pick<PackEntry, "color_space">): string | null => (entry.color_space ? colorSpaceLabel(entry.color_space) : null);

/** An answer read for one entry of the browser: whose it is, the answer once it came, or why it did not. */
export interface EntryRead<T> {
  guid: string;
  data: T | null;
  error: string | null;
}

/** What `package_entry_waveform` draws before extraction: a sound entry. */
export const audible = (entry: Pick<PackEntry, "media_type">): boolean => entry.media_type === "audio";

/**
 * PACK-DIRECTORY-NAV's third column (§6): a sound's length, `2:41`; a picture's size, `2048²` when
 * square, else `2048×1024` — as the entry's asset records them once appraised
 * (`PackEntry.duration_ms`, `width_px`, `height_px`). Empty where the engine does not know.
 */
export function entryThird(entry: Pick<PackEntry, "duration_ms" | "width_px" | "height_px">): string {
  const ms = entry.duration_ms;
  if (typeof ms === "number" && ms > 0) {
    // Whole seconds, as the design writes them; a sound shorter than one still lasts "0:01".
    const s = Math.max(1, Math.round(ms / 1000));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  }
  const w = entry.width_px;
  const h = entry.height_px;
  if (typeof w === "number" && typeof h === "number" && w > 0 && h > 0) return w === h ? `${w}²` : `${w}×${h}`;
  return "";
}

export interface EntryItem {
  entry: PackEntry;
  name: string;
  size: string;
  /** The third column: length or dimensions (`entryThird`). */
  third: string;
  kind: EntryKind | null;
}

export interface EntryGroup {
  /** The folder, `Assets/…`-relative (`(unnamed)` for entries the manifest did not name). */
  folder: string;
  items: EntryItem[];
}

/** An entry's file name and folder, from its pathname (its GUID when the manifest named none). */
export function entryPlace(entry: Pick<PackEntry, "guid" | "pathname">): { folder: string; name: string } {
  const path = entry.pathname ?? "";
  const cut = path.lastIndexOf("/");
  return { folder: !path ? "(unnamed)" : cut < 0 ? "Assets" : path.slice(0, cut), name: !path ? entry.guid : path.slice(cut + 1) };
}

/**
 * The pack browser's list (UI-SPEC §0.2): `package_entries`' rows under their folders, in the
 * engine's pathname order — a folder heading where the folder changes.
 */
export function entryGroups(entries: readonly PackEntry[]): EntryGroup[] {
  const groups: EntryGroup[] = [];
  for (const entry of entries) {
    const { folder, name } = entryPlace(entry);
    const size = entry.size_bytes == null ? "" : formatBytes(entry.size_bytes);
    const item = { entry, name, size, third: entryThird(entry), kind: entryKind(entry) };
    const last = groups.at(-1);
    if (last && last.folder === folder) last.items.push(item);
    else groups.push({ folder, items: [item] });
  }
  return groups;
}

/** The browser head's figures: `1240 assets · 412.0 MB · indexed in place`. */
export const headFigures = (pack: Pick<PackageRow, "count" | "bytes">): string => `${plural(pack.count, "asset")} · ${formatBytes(pack.bytes)} · indexed in place`;

/**
 * The browser's bar, in the capitals it is drawn in: how many entries the archive holds (once its
 * tree is read), and how many of those listed are in the workspace already — of the page when the
 * list is a folder's or one page of several, of the whole archive when it is all there.
 */
export function barLine(total: number | null, page: { listed: number; extracted: number; whole: boolean } | null): string {
  const n = (v: number) => v.toLocaleString("en-US");
  return [
    total === null ? null : `${n(total)} ${total === 1 ? "entry" : "entries"} in the archive`,
    !page || page.listed === 0 ? null : page.whole ? `${n(page.extracted)} surgically extracted` : `${n(page.extracted)} of the ${n(page.listed)} listed surgically extracted`,
  ]
    .filter(Boolean)
    .join(" · ")
    .toUpperCase();
}

/** A position or length in the browser's transport: whole seconds, `0:21` — the third column's form. */
export function entryClock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/**
 * The rail's folder the design contract measures beside the one shown (`pack.folder`): the leaf
 * folder holding the most entries that is not the one shown — in the prototype's sample, Models.
 */
export function measuredFolder(folders: readonly Pick<PackDirNode, "path" | "recursive" | "has_children">[], shown: string | null): string | null {
  let best: Pick<PackDirNode, "path" | "recursive"> | null = null;
  for (const f of folders) if (!f.has_children && f.path !== shown && (!best || f.recursive > best.recursive)) best = f;
  return best?.path ?? null;
}

/** How many entries a page of the browser asks for — the engine's own default (`package_entries`). */
export const ENTRY_PAGE = 500;

/** Where a page is in the folder's entries: "1–500 of 1,204"; "3 entries" when one page holds them all. */
export function pageLine(offset: number, shown: number, total: number): string {
  const n = (v: number) => v.toLocaleString("en-US");
  if (offset === 0 && shown >= total) return `${n(total)} ${total === 1 ? "entry" : "entries"}`;
  return shown === 0 ? `none of ${n(total)}` : `${n(offset + 1)}–${n(offset + shown)} of ${n(total)}`;
}

/** The step back from `offset`: a page earlier, never before the first. */
export const previousOffset = (offset: number, page = ENTRY_PAGE): number => Math.max(0, offset - page);

/** Libraries that are an Asset Store cache — the ones this screen reports the health of. */
export const cacheSources = (sources: readonly SourceRow[]): SourceRow[] => sources.filter((s) => s.kind !== "folder");

/** A source's state in words, with when it was last seen where it is not available. */
export function stateLine(source: Pick<SourceRow, "state" | "last_seen_at">, now = Date.now() / 1000): string {
  if (source.state === "available") return "available";
  if (source.state === "paused") return "watching paused";
  if (!source.last_seen_at) return "unavailable — never seen";
  const days = Math.floor((now - source.last_seen_at) / 86400);
  return `unavailable — last seen ${days <= 0 ? "today" : plural(days, "day") + " ago"}`;
}

export interface FoundRow {
  found: DiscoveredPackage;
  line: string;
  /** Ticked when the dialog opens: everything not already in the catalog. */
  ticked: boolean;
  warning: string | null;
}

/** What a discovery found, as the dialog lists it: a pack already in the catalog is left unticked. */
export function foundRows(found: readonly DiscoveredPackage[]): FoundRow[] {
  return found.map((p) => ({
    found: p,
    line: [p.publisher || null, p.version ? `v${p.version}` : null, plural(p.assets, "asset"), formatBytes(p.size_bytes)].filter(Boolean).join(" · "),
    ticked: !p.duplicate_of,
    warning: p.duplicate_of ? `Already in the library as "${p.duplicate_of}"` : null,
  }));
}

/**
 * ⇢ Add to project's count (the prototype's "Adds this file plus its **N dependencies** …"), off
 * `package_entry_dependencies`: `count` is the bold part, `notes` what the walk could not promise —
 * fewer than it may need where it stopped at its bounds (`complete: false`), and the references
 * that leave the pack, which are not brought (`outside`).
 */
export function dependencyCount(deps: Pick<PackEntryDependencies, "entries" | "outside" | "complete">): { count: string; none: boolean; notes: string[] } {
  const n = deps.entries.length;
  const count = `${deps.complete ? "" : "at least "}${n.toLocaleString("en-US")} ${n === 1 ? "dependency" : "dependencies"}`;
  const notes = [
    deps.complete ? null : "The app stopped reading the archive's references at its bounds — there may be more than it found.",
    deps.outside > 0
      ? `${plural(deps.outside, "reference")} ${deps.outside === 1 ? "points" : "point"} outside this pack (a shader, a script, another pack's asset) — not brought.`
      : null,
  ].filter((x): x is string => x !== null);
  return { count, none: n === 0 && deps.complete, notes };
}

/** A path's last part — how a toast names an entry it lists. */
const baseName = (path: string): string => path.slice(path.lastIndexOf("/") + 1) || path;

/**
 * What a finished ⇢ Add to project did, as its toast says it (`EntriesImported`): what the import
 * took, what the project already had, what was extracted on the way, and — apart, as a warning —
 * the entries the import cannot carry (a prefab, a script: named), the references that left the
 * pack, and a walk that stopped at its bounds.
 */
export function addedLine(name: string, project: string, r: EntriesImported): { line: string; tone: "success" | "warning" | "muted" } {
  const n = (v: number) => v.toLocaleString("en-US");
  const head = r.queued > 0 ? `Added ${name} to ${project}: ${plural(r.queued, "asset")} importing` : `Nothing new for ${project} from ${name}`;
  const done = [r.already_imported ? `${n(r.already_imported)} already there` : null, r.extracted ? `${n(r.extracted)} extracted from the archive` : null].filter(Boolean);
  const shown = r.not_importable.slice(0, 3).map(baseName);
  const more = r.not_importable.length - shown.length;
  const skipped = [
    r.not_importable.length ? `not importable: ${shown.join(", ")}${more > 0 ? ` and ${n(more)} more` : ""}` : null,
    r.outside ? `${plural(r.outside, "reference")} outside the pack not brought` : null,
    r.complete ? null : "its references were read only up to the app's bounds",
  ].filter(Boolean);
  const line = [head, ...done].join(" · ") + (skipped.length ? ` — ${skipped.join(" · ")}` : "");
  return { line, tone: skipped.length ? "warning" : r.queued > 0 ? "success" : "muted" };
}
