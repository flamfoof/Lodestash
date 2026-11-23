// Grid math, kept out of the component so it can be tested without a layout engine.

/** Rows drawn beyond each edge of the list's view, so a scroll does not uncover blank track. */
export const OVERSCAN = 8;

/** Rows drawn when the view's height is not known (nothing is laid out yet, or no layout engine). */
export const UNMEASURED_ROWS = 40;

/**
 * Which of `count` rows of `rowHeight` a list draws when `height` pixels of it are in view,
 * starting `top` pixels down its track: `[start, end)`, `overscan` rows wider at each end. With no
 * height to go on it draws the first `UNMEASURED_ROWS`.
 */
export function listWindow(top: number, height: number, rowHeight: number, count: number, overscan = OVERSCAN): [number, number] {
  if (count <= 0) return [0, 0];
  if (!(height > 0) || !(rowHeight > 0)) return [0, Math.min(count, UNMEASURED_ROWS)];
  const first = Math.floor(Math.max(0, top) / rowHeight);
  const last = Math.ceil((Math.max(0, top) + height) / rowHeight);
  return [Math.max(0, Math.min(first, count) - overscan), Math.min(count, last + overscan)];
}

/**
 * How many columns `repeat(auto-fill, minmax(minCard, 1fr))` makes in `width` — the same
 * arithmetic the browser does, so the grid's keyboard rows are its drawn rows.
 */
export function columnsFor(width: number, minCard: number, gap: number): number {
  if (!(width > 0) || !(minCard > 0)) return 1;
  return Math.max(1, Math.floor((width + gap) / (minCard + gap)));
}

/**
 * Whether a navigation key at `index` leaves the page (UI-SPEC §2 *Pagination*: keyboard
 * navigation follows the selection across page boundaries): `1` — → on the last item, or ↓ on the
 * last row — goes to the next page's first item; `-1` — ← on the first item, or ↑ on the first
 * row — to the previous page's last. Null for every other key and place: Home and End stay on the
 * page, and ↓ from a row above a short last row lands on the last item first (`moveIndex`).
 */
export function leavesPage(index: number, key: string, columns: number, count: number): 1 | -1 | null {
  if (count <= 0 || index < 0 || index >= count) return null;
  const cols = Math.max(1, Math.floor(columns));
  const last = count - 1;
  switch (key) {
    case "ArrowRight":
      return index === last ? 1 : null;
    case "ArrowDown":
      return Math.floor(index / cols) === Math.floor(last / cols) ? 1 : null;
    case "ArrowLeft":
      return index === 0 ? -1 : null;
    case "ArrowUp":
      return index < cols ? -1 : null;
    default:
      return null;
  }
}

/**
 * Where a navigation key takes focus from `index` in a grid of `count` items, `columns` wide.
 * ← → step by one; ↑ ↓ by a row (↓ from the last full row lands on the last item when the row
 * below is short); Home and End go to the ends. Returns null for a key that does not navigate.
 */
export function moveIndex(index: number, key: string, columns: number, count: number): number | null {
  if (count <= 0) return null;
  const last = count - 1;
  const at = Math.min(Math.max(index, 0), last);
  const cols = Math.max(1, Math.floor(columns));
  switch (key) {
    case "ArrowLeft":
      return Math.max(0, at - 1);
    case "ArrowRight":
      return Math.min(last, at + 1);
    case "ArrowUp":
      return at - cols >= 0 ? at - cols : at;
    case "ArrowDown":
      if (at + cols <= last) return at + cols;
      return Math.floor(at / cols) < Math.floor(last / cols) ? last : at;
    case "Home":
      return 0;
    case "End":
      return last;
    default:
      return null;
  }
}
