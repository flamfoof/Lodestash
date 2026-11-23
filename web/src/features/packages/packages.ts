// The Packages screen's view model (UI-SPEC §4, §15): `package_overview`'s rows grouped by
// publisher, and one pack's figures as the Pack stats modal says them. Pure — the gallery's
// fixture and the engine's answer go through the same functions.

import type { PackageDetails, PackageRow, PackDirNode, PackTag, TypeStat } from "../../api/generated";
import type { Tier, TypeTone } from "../../ui";
import type { AssetSummary, SizeThresholds } from "../asset/model";
import { formatBytes, sizeTier, statLine } from "../asset/present";

export interface PublisherGroup {
  publisher: string;
  /** Assets of every pack in the group. */
  count: number;
  packs: PackageRow[];
}

export const plural = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;

/** Packs by publisher, each group where its first pack is in the engine's order, packs kept in it. */
export function byPublisher(rows: readonly PackageRow[]): PublisherGroup[] {
  const groups = new Map<string, PublisherGroup>();
  for (const row of rows) {
    const group = groups.get(row.publisher) ?? { publisher: row.publisher, count: 0, packs: [] };
    group.count += row.count;
    group.packs.push(row);
    groups.set(row.publisher, group);
  }
  return [...groups.values()];
}

/**
 * What a pack offers beyond Stats and Browse (UI-SPEC §4, §15): **Retarget…** when its archive no
 * longer resolves (nothing more can be pulled from it), **Extract** when it has never been unpacked
 * and its archive is there.
 */
export function packOffers(row: Pick<PackageRow, "archive_present" | "extracted">): { retarget: boolean; extract: boolean } {
  return { retarget: !row.archive_present, extract: row.archive_present && !row.extracted };
}

export interface PackTile {
  value: string;
  label: string;
  tone: "text" | "gold" | "model" | "warning" | "success";
}

/** The modal's four tiles: assets, on disk, triangles (— when nothing was measured), unidentified. */
export function packTiles(row: PackageRow): PackTile[] {
  const measured = row.by_type.some((t) => t.media_type === "model_3d" && t.count > 0);
  return [
    { value: String(row.count), label: "assets", tone: "text" },
    { value: formatBytes(row.bytes), label: "on disk", tone: "gold" },
    { value: measured && row.triangles > 0 ? row.triangles.toLocaleString("en-US") : "—", label: "triangles", tone: "model" },
    { value: String(row.unidentified), label: "unidentified", tone: row.unidentified > 0 ? "warning" : "success" },
  ];
}

const TYPES: Record<string, { label: string; tone: TypeTone }> = {
  model_3d: { label: "Models", tone: "model" },
  material: { label: "Materials", tone: "material" },
  audio: { label: "Sounds", tone: "sound" },
  image: { label: "Images", tone: "image" },
  texture: { label: "Textures", tone: "texture" },
  sprite: { label: "Sprites", tone: "sprite" },
  font: { label: "Fonts", tone: "font" },
};

export interface ContentRow {
  key: string;
  label: string;
  tone: TypeTone;
  line: string;
}

const runtime = (ms: number) => {
  const s = Math.round(ms / 100) / 10;
  const m = Math.floor(s / 60);
  const rest = s - m * 60;
  return `${m}:${rest < 10 ? "0" : ""}${rest.toFixed(1)}`;
};

/** CONTENTS: a line per media type the pack holds — `count · size · the type's own figure`. */
export function contents(byType: readonly TypeStat[]): ContentRow[] {
  return byType
    .filter((t) => t.count > 0)
    .map((t) => {
      const kind = TYPES[t.media_type] ?? { label: t.media_type, tone: "model" as TypeTone };
      const extra = t.media_type === "model_3d" && t.triangles > 0 ? ` · ${t.triangles.toLocaleString("en-US")} tris` : t.media_type === "audio" && t.duration_ms > 0 ? ` · ${runtime(t.duration_ms)}` : "";
      return { key: t.media_type, label: kind.label, tone: kind.tone, line: `${t.count} · ${formatBytes(t.bytes)}${extra}` };
    });
}

/**
 * The modal's mono line under the pack's name (UI-SPEC §15): `publisher · licence · N exported to
 * <project>`. The licence is left out when the pack states none; the exported part waits for
 * `package_details`, and with no project active it counts imports into any project.
 */
export function metaLine(pack: Pick<PackageRow, "publisher" | "license">, details: Pick<PackageDetails, "imported_to_active" | "imported_anywhere" | "active_project"> | null): string {
  const exported = !details ? null : details.active_project ? `${details.imported_to_active} exported to ${details.active_project}` : `${details.imported_anywhere} exported`;
  return [pack.publisher, pack.license || null, exported].filter(Boolean).join(" · ");
}

/** TAGS IN THIS PACK: a chip per tag, `tag · count`, in the engine's order (most used first). */
export const tagChips = (tags: readonly PackTag[]): { tag: string; label: string }[] => tags.map((t) => ({ tag: t.tag, label: `${t.tag} · ${t.count}` }));

export interface HeavyRow {
  asset: AssetSummary;
  tier: Tier;
  size: string;
  stats: string;
}

/** HEAVIEST IN PACK: its three largest assets — the size tier on the person's thresholds, and the asset's own stat line. */
export const heavyRows = (heaviest: readonly AssetSummary[], thresholds: SizeThresholds): HeavyRow[] =>
  heaviest.map((asset) => ({ asset, tier: sizeTier(asset.size_bytes, thresholds), size: formatBytes(asset.size_bytes), stats: statLine(asset) }));

/** The folders a reader can see: a folder is hidden while any folder above it is collapsed. */
export function visibleFolders(folders: readonly PackDirNode[], collapsed: ReadonlySet<string>): PackDirNode[] {
  return folders.filter((f) => ![...collapsed].some((c) => f.path !== c && f.path.startsWith(`${c}/`)));
}

/** The file a retarget would point the pack at, said before anything moves (UI-SPEC §15). */
export function matchLine(matched: number, total: number): string {
  const left = total - matched;
  return `◆ ${matched.toLocaleString("en-US")} of ${total.toLocaleString("en-US")} ${total === 1 ? "entry" : "entries"} matched by GUID${left > 0 ? ` — ${left.toLocaleString("en-US")} would not resolve` : ""}`;
}
