// What a registered project says about itself in the switcher (UI-SPEC §16.1), and its recent
// imports — the switcher's RECENT EXPORTS. Pure.

import type { ImportBatch, ProjectInfo, UndoneBatch } from "../../api/generated";
import { engineLabel } from "../asset/present";
import { plural } from "../packages/packages";

/**
 * "Unity 6" — the engine and the release its editor belongs to, as the top bar's chip says it.
 * Without a reported version it is the engine alone; Unity is the only engine a project can be
 * registered for (`ProjectRef.engine`).
 */
export const editorLabel = (project: Pick<ProjectInfo, "unity_version">): string => engineLabel("unity", project.unity_version);

/** How many runs RECENT EXPORTS lists (UI-SPEC §16.1: "last 4 import batches"). */
export const HISTORY_SHOWN = 4;

/**
 * The active project's newest runs, newest first, at most `HISTORY_SHOWN`. `recent_imports` is
 * asked for that project's runs only (`project_id`); the filter here keeps the rows honest if an
 * answer ever carries another project's.
 */
export const projectHistory = (batches: readonly ImportBatch[], projectId: number | null | undefined): ImportBatch[] =>
  projectId == null ? [] : batches.filter((b) => b.project_id === projectId).slice(0, HISTORY_SHOWN);

/** "3 files → Assets/Imported" — where they landed, or the project when the engine does not know. */
export const historyLabel = (batch: ImportBatch): string => `${plural(batch.file_count, "file")} → ${batch.dest || batch.project_name}`;

/** What undoing a run asks before it acts (UI-SPEC §16.1: confirm-gated; ADR-0046: to the Recycle Bin, and never a file you changed). */
export function undoQuestion(batch: ImportBatch): { title: string; message: string; confirm: string } {
  return {
    title: "Undo this import?",
    message: `The ${plural(batch.file_count, "file")} it copied into ${batch.project_name}${batch.dest ? ` (${batch.dest})` : ""} go to the Recycle Bin, and their records go. Any you changed since stay where they are. The library is untouched.`,
    confirm: "Undo import",
  };
}

/** What an undo kept and why — the fields `keptPart` reads. */
export type UndoKept = Pick<UndoneBatch, "kept" | "kept_changed" | "kept_unverified" | "kept_no_bin">;

/** What an undo did, as its toast says it — removed to the Recycle Bin, then files left alone, kept and that would not go, apart. */
export function undoneLine(done: Pick<UndoneBatch, "changed" | "refused" | "failed"> & UndoKept, project: string): string {
  const { changed, refused, failed } = done;
  return `↩ ${plural(changed, "file")} from ${project} removed to the Recycle Bin${refused ? ` · ${refused} left alone (gone already, or outside the run's folder)` : ""}${keptPart(done)}${failed ? ` · ${failed} could not be removed` : ""}`;
}

/**
 * What an undo kept, as a toast's clauses (ADR-0046): originals in a library or the Asset Store cache,
 * files changed since Lodestash wrote them, files written before this version (nothing to tell whether
 * they changed), and files on a drive with no Recycle Bin. Each stays where it is, with its record.
 */
export function keptPart(done: Partial<UndoKept>): string {
  const they = (n: number) => (n === 1 ? "it" : "they");
  const them = (n: number) => (n === 1 ? "it" : "them");
  const { kept = 0, kept_changed: changed = 0, kept_unverified: unverified = 0, kept_no_bin: noBin = 0 } = done;
  return [
    kept ? ` · ${kept} kept (${kept === 1 ? "an original" : "originals"} in a library, never removed)` : "",
    changed ? ` · ${changed} kept because ${they(changed)} changed` : "",
    unverified ? ` · ${unverified} kept — written before this version, so Lodestash can't tell whether you changed ${them(unverified)}` : "",
    noBin ? ` · ${noBin} kept — no Recycle Bin on that drive` : "",
  ].join("");
}
