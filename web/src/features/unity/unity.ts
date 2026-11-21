// The Unity Assets screen's view model (UI-SPEC §0.2, §4 note, §19): the packs that are their own
// library, as cards; and what a discovery found, as the import dialog lists it. Pure — the
// gallery's fixture and the engine's answers go through the same functions.

import type { DiscoveredPackage, PackageRow, SourceRow } from "../../api/generated";
import type { IconName, TypeTone } from "../../ui";
import { formatBytes } from "../asset/present";
import { plural } from "../packages/packages";

export interface Kind {
  label: string;
  tone: TypeTone;
  icon: IconName;
}

const KINDS: Record<string, Kind> = {
  model_3d: { label: "3D Models", tone: "model", icon: "type-model" },
  audio: { label: "Audio", tone: "sound", icon: "type-sound" },
  image: { label: "Images", tone: "image", icon: "type-image" },
  texture: { label: "Textures", tone: "texture", icon: "type-texture" },
  material: { label: "Materials", tone: "material", icon: "type-material" },
  sprite: { label: "Sprites", tone: "sprite", icon: "type-sprite" },
};

/**
 * What a pack mostly is: the media type with the most assets, in that type's colour. The words are
 * the pack's own category when the discovery named one, else the type's.
 */
export function kindOf(row: Pick<PackageRow, "by_type" | "category">): Kind | null {
  const top = [...row.by_type].filter((t) => t.count > 0 && KINDS[t.media_type]).sort((a, b) => b.count - a.count)[0];
  if (!top) return null;
  const kind = KINDS[top.media_type];
  return row.category ? { ...kind, label: row.category } : kind;
}

export interface UnityCard {
  pack: PackageRow;
  title: string;
  sub: string;
  path: string;
  figures: string;
  kind: Kind | null;
}

/** The cards: every pack added to the library as its own entry (`pinned`), in the engine's order. */
export function unityCards(rows: readonly PackageRow[]): UnityCard[] {
  return rows
    .filter((r) => r.pinned)
    .map((pack) => ({ pack, title: pack.name, sub: pack.publisher, path: pack.package_path, figures: `${pack.count} assets · ${formatBytes(pack.bytes)}`, kind: kindOf(pack) }));
}

/** Libraries that are an Asset Store cache — the ones this screen reports the health of. */
export const cacheSources = (sources: readonly SourceRow[]): SourceRow[] => sources.filter((s) => s.kind !== "folder");

/** A source's state in words, with when it was last seen where it is not available. */
export function stateLine(source: Pick<SourceRow, "state" | "last_seen_at">, now = Date.now() / 1000): string {
  if (source.state === "available") return "available";
  if (source.state === "paused") return "watching paused";
  if (!source.last_seen_at) return "unavailable — never seen";
  const days = Math.floor((now - source.last_seen_at) / 86400);
  return `unavailable — last seen ${days <= 0 ? "today" : plural(days, "day") + " ago"}`;
}

export interface FoundRow {
  found: DiscoveredPackage;
  line: string;
  /** Ticked when the dialog opens: everything not already in the catalog. */
  ticked: boolean;
  warning: string | null;
}

/** What a discovery found, as the dialog lists it: a pack already in the catalog is left unticked. */
export function foundRows(found: readonly DiscoveredPackage[]): FoundRow[] {
  return found.map((p) => ({
    found: p,
    line: [p.publisher || null, p.version ? `v${p.version}` : null, plural(p.assets, "asset"), formatBytes(p.size_bytes)].filter(Boolean).join(" · "),
    ticked: !p.duplicate_of,
    warning: p.duplicate_of ? `Already in the library as "${p.duplicate_of}"` : null,
  }));
}
