// The Stats overview's view model (UI-SPEC §8.1): what `library_stats` answers, as the tiles, the
// two breakdowns, the heaviest assets and the insights say it. Pure — the gallery's fixture and
// the engine's answer go through the same function, so the specimen cannot say something the app
// would not.

import type { LibraryStats, PackStat, TriangleLeader } from "../../api/generated";
import type { IconName, Tier, TypeTone } from "../../ui";
import type { AssetSummary, SizeThresholds } from "../asset/model";
import { formatBytes, sizeTier, statLine } from "../asset/present";

export type Stats = Omit<LibraryStats, "heaviest" | "most_triangles"> & {
  heaviest: AssetSummary[];
  most_triangles?: (Omit<TriangleLeader, "asset"> & { asset: AssetSummary }) | null;
};

export interface Tile {
  value: string;
  label: string;
  sub: string;
  tone: "text" | "gold" | "model" | "warning" | "success";
}

export interface TypeRow {
  key: "model" | "material" | "sound" | "image";
  label: string;
  tone: TypeTone;
  size: string;
  /** 0–1 of the library's bytes. */
  share: number;
  meta: string;
}

export interface PackRow {
  name: string;
  packageId: number | null;
  count: string;
  size: string;
  /** 0–1 of the heaviest pack. */
  share: number;
}

export interface HeavyRow {
  asset: AssetSummary;
  tier: Tier;
  size: string;
  desc: string;
  stats: string;
}

export interface Insight {
  key: "unidentified" | "duplicates" | "triangles" | "pack" | "traits";
  icon: IconName;
  tone: "warning" | "gold" | "arcane" | "model";
  text: string;
  action: string;
}

