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

/**
 * What the tray is doing besides holding picks (UI-SPEC §16.2): asking what to do with the picks
 * already in the project (the import's `existing: "ask"` answer), or following the import it
 * started, a line per step.
 */
export type TrayRun =
  | { phase: "conflict"; existing: number; picks: number }
  | { phase: "running"; lines: readonly string[] };

/** The person's answer to the conflict: overwrite, skip existing, or ✕ (null) — nothing imported. */
export type ConflictChoice = "overwrite" | "skip" | null;

/**
 * "⚠ 2 of these already exist in MyRPG — importing again would replace those files." The
 * conflict panel's sentence (UI-SPEC §16.2), from the dup-guard's counts (ENGINE-API §5.4).
 */
export function conflictLine(existing: number, picks: number, project: string): string {
  const which =
    existing >= picks && picks > 1
      ? `All ${picks} of these already exist`
      : existing === 1
        ? `${picks === 1 ? "This" : "1 of these"} already exists`
        : `${existing} of these already exist`;
  return `⚠ ${which} in ${project} — importing again would replace ${existing === 1 ? "that file" : "those files"}.`;
}

/** What the running state says, from the import's answer and the tray's counts. */
export type RunFacts = {
  /** Picks the import brings: the new ones and the ones it overwrites. */
  picks: number;
  /** Files the whole tray would copy — said only when nothing was skipped (it counts the skipped too). */
  files?: number;
  skipped: number;
  overwriting: number;
  /** Linked files that cannot be found. */
  missing: number;
  /** Where in the project it lands: `Assets/<subfolder>/`. */
  dest: string;
  /** Once the editor has reported it: the files recorded. */
  recorded?: number;
};

/**
 * The running state's lines (UI-SPEC §16.2): resolve → the overwrite or skip note → the
 * missing-links warning → waiting for the editor → done. "Waiting", not the prototype's
 * "copying": an import is copied by the Unity plugin when it polls (ENGINE-API §5.3), not by the
 * app, so the line says what is true until the editor reports it.
 */
export function runLines(f: RunFacts): string[] {
  const total = f.files !== undefined && f.skipped === 0 ? ` → ${plural(f.files, "file")}` : "";
  const lines = [`⟡ resolving ${plural(f.picks, "pick")} + linked files${total}`];
  if (f.overwriting > 0) lines.push(`⟡ overwriting ${f.overwriting} already in project`);
  if (f.skipped > 0) lines.push(`⟡ skipping ${f.skipped} already in project`);
  if (f.missing > 0) lines.push(`⚠ ${plural(f.missing, "missing link")} skipped — relink from inspector`);
  lines.push(`⟡ waiting for the editor → ${f.dest}`);
  if (f.recorded !== undefined) lines.push(`✓ imported — ${plural(f.recorded, "file")} recorded`);
  return lines;
}
