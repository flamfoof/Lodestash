import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FOCUS_CAP, FOCUS_DEBOUNCE_MS, FocusReporter, focusOf, type Focus } from "./focus";

describe("focusOf — what is on screen, then the rest of the page (UI-SPEC §3)", () => {
  it("puts the cards in view first, in drawn order, and the rest of the page after them in its own", () => {
    expect(focusOf([1, 2, 3, 4, 5], [3, 4])).toEqual({ visible: [3, 4], filtered: [1, 2, 5] });
  });

  it("counts the whole page as on screen until anything is measured", () => {
    expect(focusOf([7, 8, 9], null)).toEqual({ visible: [7, 8, 9], filtered: [] });
  });

  it("ignores a measurement of cards the page no longer holds, and caps each tier", () => {
    expect(focusOf([1, 2], [9, 2])).toEqual({ visible: [2], filtered: [1] });
    const big = Array.from({ length: FOCUS_CAP + 20 }, (_, i) => i + 1);
    const f = focusOf(big, []);
    expect([f.visible.length, f.filtered.length]).toEqual([0, FOCUS_CAP]);
  });
});

describe("FocusReporter — sent once the screen settles, and only when it changed", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("a burst of scrolls sends one focus — the last — after the pause", () => {
    const sent: Focus[] = [];
    const r = new FocusReporter(async (f) => void sent.push(f));
    r.update({ visible: [1], filtered: [] });
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS - 1);
    r.update({ visible: [2], filtered: [] });
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS - 1);
    r.update({ visible: [3], filtered: [1, 2] });
    expect(sent).toEqual([]);
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS);
    expect(sent).toEqual([{ visible: [3], filtered: [1, 2] }]);
  });

  it("the same focus again is not sent again; a failed send is", async () => {
    const sent: Focus[] = [];
    let fail = false;
    const r = new FocusReporter((f) => (sent.push(f), fail ? Promise.reject(new Error("offline")) : Promise.resolve()));
    r.update({ visible: [1], filtered: [2] });
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS);
    r.update({ visible: [1], filtered: [2] });
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS);
    expect(sent).toHaveLength(1);
    fail = true;
    r.update({ visible: [4], filtered: [] });
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS);
    await vi.runAllTimersAsync();
    r.update({ visible: [4], filtered: [] });
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS);
    expect(sent).toHaveLength(3);
  });

  it("dispose drops what is waiting", () => {
    const send = vi.fn(async () => {});
    const r = new FocusReporter(send);
    r.update({ visible: [1], filtered: [] });
    r.dispose();
    vi.advanceTimersByTime(FOCUS_DEBOUNCE_MS * 2);
    expect(send).not.toHaveBeenCalled();
  });
});
