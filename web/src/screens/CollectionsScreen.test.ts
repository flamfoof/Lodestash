import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CollectionCard } from "../api/generated";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import CollectionsScreen from "./CollectionsScreen.svelte";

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

const COLLECTIONS: CollectionCard[] = [
  {
    id: 1,
    name: "Dungeon tileset picks",
    is_staging: false,
    asset_count: 3,
    preview: [
      { id: 2, name: "Rock_Mossy_03", media_type: "model_3d", preview_url: "/v1/assets/2/thumb" },
      { id: 3, name: "Sword_Iron_02", media_type: "model_3d", preview_url: null },
    ],
  },
  { id: 2, name: "Forest ambience", is_staging: false, asset_count: 1, preview: [{ id: 10, name: "ambience_cave_loop", media_type: "audio", preview_url: null }] },
];

function render(props: Record<string, unknown> = {}) {
  const handlers = { oncreate: vi.fn(() => true), onrename: vi.fn(), ondelete: vi.fn(), onbrowse: vi.fn(), onretry: vi.fn() };
  app = mount(CollectionsScreen, { target: root, props: { collections: COLLECTIONS, ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="collections"]')!;
const cards = () => [...screen().querySelectorAll<HTMLElement>("article")];
const field = () => screen().querySelector<HTMLInputElement>('[data-anchor="collections.name"]')!;
const createButton = () => screen().querySelector<HTMLButtonElement>('[data-anchor="collections.create"]')!;
const type = (text: string) => {
  field().value = text;
  field().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
};
const settle = async () => {
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
};

describe("CollectionsScreen", () => {
  it("draws a card per collection: name, count, and its first members — a picture, or the type's mark where there is none", () => {
    render();
    expect(cards().map((c) => c.getAttribute("aria-label"))).toEqual(["Dungeon tileset picks", "Forest ambience"]);
    expect(cards().map((c) => c.querySelector(".count")?.textContent)).toEqual(["3 assets", "1 asset"]);
    const tiles = [...cards()[0].querySelectorAll<HTMLElement>(".tile")];
    expect(tiles.map((t) => [t.title, t.querySelector("img")?.getAttribute("src") ?? null])).toEqual([
      ["Rock_Mossy_03", "/v1/assets/2/thumb"],
      ["Sword_Iron_02", null],
    ]);
    expect(cards()[1].querySelector(".tile.sound [role='img']")?.getAttribute("aria-label")).toBe("ambience_cave_loop");
  });

  it("creates with Enter or the button, trimmed; clears the field once the collection is made; offers nothing for a blank name", async () => {
    const { oncreate } = render();
    expect(createButton().disabled).toBe(true);
    type("   ");
    expect(createButton().disabled).toBe(true);
    type("  Boss fight props ");
    field().form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await settle();
    expect(oncreate.mock.calls).toEqual([["Boss fight props"]]);
    expect(field().value).toBe("");
  });

  it("a refused name stays in the field, with the app's sentence under it and tied to it", async () => {
    const oncreate = vi.fn(() => false);
    render({ oncreate, createError: 'a collection is already called "forest ambience"' });
    type("forest ambience");
    createButton().click();
    await settle();
    expect(field().value).toBe("forest ambience");
    const error = screen().querySelector("#collection-create-error")!;
    expect(error.getAttribute("role")).toBe("alert");
    expect(error.textContent).toContain("already called");
    expect([field().getAttribute("aria-invalid"), field().getAttribute("aria-describedby")]).toEqual(["true", "collection-create-error"]);
  });

  it("the name is renamed in place: F2 opens the field with the name, Enter reports what was typed, Escape reports nothing", () => {
    const { onrename } = render();
    const name = () => cards()[0].querySelector<HTMLButtonElement>("button.name")!;
    name().dispatchEvent(new KeyboardEvent("keydown", { key: "F2", bubbles: true }));
    flushSync();
    const edit = () => cards()[0].querySelector<HTMLInputElement>("input.edit")!;
    expect(edit().value).toBe("Dungeon tileset picks");
    edit().value = "  Dungeon kit ";
    edit().dispatchEvent(new Event("input", { bubbles: true }));
    edit().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    flushSync();
    expect(onrename.mock.calls.map(([c, n]) => [(c as CollectionCard).id, n])).toEqual([[1, "Dungeon kit"]]);
    expect(cards()[0].querySelector("input.edit")).toBeNull();
    name().click();
    flushSync();
    edit().value = "nonsense";
    edit().dispatchEvent(new Event("input", { bubbles: true }));
    edit().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();
    expect(onrename).toHaveBeenCalledTimes(1);
    expect(name().textContent).toBe("Dungeon tileset picks"); // what is drawn is the prop, never the draft
  });

  it("a refused rename is said on its card", () => {
    render({ renameErrors: { 2: 'a collection is already called "dungeon tileset picks"' } });
    expect(cards()[1].querySelector('[role="alert"]')?.textContent).toContain("already called");
    expect(cards()[0].querySelector('[role="alert"]')).toBeNull();
  });

  it("Browse names its collection and asks for it; ✕ asks first, says the assets stay, and deletes only on the answer", () => {
    const { onbrowse, ondelete } = render();
    cards()[0].querySelector<HTMLButtonElement>('button[aria-label="Browse Dungeon tileset picks"]')!.click();
    expect(onbrowse.mock.calls.map(([c]) => (c as CollectionCard).id)).toEqual([1]);
    cards()[0].querySelector<HTMLButtonElement>('button[aria-label="Delete Dungeon tileset picks"]')!.click();
    flushSync();
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect(dialog.textContent).toContain("Delete »Dungeon tileset picks«?");
    expect(dialog.textContent).toContain("the 3 assets in it stay in your library, untouched");
    expect(ondelete).not.toHaveBeenCalled();
    expect(document.activeElement?.textContent?.trim()).toBe("Cancel"); // the safe answer has focus
    [...dialog.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Delete collection")!.click();
    flushSync();
    expect(ondelete.mock.calls.map(([c]) => (c as CollectionCard).id)).toEqual([1]);
  });

  it("empty, loading and failure are said under the same head, with the create still there", () => {
    render({ collections: [] });
    expect(screen().textContent).toContain("No collections yet");
    expect(field()).not.toBeNull();
    unmount(app!);
    render({ collections: [], loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    expect(screen().textContent).not.toContain("No collections yet");
    unmount(app!);
    const { onretry } = render({ collections: [], failure: "The library file is busy." });
    expect(screen().textContent).toContain("The collections could not be listed");
    expect(screen().textContent).toContain("The library file is busy.");
    [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Try again")!.click();
    expect(onretry).toHaveBeenCalledTimes(1);
  });
});
