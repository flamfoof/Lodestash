// FILE-SIZE LABELS as the prototype draws them (UI-SPEC §11.4): the three thresholds and the cap on
// one track — pure, so the step, gap and bounds rules are tested without a browser.

/** The thresholds and the track's cap, in KB (`Settings.m_kb` … `cap_kb`). */
export interface Tiers {
  m: number;
  l: number;
  xl: number;
  cap: number;
}

/** The track's step and the smallest gap between two boundaries (and between XL and the cap). */
export const STEP_KB = 128;
/** The engine's ceiling for every boundary and the cap (`SizeTiers::MAX_CAP_KB`). */
export const MAX_CAP_KB = 10_240;

const snap = (kb: number) => Math.round(kb / STEP_KB) * STEP_KB;

/**
 * The engine's invariant (`SizeTiers::normalized`), on 128 KB steps: ascending, at least 128 KB
 * apart, within [128 KB, 10 MB]. A boundary moved up pushes the ones above it up (and the cap);
 * one moved down stops 128 KB above the one under it — nothing is pushed down.
 */
export function normalized(t: Tiers): Tiers {
  const g = STEP_KB;
  const m = clamp(snap(t.m), g, MAX_CAP_KB - 3 * g);
  const l = clamp(snap(t.l), m + g, MAX_CAP_KB - 2 * g);
  const xl = clamp(snap(t.xl), l + g, MAX_CAP_KB - g);
  const cap = clamp(snap(t.cap), xl + g, MAX_CAP_KB);
  return { m, l, xl, cap };
}

const clamp = (n: number, lo: number, hi: number) => Math.min(Math.max(n, lo), hi);

/** The three boundaries a handle moves, in order. */
export const BOUNDARIES = ["m", "l", "xl"] as const;
export type Boundary = (typeof BOUNDARIES)[number];

/** Move one boundary to `kb` (a drag, a key, a typed field): the rest follow the invariant. */
export function moveBoundary(t: Tiers, which: Boundary, kb: number): Tiers {
  return normalized({ ...t, [which]: kb });
}

/** Where a size sits on the track, 0–100 (%), the cap at the right end. */
export const percentOf = (kb: number, cap: number): number => (cap > 0 ? Math.min(100, Math.max(0, (kb / cap) * 100)) : 0);

/** A position on the track (0–1) as KB on the 128 KB step. */
export const kbAt = (fraction: number, cap: number): number => snap(Math.min(1, Math.max(0, fraction)) * cap);

/** "1 MB", "1.5 MB", "640 KB" — a threshold as the track's labels say it. */
export function sizeLabel(kb: number): string {
  if (kb < 1024) return `${kb} KB`;
  const mb = kb / 1024;
  return `${Number.isInteger(mb) ? mb : mb.toFixed(2).replace(/0$/, "")} MB`;
}

/** A field's value in MB: whole where it is whole, else two places. */
export const fieldMb = (kb: number): string => (kb % 1024 === 0 ? String(kb / 1024) : (kb / 1024).toFixed(2));

/** The four tiers' segments: each its range on the track and the legend's words. */
export function segments(t: Tiers): { tier: "S" | "M" | "L" | "XL"; from: number; to: number; range: string }[] {
  const edges: [("S" | "M" | "L" | "XL"), number, number][] = [
    ["S", 0, t.m],
    ["M", t.m, t.l],
    ["L", t.l, t.xl],
    ["XL", t.xl, t.cap],
  ];
  return edges.map(([tier, from, to]) => ({
    tier,
    from,
    to,
    // XL is everything above its threshold: the cap only ends the drawing (DEVIATIONS, library+filters).
    range: tier === "XL" ? `${sizeLabel(from)}+` : `${from === 0 ? "0" : sizeLabel(from)}–${sizeLabel(to)}`,
  }));
}
