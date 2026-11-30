// The prototype's library, as typed fixture data.
//
// Provenance: derived by hand from `docs/design/Lodestash Prototype.dc.html` (sha256 prefix
// aa58c48ec649d282 when derived; of the repo edits since — PROVENANCE.md — one changed its data: ui_frame_gold's file is missing) — `buildAssets()` for the 19
// assets, and the component's initial `state` for the collections, the trait library, the active
// project and the size-tier thresholds. The specimen pages (gallery.html#library,
// #library-inspector) and the tests render this, so the app is measured showing the same content
// the prototype was measured with. When the prototype's data changes, change this to match.
//
// The values are shaped as the app's answers are (`features/asset/model.ts`: the generated wire
// types, plus the fields under its "gap" comments, which only this file fills). The same library
// as a real catalog is `crates/lodestash-engine/fixture/fixture-catalog.rs`, which the app gate
// runs the app on.
//
// What is deliberately different from the prototype:
//   - Thumbnails. The prototype paints procedural pixel art on a canvas; the app shows real images,
//     so each asset has a plain placeholder (a flat tint from its hue). Sounds have no thumbnail.
//   - Sizes are bytes; the prototype stores the formatted string ("4.1 MB").
//   - Unidentified assets carry no tags. The tags the prototype applies when one is identified
//     are in PENDING_TAGS, for the Identify screen's specimen.

import type { LibraryFolders, MaterialMaps, PackageDetails, PackageRow } from "../api/generated";
import type { ShellData } from "../app/shell";
import type {
  AssetDetail,
  AssetLink,
  AssetStats,
  AssetStatus,
  AssetTag,
  Collection,
  Library,
  MediaType,
  PackageRef,
  ProjectRef,
  SizeThresholds,
  TraitDef,
} from "../features/asset/model";

const mb = (n: number) => Math.round(n * 1024 * 1024);
const kb = (n: number) => n * 1024;

const manual = (value: string): AssetTag => ({ namespace: "free", value, confidence: null, source: "manual" });
const ai = (value: string, pct: number): AssetTag => ({
  namespace: "free",
  value,
  confidence: pct / 100,
  source: "ai",
  model_id: "fixture",
});

/** A flat tint in place of a thumbnail: an image, as the app's previews are. */
export const tint = (hue: number, sat: number) =>
  "data:image/svg+xml," +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 80"><rect width="96" height="80" fill="hsl(${hue} ${sat}% 24%)"/></svg>`,
  );

export const LIBRARIES: Library[] = [
  { id: 1, name: "Synty", kind: "folder", state: "available", count: 3 },
  { id: 2, name: "Human3", kind: "folder", state: "available", count: 2 },
  { id: 3, name: "Asset Store", kind: "asset_store_cache", state: "available", count: 8 },
  { id: 4, name: "Humble", kind: "folder", state: "available", count: 6 },
];

const PACKS = {
  forest: { id: 1, name: "Forest Pack", library: 1, license: "Synty EULA" },
  medieval: { id: 2, name: "Medieval Props", library: 2, license: "CC-BY 4.0" },
  city: { id: 3, name: "POLYGON City", library: 3, license: "Unity Asset Store" },
  fantasy: { id: 4, name: "Mega Fantasy Pack", library: 4, license: "Humble Bundle" },
  sfx: { id: 5, name: "RPG SFX", library: 3, license: "Unity Asset Store" },
  ambience: { id: 6, name: "Ambience Bundle", library: 4, license: "Humble Bundle" },
  nature: { id: 7, name: "Nature Textures", library: 3, license: "Unity Asset Store" },
  uikit: { id: 8, name: "Fantasy UI Kit", library: 4, license: "Humble Bundle" },
} as const;
type PackKey = keyof typeof PACKS;

export const PACKAGES: PackageRef[] = Object.values(PACKS).map(({ id, name }) => ({ id, name }));

export const PROJECT: ProjectRef = { id: 1, name: "MyRPG", engine: "unity", dest_subfolder: "Imported", color: "var(--ls-success)", is_active: true };
/** The prototype's project chip: "MyRPG · Unity 6" (a label — `ProjectRef` carries no version). */
const PROJECT_ENGINE_LABEL = "Unity 6";

/**
 * How many files an import of `staged` would copy: each pick and what it links to, minus missing
 * links (UI-SPEC §16.2). The engine answers this for the real tray; this is the prototype's sum.
 */
