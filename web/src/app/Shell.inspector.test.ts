// The inspector's column in the frame (UI-SPEC §13): the edge tab while nothing is selected, and
// the open panel's resize handle. Mounted as the Library specimen, which owns the selection the
// way the app will; jsdom lays nothing out, so widths are read from what the frame asks for.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import LibrarySpecimen from "../gallery/LibrarySpecimen.svelte";
import { keymap } from "./keymap.svelte";
import { resetOverlays, setAppRoot } from "./overlay";

const KEY = "lodestash.inspector.width";
let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let root: HTMLElement;

beforeEach(() => {
  localStorage.clear();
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
  vi.restoreAllMocks();
  document.body.innerHTML = "";
});

function render(props: Record<string, unknown> = {}) {
  app = mount(LibrarySpecimen, { target: root, props });
  flushSync();
}

function remount(props: Record<string, unknown> = {}) {
  if (app) unmount(app);
  render(props);
}

const column = () => document.querySelector<HTMLElement>(".inspector")!;
const width = () => column().style.getPropertyValue("--inspector-open-w");
const handle = () => document.querySelector<HTMLElement>('[role="separator"]');
const edgeTab = () => document.querySelector<HTMLButtonElement>('[data-anchor="inspector.tab"]');
const panel = () => document.querySelector<HTMLElement>('aside[aria-label="Inspector"]');

function key(k: string) {
  handle()!.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  flushSync();
}

function pointer(type: string, clientX: number) {
  handle()!.dispatchEvent(new MouseEvent(type, { clientX, button: 0, bubbles: true, cancelable: true }));
  flushSync();
}

describe("the inspector's edge tab", () => {
  it("stands in the column while nothing is selected, with nothing to reopen", () => {
    render();
    expect(panel()).toBeNull();
    expect(handle()).toBeNull();
    expect(edgeTab()!.textContent).toContain("INSPECTOR");
    expect(edgeTab()!.disabled).toBe(true);
    expect(edgeTab()!.title).toBe("Inspector — select an asset to open it");
    expect(width()).toBe("");
  });

  it("reopens the panel on the asset it last described", () => {
    render({ select: 1 });
    expect(edgeTab()).toBeNull();
    expect(panel()!.textContent).toContain("Beaver_LowPoly");
    document.querySelector<HTMLButtonElement>('[aria-label="Close inspector"]')!.click();
    flushSync();
    expect(panel()).toBeNull();
    expect(edgeTab()!.disabled).toBe(false);
    expect(edgeTab()!.title).toBe("Reopen the inspector — Beaver_LowPoly");
    edgeTab()!.click();
    flushSync();
    expect(panel()!.textContent).toContain("Beaver_LowPoly");
  });
});

describe("resizing the inspector", () => {
  it("opens at the default 300 px, and says so", () => {
    render({ select: 1 });
    expect(width()).toBe("300px");
    expect(handle()!.getAttribute("aria-valuenow")).toBe("300");
    expect(handle()!.getAttribute("aria-valuemin")).toBe("260");
    expect(handle()!.getAttribute("aria-valuemax")).toBe("520");
    expect(handle()!.getAttribute("aria-orientation")).toBe("vertical");
    expect(handle()!.tabIndex).toBe(0);
  });

  it("← widens and → narrows by 16 px on the focused handle, and stops at the clamps", () => {
    render({ select: 1 });
    key("ArrowLeft");
    expect(width()).toBe("316px");
    key("ArrowRight");
    key("ArrowRight");
    expect(width()).toBe("284px");
    for (let i = 0; i < 5; i++) key("ArrowRight");
    expect(width()).toBe("260px");
    for (let i = 0; i < 40; i++) key("ArrowLeft");
    expect(width()).toBe("520px");
    expect(handle()!.getAttribute("aria-valuenow")).toBe("520");
  });

  it("Home and End go to the widest and the narrowest", () => {
    render({ select: 1 });
    key("Home");
    expect(width()).toBe("520px");
    key("End");
    expect(width()).toBe("260px");
  });

  it("follows the pointer by its left edge, clamped, until the button is let go", () => {
    render({ select: 1 });
    pointer("pointerdown", 1000);
    pointer("pointermove", 940); // 60 px to the left: wider
    expect(width()).toBe("360px");
    pointer("pointermove", 400);
    expect(width()).toBe("520px");
    pointer("pointermove", 1300);
    expect(width()).toBe("260px");
    pointer("pointermove", 1020);
    pointer("pointerup", 1020);
    expect(width()).toBe("280px");
    pointer("pointermove", 800); // not dragging any more
    expect(width()).toBe("280px");
  });

  it("double-click returns to 300 px", () => {
    render({ select: 1 });
    key("Home");
    handle()!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    flushSync();
    expect(width()).toBe("300px");
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("is remembered: the next start opens at the width it was left at", () => {
    render({ select: 1 });
    key("ArrowLeft");
    key("ArrowLeft");
    expect(localStorage.getItem(KEY)).toBe("332");
    remount({ select: 1 });
    expect(width()).toBe("332px");
  });

  it("keeps its width across closing and reopening the panel", () => {
    render({ select: 1 });
    key("End");
    document.querySelector<HTMLButtonElement>('[aria-label="Close inspector"]')!.click();
    flushSync();
    edgeTab()!.click();
    flushSync();
    expect(width()).toBe("260px");
  });

  it("works where storage is refused: the width simply lasts for the visit", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("SecurityError");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("QuotaExceededError");
    });
    render({ select: 1 });
    expect(width()).toBe("300px");
    key("ArrowLeft");
    expect(width()).toBe("316px");
  });
});
