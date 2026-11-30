import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AssetSummary } from "../features/asset/model";
import { overview, type Stats } from "../features/stats/stats";
import { ASSETS, SIZE_THRESHOLDS } from "../fixtures/library";
import StatsScreen from "./StatsScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const MB = 1024 * 1024;
const asset = (name: string) => ASSETS.find((a) => a.name === name)! as AssetSummary;
const STATS: Stats = {
  total_assets: 19,
  bytes_total: 60 * MB,
  triangles_total: 18_113,
  duration_ms_total: 87_100,
  identified: 14,
  unidentified: 5,
  libraries: 4,
  packs: 8,
  models: 9,
  duplicate_groups: 1,
  by_type: [
    { media_type: "model_3d", count: 9, bytes: 30 * MB, triangles: 18_113, duration_ms: 0 },
    { media_type: "audio", count: 5, bytes: 15 * MB, triangles: 0, duration_ms: 87_100 },
    { media_type: "image", count: 2, bytes: 6 * MB, triangles: 0, duration_ms: 0 },
    { media_type: "texture", count: 3, bytes: 9 * MB, triangles: 0, duration_ms: 0 },
  ],
  by_pack: [
    { name: "Ambience Bundle", package_id: 7, count: 2, bytes: 12 * MB },
    { name: "Loose files", package_id: null, count: 1, bytes: 3 * MB },
  ],
  heaviest: [asset("SM_Asset_0117"), asset("Cart_Wooden")],
};
const CTX = { libraries: { 1: "Synty", 2: "Human3", 3: "Asset Store", 4: "Humble" }, thresholds: SIZE_THRESHOLDS, teaching: { teaching: 2, total: 3 } };

function render(props: Record<string, unknown> = {}) {
  const handlers = { onpack: vi.fn(), onasset: vi.fn(), oninsight: vi.fn(), onretry: vi.fn() };
  app = mount(StatsScreen, { target: document.body, props: { overview: overview(STATS, CTX), ...handlers, ...props } });
  flushSync();
  return handlers;
}
const screen = () => document.querySelector<HTMLElement>('[data-screen="stats"]')!;
const section = (heading: string) => [...screen().querySelectorAll<HTMLElement>("section")].find((s) => s.querySelector("h3")?.textContent === heading)!;

