// The Folders view's model (UI-SPEC §2, DESIGN-GUIDELINES §7 "Browse views"): where the view is,
// the tree the levels make, its keys, and what `library_folders` / `query_assets` are asked. Pure,
// so a test can read every row and every key without a layout engine. The view is
// `FolderTree.svelte` and `LibraryScreen`'s folders branch; the levels are read by
// `app/folders.svelte.ts`.

import type { FolderNode, LibraryFolders, LibraryFoldersArgs, QueryAssetsArgs } from "../../api/generated";

/** Where the Folders view is: a folder of a library (`""` its top), or the top — every library. */
export interface FolderPlace {
  libraryId: number | null;
  path: string;
}

export const TOP: FolderPlace = { libraryId: null, path: "" };

/** How many folders one `library_folders` answer holds; a level with more is read a page at a time. */
export const FOLDER_PAGE = 200;

/** One name per place: what the tree's levels and its expanded set are keyed by. */
export const placeKey = (p: FolderPlace): string => (p.libraryId === null ? "top" : `${p.libraryId}:${p.path}`);

export const samePlace = (a: FolderPlace, b: FolderPlace): boolean => a.libraryId === b.libraryId && a.path === b.path;

export const nodePlace = (n: Pick<FolderNode, "library_id" | "path">): FolderPlace => ({ libraryId: n.library_id, path: n.path });

/**
 * What a folder's tile says it holds, as the prototype's tiles do: the folders directly under it
 * that hold a match, then the matches at or under it ("2 folders · 14 assets"). A folder with none
 * under it says its assets alone ("3 assets").
 */
export function tileMeta(n: Pick<FolderNode, "recursive" | "folders">): string {
  const assets = `${n.recursive} ${n.recursive === 1 ? "asset" : "assets"}`;
  const folders = n.folders ?? 0;
  return folders > 0 ? `${folders} ${folders === 1 ? "folder" : "folders"} · ${assets}` : assets;
}

/** One level up: a folder's parent, a library's top's the top; null at the top. */
export function parentOf(p: FolderPlace): FolderPlace | null {
  if (p.libraryId === null) return null;
  if (p.path === "") return TOP;
  const cut = p.path.lastIndexOf("/");
  return { libraryId: p.libraryId, path: cut < 0 ? "" : p.path.slice(0, cut) };
}

/** The library's top down to `p`, `p` included — what is open in the tree for `p` to be seen. */
export function lineage(p: FolderPlace): FolderPlace[] {
  if (p.libraryId === null) return [];
  const out: FolderPlace[] = [{ libraryId: p.libraryId, path: "" }];
  const parts = p.path === "" ? [] : p.path.split("/");
  for (let i = 1; i <= parts.length; i++) out.push({ libraryId: p.libraryId, path: parts.slice(0, i).join("/") });
  return out;
}

export interface Crumb {
  place: FolderPlace;
  label: string;
}

/** The breadcrumb: All libraries / the library / each folder down to `p`. */
export function crumbsOf(p: FolderPlace, libraryName: string | undefined): Crumb[] {
  const crumbs: Crumb[] = [{ place: TOP, label: "All libraries" }];
  for (const at of lineage(p)) crumbs.push({ place: at, label: at.path === "" ? (libraryName ?? "Library") : at.path.slice(at.path.lastIndexOf("/") + 1) });
  return crumbs;
}

/** The place's name in a result label: "Synty / Props / Small". */
export const placeLabel = (p: FolderPlace, libraryName: string | undefined): string =>
  p.libraryId === null ? "all libraries" : [libraryName ?? "Library", ...(p.path === "" ? [] : p.path.split("/"))].join(" / ");

/** `query_assets`' facets that the tree counts by — the same names, read the same way. */
export function folderFacets(args: QueryAssetsArgs): LibraryFoldersArgs {
  const out: LibraryFoldersArgs = {};
  const keys = ["text", "mode", "media_types", "statuses", "package_id", "collection_id", "tags", "tri_buckets", "sizes", "favorites", "failed"] as const;
  for (const key of keys) if (args[key] !== undefined && args[key] !== null) (out as Record<string, unknown>)[key] = args[key];
  return out;
}

/** `library_folders`' input for one page of `p`'s level. */
export function levelArgs(facets: LibraryFoldersArgs, p: FolderPlace, page: number): LibraryFoldersArgs {
  const args: LibraryFoldersArgs = { ...facets, limit: FOLDER_PAGE };
  if (p.libraryId !== null) args.library_id = p.libraryId;
  if (p.path !== "") args.path = p.path;
  if (page > 0) args.offset = page * FOLDER_PAGE;
  return args;
}

/** A level's answers, its pages in order; a page not answered yet is `undefined`. */
export type Levels = ReadonlyMap<string, readonly (LibraryFolders | undefined)[]>;

/** The folders a level's answered pages hold, in order, and whether more follow. */
export function levelFolders(pages: readonly (LibraryFolders | undefined)[] | undefined): { folders: FolderNode[]; total: number; loading: boolean; more: boolean } {
  const answered = (pages ?? []).filter((p): p is LibraryFolders => p !== undefined);
  const last = pages?.[pages.length - 1];
  return {
    folders: answered.flatMap((p) => p.folders),
    total: answered[0]?.total ?? 0,
    loading: !pages || pages.length === 0 || last === undefined,
    more: last?.next_offset != null,
  };
}

