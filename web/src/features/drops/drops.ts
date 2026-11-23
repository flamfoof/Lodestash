// Drag-in (UI-SPEC §0.6): what a drop on the window would do, in words. Pure — the app's
// `DropFlow` reads the drop (`dropped_paths`) and answers it (`answer_drop`); this says it.

import type { DropVerdict, DroppedItem, DroppedSet } from "../../api/generated";

/** What adding one dropped path would do. */
export function verdictLine(item: Pick<DroppedItem, "verdict" | "library">): string {
  const lib = item.library ?? "a library";
  const lines: Record<DropVerdict, string> = {
    add: "becomes a new library",
    library: `already the library ${lib} — rescan it in Settings`,
    inside: `inside the library ${lib} — already in your library`,
    contains: `holds the library ${lib} — its assets would be listed twice, so it is not added`,
    file: "a file — a library is a folder: drop the folder that holds it",
    missing: "not found — nothing to add",
  };
  return lines[item.verdict];
}

/** How many of the drop's paths Add would make libraries of. */
export const addable = (set: Pick<DroppedSet, "items">): number => set.items.filter((i) => i.verdict === "add").length;

const folders = (n: number) => `${n} ${n === 1 ? "folder" : "folders"}`;

/** The dialog's confirm button. */
export const addLabel = (n: number): string => (n === 1 ? "Add 1 folder" : `Add ${folders(n)}`);

/** The toast once the scans are started. */
export const addingLine = (n: number): string => `Adding ${folders(n)} to your library — the tray shows each scan; nothing is copied or moved`;

/** The line under the list when the desktop gave more paths than a drop keeps. */
export const moreLine = (more: number): string => `…and ${more} more not listed — they are not added`;
