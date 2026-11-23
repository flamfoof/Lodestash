// The list view is virtualised (UI-SPEC §2 item 5): it draws the rows in view and keeps the
// keyboard's place and the grid's semantics. Measured on a 10,000-row page — twenty times the
// largest page the pager asks for — in jsdom, which has no layout: the scroller's height and the
// list's place in it are given here, as a browser would report them.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ASSETS } from "../../fixtures/library";
import { Selection } from "../../state/selection.svelte";
import { listWindow, OVERSCAN, UNMEASURED_ROWS } from "./grid";
import type { AssetSummary } from "./model";
import ScrollHarness from "./test/ScrollHarness.svelte";

const ROWS = 10_000;
const VIEW = 600;
const ROW = 38;

const many: AssetSummary[] = Array.from({ length: ROWS }, (_, i) => ({ ...ASSETS[i % ASSETS.length], id: i + 1, name: `Asset_${String(i + 1).padStart(5, "0")}` }));

let app: ReturnType<typeof mount> | null = null;
let restore: (() => void)[] = [];
let scrolled = 0;

/** Give every HTMLElement `name` as `get` says, until the test ends. */
function stub(name: "clientHeight" | "scrollTop", get: (el: HTMLElement) => number) {
  const own = Object.getOwnPropertyDescriptor(HTMLElement.prototype, name);
  Object.defineProperty(HTMLElement.prototype, name, {
    configurable: true,
    get(this: HTMLElement) {
      return get(this);
    },
    set() {},
  });
  restore.push(() => (own ? Object.defineProperty(HTMLElement.prototype, name, own) : delete (HTMLElement.prototype as unknown as Record<string, unknown>)[name]));
}

beforeEach(() => {
  scrolled = 0;
  restore = [];
  const scroller = (el: HTMLElement) => el.dataset.scroller !== undefined;
  stub("clientHeight", (el) => (scroller(el) ? VIEW : 0));
  stub("scrollTop", (el) => (scroller(el) ? scrolled : 0));
  const rect = Element.prototype.getBoundingClientRect;
  // The list starts at the top of its scroller and moves up as it scrolls.
  Element.prototype.getBoundingClientRect = function (this: Element) {
    const y = this.getAttribute("role") === "grid" ? -scrolled : 0;
    return { x: 0, y, top: y, left: 0, right: 0, bottom: y, width: 0, height: 0, toJSON: () => ({}) } as DOMRect;
  };
  restore.push(() => (Element.prototype.getBoundingClientRect = rect));
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
  for (const r of restore) r();
});

function render() {
  const selection = new Selection();
  const started = performance.now();
  app = mount(ScrollHarness, { target: document.body, props: { assets: many, selection } });
  flushSync();
  return { selection, mountMs: performance.now() - started };
}

const grid = () => document.querySelector<HTMLElement>('[role="grid"]')!;
const drawn = () => [...grid().querySelectorAll<HTMLElement>('[role="gridcell"]')];
const ids = () => drawn().map((el) => Number(el.dataset.id));
const scrollTo = (px: number) => {
  scrolled = px;
  document.querySelector("[data-scroller]")!.dispatchEvent(new Event("scroll"));
  flushSync();
};
async function press(key: string, init: KeyboardEventInit = {}) {
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
  flushSync();
  await tick();
}

describe("listWindow", () => {
  it("is the rows in view, widened by the overscan, held to the list", () => {
    expect(listWindow(0, VIEW, ROW, ROWS)).toEqual([0, Math.ceil(VIEW / ROW) + OVERSCAN]);
    expect(listWindow(5000 * ROW, VIEW, ROW, ROWS)).toEqual([5000 - OVERSCAN, 5000 + Math.ceil(VIEW / ROW) + OVERSCAN]);
    expect(listWindow(ROWS * ROW, VIEW, ROW, ROWS)).toEqual([ROWS - OVERSCAN, ROWS]);
    expect(listWindow(-200, VIEW, ROW, 3)).toEqual([0, 3]);
    expect(listWindow(0, 0, ROW, ROWS)).toEqual([0, UNMEASURED_ROWS]);
    expect(listWindow(0, VIEW, ROW, 0)).toEqual([0, 0]);
  });
});