export function stagedFileCount(staged: readonly AssetDetail[]): { files: number; missing: number } {
  const links = staged.flatMap((a) => a.links.filter((l) => l.outbound));
  const missing = links.filter((l) => l.state === "missing").length;
  return { files: staged.length + links.length - missing, missing };
}

export const SIZE_THRESHOLDS: SizeThresholds = { m: 1024, l: 4096, xl: 8192 };

/** The collections, each with its members (the fixture's own: membership is on the asset). */
export const COLLECTIONS: (Collection & { asset_ids: number[] })[] = [
  { id: 1, name: "Dungeon tileset picks", asset_ids: [2, 3, 18] },
  { id: 2, name: "Forest ambience", asset_ids: [7, 10] },
];

export const TRAITS: TraitDef[] = [
  // A colour is a palette token's name or `#RRGGBB`, as the catalog stores one; the first is the
  // value of `--ls-gold-bright`, which is not one of the six tokens.
  {
    id: 1,
    name: "hero-prop",
    namespace: "free",
    scope: "model",
    usage: "Set-dressing props important enough for close-ups — higher poly budget is fine.",
    color: "#ffd98a",
    icon: "★",
    count: 0,
    teach: true,
  },
  { id: 2, name: "loopable", namespace: "free", scope: "sound", usage: "", color: "--ls-type-sound", icon: "∞", count: 0, teach: true },
  {
    id: 3,
    name: "trim-sheet",
    namespace: "free",
    scope: "image",
    usage: "Textures laid out as reusable trim strips, not unique unwraps.",
    color: "--ls-type-image",
    icon: "▦",
    count: 0,
    teach: false,
  },
];

type Dep = [kind: "mat" | "tex", name: string, state: "ok" | "miss" | number];

interface Row {
  id: number;
  media: MediaType;
  name: string;
  pack: PackKey;
  status: AssetStatus;
  format: string;
  size: number;
  stats: AssetStats;
  tags?: AssetTag[];
  /** Placeholder tint; absent for sounds. */
  hue?: [hue: number, sat: number];
  deps?: Dep[];
  imported?: boolean;
  /** The file is not where the catalog has it (UI-SPEC §11.1): the path it is declared at. */
  missing?: string;
}

