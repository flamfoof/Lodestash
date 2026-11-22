import { describe, expect, it } from "vitest";
import { clampZoom, graphLine, layout, nodeAt, radius, step, unidentifiedLine, zoomLabel } from "./tagGraph";

const tag = (id: number, value: string, count: number) => ({ id, namespace: "free", value, count });

describe("the Tag Graph's model (tagGraph.ts)", () => {
  it("the head's line and the footnote count what the engine answered", () => {
    expect(graphLine({ tags: [tag(1, "a", 1)], links: [], asset_count: 1 })).toBe("1 tag · 0 links · 1 asset");
    expect(graphLine({ tags: [tag(1, "a", 1), tag(2, "b", 2)], links: [{ a: 1, b: 2, weight: 1 }, { a: 1, b: 2, weight: 1 }], asset_count: 1204 })).toBe("2 tags · 2 links · 1,204 assets");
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
});
