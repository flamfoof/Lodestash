// The Tag Graph's model (UI-SPEC §8.2; the prototype's `buildGraph` / `tickGraph`): `tag_graph`'s
// tags as gold nodes, sized by use, and its links — two tags on the same asset — as edges, laid
// out by the prototype's force simulation. Pure: the canvas (`ui/GraphView.svelte`) draws what this
// computes, and the tests drive it without a browser.
//
// What the engine's graph cannot give: the prototype also draws each asset as a small node in its
// type's colour, joined to its tags, and the dependency links between assets as dashed edges.
// `tag_graph` names tags and tag pairs, not which asset carries which tag — so there is nowhere to
// put an asset node (plan P7 Screens E, *API gaps*; DEVIATIONS `stats`).

import type { TagGraph } from "../../api/generated";

export interface GraphNode {
  id: number;
  /** What is written under it: the tag's value. */
  label: string;
  /** `namespace:value`, for the tooltip and assistive technology. */
  name: string;
  /** Live assets carrying it. */
  count: number;
  /** Its radius before zoom — the prototype's `min(4 + 1.7·n, 14)`. */
  r: number;
  x: number;
  y: number;
  vx: number;
  vy: number;
  /** Held by the pointer: the simulation leaves it where it is put. */
  pinned: boolean;
}

export interface GraphEdge {
  a: GraphNode;
  b: GraphNode;
  weight: number;
}

export interface Layout {
  nodes: GraphNode[];
  edges: GraphEdge[];
  /** Tags left out to keep the canvas readable and the simulation quick: the least used. */
  omitted: number;
}

/** At most this many tags are drawn — the most used. The O(n²) repulsion is the prototype's. */
export const GRAPH_CAP = 160;

/** The prototype's zoom range and steps. */
export const ZOOM = { min: 0.4, max: 3, in: 1.25, out: 0.8, wheelIn: 1.12, wheelOut: 0.89 } as const;

const round2 = (z: number) => Math.round(z * 100) / 100;
export const clampZoom = (z: number): number => round2(Math.min(ZOOM.max, Math.max(ZOOM.min, z)));
/** The zoom widget's label: "100%". */
export const zoomLabel = (z: number): string => `${Math.round(z * 100)}%`;

/** The header's line (the prototype's `graphStats`): "12 tags · 30 links · 14 assets". */
export function graphLine(g: Pick<TagGraph, "tags" | "links" | "asset_count">): string {
  const n = (v: number) => v.toLocaleString("en-US");
  return `${n(g.tags.length)} ${g.tags.length === 1 ? "tag" : "tags"} · ${n(g.links.length)} ${g.links.length === 1 ? "link" : "links"} · ${n(g.asset_count)} ${g.asset_count === 1 ? "asset" : "assets"}`;
}

/** The amber footnote, when Unidentified assets are left out of the graph; null when none are. */
export const unidentifiedLine = (unidentified: number): string | null =>
  unidentified > 0 ? `? ${unidentified.toLocaleString("en-US")} Unidentified ${unidentified === 1 ? "asset has" : "assets have"} no tags yet — ${unidentified === 1 ? "it is" : "they're"} not in the graph` : null;

export const radius = (count: number): number => Math.min(4 + count * 1.7, 14);

/**
 * The nodes and edges to draw, most used tags first, each placed on a spiral around the centre (a
 * deterministic start: the same graph opens the same way). `previous` keeps the place of a tag
 * already laid out, so a re-read does not scatter the picture.
 */
export function layout(g: Pick<TagGraph, "tags" | "links">, previous: readonly GraphNode[] = [], cap = GRAPH_CAP): Layout {
  const kept = new Map(previous.map((n) => [n.id, n]));
  const chosen = [...g.tags].sort((a, b) => b.count - a.count || a.value.localeCompare(b.value)).slice(0, cap);
  const nodes = chosen.map((t, i): GraphNode => {
    const was = kept.get(t.id);
    const angle = i * 2.399963; // the golden angle
    const dist = 18 * Math.sqrt(i + 1);
    return {
      id: t.id,
      label: t.value,
      name: `${t.namespace}:${t.value}`,
      count: t.count,
      r: radius(t.count),
      x: was?.x ?? Math.cos(angle) * dist,
      y: was?.y ?? Math.sin(angle) * dist,
      vx: 0,
      vy: 0,
      pinned: false,
    };
  });
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const edges: GraphEdge[] = [];
  for (const l of g.links) {
    const a = byId.get(l.a);
    const b = byId.get(l.b);
    if (a && b) edges.push({ a, b, weight: l.weight });
  }
  return { nodes, edges, omitted: g.tags.length - nodes.length };
}

/**
 * One step of the prototype's simulation: every pair repels (capped), every edge pulls towards a
 * 72-unit rest length, everything drifts to the centre and is damped. Answers the motion left —
 * the caller stops stepping once it is negligible.
 */
export function step(nodes: readonly GraphNode[], edges: readonly GraphEdge[]): number {
  for (let i = 0; i < nodes.length; i++) {
    for (let j = i + 1; j < nodes.length; j++) {
      const a = nodes[i];
      const b = nodes[j];
      let dx = a.x - b.x;
      let dy = a.y - b.y;
      let d2 = dx * dx + dy * dy;
      if (d2 < 1) {
        // Two nodes on one spot: part them along a fixed direction (the prototype's is random).
        dx = ((i - j) % 2) + 0.5;
        dy = 0.5;
        d2 = 1;
      }
      const f = Math.min(1400 / d2, 6);
      const d = Math.sqrt(d2);
      const fx = (dx / d) * f;
      const fy = (dy / d) * f;
      a.vx += fx;
      a.vy += fy;
      b.vx -= fx;
      b.vy -= fy;
    }
  }
  for (const { a, b } of edges) {
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const d = Math.max(Math.sqrt(dx * dx + dy * dy), 0.1);
    const f = (d - 72) * 0.02;
    const fx = (dx / d) * f;
    const fy = (dy / d) * f;
    a.vx += fx;
    a.vy += fy;
    b.vx -= fx;
    b.vy -= fy;
  }
  let motion = 0;
  for (const n of nodes) {
    n.vx -= n.x * 0.0035;
    n.vy -= n.y * 0.0035;
    n.vx *= 0.82;
    n.vy *= 0.82;
    if (n.pinned) continue;
    n.x += n.vx;
    n.y += n.vy;
    motion += Math.abs(n.vx) + Math.abs(n.vy);
  }
  return motion;
}

/** The node under a point in graph units (the centre is 0,0), within 14 screen px; null when none. */
export function nodeAt(nodes: readonly GraphNode[], x: number, y: number, zoom: number): GraphNode | null {
  let best: GraphNode | null = null;
  let bd = 14 / zoom;
  for (const n of nodes) {
    const d = Math.hypot(n.x - x, n.y - y);
    if (d < bd) {
      bd = d;
      best = n;
    }
  }
  return best;
}
