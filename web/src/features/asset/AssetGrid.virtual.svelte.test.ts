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

const page = (rows: number): AssetSummary[] => Array.from({ length: rows }, (_, i) => ({ ...ASSETS[i % ASSETS.length], id: i + 1, name: `Asset_${String(i + 1).padStart(5, "0")}` }));
const many = page(ROWS);
/** The calibration page: the same window of rows drawn, a twentieth of the page behind it. */
const SMALL = 500;
const few = page(SMALL);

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

function render(assets: AssetSummary[] = many) {
  if (app) unmount(app);
  document.body.innerHTML = "";
  scrolled = 0;
  const selection = new Selection();
  const started = performance.now();
  app = mount(ScrollHarness, { target: document.body, props: { assets, selection } });
  flushSync();
  return { selection, mountMs: performance.now() - started };
}

/**
 * Rows the list built while `act` ran — the work an update did, counted, not timed. Removed rows
 * are not counted: a row leaving costs nothing to build.
 */
function rowsBuilt(act: () => void): number {
  let built = 0;
  const count = (records: MutationRecord[]) => {
    for (const r of records) for (const n of r.addedNodes) if (n instanceof HTMLElement) built += n.matches('[role="gridcell"]') ? 1 : n.querySelectorAll('[role="gridcell"]').length;
  };
  const observer = new MutationObserver(count);
  observer.observe(grid(), { childList: true, subtree: true });
  act();
  count(observer.takeRecords());
  observer.disconnect();
  return built;
}

/** A measuring test's declared budget: it mounts the list a dozen times, which a loaded machine stretches. */
const MEASURE_BUDGET = 30_000;

/** The quiet end of a set of timings: the fastest quarter's edge, which a busy machine's stalls do not reach. */
const quiet = (times: number[]) => [...times].sort((a, b) => a - b)[times.length >> 2];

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
  });

  /*
   * What the two tests below hold is that the list's cost is the rows it draws, never the page's
   * 10,000. They hold it two ways, neither of which is a wall-clock ceiling — a ceiling in
   * milliseconds fails on a machine that is busy with something else (a cargo build alongside),
   * which says nothing about the list:
   *   - the work is counted: the rows a mount or a scroll builds (`rowsBuilt`);
   *   - the time is compared with a calibration run made in the same breath — the same list over a
   *     500-row page, which draws the same window — so a slow machine slows both. A list whose
   *     cost followed the page would be twenty times its calibration; the bounds allow three or four.
   */
  it("mounting a 10,000-row page costs what mounting a 500-row page costs", () => {
    render(few); // warm-up: the first mount pays for compiling the component's code
    const small: number[] = [];
    const large: number[] = [];
    for (let k = 0; k < 5; k++) {
      small.push(render(few).mountMs);
      const drawnSmall = drawn().length;
      large.push(render(many).mountMs);
      expect(drawn().length).toBe(drawnSmall);
    }
    const [s, l] = [Math.min(...small), Math.min(...large)];
    console.info(`[measure] mount: ${SMALL} rows ${s.toFixed(1)} ms, ${ROWS} rows ${l.toFixed(1)} ms (the fastest of 5 each)`);
    expect(l).toBeLessThan(4 * s + 5);
  }, MEASURE_BUDGET);

  it("a scroll draws the rows it uncovers, in a frame's time — and a jump across the page redraws one window", () => {
    const WINDOW = Math.ceil(VIEW / ROW) + 1 + 2 * OVERSCAN;
    // Few enough that four runs take about a second; the declared budget below is for a machine
    // busy enough to stretch that several times over.
    const [STEPS, JUMPS] = [12, 4];
    /** A wheel or a drag — two rows at a time, as a scroll event reports it — then the thumb dragged far. */
    const run = (assets: AssetSummary[], jumpRows: number) => {
      render(assets);
      const steps: number[] = [];
      let stepBuilt = 0;
      for (let k = 1; k <= STEPS; k++) {
        const at = performance.now();
        stepBuilt = Math.max(stepBuilt, rowsBuilt(() => scrollTo(k * 2 * ROW)));
        steps.push(performance.now() - at);
      }
      const jumps: number[] = [];
      let jumpBuilt = 0;
      for (let k = 1; k <= JUMPS; k++) {
        const at = performance.now();
        jumpBuilt = Math.max(jumpBuilt, rowsBuilt(() => scrollTo(k * jumpRows * ROW)));
        jumps.push(performance.now() - at);
      }
      return { step: quiet(steps), jump: quiet(jumps), stepBuilt, jumpBuilt };
    };
    // The calibration first, then the page under test; then both again, and the quieter of each.
    const runs = [run(few, 23), run(many, 487), run(few, 23), run(many, 487)];
    const small = { step: Math.min(runs[0].step, runs[2].step), jump: Math.min(runs[0].jump, runs[2].jump) };
    const large = { step: Math.min(runs[1].step, runs[3].step), jump: Math.min(runs[1].jump, runs[3].jump) };

    // The last run left the 10,000-row list at its last jump: the rows there are the page's.
    const row = JUMPS * 487;
    expect(ids()).toContain(row + 1);
    const cell = drawn().find((el) => Number(el.dataset.id) === row + 1)!;
    expect([cell.getAttribute("aria-rowindex"), cell.style.top]).toEqual([String(row + 1), `${row * ROW}px`]);
    expect(drawn().length).toBeLessThanOrEqual(WINDOW + 1);

    // The work, counted: a two-row scroll builds the two rows it uncovers; a jump, one window.
    for (const r of runs) {
      expect(r.stepBuilt).toBeLessThanOrEqual(2);
      expect(r.jumpBuilt).toBeLessThanOrEqual(WINDOW + 1);
    }
    expect(runs[1].jumpBuilt).toBeGreaterThan(0);

    console.info(
      `[measure] ${ROWS}-row list, ${drawn().length} rows drawn — a 2-row scroll builds ${runs[1].stepBuilt} rows in ${large.step.toFixed(2)} ms (${SMALL} rows: ${small.step.toFixed(2)} ms); ` +
        `a jump builds ${runs[1].jumpBuilt} in ${large.jump.toFixed(1)} ms (${SMALL} rows: ${small.jump.toFixed(1)} ms)`,
    );
    // The time, against the calibration: the page being twenty times longer does not make an
    // update cost more (the added milliseconds are the clock's own grain on a sub-millisecond step).
    expect(large.step).toBeLessThan(3 * small.step + 1);
    expect(large.jump).toBeLessThan(3 * small.jump + 2);
  }, MEASURE_BUDGET);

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