export interface Overview {
  tiles: Tile[];
  types: TypeRow[];
  packs: PackRow[];
  heaviest: HeavyRow[];
  insights: Insight[];
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const kilo = (n: number) => `${(n / 1000).toFixed(1)}k`;
/** A total runtime to the tenth: "1:27.6". */
const runtime = (ms: number) => {
  const s = ms / 1000;
  const m = Math.floor(s / 60);
  const rest = s - m * 60;
  return `${m}:${rest < 10 ? "0" : ""}${rest.toFixed(1)}`;
};

/** The type tabs' grouping over `media_type` (FEATURES §0.2), as the breakdown's rows. */
const GROUPS: readonly { key: TypeRow["key"]; label: string; tone: TypeTone; media: readonly string[] }[] = [
  { key: "model", label: "Models", tone: "model", media: ["model_3d"] },
  { key: "material", label: "Materials", tone: "material", media: ["material"] },
  { key: "sound", label: "Sounds", tone: "sound", media: ["audio"] },
  { key: "image", label: "Images", tone: "image", media: ["image", "texture", "sprite", "font"] },
];

function typeRows(stats: Stats): TypeRow[] {
  return GROUPS.flatMap((group) => {
    const of = stats.by_type.filter((t) => group.media.includes(t.media_type));
    const count = of.reduce((n, t) => n + t.count, 0);
    if (count === 0) return [];
    const bytes = of.reduce((n, t) => n + t.bytes, 0);
    const tris = of.reduce((n, t) => n + t.triangles, 0);
    const meta =
      group.key === "model"
        ? `${plural(count, "model")} · ${kilo(tris)} tris · ${Math.round(tris / count).toLocaleString("en-US")} avg`
        : group.key === "sound"
          ? `${plural(count, "sound")} · ${runtime(of.reduce((n, t) => n + t.duration_ms, 0))} total runtime`
          : `${plural(count, group.key)} · ${formatBytes(bytes / count)} avg`;
    return [{ key: group.key, label: group.label, tone: group.tone, size: formatBytes(bytes), share: stats.bytes_total > 0 ? bytes / stats.bytes_total : 0, meta }];
  });
}

function packRows(packs: readonly PackStat[]): PackRow[] {
  const most = packs.reduce((m, p) => Math.max(m, p.bytes), 0);
  return packs.map((p) => ({ name: p.name, packageId: p.package_id ?? null, count: plural(p.count, "asset"), size: formatBytes(p.bytes), share: most > 0 ? p.bytes / most : 0 }));
}

/** A heaviest asset's mono line, as the prototype writes it: `library · pack — description`. */
function heavyLine(library: string | undefined, pack: string | undefined, description: string | null | undefined): string {
  const where = [library, pack].filter(Boolean).join(" · ");
  if (!description) return where;
  return where ? `${where} — ${description}` : description;
}

export interface OverviewContext {
  /** Library names by id, for a heaviest asset's line. */
  libraries: Readonly<Record<number, string>>;
  thresholds: SizeThresholds;
  /** How many of the person's traits teach the identifier, of how many; null while not known. */
  teaching: { teaching: number; total: number } | null;
}

export function overview(stats: Stats, ctx: OverviewContext): Overview {
  const total = stats.total_assets;
  const pct = total > 0 ? Math.round((stats.identified / total) * 100) : 100;
  const tiles: Tile[] = [
    { value: String(total), label: "assets indexed", sub: `${plural(stats.libraries, "library", "libraries")} · ${plural(stats.packs, "pack")}`, tone: "text" },
    { value: formatBytes(stats.bytes_total), label: "on disk", sub: `${formatBytes(total > 0 ? stats.bytes_total / total : 0)} average`, tone: "gold" },
    { value: kilo(stats.triangles_total), label: "triangles total", sub: plural(stats.models, "model"), tone: "model" },
    { value: `${pct}%`, label: "identified", sub: stats.unidentified > 0 ? `${stats.unidentified} remaining` : "backlog clear", tone: stats.unidentified > 0 ? "warning" : "success" },
  ];

  const packs = packRows(stats.by_pack);
  const insights: Insight[] = [];
  if (stats.unidentified > 0)
    insights.push({ key: "unidentified", icon: "status-unidentified", tone: "warning", text: `${plural(stats.unidentified, "asset is", "assets are")} Unidentified — they carry no tags, no stats confidence, and AI search can’t see them.`, action: "Identify →" });
  if (stats.duplicate_groups > 0)
    insights.push({ key: "duplicates", icon: "nav-duplicates", tone: "warning", text: `${plural(stats.duplicate_groups, "duplicate group")} flagged — reviewing keeps the index lean.`, action: "Review →" });
  const leader = stats.most_triangles;
  if (leader && stats.triangles_total > 0)
    insights.push({ key: "triangles", icon: "type-model", tone: "model", text: `${leader.asset.name} alone is ${leader.percent}% of all triangles in the library.`, action: "View →" });
  const heaviestPack = stats.by_pack[0];
  if (heaviestPack && stats.bytes_total > 0)
    insights.push({ key: "pack", icon: "nav-packages", tone: "gold", text: `${heaviestPack.name} is your heaviest pack at ${formatBytes(heaviestPack.bytes)} — ${Math.round((heaviestPack.bytes / stats.bytes_total) * 100)}% of the hoard.`, action: "Browse →" });
  if (ctx.teaching && ctx.teaching.total > 0)
    insights.push({ key: "traits", icon: "nav-traits", tone: "arcane", text: `${ctx.teaching.teaching} of your ${plural(ctx.teaching.total, "user trait")} ${ctx.teaching.teaching === 1 ? "is" : "are"} teaching the identifier — the next scan will use them.`, action: "Trait library →" });

  return {
    tiles,
    types: typeRows(stats),
    packs,
    heaviest: stats.heaviest.map((asset, i) => ({
      asset,
      tier: sizeTier(asset.size_bytes, ctx.thresholds),
      size: formatBytes(asset.size_bytes),
      desc: heavyLine(ctx.libraries[asset.source_id], asset.package?.name, stats.heaviest_descriptions?.[i]),
      stats: statLine(asset),
    })),
    insights,
  };
}
