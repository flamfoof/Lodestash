// What the staging tray says about what is in it (UI-SPEC §16.2). Pure strings from counts: the
// counts themselves are the engine's (the tray's members, and the dependency closure an import
// would copy), handed to the tray as props.

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** "3 assets" — the count beside the tray's title. */
export const countLabel = (picks: number): string => plural(picks, "asset");

/**
 * "3 picks → 11 files incl. materials & textures": what an import would copy. `files` is the picks
 * plus what they link to, missing links left out; unknown, the line says only what is staged.
 * When nothing is linked there is nothing to include, and the line does not pretend otherwise.
 */
export function dependencyLine(picks: number, files?: number): string {
  if (files === undefined) return plural(picks, "pick");
  return `${plural(picks, "pick")} → ${plural(files, "file")}${files > picks ? " incl. materials & textures" : ""}`;
}

/** The warning under it when some linked files cannot be found (UI-SPEC §13.6); null when none. */
export function missingLine(missing: number): string | null {
  return missing > 0 ? `${plural(missing, "missing link")} will be skipped` : null;
}
