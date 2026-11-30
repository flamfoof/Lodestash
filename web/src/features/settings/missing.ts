// A library's missing files as the panel lists them (UI-SPEC §11.1 "Missing files"; designs 12
// §2): each folder's files together, the folders in the order their first file is listed, and a
// folder holding two or more of them — never the library's own folder — headed by a well of its
// own with **Locate folder…** (`relink_folder_preview`, `relink_folder`). One file alone is
// located by itself, as before: its Locate… takes the folder it is in as well.

import type { MissingFileRow } from "../../api/generated";

export interface MissingFolder {
  /** Relative to the library's folder, `/`-separated — what `relink_folder` takes as `from`. */
  from: string;
  /** Its last part (`Frames`). */
  name: string;
  /** Its missing files listed here. */
  count: number;
}

export interface MissingGroup {
  folder: MissingFolder | null;
  rows: MissingFileRow[];
}

/** The folder a missing file was in, relative to the library's folder (`""`: the folder itself). */
export const folderOf = (rel: string) => (rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "");

export function missingGroups(rows: readonly MissingFileRow[]): MissingGroup[] {
  const order: string[] = [];
  const by = new Map<string, MissingFileRow[]>();
  for (const row of rows) {
    const from = folderOf(row.rel_path);
    if (!by.has(from)) {
      by.set(from, []);
      order.push(from);
    }
    by.get(from)!.push(row);
  }
  return order.map((from) => {
    const of = by.get(from)!;
    const folder = from !== "" && of.length > 1 ? { from, name: from.split("/").pop() ?? from, count: of.length } : null;
    return { folder, rows: of };
  });
}