// `indexed` is the prototype's "unid"; `identified` its "id"; `confirmed` its "conf".
const ROWS: Row[] = [
  {
    id: 1, media: "model_3d", name: "Beaver_LowPoly", pack: "forest", status: "confirmed", format: "fbx", size: mb(4.1),
    stats: { tris: 1248, materials: 2, bones: 0 }, hue: [28, 50], imported: true,
    tags: [manual("animal"), ai("lowpoly", 94), ai("creature", 81), ai("forest", 72)],
    deps: [["mat", "M_Beaver_Body", "ok"], ["tex", "T_Beaver_Albedo.png", "ok"], ["tex", "T_Beaver_Normal.png", "ok"], ["mat", "M_Beaver_Eyes", "ok"], ["tex", "T_Eyes_Albedo.png", "ok"]],
  },
  {
    id: 2, media: "model_3d", name: "Rock_Mossy_03", pack: "forest", status: "identified", format: "fbx", size: mb(1.8),
    stats: { tris: 640, materials: 1 }, hue: [95, 22],
    tags: [ai("rock", 96), ai("moss", 84), manual("environment")],
    deps: [["mat", "M_Rock_Moss", "ok"], ["tex", "T_Rock_Moss_Albedo.png", "ok"], ["tex", "cliff_rock_normal.png", 14]],
  },
  {
    id: 3, media: "model_3d", name: "Sword_Iron_02", pack: "medieval", status: "confirmed", format: "fbx", size: mb(3.2),
    stats: { tris: 2104, materials: 1 }, hue: [212, 18],
    tags: [manual("weapon"), ai("sword", 97), ai("medieval", 88)],
    deps: [["mat", "M_Iron_Sword", "ok"], ["tex", "T_Sword_Albedo.png", "ok"], ["tex", "T_Sword_Metallic.png", "miss"]],
  },
  {
    id: 4, media: "model_3d", name: "Cart_Wooden", pack: "medieval", status: "identified", format: "fbx", size: mb(6.8),
    stats: { tris: 3410, materials: 3 }, hue: [32, 45],
    tags: [ai("prop", 91), ai("wood", 87), ai("vehicle", 64)],
    deps: [["mat", "M_Wood_Planks", "ok"], ["tex", "bark_oak_albedo.png", 13], ["mat", "M_Iron_Fittings", "ok"], ["tex", "T_Iron_Rough.png", "ok"], ["mat", "M_Rope", "ok"], ["tex", "T_Rope_Albedo.png", "miss"]],
  },
  {
    id: 5, media: "model_3d", name: "SM_Asset_0117", pack: "city", status: "indexed", format: "fbx", size: mb(9.4),
    stats: { tris: 5102, materials: 4 }, hue: [38, 35],
    deps: [["mat", "PolygonCity_Mat_01", "ok"], ["tex", "tex_0042.png", 16], ["mat", "PolygonCity_Glass", "ok"], ["mat", "PolygonCity_Trim", "ok"], ["mat", "PolygonCity_Signs", "ok"], ["tex", "tex_0087.png", "miss"]],
  },
  {
    id: 6, media: "model_3d", name: "mesh_export_final2", pack: "fantasy", status: "indexed", format: "obj", size: mb(3.7),
    stats: { tris: 1922, materials: 2 }, hue: [205, 20],
    deps: [["mat", "well_stone (well.mtl)", "ok"], ["tex", "well_diffuse.png", "miss"], ["mat", "well_wood (well.mtl)", "ok"], ["tex", "well_wood_diff.png", "miss"]],
  },
  {
    id: 7, media: "model_3d", name: "Fern_Cluster_01", pack: "forest", status: "identified", format: "fbx", size: mb(0.9),
    stats: { tris: 420, materials: 1 }, hue: [122, 42],
    tags: [ai("plant", 93), ai("foliage", 90)],
    deps: [["mat", "M_Foliage", "ok"], ["tex", "T_Fern_Atlas.png", "ok"]],
  },
  {
    id: 8, media: "audio", name: "rock_pickup_01", pack: "sfx", status: "confirmed", format: "wav", size: kb(210),
    stats: { duration_s: 1.2, sample_rate_hz: 44100, channels: 1 }, imported: true,
    tags: [manual("pickup"), ai("rock", 90), ai("sfx", 95)],
  },
  {
    id: 9, media: "audio", name: "footstep_grass_03", pack: "sfx", status: "identified", format: "wav", size: kb(140),
    stats: { duration_s: 0.8, sample_rate_hz: 44100, channels: 1 },
    tags: [ai("footstep", 96), ai("grass", 90)],
  },
  {
    id: 10, media: "audio", name: "ambience_cave_loop", pack: "ambience", status: "identified", format: "ogg", size: mb(12.4),
    stats: { duration_s: 84, sample_rate_hz: 48000, channels: 2 },
    tags: [ai("ambience", 94), ai("cave", 88), manual("loop")],
  },
  {
    id: 11, media: "audio", name: "audio_23_final", pack: "ambience", status: "indexed", format: "wav", size: kb(120),
    stats: { duration_s: 0.6, sample_rate_hz: 44100, channels: 2 },
  },
  {
    id: 12, media: "audio", name: "sword_swing_02", pack: "sfx", status: "confirmed", format: "wav", size: kb(98),
    stats: { duration_s: 0.5, sample_rate_hz: 44100, channels: 1 },
    tags: [manual("whoosh"), ai("swing", 93), ai("weapon", 87)],
  },
  {
    id: 13, media: "image", name: "bark_oak_albedo", pack: "nature", status: "confirmed", format: "png", size: mb(5.2),
    stats: { width: 2048, height: 2048, pixel_format: "rgb8", color_space: "srgb" }, hue: [26, 42], imported: true,
    tags: [manual("albedo"), ai("bark", 95), ai("tileable", 82)],
  },
  {
    id: 14, media: "image", name: "cliff_rock_normal", pack: "nature", status: "identified", format: "png", size: mb(4.8),
    stats: { width: 2048, height: 2048, pixel_format: "rgb8", color_space: "linear" }, hue: [246, 55],
    tags: [ai("normalmap", 93), ai("cliff", 90)],
  },
  {
    id: 15, media: "image", name: "ui_frame_gold", pack: "uikit", status: "identified", format: "png", size: kb(240),
    stats: { width: 512, height: 512, pixel_format: "rgba8", color_space: "srgb" }, hue: [44, 60],
    // The prototype's one unreachable file (its `missing`): a scan could not find it.
    missing: "D:/Downloads/HumbleBundle/FantasyUIKit/Frames/ui_frame_gold.png",
    tags: [ai("ui", 96), ai("frame", 88), manual("gold")],
  },
  {
    id: 16, media: "image", name: "tex_0042", pack: "city", status: "indexed", format: "png", size: mb(1.1),
    stats: { width: 1024, height: 1024, pixel_format: "rgb8", color_space: "srgb" }, hue: [220, 8],
  },
  {
    id: 17, media: "image", name: "grass_tile_02", pack: "nature", status: "identified", format: "png", size: mb(2.0),
    stats: { width: 1024, height: 1024, pixel_format: "rgb8", color_space: "srgb" }, hue: [112, 45],
    tags: [ai("grass", 94), ai("tileable", 90)],
  },
  {
    id: 18, media: "model_3d", name: "untitled_scan_08", pack: "fantasy", status: "indexed", format: "obj", size: mb(4.9),
    stats: { tris: 2614, materials: 2 }, hue: [30, 40],
    deps: [["mat", "barrel_wood (untitled.mtl)", "ok"], ["tex", "barrel_diff.jpg", "ok"], ["mat", "barrel_metal (untitled.mtl)", "ok"], ["tex", "barrel_nrm.jpg", "miss"]],
  },
  {
    id: 19, media: "model_3d", name: "Rock_Mossy_L", pack: "fantasy", status: "identified", format: "obj", size: mb(1.9),
    stats: { tris: 655, materials: 1 }, hue: [96, 20],
    tags: [ai("rock", 95), ai("moss", 82)],
    deps: [["mat", "rock_moss (rock.mtl)", "ok"], ["tex", "rock_moss_diffuse.png", "ok"]],
  },
];

