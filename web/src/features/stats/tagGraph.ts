// The Tag Graph's model (UI-SPEC §8.2; the prototype's `buildGraph` / `tickGraph`): `tag_graph`'s
// tags as gold nodes, sized by use; its assets (`assets`, each with its media type and the tags it
// carries) as small nodes in their type's colour, joined to their tags by slate edges; and the
// dependency links between those assets (`dependency_edges`) as dashed arcane edges — laid out by
// the prototype's force simulation. Pure: the canvas (`ui/GraphView.svelte`) draws what this
// computes, and the tests drive it without a browser.
//
// What is left out, and said: the least used tags past `GRAPH_CAP`, an asset none of whose tags is
// drawn, and the assets the engine did not send (it sends at most 400, those carrying the most
// tags — `asset_count` says how many there are). An engine that answers no `assets` (before P7 API
// gaps 4) gets the tag-pair edges (`links`) instead, as the graph was drawn before it.

import type { TagGraph } from "../../api/generated";
import { MEDIA_TYPES, type MediaType } from "../asset/model";
import { typeLabel, typeTone } from "../asset/present";

export interface GraphNode {
  /** Unique across both kinds: `t:<tag id>` or `a:<asset id>`. */
  key: string;
  /** The tag's or the asset's id. */
  id: number;
  kind: "tag" | "asset";
  /** An asset's `media_type`; null for a tag. */
  media: string | null;
  /** What is written by it: the tag's value, the asset's name. */
  label: string;
  /** `namespace:value` for a tag, the asset's name for an asset — the tooltip. */
  name: string;
  /** A tag: live assets carrying it. An asset: the tags it carries (as sent). */
  count: number;
  /** What assistive technology is told it is (the listbox's option). */
  option: string;
  /** Its colour, a token's name: the asset's type colour; unset for a tag (gold). */
  tone?: string;
  /** Its radius before zoom — a tag's the prototype's `min(4 + 1.7·n, 14)`, an asset's 3.5. */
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
  /** A dependency between two assets: drawn dashed, in arcane. */
  dashed?: boolean;
}

export interface Layout {
  nodes: GraphNode[];
  edges: GraphEdge[];
  /** How many of `nodes` are tags (they come first). */
  tags: number;
  /** Tags left out to keep the canvas readable and the simulation quick: the least used. */
  omitted: number;
  /** Assets answered but not drawn: none of their tags is drawn, or past `ASSET_CAP`. */
  omittedAssets: number;
}

/** At most this many tags are drawn — the most used. The O(n²) repulsion is the prototype's. */
export const GRAPH_CAP = 160;
/** At most this many assets are drawn — the engine's own cap (`TAG_GRAPH_ASSETS`). */
export const ASSET_CAP = 400;
/** An asset node's radius: the prototype's 3.5. */
export const ASSET_R = 3.5;

/** The prototype's zoom range and steps. */
export const ZOOM = { min: 0.4, max: 3, in: 1.25, out: 0.8, wheelIn: 1.12, wheelOut: 0.89 } as const;

const round2 = (z: number) => Math.round(z * 100) / 100;
export const clampZoom = (z: number): number => round2(Math.min(ZOOM.max, Math.max(ZOOM.min, z)));
/** The zoom widget's label: "100%". */
export const zoomLabel = (z: number): string => `${Math.round(z * 100)}%`;

const n = (v: number) => v.toLocaleString("en-US");
const known = (media: string): media is MediaType => (MEDIA_TYPES as readonly string[]).includes(media);

/** The edges the graph has: each asset's tags and the dependencies between answered assets — or, from an engine that answers no assets, the tag pairs. */
export function linkCount(g: Pick<TagGraph, "links" | "assets" | "dependency_edges">): number {
  if (!g.assets) return g.links.length;
  const ids = new Set(g.assets.map((a) => a.id));
  return g.assets.reduce((sum, a) => sum + a.tags.length, 0) + g.dependency_edges.filter((e) => ids.has(e.from) && ids.has(e.to)).length;
}

