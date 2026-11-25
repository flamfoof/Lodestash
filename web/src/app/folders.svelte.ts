// The Folders view's server data (UI-SPEC §2, the view toggle's third stop): which levels of the
// tree are read — the top, and every folder open — each a `library_folders` resource per page, so
// opening a folder reads that folder and nothing already read again. It owns what is open; where
// the view *is* belongs to the view preferences (`prefs.folder`), the engine's to keep.
//
// The model — rows, keys, the place's lineage — is `features/library/folders.ts`; this is its
// wiring to the cache.

import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { FolderNode, LibraryFolders, LibraryFoldersArgs } from "../api/generated";
import type { libraryResources } from "../data/library";
import { useResources, type QueryCache } from "../data/query.svelte";
import { crumbsOf, levelArgs, levelFolders, lineage, parentOf, placeKey, placeLabel, ROOT_KEY, TOP, treeRows, type Crumb, type FolderPlace, type Levels, type TreeRow } from "../features/library/folders";

export interface FoldersOptions {
  /** The Folders view is on screen: nothing is read otherwise. */
  active: () => boolean;
  /** The facets the tree counts by (`folderFacets`); null while nothing is asked (AI waiting). */
  facets: () => LibraryFoldersArgs | null;
  /** The place the preferences keep. */
  place: () => FolderPlace;
  /** The sidebar's library facet: the one library the tree shows, or null for all. */
  only: () => number | null;
  /** Keep a new place. */
  move: (place: FolderPlace) => void;
}

export interface FoldersView {
  /** Where the view is — the kept place, or where it stands for (one library: inside it). */
  readonly here: FolderPlace;
  readonly rows: TreeRow[];
  readonly crumbs: Crumb[];
  /** "Lib / Props / Small"; "all libraries" at the top. */
  readonly label: string;
  /** The folders of the one the view is in (at the top, the libraries). */
  readonly tiles: FolderNode[];
  /** More of them than are listed. */
  readonly tilesMore: boolean;
  /** Matches at or under the place. */
  readonly recursive: number;
  /** The top level has not answered yet. */
  readonly loading: boolean;
  choose(place: FolderPlace): void;
  toggle(key: string, open: boolean): void;
  /** Read the next page of a level. */
  more(level: string): void;
  /** One level up (Backspace); false at the top. */
  up(): boolean;
}

type Reads = ReturnType<typeof libraryResources>;

export function useFolders(cache: QueryCache, reads: Reads, o: FoldersOptions): FoldersView {
  // Open from the start: All libraries, the tree's first row (closing it hides the libraries).
  const open = new SvelteSet<string>([ROOT_KEY]);
  /** Pages asked per level, beyond the first. */
  const pages = new SvelteMap<string, number>();
  const placeOf = new Map<string, FolderPlace>([["top", TOP]]);

  const specs = $derived.by(() => {
    const facets = o.facets();
    if (!o.active() || facets === null) return [];
    const levels: FolderPlace[] = [TOP, ...[...open].filter((k) => k !== ROOT_KEY).map((k) => placeOf.get(k)).filter((p): p is FolderPlace => p !== undefined)];
    return levels.flatMap((p) => Array.from({ length: pages.get(placeKey(p)) ?? 1 }, (_, i) => ({ place: p, page: i, spec: reads.folders(levelArgs(facets, p, i)) })));
  });
  const set = useResources<LibraryFolders>(cache, () => specs.map((s) => s.spec));
  const levels: Levels = $derived.by(() => {
    const m = new Map<string, (LibraryFolders | undefined)[]>();
    for (const s of specs) {
      const k = placeKey(s.place);
      const list = m.get(k) ?? [];
      list[s.page] = set.data(s.spec.key);
      m.set(k, list);
    }
    return m;
  });

  const top = $derived(levelFolders(levels.get("top")));
  const roots = $derived(top.folders.filter((n) => o.only() === null || n.library_id === o.only()));
  const here = $derived.by((): FolderPlace => {
    const p = o.place();
    const only = o.only();
    if (only !== null && p.libraryId !== only) return { libraryId: only, path: "" };
    // One library: a level whose only choice is "the library you have" tells nothing.
    if (p.libraryId === null && !top.loading && roots.length === 1) return { libraryId: roots[0].library_id, path: "" };
    return p;
  });
  const level = $derived(here.libraryId === null ? { ...top, folders: roots } : levelFolders(levels.get(placeKey(here))));

  // Where the view goes, the tree opens down to it.
  $effect(() => {
    for (const p of lineage(here)) {
      placeOf.set(placeKey(p), p);
      open.add(placeKey(p));
    }
  });

  // A library that is gone (removed since the place was kept): back to the top.
  $effect(() => {
    if (here.libraryId === null) return;
    const failed = specs.find((s) => placeKey(s.place) === placeKey(here) && set.error(s.spec.key)?.code === "not_found");
    if (failed) o.move(TOP);
  });

  const libraryName = $derived(top.folders.find((n) => n.library_id === here.libraryId)?.name);

  return {
    get here() {
      return here;
    },
    get rows() {
      const rows = treeRows(levels, open, o.only(), true);
      for (const r of rows) if (r.kind === "folder") placeOf.set(r.key, r.place);
      return rows;
    },
    get crumbs() {
      return crumbsOf(here, libraryName);
    },
    get label() {
      return placeLabel(here, libraryName);
    },
    get tiles() {
      return level.folders;
    },
    get tilesMore() {
      return level.more;
    },
    get recursive() {
      if (here.libraryId === null) return roots.reduce((n, r) => n + r.recursive, 0);
      return levels.get(placeKey(here))?.find((p) => p !== undefined)?.recursive ?? 0;
    },
    get loading() {
      return top.loading;
    },
    choose(place) {
      o.move(place);
    },
    toggle(key, next) {
      if (next) open.add(key);
      else open.delete(key);
    },
    more(key) {
      pages.set(key, (pages.get(key) ?? 1) + 1);
    },
    up() {
      const parent = parentOf(here);
      if (!parent) return false;
      o.move(parent);
      return true;
    },
  };
}
