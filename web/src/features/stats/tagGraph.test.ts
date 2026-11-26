import { describe, expect, it } from "vitest";
import { ASSET_R, clampZoom, drawnLine, graphLabel, graphLine, layout, linkCount, nodeAt, radius, step, unidentifiedLine, zoomLabel } from "./tagGraph";

const tag = (id: number, value: string, count: number) => ({ id, namespace: "free", value, count });
const asset = (id: number, media_type: string, tags: number[]) => ({ id, name: `Asset_${id}`, media_type, tags });

describe("the Tag Graph's model (tagGraph.ts)", () => {
  it("the head's line and the footnote count what the engine answered", () => {
    expect(graphLine({ tags: [tag(1, "a", 1)], links: [], dependency_edges: [], asset_count: 1 })).toBe("1 tag · 0 links · 1 asset");
    // An engine that sends no assets: the links are its tag pairs.
    expect(graphLine({ tags: [tag(1, "a", 1), tag(2, "b", 2)], links: [{ a: 1, b: 2, weight: 1 }, { a: 1, b: 2, weight: 1 }], dependency_edges: [], asset_count: 1204 })).toBe("2 tags · 2 links · 1,204 assets");
    // With assets, as the prototype counts them: every asset↔tag edge, and each dependency between two assets sent.
    const g = {
      tags: [tag(1, "a", 2), tag(2, "b", 1)],
      links: [{ a: 1, b: 2, weight: 1 }],
      assets: [asset(10, "model_3d", [1, 2]), asset(11, "texture", [1])],
      dependency_edges: [{ from: 10, to: 11, kind: "uses_texture" }, { from: 10, to: 99, kind: "uses_texture" }],
      asset_count: 2,
    };
    expect(linkCount(g)).toBe(4);
    expect(graphLine(g)).toBe("2 tags · 4 links · 2 assets");
    expect(unidentifiedLine(0)).toBeNull();
    expect(unidentifiedLine(1)).toBe("? 1 Unidentified asset has no tags yet — it is not in the graph");
  });

  it("nodes are sized by use as the prototype sizes them, most used first; links join only tags drawn", () => {
    expect([radius(1), radius(3), radius(50)]).toEqual([5.7, 9.1, 14]);
    const g = { tags: [tag(1, "moss", 1), tag(2, "rock", 5), tag(3, "fern", 2)], links: [{ a: 1, b: 2, weight: 1 }, { a: 2, b: 3, weight: 2 }] };
    const all = layout(g);
    expect(all.nodes.map((n) => [n.label, n.name, n.count])).toEqual([
      ["rock", "free:rock", 5],
      ["fern", "free:fern", 2],
      ["moss", "free:moss", 1],
    ]);
    expect(all.edges.map((e) => [e.a.label, e.b.label, e.weight])).toEqual([
      ["moss", "rock", 1],
      ["rock", "fern", 2],
    ]);
    const capped = layout(g, [], 2);
    expect([capped.nodes.length, capped.edges.length, capped.omitted]).toEqual([2, 1, 1]);
  });

  it("the start is deterministic, and a re-read keeps each tag where it was", () => {
    const g = { tags: [tag(1, "a", 2), tag(2, "b", 1)], links: [] };
    expect(layout(g).nodes.map((n) => [n.x, n.y])).toEqual(layout(g).nodes.map((n) => [n.x, n.y]));
    const first = layout(g);
    first.nodes[0].x = 123;
    expect(layout(g, first.nodes).nodes[0].x).toBe(123);
  });

  it("the simulation settles: linked tags end near the rest length, a held node stays put", () => {
    const { nodes, edges } = layout({ tags: [tag(1, "a", 1), tag(2, "b", 1)], links: [{ a: 1, b: 2, weight: 1 }] });
    let motion = Infinity;
    for (let i = 0; i < 2000 && motion > 0.001; i++) motion = step(nodes, edges);
    expect(motion).toBeLessThan(0.01);
    const d = Math.hypot(nodes[0].x - nodes[1].x, nodes[0].y - nodes[1].y);
    expect(d).toBeGreaterThan(40);
    expect(d).toBeLessThan(150);
    nodes[0].pinned = true;
    nodes[0].x = 500;
    step(nodes, edges);
    expect(nodes[0].x).toBe(500);
  });

  it("a point finds the node within 14 screen px; zoom is held to the prototype's range", () => {
    const { nodes } = layout({ tags: [tag(1, "a", 1)], links: [] });
    nodes[0].x = 10;
    nodes[0].y = 10;
    expect(nodeAt(nodes, 20, 10, 1)?.label).toBe("a");
    expect(nodeAt(nodes, 30, 10, 1)).toBeNull();
    expect(nodeAt(nodes, 30, 10, 0.5)?.label).toBe("a");
    expect([clampZoom(0.1), clampZoom(10), clampZoom(1.25 * 1.25)]).toEqual([0.4, 3, 1.56]);
    expect(zoomLabel(1.56)).toBe("156%");
  });

  it("assets are small nodes in their type's colour after the tags, joined to the tags drawn; dependencies between drawn assets are dashed", () => {
    const g = {
      tags: [tag(1, "rock", 3), tag(2, "moss", 2), tag(3, "rare", 1)],
      links: [{ a: 1, b: 2, weight: 2 }],
      assets: [asset(10, "model_3d", [1, 2]), asset(11, "texture", [1]), asset(12, "audio", [3]), asset(13, "image", [])],
      dependency_edges: [{ from: 10, to: 11, kind: "uses_texture" }, { from: 10, to: 12, kind: "uses_mesh" }, { from: 11, to: 404, kind: "uses_texture" }],
      asset_count: 5,
    };
    const all = layout(g);
    expect(all.nodes.map((n) => n.key)).toEqual(["t:1", "t:2", "t:3", "a:10", "a:11", "a:12"]);
    expect(all.tags).toBe(3);
    expect(all.omittedAssets).toBe(1); // asset 13 carries no tag the graph draws
    const model = all.nodes.find((n) => n.key === "a:10")!;
    expect([model.kind, model.r, model.tone, model.option]).toEqual(["asset", ASSET_R, "--ls-type-model", "Asset_10 · Model · 2 tags"]);
    expect(all.nodes.find((n) => n.key === "a:12")!.tone).toBe("--ls-type-sound");
    // No tag-pair edges once assets are drawn: each asset is joined to its tags instead.
    expect(all.edges.filter((e) => !e.dashed).map((e) => `${e.a.key}-${e.b.key}`)).toEqual(["a:10-t:1", "a:10-t:2", "a:11-t:1", "a:12-t:3"]);
    expect(all.edges.filter((e) => e.dashed).map((e) => `${e.a.key}-${e.b.key}`)).toEqual(["a:10-a:11", "a:10-a:12"]);
    // A tag cut by the cap takes its only-tagged asset and that asset's dependency with it.
    const capped = layout(g, [], 2);
    expect(capped.nodes.map((n) => n.key)).toEqual(["t:1", "t:2", "a:10", "a:11"]);
    expect([capped.omitted, capped.omittedAssets]).toEqual([1, 2]);
    expect(capped.edges.filter((e) => e.dashed)).toHaveLength(1);
    expect(graphLabel(capped, g.asset_count)).toBe("Tag graph: the 2 most used of 3 tags and 2 of 5 tagged assets");
    expect(graphLabel(all, null)).toBe("Tag graph: 3 tags");
    // The asset cap: the engine's order is kept, the rest left out.
    expect(layout(g, [], 160, 1).nodes.filter((n) => n.kind === "asset").map((n) => n.key)).toEqual(["a:10"]);
  });

  it("an asset starts among its tags, deterministically, and a re-read keeps it where it was", () => {
    const g = { tags: [tag(1, "a", 2), tag(2, "b", 1)], links: [], assets: [asset(5, "model_3d", [1, 2])], dependency_edges: [], asset_count: 1 };
    const first = layout(g);
    const [a, b, node] = first.nodes;
    expect(Math.hypot(node.x - (a.x + b.x) / 2, node.y - (a.y + b.y) / 2)).toBeLessThan(40);
    expect(layout(g).nodes.map((n) => [n.x, n.y])).toEqual(first.nodes.map((n) => [n.x, n.y]));
    node.x = 321;
    expect(layout(g, first.nodes).nodes[2].x).toBe(321);
  });

  it("a graph of the engine's caps (160 tags, 400 assets of 24 tags) is laid out, and a step costs its pairs of nodes", () => {
    const tags = Array.from({ length: 200 }, (_, i) => tag(i + 1, `t${i}`, 200 - i));
    const assets = Array.from({ length: 400 }, (_, i) => asset(1000 + i, ["model_3d", "audio", "texture"][i % 3], Array.from({ length: 24 }, (_, k) => ((i * 7 + k * 13) % 200) + 1)));
    const dependency_edges = Array.from({ length: 300 }, (_, i) => ({ from: 1000 + i, to: 1000 + ((i + 1) % 400), kind: "uses_texture" }));
    const { nodes, edges } = layout({ tags, links: [], assets, dependency_edges });
    expect(nodes.length).toBe(560);
    // "A frame's work" is not held by a ceiling in milliseconds — that fails on a machine busy
    // with something else. It is held against a calibration made in the same breath: one pass over
    // every pair of the 560 nodes, which is what a step of a force layout has to do. A step may
    // cost a few of those (its forces, then the edges); one that cost a node's cube would be
    // hundreds. The fastest of several runs each, which a busy machine's stalls do not reach.
    const fastest = (run: () => void) => {
      let best = Infinity;
      for (let i = 0; i < 12; i++) {
        const at = performance.now();
        run();
        best = Math.min(best, performance.now() - at);
      }
      return best;
    };
    let sink = 0;
    const pairs = fastest(() => {
      for (let i = 0; i < nodes.length; i++) for (let j = i + 1; j < nodes.length; j++) sink += Math.hypot(nodes[i].x - nodes[j].x, nodes[i].y - nodes[j].y);
    });
    const perStep = fastest(() => step(nodes, edges));
    expect(sink).toBeGreaterThan(0);
    console.info(`[measure] tag graph of ${nodes.length} nodes: a step ${perStep.toFixed(2)} ms, one pass over its pairs ${pairs.toFixed(2)} ms`);
    expect(perStep).toBeLessThan(25 * pairs + 1);
  });
});

describe("the graph's label (designs 2 §19)", () => {
  it("says what is drawn of how much", () => {
    const view = { tags: 160, omitted: 40, nodes: Array.from({ length: 160 + 400 }) };
    expect(drawnLine(view as never, 1200)).toBe("160 of 200 tags · 400 of 1,200 assets drawn");
    expect(drawnLine({ tags: 3, omitted: 0, nodes: [1, 2, 3] } as never, null)).toBe("3 of 3 tags drawn");
  });
});