/** The tags the prototype applies when an unidentified asset is identified (its `aiTags`). */
export const PENDING_TAGS: Record<number, AssetTag[]> = {
  5: [ai("building", 92), ai("tavern", 77), ai("medieval", 71)],
  6: [ai("well", 89), ai("prop", 80), ai("stone", 74)],
  11: [ai("ui", 85), ai("chime", 80), ai("confirm", 66)],
  16: [ai("road", 87), ai("asphalt", 78), ai("tileable", 70)],
  18: [ai("barrel", 91), ai("prop", 85), ai("wood", 79)],
};

function links(row: Row): AssetLink[] {
  return (row.deps ?? []).map(([kind, name, state], i) => ({
    id: row.id * 100 + i,
    kind: kind === "mat" ? "uses_material" : "uses_texture",
    source: row.format === "obj" ? "mtl_sidecar" : "fbx_binding",
    state: state === "miss" ? "missing" : "resolved",
    same_pack: state === "ok",
    // A resolved edge points at an asset; the fixture gives in-pack ones a synthetic id.
    asset_id: typeof state === "number" ? state : state === "ok" ? row.id * 1000 + i : null,
    name,
    declared_path: `Textures/${name}`,
    outbound: true,
    depth: kind === "tex" ? 1 : 0,
  }));
}

function build(row: Row): AssetDetail {
  const pack = PACKS[row.pack];
  const library = LIBRARIES.find((l) => l.id === pack.library)!;
  const edges = links(row);
  return {
    id: row.id,
    uuid: `00000000-0000-4000-8000-${String(row.id).padStart(12, "0")}`,
    name: row.name,
    media_type: row.media,
    format: row.format,
    status: row.status,
    package: { id: pack.id, name: pack.name },
    tags: row.tags ?? [],
    preview_url: row.hue ? tint(...row.hue) : null,
    ...(row.missing ? { unreachable: { why: "missing", path: row.missing, library: library.name, since: null } } : {}),
    file_url: `/v1/assets/${row.id}/file`,
    source_id: library.id,
    package_id: pack.id,
    size_bytes: row.size,
    stats: row.stats,
    favorite: false,
    staged: false,
    trashed: false,
    in_pack: false,
    imported_in: row.imported ? [{ project_id: PROJECT.id, dest_path: "Assets/Imported/", changed_since: false }] : [],
    description: null,
    license: { name: pack.license },
    dependencies: { count: edges.length, asset_ids: edges.flatMap((e) => (e.asset_id == null ? [] : [e.asset_id])) },
    library: { id: library.id, name: library.name },
    links: edges,
    collection_ids: COLLECTIONS.filter((c) => c.asset_ids.includes(row.id)).map((c) => c.id),
  };
}

/** The 19 assets, in the prototype's order. A detail is a summary, so the grid takes these too. */
export const ASSETS: AssetDetail[] = ROWS.map(build);

