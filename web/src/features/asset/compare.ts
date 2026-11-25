// Side by side (UI-SPEC §13 "Compare", §5's duplicate review) — what the stat table says. Pure.

import { STATUS_LABEL, type CompareRow } from "../../ui";
import type { AssetSummary } from "./model";
import { statRows, userStatus } from "./present";

/** One side of a comparison: the asset, and its library's name (`asset_detail`; null until read). */
export interface Side {
  asset: AssetSummary;
  library: string | null;
}

/** What is not known about a side, in a cell. */
export const NONE = "—";

/**
 * The table: the union of the sides' stat rows (§13.4, in the order they first appear — a sound
 * beside a model gets `—` where it has no tris), then Library, Pack, Status and Tags.
 */
export function compareRows(sides: readonly Side[]): CompareRow[] {
  const stats = sides.map((s) => new Map(statRows(s.asset)));
  const keys: string[] = [];
  for (const rows of stats) for (const key of rows.keys()) if (!keys.includes(key)) keys.push(key);
  return [
    ...keys.map((key) => ({ key, values: stats.map((rows) => rows.get(key) ?? NONE) })),
    { key: "Library", values: sides.map((s) => s.library ?? NONE) },
    { key: "Pack", values: sides.map((s) => s.asset.package?.name ?? NONE) },
    { key: "Status", values: sides.map((s) => STATUS_LABEL[userStatus(s.asset.status)]) },
    { key: "Tags", values: sides.map((s) => String(s.asset.tags.length)) },
  ];
}

/** A side's mono line under its name: `library · pack`. */
export const whereLine = (side: Side): string => [side.library, side.asset.package?.name].filter(Boolean).join(" · ");
