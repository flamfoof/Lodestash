import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError } from "../api/client";
import { clampPerPage, DEFAULT_PREFS, loadPrefs, parsePrefs, savePrefs } from "./prefs";
import { Player } from "./player.svelte";
import { TOAST_HELD_MS, TOAST_MS, Toasts } from "./toasts.svelte";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("toasts", () => {
  it("a toast says its piece and leaves after ~3.2 s", () => {
    const toasts = new Toasts();
    toasts.show("★ Added Beaver_LowPoly to Favorites");
    expect(toasts.items.map((t) => [t.message, t.tone])).toEqual([["★ Added Beaver_LowPoly to Favorites", "gold"]]);
    vi.advanceTimersByTime(TOAST_MS - 1);
    expect(toasts.items).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(toasts.items).toEqual([]);
  });

  it("a write's failure becomes a danger toast with the app's own sentence, and stays to be read", () => {
    const toasts = new Toasts();
    toasts.error(new ApiError("write_failed", "The tag was not saved.", 500, "envelope"));
    expect(toasts.items.map((t) => [t.message, t.tone])).toEqual([["The tag was not saved.", "danger"]]);
    vi.advanceTimersByTime(TOAST_MS);
    expect(toasts.items).toHaveLength(1);
    vi.advanceTimersByTime(TOAST_HELD_MS);
    expect(toasts.items).toEqual([]);
  });

  it("an action runs once, takes its toast with it, and is held long enough to reach", () => {
    const toasts = new Toasts();
    const undo = vi.fn();
    const id = toasts.show("Removed Fern_Cluster_01", { action: { label: "Undo", run: undo } });
    vi.advanceTimersByTime(TOAST_MS);
    expect(toasts.items).toHaveLength(1);
    toasts.act(id);
    expect(undo).toHaveBeenCalledTimes(1);
    expect(toasts.items).toEqual([]);
    toasts.act(id); // gone: nothing to run twice
    expect(undo).toHaveBeenCalledTimes(1);
  });

  it("dismissing one leaves the others, and its timer does nothing later", () => {
    const toasts = new Toasts();
    const a = toasts.show("a");
    toasts.show("b");
    toasts.dismiss(a);
    expect(toasts.items.map((t) => t.message)).toEqual(["b"]);
    vi.advanceTimersByTime(TOAST_MS);
    expect(toasts.items).toEqual([]);
  });

  it("a burst keeps the newest four", () => {
    const toasts = new Toasts();
    for (let i = 1; i <= 6; i++) toasts.show(`t${i}`, { ms: 0 });
    expect(toasts.items.map((t) => t.message)).toEqual(["t3", "t4", "t5", "t6"]);
    toasts.clear();
    expect(toasts.items).toEqual([]);
  });
});

describe("the Library's view preferences", () => {
  const store = () => {
    const kept = new Map<string, string>();
    return { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) };
  };

  it("round-trips sort, size, layout and the page size — never ★, which is not a preference", () => {
    const s = store();
    savePrefs({ view: { sort: "size_desc", size: "large", layout: "list", favoritesOnly: true }, perPage: 75 }, s);
    expect(loadPrefs(s)).toEqual({ view: { sort: "size_desc", size: "large", layout: "list", favoritesOnly: false }, perPage: 75 });
  });

  it("anything it does not recognise is the default, field by field", () => {
    expect(parsePrefs(null)).toEqual(DEFAULT_PREFS);
    expect(parsePrefs("{not json")).toEqual(DEFAULT_PREFS);
    expect(parsePrefs("42")).toEqual(DEFAULT_PREFS);
    // An older build's sort key, a size that never existed: each falls back alone.
    expect(parsePrefs(JSON.stringify({ view: { sort: "sizeDesc", size: "huge", layout: "list" }, perPage: "8" }))).toEqual({
      view: { ...DEFAULT_PREFS.view, layout: "list" },
      perPage: 8,
    });
  });

  it("a page size is one the engine accepts: 1 to 500", () => {
    expect([clampPerPage(8), clampPerPage(0), clampPerPage(9999), clampPerPage("75"), clampPerPage("many"), clampPerPage(12.6)]).toEqual([8, 1, 500, 75, 50, 13]);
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
    expect(loadPrefs(broken)).toEqual(DEFAULT_PREFS);
    expect(() => savePrefs(DEFAULT_PREFS, broken)).not.toThrow();
  });
});

describe("the player — one sound at a time", () => {
  /** An `<audio>` that records what was asked of it; `play()` is the test's to settle. */
  function fakeAudio(play: () => Promise<void> = () => Promise.resolve()) {
    const el = document.createElement("audio");
    const log: string[] = [];
    el.play = () => {
      log.push(`play ${el.getAttribute("src")}`);
      return play();
    };
    el.pause = () => void log.push("pause");
    return { el, log };
  }

  it("plays, pauses, and stops the sound before it when another is played", () => {
    const { el, log } = fakeAudio();
    const player = new Player({ audio: () => el });
    player.toggle(8, "/v1/assets/8/file");
    expect(player.current).toEqual({ id: 8, playing: true, position: 0 });
    player.toggle(8, "/v1/assets/8/file");
    expect(player.current?.playing).toBe(false);
    player.toggle(9, "/v1/assets/9/file");
    expect(player.current).toEqual({ id: 9, playing: true, position: 0 });
    expect(log.filter((l) => l.startsWith("play"))).toEqual(["play /v1/assets/8/file", "play /v1/assets/9/file"]);
  });

  it("follows the element's clock, rewinds at the end, and seeks a sound that is not playing yet", () => {
    const { el } = fakeAudio();
    const player = new Player({ audio: () => el });
    player.seek(8, "/v1/assets/8/file", 0.4);
    expect(player.current).toEqual({ id: 8, playing: false, position: 0.4 });
    player.toggle(8, "/v1/assets/8/file");
    el.currentTime = 0.9;
    el.dispatchEvent(new Event("timeupdate"));
    expect(player.current).toEqual({ id: 8, playing: true, position: 0.9 });
    el.dispatchEvent(new Event("ended"));
    expect(player.current).toEqual({ id: 8, playing: false, position: 0 });
    player.stop();
    expect(player.current).toBeNull();
  });

  it("a sound the browser will not play is reported, and is not left looking as if it plays", async () => {
    vi.useRealTimers();
    const failed = vi.fn();
    const { el } = fakeAudio(() => Promise.reject(new Error("NotSupportedError")));
    const player = new Player({ audio: () => el, failed });
    player.toggle(10, "/v1/assets/10/file");
    await Promise.resolve();
    await Promise.resolve();
    expect(player.current).toEqual({ id: 10, playing: false, position: 0 });
    expect(failed).toHaveBeenCalledWith(10, "NotSupportedError");
  });
});