/**
 * The prototype's material (designs 11; its `ls-material`): Forest Pack's Rock_Mossy_Mat, which the
 * 19 do not include — a specimen adds it to show the shader ball. Its maps are `MATERIAL_MAPS`.
 */
export const MATERIAL_ID = 22;
export const MATERIAL: AssetDetail = build({
  id: MATERIAL_ID, media: "material", name: "Rock_Mossy_Mat", pack: "forest", status: "identified", format: "mat", size: kb(3),
  stats: {}, hue: [95, 30],
  tags: [ai("rock", 92), ai("moss", 86)],
});

/** Rock_Mossy_Mat's maps (`asset_material_maps`): its albedo worn, its normal map named, its occlusion map not found. */
export const MATERIAL_MAPS: MaterialMaps = {
  asset_id: MATERIAL_ID,
  maps: [
    { property: "_BaseMap", texture: "T_Rock_Moss_Albedo", texture_id: 2001, state: "resolved", albedo: true },
    { property: "_BumpMap", texture: "cliff_rock_normal", texture_id: 14, state: "library", albedo: false },
    { property: "_OcclusionMap", texture: "8f3c2a9d0b1e4c7fa6d5e2b1c0a9f8e7", texture_id: null, state: "missing", albedo: false },
  ],
};

/**
 * Each asset's description (DATA-MODEL §2 `asset.description`) — the prototype's `desc`, by name.
 * Stats' heaviest assets carry it (`LibraryStats.heaviest_descriptions`).
 */
export const DESCRIPTIONS: Readonly<Record<string, string>> = {
  Beaver_LowPoly: "beaver rodent animal forest wood dam creature",
  Rock_Mossy_03: "rock stone boulder moss environment ground",
  Sword_Iron_02: "sword blade weapon iron melee medieval",
  Cart_Wooden: "cart wagon wooden vehicle prop medieval",
  SM_Asset_0117: "building house tavern city structure",
  mesh_export_final2: "well fantasy stone prop water",
  Fern_Cluster_01: "fern plant foliage green forest",
  rock_pickup_01: "rock pickup stone collect item sfx",
  footstep_grass_03: "footstep walk grass step movement",
  ambience_cave_loop: "ambience cave loop atmosphere drip echo",
  audio_23_final: "ui confirm click chime interface",
  sword_swing_02: "sword swing whoosh melee attack weapon",
  bark_oak_albedo: "bark tree oak texture wood tileable",
  cliff_rock_normal: "cliff rock normal map stone",
  ui_frame_gold: "ui frame border gold fantasy menu",
  tex_0042: "road asphalt street texture urban",
  grass_tile_02: "grass ground tile green terrain",
  untitled_scan_08: "barrel wood container prop storage",
  Rock_Mossy_L: "rock stone boulder moss large",
  thunder_distant_02: "thunder storm distant rumble weather ambience",
  SM_Gate_A: "gate fence entrance city metal",
};

/**
 * An AI search's stand-in, as the prototype's `runAI` scores it: the share of the query's words
 * (longer than two letters) found in an asset's name, description and tags, over the assets that
 * are not Unidentified — best first, those with none left out. Raw scores: the caller measures
 * each against the best it keeps (ADR-0037), as the engine measures each fused score.
 */
export function aiRanked(text: string, assets: readonly AssetDetail[] = ASSETS): { id: number; score: number }[] {
  const words = text.toLowerCase().split(/\s+/).filter((w) => w.length > 2);
  if (words.length === 0) return [];
  return assets
    .filter((a) => a.status !== "discovered" && a.status !== "indexed")
    .map((a) => {
      const hay = `${a.name} ${DESCRIPTIONS[a.name] ?? ""} ${a.tags.map((t) => t.value).join(" ")}`.toLowerCase();
      return { id: a.id, score: words.filter((w) => hay.includes(w)).length / words.length };
    })
    .filter((r) => r.score > 0)
    .sort((x, y) => y.score - x.score);
}

/**
 * The packs as `package_overview` answers them, summed from the assets above — publisher being the
 * library's name, as the prototype's Packages screen groups them. Every archive is present and
 * extracted, and nothing is pinned or kept: the prototype's fresh page.
 */
/**
 * The other packs' copies the duplicate review compares with (the prototype's `dupExtras`): not in
 * the library's 19, drawn with the look of the asset each copies. The engine's fixture builds the
 * same with `fixture-catalog --duplicates`.
 */
