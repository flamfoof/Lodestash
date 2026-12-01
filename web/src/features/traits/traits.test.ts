import { describe, expect, it } from "vitest";
import type { RuleRow, TraitDef } from "../../api/generated";
import { appliedLine, categoryTree, normalizeName, promoteRows, rawTags, rulePattern, scopeLabel, traitTint } from "./traits";

const tag = (name: string, count: number, extra: Partial<TraitDef> = {}): TraitDef => ({ id: count, name, namespace: "free", scope: "any", usage: "", count, ...extra });
const rule = (pattern: string, category_path: string, priority = 100, extra: Partial<RuleRow> = {}): RuleRow => ({ id: priority, category_id: 1, category_path, enabled: true, match_type: "exact_tag", pattern, priority, ...extra });

describe("the Traits view model", () => {
  it("Apply's toast says the run's counts, and the skipped rules apart", () => {
    expect(appliedLine("Genre", { assigned: 1204, pinned_kept: 12, unassigned: 3, rules_applied: 5, rules_skipped: 0 })).toEqual({
      line: 'Applied "Genre" (5 rules) — assigned 1,204 assets · 12 hand-set kept · 3 unmatched',
      skipped: false,
    });
    expect(appliedLine("G", { assigned: 1, pinned_kept: 0, unassigned: 0, rules_applied: 1, rules_skipped: 2 })).toEqual({
      line: 'Applied "G" (1 rule) — assigned 1 asset · 2 rules skipped — regex and example rules do not run yet',
      skipped: true,
    });
  });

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
    const rows = rawTags([tag("hero-prop", 0)], [tag("moss", 2), tag("rock", 3), tag("gold", 1)], [rule("free:moss", "Nature/Moss", 200), rule("FREE:MOSS", "Nature", 50), rule("free:rock", "Stone", 10, { enabled: false }), rule("gold", "Shiny", 1)]);
    expect(rows.map((r) => [r.name, r.mappedTo, r.isTrait])).toEqual([
      ["rock", null, false],
      ["moss", "Nature", false],
      ["gold", null, false], // a bare pattern never matched in the engine: not counted as mapping it
      ["hero-prop", null, true],
    ]);
  });

  it("one word in two namespaces, or as a trait and a tag, is two rows with two keys", () => {
    const rows = rawTags([tag("red", 1)], [tag("red", 3, { namespace: "color" }), tag("red", 2)], []);
    expect(rows.map((r) => r.name)).toEqual(["red", "red", "red"]);
    expect(new Set(rows.map((r) => r.key)).size).toBe(3);
  });

  it("an exact-tag rule is written with the tag's namespace, as the engine stores the tag", () => {
    const known = [tag("rock", 3), tag("metal", 1, { namespace: "material" })];
    expect(rulePattern("exact_tag", " rock ", known)).toBe("free:rock");
    expect(rulePattern("exact_tag", "metal", known)).toBe("material:metal");
    expect(rulePattern("exact_tag", "unknown", known)).toBe("free:unknown");
    expect(rulePattern("exact_tag", "mood:dark", known)).toBe("mood:dark");
    expect(rulePattern("alias", "rock", known)).toBe("rock");
    expect(rulePattern("glob_path", "Assets/*", known)).toBe("Assets/*");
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
    // Depth first, siblings in the order they were made — not by name (the drawing's tree).
    const made = categoryTree(
      [
        { id: 6, label: "Audio", path: "Audio" },
        { id: 3, label: "Foliage", path: "Environment/Foliage" },
        { id: 2, label: "Rock", path: "Environment/Rock" },
        { id: 1, label: "Environment", path: "Environment" },
        { id: 9, label: "Lost", path: "Gone/Lost" },
      ],
      [],
    );
    expect(made.map((n) => n.category.path)).toEqual(["Environment", "Environment/Rock", "Environment/Foliage", "Audio", "Gone/Lost"]);
  });
});