/** The header's line (the prototype's `graphStats`): "12 tags · 30 links · 14 assets". */
export function graphLine(g: Pick<TagGraph, "tags" | "links" | "assets" | "dependency_edges" | "asset_count">): string {
  const links = linkCount(g);
  return `${n(g.tags.length)} ${g.tags.length === 1 ? "tag" : "tags"} · ${n(links)} ${links === 1 ? "link" : "links"} · ${n(g.asset_count)} ${g.asset_count === 1 ? "asset" : "assets"}`;
}

/** The amber footnote, when Unidentified assets are left out of the graph; null when none are. */
export const unidentifiedLine = (unidentified: number): string | null =>
  unidentified > 0 ? `? ${n(unidentified)} Unidentified ${unidentified === 1 ? "asset has" : "assets have"} no tags yet — ${unidentified === 1 ? "it is" : "they're"} not in the graph` : null;

export const radius = (count: number): number => Math.min(4 + count * 1.7, 14);

/** What the canvas is, for assistive technology: what is drawn, and how much was left out. */
export function graphLabel(view: Pick<Layout, "tags" | "nodes" | "omitted" | "omittedAssets">, assetCount: number | null): string {
  const tags = view.omitted > 0 ? `the ${n(view.tags)} most used of ${n(view.tags + view.omitted)} tags` : `${n(view.tags)} ${view.tags === 1 ? "tag" : "tags"}`;
  if (assetCount === null) return `Tag graph: ${tags}`;
  const drawn = view.nodes.length - view.tags;
  const assets = drawn < assetCount ? `${n(drawn)} of ${n(assetCount)} tagged assets` : `${n(drawn)} ${drawn === 1 ? "asset" : "assets"}`;
  return `Tag graph: ${tags} and ${assets}`;
}

/**
 * The label at the canvas's top left (designs 2 §19): what is drawn of how much —
 * `32 of 32 tags · 14 of 14 assets drawn`; with no assets sent, the tags alone.
 */
export function drawnLine(view: Pick<Layout, "tags" | "nodes" | "omitted">, assetCount: number | null): string {
  const tags = `${n(view.tags)} of ${n(view.tags + view.omitted)} tags`;
  if (assetCount === null) return `${tags} drawn`;
  return `${tags} · ${n(view.nodes.length - view.tags)} of ${n(assetCount)} assets drawn`;
}

/**
 * The nodes and edges to draw: the most used tags first, each placed on a spiral around the centre
 * (a deterministic start: the same graph opens the same way); then each asset, placed among its
 * tags. `previous` keeps the place of a node already laid out, so a re-read does not scatter the
 * picture.
 */