export const COPIES: AssetDetail[] = (
  [
    { id: 101, media: "model_3d", name: "Sword_Iron_02", pack: "fantasy", status: "identified", format: "fbx", size: mb(3.2), stats: { tris: 2104, materials: 1 }, hue: [212, 18], tags: [ai("sword", 95), ai("weapon", 90)] },
    { id: 102, media: "image", name: "Grass_Ground_D", pack: "city", status: "indexed", format: "tga", size: mb(1.4), stats: { width: 1024, height: 1024, pixel_format: "rgb8", color_space: "srgb" }, hue: [112, 45] },
    { id: 103, media: "image", name: "grass_tile_02_old", pack: "fantasy", status: "identified", format: "png", size: mb(0.6), stats: { width: 512, height: 512, pixel_format: "rgb8", color_space: "srgb" }, hue: [112, 45], tags: [ai("grass", 91), ai("ground", 77)] },
    { id: 104, media: "audio", name: "rock_pickup_01", pack: "ambience", status: "identified", format: "wav", size: kb(210), stats: { duration_s: 1.2, sample_rate_hz: 44100, channels: 1 }, tags: [ai("rock", 88), ai("stone", 71)] },
  ] satisfies Row[]
).map(build);

/** The prototype's four duplicate groups (`dupGroups`): members keeper first, as the engine answers them. */
export const DUPLICATE_GROUPS: { kind: "exact" | "near"; key: string; reason: string; similarity: number | null; members: number[] }[] = [
  { kind: "near", key: "g1", reason: "perceptual hash · 96% similar · different packs", similarity: 96, members: [2, 19] },
  { kind: "exact", key: "g2", reason: "BLAKE3 · byte-identical · 2 libraries", similarity: null, members: [3, 101] },
  { kind: "near", key: "g3", reason: "perceptual hash · 94% similar · 3 packs", similarity: 94, members: [17, 102, 103] },
  { kind: "exact", key: "g4", reason: "BLAKE3 · byte-identical · 2 libraries", similarity: null, members: [8, 104] },
];

/**
 * SIMILAR IN YOUR HOARD's stand-in for `similar_assets` (limit 3): the first three of `similarTo`.
 */
export function nearestTo(id: number): { assets: AssetDetail[]; scores: number[]; embedded: boolean } {
  const all = similarTo(id);
  return { assets: all.assets.slice(0, 3), scores: all.scores.slice(0, 3), embedded: all.embedded };
}

/**
 * Find similar's stand-in for `similar_assets` (limit 50): Beaver_LowPoly's nine, nearest first,
 * with the scores the prototype's `simRank` gives them; any other asset gets the identified assets
 * of its embedding space; an Unidentified one is not encoded. ambience_cave_loop is the prototype's
 * asset that sits apart — a long loop among one-shot effects: encoded, and nothing near it.
 */
export function similarTo(id: number): { assets: AssetDetail[]; scores: number[]; embedded: boolean } {
  const self = ASSETS.find((a) => a.id === id);
  if (!self || self.status === "indexed" || self.status === "discovered") return { assets: [], scores: [], embedded: false };
  const space = (a: AssetDetail) => (a.media_type === "audio" ? "audio" : "visual");
  const drawn: Record<number, [string, number][]> = {
    1: [["Cart_Wooden", 0.91], ["bark_oak_albedo", 0.81], ["ui_frame_gold", 0.78], ["Rock_Mossy_L", 0.75], ["Rock_Mossy_03", 0.74], ["Fern_Cluster_01", 0.68], ["grass_tile_02", 0.62], ["Sword_Iron_02", 0.5], ["cliff_rock_normal", 0.5]],
  };
  if (self.name === "ambience_cave_loop") return { assets: [], scores: [], embedded: true };
  const named = drawn[id];
  if (named) return { assets: named.map(([n]) => ASSETS.find((a) => a.name === n)!), scores: named.map(([, s]) => s), embedded: true };
  const near = ASSETS.filter((a) => a.id !== id && space(a) === space(self) && (a.status === "identified" || a.status === "confirmed"));
  return { assets: near, scores: near.map((_, i) => Math.max(0.5, 0.9 - i * 0.05)), embedded: true };
}

