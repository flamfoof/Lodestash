// Asset actions — the one place an asset intent is defined (spec §9.2 rule 6).
//
// The card, the list row, the context menu, the inspector and the keymap all ask this module what
// an action is called, whether it can run, and what intent it produces; none of them builds an
// intent itself. `AssetIntent` is branded with a symbol this module does not export, so no other
// module can construct one — a second definition of "stage" is a type error, not a review comment.
//
// An intent says what the person asked for. Whoever owns the data (`app/LibraryApp.svelte` in the
// app, the specimen in the gallery) carries it out; nothing here touches the catalog.

import { isControl, type Keymap } from "../../app/keymap.svelte";
import type { IconName, MenuEntry } from "../../ui";
import type { AssetSummary, ProjectRef } from "./model";
import { userStatus } from "./present";

export type AssetActionId =
  | "open"
  | "quick-look"
  | "play"
  | "reveal"
  | "open-default"
  | "copy-name"
  | "copy-path"
  | "favorite"
  | "stage"
  | "import"
  | "export"
  | "collect"
  | "edit-tags"
  | "tag-add"
  | "tag-remove"
  | "identify"
  | "confirm"
  | "find-similar"
  | "trash"
  | "delete"
  | "restore";

declare const brand: unique symbol;

export interface AssetIntent {
  readonly action: AssetActionId;
  /** The assets it acts on, in the order they were given. Never empty. */
  readonly ids: readonly number[];
  /** `favorite`, `stage` and `confirm`: the state to set (a toggle resolved against the targets). */
  readonly on?: boolean;
  /** `tag-add` and `tag-remove`: the tag's name, trimmed. Its normal form is the engine's to decide. */
  readonly tag?: string;
  readonly [brand]: true;
}

export interface ActionContext {
  /** What the action acts on: one asset, or the pick set. */
  targets: readonly AssetSummary[];
  /** The active import target; null when no project is connected. */
  project: ProjectRef | null;
}

/** What an action needs beyond its targets. */
export interface ActionArgs {
  /** `tag-add` and `tag-remove`: the tag's name as typed. */
  tag?: string;
}

export interface ActionDef {
  label(ctx: ActionContext): string;
  icon?: IconName;
  /** As shown in a menu ("Space", "Del"). */
  shortcut?: string;
  danger?: boolean;
  /** Why it cannot run now — a disabled menu item's tooltip. Undefined when it can. */
  unavailable?(ctx: ActionContext, args: ActionArgs): string | undefined;
  /** The state a toggle sets. */
  on?(ctx: ActionContext): boolean;
  /** The targets it leaves out: an intent carries only the assets this is true for. */
  applies?(asset: AssetSummary): boolean;
}

const isMac = () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
const one = (ctx: ActionContext) => (ctx.targets.length === 1 ? undefined : "Select a single asset");
const every = (ctx: ActionContext, flag: "favorite" | "staged") => ctx.targets.length > 0 && ctx.targets.every((a) => a[flag]);
/** Every target is Confirmed already: the toggle reads, and does, Unconfirm. */
export const allConfirmed = (targets: readonly AssetSummary[]) => targets.length > 0 && targets.every((a) => a.status === "confirmed");
const unidentified = (a: AssetSummary) => userStatus(a.status) === "unidentified";
const identified = (a: AssetSummary) => !unidentified(a);
const plural = (ctx: ActionContext, singular: string) => (ctx.targets.length > 1 ? `${singular}s` : singular);
// A bulk tag edit skips Unidentified assets (UI-SPEC §2 item 4): what they are is not known yet,
// and a tag written now would be overwritten by the identification that is still to come.
/**
 * Why an asset's file cannot be reached (UI-SPEC §11.1), in the words an inert control says —
 * undefined when it can. The catalog stays browsable; only what needs the bytes stops.
 */
export function unreachableLine(a: AssetSummary): string | undefined {
  const u = a.unreachable;
  if (!u) return undefined;
  if (u.why === "missing") return "File unavailable — a scan could not find it; Quick Look can locate it";
  // Still inside its pack, and the pack's .unitypackage is gone (UI-SPEC §14): Quick Look offers Retarget….
  if (u.why === "archive_missing") return `File unavailable — ${a.package?.name ?? "its pack"}'s archive is not where it was; Quick Look can retarget it`;
  return `File unavailable — ${u.library}'s folder cannot be reached`;
}
// The file is needed: one target's reason, or — over several — only when none of them can be reached.
const reachable = (ctx: ActionContext, what: string) =>
  ctx.targets.length > 0 && ctx.targets.every((a) => a.unreachable) ? `${unreachableLine(ctx.targets[0])} — ${what}` : undefined;
const taggable = (ctx: ActionContext, args: ActionArgs) =>
  !args.tag?.trim() ? "Type a tag name first" : ctx.targets.some(identified) ? undefined : "Unidentified assets are skipped — identify them first";

