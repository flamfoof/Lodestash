// A material's texture maps, as Quick Look's shader ball names them (UI-SPEC §14; plan designs 11):
// one caption per map, top left over the ball — the one it wears by its texture, every other map
// it declares said to be "not drawn", one the catalog cannot resolve "not found". In the Library's
// bundle (Quick Look words them); the ball itself is the viewport's.

import type { MaterialMap } from "../../api/generated";

/** The most maps listed; past it, one more line counts the rest. */
export const MAPS_SHOWN = 6;

export interface MapLine {
  line: string;
  /** The catalog cannot resolve its texture. */
  missing: boolean;
}

/**
 * The lines over the ball. `painted` is whether the ball wears its albedo once the viewport has
 * settled — `null` while it has not (or there is no viewport): the albedo is then named plainly.
 */
export function mapLines(maps: readonly MaterialMap[], painted: boolean | null): MapLine[] {
  const lines = maps.slice(0, MAPS_SHOWN).map((m) => {
    const prop = m.property ?? "map";
    if (m.state === "missing" || m.texture_id == null) return { line: `${prop} — not found`, missing: true };
    const named = `${prop} · ${m.texture}`;
    if (m.state === "ignored") return { line: `${named} — ignored`, missing: false };
    if (m.albedo) return { line: painted === false ? `${named} — could not be read` : named, missing: false };
    return { line: `${named} — not drawn`, missing: false };
  });
  const more = maps.length - MAPS_SHOWN;
  if (more > 0) lines.push({ line: `+ ${more} more ${more === 1 ? "map" : "maps"}`, missing: false });
  return lines;
}
