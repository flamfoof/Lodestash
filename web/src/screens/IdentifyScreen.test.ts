import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { IdentifyProgress } from "../api/generated";
import { OPERATIONS } from "../api/generated";
import { hasOperation } from "../app/gaps";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import type { AssetSummary } from "../features/asset/model";
import { userStatus } from "../features/asset/present";
import { backlogLines, cloudQuestion, identifyAllLabel, passProgress, progressLabel } from "../features/identify/identify";
import { ASSETS, PROJECT, SIZE_THRESHOLDS, TRAITS } from "../fixtures/library";
import { Selection } from "../state/selection.svelte";
import IdentifyScreen from "./IdentifyScreen.svelte";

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

const backlog = (ASSETS as AssetSummary[]).filter((a) => userStatus(a.status) === "unidentified");
const IDLE: IdentifyProgress = {
  active: false,
  done: 0,
  total: 0,
  failed: 0,
  remaining: 5,
  libraries: [
    { id: 1, name: "Synty", remaining: 0 },
    { id: 3, name: "Asset Store", remaining: 2 },
    { id: 4, name: "Humble", remaining: 3 },
  ],
};
const RUNNING: IdentifyProgress = { ...IDLE, active: true, done: 2, total: 5 };

function render(props: Record<string, unknown> = {}) {
  const handlers = { onidentifyall: vi.fn(), onappraise: vi.fn(), onpause: vi.fn(), onresume: vi.fn(), onstop: vi.fn(), onbrowse: vi.fn() };
  app = mount(IdentifyScreen, { target: root, props: { assets: backlog, progress: IDLE, selection: new Selection(), project: PROJECT, traits: TRAITS, thresholds: SIZE_THRESHOLDS, ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="identify"]')!;
const button = (label: string) => [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)!;

describe("IdentifyScreen", () => {
  it("says what the backlog is, counts it, and offers the one action with the count", () => {
    const { onidentifyall } = render();
    expect(screen().querySelector("h1")?.textContent?.trim()).toBe("Appraise the Backlog");
    expect(screen().querySelector('[data-anchor="identify.count"]')?.textContent?.replace(/\s+/g, " ").trim()).toBe("5 unidentified");
    button("✦ Identify all (5)").click();
    expect(onidentifyall).toHaveBeenCalledTimes(1);
    expect(screen().querySelector("[data-identify-pass]")).toBeNull(); // nothing is running
  });

  it("says where the backlog is: a line per library that holds some, most first, each with its own Appraise", () => {
    const { onappraise } = render();
    const lines = [...screen().querySelectorAll<HTMLElement>("[data-identify-where] li")];
    expect(lines.map((l) => [l.querySelector(":scope > .label")?.textContent, l.querySelector(".figure")?.textContent])).toEqual([
      ["Humble", "3"],
      ["Asset Store", "2"],
    ]);
    lines[1].querySelector<HTMLButtonElement>('button[aria-label="Appraise Asset Store"]')!.click();
    expect(onappraise.mock.calls.map(([l]) => (l as { id: number }).id)).toEqual([3]);
  });

  it("the cards are the Library's — one tab stop — without the stage button", () => {
    render();
    const cells = [...screen().querySelectorAll<HTMLElement>('[role="gridcell"]')];
    expect(cells).toHaveLength(5);
    expect(cells.filter((c) => c.tabIndex === 0)).toHaveLength(1);
    expect([...screen().querySelectorAll("button")].some((b) => /stage/.test(b.textContent ?? ""))).toBe(false);
  });

  it("while a pass runs: the bar and its figures, the background line, and no second start", () => {
    render({ progress: RUNNING });
    const bar = screen().querySelector('[data-identify-pass] [role="progressbar"]')!;
    expect([bar.getAttribute("aria-valuenow"), bar.getAttribute("aria-valuemax")]).toEqual(["2", "5"]);
    expect(screen().querySelector("[data-identify-progress]")?.textContent).toBe("2 / 5 appraised");
    expect(screen().querySelector('[role="status"]')?.textContent).toContain("Running in the background — you can browse, stage and import while it works.");
    expect(button("✦ Appraising…").disabled).toBe(true);
    expect([...screen().querySelectorAll<HTMLButtonElement>("[data-identify-where] button")].every((b) => b.disabled)).toBe(true);
  });

  it("a pass whose amount of work the engine does not report draws no bar — it says so in words", () => {
    render({ progress: { ...RUNNING, done: 0, total: 0 } });
    expect(screen().querySelector('[data-identify-pass] [role="progressbar"]')).toBeNull();
    expect(screen().querySelector("[data-identify-progress]")?.textContent).toBe("appraising…");
  });

  it("a control the engine cannot carry out is disabled, with its reason as its tooltip and written out", () => {
    const { onpause, onstop } = render({ progress: RUNNING, pause: { blocked: "Pausing a pass is not available yet." }, stop: { blocked: "This pass cannot be stopped from here." } });
    expect([button("⏸ Pause").disabled, button("⏸ Pause").title]).toEqual([true, "Pausing a pass is not available yet."]);
    expect(button("Stop").disabled).toBe(true);
    expect(screen().textContent).toContain("Pausing a pass is not available yet.");
    expect(screen().textContent).toContain("This pass cannot be stopped from here.");
    button("⏸ Pause").click();
    button("Stop").click();
    expect([onpause.mock.calls.length, onstop.mock.calls.length]).toEqual([0, 0]);
  });

  it("the same controls work when the engine can: Pause and Stop ask; paused, Resume takes Pause's place", () => {
    const { onpause, onstop } = render({ progress: RUNNING });
    button("⏸ Pause").click();
    button("Stop").click();
    expect([onpause.mock.calls.length, onstop.mock.calls.length]).toEqual([1, 1]);
    unmount(app!);
    const { onresume } = render({ progress: { ...IDLE, done: 2, total: 5 }, paused: true });
    expect(screen().querySelector('[role="status"]')?.textContent).toContain("Paused — what is appraised stays appraised; resume when you like.");
    expect(button("⏸ Pause")).toBeUndefined();
    button("▶ Resume").click();
    expect(onresume).toHaveBeenCalledTimes(1);
  });

  it("a cleared backlog says so and offers the Library — and has no Identify all", () => {
    const { onbrowse } = render({ assets: [], progress: { ...IDLE, remaining: 0, libraries: [] } });
    expect(screen().textContent).toContain("Backlog clear");
    expect(screen().textContent).toContain("Every asset is appraised and searchable.");
    expect(screen().querySelector('[data-anchor="identify.all"]')).toBeNull();
    expect(screen().querySelector("[data-identify-where]")).toBeNull();
    button("Go to Library →").click();
    expect(onbrowse).toHaveBeenCalledTimes(1);
  });

  it("loading and failure are said under the same head, never as a cleared backlog", () => {
    render({ assets: [], progress: undefined, loading: true });
    expect(screen().textContent).not.toContain("Backlog clear");
    expect(screen().querySelector('[role="status"]')).not.toBeNull();
    unmount(app!);
    render({ assets: [], progress: undefined, failure: "The library file is busy." });
    expect(screen().textContent).toContain("The library file is busy.");
    expect(screen().textContent).not.toContain("Backlog clear");
  });
});

describe("what Identify says (identify.ts)", () => {
  it("progress: figures when the engine has a total, words when it has none, and what could not be tagged", () => {
    expect(passProgress(RUNNING)).toEqual({ done: 2, total: 5 });
    expect([passProgress(IDLE), passProgress({ done: 0, total: 0 })]).toEqual([null, null]);
    // An ended pass keeps its bar: the engine keeps its counts until the next one.
    expect(passProgress({ done: 5, total: 5 })).toEqual({ done: 5, total: 5 });
    expect(progressLabel({ ...RUNNING, failed: 1 })).toBe("2 / 5 appraised · 1 could not be tagged");
    expect([progressLabel({ ...IDLE, active: true }), progressLabel(IDLE)]).toEqual(["appraising…", "idle"]);
    // The engine's rate and time left; unknown until it has a basis — never guessed.
    expect(progressLabel({ ...RUNNING, throughput_per_min: null, eta_seconds: null })).toBe("2 / 5 appraised · rate unknown · time left unknown");
    expect(progressLabel({ ...RUNNING, throughput_per_min: 14.4, eta_seconds: 130 })).toBe("2 / 5 appraised · 14/min · about 2 min left");
    expect([identifyAllLabel(5, false), identifyAllLabel(5, true)]).toEqual(["✦ Identify all (5)", "✦ Appraising…"]);
  });

  it("the backlog's lines leave out cleared libraries and are scaled to the largest", () => {
    expect(backlogLines(IDLE.libraries).map((l) => [l.name, l.remaining, l.share])).toEqual([
      ["Humble", 3, 1],
      ["Asset Store", 2, 2 / 3],
    ]);
    expect(backlogLines([])).toEqual([]);
  });

  it("a run that would be billed is asked about, naming how many, where, and the cap; a local or free one is not", () => {
    expect(cloudQuestion({ confirm: false, calls: 0, queued: 0, capped: false })).toBeNull();
    const asked = cloudQuestion({ confirm: true, calls: 500, queued: 3912, capped: true, endpoint: "api.example.com", model: "tagger-1" })!;
    expect(asked).toContain("send 500 assets to api.example.com (tagger-1)");
    expect(asked).toContain("limits this run to 500 of the 3912 waiting");
  });
});

describe("a control that waits for an engine operation (gaps.ts)", () => {
  it("asks the generated catalog, and pause, resume and Keep both no longer wait: their operations are in it", () => {
    expect([hasOperation("identify_backlog"), hasOperation("no_such_operation"), hasOperation("toString")]).toEqual([true, false, false]);
    for (const op of ["pause_identify", "resume_identify", "dismiss_duplicate_group"]) expect(Object.hasOwn(OPERATIONS, op), op).toBe(true);
  });
});
