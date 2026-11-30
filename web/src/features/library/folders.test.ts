import { describe, expect, it } from "vitest";
import type { FolderNode, LibraryFolders } from "../../api/generated";
import { crumbsOf, folderFacets, levelArgs, lineage, parentOf, placeKey, placeLabel, ROOT_KEY, tileMeta, TOP, treeMove, treeRows, type Levels, type TreeRow } from "./folders";

const node = (library_id: number, path: string, recursive: number, has_children = false, name = path.split("/").at(-1) || `Lib ${library_id}`): FolderNode => ({
  library_id,
  path,
  name,
  direct: 0,
  recursive,
  has_children,
});

const answer = (folders: FolderNode[], total = folders.length, next_offset: number | null = null): LibraryFolders => ({
  library_id: folders[0]?.library_id ?? null,
  path: "",
  direct: 0,
  recursive: folders.reduce((n, f) => n + f.recursive, 0),
  folders,
  total,
  next_offset,
});

/** Two libraries; the first open, with Props open under it, its level read in two pages. */
const LEVELS: Levels = new Map([
  ["top", [answer([node(1, "", 40, true, "Synty"), node(2, "", 3, false, "Kenney")])]],
  ["1:", [answer([node(1, "Env", 10), node(1, "Props", 25, true)], 3, 2)]],
  ["1:Props", [answer([node(1, "Props/Small", 4)])]],
]);
const OPEN = new Set(["1:", "1:Props"]);

const shape = (rows: TreeRow[]) => rows.map((r) => (r.kind === "folder" ? `${"  ".repeat(r.level - 1)}${r.name} ${r.count} ${r.posinset}/${r.setsize}${r.expandable ? (r.expanded ? " ▾" : " ▸") : ""}` : `${"  ".repeat(r.level - 1)}… ${r.remaining} more`));

describe("the tree that starts at All libraries (the prototype's first row)", () => {
  it("is one row at level 1 counting every match, the libraries under it at level 2 — and hides them while it is closed", () => {
    const open = treeRows(LEVELS, new Set([ROOT_KEY, ...OPEN]), null, true);
    expect(shape(open)).toEqual(["All libraries 43 1/1 ▾", "  Synty 40 1/2 ▾", "    Env 10 1/3", "    Props 25 2/3 ▾", "      Small 4 1/1", "    … 1 more", "  Kenney 3 2/2"]);
    expect(open[0]).toMatchObject({ key: ROOT_KEY, place: TOP, parent: null });
    expect(open[1]).toMatchObject({ key: "1:", parent: ROOT_KEY });
    expect(shape(treeRows(LEVELS, OPEN, null, true))).toEqual(["All libraries 43 1/1 ▸"]);
    // ← on a library steps out to All libraries; ← on it, open, closes it.
    expect(treeMove(open, 1, "ArrowLeft")).toEqual({ collapse: "1:" });
    expect(treeMove(open, 6, "ArrowLeft")).toEqual({ focus: 0 });
    expect(treeMove(open, 0, "ArrowLeft")).toEqual({ collapse: ROOT_KEY });
    expect(treeMove(open, 0, "ArrowRight")).toEqual({ focus: 1 });
  });

  it("is not drawn while the sidebar holds the view to one library: the view cannot be at the top", () => {
    expect(shape(treeRows(LEVELS, new Set([ROOT_KEY]), 2, true))).toEqual(["Kenney 3 1/1"]);
  });

  it("a folder's tile says what it holds: its folders first when it has any", () => {
    expect([tileMeta({ recursive: 1 }), tileMeta({ recursive: 3, folders: 0 }), tileMeta({ recursive: 0 })]).toEqual(["1 asset", "3 assets", "0 assets"]);
    expect([tileMeta({ recursive: 14, folders: 2 }), tileMeta({ recursive: 1, folders: 1 })]).toEqual(["2 folders · 14 assets", "1 folder · 1 asset"]);
  });
});

