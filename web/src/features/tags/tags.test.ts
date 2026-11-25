import { describe, expect, it } from "vitest";
import { ASSETS } from "../../fixtures/library";
import type { AssetSummary, AssetTag, TraitDef } from "../asset/model";
import { parseTag, refusal, rowProvenance, suggestions, tagFor, tagKey, tagRows, traitTag } from "./tags";

const tag = (namespace: string, value: string, source: string, confidence?: number): AssetTag => ({ namespace, value, source, confidence: confidence ?? null });
const asset = (id: number, tags: AssetTag[]): AssetSummary => ({ ...(ASSETS[0] as AssetSummary), id, tags });
/** What `get_vocabulary`'s `writable_namespaces.person` answers (the engine's `HUMAN_NAMESPACES`). */
const PERSON = ["subject", "style", "material", "color", "mood", "usage", "audio", "free"];
const trait = (name: string, count = 0, namespace = "free"): TraitDef => ({ id: name.length, name, namespace, count, scope: "any", usage: "" }) as TraitDef;

describe("parseTag", () => {
  it("reads a namespace when one is typed, and writes a bare name into free", () => {
    expect(parseTag("  rock ")).toEqual({ namespace: "free", value: "rock" });
    expect(parseTag("Style:LowPoly")).toEqual({ namespace: "style", value: "LowPoly" });
    expect(parseTag("free:rock")).toEqual({ namespace: "free", value: "rock" });
  });

  it("is nothing for blank text, and a colon with nothing after it is part of the name", () => {
    expect(parseTag("   ")).toBeNull();
    expect(parseTag("style:")).toEqual({ namespace: "free", value: "style:" });
    expect(parseTag("12:30")).toEqual({ namespace: "free", value: "12:30" });
  });
});

describe("tagFor and traitTag — a trait is written in its own namespace (bug sweep 1, item 2)", () => {
  const traits = [trait("lowpoly", 0, "style"), trait("hero-prop"), trait("measured", 0, "technical"), trait("twice", 0, "style"), trait("twice", 0, "mood")];

  it("a trait's tag is its namespace and name; no namespace is free", () => {
    expect(traitTag(trait("lowpoly", 0, "style"))).toEqual({ namespace: "style", value: "lowpoly" });
    expect(traitTag({ name: "rock", namespace: "" })).toEqual({ namespace: "free", value: "rock" });
  });

  it("a bare name that is one of the person's traits goes in that trait's namespace, whatever its case", () => {
    expect(tagFor("lowpoly", traits, PERSON)).toEqual({ namespace: "style", value: "lowpoly" });
    expect(tagFor(" LowPoly ", traits, PERSON)).toEqual({ namespace: "style", value: "LowPoly" });
    expect(tagFor("hero-prop", traits, PERSON)).toEqual({ namespace: "free", value: "hero-prop" });
  });

  it("any other bare name goes in free; a typed namespace is kept as typed", () => {
    expect(tagFor("rock", traits, PERSON)).toEqual({ namespace: "free", value: "rock" });
    expect(tagFor("free:lowpoly", traits, PERSON)).toEqual({ namespace: "free", value: "lowpoly" });
    expect(tagFor("mood:lowpoly", traits, PERSON)).toEqual({ namespace: "mood", value: "lowpoly" });
    expect(tagFor("   ", traits, PERSON)).toBeNull();
  });

  it("a trait in a namespace the person cannot write in, or a name two namespaces share, decides nothing", () => {
    expect(tagFor("measured", traits, PERSON)).toEqual({ namespace: "free", value: "measured" });
    expect(tagFor("twice", traits, PERSON)).toEqual({ namespace: "free", value: "twice" });
  });
});

