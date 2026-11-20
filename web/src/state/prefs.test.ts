import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { UiPrefs, UiPrefsPatch } from "../api/generated";
import { DEFAULT_VIEW } from "../features/library/view";
import { clampPerPage, loadPerPage, patchOf, savePerPage, viewOf } from "./prefs";
import { PREFS_WRITE_DELAY_MS, ViewPrefs } from "./prefs.svelte";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

const STORED: UiPrefs = { sort: "size_desc", grid_size: "large", layout: "list", inspector_width: 412 };

const store = () => {
  const kept = new Map<string, string>();
  return { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) };
};

/** An engine whose answers the test settles: every save is held until `settle` / `fail`. */
function engine(stored: UiPrefs = STORED) {
  const saves: { patch: UiPrefsPatch; settle: () => void; fail: () => void }[] = [];
  let answerLoad: ((p: UiPrefs) => void) | null = null;
  let failLoad: (() => void) | null = null;
  return {
    saves,
    transport: {
      load: () =>
        new Promise<UiPrefs>((resolve, reject) => {
          answerLoad = resolve;
          failLoad = () => reject(new Error("unavailable"));
        }),
      save: (patch: UiPrefsPatch) => new Promise<void>((resolve, reject) => saves.push({ patch, settle: resolve, fail: () => reject(new Error("write_failed")) })),
    },
    answerLoad: async () => {
      answerLoad?.(stored);
      await vi.advanceTimersByTimeAsync(0);
    },
    failLoad: async () => {
      failLoad?.();
      await vi.advanceTimersByTimeAsync(0);
    },
  };
}

const settle = async (save: { settle: () => void }) => {
  save.settle();
  await vi.advanceTimersByTimeAsync(0);
};