export type TreeRow =
  | {
      kind: "folder";
      key: string;
      place: FolderPlace;
      name: string;
      /** Matches at or under it. */
      count: number;
      /** 1 for a library — or, in a tree that starts at All libraries, for that row (a library is 2). */
      level: number;
      setsize: number;
      posinset: number;
      expandable: boolean;
      expanded: boolean;
      /** Open, and its folders not answered yet. */
      loading: boolean;
      /** Its parent row's key; null for a library. */
      parent: string | null;
    }
  | {
      /** The rest of a level that is read a page at a time: activating it reads the next page. */
      kind: "more";
      key: string;
      /** The level's own key. */
      parent: string | null;
      level: number;
      setsize: number;
      posinset: number;
      /** Folders of the level not listed yet. */
      remaining: number;
    };

/** The tree's first row with `root`: the top, every library under it. */
export const ROOT_KEY = placeKey(TOP);

/**
 * The tree the levels make: each library, then — under every open one — its folders, depth
 * first, in the engine's order. `only` keeps one library (the sidebar's library facet). A level
 * with folders not read yet ends in a "more" row. `aria-setsize` is the level's whole size, so a
 * level read in pages says how long it is.
 *
 * With `root` the tree starts at **All libraries** (the prototype's first row: the top is a place
 * like any other, and the tree shows where the view is) — one row at level 1, the libraries under
 * it at level 2, hidden while it is closed (`expanded` without `ROOT_KEY`). Never with `only`:
 * the view cannot be at the top while the sidebar holds it to one library.
 */
export function treeRows(levels: Levels, expanded: ReadonlySet<string>, only: number | null = null, root = false): TreeRow[] {
  const rows: TreeRow[] = [];
  const rooted = root && only === null;
  const base = rooted ? 2 : 1;
  const visit = (key: string, parent: string | null, level: number, keep: (n: FolderNode) => boolean) => {
    const { folders, total, more } = levelFolders(levels.get(key));
    const shown = folders.filter(keep);
    const setsize = key === ROOT_KEY && only !== null ? shown.length : Math.max(total, shown.length);
    shown.forEach((n, i) => {
      const place = nodePlace(n);
      const k = placeKey(place);
      const open = expanded.has(k) && n.has_children;
      rows.push({
        kind: "folder",
        key: k,
        place,
        name: n.name,
        count: n.recursive,
        level,
        setsize,
        posinset: i + 1,
        expandable: n.has_children,
        expanded: open,
        loading: open && levelFolders(levels.get(k)).loading,
        parent,
      });
      if (open) visit(k, k, level + 1, () => true);
    });
    if (more && !(key === ROOT_KEY && only !== null)) rows.push({ kind: "more", key: `${key}#more`, parent, level, setsize, posinset: shown.length + 1, remaining: total - shown.length });
  };
  if (rooted) {
    const top = levelFolders(levels.get(ROOT_KEY));
    const open = expanded.has(ROOT_KEY);
    rows.push({
      kind: "folder",
      key: ROOT_KEY,
      place: TOP,
      name: "All libraries",
      count: top.folders.reduce((n, f) => n + f.recursive, 0),
      level: 1,
      setsize: 1,
      posinset: 1,
      expandable: true,
      expanded: open,
      loading: open && top.loading,
      parent: null,
    });
    if (!open) return rows;
  }
  visit(ROOT_KEY, rooted ? ROOT_KEY : null, base, (n) => only === null || n.library_id === only);
  return rows;
}

/** What a key does on a tree row (the APG tree pattern): move focus, open or close a level, or nothing. */
export type TreeMove = { focus: number } | { expand: string } | { collapse: string } | null;

/**
 * ↑ ↓ move by one visible row, Home / End to the ends; → opens a closed folder, or steps into an
 * open one; ← closes an open folder, or steps out to its parent; a printable character moves to
 * the next row whose name starts with it. Enter and Space are the view's (they choose the row).
 */
export function treeMove(rows: readonly TreeRow[], index: number, key: string): TreeMove {
  const row = rows[index];
  if (!row) return null;
  const parentIndex = () => rows.findIndex((r) => r.key === row.parent);
  switch (key) {
    case "ArrowDown":
      return index + 1 < rows.length ? { focus: index + 1 } : null;
    case "ArrowUp":
      return index > 0 ? { focus: index - 1 } : null;
    case "Home":
      return { focus: 0 };
    case "End":
      return { focus: rows.length - 1 };
    case "ArrowRight":
      if (row.kind !== "folder" || !row.expandable) return null;
      if (!row.expanded) return { expand: row.key };
      return rows[index + 1]?.parent === row.key ? { focus: index + 1 } : null;
    case "ArrowLeft": {
      if (row.kind === "folder" && row.expanded) return { collapse: row.key };
      const at = parentIndex();
      return at >= 0 ? { focus: at } : null;
    }
  }
  if ([...key].length === 1 && key.trim() !== "") {
    const want = key.toLowerCase();
    for (let step = 1; step <= rows.length; step++) {
      const i = (index + step) % rows.length;
      const r = rows[i];
      if (r.kind === "folder" && r.name.toLowerCase().startsWith(want)) return { focus: i };
    }
  }
  return null;
}