describe("what the overview says of library_stats (stats.ts)", () => {
  const view = overview(STATS, CTX);

  it("four tiles: how much, how heavy, how many triangles, how much is identified", () => {
    expect(view.tiles.map((t) => [t.value, t.label, t.sub, t.tone])).toEqual([
      ["19", "assets indexed", "4 libraries · 8 packs", "text"],
      ["60.0 MB", "on disk", "3.2 MB average", "gold"],
      ["18.1k", "triangles total", "9 models", "model"],
      ["74%", "identified", "5 remaining", "warning"],
    ]);
  });

  it("a cleared backlog is 100% in the done colour — and so is an empty library", () => {
    const cleared = overview({ ...STATS, identified: 19, unidentified: 0 }, CTX).tiles[3];
    expect([cleared.value, cleared.sub, cleared.tone]).toEqual(["100%", "backlog clear", "success"]);
    const empty = overview({ ...STATS, total_assets: 0, bytes_total: 0, identified: 0, unidentified: 0, by_type: [], by_pack: [], heaviest: [] }, CTX);
    expect([empty.tiles[3].value, empty.tiles[1].sub, empty.types, empty.insights.map((i) => i.key)]).toEqual(["100%", "0 KB average", [], ["duplicates", "traits"]]);
  });

  it("types are grouped as the type tabs group them, each with its share of the disk and its own figures; an absent group has no row", () => {
    expect(view.types.map((t) => [t.label, t.size, Math.round(t.share * 100), t.meta])).toEqual([
      ["Models", "30.0 MB", 50, "9 models · 18.1k tris · 2,013 avg"],
      ["Sounds", "15.0 MB", 25, "5 sounds · 1:27.1 total runtime"],
      ["Images", "15.0 MB", 25, "5 images · 3.0 MB avg"],
    ]);
  });

  it("packs are scaled to the heaviest, and one with no pack row behind it cannot be browsed", () => {
    expect(view.packs.map((p) => [p.name, p.count, p.size, p.share, p.packageId])).toEqual([
      ["Ambience Bundle", "2 assets", "12.0 MB", 1, 7],
      ["Loose files", "1 asset", "3.0 MB", 0.25, null],
    ]);
  });

  it("a heaviest asset says its tier, where it is from and what it weighs", () => {
    expect(view.heaviest.map((h) => [h.asset.name, h.tier, h.desc, h.stats])).toEqual([
      ["SM_Asset_0117", "XL", "Asset Store · POLYGON City", "5.1k tris · 9.4 MB"],
      ["Cart_Wooden", "L", "Human3 · Medieval Props", "3.4k tris · 6.8 MB"],
    ]);
  });

  it("insights are only what the answers support: the backlog, duplicates, the heaviest pack, the teaching traits", () => {
    expect(view.insights.map((i) => [i.key, i.action])).toEqual([
      ["unidentified", "Identify →"],
      ["duplicates", "Review →"],
      ["pack", "Browse →"],
      ["traits", "Trait library →"],
    ]);
    expect(view.insights[2].text).toBe("Ambience Bundle is your heaviest pack at 12.0 MB — 20% of the hoard.");
    expect(view.insights[3].text).toContain("2 of your 3 user traits are teaching the identifier");
    // Not known is not claimed.
    expect(overview(STATS, { ...CTX, teaching: null }).insights.map((i) => i.key)).toEqual(["unidentified", "duplicates", "pack"]);
    expect(overview({ ...STATS, unidentified: 1 }, CTX).insights[0].text).toMatch(/^1 asset is Unidentified/);
  });

  it("the model with the most triangles is an insight of its own, in the model colour, after duplicates (most_triangles)", () => {
    const lead = overview({ ...STATS, most_triangles: { asset: asset("SM_Asset_0117"), triangles: 5102, percent: 28 } }, CTX);
    expect(lead.insights.map((i) => i.key)).toEqual(["unidentified", "duplicates", "triangles", "pack", "traits"]);
    const insight = lead.insights[2];
    expect([insight.text, insight.action, insight.tone, insight.icon]).toEqual(["SM_Asset_0117 alone is 28% of all triangles in the library.", "View →", "model", "type-model"]);
    // No model with a triangle count, or an older answer without the field: nothing claimed.
    expect(overview({ ...STATS, most_triangles: null }, CTX).insights.map((i) => i.key)).not.toContain("triangles");
  });

  it("a heaviest asset's line ends with its description, as the prototype writes it (heaviest_descriptions)", () => {
    const described = overview({ ...STATS, heaviest_descriptions: ["building house tavern city structure", null] }, CTX);
    expect(described.heaviest.map((h) => h.desc)).toEqual(["Asset Store · POLYGON City — building house tavern city structure", "Human3 · Medieval Props"]);
    // An asset from no library or pack the screen knows says its description alone.
    const alone = overview({ ...STATS, heaviest_descriptions: ["a crate"] }, { ...CTX, libraries: {} });
    expect(alone.heaviest[0].desc).toBe("POLYGON City — a crate");
  });
});

