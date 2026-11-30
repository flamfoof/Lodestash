// The City Pack's archive as the prototype samples it (`packArchive` in Lodestash Prototype.dc.html;
// plan 2026-11-25-v2-designs-2 §1): `Assets/PolygonCity` with Audio 3, Documentation 2, Materials 6,
// Models 612, Prefabs 598, Scripts 2, Textures 95 — 1,318 entries, so the first page is 500. Its
// named entries come first in their folder; the rest are generated from the prototype's own seed,
// so the list reads the same. Two entries are extracted already. For the gallery only.

import type { PackDirNode, PackEntries, PackEntry, PackEntryDependencies, PackEntryHierarchy, PackEntryText, Waveform } from "../api/generated";
import { tint } from "./library";

const ROOT = "Assets/PolygonCity";
type Kind = "audio" | "other" | "material" | "model" | "prefab" | "script" | "texture";
type Named = [name: string, size: string, third?: string];
/** Where the City Pack's model entries' asset ids start (each is this plus its place in the archive). */
export const CITY_MODEL_IDS = 90_000;

const FOLDERS: [name: string, count: number, ext: string, kind: Kind, prefix: string, named: Named[]][] = [
  ["Audio", 3, "wav", "audio", "sfx_city", [["amb_city_traffic_loop.wav", "1.9 MB", "0:21"], ["sfx_car_horn_01.wav", "96 KB", "0:01"], ["sfx_door_metal.wav", "142 KB", "0:02"]]],
  ["Documentation", 2, "pdf", "other", "doc", [["package.json", "1 KB"], ["PolygonCity_Readme.pdf", "2.4 MB"]]],
  ["Materials", 6, "mat", "material", "PolygonCity_Mat", [["PolygonCity_Glass.mat", "3 KB"], ["PolygonCity_Mat_01.mat", "3 KB"]]],
  ["Models", 612, "fbx", "model", "SM_Bld_Block", [["SM_Bld_Skyscraper_01.fbx", "2.1 MB"], ["SM_Prop_Streetlight.fbx", "184 KB"]]],
  ["Prefabs", 598, "prefab", "prefab", "SM_Bld_Block", [["SM_Bld_Skyscraper_01.prefab", "820 KB"]]],
  ["Scripts", 2, "cs", "script", "Script", [["CameraOrbit.cs", "4 KB"], ["LODSwitcher.cs", "2 KB"]]],
  ["Textures", 95, "png", "texture", "PolygonCity_Texture", [["PolygonCity_Texture_01.png", "1.3 MB", "1024²"], ["PolygonCity_Texture_02_Emissive.png", "860 KB", "1024²"]]],
];
const EXTRACTED = new Set([`${ROOT}/Models/SM_Bld_Skyscraper_01.fbx`, `${ROOT}/Textures/PolygonCity_Texture_01.png`]);
const MEDIA: Record<Kind, string | null> = { audio: "audio", material: "material", model: "model_3d", texture: "texture", other: null, prefab: null, script: null };
/** What the prototype's dependency walk answers per kind: how many, whether it finished, how many leave the pack. */
const DEPS: Partial<Record<Kind, { n: number; complete: boolean; outside: number }>> = {
  model: { n: 3, complete: true, outside: 0 },
  prefab: { n: 24, complete: false, outside: 2 },
  material: { n: 2, complete: true, outside: 1 },
};

/** "1.9 MB" / "184 KB" as bytes `formatBytes` writes back the same. */
function bytes(size: string): number {
  const [n, unit] = size.split(" ");
  return Math.round(Number(n) * (unit === "MB" ? 1024 * 1024 : 1024));
}