export const ACTIONS: Record<AssetActionId, ActionDef> = {
  open: { label: () => "Open", shortcut: "Enter", unavailable: one },
  "quick-look": { label: () => "Quick Look", icon: "action-fullsize", shortcut: "Space" },
  play: {
    label: () => "Play",
    icon: "play",
    unavailable: (ctx) => one(ctx) ?? (ctx.targets[0].media_type === "audio" ? reachable(ctx, "it cannot be played") : "Only sounds play"),
  },
  reveal: { label: () => (isMac() ? "Reveal in Finder" : "Reveal in Explorer"), icon: "folder-open", unavailable: (ctx) => one(ctx) ?? reachable(ctx, "there is nothing to show") },
  "open-default": { label: () => "Open with default app", unavailable: (ctx) => one(ctx) ?? reachable(ctx, "there is nothing to open") },
  "copy-name": { label: (ctx) => plural(ctx, "Copy name"), icon: "action-copy" },
  "copy-path": { label: (ctx) => plural(ctx, "Copy path") },
  // A toggle over several assets turns them all on unless every one already is (UI-SPEC §0.3).
  favorite: {
    label: (ctx) => (every(ctx, "favorite") ? "Remove from Favorites" : "Add to Favorites"),
    icon: "nav-favorites",
    shortcut: "F",
    // On and off differ by shape as well as colour (the filled star): colour alone says nothing
    // to someone who cannot tell gold from slate. The card and the row draw `favorite-on`.
    on: (ctx) => !every(ctx, "favorite"),
  },
  stage: {
    label: (ctx) => (every(ctx, "staged") ? "Unstage" : "Stage"),
    icon: "action-stage",
    on: (ctx) => !every(ctx, "staged"),
    // UI-SPEC §11.1: staging a file the import would skip is a promise the tray cannot keep —
    // unstaging one is still allowed.
    unavailable: (ctx) => (every(ctx, "staged") ? undefined : reachable(ctx, "the import would skip it")),
  },
  import: {
    label: (ctx) => (ctx.project ? `Import into ${ctx.project.name}…` : "Import…"),
    icon: "import",
    // DESIGN-GUIDELINES §7: engine actions gray out, with the reason, when no project is active.
    unavailable: (ctx) => reachable(ctx, "the import would skip it") ?? (ctx.project ? undefined : "No project is connected — Export to folder works without one"),
  },
  export: { label: () => "Export to folder…", icon: "download", unavailable: (ctx) => reachable(ctx, "there is nothing to copy") },
  collect: { label: () => "Add to collection…", icon: "nav-collections" },
  // Opens the tag editor on the identified targets (UI-SPEC §2.4a); Unidentified ones are left out,
  // as the bulk bar leaves them out.
  "edit-tags": {
    label: () => "Edit tags…",
    icon: "tag-add",
    unavailable: (ctx) => (ctx.targets.some(identified) ? undefined : "Unidentified assets are skipped — identify them first"),
    applies: identified,
  },
  // The bulk bar's two: a named tag onto, or off, every identified asset in the set.
  "tag-add": { label: () => "Add tag", icon: "tag-add", unavailable: taggable, applies: identified },
  "tag-remove": { label: () => "Remove tag", unavailable: taggable, applies: identified },
  identify: {
    label: (ctx) => (ctx.targets.every(unidentified) ? "Identify" : "Re-identify"),
    icon: "action-ai-sieve",
  },
  // The person's Confirm (DATA-MODEL §8; KANBAN R8): "I checked these tags". A toggle over the
  // targets as ★ is; any status may be confirmed (Identify mode confirms what was hand-tagged), and
  // Unconfirm returns each to what its appraisal earned. Never an agent's: no MCP tool sets it.
  confirm: {
    label: (ctx) => (allConfirmed(ctx.targets) ? "Unconfirm" : "Confirm"),
    on: (ctx) => !allConfirmed(ctx.targets),
  },
  "find-similar": {
    label: () => "Find similar",
    icon: "similar",
    unavailable: (ctx) => one(ctx) ?? (unidentified(ctx.targets[0]) ? "Unidentified assets cannot be compared yet" : undefined),
  },
  // ADR-0027: the verb the person sees is Remove (on the wire, `trash_assets`).
  trash: { label: () => "Remove", icon: "nav-trash", shortcut: "Del", danger: true },
  // ADR-0027's other verb: the file goes to the Recycle Bin, always through the danger modal —
  // which is also where an asset with no file of its own is told so. Not in the context menu
  // (DESIGN-GUIDELINES §7 lists Remove there); it is `Shift+Delete` and the Trash's row button.
  delete: { label: () => "Delete file…", shortcut: "Shift+Del", danger: true, unavailable: (ctx) => reachable(ctx, "there is nothing to send to the Recycle Bin") },
  restore: { label: () => "Restore", icon: "action-regenerate" },
};

