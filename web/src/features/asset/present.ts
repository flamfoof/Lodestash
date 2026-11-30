// Pure presentation of asset data: every string and category the card and the inspector show is
// derived here from the model, so two places can never format the same fact two ways.

import type { Status, Tier } from "../../ui";
import { refusal, tagKey, traitTag, type Writable } from "../tags/tags";
import type { AssetDetail, AssetLink, AssetStatus, AssetSummary, AssetTag, MediaType, ProjectRef, SizeThresholds, TraitDef } from "./model";

/** The three statuses a person sees (DATA-MODEL §8: discovered and indexed are Unidentified). */
export function userStatus(status: AssetStatus): Status {
  return status === "confirmed" ? "confirmed" : status === "identified" ? "identified" : "unidentified";
}

export type TypeTone = "model" | "sound" | "image" | "texture" | "material" | "sprite" | "font";

const TYPE: Record<MediaType, { tone: TypeTone; label: string }> = {
  model_3d: { tone: "model", label: "Model" },
  audio: { tone: "sound", label: "Sound" },
  image: { tone: "image", label: "Image" },
  texture: { tone: "texture", label: "Texture" },
  material: { tone: "material", label: "Material" },
  sprite: { tone: "sprite", label: "Sprite" },
  font: { tone: "font", label: "Font" },
};

export const typeTone = (media: MediaType): TypeTone => TYPE[media].tone;
export const typeLabel = (media: MediaType): string => TYPE[media].label;

const MB = 1024 * 1024;