function build() {
  // The prototype's generator, seeded from the pack's id there ("ul1").
  let seed = 0;
  for (const ch of "ul1") seed = (seed * 31 + ch.charCodeAt(0)) >>> 0;
  const rnd = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  const sized = (kind: Kind): string => {
    if (kind === "model") return `${(0.1 + rnd() * 3.4).toFixed(1)} MB`;
    if (kind === "texture") return `${(0.2 + rnd() * 2.6).toFixed(1)} MB`;
    if (kind === "audio") return `${Math.round(40 + rnd() * 900)} KB`;
    if (kind === "prefab") return `${Math.round(8 + rnd() * 900)} KB`;
    return `${Math.round(1 + rnd() * 6)} KB`;
  };
  const third = (kind: Kind): string => (kind === "audio" ? `0:0${1 + Math.floor(rnd() * 8)}` : kind === "texture" ? ["512²", "1024²", "2048²"][Math.floor(rnd() * 3)] : "");
  const total = FOLDERS.reduce((n, f) => n + f[1], 0);
  const folders: PackDirNode[] = ROOT.split("/").map((name, i, parts) => ({ path: parts.slice(0, i + 1).join("/"), name, depth: i + 1, direct: 0, recursive: total, has_children: true }));
  const entries: PackEntry[] = [];
  const kinds = new Map<string, Kind>();
  for (const [name, count, ext, kind, prefix, named] of FOLDERS) {
    const path = `${ROOT}/${name}`;
    folders.push({ path, name, depth: 3, direct: count, recursive: count, has_children: false });
    for (let i = 0; i < count; i++) {
      const n = named[i];
      const file = n ? n[0] : `${prefix}_${String(i + 1).padStart(3, "0")}.${ext}`;
      const k: Kind = n && ["json", "pdf", "txt"].includes(file.split(".").pop()!) ? "other" : kind;
      const size = n ? n[1] : sized(k);
      const t = n ? (n[2] ?? "") : third(k);
      const pathname = `${path}/${file}`;
      const px = t.endsWith("²") ? Number(t.slice(0, -1)) : null;
      const [m, s] = t.includes(":") ? t.split(":").map(Number) : [0, 0];
      kinds.set(pathname, k);
      entries.push({
        guid: `city-${entries.length.toString(16).padStart(4, "0")}`,
        pathname,
        size_bytes: bytes(size),
        extracted: EXTRACTED.has(pathname),
        media_type: MEDIA[k],
        duration_ms: t.includes(":") ? (m * 60 + s) * 1000 : null,
        width_px: px,
        height_px: px,
        color_space: k === "texture" ? "srgb" : null,
        // The City Pack is indexed in place: a model entry is an asset of the catalog's, still in
        // the archive — its mesh is the asset's (designs 11: orbitable before extraction).
        asset_id: k === "model" ? CITY_MODEL_IDS + entries.length : null,
      });
    }
  }
  return { total, folders, entries, kinds };
}

const ARCHIVE = build();
export const CITY_PAGE = 500;

/** `package_entries`' first page with no folder: the archive's folders and its entry count. */
export const cityTree = { total: ARCHIVE.total, folders: ARCHIVE.folders };

/** `package_entries`: a page of the entries at or under `folder`. */
export function cityEntries(packageId: number, folder: string | null, offset: number): PackEntries {
  const listed = ARCHIVE.entries.filter((e) => folder === null || e.pathname!.startsWith(`${folder}/`));
  const entries = listed.slice(offset, offset + CITY_PAGE);
  return { package_id: packageId, total: listed.length, entries, next_offset: offset + CITY_PAGE < listed.length ? offset + CITY_PAGE : null };
}

/** An entry by its file name (the specimen's starting point names what is ticked and shown). */
export const cityEntry = (name: string): PackEntry => ARCHIVE.entries.find((e) => e.pathname!.endsWith(`/${name}`))!;

/** `package_entry_dependencies`, as the prototype's sample answers it for the entry's kind. */
export function cityDependencies(packageId: number, entry: PackEntry): PackEntryDependencies {
  const d = DEPS[ARCHIVE.kinds.get(entry.pathname!)!] ?? { n: 0, complete: true, outside: 0 };
  const others = ARCHIVE.entries.filter((e) => e.guid !== entry.guid && e.media_type === "texture").slice(0, d.n);
  return { package_id: packageId, guid: entry.guid, entries: others, outside: d.outside, complete: d.complete };
}

/** `package_entry_waveform`: the prototype's 24 bars for the entry's name, each a share of the band. */
export function cityWave(entry: PackEntry): Waveform {
  const name = entry.pathname!.split("/").pop()!;
  return { duration_s: (entry.duration_ms ?? 1000) / 1000, peaks: Array.from({ length: 24 }, (_, i) => (18 + Math.round(Math.abs(Math.sin(i * 0.9 + name.length)) * 82)) / 100) };
}

