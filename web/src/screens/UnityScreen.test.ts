import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import { UNITY_ROWS } from "../fixtures/library";
import UnityScreen from "./UnityScreen.svelte";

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

function render(props: Record<string, unknown> = {}) {
  const handlers = { onadd: vi.fn(), onopen: vi.fn(), onsync: vi.fn(), onsynccache: vi.fn(), oncheck: vi.fn(), onusecache: vi.fn(), onretry: vi.fn() };
  app = mount(UnityScreen, { target: root, props: { packages: UNITY_ROWS, candidates: [], ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="unity"]')!;
const buttons = () => [...screen().querySelectorAll<HTMLButtonElement>("button")];

describe("Unity Assets", () => {
  it("a card per pack, its controls tab stops in reading order; a waiting ↻ Sync says why in words", () => {
    render({ syncBlocked: "no operation re-reads one pack yet" });
    expect([...screen().querySelectorAll("article")].map((a) => a.getAttribute("aria-label"))).toEqual(["POLYGON - City Pack", "GDC Game Audio Bundle"]);
    const first = screen().querySelector("article")!;
    expect([...first.querySelectorAll<HTMLButtonElement>("button")].map((b) => [b.textContent?.trim(), b.disabled])).toEqual([
      ["↻ Sync", true],
      ["Open →", false],
    ]);
    expect(screen().querySelector("[data-sync-blocked]")!.textContent).toContain("no operation re-reads one pack yet");
    expect(first.textContent).toContain("3D Models");
  });

  it("Open → and Add name what they act on", () => {
    const h = render();
    screen().querySelector<HTMLButtonElement>('[aria-label="Open POLYGON - City Pack"]')!.click();
    expect(h.onopen).toHaveBeenCalledWith(expect.objectContaining({ id: 101 }));
    buttons().find((b) => b.textContent?.includes("Add Unity packages"))!.click();
    expect(h.onadd).toHaveBeenCalled();
  });

  it("a cache not yet a library is offered as one; none found is said", () => {
    const h = render({ candidates: [{ path: "C:/Cache", packs: 4 }] });
    expect(screen().textContent).toContain("A cache that is not a library yet C:/Cache 4 packs found");
    buttons().find((b) => b.textContent?.trim() === "Use as a library")!.click();
    expect(h.onusecache).toHaveBeenCalledWith({ path: "C:/Cache", packs: 4 });
    if (app) unmount(app);
    render({ candidates: [] });
    expect(screen().textContent).toContain("No Asset Store cache was found");
  });

  it("empty: says so and offers the way to add; loading and failure are their own states", () => {
    const h = render({ packages: [] });
    expect(screen().textContent).toContain("No Unity packages imported yet.");
    buttons().filter((b) => b.textContent?.includes("Add Unity packages"))[1].click();
    expect(h.onadd).toHaveBeenCalled();
    if (app) unmount(app);
    render({ packages: [], loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    if (app) unmount(app);
    const f = render({ packages: [], failure: "The catalog could not be read." });
    buttons().find((b) => b.textContent?.includes("Try again"))!.click();
    expect(f.onretry).toHaveBeenCalled();
  });
});