describe("AssetGrid as a list — virtualised", () => {
  it("draws the rows in view of a 10,000-row page, and says the page's length", () => {
    const { mountMs } = render();
    expect(drawn().length).toBe(Math.ceil(VIEW / ROW) + OVERSCAN);
    expect(grid().getAttribute("aria-rowcount")).toBe(String(ROWS));
    expect(drawn()[0].getAttribute("aria-rowindex")).toBe("1");
    // The frame is every row tall, so the scrollbar is the whole page's.
    expect(grid().querySelector<HTMLElement>('[role="row"]')!.style.height).toBe(`${ROWS * ROW}px`);
    expect(drawn()[5].style.top).toBe(`${5 * ROW}px`);
    console.info(`[measure] list of ${ROWS} rows: ${drawn().length} drawn, mounted in ${mountMs.toFixed(1)} ms`);
    expect(mountMs).toBeLessThan(1000);
  });

  const stats = (times: number[]) => {
    const sorted = [...times].sort((a, b) => a - b);
    return { median: sorted[sorted.length >> 1], worst: sorted[sorted.length - 1] };
  };

  it("a scroll draws the rows it uncovers, in a frame's time — and a jump across the page redraws one window", () => {
    render();
    // A wheel or a drag: two rows at a time, as a scroll event reports it.
    const steps: number[] = [];
    for (let k = 1; k <= 120; k++) {
      const at = performance.now();
      scrollTo(k * 2 * ROW);
      steps.push(performance.now() - at);
    }
    // The scrollbar thumb dragged far: every row drawn is a new one.
    const jumps: number[] = [];
    for (let k = 1; k <= 20; k++) {
      const at = performance.now();
      scrollTo(k * 487 * ROW);
      jumps.push(performance.now() - at);
    }
    const row = 20 * 487;
    expect(ids()).toContain(row + 1);
    const cell = drawn().find((el) => Number(el.dataset.id) === row + 1)!;
    expect([cell.getAttribute("aria-rowindex"), cell.style.top]).toEqual([String(row + 1), `${row * ROW}px`]);
    expect(drawn().length).toBeLessThanOrEqual(Math.ceil(VIEW / ROW) + 1 + 2 * OVERSCAN + 1);
    const step = stats(steps);
    const jump = stats(jumps);
    console.info(
      `[measure] ${ROWS}-row list, ${drawn().length} rows drawn — a 2-row scroll: median ${step.median.toFixed(2)} ms, worst ${step.worst.toFixed(2)} ms; ` +
        `a jump that redraws the window: median ${jump.median.toFixed(1)} ms, worst ${jump.worst.toFixed(1)} ms`,
    );
    // A frame is 16.7 ms. jsdom builds a row's DOM in about 5 ms — far slower than a browser — so
    // these are this harness's ceilings (two frames for a scroll step), not the browser's numbers;
    // what they hold is that an update costs the rows it draws, never the page's 10,000.
    expect(step.median).toBeLessThan(2 * 16.7);
    expect(jump.median).toBeLessThan(250);
  });

  it("the keyboard keeps its place: End and Home reach rows that were not drawn, and focus follows", async () => {
    const { selection } = render();
    drawn()[0].focus();
    await press("End");
    expect(selection.lead).toBe(ROWS);
    expect(Number((document.activeElement as HTMLElement).dataset.id)).toBe(ROWS);
    expect((document.activeElement as HTMLElement).getAttribute("aria-rowindex")).toBe(String(ROWS));
    await press("ArrowUp");
    expect([selection.lead, Number((document.activeElement as HTMLElement).dataset.id)]).toEqual([ROWS - 1, ROWS - 1]);
    await press("Home");
    expect([selection.lead, Number((document.activeElement as HTMLElement).dataset.id)]).toEqual([1, 1]);
    await press("End", { shiftKey: true });
    expect(selection.picks.size).toBe(ROWS);
  });

  it("the row focus is on is kept while the list scrolls away from it, and is the one tab stop", () => {
    render();
    drawn()[2].focus();
    scrollTo(7000 * ROW);
    expect(ids()).toContain(3);
    expect(Number((document.activeElement as HTMLElement).dataset.id)).toBe(3);
    const stops = drawn().filter((el) => el.tabIndex === 0).map((el) => Number(el.dataset.id));
    expect(stops).toEqual([3]);
  });

  it("Ctrl+A picks the whole page, drawn or not", async () => {
    const { selection } = render();
    drawn()[0].focus();
    await press("a", { ctrlKey: true });
    expect(selection.picks.size).toBe(ROWS);
  });
});