/** `package_entry_preview`: a flat tint for what the engine draws (a model's still, a texture). */
export function cityPreview(entry: PackEntry): string | null {
  return entry.media_type === "model_3d" ? tint(214, 16) : entry.media_type === "texture" ? tint(32, 38) : null;
}

/** The prototype's sample hierarchies (`pbTreeOf`): `[depth, name, components, nested prefab?]`. */
const TREES: Record<string, [number, string, string[], boolean?][]> = {
  "SM_Bld_Skyscraper_01.prefab": [
    [0, "SM_Bld_Skyscraper_01", ["MeshFilter", "MeshRenderer", "MeshCollider"]],
    [1, "LOD0", ["MeshRenderer"]],
    [1, "LOD1", ["MeshRenderer"]],
    [1, "LOD2", ["MeshRenderer"]],
    [1, "Roof", []],
    [2, "Antenna", ["MeshRenderer"]],
    [2, "Water_Tank", ["MeshRenderer", "BoxCollider"]],
    [2, "SM_Prop_Streetlight", [], true],
    [1, "Entrance", []],
    [2, "Door_L", ["MeshRenderer"]],
    [2, "Door_R", ["MeshRenderer"]],
    [2, "Door_Trigger", ["BoxCollider", "LODSwitcher"]],
  ],
};

/** `package_entry_hierarchy`: the prototype's sample for a prefab entry (`pbTreeOf`). */
export function cityHierarchy(packageId: number, entry: PackEntry): PackEntryHierarchy {
  const name = entry.pathname!.split("/").pop()!;
  const nodes: [number, string, string[], boolean?][] = TREES[name] ?? [
    [0, name.replace(/\.prefab$/, ""), ["MeshFilter", "MeshRenderer"]],
    [1, "LOD0", ["MeshRenderer"]],
    [1, "LOD1", ["MeshRenderer"]],
  ];
  return {
    package_id: packageId,
    guid: entry.guid,
    nodes: nodes.map(([depth, n, components, instance]) => ({ depth, name: n, components, more_components: 0, instance: !!instance, source_guid: null })),
    total: nodes.length,
  };
}

/** The prototype's sample texts (`pbTextOf`). */
const TEXTS: Record<string, string[]> = {
  "CameraOrbit.cs": [
    "using UnityEngine;",
    "",
    "namespace PolygonCity",
    "{",
    "    /// Orbits the camera around the city block.",
    "    public class CameraOrbit : MonoBehaviour",
    "    {",
    "        public Transform target;",
    "        public float distance = 24f;",
    "        public float speed = 12f;",
    "",
    "        void LateUpdate()",
    "        {",
    "            transform.RotateAround(target.position, Vector3.up, speed * Time.deltaTime);",
    "            transform.LookAt(target);",
    "        }",
    "    }",
    "}",
  ],
  "LODSwitcher.cs": [
    "using UnityEngine;",
    "",
    "public class LODSwitcher : MonoBehaviour",
    "{",
    "    public LODGroup group;",
    "",
    "    void OnTriggerEnter(Collider other) => group.ForceLOD(0);",
    "    void OnTriggerExit(Collider other) => group.ForceLOD(-1);",
    "}",
  ],
  "package.json": ["{", '  "name": "com.syntystudios.polygoncity",', '  "version": "1.4.0",', '  "displayName": "POLYGON - City Pack"', "}"],
};
const LANGUAGES: Record<string, string> = { cs: "C#", json: "JSON", txt: "text", shader: "shader" };

/** `package_entry_text`: the prototype's sample for a script or text entry (`pbTextOf`). */
export function cityText(packageId: number, entry: PackEntry): PackEntryText {
  const name = entry.pathname!.split("/").pop()!;
  const lines = TEXTS[name] ?? [`// ${name}`];
  return {
    package_id: packageId,
    guid: entry.guid,
    language: LANGUAGES[name.split(".").pop()!] ?? "text",
    text: `${lines.join("\n")}\n`,
    lines: lines.length,
    truncated: false,
    size_bytes: entry.size_bytes ?? 0,
  };
}