/** Why this build cannot carry an action out at all, for `ctx` — or undefined when it can. */
export type Blocker = (ctx: ActionContext) => string | undefined;

let blockers: Partial<Record<AssetActionId, Blocker>> = {};

/**
 * Declare the actions the app cannot carry out yet, each with its reason. Set once, by the app's
 * entry (`app/gaps.ts` is the list); the specimens, which stand in for every action, set none.
 * A blocked action is unavailable everywhere this module is asked — the card, the row, the menu,
 * the inspector, the bulk bar, the tray and the keys — with the reason as its tooltip, so nothing
 * offers what would not happen.
 */
export function blockActions(next: Partial<Record<AssetActionId, Blocker>>): void {
  blockers = next;
}

/** Why `id` cannot run for `ctx`, or undefined when it can. */
export function whyNot(id: AssetActionId, ctx: ActionContext, args: ActionArgs = {}): string | undefined {
  if (ctx.targets.length === 0) return "Nothing is selected";
  return blockers[id]?.(ctx) ?? ACTIONS[id].unavailable?.(ctx, args);
}

/**
 * The intent `id` produces for `ctx` — null when the action cannot run. An action that does not
 * apply to every target (`applies`) carries the ids of those it does.
 */
export function intentFor(id: AssetActionId, ctx: ActionContext, args: ActionArgs = {}): AssetIntent | null {
  if (whyNot(id, ctx, args) !== undefined) return null;
  const def = ACTIONS[id];
  const targets = def.applies ? ctx.targets.filter(def.applies) : ctx.targets;
  const on = def.on?.(ctx);
  const tag = args.tag?.trim();
  const intent = {
    action: id,
    ids: Object.freeze(targets.map((a) => a.id)),
    ...(on === undefined ? {} : { on }),
    ...(tag ? { tag } : {}),
  };
  return Object.freeze(intent) as AssetIntent;
}

/** The context menu, in DESIGN-GUIDELINES §7's order. `null` is a separator. */
export const MENU: readonly (AssetActionId | null)[] = [
  "open",
  "quick-look",
  null,
  "reveal",
  "open-default",
  "copy-name",
  "copy-path",
  null,
  "favorite",
  "stage",
  "import",
  "export",
  "collect",
  "edit-tags",
  null,
  "identify",
  "find-similar",
  null,
  "trash",
];

/**
 * The menu's entries for `ctx`: the same menu for one asset and for many. `without` leaves
 * actions out for a screen that does not offer them at all (Identify has no Stage: identification
 * first) — left out, not disabled, because there is no reason to give that the person can act on.
 */
export function menuFor(ctx: ActionContext, without: readonly AssetActionId[] = []): MenuEntry[] {
  return MENU.filter((id) => id === null || !without.includes(id)).map((id) => {
    if (id === null) return { separator: true };
    const def = ACTIONS[id];
    const hint = whyNot(id, ctx);
    return { id, label: def.label(ctx), icon: def.icon, shortcut: def.shortcut, danger: def.danger, disabled: hint !== undefined, hint };
  });
}

/** Is `id` an action id? A menu hands back the id it was given as a plain string. */
export function isActionId(id: string): id is AssetActionId {
  return Object.hasOwn(ACTIONS, id);
}

/** What the keys act on, read at the moment a key is pressed. */
export interface KeySource {
  /** The asset the inspector describes. */
  lead(): AssetSummary | null;
  /** The pick set, or with none, the lead. */
  selection(): readonly AssetSummary[];
  project(): ProjectRef | null;
}

/**
 * Bind the asset keys of UI-SPEC §0.4 in the keymap's global scope, so an open overlay's blocking
 * scope stops them: Space → Quick Look (the lead), F → favourite (the pick set, else the lead),
 * Delete → Remove (the lead only — a key must not remove a pick set no bar announces),
 * Shift+Delete → Delete file… (the pick set, else the lead — ADR-0027 "on a selection"; nothing
 * happens before the danger modal is answered). Returns the unbind function.
 */
export function bindAssetKeys(keymap: Keymap, source: KeySource, emit: (intent: AssetIntent) => void): () => void {
  const run = (id: AssetActionId, targets: readonly AssetSummary[]) => {
    const intent = intentFor(id, { targets, project: source.project() });
    if (!intent) return false;
    emit(intent);
    return true;
  };
  const lead = () => {
    const asset = source.lead();
    return asset ? [asset] : [];
  };
  const unbind = [
    // A focused button or link takes Space itself.
    keymap.bind("Space", (event) => !isControl(event.target) && run("quick-look", lead())),
    keymap.bind("f", () => run("favorite", source.selection())),
    keymap.bind("Delete", () => run("trash", lead())),
    keymap.bind("Shift+Delete", () => run("delete", source.selection())),
  ];
  return () => unbind.forEach((off) => off());
}
