// The Library's view preferences (spec §9.1 `state/prefs`; DESIGN-GUIDELINES §7 "View / sort
// toolbar", UI-SPEC §2 pagination): how the result is ordered and drawn, and how many assets a
// page holds. The view's, not the catalog's — kept per viewer in `localStorage`, read once when
// the Library mounts. ★ Favorites is a view switch for now, not a preference: it is not kept.
//
// Storage is a convenience: where it is missing, blocked or holds something else, the defaults
// apply and nothing fails.
//
// SEAM — where they are kept. `localStorage` belongs to an origin, and the app's window is served
// from an ephemeral port, so in the app these preferences last one launch: the next launch is a
// new origin with an empty store. The engine is to keep them (`get_ui_prefs` / `update_ui_prefs`,
// being added on the Rust side); when those operations exist, `loadPrefs` / `savePrefs` become a
// config resource and a mutation, and this storage goes. Nothing else changes: the callers hand
// and take a `LibraryPrefs`. (`app/inspectorWidth.ts` keeps its width the same way.)

import { DEFAULT_VIEW, SORT_OPTIONS, type LibraryView } from "../features/library/view";

const KEY = "lodestash.library.view";

/** UI-SPEC §2: "50 default / 75 / 100 / Custom…". */
export const PER_PAGE_CHOICES = [50, 75, 100] as const;
export const PER_PAGE = { default: 50, min: 1, max: 500 } as const;

export interface LibraryPrefs {
  view: LibraryView;
  perPage: number;
}

export const DEFAULT_PREFS: LibraryPrefs = { view: DEFAULT_VIEW, perPage: PER_PAGE.default };

/** A page size the engine accepts (`query_assets`: 1–500); anything else is the default. */
export function clampPerPage(n: unknown): number {
  const value = typeof n === "number" ? n : Number(n);
  if (!Number.isFinite(value)) return PER_PAGE.default;
  return Math.min(PER_PAGE.max, Math.max(PER_PAGE.min, Math.round(value)));
}

const oneOf = <T extends string>(value: unknown, all: readonly T[], fallback: T): T => (all.includes(value as T) ? (value as T) : fallback);

/** `raw` as preferences: every field checked, an unknown one replaced by its default. */
export function parsePrefs(raw: string | null | undefined): LibraryPrefs {
  if (!raw) return DEFAULT_PREFS;
  let stored: { view?: Partial<Record<keyof LibraryView, unknown>>; perPage?: unknown };
  try {
    stored = JSON.parse(raw) as typeof stored;
  } catch {
    return DEFAULT_PREFS; // not ours, or cut short: start from the defaults
  }
  if (stored === null || typeof stored !== "object") return DEFAULT_PREFS;
  const v = stored.view ?? {};
  return {
    view: {
      sort: oneOf(
        v.sort,
        SORT_OPTIONS.map((o) => o.value),
        DEFAULT_VIEW.sort,
      ),
      size: oneOf(v.size, ["compact", "cozy", "large"] as const, DEFAULT_VIEW.size),
      layout: oneOf(v.layout, ["grid", "list"] as const, DEFAULT_VIEW.layout),
      favoritesOnly: false,
    },
    perPage: stored.perPage === undefined ? PER_PAGE.default : clampPerPage(stored.perPage),
  };
}

export function loadPrefs(storage: Pick<Storage, "getItem"> | undefined = safeStorage()): LibraryPrefs {
  try {
    return parsePrefs(storage?.getItem(KEY));
  } catch {
    return DEFAULT_PREFS; // a store that throws on read: as if it held nothing
  }
}

/** Remember them. Never throws. */
export function savePrefs(prefs: LibraryPrefs, storage: Pick<Storage, "setItem"> | undefined = safeStorage()): void {
  const { sort, size, layout } = prefs.view;
  try {
    storage?.setItem(KEY, JSON.stringify({ view: { sort, size, layout }, perPage: clampPerPage(prefs.perPage) }));
  } catch {
    /* private mode, a full quota, a blocked store: the preferences simply last for this visit */
  }
}

/** `localStorage`, where reading the property itself does not throw. */
function safeStorage(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}
