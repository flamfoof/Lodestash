// The Unity Assets screen's view model (UI-SPEC §0.2, §4 note, §19): the packs that are their own
// library, as cards; and what a discovery found, as the import dialog lists it. Pure — the
// gallery's fixture and the engine's answers go through the same functions.

import type { DiscoveredPackage, PackageRow, PackEntry, SourceRow } from "../../api/generated";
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

/** A card's line under its name: `publisher · v<version>` — the publisher alone when the pack states no version. */
export const packLine = (pack: Pick<PackageRow, "publisher" | "version">): string => (pack.version ? `${pack.publisher} · v${pack.version.replace(/^v/i, "")}` : pack.publisher);

/** The cards: every pack added to the library as its own entry (`pinned`), in the engine's order. */
export function unityCards(rows: readonly PackageRow[]): UnityCard[] {
  return rows
    .filter((r) => r.pinned)
    .map((pack) => ({ pack, title: pack.name, sub: packLine(pack), path: pack.package_path, figures: `${pack.count} assets · ${formatBytes(pack.bytes)}`, kind: kindOf(pack) }));
}

/** `sync_package`'s job result (ENGINE-API §2). The wire types it as untyped JSON (an API gap), so it is read here. */
export interface PackSynced {
  entries: number;
  added: number;
  gone: number;
}

/** The result of a `sync_package` job, checked; null when it is not that shape. */
export function asPackSynced(result: unknown): PackSynced | null {
  if (!result || typeof result !== "object") return null;
  const r = result as Record<string, unknown>;
  return [r.entries, r.added, r.gone].every((n) => typeof n === "number") ? { entries: r.entries as number, added: r.added as number, gone: r.gone as number } : null;
}

/**
 * What a ↻ Sync found, as its toast says it: the entries the archive holds now, how many of them
 * are new assets, and — apart, since nothing is removed — how many entries the archive no longer
 * has (their assets and extracted bytes stay). `changed` when anything was added or gone.
 */
export function syncLine(name: string, r: PackSynced): { line: string; changed: boolean } {
  const n = (v: number) => v.toLocaleString("en-US");
  const parts = [`${n(r.entries)} ${r.entries === 1 ? "entry" : "entries"}`, r.added ? `${n(r.added)} new` : "nothing new"];
  const gone = r.gone ? ` · ${n(r.gone)} no longer in the archive — kept, nothing removed` : "";
  return { line: `Synced ${name}: ${parts.join(" · ")}${gone}`, changed: r.added > 0 || r.gone > 0 };
}

export interface EntryGroup {
  /** The folder, `Assets/…`-relative (`(unnamed)` for entries the manifest did not name). */
  folder: string;
  items: { entry: PackEntry; name: string; size: string }[];
}

/**
 * The pack browser's list (UI-SPEC §0.2): `package_entries`' rows under their folders, in the
 * engine's pathname order — a folder heading where the folder changes.
 */
export function entryGroups(entries: readonly PackEntry[]): EntryGroup[] {
  const groups: EntryGroup[] = [];
  for (const entry of entries) {
    const path = entry.pathname ?? "";
    const cut = path.lastIndexOf("/");
    const folder = !path ? "(unnamed)" : cut < 0 ? "Assets" : path.slice(0, cut);
    const name = !path ? entry.guid : path.slice(cut + 1);
    const size = entry.size_bytes == null ? "" : formatBytes(entry.size_bytes);
    const last = groups.at(-1);
    if (last && last.folder === folder) last.items.push({ entry, name, size });
    else groups.push({ folder, items: [{ entry, name, size }] });
  }
  return groups;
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
