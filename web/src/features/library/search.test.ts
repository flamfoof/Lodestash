import { describe, expect, it } from "vitest";
import type { ModelsStatus } from "../../api/generated";
import { aiMatches, aiUnavailable, askAi, rankedLabel, entered, NO_SEARCH, queryOf, searchFor, searchView, stillUnidentified, switched, typed, type SearchState } from "./search";

const models = (installed: string[]): ModelsStatus => ({
  device: "cpu",
  models_dir: "D:/models",
  models: ["siglip", "clap", "ort"].map((id) => ({ id, label: id, installed: installed.includes(id), size_mb: 1 })),
});
const READY = models(["siglip", "ort"]);
const view = (s: SearchState) => searchView(s, aiUnavailable(READY));

describe("search — AI never runs on a keystroke (ADR-0029)", () => {
  it("typing in AI mode waits for Enter; Enter asks for exactly what is in the box", () => {
    let s = switched(NO_SEARCH, "ai");
    for (const q of ["d", "du", "dungeon torch"]) {
      s = typed(s, q);
      expect(view(s)).toEqual({ kind: "ai-waiting", text: q });
      expect(queryOf(view(s))).toBeNull();
    }
    s = entered(s, false);
    expect(view(s)).toEqual({ kind: "ai", text: "dungeon torch" });
    expect(queryOf(view(s))).toEqual({ query: "dungeon torch", mode: "ai" });
  });

  it("a changed query drops the AI result; an empty box is the whole library", () => {
    let s = askAi(typed(switched(NO_SEARCH, "ai"), "rock"));
    expect(view(s).kind).toBe("ai");
    s = typed(s, "rock "); // the same text, trimmed: still the result asked for
    expect(view(s).kind).toBe("ai");
    s = typed(s, "rocks");
    expect(s.asked).toBeNull();
    expect(view(s)).toEqual({ kind: "ai-waiting", text: "rocks" });
    s = typed(s, "rock"); // back to the old text: asked again before it is shown
    expect(view(s).kind).toBe("ai-waiting");
    expect(view(typed(s, ""))).toEqual({ kind: "tags", text: "" });
  });

  it("Enter with nothing in the box asks nothing", () => {
    const s = switched(NO_SEARCH, "ai");
    expect(entered(s, false)).toBe(s);
  });
});

describe("search — switching modes keeps each mode's result", () => {
  it("Tags → AI → Tags → AI shows the substring result, then the AI result, without asking twice", () => {
    let s = typed(NO_SEARCH, "lantern");
    expect(queryOf(view(s))).toEqual({ query: "lantern", mode: "tags" });
    s = entered(switched(s, "ai"), false);
    const ai = queryOf(view(s));
    expect(ai).toEqual({ query: "lantern", mode: "ai" });
    s = switched(s, "tags");
    expect(queryOf(view(s))).toEqual({ query: "lantern", mode: "tags" });
    s = switched(s, "ai");
    // The same question as before — the cached answer, not a second search.
    expect(queryOf(view(s))).toEqual(ai);
  });

  it("a query changed in Tags mode means AI is asked again for the new text", () => {
    let s = switched(askAi(typed(NO_SEARCH, "lantern")), "tags");
    s = typed(s, "lanterns");
    expect(view(switched(s, "ai"))).toEqual({ kind: "ai-waiting", text: "lanterns" });
  });

  it("searching by name (a tag chip) is the substring filter, whatever the mode was", () => {
    expect(searchFor("rock")).toEqual({ mode: "tags", query: "rock", asked: null });
  });
});

describe("search — the escalation from an empty Tags result", () => {
  it("Enter escalates only once the substring result is known to be empty", () => {
    const s = typed(NO_SEARCH, "something to light a dungeon corridor");
    expect(entered(s, false)).toBe(s);
    const up = entered(s, true);
    expect(up).toEqual({ mode: "ai", query: s.query, asked: s.query });
    expect(view(up).kind).toBe("ai");
  });

  it("the empty state's action asks AI for the box's text", () => {
    expect(askAi(typed(NO_SEARCH, "  torch "))).toEqual({ mode: "ai", query: "  torch ", asked: "torch" });
  });
});

describe("search — AI with no model says why", () => {
  it("names the missing model, or the missing runtime; says nothing while the app has not answered", () => {
    expect(aiUnavailable(models([]))).toMatch(/No search model is installed/);
    expect(aiUnavailable(models(["siglip"]))).toMatch(/ONNX Runtime/);
    expect(aiUnavailable(models(["clap", "ort"]))).toBeNull();
    expect(aiUnavailable(undefined)).toBeNull();
  });

  it("AI mode without a model asks nothing and carries the reason", () => {
    const s = askAi(typed(NO_SEARCH, "torch"));
    const v = searchView(s, aiUnavailable(models([])));
    expect(v.kind).toBe("ai-unavailable");
    expect(queryOf(v)).toBeNull();
    // Tags mode is unaffected by the models.
    expect(searchView(switched(s, "tags"), aiUnavailable(models([])))).toEqual({ kind: "tags", text: "torch" });
  });

  it("the empty result says what is still Unidentified, in the drawn words — and nothing when none is", () => {
    expect(stillUnidentified(5)).toBe("5 assets are still Unidentified — they can’t be found yet.");
    expect(stillUnidentified(1)).toBe("1 asset is still Unidentified — it can’t be found yet.");
    expect(stillUnidentified(3912)).toBe("3,912 assets are still Unidentified — they can’t be found yet.");
    expect(stillUnidentified(0)).toBeNull();
  });
});

describe("an AI result's match (ADR-0037)", () => {
  const assets = [{ id: 7 }, { id: 3 }, { id: 9 }] as never[];
  it("is the engine's share of the best, by asset — only for an AI view, and only when the engine ranked", () => {
    const m = aiMatches({ kind: "ai", text: "mossy rock" }, { assets, matches: [1, 0.5, null] });
    expect(m && [...m]).toEqual([
      [7, 1],
      [3, 0.5],
    ]);
    // A name match only: no entry, so no chip.
    expect(m?.has(9)).toBe(false);
    // The engine ranked by name (no model) or this is a Tags result: no matches, no ranking.
    expect(aiMatches({ kind: "ai", text: "mossy rock" }, { assets })).toBeNull();
    expect(aiMatches({ kind: "ai", text: "mossy rock" }, { assets, matches: null })).toBeNull();
    expect(aiMatches({ kind: "tags", text: "mossy rock" }, { assets, matches: [1, 0.5, null] })).toBeNull();
    expect(aiMatches({ kind: "ai-waiting", text: "mossy rock" }, { assets, matches: [1, 0.5, null] })).toBeNull();
    expect(aiMatches({ kind: "ai", text: "mossy rock" }, undefined)).toBeNull();
  });

  it("heads its result as the prototype draws it", () => {
    expect(rankedLabel(4, "mossy rock")).toBe('✦ 4 ranked matches for "mossy rock"');
    expect(rankedLabel(1, "lantern")).toBe('✦ 1 ranked match for "lantern"');
    expect(rankedLabel(12_480, "rain")).toBe('✦ 12,480 ranked matches for "rain"');
  });
});
