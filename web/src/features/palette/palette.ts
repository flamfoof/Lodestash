// The command palette's model (UI-SPEC §0.6): what it offers and how a typed query finds it. Pure
// — no network, no DOM. The palette (`CommandPalette.svelte`) draws what this answers; the app
// (`app/LibraryApp.svelte`) owns what a command does, through the host it hands in.
//
// One box over both planes, as v1's was: assets (the engine's own name search) and tags first,
// because "find the one asset I need" is what the product is for; then what can be done to the
// selection — every one an intent from `actions.ts`, so the palette is one more caller of the
// asset actions and never a second definition of them; then the screens, the Library's view and
// Settings' sections.

import type { IconName } from "../../ui";
import { ACTIONS, intentFor, whyNot, type AssetActionId, type AssetIntent } from "../asset/actions";
import type { AssetSummary, ProjectRef } from "../asset/model";
import { CATEGORIES, NAV, type Category, type NavId, type SearchMode } from "../../app/shell";
import type { Layout } from "../library/view";

export type PaletteGroup = "assets" | "tags" | "selection" | "go" | "library" | "settings" | "app";

/** The groups in the order they are listed. */
export const GROUPS: readonly { id: PaletteGroup; label: string }[] = [
  { id: "assets", label: "Assets" },
  { id: "tags", label: "Tags" },
  { id: "selection", label: "Selection" },
  { id: "go", label: "Go to" },
  { id: "library", label: "Library" },
  { id: "settings", label: "Settings" },
  { id: "app", label: "App" },
];

export interface PaletteCommand {
  /** Unique in one listing. */
  id: string;
  group: PaletteGroup;
  label: string;
  /** Said dim after the label: an asset's type, what an action acts on. */
  hint?: string;
  /** A key that does the same outside the palette ("Space", "Ctrl+Z"). */
  shortcut?: string;
  icon?: IconName;
  /** More words it is found by. */
  keywords?: string;
  /** Why it cannot run now. A disabled command is listed only when typed for, with its reason. */
  disabled?: string;
  /** Listed only when the query asks for it (tags: there can be hundreds). */
  onlyWhenTyped?: boolean;
  run(): void;
}

/** Settings' cards a command jumps to, by the card's `data-settings`. */
export const SETTINGS_SECTIONS: readonly { id: string; label: string; keywords?: string }[] = [
  { id: "sources", label: "Watched sources", keywords: "libraries folders add source exclude rescan relink" },
  { id: "identify", label: "Identify profile", keywords: "models download siglip clap device gpu" },
  { id: "sizes", label: "File-size labels", keywords: "thresholds tiers" },
  { id: "mcp", label: "Model Context Protocol", keywords: "mcp agents token server http" },
  { id: "cloud", label: "Cloud tagging", keywords: "endpoint api key consent" },
  { id: "storage", label: "Storage", keywords: "preview cache previews cap purge clear" },
  // EXTRACTED PACKS — WORKSPACE (UI-SPEC §11.6), the second storage card: a jump of its own.
  { id: "workspace", label: "Extracted packs", keywords: "workspace reclaim storage extracted archive missing retarget keep cached" },
  { id: "bridge", label: "Engine bridge", keywords: "agents confirm before remove" },
  { id: "requests", label: "Agent requests", keywords: "approve deny jobs" },
  { id: "history", label: "Recent imports and exports", keywords: "undo history" },
];

/** A tag as the palette lists it: stored in `namespace`, carried by `count` live assets. */
export interface PaletteTag {
  namespace: string;
  value: string;
  count: number;
}

/**
 * The palette's tags from the vocabulary (`list_traits`: its traits and its other tags, each with
 * its namespace and how many live assets carry it): those in use, most used first, then by
 * `namespace:value` (UI-SPEC §0.6 — a tag is shown and matched as stored, so `color:` lists that
 * namespace's values).
 */
export function paletteTags(vocabulary: { traits: readonly { namespace: string; name: string; count: number }[]; tags?: readonly { namespace: string; name: string; count: number }[] } | null | undefined): PaletteTag[] {
  if (!vocabulary) return [];
  return [...vocabulary.traits, ...(vocabulary.tags ?? [])]
    .filter((t) => t.count > 0)
    .map((t) => ({ namespace: t.namespace, value: t.name, count: t.count }))
    .sort((a, b) => b.count - a.count || tagLabel(a).localeCompare(tagLabel(b)));
}

/** How a tag reads in the palette, and what it is matched by: `namespace:value`. */
export const tagLabel = (tag: Pick<PaletteTag, "namespace" | "value">): string => `${tag.namespace}:${tag.value}`;

