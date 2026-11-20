// What the Trash says (UI-SPEC §7; ADR-0027) — pure, so every sentence is tested without a browser.

import type { FileOutcome } from "../../api/generated";
import type { AssetSummary } from "../asset/model";
import { statLine } from "../asset/present";

/** The row's mono line: `library · pack · stats`, each part only when it is known. */
export function trashMeta(asset: AssetSummary, libraryName: string | undefined): string {
  return [libraryName, asset.package?.name, statLine(asset)].filter(Boolean).join(" · ");
}

const files = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;

/** The danger modal's title: the count is the first thing said (DATA-MODEL §9: "a confirmation that names the count"). */
export const deleteTitle = (count: number): string => `Delete ${files(count)}?`;

/** Where the file goes and how it comes back — the copy DESIGN-GUIDELINES "Trash & restore" asks for. */
export function deleteMessage(names: readonly string[]): string {
  const what = names.length === 1 ? `${names[0]}'s file goes` : `${files(names.length)} go`;
  const it = names.length === 1 ? "it" : "them";
  return `${what} to the Recycle Bin, and leaves the library and the Trash. Nothing is deleted for good: to bring ${it} back, restore ${it} from the Recycle Bin and the next scan finds ${it} again.`;
}

/** What became of each file a Delete named, as one outcome per asset the dialog asked about. */
export interface DeleteReport {
  deleted: number;
  /** One line per file that stayed where it was: its asset's name and the reason. */
  kept: string[];
}

/**
 * `delete_asset_files`' outcomes as what the person is told. `unsent` are assets the dialog could
 * not send at all (no path was answered for them), each with its reason.
 */
export function deleteReport(outcomes: readonly FileOutcome[], nameOf: (id: number) => string, unsent: readonly { id: number; reason: string }[] = []): DeleteReport {
  const kept = [
    ...outcomes.filter((o) => o.result !== "deleted").map((o) => `${nameOf(o.asset_id)} — ${o.result === "refused" ? "not deleted" : "could not be deleted"}: ${o.reason?.trim() || "no reason was given"}`),
    ...unsent.map((u) => `${nameOf(u.id)} — not deleted: ${u.reason}`),
  ];
  return { deleted: outcomes.filter((o) => o.result === "deleted").length, kept };
}

/** The toast after a Delete in which every file went. */
export const deletedToast = (count: number, name?: string): string => (count === 1 && name ? `${name}'s file is in the Recycle Bin` : `${files(count)} moved to the Recycle Bin`);

/** Why an asset whose path the app did not answer is not sent to be deleted. */
export const NO_PATH = "the app answered no path for it, so there was nothing to confirm";