describe("tagRows", () => {
  it("is one row per namespace:value — the same value in two namespaces is two tags", () => {
    const rows = tagRows([asset(1, [tag("free", "rock", "manual"), tag("subject", "rock", "ai:siglip", 0.9)])]);
    expect(rows.map((r) => r.key)).toEqual(["free:rock", "subject:rock"]);
  });

  it("keeps who wrote it: the person's own, a model's best confidence, an importer's", () => {
    const [row] = tagRows([asset(1, [tag("free", "moss", "ai:siglip", 0.6), tag("free", "moss", "manual")]), asset(2, [tag("free", "moss", "ai:clip", 0.8)])]);
    expect(row).toMatchObject({ key: "free:moss", on: [1, 2], mine: [1], confidence: 0.8 });
    expect(row.sources.sort()).toEqual(["ai", "human"]);
    expect(rowProvenance(row)).toBe("human");
    expect(rowProvenance(tagRows([asset(3, [tag("free", "x", "ai:siglip", 0.5)])])[0])).toBe("ai");
    expect(rowProvenance(tagRows([asset(3, [tag("unity", "x", "imported")])])[0])).toBe("imported");
  });

  it("orders the most widely carried first, then by key", () => {
    const rows = tagRows([asset(1, [tag("free", "b", "manual"), tag("free", "a", "manual")]), asset(2, [tag("free", "b", "manual")])]);
    expect(rows.map((r) => [r.key, r.on.length])).toEqual([
      ["free:b", 2],
      ["free:a", 1],
    ]);
  });
});

describe("suggestions — the traits that apply", () => {
  it("offers only the traits its caller says apply to every target, before the tags in use", () => {
    const traits = [
      { id: 1, name: "hero-prop", namespace: "usage", scope: "model", usage: "", count: 0 },
      { id: 2, name: "loopable", namespace: "audio", scope: "sound", usage: "", count: 0 },
    ];
    const vocab = [{ namespace: "subject", value: "rock", count: 4 }];
    const all = ["subject", "usage", "audio", "free"];
    expect(suggestions("", vocab, traits, new Set(), all, 8, (t) => t.scope === "model").map(tagKey)).toEqual(["usage:hero-prop", "subject:rock"]);
    expect(suggestions("", vocab, traits, new Set(), all).map(tagKey)).toEqual(["usage:hero-prop", "audio:loopable", "subject:rock"]);
  });
});

describe("suggestions", () => {
  const vocab = [
    { namespace: "free", value: "rock", count: 9 },
    { namespace: "style", value: "lowpoly", count: 7 },
    { namespace: "free", value: "bedrock", count: 3 },
    { namespace: "free", value: "mossy", count: 2 },
  ];

  it("offers the person's traits first, then the tags in use by count, each once", () => {
    const got = suggestions("", vocab, [trait("mossy"), trait("hero-prop")], new Set(), PERSON);
    expect(got.map((s) => [s.key, s.trait])).toEqual([
      ["free:mossy", true],
      ["free:hero-prop", true],
      ["free:rock", false],
      ["style:lowpoly", false],
      ["free:bedrock", false],
    ]);
  });

  it("matches a value that starts with the text ahead of one that only contains it", () => {
    expect(suggestions("rock", vocab, [], new Set(), PERSON).map(tagKey)).toEqual(["free:rock", "free:bedrock"]);
  });

  it("narrows to the namespace typed", () => {
    expect(suggestions("style:", vocab, [], new Set(), PERSON).map(tagKey)).toEqual(["style:lowpoly"]);
    expect(suggestions("free:lo", vocab, [], new Set(), PERSON)).toEqual([]);
  });

  it("offers only what the person may write: an importer's or a measured namespace is not offered", () => {
    const got = suggestions("", [...vocab, { namespace: "technical", value: "fbx", count: 20 }, { namespace: "unity", value: "Prop", count: 5 }], [], new Set(), PERSON);
    expect(got.map(tagKey)).not.toContain("technical:fbx");
    expect(got.map(tagKey)).not.toContain("unity:Prop");
    expect(refusal({ namespace: "gate", value: "x" }, PERSON)).toMatch(/not a namespace you can write in/);
    // As the prototype says it: the namespace in guillemets, then every one the person can write in.
    expect(refusal({ namespace: "colour", value: "red" }, ["subject", "color", "free"])).toBe("»colour« is not a namespace you can write in — subject, color, free.");
    expect(refusal({ namespace: "style", value: "x" }, PERSON)).toBeNull();
    expect(refusal({ namespace: "gate", value: "x" }, null), "not known yet: the engine decides").toBeNull();
  });

  it("leaves out what every target already carries, and stops at the limit", () => {
    expect(suggestions("", vocab, [], new Set(["free:rock"]), PERSON, 2).map(tagKey)).toEqual(["style:lowpoly", "free:bedrock"]);
  });
});