/** What the app hands the palette: the state it reads and the things it can be asked to do. */
export interface PaletteHost {
  route: NavId;
  /** What an action acts on: the pick set, or with none, the lead. Empty: nothing selected. */
  targets: readonly AssetSummary[];
  project: ProjectRef | null;
  /** Every tag in use as it is stored — `namespace:value` — most used first (`paletteTags`). */
  tags: readonly PaletteTag[];
  layout: Layout;
  favoritesOnly: boolean;
  mode: SearchMode;
  /** Actions the screen does not offer at all (Identify has no Stage). */
  without?: readonly AssetActionId[];
  navigate(id: NavId): void;
  category(c: Category): void;
  view(patch: { layout?: Layout; favoritesOnly?: boolean }): void;
  searchMode(mode: SearchMode): void;
  clearFilters(): void;
  /** The Library on a tag value (the tag facet filters by value, in any namespace). */
  filterTag(value: string): void;
  intent(intent: AssetIntent): void;
  settings(section: string): void;
  addSource(): void;
  focusSearch(): void;
  undo(): void;
  redo(): void;
}

/** The asset actions the palette offers on a selection, in the context menu's order. */
export const SELECTION_ACTIONS: readonly AssetActionId[] = [
  "quick-look",
  "play",
  "reveal",
  "open-default",
  "copy-name",
  "copy-path",
  "favorite",
  "stage",
  "import",
  "export",
  "collect",
  "edit-tags",
  "identify",
  "find-similar",
  "trash",
  "delete",
];

/** Why a selection's action cannot run with nothing selected. */
export const NOTHING_SELECTED = "Nothing is selected — select a card, or pick several (their box, or Shift-click)";

const isMac = () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
const mod = (key: string) => `${isMac() ? "⌘" : "Ctrl+"}${key}`;

/** Every command for this moment, assets and typed-only tags aside. */
export function buildCommands(host: PaletteHost): PaletteCommand[] {
  const out: PaletteCommand[] = [];
  const ctx = { targets: host.targets, project: host.project };
  // With nothing selected the actions are still found when typed for — struck through, saying why.
  const on = host.targets.length === 0 ? undefined : host.targets.length === 1 ? host.targets[0].name : `${host.targets.length} selected`;
  for (const id of SELECTION_ACTIONS) {
    if (host.without?.includes(id)) continue;
    const def = ACTIONS[id];
    out.push({
      id: `action:${id}`,
      group: "selection",
      label: def.label(ctx),
      hint: on,
      shortcut: def.shortcut,
      icon: def.icon,
      disabled: host.targets.length === 0 ? NOTHING_SELECTED : whyNot(id, ctx),
      run: () => {
        const intent = intentFor(id, ctx);
        if (intent) host.intent(intent);
      },
    });
  }
  for (const n of NAV)
    out.push({
      id: `go:${n.id}`,
      group: "go",
      label: n.label,
      hint: n.id === host.route ? "this screen" : undefined,
      icon: n.icon,
      keywords: "go to open screen",
      run: () => host.navigate(n.id),
    });
  for (const c of CATEGORIES)
    out.push({ id: `type:${c.value}`, group: "library", label: c.value === "all" ? "Show all types" : `Show ${c.label}`, icon: c.icon, keywords: "type tab category filter", run: () => host.category(c.value) });
  out.push(
    { id: "view:grid", group: "library", label: "Grid view", hint: host.layout === "grid" ? "on" : undefined, keywords: "layout cards", run: () => host.view({ layout: "grid" }) },
    { id: "view:list", group: "library", label: "List view", hint: host.layout === "list" ? "on" : undefined, keywords: "layout rows table", run: () => host.view({ layout: "list" }) },
    { id: "view:favorites", group: "library", label: host.favoritesOnly ? "Show every asset, not only Favorites" : "Show only Favorites", icon: "nav-favorites", keywords: "favorites starred filter", run: () => host.view({ favoritesOnly: !host.favoritesOnly }) },
    { id: "filters:clear", group: "library", label: "Clear all filters", icon: "action-clear", keywords: "reset filters search", run: () => host.clearFilters() },
    { id: "search:focus", group: "library", label: "Search the library", shortcut: "/", keywords: "find box", run: () => host.focusSearch() },
    host.mode === "ai"
      ? { id: "search:tags", group: "library", label: "Search by name and tags", keywords: "mode tags substring", run: () => host.searchMode("tags") }
      : { id: "search:ai", group: "library", label: "Search by meaning (AI)", keywords: "mode ai semantic", run: () => host.searchMode("ai") },
  );
  for (const s of SETTINGS_SECTIONS) out.push({ id: `settings:${s.id}`, group: "settings", label: `Settings › ${s.label}`, icon: "nav-settings", keywords: s.keywords, run: () => host.settings(s.id) });
  out.push(
    { id: "app:add-source", group: "app", label: "Add a folder to the library…", icon: "folder-open", keywords: "add source library import folder", run: () => host.addSource() },
    { id: "app:undo", group: "app", label: "Undo", shortcut: mod("Z"), run: () => host.undo() },
    { id: "app:redo", group: "app", label: "Redo", shortcut: mod("Shift+Z"), run: () => host.redo() },
  );
  for (const t of host.tags)
    out.push({ id: `tag:${tagLabel(t)}`, group: "tags", label: tagLabel(t), hint: `${t.count} ${t.count === 1 ? "asset" : "assets"}`, icon: "tag-add", onlyWhenTyped: true, run: () => host.filterTag(t.value) });
  return out;
}

