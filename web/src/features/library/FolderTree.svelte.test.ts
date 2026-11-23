// Runes are allowed here (the file name carries .svelte): the tree's rows change under a test.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FolderNode, LibraryFolders } from "../../api/generated";
import { placeKey, treeRows, type FolderPlace, type Levels } from "./folders";
import FolderTree from "./FolderTree.svelte";

let app: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const node = (library_id: number, path: string, recursive: number, has_children = false, name = path.split("/").at(-1) || `Lib ${library_id}`): FolderNode => ({ library_id, path, name, direct: 0, recursive, has_children });
const answer = (folders: FolderNode[], total = folders.length, next_offset: number | null = null): LibraryFolders => ({ library_id: null, path: "", direct: 0, recursive: 0, folders, total, next_offset });

const LEVELS: Levels = new Map([
  ["top", [answer([node(1, "", 40, true, "Synty"), node(2, "", 3, false, "Kenney")])]],
  ["1:", [answer([node(1, "Env", 10), node(1, "Props", 25, true)], 202, 2)]],
  ["1:Props", [answer([node(1, "Props/Small", 4)])]],
]);

function render(open: string[], current = "1:Env") {
  const expanded = new Set(open);
  const props = $state({ rows: treeRows(LEVELS, expanded), current });
  const chosen: FolderPlace[] = [];
  const toggled: [string, boolean][] = [];
  const more = vi.fn();
  app = mount(FolderTree, {
    target: document.body,
    props: {
      get rows() {
        return props.rows;
      },
      get current() {
        return props.current;
      },
      onchoose: (p: FolderPlace) => chosen.push(p),
      ontoggle: (key: string, on: boolean) => {
        toggled.push([key, on]);
        if (on) expanded.add(key);
        else expanded.delete(key);
        props.rows = treeRows(LEVELS, expanded);
      },
      onmore: more,
    },
  });
  flushSync();
  return { props, chosen, toggled, more };
}

const items = () => [...document.querySelectorAll<HTMLElement>('[role="treeitem"]')];
const item = (key: string) => items().find((el) => el.dataset.key === key)!;
const focused = () => (document.activeElement as HTMLElement | null)?.dataset.key;
async function press(key: string) {
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  flushSync();
  await tick();
}

describe("FolderTree — an ARIA tree (APG tree pattern)", () => {
  it("states each item's level, place in its level, whole level size and open state", () => {
    render(["1:", "1:Props"]);
    expect(document.querySelector('[role="tree"]')?.getAttribute("aria-label")).toBe("Folders");
    const facts = items().map((el) => [el.dataset.key, el.getAttribute("aria-level"), el.getAttribute("aria-posinset"), el.getAttribute("aria-setsize"), el.getAttribute("aria-expanded")]);
    expect(facts).toEqual([
      ["1:", "1", "1", "2", "true"],
      ["1:Env", "2", "1", "202", null],
      ["1:Props", "2", "2", "202", "true"],
      ["1:Props/Small", "3", "1", "1", null],
      ["1:#more", "2", "3", "202", null],
      ["2:", "1", "2", "2", null],
    ]);
    expect(item("1:Env").getAttribute("aria-selected")).toBe("true");
    expect(item("1:#more").textContent).toContain("Show 200 more…");
  });

  it("is one tab stop: the chosen folder, then wherever focus last was", async () => {
    render(["1:"]);
    const stops = () => items().filter((el) => el.tabIndex === 0).map((el) => el.dataset.key);
    expect(stops()).toEqual(["1:Env"]);
    item("1:Env").focus();
    await press("ArrowDown");
    expect(focused()).toBe("1:Props");
    expect(stops()).toEqual(["1:Props"]);
  });

  it("→ opens a folder and steps into it; ← closes it and steps out; Enter chooses", async () => {
    const { toggled, chosen } = render(["1:"]);
    item("1:Props").focus();
    await press("ArrowRight");
    expect(toggled).toEqual([["1:Props", true]]);
    expect(focused()).toBe("1:Props");
    await press("ArrowRight");
    expect(focused()).toBe("1:Props/Small");
    await press("ArrowLeft");
    expect(focused()).toBe("1:Props");
    await press("ArrowLeft");
    expect(toggled.at(-1)).toEqual(["1:Props", false]);
    expect(item("1:Props/Small")).toBeUndefined();
    await press("Enter");
    expect(chosen).toEqual([{ libraryId: 1, path: "Props" }]);
    await press("Home");
    expect(focused()).toBe("1:");
    await press("End");
    expect(focused()).toBe("2:");
    await press("s");
    expect(focused()).toBe("1:");
    await press(" ");
    expect(chosen.at(-1)).toEqual({ libraryId: 1, path: "" });
  });

  it("the level's rest is one more item: choosing it asks for the next page and keeps focus on the list", async () => {
    const { more } = render(["1:"]);
    item("1:#more").focus();
    await press("Enter");
    expect(more).toHaveBeenCalledWith("1:");
    expect(focused()).toBe("1:Props");
  });

  it("a click chooses; the chevron only opens and closes", () => {
    const { toggled, chosen } = render([]);
    item("1:").querySelector<HTMLElement>(".chevron")!.click();
    expect(toggled).toEqual([["1:", true]]);
    expect(chosen).toEqual([]);
    item("2:").click();
    expect(chosen).toEqual([{ libraryId: 2, path: "" }]);
    expect(placeKey(chosen[0])).toBe("2:");
  });
});
