import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import type { AssetIntent } from "../features/asset/actions";
import type { AssetSummary } from "../features/asset/model";
import { ASSETS, PROJECT, SIZE_THRESHOLDS, TRAITS } from "../fixtures/library";
import { Selection } from "../state/selection.svelte";
import FavoritesScreen from "./FavoritesScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let root: HTMLElement;

beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
  root = document.createElement("div");
  document.body.appendChild(root);
  setAppRoot(root);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach();
  setAppRoot(null);
  resetOverlays();
  document.body.innerHTML = "";
});

const starred = (ASSETS.slice(0, 3) as AssetSummary[]).map((a) => ({ ...a, favorite: true }));

function render(props: Record<string, unknown> = {}) {
  const intents: AssetIntent[] = [];
  const onbrowse = vi.fn();
  const selection = new Selection();
  app = mount(FavoritesScreen, {
    target: root,
    props: { assets: starred, starred: starred.length, selection, project: PROJECT, traits: TRAITS, thresholds: SIZE_THRESHOLDS, onintent: (i: AssetIntent) => intents.push(i), onbrowse, ...props },
  });
  flushSync();
  return { intents, onbrowse, selection };
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="favorites"]')!;
const cells = () => [...screen().querySelectorAll<HTMLElement>('[role="gridcell"]')];
const press = (key: string) => {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  flushSync();
};

describe("FavoritesScreen", () => {
  it("is headed ★ Favorites with what it is for and how many are starred — and has no toolbar to filter by", () => {
    render();
    expect(screen().getAttribute("aria-label")).toBe("Favorites");
    expect(screen().querySelector("h1")?.textContent?.trim()).toBe("Favorites");
    expect(screen().querySelector(".subtitle")?.textContent).toContain("Assets you've starred");
    expect(screen().querySelector('[data-anchor="favorites.count"]')?.textContent?.replace(/\s+/g, " ").trim()).toBe("3 starred");
    expect(screen().querySelector('[data-anchor="library.toolbar"]')).toBeNull();
    expect(screen().querySelector('[data-anchor="library.sort"]')).toBeNull();
  });

  it("draws the Library's cards: one tab stop, and a card's ★ asks to unstar that card", () => {
    const { intents } = render();
    expect(cells().map((c) => c.querySelector(".open")?.textContent)).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]);
    expect(cells().filter((c) => c.tabIndex === 0)).toHaveLength(1);
    cells()[1].querySelector<HTMLButtonElement>('button[aria-label="Remove from Favorites"]')!.click();
    expect(intents.map((i) => [i.action, i.ids, i.on])).toEqual([["favorite", [2], false]]);
  });

  it("F toggles the lead, as in the Library", () => {
    const { intents, selection } = render();
    selection.moveTo(3);
    flushSync();
    press("f");
    expect(intents.map((i) => [i.action, i.ids, i.on])).toEqual([["favorite", [3], false]]);
  });

  it("with nothing starred it says where the ☆ is and offers the Library — not 'Nothing matches'", () => {
    const { onbrowse } = render({ assets: [], starred: 0 });
    expect(screen().textContent).toContain("Nothing starred yet");
    expect(screen().textContent).toContain("Hover any asset and tap the ☆ to keep it here.");
    expect(screen().textContent).not.toContain("Nothing matches");
    expect(screen().querySelector('[data-anchor="favorites.count"]')?.textContent?.replace(/\s+/g, " ").trim()).toBe("0 starred");
    [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Browse Library →")!.click();
    expect(onbrowse).toHaveBeenCalledTimes(1);
  });

  it("loading and failure are said, under the same head — never as an empty Favorites", () => {
    render({ assets: [], starred: 0, loading: true });
    expect(screen().querySelector('[role="status"]')).not.toBeNull();
    expect(screen().textContent).not.toContain("Nothing starred yet");
    unmount(app!);
    const onretry = vi.fn();
    render({ assets: [], starred: 0, failure: "The library file is busy.", onretry });
    expect(screen().textContent).toContain("The library file is busy.");
    expect(screen().textContent).not.toContain("Nothing starred yet");
    [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Try again")!.click();
    expect(onretry).toHaveBeenCalledTimes(1);
    expect(screen().querySelector("h1")?.textContent?.trim()).toBe("Favorites");
  });

  it("pages only past one page", () => {
    render({ pager: { page: 1, pages: 1, perPage: 50 } });
    expect(screen().querySelector("[data-pager-page]")).toBeNull();
    unmount(app!);
    render({ pager: { page: 1, pages: 2, perPage: 2 } });
    expect(screen().querySelector("[data-pager-page]")?.textContent?.trim()).toBe("Page 1 / 2");
  });
});