/** An asset found by name: chosen, the Library shows it selected. Its hint: what it is, and its pack. */
export function assetCommand(asset: Pick<AssetSummary, "id" | "name" | "media_type" | "package">, reveal: (asset: Pick<AssetSummary, "id" | "name">) => void): PaletteCommand {
  const kind = asset.media_type.replace("_", " ");
  return { id: `asset:${asset.id}`, group: "assets", label: asset.name, hint: asset.package?.name ? `${kind} · ${asset.package.name}` : kind, run: () => reveal(asset) };
}

/**
 * How well `command` answers `query`: lower is better, null is no match. Every word of the query
 * must be in the label or the keywords; a label that starts with the query beats a word of it that
 * does, which beats the query anywhere, which beats a match on keywords alone.
 */
export function score(command: Pick<PaletteCommand, "label" | "keywords">, query: string): number | null {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  const label = command.label.toLowerCase();
  const all = `${label} ${(command.keywords ?? "").toLowerCase()}`;
  if (!q.split(/\s+/).every((w) => all.includes(w))) return null;
  if (label.startsWith(q)) return 0;
  if (label.split(/[^a-z0-9]+/).some((w) => w.startsWith(q))) return 1;
  if (label.includes(q)) return 2;
  return 3;
}

/** Per group, the most a listing shows. */
const LIMIT: Partial<Record<PaletteGroup, number>> = { tags: 6, settings: 9 };
const DEFAULT_LIMIT = 8;
/** Tags listed when the query names a namespace (`color:`, `color:re`): its values, in a scroll. */
const NAMESPACE_LIMIT = 24;
/** The query names a namespace: a word before a colon, nothing but the value after it. */
const namesNamespace = (query: string): boolean => /^[a-z0-9_-]+:S*$/i.test(query.trim());

/**
 * What the palette lists for `query`: grouped in `GROUPS` order, best match first within a group,
 * at most a group's limit each. With no query nothing disabled or typed-only is listed — the
 * palette opens on what can be done now; typed for, a disabled command is listed with its reason.
 */
export function listFor(commands: readonly PaletteCommand[], query: string): PaletteCommand[] {
  const typed = query.trim() !== "";
  const scored = commands
    .filter((c) => typed || (!c.disabled && !c.onlyWhenTyped))
    .map((c, i) => ({ c, i, s: c.group === "assets" ? 0 : score(c, query) }))
    .filter((x): x is { c: PaletteCommand; i: number; s: number } => x.s !== null);
  const out: PaletteCommand[] = [];
  for (const g of GROUPS) {
    const rows = scored.filter((x) => x.c.group === g.id).sort((a, b) => a.s - b.s || a.i - b.i);
    const limit = typed ? (g.id === "tags" && namesNamespace(query) ? NAMESPACE_LIMIT : (LIMIT[g.id] ?? DEFAULT_LIMIT)) : g.id === "go" || g.id === "selection" ? Infinity : (LIMIT[g.id] ?? DEFAULT_LIMIT);
    out.push(...rows.slice(0, limit).map((x) => x.c));
  }
  return out;
}

/**
 * Where the cursor starts in `rows` for `query`: the best match, whatever its group — a found asset
 * first, then the first command whose label starts with the query, and so on — so Enter after
 * "tra" goes to Trash, not to a tag listed above it whose name merely holds the letters.
 */
export function bestIndex(rows: readonly PaletteCommand[], query: string): number {
  let best = 0;
  let bestScore = Infinity;
  rows.forEach((c, i) => {
    const s = c.group === "assets" ? -1 : (score(c, query) ?? Infinity);
    if (s < bestScore) {
      best = i;
      bestScore = s;
    }
  });
  return best;
}

/** The label of `group`. */
export const groupLabel = (group: PaletteGroup): string => GROUPS.find((g) => g.id === group)?.label ?? group;
