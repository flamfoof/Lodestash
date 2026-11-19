import { describe, expect, it } from "vitest";
import { clampInspectorWidth, INSPECTOR_WIDTH, loadInspectorWidth, maxInspectorWidth, saveInspectorWidth } from "./inspectorWidth";

/** A store that works, and remembers what was done to it. */
function memory(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return {
    data,
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  };
}

/** A store that refuses everything, as a blocked or private one does. */
const refusing = {
  getItem: () => {
    throw new Error("SecurityError");
  },
  setItem: () => {
    throw new Error("QuotaExceededError");
  },
  removeItem: () => {
    throw new Error("SecurityError");
  },
};

describe("the inspector's width (UI-SPEC §13 Resizable)", () => {
  it("is 300 px by default, between 260 and 520, moved 16 px a key", () => {
    expect(INSPECTOR_WIDTH).toEqual({ min: 260, max: 520, default: 300, step: 16 });
  });

  it("clamps to 260–520 px", () => {
    expect(clampInspectorWidth(300)).toBe(300);
    expect(clampInspectorWidth(259)).toBe(260);
    expect(clampInspectorWidth(-40)).toBe(260);
    expect(clampInspectorWidth(260)).toBe(260);
    expect(clampInspectorWidth(520)).toBe(520);
    expect(clampInspectorWidth(521)).toBe(520);
    expect(clampInspectorWidth(4000)).toBe(520);
  });

  it("draws whole pixels, and falls back to the default for what is not a width", () => {
    expect(clampInspectorWidth(311.6)).toBe(312);
    expect(clampInspectorWidth(Number.NaN)).toBe(300);
    expect(clampInspectorWidth(Number.POSITIVE_INFINITY)).toBe(300);
  });

  it("never leaves the grid less than one card column of the room they share", () => {
    // 700 px between the rail and the window's edge; a cozy card and its gutters need 237.
    expect(clampInspectorWidth(520, 700, 237)).toBe(463);
    expect(clampInspectorWidth(400, 700, 237)).toBe(400);
    expect(maxInspectorWidth(700, 237)).toBe(463);
    // Plenty of room: the ceiling is the 520 px clamp.
    expect(maxInspectorWidth(1230, 237)).toBe(520);
    expect(maxInspectorWidth()).toBe(520);
  });

  it("keeps its 260 px floor where both cannot hold", () => {
    expect(clampInspectorWidth(400, 400, 237)).toBe(260);
    expect(maxInspectorWidth(400, 237)).toBe(260);
  });
});

describe("remembering the inspector's width", () => {
  it("reads back what was saved", () => {
    const store = memory();
    saveInspectorWidth(412, store);
    expect(loadInspectorWidth(store)).toBe(412);
  });

  it("clamps what it finds: a stored width is a wish like any other", () => {
    expect(loadInspectorWidth(memory({ "lodestash.inspector.width": "9000" }))).toBe(520);
    expect(loadInspectorWidth(memory({ "lodestash.inspector.width": "12" }))).toBe(260);
  });

  it("is the default when nothing, or nonsense, is stored", () => {
    expect(loadInspectorWidth(memory())).toBe(300);
    expect(loadInspectorWidth(memory({ "lodestash.inspector.width": "" }))).toBe(300);
    expect(loadInspectorWidth(memory({ "lodestash.inspector.width": "wide" }))).toBe(300);
  });

  it("remembers the default by forgetting", () => {
    const store = memory({ "lodestash.inspector.width": "412" });
    saveInspectorWidth(300, store);
    expect(store.data.size).toBe(0);
  });

  it("works without storage: a store that throws, or none at all", () => {
    expect(loadInspectorWidth(refusing)).toBe(300);
    expect(() => saveInspectorWidth(412, refusing)).not.toThrow();
    expect(() => saveInspectorWidth(300, refusing)).not.toThrow();
  });
});
