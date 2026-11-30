// The pure parts of the view preferences (spec §9.1 `state/prefs`): how many assets a page holds,
// and the translation between the view's fields and the engine's `UiPrefs`. The store that keeps
// them current is `prefs.svelte.ts`.
//
// Assets-per-page is `UiPrefs.page_size` (P8 Task 8a): kept by the engine with the rest, so it lasts
// across launches. The engine stores it within 1–500 and starts a new profile at 100.

import type { UiPrefs, UiPrefsPatch } from "../api/generated";
import type { SearchMode } from "../app/shell";
import { TOP, type FolderPlace } from "../features/library/folders";
import { DEFAULT_VIEW, SORT_OPTIONS, type LibraryView } from "../features/library/view";

/** UI-SPEC §2: "50 default / 75 / 100 / Custom…". */
export const PER_PAGE_CHOICES = [50, 75, 100] as const;
export const PER_PAGE = { default: 50, min: 1, max: 500 } as const;

/** A page size the engine accepts (`query_assets`: 1–500); anything else is the default. */
export function clampPerPage(n: unknown): number {
  const value = typeof n === "number" ? n : Number(n);
  if (!Number.isFinite(value)) return PER_PAGE.default;
  return Math.min(PER_PAGE.max, Math.max(PER_PAGE.min, Math.round(value)));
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
    layout: oneOf(stored.layout, ["grid", "list", "folders"] as const, DEFAULT_VIEW.layout),
  };
}

/** The Folders view's place as the view reads it: the top when the engine names no library. */
export function folderOf(stored: UiPrefs): FolderPlace {
  const id = stored.folder?.library_id;
  if (typeof id !== "number" || !Number.isSafeInteger(id)) return TOP;
  return { libraryId: id, path: typeof stored.folder?.path === "string" ? stored.folder.path : "" };
}

/** The search box's mode as the view reads it (ADR-0029): Tags unless the engine says AI. */
export const searchModeOf = (stored: UiPrefs): SearchMode => (stored.search_mode === "ai" ? "ai" : "tags");

/** A place as `update_ui_prefs` takes it. */
export const folderPatch = (place: FolderPlace): UiPrefsPatch => ({ folder: { library_id: place.libraryId, path: place.path } });

/** A change to the view as `update_ui_prefs` takes it: only the fields named. */
export function patchOf(change: Partial<KeptView>): UiPrefsPatch {
  const patch: UiPrefsPatch = {};
  if (change.sort !== undefined) patch.sort = change.sort;
  if (change.size !== undefined) patch.grid_size = change.size;
  if (change.layout !== undefined) patch.layout = change.layout;
  return patch;
}