export function layout(g: Pick<TagGraph, "tags" | "links"> & Partial<Pick<TagGraph, "assets" | "dependency_edges">>, previous: readonly GraphNode[] = [], cap = GRAPH_CAP, assetCap = ASSET_CAP): Layout {
  const kept = new Map(previous.map((p) => [p.key, p]));
  const chosen = [...g.tags].sort((a, b) => b.count - a.count || a.value.localeCompare(b.value)).slice(0, cap);
  const nodes = chosen.map((t, i): GraphNode => {
    const key = `t:${t.id}`;
    const was = kept.get(key);
    const angle = i * 2.399963; // the golden angle
    const dist = 18 * Math.sqrt(i + 1);
    return {
      key,
      id: t.id,
      kind: "tag",
      media: null,
      label: t.value,
      name: `${t.namespace}:${t.value}`,
      count: t.count,
      option: `${t.namespace}:${t.value} · ${n(t.count)} ${t.count === 1 ? "asset" : "assets"}`,
      r: radius(t.count),
      x: was?.x ?? Math.cos(angle) * dist,
      y: was?.y ?? Math.sin(angle) * dist,
      vx: 0,
      vy: 0,
      pinned: false,
    };
  });
  const tagCount = nodes.length;
  const tagById = new Map(nodes.map((t) => [t.id, t]));
  const edges: GraphEdge[] = [];

  if (!g.assets) {
    for (const l of g.links) {
      const a = tagById.get(l.a);
      const b = tagById.get(l.b);
      if (a && b) edges.push({ a, b, weight: l.weight });
    }
    return { nodes, edges, tags: tagCount, omitted: g.tags.length - tagCount, omittedAssets: 0 };
  }

  const assetById = new Map<number, GraphNode>();
  let omittedAssets = 0;
  for (const asset of g.assets) {
    const tags = asset.tags.map((id) => tagById.get(id)).filter((t): t is GraphNode => t !== undefined);
    if (tags.length === 0 || assetById.size >= assetCap) {
      omittedAssets++;
      continue;
    }
    const key = `a:${asset.id}`;
    const was = kept.get(key);
    // Among its tags: their centre, nudged off it along the golden angle (two assets with the same tags do not start on one spot).
    const i = assetById.size;
    const cx = tags.reduce((s, t) => s + t.x, 0) / tags.length;
    const cy = tags.reduce((s, t) => s + t.y, 0) / tags.length;
    const angle = i * 2.399963;
    const dist = 10 + (i % 7) * 3;
    const type = known(asset.media_type) ? typeLabel(asset.media_type) : asset.media_type;
    const node: GraphNode = {
      key,
      id: asset.id,
      kind: "asset",
      media: asset.media_type,
      label: asset.name,
      name: asset.name,
      count: asset.tags.length,
      option: `${asset.name} · ${type} · ${n(asset.tags.length)} ${asset.tags.length === 1 ? "tag" : "tags"}`,
      tone: known(asset.media_type) ? `--ls-type-${typeTone(asset.media_type)}` : "--ls-text-muted",
      r: ASSET_R,
      x: was?.x ?? cx + Math.cos(angle) * dist,
      y: was?.y ?? cy + Math.sin(angle) * dist,
      vx: 0,
      vy: 0,
      pinned: false,
    };
    nodes.push(node);
    assetById.set(asset.id, node);
    for (const t of tags) edges.push({ a: node, b: t, weight: 1 });
  }
  for (const d of g.dependency_edges ?? []) {
    const a = assetById.get(d.from);
    const b = assetById.get(d.to);
    if (a && b && a !== b) edges.push({ a, b, weight: 1, dashed: true });
  }
  return { nodes, edges, tags: tagCount, omitted: g.tags.length - tagCount, omittedAssets };
}

/**
 * One step of the prototype's simulation: every pair repels (capped), every edge pulls towards a
 * 72-unit rest length, everything drifts to the centre and is damped. Answers the motion left —
 * the caller stops stepping once it is negligible.
 */
export function step(nodes: readonly GraphNode[], edges: readonly GraphEdge[]): number {
  for (let i = 0; i < nodes.length; i++) {
    const a = nodes[i];
    for (let j = i + 1; j < nodes.length; j++) {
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
  for (const node of nodes) {
    node.vx -= node.x * 0.0035;
    node.vy -= node.y * 0.0035;
    node.vx *= 0.82;
    node.vy *= 0.82;
    if (node.pinned) continue;
    node.x += node.vx;
    node.y += node.vy;
    motion += Math.abs(node.vx) + Math.abs(node.vy);
  }
  return motion;
}

/** The node under a point in graph units (the centre is 0,0), within 14 screen px; null when none. */
export function nodeAt(nodes: readonly GraphNode[], x: number, y: number, zoom: number): GraphNode | null {
  let best: GraphNode | null = null;
  let bd = 14 / zoom;
  for (const node of nodes) {
    const d = Math.hypot(node.x - x, node.y - y);
    if (d < bd) {
      bd = d;
      best = node;
    }
  }
  return best;
}
