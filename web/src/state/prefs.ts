// The pure parts of the view preferences (spec §9.1 `state/prefs`): how many assets a page holds,
// and the translation between the view's fields and the engine's `UiPrefs`. The store that keeps
// them current is `prefs.svelte.ts`.
//
// **Assets-per-page is not in `UiPrefs`** (an API gap: the engine keeps the inspector's width, the
// layout, the card size and the sort). Until it is, the page size is kept in browser storage —
// which in the app lasts one launch, because the window's origin has a new port every time. It is
// a convenience: where storage is missing, blocked or holds something else, the default applies
// and nothing fails.

import type { UiPrefs, UiPrefsPatch } from "../api/generated";
import { DEFAULT_VIEW, SORT_OPTIONS, type LibraryView } from "../features/library/view";

const PER_PAGE_KEY = "lodestash.library.perPage";

/** UI-SPEC §2: "50 default / 75 / 100 / Custom…". */
export const PER_PAGE_CHOICES = [50, 75, 100] as const;
export const PER_PAGE = { default: 50, min: 1, max: 500 } as const;

/** A page size the engine accepts (`query_assets`: 1–500); anything else is the default. */
export function clampPerPage(n: unknown): number {
  const value = typeof n === "number" ? n : Number(n);
  if (!Number.isFinite(value)) return PER_PAGE.default;
  return Math.min(PER_PAGE.max, Math.max(PER_PAGE.min, Math.round(value)));
}

export function loadPerPage(storage: Pick<Storage, "getItem"> | undefined = safeStorage()): number {
  try {
    const raw = storage?.getItem(PER_PAGE_KEY);
    return raw === null || raw === undefined || raw.trim() === "" ? PER_PAGE.default : clampPerPage(raw);
  } catch {
    return PER_PAGE.default; // a store that throws on read: as if it held nothing
  }
}

/** Remember it. Never throws. */
export function savePerPage(perPage: number, storage: Pick<Storage, "setItem"> | undefined = safeStorage()): void {
  try {
    storage?.setItem(PER_PAGE_KEY, String(clampPerPage(perPage)));
  } catch {
    /* private mode, a full quota, a blocked store: the page size simply lasts for this visit */
  }
}

const oneOf = <T extends string>(value: unknown, all: readonly T[], fallback: T): T => (all.includes(value as T) ? (value as T) : fallback);

/** The view's three kept fields as the engine stores them; ★ is a view switch, never a preference. */
export type KeptView = Pick<LibraryView, "sort" | "size" | "layout">;

/** The engine's stored preferences as the view reads them — a value this build does not know is the default. */
export function viewOf(stored: UiPrefs): KeptView {
  return {
    sort: oneOf(
      stored.sort,
      SORT_OPTIONS.map((o) => o.value),
      DEFAULT_VIEW.sort,
    ),
    size: oneOf(stored.grid_size, ["compact", "cozy", "large"] as const, DEFAULT_VIEW.size),
    layout: oneOf(stored.layout, ["grid", "list"] as const, DEFAULT_VIEW.layout),
  };
}

/** A change to the view as `update_ui_prefs` takes it: only the fields named. */
export function patchOf(change: Partial<KeptView>): UiPrefsPatch {
  const patch: UiPrefsPatch = {};
  if (change.sort !== undefined) patch.sort = change.sort;
  if (change.size !== undefined) patch.grid_size = change.size;
  if (change.layout !== undefined) patch.layout = change.layout;
  return patch;
}

/** `localStorage`, where reading the property itself does not throw. */
function safeStorage(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}