export const PACKAGE_ROWS: PackageRow[] = Object.values(PACKS).map((p) => {
  const of = ASSETS.filter((a) => a.package?.id === p.id);
  const sum = (list: readonly AssetDetail[], f: (a: AssetDetail) => number) => list.reduce((n, a) => n + f(a), 0);
  const types = [...new Set(of.map((a) => a.media_type))];
  return {
    id: p.id,
    name: p.name,
    publisher: LIBRARIES.find((l) => l.id === p.library)?.name ?? "Unknown publisher",
    license: p.license,
    category: null,
    count: of.length,
    unidentified: of.filter((a) => a.status === "discovered" || a.status === "indexed").length,
    bytes: sum(of, (a) => a.size_bytes),
    triangles: sum(of, (a) => a.stats.tris ?? 0),
    by_type: types.map((media_type) => {
      const t = of.filter((a) => a.media_type === media_type);
      return { media_type, count: t.length, bytes: sum(t, (a) => a.size_bytes), triangles: sum(t, (a) => a.stats.tris ?? 0), duration_ms: sum(t, (a) => (a.stats.duration_s ?? 0) * 1000) };
    }),
    pinned: false,
    keep_cached: false,
    package_path: `C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x/${p.name}.unitypackage`,
    // The prototype's cache (designs 3 §4): Nature Textures' .unitypackage is gone; RPG SFX is indexed in place, never unpacked.
    archive_present: p.name !== "Nature Textures",
    extracted: p.name !== "RPG SFX",
  };
});
/**
 * The prototype's Unity Assets cards: two .unitypackage archives added to the library as their own
 * entries. Not packs of the 19 assets — the prototype's Unity screen lists archives of its own.
 * Each states the version its card line shows ("Synty Studios · v1.14").
 */
export const UNITY_ROWS: PackageRow[] = [
  { id: 101, name: "POLYGON - City Pack", publisher: "Synty Studios", version: "1.14", category: null, count: 1240, unidentified: 0, bytes: mb(412), triangles: 0, by_type: [{ media_type: "model_3d", count: 1240, bytes: mb(412), triangles: 0, duration_ms: 0 }], pinned: true, keep_cached: false, package_path: "Asset Store-5.x/Synty Studios/POLYGON City Pack.unitypackage", archive_present: true, extracted: false },
  { id: 102, name: "GDC Game Audio Bundle", publisher: "Sonniss", version: "2024", category: null, count: 2100, unidentified: 0, bytes: mb(640), triangles: 0, by_type: [{ media_type: "audio", count: 2100, bytes: mb(640), triangles: 0, duration_ms: 0 }], pinned: true, keep_cached: false, package_path: "Asset Store-5.x/Sonniss/GDC Game Audio Bundle.unitypackage", archive_present: true, extracted: false },
];

/**
 * A pack's §15 extras as `package_details` answers them, from the 19: its tags by use (then name,
 * twelve at most), its three largest assets, and how many of it are imported (the prototype's
 * `imported` flag) — into the active project, MyRPG.
 */
export function packageDetails(packageId: number): PackageDetails {
  const of = ASSETS.filter((a) => a.package?.id === packageId);
  const counts = new Map<string, number>();
  for (const a of of) for (const t of a.tags) counts.set(t.value, (counts.get(t.value) ?? 0) + 1);
  const imported = of.filter((a) => a.imported_in.length > 0).length;
  return {
    package_id: packageId,
    tags: [...counts]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, 12)
      .map(([tag, count]) => ({ tag, count })),
    heaviest: [...of].sort((a, b) => b.size_bytes - a.size_bytes).slice(0, 3),
    imported_to_active: imported,
    imported_anywhere: imported,
    active_project: PROJECT.name,
  };
}

/**
 * The Folders view's levels as `library_folders` answers them, from the 19: the top holds the
 * libraries, a library its packs by name (the prototype's folders are library → pack, the depth
 * its sample has), a pack nothing below it. Keyed as `features/library/folders.ts` keys a place.
 */
export function folderLevels(assets: readonly AssetDetail[] = ASSETS): Map<string, LibraryFolders[]> {
  const levels = new Map<string, LibraryFolders[]>();
  const inLibrary = (id: number) => assets.filter((a) => a.library.id === id);
  const packsIn = (id: number) => [...new Set(inLibrary(id).map((a) => a.package?.name ?? ""))].filter(Boolean).sort((a, b) => a.localeCompare(b));
  levels.set("top", [
    {
      direct: 0,
      recursive: assets.length,
      path: "",
      library_id: null,
      total: LIBRARIES.length,
      next_offset: null,
      // A library's folders are its packs (the prototype's `packsOf`): its tile says how many.
      folders: LIBRARIES.map((l) => ({ library_id: l.id, path: "", name: l.name, direct: 0, recursive: inLibrary(l.id).length, has_children: true, folders: packsIn(l.id).length })),
    },
  ]);
  for (const l of LIBRARIES) {
    const packs = packsIn(l.id);
    const held = (pack: string) => inLibrary(l.id).filter((a) => a.package?.name === pack).length;
    levels.set(`${l.id}:`, [
      {
        direct: 0,
        recursive: inLibrary(l.id).length,
        path: "",
        library_id: l.id,
        total: packs.length,
        next_offset: null,
        folders: packs.map((pack) => ({ library_id: l.id, path: pack, name: pack, direct: held(pack), recursive: held(pack), has_children: false, folders: 0 })),
      },
    ]);
    for (const pack of packs) levels.set(`${l.id}:${pack}`, [{ direct: held(pack), recursive: held(pack), path: pack, library_id: l.id, total: 0, next_offset: null, folders: [] }]);
  }
  return levels;
}