describe("the view preferences, kept by the engine", () => {
  it("adopts what is stored, once it has been read", async () => {
    const e = engine();
    const prefs = new ViewPrefs(e.transport, { storage: store() });
    expect([prefs.view, prefs.inspectorWidth, prefs.hydrated]).toEqual([DEFAULT_VIEW, 300, false]);
    const reading = prefs.hydrate();
    await e.answerLoad();
    await reading;
    expect(prefs.view).toEqual({ sort: "size_desc", size: "large", layout: "list", favoritesOnly: false });
    expect([prefs.inspectorWidth, prefs.hydrated]).toEqual([412, true]);
    expect(e.saves).toEqual([]); // reading is not a change
  });

  it("a change is drawn at once and written after a pause — a burst is one write with the last values", async () => {
    const e = engine();
    const prefs = new ViewPrefs(e.transport, { storage: store() });
    for (const width of [316, 332, 348]) prefs.setInspectorWidth(width);
    prefs.setView({ sort: "name" });
    prefs.setView({ sort: "tris" });
    expect([prefs.inspectorWidth, prefs.view.sort]).toEqual([348, "tris"]);
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS - 1);
    expect(e.saves).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(e.saves.map((s) => s.patch)).toEqual([{ inspector_width: 348, sort: "tris" }]);
  });

  it("a write names only what changed, and ★ is never written — it is a view switch", async () => {
    const e = engine();
    const prefs = new ViewPrefs(e.transport, { storage: store() });
    prefs.setView({ favoritesOnly: true });
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS);
    expect(prefs.view.favoritesOnly).toBe(true);
    expect(e.saves).toEqual([]);
    prefs.setView({ layout: "list", favoritesOnly: false });
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS);
    expect(e.saves.map((s) => s.patch)).toEqual([{ layout: "list" }]);
  });

  it("last write wins: writes go out one at a time, in order, and no answer undoes a newer choice", async () => {
    const e = engine();
    const prefs = new ViewPrefs(e.transport, { storage: store() });
    prefs.setView({ sort: "name" });
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS);
    // The first write is still on its way when the person chooses again.
    prefs.setView({ sort: "size_asc" });
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS);
    expect(e.saves.map((s) => s.patch)).toEqual([{ sort: "name" }]);
    await settle(e.saves[0]);
    expect(e.saves.map((s) => s.patch)).toEqual([{ sort: "name" }, { sort: "size_asc" }]);
    expect(prefs.view.sort).toBe("size_asc");
    await settle(e.saves[1]);
    expect(prefs.view.sort).toBe("size_asc");
  });

  it("what the person changed before the stored values arrived is kept; the rest is adopted", async () => {
    const e = engine();
    const prefs = new ViewPrefs(e.transport, { storage: store() });
    const reading = prefs.hydrate();
    prefs.setView({ sort: "name" });
    await e.answerLoad();
    await reading;
    expect(prefs.view).toEqual({ sort: "name", size: "large", layout: "list", favoritesOnly: false });
    expect(prefs.inspectorWidth).toBe(412);
  });

  it("a write that fails keeps the choice, is said once, and goes again with the next change", async () => {
    const e = engine();
    const failed = vi.fn();
    const prefs = new ViewPrefs(e.transport, { storage: store(), failed });
    prefs.setInspectorWidth(360);
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS);
    e.saves[0].fail();
    await vi.advanceTimersByTimeAsync(0);
    expect([prefs.inspectorWidth, failed.mock.calls.length]).toEqual([360, 1]);
    prefs.setView({ layout: "list" });
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS);
    expect(e.saves[1].patch).toEqual({ inspector_width: 360, layout: "list" });
    e.saves[1].fail();
    await vi.advanceTimersByTimeAsync(0);
    expect(failed).toHaveBeenCalledTimes(1); // still failing: not said again
    prefs.setInspectorWidth(376);
    await vi.advanceTimersByTimeAsync(PREFS_WRITE_DELAY_MS);
    expect(e.saves[2].patch).toEqual({ inspector_width: 376, layout: "list" });
    await settle(e.saves[2]);
    expect(prefs.inspectorWidth).toBe(376);
  });

  it("stored values that cannot be read leave the defaults, and the next screen asks again", async () => {
    const e = engine();
    const prefs = new ViewPrefs(e.transport, { storage: store() });
    const first = prefs.hydrate();
    await e.failLoad();
    await first;
    expect([prefs.view, prefs.hydrated]).toEqual([DEFAULT_VIEW, true]);
    const second = prefs.hydrate();
    await e.answerLoad();
    await second;
    expect(prefs.view.sort).toBe("size_desc");
  });

  it("flush writes what is pending now; a width is always one the frame accepts", async () => {
    const e = engine();
    const prefs = new ViewPrefs(e.transport, { storage: store() });
    prefs.setInspectorWidth(9000);
    expect(prefs.inspectorWidth).toBe(520);
    const flushed = prefs.flush();
    expect(e.saves.map((s) => s.patch)).toEqual([{ inspector_width: 520 }]);
    await settle(e.saves[0]);
    await flushed;
  });
});

describe("the pure parts", () => {
  it("a stored value this build does not know is the default, field by field", () => {
    expect(viewOf({ sort: "sizeDesc", grid_size: "huge", layout: "list", inspector_width: 300 } as unknown as UiPrefs)).toEqual({ sort: DEFAULT_VIEW.sort, size: DEFAULT_VIEW.size, layout: "list" });
  });

  it("a change to the view is a patch of exactly the fields named, in the engine's names", () => {
    expect(patchOf({ size: "compact" })).toEqual({ grid_size: "compact" });
    expect(patchOf({})).toEqual({});
  });

  it("assets-per-page (no field in UiPrefs) is kept in browser storage, clamped to what the engine pages by", () => {
    const s = store();
    expect(loadPerPage(s)).toBe(50);
    savePerPage(75, s);
    expect(loadPerPage(s)).toBe(75);
    expect([clampPerPage(8), clampPerPage(0), clampPerPage(9999), clampPerPage("75"), clampPerPage("many"), clampPerPage(12.6)]).toEqual([8, 1, 500, 75, 50, 13]);
    const prefs = new ViewPrefs({ load: () => new Promise(() => {}), save: () => Promise.resolve() }, { storage: s });
    expect(prefs.perPage).toBe(75);
    prefs.setPerPage(100000);
    expect([prefs.perPage, loadPerPage(s)]).toEqual([500, 500]);
  });

  it("a store that throws is as good as none", () => {
    const broken = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("full");
      },
    };
    expect(loadPerPage(broken)).toBe(50);
    expect(() => savePerPage(75, broken)).not.toThrow();
  });
});
