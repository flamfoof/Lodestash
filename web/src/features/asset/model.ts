// The asset view model: what the Library screen and the Inspector are handed.
//
// **The wire shapes are `api/generated.ts`'s** (generated from the operation catalog) — nothing
// here restates one. What this file adds is only what the generated types cannot say:
//
// - the closed vocabularies the wire carries as plain strings (`media_type`, `status`), narrowed
//   once, where an answer enters the UI (`asSummary`, `asDetail`);
// - **the API gap**: what a screen draws that no operation answers yet. Each such field is optional,
//   sits under a "gap" comment, and is filled only by the fixture (`fixtures/library.ts`) — on real
//   data it is absent and its row or mark is simply not drawn. That list is the one place to read
//   what the engine still owes the UI.

import { ApiError } from "../../api/client";
import type * as wire from "../../api/generated";

/** DATA-MODEL §2 — the seven-value enum; the top-bar tabs are a grouping over it. */
export const MEDIA_TYPES = ["model_3d", "texture", "audio", "image", "sprite", "material", "font"] as const;
export type MediaType = (typeof MEDIA_TYPES)[number];

/** DATA-MODEL §8. `discovered` and `indexed` are both "Unidentified" to the user. */
export const ASSET_STATUSES = ["discovered", "indexed", "identified", "confirmed"] as const;
export type AssetStatus = (typeof ASSET_STATUSES)[number];

export type PackageRef = wire.PackageRef;
export type AssetTag = wire.AssetTag;
export type ImportRecord = wire.ImportRecord;
export type License = wire.License;
export type TraitDef = wire.TraitDef;
/** The active import target (`staging_tray.project`, `update_project`). */
export type ProjectRef = wire.ProjectRef;
/** One library in the sidebar (`library_counts.libraries`). */
export type Library = wire.LibraryCount;

/** Modality-specific metrics. Absent or null means "not known yet". */
export type AssetStats = wire.AssetStats & {
  // ---- gap: `AssetStats` carries tris, width, height and duration only (UI-SPEC §13.4 lists these too) ----
  materials?: number;
  bones?: number;
  sample_rate_hz?: number;
  /** Audio channel count (1 mono, 2 stereo). */
  channels?: number;
  /** Image channel layout: `RGB`, `RGBA`. */
  pixel_format?: string;
  color_space?: string;
};

type Narrowed<T> = Omit<T, "media_type" | "status" | "stats"> & { media_type: MediaType; status: AssetStatus; stats: AssetStats };

export type AssetSummary = Narrowed<wire.AssetSummary>;

/** One dependency edge of an asset (DATA-MODEL §10), as the inspector lists it. */
export type AssetLink = wire.AssetLink & {
  // ---- gap: edges are answered at depth 0 only (a material's textures under a model are not) ----
  /** 1 for a dependency of the row above. */
  depth?: 0 | 1;
};

export type AssetDetail = Omit<Narrowed<wire.AssetDetail>, "links"> & { links: AssetLink[] };

/** A named collection, to offer membership in: the two fields of `list_collections`' card it needs. */
export type Collection = Pick<wire.CollectionCard, "id" | "name">;

/** Settings → file-size labels (UI-SPEC §11.4): the KB boundaries of M, L and XL. */
export interface SizeThresholds {
  m: number;
  l: number;
  xl: number;
}

/** `Settings`' three boundaries as the tiers read them. */
export const thresholdsOf = (s: Pick<wire.Settings, "m_kb" | "l_kb" | "xl_kb">): SizeThresholds => ({ m: s.m_kb, l: s.l_kb, xl: s.xl_kb });

function known<T extends string>(what: string, value: string, all: readonly T[]): T {
  if ((all as readonly string[]).includes(value)) return value as T;
  // A code this build does not know: the two sides have drifted. Loud, never drawn as something else.
  throw new ApiError("internal", `The app answered an unknown ${what}: ${JSON.stringify(value)}.`, 0, "decode");
}

/** A media type as answered on something that is not a whole asset (a collection's member), checked. */
export const asMediaType = (value: string): MediaType => known("media type", value, MEDIA_TYPES);

/** An answered summary, its vocabularies checked. */
export function asSummary(a: wire.AssetSummary): AssetSummary {
  return { ...a, media_type: known("media type", a.media_type, MEDIA_TYPES), status: known("status", a.status, ASSET_STATUSES) };
}

/** An answered detail, its vocabularies checked. */
export function asDetail(a: wire.AssetDetail): AssetDetail {
  return { ...a, media_type: known("media type", a.media_type, MEDIA_TYPES), status: known("status", a.status, ASSET_STATUSES) };
}