describe("the Folders view's places", () => {
  it("names a place once, walks up from it, and opens the tree down to it", () => {
    const deep = { libraryId: 3, path: "Props/Small/Rocks" };
    expect(placeKey(deep)).toBe("3:Props/Small/Rocks");
    expect(placeKey(TOP)).toBe("top");
    expect(parentOf(deep)).toEqual({ libraryId: 3, path: "Props/Small" });
    expect(parentOf({ libraryId: 3, path: "Props" })).toEqual({ libraryId: 3, path: "" });
    expect(parentOf({ libraryId: 3, path: "" })).toEqual(TOP);
    expect(parentOf(TOP)).toBeNull();
    expect(lineage(deep).map(placeKey)).toEqual(["3:", "3:Props", "3:Props/Small", "3:Props/Small/Rocks"]);
    expect(lineage(TOP)).toEqual([]);
  });

  it("says where it is: a breadcrumb from All libraries, and a label", () => {
    const at = { libraryId: 3, path: "Props/Small" };
    expect(crumbsOf(at, "Synty").map((c) => c.label)).toEqual(["All libraries", "Synty", "Props", "Small"]);
    expect(crumbsOf(TOP, undefined).map((c) => c.label)).toEqual(["All libraries"]);
    expect(placeLabel(at, "Synty")).toBe("Synty / Props / Small");
    expect(placeLabel(TOP, undefined)).toBe("all libraries");
  });

  it("asks library_folders with query_assets' facets — never its sort, cursor or libraries", () => {
    const facets = folderFacets({ text: "rock", media_types: ["model_3d"], sort: "name", cursor: "c", library_ids: [1], limit: 50, favorites: true });
    expect(facets).toEqual({ text: "rock", media_types: ["model_3d"], favorites: true });
    expect(levelArgs(facets, TOP, 0)).toEqual({ ...facets, limit: 200 });
    expect(levelArgs(facets, { libraryId: 1, path: "Props" }, 2)).toEqual({ ...facets, limit: 200, library_id: 1, path: "Props", offset: 400 });
  });
});

describe("the tree the levels make", () => {
  it("lists each library, then the folders of every open one, depth first, with their whole level's size", () => {
    expect(shape(treeRows(LEVELS, OPEN))).toEqual([
      "Synty 40 1/2 ▾",
      "  Env 10 1/3",
      "  Props 25 2/3 ▾",
      "    Small 4 1/1",
      "  … 1 more",
      "Kenney 3 2/2",
    ]);
  });

  it("keeps one library when the sidebar names one", () => {
    expect(shape(treeRows(LEVELS, new Set(), 2))).toEqual(["Kenney 3 1/1"]);
  });

  it("an open folder not answered yet is busy; a closed one is not", () => {
    const rows = treeRows(new Map([["top", [answer([node(1, "", 5, true, "Synty")])]]]), new Set(["1:"]));
    expect(rows[0]).toMatchObject({ kind: "folder", expanded: true, loading: true });
    expect(treeRows(LEVELS, new Set())[0]).toMatchObject({ expanded: false, loading: false });
  });

  it("an open folder with nothing under it is a leaf", () => {
    const rows = treeRows(LEVELS, new Set(["2:"]));
    expect(rows.find((r) => r.key === "2:")).toMatchObject({ expandable: false, expanded: false });
  });
});

describe("the tree's keys (APG tree pattern)", () => {
  const rows = treeRows(LEVELS, OPEN);
  const at = (name: string) => rows.findIndex((r) => r.kind === "folder" && r.name === name);

  it("↑ ↓ move by one visible row, Home and End to the ends", () => {
    expect(treeMove(rows, 0, "ArrowDown")).toEqual({ focus: 1 });
    expect(treeMove(rows, 1, "ArrowUp")).toEqual({ focus: 0 });
    expect(treeMove(rows, 0, "ArrowUp")).toBeNull();
    expect(treeMove(rows, rows.length - 1, "ArrowDown")).toBeNull();
    expect(treeMove(rows, 3, "Home")).toEqual({ focus: 0 });
    expect(treeMove(rows, 0, "End")).toEqual({ focus: rows.length - 1 });
  });

  it("→ opens a closed folder and steps into an open one; ← closes an open one and steps out of a closed one", () => {
    expect(treeMove(rows, at("Props"), "ArrowRight")).toEqual({ focus: at("Small") });
    expect(treeMove(rows, at("Props"), "ArrowLeft")).toEqual({ collapse: "1:Props" });
    expect(treeMove(rows, at("Small"), "ArrowLeft")).toEqual({ focus: at("Props") });
    expect(treeMove(rows, at("Env"), "ArrowRight")).toBeNull();
    expect(treeMove(rows, at("Synty"), "ArrowLeft")).toEqual({ collapse: "1:" });
    expect(treeMove(rows, at("Kenney"), "ArrowLeft")).toBeNull();
    const closed = treeRows(LEVELS, new Set());
    expect(treeMove(closed, 0, "ArrowRight")).toEqual({ expand: "1:" });
    const more = rows.findIndex((r) => r.kind === "more");
    expect(treeMove(rows, more, "ArrowLeft")).toEqual({ focus: at("Synty") });
  });

  it("a letter moves to the next name that starts with it, round the end", () => {
    expect(treeMove(rows, 0, "p")).toEqual({ focus: at("Props") });
    expect(treeMove(rows, at("Props"), "K")).toEqual({ focus: at("Kenney") });
    expect(treeMove(rows, at("Kenney"), "s")).toEqual({ focus: at("Synty") });
    expect(treeMove(rows, 0, "z")).toBeNull();
    expect(treeMove(rows, 0, "Enter")).toBeNull();
  });
});
