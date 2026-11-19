// The inspector's width (UI-SPEC §13 "Resizable"): a per-viewer preference, clamped every time it
// is used. Pure, so the clamps are tested without a layout (inspectorWidth.test.ts).

/** 300 px is the default — and the width the design contract measures (`--inspector-w`). */
export const INSPECTOR_WIDTH = { min: 260, max: 520, default: 300, step: 16 } as const;

const KEY = "lodestash.inspector.width";

/**
 * The width to draw for a wanted width: within 260–520 px, and never so wide that the grid beside
 * it has less than `gridMin` (one card column and its gutters) of the `room` the two share.
 * The floor wins when both cannot hold: a window that narrow is below the supported 900 px.
 */
export function clampInspectorWidth(wanted: number, room = Infinity, gridMin = 0): number {
  const { min, max } = INSPECTOR_WIDTH;
  if (!Number.isFinite(wanted)) return INSPECTOR_WIDTH.default;
  const ceiling = Math.max(min, Math.min(max, room - gridMin));
  return Math.round(Math.max(min, Math.min(ceiling, wanted)));
}

/** The widest it may be drawn in that room — the handle's `aria-valuemax`. */
export const maxInspectorWidth = (room = Infinity, gridMin = 0): number => clampInspectorWidth(INSPECTOR_WIDTH.max, room, gridMin);

/**
 * The remembered width, or the default. Storage is a convenience: where it is missing, blocked or
 * holds something else, the page works at the default.
 */
export function loadInspectorWidth(storage: Pick<Storage, "getItem"> | undefined = safeStorage()): number {
  try {
    const raw = storage?.getItem(KEY);
    if (raw === null || raw === undefined || raw.trim() === "") return INSPECTOR_WIDTH.default;
    const stored = Number(raw);
    return Number.isFinite(stored) ? clampInspectorWidth(stored) : INSPECTOR_WIDTH.default;
  } catch {
    return INSPECTOR_WIDTH.default;
  }
}

/** Remember the width; the default is remembered by forgetting. Never throws. */
export function saveInspectorWidth(width: number, storage: Pick<Storage, "setItem" | "removeItem"> | undefined = safeStorage()): void {
  try {
    if (width === INSPECTOR_WIDTH.default) storage?.removeItem(KEY);
    else storage?.setItem(KEY, String(clampInspectorWidth(width)));
  } catch {
    /* private mode, a full quota, a blocked store: the width simply lasts for this visit */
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