/**
 * The namespace each of the prototype's sample tags is stored in (its `tagNs`): the 19 carry bare
 * names, and the tag editor shows a tag **as stored** — `subject:rock`. Anything not listed is `free`.
 */
const TAG_NAMESPACES: Record<string, string> = {
  ...Object.fromEntries("animal creature rock sword weapon building tavern plant well barrel pickup footstep bark cliff frame road grass cart".split(" ").map((t) => [t, "subject"])),
  ...Object.fromEntries("prop hero-prop environment ui sfx".split(" ").map((t) => [t, "usage"])),
  ...Object.fromEntries("lowpoly medieval fantasy tileable trim-sheet".split(" ").map((t) => [t, "style"])),
  ...Object.fromEntries("moss wood stone gold albedo normalmap asphalt".split(" ").map((t) => [t, "material"])),
  ...Object.fromEntries("forest cave".split(" ").map((t) => [t, "mood"])),
  ...Object.fromEntries("ambience loop loopable whoosh swing chime confirm".split(" ").map((t) => [t, "audio"])),
};
export const tagNamespace = (value: string): string => TAG_NAMESPACES[value] ?? "free";

/** The asset with each tag in the namespace the prototype stores it in — what the tag editor's specimen edits. */
export function asStored<A extends { tags: AssetTag[] }>(asset: A): A {
  return { ...asset, tags: asset.tags.map((t) => ({ ...t, namespace: tagNamespace(t.value) })) };
}

/** The tags the prototype's tag editor offers after the person's traits, with how many of the 19 carry each. */
export const OFFERED_TAGS = ["rock", "prop", "medieval", "stone"].map((value) => ({
  namespace: tagNamespace(value),
  value,
  count: ASSETS.filter((a) => a.tags.some((t) => t.value === value)).length,
}));

/** The band Quick Look's waveform is drawn in, in px: the prototype states bar heights in px. */
const WAVE_BAND = 130;

/**
 * A sound's waveform as 30 peaks, each a share of the band — the prototype's own generator
 * (`qlWave`: a seeded LCG under a half-sine envelope), so a specimen draws the bars the prototype
 * draws for the same asset. A stand-in: the app's peaks come from the audio itself.
 */
export function wavePeaks(id: number, bars = 30): number[] {
  let seed = (id * 48271) >>> 0;
  const next = () => {
    seed = (seed * 1664525 + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  return Array.from({ length: bars }, (_, i) => {
    const envelope = Math.sin(((i + 1) / bars) * Math.PI);
    return Math.round(12 + (next() * 0.7 + envelope * 0.5) * 100) / WAVE_BAND;
  });
}

const count = (status: AssetStatus[]) => ASSETS.filter((a) => status.includes(a.status)).length;

/** The shell's data in the prototype's `library` state, derived from the assets above. */
export function shellData(): ShellData {
  const unidentified = count(["discovered", "indexed"]);
  return {
    route: "library",
    badges: { identify: unidentified, duplicates: 1, trash: 0 },
    mode: "tags",
    query: "",
    category: "all",
    health: { identified: ASSETS.length - unidentified, total: ASSETS.length },
    project: { name: PROJECT.name, engine: PROJECT_ENGINE_LABEL, color: "var(--ls-success)" },
    device: "RTX 4070",
    status: {
      value: "all",
      counts: { all: ASSETS.length, unidentified, identified: count(["identified"]), confirmed: count(["confirmed"]) },
    },
    libraries: {
      value: "all",
      options: [
        { id: "all", label: "All libraries", count: ASSETS.length },
        ...LIBRARIES.map((l) => ({ id: String(l.id), label: l.name, count: l.count })),
      ],
    },
  };
}
