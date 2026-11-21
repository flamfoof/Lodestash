import { describe, expect, it } from "vitest";
import type { RuleRow, TraitDef } from "../../api/generated";
import { categoryTree, normalizeName, promoteRows, rawTags, scopeLabel, traitTint } from "./traits";

const tag = (name: string, count: number, extra: Partial<TraitDef> = {}): TraitDef => ({ id: count, name, namespace: "free", scope: "any", usage: "", count, ...extra });
const rule = (pattern: string, category_path: string, priority = 100, extra: Partial<RuleRow> = {}): RuleRow => ({ id: priority, category_id: 1, category_path, enabled: true, match_type: "exact_tag", pattern, priority, ...extra });

describe("the Traits view model", () => {
  it("says a scope in words, the catalog's media-type spellings included", () => {
    expect(["any", "model", "model_3d", "audio", "sound", "image"].map(scopeLabel)).toEqual(["any type", "models only", "models only", "sounds only", "sounds only", "images only"]);
  });

  it("normalises a name: trimmed, lowercase, dashes for spaces", () => {
    expect(normalizeName("  Hero  Prop ")).toBe("hero-prop");
  });

  it("tints a trait from its own colour — a hex, a palette token, or the default gold", () => {
    expect(traitTint({ color: "#ffd98a" })).toEqual({ fg: "#ffd98a", bg: "#ffd98a26", bd: "#ffd98a4d" });
    expect(traitTint({ color: "--ls-type-sound" })).toEqual({
      fg: "var(--ls-type-sound)",
      bg: "var(--ls-type-sound-a15, color-mix(in srgb, var(--ls-type-sound) 15%, transparent))",
      bd: "var(--ls-type-sound-a30, color-mix(in srgb, var(--ls-type-sound) 30%, transparent))",
    });
    expect(traitTint({ color: null }).fg).toBe("#ffd98a");
    expect(traitTint({ color: "red; background: url(x)" }).fg).toBe("#ffd98a");
  });

  it("offers to promote the person's own tags, and the identifier's only when it used them twice", () => {
    const rows = promoteRows([tag("rock", 3, { manual_count: 1, ai_count: 2 }), tag("moss", 2, { manual_count: 0, ai_count: 2 }), tag("whoosh", 1, { manual_count: 0, ai_count: 1 }), tag("gold", 1, { manual_count: 1, ai_count: 0 })]);
    expect(rows.map((r) => r.label)).toEqual(["+ rock · 3", "+ moss · 2", "+ gold · 1"]);
  });

  it("maps a raw tag by the first enabled exact-tag rule to run, and says the rest are unmapped", () => {
    const rows = rawTags([tag("hero-prop", 0)], [tag("moss", 2), tag("rock", 3)], [rule("moss", "Nature/Moss", 200), rule("MOSS", "Nature", 50), rule("rock", "Stone", 10, { enabled: false })]);
    expect(rows.map((r) => [r.name, r.mappedTo, r.isTrait])).toEqual([
      ["rock", null, false],
      ["moss", "Nature", false],
      ["hero-prop", null, true],
    ]);
  });

  it("draws the category tree in path order with depths and rule counts", () => {
    const tree = categoryTree(
      [
        { id: 2, label: "Foliage", path: "Environment/Foliage" },
        { id: 1, label: "Environment", path: "Environment" },
      ],
      [rule("moss", "Environment/Foliage", 1, { category_id: 2 })],
    );
    expect(tree.map((n) => [n.category.path, n.depth, n.rules])).toEqual([
      ["Environment", 0, 0],
      ["Environment/Foliage", 1, 1],
    ]);
  });
});