/** "4.1 MB", "922 KB", "1.3 GB" — one decimal above a megabyte, whole kilobytes below. */
export function formatBytes(bytes: number): string {
  const mb = bytes / MB;
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)} GB`;
  if (mb >= 1) return `${mb.toFixed(1)} MB`;
  return `${Math.round(mb * 1024)} KB`;
}

/** The size tier at the user's thresholds (UI-SPEC §11.4). */
export function sizeTier(bytes: number, t: SizeThresholds): Tier {
  const kb = bytes / 1024;
  return kb < t.m ? "S" : kb < t.l ? "M" : kb < t.xl ? "L" : "XL";
}

const compact = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n));
const grouped = (n: number) => n.toLocaleString("en-US");
const kHz = (hz: number) => `${Number((hz / 1000).toFixed(1))} kHz`;
const pad2 = (n: number) => String(n).padStart(2, "0");

/** "1:24", "0:01"; under a second the tenths are the information: "0:00.8". */
function shortDuration(s: number): string {
  if (s < 1) return `0:00.${Math.round(s * 10)}`;
  return `${Math.floor(s / 60)}:${pad2(Math.floor(s % 60))}`;
}

/** As above, keeping the tenths for anything under a minute: "0:01.2". */
function longDuration(s: number): string {
  if (s >= 60) return shortDuration(s);
  const tenths = Math.round(s * 10);
  return `0:${pad2(Math.floor(tenths / 10))}.${tenths % 10}`;
}

/**
 * A playback position or length, to the tenth whatever its size: "0:00.0", "0:01.2", "1:24.0".
 * A transport counts in tenths, so its readout keeps them — and keeps its width while it runs.
 */
export function formatClock(seconds: number): string {
  const tenths = Math.max(0, Math.round(seconds * 10));
  return `${Math.floor(tenths / 600)}:${pad2(Math.floor((tenths % 600) / 10))}.${tenths % 10}`;
}

/**
 * What a media type is called in Quick Look, with what is being shown of it (UI-SPEC §14): a
 * model is its pre-render until the orbit viewport draws it (`live`).
 */
export function peekLabel(media: MediaType, live = false): string {
  if (media === "model_3d") return live ? "Model — 3D view" : "Model — low-res pre-render";
  if (media === "material") return live ? "Material — 3D view" : TYPE.material.label;
  if (isPicture(media)) return `${TYPE[media].label} — full preview`;
  return TYPE[media].label;
}

const isPicture = (m: MediaType) => m === "image" || m === "texture" || m === "sprite";

/** The card's one-line stats: what distinguishes this asset among its neighbours. */
export function statLine(asset: AssetSummary): string {
  const { stats } = asset;
  const size = formatBytes(asset.size_bytes);
  if (asset.media_type === "model_3d" && stats.tris != null) return `${compact(stats.tris)} tris · ${size}`;
  if (asset.media_type === "audio" && stats.duration_s != null) {
    const rate = stats.sample_rate_hz == null ? "" : ` · ${kHz(stats.sample_rate_hz)}`;
    return `${shortDuration(stats.duration_s)}${rate}`;
  }
  if (isPicture(asset.media_type) && stats.width != null && stats.height != null) {
    const dims = stats.width === stats.height ? `${stats.width}²` : `${stats.width}×${stats.height}`;
    return `${dims} · ${size}`;
  }
  return size;
}

/** `pixel_format` as the stat block words it: the 8-bit layouts by their channels (`rgb8` → RGB, as
 * the prototype writes them); a wider or compressed format (`rgba16`, `bc7_unorm_srgb`) as the
 * engine names it, since the depth is the point. */
export function channelsLabel(pixelFormat: string): string {
  const eight: Record<string, string> = { rgb8: "RGB", rgba8: "RGBA", l8: "L", la8: "LA" };
  return eight[pixelFormat] ?? pixelFormat;
}

/** `color_space` (`srgb` | `linear`, the `.meta`'s import setting — DATA-MODEL §14) as written. */
export function colorSpaceLabel(code: string): string {
  return code === "srgb" ? "sRGB" : code;
}

/** The stat block's rows, per modality (UI-SPEC §13.4). A metric that is not known has no row. */
export function statRows(asset: AssetSummary): [key: string, value: string][] {
  const { stats } = asset;
  const rows: [string, string][] = [["Format", asset.format.toUpperCase()]];
  if (asset.media_type === "audio") {
    if (stats.duration_s != null) rows.push(["Duration", longDuration(stats.duration_s)]);
    if (stats.sample_rate_hz != null) rows.push(["Sample rate", kHz(stats.sample_rate_hz)]);
    if (stats.channels != null) rows.push(["Channels", stats.channels === 1 ? "mono" : stats.channels === 2 ? "stereo" : String(stats.channels)]);
  } else if (isPicture(asset.media_type)) {
    if (stats.width != null && stats.height != null) rows.push(["Resolution", `${stats.width} × ${stats.height}`]);
    if (stats.pixel_format) rows.push(["Channels", channelsLabel(stats.pixel_format)]);
    if (stats.color_space) rows.push(["Color space", colorSpaceLabel(stats.color_space)]);
  } else {
    if (stats.tris != null) rows.push(["Tris", grouped(stats.tris)]);
    if (stats.materials != null) rows.push(["Materials", String(stats.materials)]);
    if (stats.bones != null) rows.push(["Rig", stats.bones === 0 ? "none" : `${stats.bones} bones`]);
  }
  rows.push(["Size", formatBytes(asset.size_bytes)]);
  return rows;
}

export interface ChipView {
  name: string;
  source: "human" | "ai" | "imported";
  /** 0–1, machine tags only. */
  confidence?: number;
  /** A library trait's own colour and mark, when a manual tag is one of the user's traits. */
  color?: string;
  icon?: string;
}

/** How a tag is drawn: by where it came from (DESIGN-GUIDELINES §7 "Tag / trait chips"). */
export function chipOf(tag: AssetTag, traits: readonly TraitDef[] = []): ChipView {
  if (tag.source.startsWith("ai")) return { name: tag.value, source: "ai", confidence: tag.confidence ?? undefined };
  if (tag.source === "imported") return { name: tag.value, source: "imported" };
  const trait = traits.find((t) => t.name === tag.value);
  return { name: tag.value, source: "human", color: traitColor(trait?.color), icon: trait?.icon ?? undefined };
}

/**
 * A trait's stored colour as CSS. The catalog keeps one of the six palette token names
 * (`--ls-type-sound`) or a `#RRGGBB` (`Catalog::set_trait_style`); anything else is not a colour
 * it would have stored, and draws as the default chip.
 */
export function traitColor(color: string | null | undefined): string | undefined {
  if (!color) return undefined;
  if (/^--ls-[a-z0-9-]+$/.test(color)) return `var(${color})`;
  return /^#[0-9a-fA-F]{6}$/.test(color) ? color : undefined;
}

export type LinkState = "in_pack" | "in_library" | "missing" | "ignored";

/** The four row states of LINKED FILES (UI-SPEC §13.6). */
export function linkState(link: AssetLink): LinkState {
  if (link.state === "ignored") return "ignored";
  if (link.state === "missing" || link.asset_id == null) return "missing";
  return link.same_pack ? "in_pack" : "in_library";
}