describe("StatsScreen", () => {
  it("draws the tiles and the four sections under one head, with the ▦ Overview · ◉ Tag Graph toggle at its end", () => {
    const onview = vi.fn();
    render({ onview });
    expect(screen().querySelector("h1")?.textContent).toBe("Stats");
    expect([...screen().querySelectorAll("section h3")].map((h) => h.textContent)).toEqual(["SIZE BY TYPE", "DISK WEIGHT BY PACK", "HEAVIEST ASSETS", "INSIGHTS"]);
    expect(screen().querySelectorAll(".stat")).toHaveLength(4);
    const toggle = screen().querySelector<HTMLElement>("[data-stats-view]")!;
    expect([...toggle.querySelectorAll("button")].map((b) => [b.textContent?.trim(), b.getAttribute("aria-pressed")])).toEqual([
      ["▦ Overview", "true"],
      ["◉ Tag Graph", "false"],
    ]);
    toggle.querySelectorAll("button")[1].click();
    expect(onview).toHaveBeenCalledWith("graph");
  });

  it("the Tag Graph: the head counts tags · links · assets, the footnote says what is left out, and a tag walked to by keyboard is asked for", () => {
    const ontag = vi.fn();
    const graph = {
      tags: [
        { id: 1, namespace: "subject", value: "rock", count: 3 },
        { id: 2, namespace: "free", value: "moss", count: 1 },
      ],
      links: [{ a: 1, b: 2, weight: 1 }],
      dependency_edges: [],
      asset_count: 3,
      link_count: 0,
      unidentified: 5,
    };
    render({ view: "graph", graph, ontag });
    expect(screen().querySelector('[data-anchor="screen.subtitle"]')?.textContent).toContain("node size = usage");
    expect(screen().querySelector("[data-graph-line]")?.textContent).toBe("2 tags · 1 link · 3 assets");
    expect(screen().querySelector('[data-anchor="stats.body"]')).toBeNull();
    expect(screen().querySelector("[data-graph-footnote]")?.textContent).toBe("? 5 Unidentified assets have no tags yet — they're not in the graph");
    const stage = screen().querySelector<HTMLElement>("[data-graph-stage]")!;
    expect([...stage.querySelectorAll('[role="option"]')].map((o) => o.textContent)).toEqual(["subject:rock · 3 assets", "free:moss · 1 asset"]);
    stage.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    stage.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    flushSync();
    expect(document.getElementById(stage.getAttribute("aria-activedescendant")!)?.textContent).toBe("free:moss · 1 asset");
    stage.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(ontag).toHaveBeenCalledWith("moss");
    // + and the widget zoom, within the prototype's range.
    stage.dispatchEvent(new KeyboardEvent("keydown", { key: "+", bubbles: true }));
    flushSync();
    expect(screen().querySelector("[data-graph-zoom]")?.textContent).toBe("125%");
    const reset = screen().querySelector<HTMLButtonElement>('button[aria-label="Reset zoom"]')!;
    reset.click();
    flushSync();
    expect(screen().querySelector("[data-graph-zoom]")?.textContent).toBe("100%");
  });

  it("the Tag Graph's loading, failure and empty states", () => {
    const onretrygraph = vi.fn();
    render({ view: "graph", graph: null });
    expect(screen().querySelector('[data-stats-graph] [role="status"], [data-stats-graph] [aria-label="Reading the tag graph"]')).not.toBeNull();
    unmount(app!);
    render({ view: "graph", graph: null, graphFailure: "The app did not answer.", onretrygraph });
    expect(screen().textContent).toContain("The tag graph could not be read");
    [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Try again")!.click();
    expect(onretrygraph).toHaveBeenCalled();
    unmount(app!);
    render({ view: "graph", graph: { tags: [], links: [], dependency_edges: [], asset_count: 0, link_count: 0, unidentified: 2 } });
    expect(screen().textContent).toContain("No tags yet.");
    expect(screen().textContent).toContain("2 Unidentified assets have no tags yet");
  });

  it("a pack that can be browsed is a button that asks for it; one that cannot is not a button", () => {
    const { onpack } = render();
    const rows = [...section("DISK WEIGHT BY PACK").querySelectorAll<HTMLElement>(".row")];
    expect(rows.map((r) => r.tagName)).toEqual(["BUTTON", "DIV"]);
    rows[0].click();
    expect(onpack.mock.calls.map(([p]) => (p as { name: string }).name)).toEqual(["Ambience Bundle"]);
  });

  it("a heaviest asset and an insight each ask for where they lead, each a tab stop", () => {
    const { onasset, oninsight } = render();
    const heavy = [...section("HEAVIEST ASSETS").querySelectorAll<HTMLButtonElement>("button")];
    expect(heavy.map((b) => b.tabIndex)).toEqual([0, 0]);
    heavy[1].click();
    expect(onasset.mock.calls.map(([a]) => (a as AssetSummary).name)).toEqual(["Cart_Wooden"]);
    const actions = [...section("INSIGHTS").querySelectorAll<HTMLButtonElement>("button")];
    expect(actions.map((b) => b.textContent)).toEqual(["Identify →", "Review →", "Browse →", "Trait library →"]);
    actions[1].click();
    expect(oninsight.mock.calls).toEqual([["duplicates"]]);
  });

  it("a heaviest asset's tier is said in words, not by colour alone", () => {
    render();
    expect(section("HEAVIEST ASSETS").querySelector(".tier")?.getAttribute("aria-label")).toBe("Size tier XL, 9.4 MB");
  });

  it("loading and failure are said under the same head; nothing is drawn as zeros", () => {
    render({ overview: undefined, loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    expect(screen().querySelector('[role="status"]')).not.toBeNull();
    expect(screen().querySelectorAll(".stat")).toHaveLength(0);
    unmount(app!);
    const { onretry } = render({ overview: undefined, failure: "The library file is busy." });
    expect(screen().textContent).toContain("The stats could not be read");
    expect(screen().textContent).toContain("The library file is busy.");
    [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Try again")!.click();
    expect(onretry).toHaveBeenCalledTimes(1);
  });

  it("an empty library says so in each section instead of drawing empty frames", () => {
    render({ overview: overview({ ...STATS, total_assets: 0, bytes_total: 0, triangles_total: 0, models: 0, identified: 0, unidentified: 0, duplicate_groups: 0, by_type: [], by_pack: [], heaviest: [] }, { ...CTX, teaching: null }) });
    expect(section("SIZE BY TYPE").textContent).toContain("Nothing is indexed yet.");
    expect(section("DISK WEIGHT BY PACK").textContent).toContain("No asset here came out of a pack.");
    expect(section("INSIGHTS").textContent).toContain("Nothing to point out.");
  });
});
