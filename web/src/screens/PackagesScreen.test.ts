import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import { PACKAGE_ROWS } from "../fixtures/library";
import PackagesScreen from "./PackagesScreen.svelte";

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
  const handlers = { onstats: vi.fn(), onbrowse: vi.fn(), onretry: vi.fn(), onunity: vi.fn(), onretarget: vi.fn(), onextract: vi.fn() };
  app = mount(PackagesScreen, { target: root, props: { packages: PACKAGE_ROWS, ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="packages"]')!;
const lines = () => [...screen().querySelectorAll<HTMLElement>("li[data-pack]")];

describe("Packages", () => {
  it("draws a card per publisher and a line per pack: name, unid, count, size, Stats, Browse", () => {
    render();
    expect([...screen().querySelectorAll("section[aria-label]")].map((s) => s.getAttribute("aria-label"))).toEqual(["Synty", "Human3", "Asset Store", "Humble"]);
    expect(lines()).toHaveLength(8);
    const city = lines().find((l) => l.textContent?.includes("POLYGON City"))!;
    expect(city.textContent).toMatch(/POLYGON City\s*2 unid/);
    expect(lines()[0].querySelector(".name")?.textContent).toBe("Forest Pack");
    expect(lines()[0].querySelectorAll(".figure")[0].textContent).toBe("3");
  });

  it("every control of a line is a tab stop, in reading order", () => {
    render({ packages: [{ ...PACKAGE_ROWS[0], archive_present: false }] });
    const stops = [...lines()[0].querySelectorAll<HTMLButtonElement>("button")].map((b) => [b.textContent?.trim(), b.tabIndex]);
    expect(stops).toEqual([
      ["Retarget…", 0],
      ["◉ Stats", 0],
      ["Browse →", 0],
    ]);
  });

  it("Stats and Browse name their pack", () => {
    const h = render();
    lines()[0].querySelector<HTMLButtonElement>('[aria-label="Stats of Forest Pack"]')!.click();
    lines()[0].querySelector<HTMLButtonElement>('[aria-label="Browse Forest Pack"]')!.click();
    expect(h.onstats).toHaveBeenCalledWith(expect.objectContaining({ id: 1 }));
    expect(h.onbrowse).toHaveBeenCalledWith(expect.objectContaining({ id: 1 }));
  });

  it("empty: says where packs come from, with the way there", () => {
    const h = render({ packages: [] });
    expect(screen().textContent).toContain("No packs yet");
    [...screen().querySelectorAll("button")].find((b) => b.textContent?.includes("Unity Assets"))!.click();
    expect(h.onunity).toHaveBeenCalled();
  });

  it("loading is a spinner; a failure says why and offers Retry", () => {
    render({ packages: [], loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    expect(screen().querySelector('[role="status"], .spinner, svg')).not.toBeNull();
    if (app) unmount(app);
    const h = render({ packages: [], failure: "The catalog could not be read." });
    expect(screen().textContent).toContain("The catalog could not be read.");
    [...screen().querySelectorAll("button")].find((b) => b.textContent?.includes("Try again"))!.click();
    expect(h.onretry).toHaveBeenCalled();
  });
});