const VIA: Record<string, string> = {
  fbx_binding: "FBX bindings",
  mtl_sidecar: ".mtl sidecar",
  unity_meta: ".meta GUID refs",
  unity_prefab: "prefab bindings",
  inferred: "name matches",
  manual: "your links",
};

/** The caption beside LINKED FILES: where the edges were read from. */
export function linksCaption(links: readonly AssetLink[]): string {
  const sources = [...new Set(links.map((l) => VIA[l.source] ?? l.source))];
  return sources.length ? `parsed from ${sources.join(" · ")}` : "";
}

export interface ImportedView {
  /** `active`: in the open project. `others`: only in other projects — history, not a warning. */
  tone: "active" | "others";
  label: string;
  /** The inspector's line, for the active project. */
  line?: string;
}

/** The "already imported" badge (DESIGN-GUIDELINES §7). Null when never imported: no badge. */
export function importedState(asset: Pick<AssetSummary, "imported_in">, project: ProjectRef | null): ImportedView | null {
  if (asset.imported_in.length === 0) return null;
  const here = project ? asset.imported_in.find((r) => r.project_id === project.id) : undefined;
  if (project && here) {
    return { tone: "active", label: `in ${project.name}`, line: `imported in ${project.name} → ${here.dest_path}` };
  }
  const n = asset.imported_in.length;
  return { tone: "others", label: `in ${n} other${n === 1 ? "" : "s"}` };
}

/** The inference device as the top bar's chip names it: a short code is an acronym ("cpu" → "CPU"), a name is a name. */
export const deviceLabel = (device: string): string => (/^[a-z]{2,4}$/.test(device) ? device.toUpperCase() : device);

/**
 * "Unity 6", "Unity 2022": an engine's code as a name, with the release the editor's version
 * belongs to when the plugin reported one. Unity numbers its sixth generation `6000.<minor>`
 * (6000.0 is Unity 6, 6000.1 is Unity 6.1); before that the major is the release year. The patch
 * and build ("23f1") identify an install, not what a project is for, and are left out.
 */
export function engineLabel(engine: string, version?: string | null): string {
  const name = engine ? engine[0].toUpperCase() + engine.slice(1) : "";
  const [major, minor] = (version ?? "").trim().split(".").map(Number);
  if (!Number.isInteger(major) || major <= 0) return name;
  if (engine !== "unity" || major < 6000) return `${name} ${major}`;
  return `${name} ${major / 1000}${Number.isInteger(minor) && minor > 0 ? `.${minor}` : ""}`;
}

/**
 * Where a project's imports land, as the tray's field shows it: `Assets/<subfolder>/`. The stored
 * value is the subfolder alone (`ProjectRef.dest_subfolder`; null is the import default).
 */
export const DEFAULT_DEST = "Lodestash";
export const destPath = (project: Pick<ProjectRef, "dest_subfolder">): string => `Assets/${project.dest_subfolder || DEFAULT_DEST}/`;

/** What was typed in that field, as the subfolder to store: no `Assets/` prefix, no outer slashes. */
export function destSubfolder(typed: string): string {
  return typed
    .trim()
    .replace(/\\/g, "/")
    .replace(/^\/+|\/+$/g, "")
    .replace(/^Assets(\/|$)/i, "")
    .replace(/^\/+|\/+$/g, "");
}

/** Whether a trait's scope takes this asset: `any`, or its kind (a model, a sound, a picture). */
export function traitFits(trait: Pick<TraitDef, "scope">, asset: Pick<AssetSummary, "media_type">): boolean {
  const tone = typeTone(asset.media_type);
  const scope = tone === "model" || tone === "sound" ? tone : isPicture(asset.media_type) ? "image" : null;
  return trait.scope === "any" || trait.scope === scope;
}

/**
 * Traits from the library that fit this asset and are not on it yet: the quick-add chips. A chip
 * writes the trait in its own namespace (`traitTag`), so "on it" is that `namespace:value` — a
 * `free:rock` does not stand in for a `style:rock` trait — and a trait in a namespace the person
 * cannot write in (`writable`, `get_vocabulary`'s) is not offered, as the tag editor's suggestions are not
 * (UI-SPEC §13 item 5).
 */
export function quickAddTraits(asset: AssetDetail, traits: readonly TraitDef[], writable: Writable): TraitDef[] {
  const carried = new Set(asset.tags.map((x) => tagKey(x).toLowerCase()));
  return traits.filter((t) => {
    const tag = traitTag(t);
    return traitFits(t, asset) && refusal(tag, writable) === null && !carried.has(tagKey(tag).toLowerCase());
  });
}
