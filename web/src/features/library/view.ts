// The Library's view state: how the result is ordered and drawn. It is the view's, not the
// catalog's — it persists with the app's preferences (DESIGN-GUIDELINES §7 "View / sort toolbar")
// and is handed to the screen as a prop; the screen emits the change it was asked for.

/** Grid size: the discrete stops of a zoom slider. Card min-widths 150 / 205 / 288 px. */
export type GridSize = "compact" | "cozy" | "large";

/**
 * How the result is laid out — the view toggle's three stops (UI-SPEC §2 item 2): cards, rows, or
 * the Folders view (DESIGN-GUIDELINES §7 "Browse views"), whose folder's assets are cards.
 */
export type Layout = "grid" | "list" | "folders";

/**
 * The sort the toolbar offers: the prototype's five, which are `query_assets`' five — the values
 * are the wire's. Direction is part of the choice ("largest first" / "smallest first"), as the
 * prototype has it. DESIGN-GUIDELINES §7's further keys (type, date modified, date added, status)
 * join when the engine sorts by them.
 */
export type SortKey = "default" | "name" | "size_desc" | "size_asc" | "tris";

export const SORT_OPTIONS: readonly { value: SortKey; label: string }[] = [
  { value: "default", label: "sort · default" },
  { value: "name", label: "sort · name A–Z" },
  { value: "size_desc", label: "sort · largest first" },
  { value: "size_asc", label: "sort · smallest first" },
  { value: "tris", label: "sort · tri count" },
];

export interface LibraryView {
  sort: SortKey;
  size: GridSize;
  layout: Layout;
  /** The ★ Favorites toggle: a one-click view switch, not a facet (FEATURES §1.3). */
  favoritesOnly: boolean;
}

export const DEFAULT_VIEW: LibraryView = { sort: "default", size: "cozy", layout: "grid", favoritesOnly: false };
