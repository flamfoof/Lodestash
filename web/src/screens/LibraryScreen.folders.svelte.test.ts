// The Library's third stop, the Folders view (UI-SPEC §2): the tree beside the folder the view is
// in — its breadcrumb, its folders as tiles, its own assets as cards. Runes are allowed here.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FolderNode, LibraryFolders } from "../api/generated";
import { keymap } from "../app/keymap.svelte";
import type { AssetSummary } from "../features/asset/model";
import { crumbsOf, TOP, treeRows, type FolderPlace } from "../features/library/folders";
import { DEFAULT_VIEW } from "../features/library/view";
import { ASSETS, PROJECT, SIZE_THRESHOLDS } from "../fixtures/library";
import { Selection } from "../state/selection.svelte";
import LibraryScreen from "./LibraryScreen.svelte";

let app: ReturnType<typeof mount> | null = null;

beforeEach(() => keymap.reset());

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const node = (library_id: number, path: string, recursive: number, has_children = false, name = path.split("/").at(-1) || "Synty"): FolderNode => ({ library_id, path, name, direct: 0, recursive, has_children });
const answer = (folders: FolderNode[]): LibraryFolders => ({ library_id: null, path: "", direct: 0, recursive: 0, folders, total: folders.length, next_offset: null });
const LIBS = [node(1, "", 19, true), node(2, "", 3, false, "Kenney")];
const PROPS = [node(1, "Props/Small", 4), node(1, "Props/Big", 2)];

function render(here: FolderPlace, assets: AssetSummary[]) {
  const levels = new Map([
    ["top", [answer(LIBS)]],
    ["1:", [answer([node(1, "Props", 6, true)])]],
    ["1:Props", [answer(PROPS)]],
  ]);
  const onfolder = vi.fn();
  const onup = vi.fn();
  const folders = {
    rows: treeRows(levels, new Set(["1:", "1:Props"])),
    here,
    crumbs: crumbsOf(here, "Synty"),
    tiles: here.libraryId === null ? LIBS : here.path === "Props" ? PROPS : [],
    tilesMore: false,
    loading: false,
  };
  const props = $state({ assets, view: { ...DEFAULT_VIEW, layout: "folders" as const }, selection: new Selection(), project: PROJECT, thresholds: SIZE_THRESHOLDS, folders, onfolder, onup, pager: { page: 1, pages: 1, perPage: 50 } });
  app = mount(LibraryScreen, { target: document.body, props });
  flushSync();
  return { onfolder, onup };
}

const tiles = () => [...document.querySelectorAll<HTMLElement>("[data-folder-tile]")].map((el) => el.dataset.folderTile);
const crumbs = () => [...document.querySelectorAll("[data-folder-crumbs] > button, [data-folder-crumbs] > [aria-current]")].map((el) => el.textContent?.trim());

describe("LibraryScreen — the Folders view", () => {
  it("draws the tree, the breadcrumb, the folder's folders as tiles and its own assets as cards", () => {
    const { onfolder } = render({ libraryId: 1, path: "Props" }, ASSETS.slice(0, 3) as AssetSummary[]);
    expect(document.querySelector('[role="tree"]')).not.toBeNull();
    expect(document.querySelector('[role="treeitem"][data-key="1:Props"]')?.getAttribute("aria-selected")).toBe("true");
    expect(crumbs()).toEqual(["All libraries", "Synty", "Props"]);
    expect(document.querySelector("[data-folder-crumbs] [aria-current]")?.textContent?.trim()).toBe("Props");
    expect(tiles()).toEqual(["Props/Small", "Props/Big"]);
    expect(document.querySelectorAll('[role="grid"][data-layout="grid"] [role="gridcell"]').length).toBe(3);
    document.querySelector<HTMLElement>('[data-folder-tile="Props/Big"]')!.click();
    expect(onfolder).toHaveBeenLastCalledWith({ libraryId: 1, path: "Props/Big" });
    [...document.querySelectorAll<HTMLElement>("[data-folder-crumbs] button")].find((b) => b.textContent?.trim() === "All libraries")!.click();
    expect(onfolder).toHaveBeenLastCalledWith(TOP);
  });

  it("at the top the libraries are the tiles and no asset is listed — and there is no pager", () => {
    render(TOP, []);
    expect(tiles()).toEqual(["Synty", "Kenney"]);
    expect(document.querySelector('[role="grid"]')).toBeNull();
    expect(document.querySelector("[data-pager-page]")).toBeNull();
    expect(document.body.textContent).not.toContain("Nothing matches");
  });

  it("a folder with folders but no assets of its own says nothing is missing; an empty one says so", () => {
    render({ libraryId: 1, path: "Props" }, []);
    expect(document.body.textContent).not.toContain("Nothing matches");
    unmount(app!);
    app = null;
    document.body.innerHTML = "";
    render({ libraryId: 1, path: "Props/Small" }, []);
    expect(document.body.textContent).toContain("Nothing matches");
  });

  it("Backspace is up one level — never in a text field", () => {
    const { onup } = render({ libraryId: 1, path: "Props" }, ASSETS.slice(0, 2) as AssetSummary[]);
    const detach = keymap.attach();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Backspace", bubbles: true, cancelable: true }));
    expect(onup).toHaveBeenCalledTimes(1);
    const field = document.createElement("input");
    document.body.append(field);
    field.focus();
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Backspace", bubbles: true, cancelable: true }));
    expect(onup).toHaveBeenCalledTimes(1);
    detach();
  });
});

// The fold itself is a container query on the view (< 900 px of its own width: DESIGN-GUIDELINES
// §4's ladder), which this DOM does not lay out; the app gate measures it in a narrow window. Here:
// the toggle's behaviour, which holds at any width.
describe("LibraryScreen — the Folders tree folds behind a toggle in a narrow view (bug sweep 1, item 5)", () => {
  const toggle = () => document.querySelector<HTMLButtonElement>("[data-folder-tree-toggle]")!;
  const pane = () => document.querySelector<HTMLElement>("[data-folder-tree-pane]")!;

  it("the toggle opens the tree over the folder with focus in it; Escape folds it and focus goes back", async () => {
    render({ libraryId: 1, path: "Props" }, ASSETS.slice(0, 2) as AssetSummary[]);
    expect(toggle().getAttribute("aria-expanded")).toBe("false");
    expect(toggle().getAttribute("aria-controls")).toBe(pane().id);
    toggle().click();
    flushSync();
    await tick();
    expect(toggle().getAttribute("aria-expanded")).toBe("true");
    expect(pane().dataset.open).toBe("true");
    expect(document.activeElement?.getAttribute("role")).toBe("treeitem");
    expect(document.activeElement?.getAttribute("data-key")).toBe("1:Props");
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();
    expect(toggle().getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(toggle());
  });

  it("choosing a folder in the opened tree goes there and folds it; a press on the folder folds it too", () => {
    const { onfolder } = render({ libraryId: 1, path: "Props" }, ASSETS.slice(0, 2) as AssetSummary[]);
    toggle().click();
    flushSync();
    document.querySelector<HTMLElement>('[role="treeitem"][data-key="1:Props/Big"]')!.click();
    flushSync();
    expect(onfolder).toHaveBeenCalledWith({ libraryId: 1, path: "Props/Big" });
    expect(toggle().getAttribute("aria-expanded")).toBe("false");
    toggle().click();
    flushSync();
    document.querySelector<HTMLElement>("[data-folder-crumbs]")!.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    flushSync();
    expect(toggle().getAttribute("aria-expanded")).toBe("false");
  });
});
