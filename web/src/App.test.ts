import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createClient } from "./api/client";
import { OPERATIONS } from "./api/generated";
import { FakeEventSource, FakeFetch, settle, type Reply, type Sent } from "./api/test/fakes";
import App from "./App.svelte";
import { keymap } from "./app/keymap.svelte";
import { createServices, type Services } from "./app/services.svelte";
import type { ImportBatch, PackageRow, ProjectFolder, ProjectInfo } from "./api/generated";
import { ASSETS, LIBRARIES, PACKAGE_ROWS, PROJECT, TRAITS, packageDetails } from "./fixtures/library";

// The app on a scripted engine: the fixture's assets answered as the operations answer them.
// What the real engine does with them is the app gate's (`web/e2e/gate.mjs --app`); this is the
// wiring the gate cannot easily force — the engine screen's states, and a write that fails.

let net: FakeFetch;
let services: Services;
let app: ReturnType<typeof mount> | null = null;
let detachKeys: () => void;
let server: {
  favorites: Set<number>;
  staged: Set<number>;
  gen: number;
  failWrites: Reply | null;
  prefs: Record<string, unknown>;
  jobs: { active: unknown[]; recent: unknown[] };
  recovered: string | null;
  /** What the folder dialog answers: a path, null (cancelled), or a refusal. */
  picked: string | null | Reply;
  /** Removed assets (the Trash), and those Delete would refuse, with the reason. */
  trashed: Set<number>;
  blocked: Map<number, string>;
  /** Assets whose file was deleted: in neither the library nor the Trash. */
  deleted: Set<number>;
  /** What `delete_asset_files` answers per asset; `deleted` unless said otherwise. */
  outcome: Map<number, { result: string; reason?: string }>;
  /** Assets identified since the test began (their status, as the engine would now answer it). */
  identified: Set<number>;
  /** Assets the person confirmed since the test began (`set_confirmed`). */
  confirmed: Set<number>;
  /** What `cloud_run_estimate` answers. */
  estimate: Record<string, unknown>;
  /** What `storage_usage` answers; unset, the route is not served. */
  storage?: Record<string, unknown>;
  /** `package_overview`'s rows, and what the file dialog answers (as `picked`). */
  packs: PackageRow[];
  pickedFile: string | null | Reply;
};

/** The registered projects and their import runs, as `list_projects` / `recent_imports` answer them. */
let wire: { projects: ProjectInfo[]; batches: ImportBatch[]; candidates: ProjectFolder[] } = { projects: [], batches: [], candidates: [] };
/**
 * A first run (UI-SPEC §1): no library, the panel not skipped. `sources` are the libraries
 * `list_sources` answers (added by `add_source`), `settings` what `update_settings` stored.
 */
let firstRun: { on: boolean; sources: { id: number; name: string; kind: string; root_path: string; state: string; watch_enabled: boolean; asset_count: number; last_seen_at: null; last_scanned_at: null; excludes: number; missing: number }[]; settings: Record<string, unknown>; candidates: { path: string; packs: number }[] } = { on: false, sources: [], settings: {}, candidates: [] };
/**
 * Missing files of library 1 (UI-SPEC §11.1), what `relink_asset_preview` answers per path, and the
 * assets whose summary says their file cannot be reached (cleared by a relink).
 */
let lost: {
  files: { asset_id: number; name: string; rel_path: string; media_type: string; size_bytes: number }[];
  verdicts: Record<string, Record<string, unknown>>;
  unreachable?: Map<number, { why: string; path: string; library: string; since: number | null }>;
  /** Library 1's folder cannot be reached (its `state`). */
  away?: boolean;
  /** What `relink_folder_preview` answers per path typed (designs 12 §2). */
  folders?: Record<string, Record<string, unknown>>;
} = { files: [], verdicts: {} };
/** The drop waiting on the window, as `dropped_paths` answers it (UI-SPEC §0.6); null: none. */
let dropped: { id: number; items: { path: string; verdict: string; library: string | null }[]; more: number } | null = null;

/** Tags, collections and neighbours the tests below change (`tag_assets`, `collection_add`, `similar_assets`). */
let shelf: { tags: Map<number, { namespace: string; value: string; source: string; confidence?: number | null }[]>; collections: { id: number; name: string }[]; members: Map<number, Set<number>>; similar: { assets: number[]; embedded: boolean }; traits?: typeof TRAITS; vocabTags?: typeof TRAITS } = { tags: new Map(), collections: [{ id: 1, name: "Dungeon tileset picks" }], members: new Map(), similar: { assets: [], embedded: false } };
const row = (a: (typeof ASSETS)[number]) => ({
  ...a,
  tags: shelf.tags.get(a.id) ?? a.tags,
  status: server.confirmed.has(a.id) ? "confirmed" : server.identified.has(a.id) ? "identified" : a.status,
  favorite: server.favorites.has(a.id),
  staged: server.staged.has(a.id),
  trashed: server.trashed.has(a.id),
  delete_blocked: server.blocked.get(a.id) ?? null,
  ...(lost.unreachable?.has(a.id) ? { unreachable: lost.unreachable.get(a.id) } : {}),
});
const page = (ids: number[]) => ASSETS.filter((a) => ids.includes(a.id) && !server.trashed.has(a.id) && !server.deleted.has(a.id)).map(row);
const pathOf = (id: number) => `D:\\Libraries\\${ASSETS.find((a) => a.id === id)!.name}`;

const MODELS = OPERATIONS.models_status.path;

/** A pack's archive as `package_entries` lists it, cut into pages of at most `ENTRY_PAGE_CUT`. */
const ENTRIES = [
  { guid: "g1", pathname: "Assets/Forest/Beaver_LowPoly.fbx", size_bytes: 4300000, extracted: true, asset_id: 1, media_type: "model_3d" },
  { guid: "g2", pathname: "Assets/Forest/Fern_Cluster_01.fbx", size_bytes: 940000, extracted: false, asset_id: 7, media_type: "model_3d" },
  { guid: "g4", pathname: "Assets/Forest/Moss_Albedo.png", size_bytes: 120000, extracted: false, media_type: "texture", width_px: 2048, height_px: 2048 },
  { guid: "g3", pathname: "Assets/Forest/Rocks/Rock_Mossy_03.fbx", size_bytes: 1900000, extracted: false, asset_id: 2, media_type: "model_3d" },
  { guid: "g5", pathname: "Assets/Forest/Rocks/RockSpawner.cs", size_bytes: 2000, extracted: false, media_type: null },
];
const ENTRY_FOLDERS = [
  { path: "Assets", name: "Assets", depth: 1, direct: 0, recursive: 5, has_children: true },
  { path: "Assets/Forest", name: "Forest", depth: 2, direct: 3, recursive: 5, has_children: true },
  { path: "Assets/Forest/Rocks", name: "Rocks", depth: 3, direct: 2, recursive: 2, has_children: false },
];
let ENTRY_PAGE_CUT = 500;
/** The models `models_status` answers as installed (none: AI search has nothing to run on). */
let installed: string[] = [];
const STAGE = OPERATIONS.stage_assets.path;

function respond(req: Sent): Reply | undefined {
  const path = req.url.split("?")[0];
  const gen = server.gen;
  if (firstRun.on && path === "/v1/library/counts")
    return { json: { total: 0, unidentified: 0, identified: 0, confirmed: 0, favorites: 0, trashed: 0, staged: 0, in_pack: 0, duplicate_groups: 0, tabs: [], media_types: [], libraries: [], tags: [] }, gen };
  if (path === "/v1/status") return { json: { state: "ready", config_recovered: server.recovered } };
  if (path === "/v1/status/dismiss-config-recovered") {
    server.recovered = null;
    return { json: { state: "ready", config_recovered: null } };
  }
  if (path === "/v1/ui-prefs") {
    if (req.method === "PUT") Object.assign(server.prefs, req.body);
    return { json: server.prefs, gen };
  }
  if (path === "/v1/jobs") return { json: server.jobs };
  if (path === "/v1/jobs/x1")
    return { json: { job_id: "x1", kind: "export", state: "done", progress: 1, summary: "Export 1 asset(s)", result: { written: 3, in_pack: 1, unreachable: 1, missing: 2, dest_path: "D:/Exports/Forest", dependencies_added: 2, dependencies_included: true, requested_dependencies: true } } };
  if (path === MODELS) return { json: { device: "cpu", models: installed.map((id) => ({ id, label: id, installed: true, size_mb: 1 })), models_dir: null }, gen };
  if (path === "/v1/system/pick-folder") return typeof server.picked === "object" && server.picked !== null ? server.picked : { json: { path: server.picked } };
  if (path === "/v1/export") return { status: 202, json: { job_id: "x1", kind: "export", state: "queued", progress: 0, summary: "Export 1 asset" } };
  if (path === "/v1/identify") {
    const ids = (req.body as { asset_ids: number[] }).asset_ids;
    const job = { job_id: "j1", kind: "identify", label: `Identify ${ids.length} asset`, origin: "user", state: "running", done: 0, total: ids.length, cancellable: true };
    server.jobs = { active: [job], recent: [] };
    return { status: 202, json: { job_id: "j1", kind: "identify", state: "running", progress: 0, summary: job.label } };
  }
  if (path === "/v1/jobs/j1/cancel") {
    server.jobs = { active: [], recent: [] };
    return { json: { job_id: "j1", kind: "identify", state: "cancelled", progress: 0, summary: "Identify 1 asset" } };
  }
  if (path === "/v1/library/counts")
    return {
      json: { total: 19, unidentified: 5, identified: 9, confirmed: 5, favorites: server.favorites.size, trashed: server.trashed.size, staged: server.staged.size, in_pack: 0, duplicate_groups: 1, tabs: [], media_types: [], libraries: LIBRARIES, tags: [{ key: "rock", count: 3 }] },
      gen,
    };
  if (path === "/v1/settings" && firstRun.on) {
    if (req.method === "PUT") firstRun.settings = req.body as Record<string, unknown>;
    return { json: firstRun.settings, gen };
  }
  if (firstRun.on && path === "/v1/sources" && req.method === "POST") {
    const p = (req.body as { path: string }).path;
    firstRun.sources.push({ id: 10 + firstRun.sources.length, name: p.split(/[\\/]/).at(-1)!, kind: "folder", root_path: p, state: "available", watch_enabled: true, asset_count: 0, last_seen_at: null, last_scanned_at: null, excludes: 0, missing: 0 });
    return { status: 202, json: { job_id: `scan-${firstRun.sources.length}`, kind: "scan", state: "queued", progress: 0, summary: `Scan ${p}` } };
  }
  if (firstRun.on && path === "/v1/sources") return { json: { sources: firstRun.sources }, gen };
  if (firstRun.on && path === "/v1/unity-cache/candidates") return { json: { candidates: firstRun.candidates }, gen };
  if (path === "/v1/sources" && (lost.files.length || lost.away))
    return { json: { sources: [{ id: 1, name: "Synty", kind: "folder", root_path: "D:\\Libraries", state: lost.away ? "unavailable" : "available", watch_enabled: true, asset_count: 3, last_seen_at: null, last_scanned_at: null, excludes: 0, missing: lost.files.length }] }, gen };
  if (path === "/v1/sources/1/relink-preview") return { json: { matched: 3, total: 3 }, gen };
  if (path === "/v1/sources/1/relink") {
    lost.away = false;
    return { json: { op_id: null, changed: 3, gen: ++server.gen } };
  }
  if (path === "/v1/sources/1/missing") return { json: { source_id: 1, total: lost.files.length, files: lost.files }, gen };
  if (path === "/v1/sources/1/relink-folder-preview") return { json: lost.folders?.[new URL(req.url, "http://x").searchParams.get("path") ?? ""], gen };
  if (path === "/v1/sources/1/relink-folder") {
    const v = lost.folders?.[(req.body as { path: string }).path];
    lost.files = lost.files.filter((f) => f.name.includes("bronze"));
    return { json: { op_id: null, changed: (v?.matched as number) ?? 0, gen: ++server.gen } };
  }
  if (/^\/v1\/assets\/\d+\/relink-preview$/.test(path)) return { json: lost.verdicts[new URL(req.url, "http://x").searchParams.get("path") ?? ""], gen };
  if (/^\/v1\/assets\/\d+\/relink$/.test(path)) {
    lost.files = [];
    lost.unreachable?.delete(Number(path.split("/")[3]));
    return { json: { op_id: null, changed: 1, gen: ++server.gen } };
  }
  if (path === "/v1/settings") return { json: { m_kb: 1024, l_kb: 4096, xl_kb: 8192, cap_kb: 10240, confirm_before_trash: true, preview_cache_cap_gb: 2, auto_purge_preview_cache: false, cache_extracted: false }, gen };
  if (path === "/v1/traits") return { json: { traits: shelf.traits ?? TRAITS, tags: shelf.vocabTags ?? [] }, gen };
  // The engine's one list of the namespaces a person may write (`get_vocabulary`).
  if (path === "/v1/vocabulary")
    return {
      json: {
        revision: "v2-test",
        policy: "extend_with_approval",
        writable_namespaces: { person: ["subject", "style", "material", "color", "mood", "usage", "audio", "free"], agent: ["subject", "style", "material", "mood", "usage", "free"] },
        taxonomy_id: null,
        traits: [],
        categories: [],
        aliases: [],
        rules: [],
        next_cursor: null,
      },
      gen,
    };
  if (path === "/v1/stage/tray") return { json: { assets: page([...server.staged]), closure: { files: server.staged.size, missing: 0 }, project: PROJECT }, gen };
  if (path === "/v1/stage" || path === STAGE) {
    if (req.method === "DELETE") server.staged.clear();
    else for (const id of (req.body as { asset_ids: number[] }).asset_ids) server.staged.add(id);
    return { json: { op_id: null, changed: 1, gen: ++server.gen } };
  }
  // The tray's import (ENGINE-API §5.4): Beaver_LowPoly (1) is in the project already, so asking
  // answers the conflict; skip starts the job, which runs until the test ends it.
  if (path === "/v1/stage/import") {
    const existing = (req.body as { existing?: string }).existing ?? "skip";
    const there = [...server.staged].filter((id) => id === 1);
    const fresh = [...server.staged].filter((id) => id !== 1);
    if (existing === "ask" && there.length) return { json: { job_id: null, existing: there, new: fresh } };
    server.jobs = { active: [{ job_id: "i1", kind: "import", label: "Import 1 asset(s) into project 1", origin: "user", state: "running", done: 0, total: 0, cancellable: true }], recent: [] };
    return { status: 202, json: { job_id: "i1", kind: "import", state: "running", progress: 0, summary: "Import 1 asset(s) into project 1", bridge: "copy", ...(existing === "skip" ? { skipped_existing: there } : { overwriting: there }) } };
  }
  if (path === "/v1/jobs/i1") return { json: { job_id: "i1", kind: "import", state: "done", progress: 1, summary: "Import", result: { project_id: 1, recorded: 1, replaced: 0, already_imported: 0, batch_id: "imp-i1", bridge: "copy", unreachable: 0, left: 0, guids_kept: 1, guids_reassigned: 0, outside: 0 } } };
  if (path === "/v1/stage/remove") {
    for (const id of (req.body as { asset_ids: number[] }).asset_ids) server.staged.delete(id);
    return { json: { op_id: null, changed: 1, gen: ++server.gen } };
  }
  if (path === "/v1/collections" && req.method === "POST") {
    const name = (req.body as { name: string }).name.trim();
    if (shelf.collections.some((c) => c.name.toLowerCase() === name.toLowerCase())) return { status: 409, json: { error: { code: "conflict", message: `A collection named "${name}" already exists.` } } };
    const id = shelf.collections.length + 1;
    shelf.collections = [...shelf.collections, { id, name }];
    return { json: { op_id: 40 + id, changed: 1, gen: ++server.gen, id, name } };
  }
  if (path === "/v1/collections") return { json: { collections: shelf.collections.map((c) => ({ ...c, is_staging: false, asset_count: shelf.members.get(c.id)?.size ?? 0, preview: [] })) }, gen };
  const member = /^\/v1\/collections\/(\d+)\/(add|remove)$/.exec(path);
  if (member) {
    const set = shelf.members.get(Number(member[1])) ?? new Set<number>();
    const ids = (req.body as { asset_ids: number[] }).asset_ids;
    const changed = ids.filter((id) => (member[2] === "add" ? !set.has(id) : set.has(id))).length;
    for (const id of ids) (member[2] === "add" ? set.add(id) : set.delete(id));
    shelf.members.set(Number(member[1]), set);
    return { json: { op_id: null, changed, gen: ++server.gen } };
  }
  if (path === "/v1/tags") return { json: { tags: [{ namespace: "free", value: "rock", count: 4 }, { namespace: "style", value: "lowpoly", count: 3 }] }, gen };
  if (path === "/v1/tags/assign" || path === "/v1/tags/unassign") {
    const body = req.body as { asset_ids: number[]; namespace: string; value: string };
    for (const id of body.asset_ids) {
      const now = shelf.tags.get(id) ?? ASSETS.find((a) => a.id === id)!.tags;
      const others = now.filter((t) => !(t.namespace === body.namespace && t.value === body.value && (path.endsWith("unassign") || t.source === "manual")));
      shelf.tags.set(id, path.endsWith("unassign") ? others : [...others, { namespace: body.namespace, value: body.value, source: "manual", confidence: null }]);
    }
    return { json: { op_id: 31, changed: body.asset_ids.length, gen: ++server.gen } };
  }
  const near = /^\/v1\/library\/similar\/(\d+)$/.exec(path);
  if (near) return { json: { assets: shelf.similar.assets.flatMap((id) => page([id])), embedded: shelf.similar.embedded }, gen };
  if (path === "/v1/library/assets" && req.url.includes("statuses=confirmed")) {
    const assets = page([1]);
    return { json: { assets, total: assets.length, next_cursor: null }, gen };
  }
  if (path === "/v1/library/assets" && req.url.includes("trash=true")) {
    const assets = ASSETS.filter((a) => server.trashed.has(a.id)).map(row);
    return { json: { assets, total: assets.length, next_cursor: null }, gen };
  }
  if (path === "/v1/library/assets" && req.url.includes("statuses=unidentified")) {
    const assets = ASSETS.filter((a) => ["discovered", "indexed"].includes(a.status) && !server.identified.has(a.id)).map(row);
    return { json: { assets, total: assets.length, next_cursor: null }, gen };
  }
  if (path === "/v1/identify/progress") {
    const remaining = ASSETS.filter((a) => ["discovered", "indexed"].includes(a.status) && !server.identified.has(a.id)).length;
    return { json: { active: false, done: 0, total: 0, failed: 0, remaining, libraries: [{ id: 4, name: "Humble", remaining }] }, gen };
  }
  if (path === "/v1/identify/cloud-estimate") return { json: server.estimate, gen };
  if (path === "/v1/identify/backlog") return { status: 202, json: { job_id: "b1", kind: "identify", state: "queued", progress: 0, summary: "Identify the backlog" } };
  if (path === "/v1/library/assets" && new URL(req.url, "http://x").searchParams.get("limit") === "6") {
    // The command palette's asset search: the names that hold the text.
    const text = (new URL(req.url, "http://x").searchParams.get("text") ?? "").toLowerCase();
    const assets = page(ASSETS.filter((a) => a.name.toLowerCase().includes(text)).map((a) => a.id));
    return { json: { assets, total: assets.length, next_cursor: null }, gen };
  }
  if (path === "/v1/system/drop") return { json: { over: false, drop: dropped }, gen };
  const answered = /^\/v1\/system\/drop\/(\d+)$/.exec(path);
  if (answered) {
    if (!dropped || dropped.id !== Number(answered[1])) return { status: 409, json: { error: { code: "conflict", message: "that drop was answered already, or another drop replaced it" } } };
    const add = (req.body as { add: boolean }).add;
    const jobs = add ? dropped.items.filter((i) => i.verdict === "add").map((i, n) => ({ job_id: `scan${n}`, kind: "scan", state: "queued", progress: 0, summary: `Scan ${i.path}` })) : [];
    dropped = null;
    return { json: { jobs } };
  }
  if (path === "/v1/library/assets" && new URL(req.url, "http://x").searchParams.get("text") === "glowing stone") {
    // An AI ranking (ADR-0037): each result's share of the best one's, and one found by its name alone.
    if (!req.url.includes("mode=ai")) return { json: { assets: [], total: 0, next_cursor: null }, gen };
    const assets = [2, 19, 8].flatMap((id) => page([id]));
    return { json: { assets, total: assets.length, next_cursor: null, matches: [1, 0.968, null] }, gen };
  }
  if (path === "/v1/library/assets" && new URL(req.url, "http://x").searchParams.get("text") === "lantern") {
    // No name holds "lantern"; by meaning, the mossy rock is the nearest thing in the hoard.
    const assets = req.url.includes("mode=ai") ? page([2]) : [];
    return { json: { assets, total: assets.length, next_cursor: null }, gen };
  }
  if (path === "/v1/library/assets") {
    const assets = page([1, 2, 3]);
    return { json: { assets, total: assets.length, next_cursor: null }, gen };
  }
  const detail = /^\/v1\/assets\/(\d+)\/detail$/.exec(path);
  if (detail) return { json: { ...row(ASSETS.find((a) => a.id === Number(detail[1]))!), abs_path: pathOf(Number(detail[1])), collection_ids: [...shelf.members].filter(([, m]) => m.has(Number(detail[1]))).map(([c]) => c) }, gen };
  if (path === "/v1/assets/trash" || path === "/v1/assets/restore") {
    const ids = (req.body as { asset_ids: number[] }).asset_ids;
    for (const id of ids) (path.endsWith("trash") ? server.trashed.add(id) : server.trashed.delete(id));
    return { json: { op_id: null, changed: ids.length, gen: ++server.gen } };
  }
  if (path === "/v1/assets/delete-files") {
    const body = req.body as { asset_ids: number[]; confirmed_paths: string[] };
    const outcomes = body.asset_ids.map((asset_id) => ({ asset_id, ...(server.outcome.get(asset_id) ?? { result: "deleted" }) }));
    for (const o of outcomes) {
      if (o.result !== "deleted") continue;
      server.trashed.delete(o.asset_id);
      server.deleted.add(o.asset_id);
    }
    return { json: { op_id: null, changed: outcomes.filter((o) => o.result === "deleted").length, gen: ++server.gen, outcomes } };
  }
  // The person's Confirm (KANBAN R8): an undoable op, as the engine logs it.
  if (path === "/v1/assets/confirm") {
    const body = req.body as { asset_ids: number[]; on: boolean };
    for (const id of body.asset_ids) (body.on ? server.confirmed.add(id) : server.confirmed.delete(id));
    return { json: { op_id: 41, changed: body.asset_ids.length, gen: ++server.gen } };
  }
  if (path === "/v1/undo") return { json: { op_id: null, changed: 1, gen: ++server.gen } };
  // Appraisal follows the screen (UI-SPEC §3): held in the engine's memory; answers nothing.
  if (path === "/v1/identify/focus") return { json: {} };
  if (path === "/v1/assets/favorite") {
    if (server.failWrites) return server.failWrites;
    const body = req.body as { asset_ids: number[]; on: boolean };
    for (const id of body.asset_ids) (body.on ? server.favorites.add(id) : server.favorites.delete(id));
    return { json: { op_id: null, changed: body.asset_ids.length, gen: ++server.gen } };
  }
  if (path === "/v1/import") {
    const ids = (req.body as { asset_ids: number[] }).asset_ids;
    if (ids.includes(1)) return { json: { job_id: null, imported_existing: [1] } };
    return { status: 202, json: { job_id: "i1", kind: "import", state: "running", progress: 0, summary: "Import 1 asset", pipeline_mismatch: [{ asset_ids: ids, package: "POLYGON City", package_id: 3, package_pipeline: "built_in", project_pipeline: "urp" }] } };
  }
  if (path === "/v1/packages/discover") {
    server.jobs = { active: [{ job_id: "d1", kind: "discover", label: "Look for packs in Packs", origin: "user", state: "running", done: 0, total: 2, cancellable: true }], recent: [] };
    return { status: 202, json: { job_id: "d1", kind: "discover", state: "running", progress: 0, summary: "Look for packs in Packs" } };
  }
  if (path === "/v1/packages/discovered")
    return { json: { path: "D:/Packs", packages: [{ abs_path: "D:/Packs/Trees.unitypackage", name: "Trees", publisher: "Lowpoly Co", assets: 84, size_bytes: 1024, group: "" }, { abs_path: "D:/Packs/City.unitypackage", name: "City", publisher: "Synty", assets: 12, size_bytes: 2048, group: "", duplicate_of: "POLYGON City" }] }, gen };
  if (path === "/v1/packages/import") return { json: { op_id: null, changed: 1, gen: ++server.gen } };
  if (path === "/v1/unity-cache/candidates") return { json: { candidates: [] }, gen };
  if (path === "/v1/sources") return { json: { sources: [] }, gen };
  if (path === "/v1/packages/overview") return { json: { packages: server.packs }, gen };
  if (path === "/v1/library/stats")
    return {
      json: {
        total_assets: 19, bytes_total: 0, triangles_total: 18_115, duration_ms_total: 0, identified: 14, unidentified: 5, libraries: 4, packs: 8, models: 9, duplicate_groups: 1, by_type: [], by_pack: [], heaviest: [],
        heaviest_descriptions: [], most_triangles: { asset: ASSETS.find((a) => a.name === "SM_Asset_0117"), triangles: 5102, percent: 28 },
      },
      gen,
    };
  if (path === "/v1/library/tag-graph")
    return {
      json: {
        tags: [{ id: 1, namespace: "subject", value: "rock", count: 3 }, { id: 2, namespace: "free", value: "moss", count: 1 }],
        links: [{ a: 1, b: 2, weight: 1 }],
        assets: [{ id: 2, name: "Rock_Mossy_03", media_type: "model_3d", tags: [1, 2] }, { id: 7, name: "Fern_Cluster_01", media_type: "model_3d", tags: [1] }],
        dependency_edges: [{ from: 2, to: 7, kind: "uses_mesh" }],
        asset_count: 3,
        link_count: 1,
        unidentified: 5,
      },
      gen,
    };
  const details = /^\/v1\/packages\/(\d+)\/details$/.exec(path);
  if (details) return { json: packageDetails(Number(details[1])), gen };
  if (/^\/v1\/packages\/\d+\/sync$/.test(path)) {
    server.jobs = { active: [{ job_id: "s1", kind: "sync", label: "Sync a pack", origin: "user", state: "running", done: 0, total: 0, cancellable: true }], recent: [] };
    return { status: 202, json: { job_id: "s1", kind: "sync", state: "running", progress: 0, summary: "Sync a pack" } };
  }
  if (/^\/v1\/packages\/\d+\/entries$/.test(path)) {
    // The engine's paging, by its own page cut (`ENTRY_PAGE_CUT`), so the window must follow `next_offset`.
    const q = new URL(req.url, "http://x").searchParams;
    const folder = q.get("folder");
    const offset = Number(q.get("offset") ?? 0);
    const limit = Math.min(Number(q.get("limit") ?? 500), ENTRY_PAGE_CUT);
    const matching = ENTRIES.filter((e) => folder === null || e.pathname.startsWith(`${folder}/`));
    const page = matching.slice(offset, offset + limit);
    const next = offset + page.length < matching.length ? offset + page.length : null;
    return { json: { package_id: 1, total: matching.length, entries: page, next_offset: next, ...(offset === 0 ? { folders: ENTRY_FOLDERS.filter((f) => folder === null || f.path === folder || f.path.startsWith(`${folder}/`)) } : {}) }, gen };
  }
  const needs = /^\/v1\/packages\/\d+\/entries\/(\w+)\/dependencies$/.exec(path);
  if (needs) {
    // g2 (a model) reaches the moss texture and a material the walk could not finish; g4 references nothing.
    if (needs[1] === "g2") return { json: { package_id: 1, guid: "g2", entries: [ENTRIES[2], { guid: "g7", pathname: "Assets/Forest/Fern.mat", extracted: false, media_type: "material" }], outside: 1, complete: false }, gen };
    return { json: { package_id: 1, guid: needs[1], entries: [], outside: 0, complete: true }, gen };
  }
  // A script's text from the archive (designs 9): g5 is RockSpawner.cs.
  const read = /^\/v1\/packages\/\d+\/entries\/(\w+)\/text$/.exec(path);
  if (read) return { json: { package_id: 1, guid: read[1], language: "C#", text: "public class RockSpawner {}\n", lines: 1, truncated: false, size_bytes: 2000 }, gen };
  const waves = /^\/v1\/packages\/\d+\/entries\/(\w+)\/waveform$/.exec(path);
  if (waves) {
    const bars = Number(new URL(req.url, "http://x").searchParams.get("bars") ?? 200);
    return { json: { duration_s: 2.5, peaks: Array.from({ length: bars }, (_, i) => (i % 4) / 4 + 0.25) }, gen };
  }
  if (/^\/v1\/packages\/\d+\/entries\/import$/.test(path)) {
    server.jobs = { active: [{ job_id: "a1", kind: "add_to_project", label: "Add 1 entry to MyRPG", origin: "user", state: "running", done: 0, total: 0, cancellable: true }], recent: [] };
    return { status: 202, json: { job_id: "a1", kind: "add_to_project", state: "running", progress: 0, summary: "Add 1 entry to MyRPG" } };
  }
  if (path === "/v1/jobs/a1")
    return {
      json: {
        job_id: "a1",
        kind: "add_to_project",
        state: "done",
        progress: 1,
        summary: "Add 1 entry to MyRPG",
        result: { project_id: 1, entries: 3, extracted: 2, queued: 2, already_imported: 0, import_job_id: "i9", not_importable: ["Assets/Forest/Rocks/RockSpawner.cs"], not_importable_guids: ["g5"], outside: 1, complete: false },
      },
    };
  if (/^\/v1\/packages\/\d+\/extract$/.test(path)) return { status: 202, json: { job_id: "e1", kind: "unpack", state: "queued", progress: 0, summary: "Extract 1 entry" } };
  if (path === "/v1/jobs/s1") return { json: { job_id: "s1", kind: "sync", state: "done", progress: 1, summary: "Sync a pack", result: { entries: 3, added: 1, gone: 1 } } };
  if (/^\/v1\/packages\/\d+\/tree$/.test(path)) return { json: { folders: [{ path: "Models", name: "Models", depth: 1, direct: 2, recursive: 3, has_children: true }, { path: "Models/Rocks", name: "Rocks", depth: 2, direct: 1, recursive: 1, has_children: false }] }, gen };
  const mark = /^\/v1\/packages\/(\d+)\/(pinned|keep-cached)$/.exec(path);
  if (mark) {
    const body = req.body as { pinned?: boolean; keep?: boolean };
    server.packs = server.packs.map((p) => (p.id === Number(mark[1]) ? (mark[2] === "pinned" ? { ...p, pinned: !!body.pinned } : { ...p, keep_cached: !!body.keep }) : p));
    return { json: { op_id: null, changed: 1, gen: ++server.gen } };
  }
  if (path === "/v1/system/pick-file") return typeof server.pickedFile === "object" && server.pickedFile !== null ? server.pickedFile : { json: { path: server.pickedFile } };
  if (/^\/v1\/packages\/\d+\/retarget-preview$/.test(path)) return { json: { matched: 40, total: 42 }, gen };
  if (/^\/v1\/packages\/\d+\/retarget$/.test(path)) {
    // The pack points at its archive again: its assets are reachable once more.
    for (const [id, u] of [...(lost.unreachable ?? [])]) if (u.why === "archive_missing") lost.unreachable!.delete(id);
    return { json: { op_id: null, changed: 1, gen: ++server.gen } };
  }
  if (path === "/v1/storage" && server.storage) return { json: server.storage, gen };
  if (path === "/v1/packages/unpack") return { status: 202, json: { job_id: "u1", kind: "unpack", state: "queued", progress: 0, summary: "Extract a pack" } };
  // Projects (UI-SPEC §16.1, §17): the switcher's rows, a registration, a project's prefs, its history.
  if (path === "/v1/projects") return { json: { projects: wire.projects }, gen };
  if (path === "/v1/projects/candidates") return { json: { candidates: wire.candidates, searched: wire.candidates.length > 0 }, gen };
  if (path === "/v1/projects/inspect") {
    const folder = new URL(req.url, "http://x").searchParams.get("path")!;
    const name = folder.split(/[/\\]/).pop()!;
    if (name === "Blender_Exports") return { json: { found_by: "chosen", name, path: folder, unity: false }, gen };
    return { json: { found_by: "chosen", name, path: folder, unity: true, unity_version: name === "SpaceMiner" ? "6000.0.32f1" : null, pipeline: name === "SpaceMiner" ? "urp" : null }, gen };
  }
  if (path === "/v1/projects/register") {
    const body = req.body as { project_path: string; dest_subfolder?: string; color?: string };
    const id = wire.projects.length + 1;
    wire.projects = [...wire.projects.map((p) => ({ ...p, is_active: false })), { id, name: body.project_path.split("/").pop()!, project_path: body.project_path, is_active: true, color: body.color ?? null, dest_subfolder: body.dest_subfolder ?? null }];
    server.gen++;
    return { json: { project_id: id, is_active: true } };
  }
  const project = /^\/v1\/projects\/(\d+)$/.exec(path);
  if (project && req.method === "PUT") {
    const body = req.body as { color?: string; dest_subfolder?: string };
    wire.projects = wire.projects.map((p) => (p.id === Number(project[1]) ? { ...p, ...body } : p));
    const p = wire.projects.find((x) => x.id === Number(project[1]))!;
    return { json: { id: p.id, name: p.name, engine: "unity", is_active: p.is_active, color: p.color, dest_subfolder: p.dest_subfolder } };
  }
  if (path === "/v1/history/imports") {
    const of = new URL(req.url, "http://x").searchParams.get("project_id");
    return { json: { batches: wire.batches.filter((b) => of === null || b.project_id === Number(of)) }, gen };
  }
  if (path === "/v1/history/imports/undo") {
    wire.batches = wire.batches.filter((b) => b.batch_id !== (req.body as { batch_id: string }).batch_id);
    return { json: { op_id: null, changed: 3, gen: ++server.gen, refused: 1, failed: 0 } };
  }
  return { status: 404, json: { error: { code: "not_found", message: `no route for ${req.url}` } } };
}

beforeEach(() => {
  ENTRY_PAGE_CUT = 500;
  shelf = { tags: new Map(), collections: [{ id: 1, name: "Dungeon tileset picks" }], members: new Map(), similar: { assets: [], embedded: false } };
  installed = [];
  dropped = null;
  firstRun = { on: false, sources: [], settings: {}, candidates: [] };
  lost = { files: [], verdicts: {} };
  FakeEventSource.reset();
  keymap.reset();
  detachKeys = keymap.attach(window); // as `main.ts` does: the keys are the app's
  server = { favorites: new Set(), staged: new Set(), gen: 1, failWrites: null, prefs: { sort: "default", grid_size: "cozy", layout: "grid", inspector_width: 300 }, jobs: { active: [], recent: [] }, recovered: null, picked: null, trashed: new Set(), blocked: new Map(), deleted: new Set(), outcome: new Map(), identified: new Set(), confirmed: new Set(), estimate: { confirm: false, calls: 0, queued: 0, capped: false }, packs: PACKAGE_ROWS.map((p) => ({ ...p })), pickedFile: null };
  net = new FakeFetch();
  net.respond = respond;
  services = createServices({ client: createClient({ fetch: net.fetch }), live: { EventSource: FakeEventSource } });
  app = mount(App, { target: document.body, props: { services } });
  flushSync();
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detachKeys();
  services.toasts.clear();
  services.close();
  document.body.innerHTML = "";
});

const feed = () => FakeEventSource.last;
const cards = () => [...document.querySelectorAll<HTMLElement>('[role="gridcell"]')];
const names = () => cards().map((c) => c.querySelector(".open")?.textContent);
const toasts = () => [...document.querySelectorAll("[data-toasts] [role='status'], [data-toasts] [role='alert']")].map((t) => t.querySelector(".msg")?.textContent);

async function ready() {
  feed().emit("status", { state: "ready" });
  flushSync();
  await settle();
  flushSync();
  await settle();
  flushSync();
}

const favButton = (name: string) => cards().find((c) => c.textContent?.includes(name))!.querySelector<HTMLButtonElement>('button[aria-label$="Favorites"]')!;

describe("the app", () => {
  it("shows the engine screen, and asks for nothing, until the engine says it is ready", async () => {
    expect(document.querySelector("[data-engine]")?.getAttribute("data-engine")).toBe("connecting");
    expect(net.sent).toEqual([]);
    feed().emit("status", { state: "migrating", from: 31, to: 33 });
    flushSync();
    expect(document.querySelector("[data-engine]")?.getAttribute("data-engine")).toBe("migrating");
    expect(document.querySelector('[data-screen="library"]')).toBeNull();
    expect(net.sent).toEqual([]);
  });

  it("draws the Library from what the operations answer", async () => {
    await ready();
    expect(document.querySelector("[data-engine]")).toBeNull();
    expect(names()).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]);
    expect(document.querySelector('[data-anchor="library.toolbar.count"]')?.textContent).toBe("3 assets · all libraries");
    // The first page is asked for at the preferred page size, with no filter.
    expect(net.to("/v1/library/assets").map((s) => s.url)).toEqual(["/v1/library/assets?limit=50"]);
    // The project chip is the tray's project; the device chip is what models_status answers.
    expect(document.querySelector('[data-anchor="topbar.project"]')?.textContent).toContain("MyRPG · Unity");
    expect(document.querySelector('[data-anchor="topbar.hardware"]')?.textContent).toContain("local · CPU");
  });

  it("a write is one operation, and the page shows its result without keeping a copy", async () => {
    await ready();
    favButton("Rock_Mossy_03").click();
    await settle();
    flushSync();
    expect(net.to("/v1/assets/favorite").map((s) => s.body)).toEqual([{ asset_ids: [2], on: true }]);
    expect(favButton("Rock_Mossy_03").getAttribute("aria-label")).toBe("Remove from Favorites");
    expect(toasts()).toEqual(["★ Added Rock_Mossy_03 to Favorites"]);
    // The catalog's resources were re-read at the write's generation; nothing else was.
    expect(net.to("/v1/library/assets")).toHaveLength(2);
    expect(net.to("/v1/settings")).toHaveLength(1);
  });

  it("a write that fails says so in a toast, and the page still shows what is stored", async () => {
    await ready();
    server.failWrites = { status: 500, json: { error: { code: "write_failed", message: "The favourite was not saved." } } };
    favButton("Rock_Mossy_03").click();
    await settle();
    flushSync();
    expect(toasts()).toEqual(["The favourite was not saved."]);
    expect(document.querySelector("[data-toasts] [role='alert']")).not.toBeNull();
    expect(favButton("Rock_Mossy_03").getAttribute("aria-label")).toBe("Add to Favorites");
    expect(document.querySelector("[data-engine]")).toBeNull(); // a failed write is not a dead engine
  });

  it("a change made elsewhere arrives by the feed", async () => {
    await ready();
    server.favorites.add(3);
    server.gen = 7;
    feed().emit("changed", { catalog_gen: 7, jobs_gen: 0, config_gen: 0, origins: ["agent"] });
    await settle();
    flushSync();
    expect(favButton("Sword_Iron_02").getAttribute("aria-label")).toBe("Remove from Favorites");
  });

  it("a result that cannot be read says so — never 'nothing matches', never the answer before it", async () => {
    await ready();
    const real = net.respond!;
    net.respond = (req) => (req.url.startsWith("/v1/library/assets?") && req.url.includes("text=") ? { status: 500, json: { error: { code: "internal", message: "The search index is unavailable." } } } : real(req));
    const search = document.querySelector<HTMLInputElement>('[data-anchor="topbar.search"] input')!;
    search.value = "rock";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await settle();
    flushSync();
    expect(names()).toEqual([]);
    const body = document.querySelector('[data-screen="library"]')!.textContent;
    expect(body).toContain("The library could not be listed");
    expect(body).toContain("The search index is unavailable.");
    expect(body).not.toContain("Nothing matches");
    // Try again asks again; this time the engine answers.
    net.respond = real;
    [...document.querySelectorAll<HTMLButtonElement>('[data-screen="library"] button')].find((b) => b.textContent?.trim() === "Try again")!.click();
    await settle();
    flushSync();
    expect(names()).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]);
  });

  it("the view opens as the engine stored it, and a change is drawn at once and written back", async () => {
    server.prefs = { sort: "name", grid_size: "cozy", layout: "list", inspector_width: 300 };
    await ready();
    // The first question already carries the stored sort: no page was asked for in the default order.
    expect(net.to("/v1/library/assets").map((s) => s.url)).toEqual(["/v1/library/assets?limit=50&sort=name"]);
    expect(document.querySelector('[data-anchor="list"]')).not.toBeNull();
    const sort = document.querySelector<HTMLSelectElement>('[data-anchor="library.sort"]')!;
    sort.value = "tris";
    sort.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    await settle();
    expect(net.to("/v1/library/assets").at(-1)?.url).toBe("/v1/library/assets?limit=50&sort=tris");
    await services.prefs.flush();
    expect(net.sent.filter((s) => s.method === "PUT" && s.url === "/v1/ui-prefs").map((s) => s.body)).toEqual([{ sort: "tris" }]);
  });

  it("staging goes both ways: a staged card unstages by name, and the tray's clear empties it in one operation", async () => {
    await ready();
    const stage = (name: string) => [...cards().find((c) => c.textContent?.includes(name))!.querySelectorAll<HTMLButtonElement>("button")].find((b) => /stage/.test(b.textContent ?? ""))!;
    for (const name of ["Beaver_LowPoly", "Rock_Mossy_03"]) {
      stage(name).click();
      await settle();
      flushSync();
    }
    expect(document.querySelector('[data-anchor="staging.count"]')?.textContent).toBe("2 assets");
    stage("Beaver_LowPoly").click(); // "✓ staged": pressing it takes this one out
    await settle();
    flushSync();
    expect(net.to("/v1/stage/remove").map((s) => s.body)).toEqual([{ asset_ids: [1] }]);
    expect(document.querySelector('[data-anchor="staging.count"]')?.textContent).toBe("1 asset");
    document.querySelector<HTMLButtonElement>('[data-anchor="staging.clear"]')!.click();
    await settle();
    flushSync();
    expect(net.sent.filter((s) => s.method === "DELETE").map((s) => s.url)).toEqual(["/v1/stage"]);
    expect(document.querySelector('[data-anchor="staging"]')).toBeNull();
  });

  it("Import all asks first: the conflict, Skip existing, the run's log, and — once the copy is done — the done line, then the picks give way and the toast", async () => {
    const flush = async () => {
      for (let i = 0; i < 3; i++) {
        await settle();
        flushSync();
      }
    };
    await ready();
    const stage = (name: string) => [...cards().find((c) => c.textContent?.includes(name))!.querySelectorAll<HTMLButtonElement>("button")].find((b) => /stage/.test(b.textContent ?? ""))!;
    for (const name of ["Beaver_LowPoly", "Rock_Mossy_03"]) {
      stage(name).click();
      await settle();
      flushSync();
    }
    const trayButton = (text: string) => [...document.querySelectorAll<HTMLButtonElement>('[data-anchor="staging"] button')].find((b) => b.textContent?.includes(text));
    trayButton("Import all")!.click();
    await flush();
    expect(document.querySelector('[data-anchor="staging.conflict"]')?.textContent).toContain("1 of these already exists in MyRPG");
    expect(trayButton("Import all")).toBeUndefined();
    trayButton("Skip existing")!.click();
    await flush();
    expect(net.to("/v1/stage/import").map((s) => s.body)).toEqual([{ existing: "ask" }, { existing: "skip" }]);
    const log = () => document.querySelector('[data-anchor="staging.log"]');
    expect([...log()!.children].map((l) => l.textContent)).toEqual([
      "⟡ resolving 1 pick + linked files",
      "⟡ skipping 1 already in project",
      "⟡ copying → Assets/Imported/",
    ]);
    // The copy is done (Level 1): the engine took the pick that landed out of the tray, yet the
    // run's picks stay up while the done line is read — the drawing's pace — then give way.
    server.staged.delete(2);
    server.jobs = { active: [], recent: [{ job_id: "i1", kind: "import", label: "Import", origin: "user", state: "done", done: 1, total: 1, cancellable: false, finished_at: Date.now() / 1000, finished_at_ms: Date.now() }] };
    feed().emit("changed", { catalog_gen: ++server.gen, jobs_gen: 8, config_gen: 0, origins: ["user"] });
    await flush();
    await flush();
    expect(log()).not.toBeNull();
    await new Promise((resolve) => setTimeout(resolve, 700));
    await flush();
    expect([...log()!.children].map((l) => l.textContent).at(-1)).toBe("✓ imported — Unity imports on next editor focus");
    await new Promise((resolve) => setTimeout(resolve, 1100));
    await flush();
    expect(log()).toBeNull();
    expect(toasts()).toContain("✓ 1 file → MyRPG / Assets/Imported/");
  });

  it("the conflict's ✕ drops the question and imports nothing", async () => {
    const flush = async () => {
      for (let i = 0; i < 3; i++) {
        await settle();
        flushSync();
      }
    };
    await ready();
    const stage = [...cards().find((c) => c.textContent?.includes("Beaver_LowPoly"))!.querySelectorAll<HTMLButtonElement>("button")].find((b) => /stage/.test(b.textContent ?? ""))!;
    stage.click();
    await settle();
    flushSync();
    const trayButton = (text: string) => [...document.querySelectorAll<HTMLButtonElement>('[data-anchor="staging"] button')].find((b) => b.textContent?.includes(text));
    trayButton("Import all")!.click();
    await flush();
    expect(document.querySelector('[data-anchor="staging.conflict"]')?.textContent).toContain("This already exists in MyRPG");
    trayButton("✕")!.click();
    flushSync();
    expect(document.querySelector('[data-anchor="staging.conflict"]')).toBeNull();
    expect(net.to("/v1/stage/import").map((s) => s.body)).toEqual([{ existing: "ask" }]);
  });

  it("identify starts a job the tray shows, and Stop cancels that job", async () => {
    await ready();
    expect(document.querySelector("[data-jobs]")).toBeNull();
    cards()[1].querySelector<HTMLElement>(".open")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    flushSync();
    [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((m) => /identify/i.test(m.textContent ?? ""))!.click();
    await settle();
    flushSync();
    expect(net.to("/v1/identify").map((s) => s.body)).toEqual([{ asset_ids: [2] }]);
    const tray = document.querySelector<HTMLElement>("[data-jobs]")!;
    expect(tray.textContent).toContain("Identify 1 asset");
    tray.querySelector<HTMLButtonElement>('button[aria-label^="Stop"]')!.click();
    await settle();
    flushSync();
    expect(net.to("/v1/jobs/j1/cancel")).toHaveLength(1);
    expect(document.querySelector("[data-jobs]")).toBeNull();
  });

  it("Export to folder… asks for the folder first: chosen, the copy starts there; cancelled, nothing does; refused, the window says why", async () => {
    await ready();
    const exportIt = async () => {
      cards()[0].querySelector<HTMLElement>(".open")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      flushSync();
      [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((m) => m.textContent?.includes("Export to folder…"))!.click();
      await settle();
      flushSync();
      await settle();
      flushSync();
    };
    await exportIt(); // cancelled: the dialog answered no path
    expect(net.to("/v1/export")).toEqual([]);
    expect(toasts()).toEqual([]);
    server.picked = { status: 503, json: { error: { code: "unavailable", message: "This app has no window to show that on." } } };
    await exportIt();
    expect(net.to("/v1/export")).toEqual([]);
    expect(toasts()).toEqual(["This app has no window to show that on."]);
    expect(document.querySelector("[data-engine]")).toBeNull(); // one operation's refusal is not a dead engine
    services.toasts.clear();
    server.picked = "D:/Exports/Forest";
    await exportIt();
    expect(net.to("/v1/export").map((s) => s.body)).toEqual([{ asset_ids: [1], dest_path: "D:/Exports/Forest", with_dependencies: true }]);
    expect(toasts()).toEqual(["Exporting Beaver_LowPoly to D:/Exports/Forest"]);
    // The job ends: its result is read and said — written, and the two kinds of skip apart.
    server.jobs = { active: [], recent: [{ job_id: "x1", kind: "export", label: "Export 1 asset(s)", origin: "user", state: "done", done: 1, total: 1, cancellable: false, changed: 3, finished_at: Date.now() / 1000, finished_at_ms: Date.now() }] };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 9, config_gen: 0, origins: ["user"] });
    for (let i = 0; i < 4; i++) {
      await settle();
      flushSync();
    }
    expect(net.to("/v1/jobs/x1")).toHaveLength(1);
    expect(toasts()).toContain("Exported 3 files (2 pulled in as dependencies) to D:/Exports/Forest · skipped 1 still inside a pack — extract it first · 1 could not be reached — is its drive connected?");
  });

  it("Import says what the engine did: a job with its pipeline advice, or nothing because the asset is already there", async () => {
    await ready();
    const importIt = async (index: number) => {
      cards()[index].querySelector<HTMLElement>(".open")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      flushSync();
      [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((m) => m.textContent?.includes("Import into MyRPG"))!.click();
      for (let i = 0; i < 3; i++) {
        await settle();
        flushSync();
      }
    };
    await importIt(0); // Beaver_LowPoly: already imported
    expect(net.to("/v1/import").map((s) => s.body)).toEqual([{ asset_ids: [1] }]);
    expect(toasts()).toEqual(["Already in MyRPG: 1 asset imported before — nothing copied"]);
    services.toasts.clear();
    await importIt(1);
    expect(toasts()).toEqual(["Importing Rock_Mossy_03 → MyRPG — it copies in the background", "POLYGON City is built for built_in; MyRPG uses urp — check its materials after the import"]);
  });

  describe("Trash (UI-SPEC §7, ADR-0027)", () => {
    const nav = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes(label))!;
    const trashRows = () => [...document.querySelectorAll<HTMLElement>('[data-screen="trash"] li[data-id]')];
    const rowButton = (id: number, label: string) => [...document.querySelector<HTMLElement>(`[data-screen="trash"] li[data-id="${id}"]`)!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)!;
    const dialog = () => document.querySelector<HTMLElement>("[data-delete-dialog]");
    const inDialog = (label: string) => [...dialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)!;
    const flush = async () => {
      for (let i = 0; i < 3; i++) {
        await settle();
        flushSync();
      }
    };
    async function openTrash(ids: number[]) {
      for (const id of ids) server.trashed.add(id);
      await ready();
      nav("Trash").click();
      flushSync();
      await flush();
    }

    it("lists what was removed, counts it on the nav row, and Restore returns it to the Library", async () => {
      await openTrash([2, 3]);
      expect(net.to("/v1/library/assets").some((s) => s.url.includes("trash=true") && s.url.includes("sort=name"))).toBe(true);
      expect(trashRows().map((r) => r.querySelector(".name")?.textContent)).toEqual(["Rock_Mossy_03", "Sword_Iron_02"]);
      expect(nav("Trash").textContent).toContain("2");
      rowButton(2, "↩ Restore").click();
      await flush();
      expect(net.to("/v1/assets/restore").map((s) => s.body)).toEqual([{ asset_ids: [2] }]);
      expect(trashRows().map((r) => r.querySelector(".name")?.textContent)).toEqual(["Sword_Iron_02"]);
      expect(toasts()).toEqual(["Restored Rock_Mossy_03 — back in the library with its tags"]);
      nav("Library").click();
      flushSync();
      await flush();
      expect(names()).toContain("Rock_Mossy_03");
    });

    it("Delete file… confirms in the danger modal and sends exactly the paths it read; the row leaves and the file is reported", async () => {
      await openTrash([2]);
      rowButton(2, "Delete file…").click();
      flushSync();
      expect(dialog()!.textContent).toContain("Delete 1 file?");
      expect(dialog()!.textContent).toContain("Recycle Bin");
      expect(inDialog("Delete file").disabled).toBe(true); // not before the path is in
      await flush();
      inDialog("Show paths").click();
      flushSync();
      expect(dialog()!.querySelector("[data-delete-paths]")?.textContent).toContain(pathOf(2));
      expect(net.to("/v1/assets/delete-files")).toEqual([]); // nothing is sent before the answer
      inDialog("Delete file").click();
      await flush();
      expect(net.to("/v1/assets/delete-files").map((s) => s.body)).toEqual([{ asset_ids: [2], confirmed_paths: [pathOf(2)] }]);
      expect(dialog()).toBeNull();
      expect(trashRows()).toEqual([]);
      expect(document.querySelector('[data-screen="trash"]')!.textContent).toContain("Trash is empty.");
      expect(toasts()).toEqual(["Rock_Mossy_03's file is in the Recycle Bin"]);
    });

    it("a file the engine would not delete is reported with its reason, and its row stays", async () => {
      server.outcome.set(3, { result: "refused", reason: "this volume has no recycle bin" });
      await openTrash([3]);
      rowButton(3, "Delete file…").click();
      await flush();
      inDialog("Delete file").click();
      await flush();
      expect(dialog()!.querySelector("[data-delete-kept]")?.textContent).toContain("Sword_Iron_02 — not deleted: this volume has no recycle bin");
      expect(toasts()).toEqual([]);
      inDialog("Close").click();
      flushSync();
      expect(dialog()).toBeNull();
      expect(trashRows().map((r) => r.querySelector(".name")?.textContent)).toEqual(["Sword_Iron_02"]);
    });

    it("Cancel deletes nothing", async () => {
      await openTrash([2]);
      rowButton(2, "Delete file…").click();
      await flush();
      inDialog("Cancel").click();
      await flush();
      expect(net.to("/v1/assets/delete-files")).toEqual([]);
      expect(trashRows()).toHaveLength(1);
    });

    it("an asset inside a package shows the reason instead of the button", async () => {
      server.blocked.set(2, "this asset lives inside a package and has no file of its own — Remove it instead");
      await openTrash([2]);
      expect(rowButton(2, "Delete file…")).toBeUndefined();
      expect(document.querySelector<HTMLElement>("[data-delete-blocked]")?.title).toContain("inside a package");
    });

    it("Shift+Delete on the Library's selection opens the same modal; Delete alone asks to Remove", async () => {
      await ready();
      cards()[1].querySelector<HTMLElement>(".open")!.click();
      flushSync();
      await flush();
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", shiftKey: true, bubbles: true, cancelable: true }));
      flushSync();
      await flush();
      expect(dialog()!.textContent).toContain("Delete 1 file?");
      expect(dialog()!.textContent).toContain("Rock_Mossy_03's file goes to the Recycle Bin");
      inDialog("Cancel").click();
      flushSync();
      await flush();
      expect(net.to("/v1/assets/delete-files")).toEqual([]);
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true, cancelable: true }));
      flushSync();
      expect(dialog()).toBeNull();
      expect(document.querySelector('[role="dialog"]')?.textContent).toContain("Remove from the library?");
    });

    it("Shift+Delete on an asset with no file of its own says why, and opens nothing", async () => {
      server.blocked.set(2, "this asset lives inside a package and has no file of its own — Remove it instead");
      await ready();
      cards()[1].querySelector<HTMLElement>(".open")!.click();
      flushSync();
      await flush();
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", shiftKey: true, bubbles: true, cancelable: true }));
      flushSync();
      expect(dialog()).toBeNull();
      expect(toasts()).toEqual(["Rock_Mossy_03 cannot be deleted: this asset lives inside a package and has no file of its own — Remove it instead"]);
    });
  });

  describe("Identify (UI-SPEC §3)", () => {
    const nav = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes(label))!;
    const flush = async () => {
      for (let i = 0; i < 4; i++) {
        await settle();
        flushSync();
      }
    };
    const idCards = () => [...document.querySelectorAll<HTMLElement>('[data-screen="identify"] [role="gridcell"]')].map((c) => c.querySelector(".open")?.textContent);
    const open = async () => {
      await ready();
      nav("Identify").click();
      flushSync();
      await flush();
    };

    it("lists what is still Unidentified — and keeps an asset on screen after it is identified, read back from the engine", async () => {
      await open();
      expect(net.to("/v1/library/assets").some((s) => s.url.includes("statuses=unidentified"))).toBe(true);
      const before = idCards();
      expect(before).toHaveLength(5);
      // The background lane identifies one: it leaves the engine's backlog…
      const flipped = ASSETS.find((a) => a.name === before[0])!;
      server.identified.add(flipped.id);
      server.gen = 9;
      feed().emit("changed", { catalog_gen: 9, jobs_gen: 0, config_gen: 0, origins: ["background"] });
      await flush();
      // …and stays in the session set, after what is still Unidentified, as the engine now describes it.
      expect(idCards()).toEqual([...before.slice(1), before[0]]);
      expect(net.to(`/v1/assets/${flipped.id}/detail`).length).toBeGreaterThan(0);
      expect(document.querySelector('[data-anchor="identify.count"]')?.textContent?.replace(/\s+/g, " ").trim()).toBe("4 unidentified");
    });

    it("a local run starts at once; a run that would be billed asks first, and only the answer starts it", async () => {
      await open();
      const all = () => document.querySelector<HTMLButtonElement>('[data-anchor="identify.all"]')!;
      all().click();
      await flush();
      expect(net.to("/v1/identify/cloud-estimate")).toHaveLength(1);
      expect(net.to("/v1/identify/backlog").map((s) => s.body)).toEqual([{}]);
      server.estimate = { confirm: true, calls: 5, queued: 5, capped: false, endpoint: "api.example.com", model: "tagger-1" };
      [...document.querySelectorAll<HTMLButtonElement>("[data-identify-where] button")][0].click();
      await flush();
      const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
      expect(dialog.textContent).toContain("send 5 assets to api.example.com (tagger-1)");
      expect(net.to("/v1/identify/backlog")).toHaveLength(1); // not started by asking
      [...dialog.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Run it")!.click();
      await flush();
      expect(net.to("/v1/identify/backlog").map((s) => s.body)).toEqual([{}, { library_id: 4 }]);
    });
  });

  it("a config the engine set aside is a standing line until it is dismissed", async () => {
    await ready();
    expect(document.querySelector("[data-config-notice]")).toBeNull();
    feed().emit("status", { state: "ready", config_recovered: "config.json.unreadable-1", config_unreadable: null });
    flushSync();
    server.recovered = "config.json.unreadable-1";
    const notice = document.querySelector<HTMLElement>('[data-config-notice="recovered"]')!;
    expect(notice.textContent).toContain("config.json.unreadable-1");
    expect(document.querySelector('[data-screen="library"]')).not.toBeNull(); // the library is still there
    notice.querySelector<HTMLButtonElement>('button[aria-label="Dismiss"]')!.click();
    await settle();
    flushSync();
    expect(document.querySelector("[data-config-notice]")).toBeNull();
    feed().emit("status", { state: "ready", config_recovered: null, config_unreadable: "config.json: expected a value" });
    flushSync();
    expect(document.querySelector('[data-config-notice="unreadable"]')?.textContent).toContain("expected a value");
  });

  it("the Library leaves the screen when the engine does", async () => {
    await ready();
    feed().emit("status", { state: "failed", code: "catalog_unreadable", message: "The library file cannot be read." });
    flushSync();
    expect(document.querySelector('[data-screen="library"]')).toBeNull();
    expect(document.querySelector("[data-engine]")?.textContent).toContain("The library file cannot be read. (catalog_unreadable)");
  });
});

describe("Edit tags…, Add to collection… and Find similar (UI-SPEC §2.4a, §2.4b, §2.8)", () => {
  async function menu(name: string, item: string) {
    cards().find((c) => c.textContent?.includes(name))!.querySelector<HTMLElement>(".open")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    flushSync();
    [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((m) => m.textContent?.includes(item))!.click();
    flushSync();
    await settle();
    flushSync();
  }
  const dialog = (mark: string) => document.querySelector<HTMLElement>(`[data-${mark}]`);
  const button = (root: HTMLElement, text: string) => [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === text || b.getAttribute("aria-label") === text)!;
  const press = async (b: HTMLElement) => {
    b.click();
    flushSync();
    await settle();
    flushSync();
  };
  const submit = async (root: HTMLElement, field: string, text: string) => {
    const input = root.querySelector<HTMLInputElement>(`[data-${field}]`)!;
    input.value = text;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    root.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    flushSync();
    await settle();
    flushSync();
  };

  it("Edit tags… shows each tag as stored and by who wrote it; add, keep and remove are the person's writes, each undoable", async () => {
    await ready();
    await menu("Rock_Mossy_03", "Edit tags…");
    const editor = dialog("tag-editor")!;
    const rows = () => [...editor.querySelectorAll<HTMLElement>("[data-tag]")].map((r) => r.dataset.tag);
    expect(rows()).toEqual(["free:environment", "free:moss", "free:rock"]);
    expect(editor.querySelector('[data-tag="free:rock"]')!.textContent).toContain("AI 96%");
    expect(editor.querySelector('[data-tag="free:environment"]')!.textContent).toContain("yours");
    // The vocabulary is offered, without what the asset already carries.
    const offered = [...editor.querySelectorAll<HTMLButtonElement>('section[aria-label="Suggestions"] button')].map((b) => b.getAttribute("aria-label"));
    expect(offered).toContain("Add style:lowpoly");
    expect(offered).not.toContain("Add free:rock");

    // A namespace the person may not write in is said under the field, and nothing is sent.
    await submit(editor, "tag-field", "gate:edited");
    expect(editor.querySelector("#tag-editor-refused")?.textContent).toContain("»gate« is not a namespace you can write in");
    expect(net.to("/v1/tags/assign")).toHaveLength(0);

    // Typed with its namespace: written in that namespace, as the person.
    await submit(editor, "tag-field", "style:lowpoly");
    expect(net.to("/v1/tags/assign").map((s) => s.body)).toEqual([{ asset_ids: [2], namespace: "style", value: "lowpoly" }]);
    expect(rows()).toContain("style:lowpoly");
    expect(toasts()).toContain('Added "style:lowpoly" to Rock_Mossy_03');

    // ✓ keep writes a model's tag again as the person's; ✕ takes it off from every source.
    await press(button(editor.querySelector('[data-tag="free:moss"]')!, "✓ keep"));
    expect(net.to("/v1/tags/assign").at(-1)?.body).toEqual({ asset_ids: [2], namespace: "free", value: "moss" });
    expect(editor.querySelector('[data-tag="free:moss"]')!.textContent).toContain("yours");
    await press(button(editor.querySelector('[data-tag="free:rock"]')!, "Remove free:rock"));
    expect(net.to("/v1/tags/unassign").map((s) => s.body)).toEqual([{ asset_ids: [2], namespace: "free", value: "rock" }]);
    expect(rows()).not.toContain("free:rock");
    const undo = [...document.querySelectorAll<HTMLElement>("[data-toasts] [role='status']")].find((t) => t.textContent?.includes('Removed "free:rock"'))!;
    await press(button(undo, "Undo"));
    expect(net.to("/v1/undo").map((s) => s.body)).toEqual([{ op_id: 31 }]);
  });

  it("a trait is written in its own namespace by its + trait chip, by the bulk bar and by the editor's field (bug sweep 1, item 2)", async () => {
    shelf.traits = TRAITS.map((t) => (t.name === "hero-prop" ? { ...t, namespace: "style" } : t));
    await ready();
    // The inspector's + trait chip.
    cards().find((c) => c.textContent?.includes("Beaver_LowPoly"))!.querySelector<HTMLElement>(".open")!.click();
    flushSync();
    await settle();
    flushSync();
    await press(document.querySelector<HTMLElement>('[aria-label="Add trait hero-prop"]')!);
    expect(net.to("/v1/tags/assign").map((s) => s.body)).toEqual([{ asset_ids: [1], namespace: "style", value: "hero-prop" }]);
    expect(toasts()).toContain('Added "style:hero-prop" to Beaver_LowPoly');

    // The bulk bar: the trait named bare goes in its namespace; another name in free; a namespace
    // the person cannot write in is said, and nothing is sent.
    for (const name of ["Rock_Mossy_03", "Sword_Iron_02"]) cards().find((c) => c.textContent?.includes(name))!.querySelector<HTMLElement>(".open")!.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    flushSync();
    const anchor = document.querySelector<HTMLElement>('[data-anchor="bulk.tag"]')!;
    const field = anchor.matches("input") ? (anchor as HTMLInputElement) : anchor.querySelector("input")!;
    const bulk = async (text: string, action: "bulk.add" | "bulk.remove") => {
      field.value = text;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
      await press(document.querySelector<HTMLElement>(`[data-anchor="${action}"]`)!);
    };
    await bulk("Hero-Prop", "bulk.add");
    expect(net.to("/v1/tags/assign").at(-1)?.body).toEqual({ asset_ids: [2, 3], namespace: "style", value: "Hero-Prop" });
    await bulk("hero-prop", "bulk.remove");
    expect(net.to("/v1/tags/unassign").at(-1)?.body).toEqual({ asset_ids: [2, 3], namespace: "style", value: "hero-prop" });
    await bulk("mossy", "bulk.add");
    expect(net.to("/v1/tags/assign").at(-1)?.body).toEqual({ asset_ids: [2, 3], namespace: "free", value: "mossy" });
    const sent = net.to("/v1/tags/assign").length;
    await bulk("technical:tris", "bulk.add");
    expect(net.to("/v1/tags/assign")).toHaveLength(sent);
    expect(toasts().some((t) => t?.includes("»technical« is not a namespace you can write in"))).toBe(true);

    // The editor's field: the same rule.
    await menu("Rock_Mossy_03", "Edit tags…");
    const editor = dialog("tag-editor")!;
    await submit(editor, "tag-field", "hero-prop");
    expect(net.to("/v1/tags/assign").at(-1)?.body).toEqual({ asset_ids: [2, 3], namespace: "style", value: "hero-prop" });
  });

  it("Edit tags… on a pick set says how many carry each tag, and + all adds it to the rest", async () => {
    await ready();
    for (const name of ["Beaver_LowPoly", "Rock_Mossy_03"]) cards().find((c) => c.textContent?.includes(name))!.querySelector<HTMLElement>(".open")!.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    flushSync();
    await menu("Rock_Mossy_03", "Edit tags…");
    const editor = dialog("tag-editor")!;
    // The dialog is named for what it edits: its title and whose, as drawn.
    expect(editor.getAttribute("aria-labelledby")!.split(" ").map((id) => document.getElementById(id)?.textContent).join(" · ")).toBe("Edit tags · 2 assets");
    const env = editor.querySelector<HTMLElement>('[data-tag="free:environment"]')!;
    expect(env.textContent).toContain("on 1 of 2");
    // As drawn, a row offers one of + all and ✓ keep: + all while a target lacks the tag.
    const moss = editor.querySelector<HTMLElement>('[data-tag="free:moss"]')!;
    expect([...moss.querySelectorAll("button")].map((b) => b.textContent?.trim()).filter(Boolean)).toEqual(["+ all"]);
    await press(button(env, "+ all"));
    expect(net.to("/v1/tags/assign").map((s) => s.body)).toEqual([{ asset_ids: [1], namespace: "free", value: "environment" }]);
    expect(editor.querySelector('[data-tag="free:environment"]')!.textContent).toContain("on 2 of 2");
  });

  it("Add to collection… toggles the asset's membership, and makes a new collection with it in — a taken name is said under the field", async () => {
    await ready();
    await menu("Sword_Iron_02", "Add to collection…");
    const picker = dialog("collection-picker")!;
    await press(button(picker, "Add to Dungeon tileset picks"));
    expect(net.to("/v1/collections/1/add").map((s) => s.body)).toEqual([{ asset_ids: [3] }]);
    await press(button(picker, "Remove from Dungeon tileset picks"));
    expect(net.to("/v1/collections/1/remove")).toHaveLength(1);
    expect(button(picker, "Add to Dungeon tileset picks")).toBeTruthy();

    await submit(picker, "collection-field", "dungeon TILESET picks");
    expect(picker.querySelector("#collection-picker-error")?.textContent).toContain("already exists");
    expect(toasts().some((t) => t?.includes("already exists"))).toBe(false);

    await submit(picker, "collection-field", "Blades");
    expect(net.to("/v1/collections/2/add").map((s) => s.body)).toEqual([{ asset_ids: [3] }]);
    expect(button(picker, "Remove from Blades")).toBeTruthy();
    expect(picker.querySelector("#collection-picker-error")).toBeNull();
    expect(toasts()).toContain('⟡ Created "Blades" and added Sword_Iron_02');
  });

  it("Find similar opens the Library ranked by the engine's neighbours, and ← Library goes back to the page as it was", async () => {
    shelf.similar = { assets: [3, 1], embedded: true };
    await ready();
    await menu("Rock_Mossy_03", "Find similar");
    expect(net.to("/v1/library/similar/2").map((s) => s.url)).toEqual(["/v1/library/similar/2?limit=50"]);
    expect(document.querySelector('[data-screen="similar"]')).not.toBeNull();
    expect(document.querySelector("[data-similar-head]")?.textContent).toContain("Similar to Rock_Mossy_03");
    expect(names()).toEqual(["Sword_Iron_02", "Beaver_LowPoly"]);
    await press(button(document.querySelector<HTMLElement>("[data-similar-head]")!, "← Library"));
    expect(names()).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]);
  });

  it("Find similar says why it has nothing: no model to encode the asset, the asset not encoded yet, or nothing close", async () => {
    await ready();
    await menu("Rock_Mossy_03", "Find similar");
    await settle();
    flushSync();
    const why = () => document.querySelector<HTMLElement>("[data-similar]");
    expect(why()?.dataset.similar).toBe("no-model");
    expect(why()?.textContent).toContain("Find similar needs a model");
    expect(why()?.textContent).toContain("No search model is installed");

    installed = ["siglip", "ort"];
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 0, config_gen: 9, origins: ["engine"] });
    await settle();
    flushSync();
    expect(why()?.dataset.similar).toBe("not-embedded");
    await press(button(why()!, "✦ Identify now"));
    expect(net.to("/v1/identify").map((s) => s.body)).toEqual([{ asset_ids: [2] }]);

    shelf.similar = { assets: [], embedded: true };
    feed().emit("changed", { catalog_gen: ++server.gen, jobs_gen: 0, config_gen: 9, origins: ["engine"] });
    await settle();
    flushSync();
    expect(why()?.dataset.similar).toBe("none");
    expect(why()?.textContent).toContain("Nothing close in your hoard");
  });
});

describe("the search box — the Tags / AI toggle with escalation (ADR-0029)", () => {
  const box = () => document.querySelector<HTMLInputElement>('[data-anchor="topbar.search"] input')!;
  async function type(text: string) {
    box().value = text;
    box().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await settle();
    flushSync();
  }
  async function press(what: () => void) {
    what();
    flushSync();
    await settle();
    flushSync();
  }
  const enter = () => press(() => box().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
  const mode = (label: "Tags" | "AI") => [...document.querySelectorAll<HTMLButtonElement>('[data-anchor="topbar.mode"] button')].find((b) => b.textContent?.trim() === label)!;
  const pressed = () => [...document.querySelectorAll<HTMLButtonElement>('[data-anchor="topbar.mode"] button')].find((b) => b.getAttribute("aria-pressed") === "true")?.textContent?.trim();
  const screen = () => document.querySelector('[data-screen="library"]')!;
  const button = (text: string) => [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === text);
  const asked = (m: "ai" | "tags") => net.to("/v1/library/assets").filter((s) => s.url.includes("text=lantern") && s.url.includes("mode=ai") === (m === "ai"));

  it("an empty Tags result offers ✦ Ask AI as its main action; pressed, AI runs once and its result shows", async () => {
    installed = ["siglip", "ort"];
    await ready();
    await type("lantern");
    expect(names()).toEqual([]);
    expect(screen().textContent).toContain("Nothing matches");
    const ask = button("✦ Ask AI for »lantern«")!;
    // The first action in the empty state is the escalation.
    expect(screen().querySelector("[data-search] .action button")).toBe(ask);
    await press(() => ask.click());
    expect(pressed()).toBe("AI");
    expect(asked("ai")).toHaveLength(1);
    expect(names()).toEqual(["Rock_Mossy_03"]);
  });

  it("Enter in the box escalates an empty Tags result; it does nothing to a result that has assets", async () => {
    installed = ["siglip", "ort"];
    await ready();
    await type("rock");
    await enter();
    expect(pressed()).toBe("Tags");
    expect(net.to("/v1/library/assets").some((s) => s.url.includes("mode=ai"))).toBe(false);
    await type("lantern");
    await enter();
    expect(pressed()).toBe("AI");
    expect(asked("ai")).toHaveLength(1);
    expect(names()).toEqual(["Rock_Mossy_03"]);
  });

  it("switching modes keeps each mode's result: Tags → AI → Tags → AI asks each question once", async () => {
    installed = ["clap", "ort"];
    await ready();
    await type("lantern");
    await press(() => mode("AI").click());
    await enter();
    expect(names()).toEqual(["Rock_Mossy_03"]);
    await press(() => mode("Tags").click());
    expect(screen().textContent).toContain("Nothing matches");
    await press(() => mode("AI").click());
    expect(names()).toEqual(["Rock_Mossy_03"]);
    expect(document.querySelector('[data-anchor="topbar.search"]')?.textContent).not.toContain("sieving");
    expect(asked("tags")).toHaveLength(1);
    expect(asked("ai")).toHaveLength(1);
  });

  it("AI never runs on a keystroke: typing waits for Enter, and a changed query is asked again", async () => {
    installed = ["siglip", "ort"];
    await ready();
    await press(() => mode("AI").click());
    for (const text of ["l", "lan", "lantern"]) await type(text);
    expect(net.to("/v1/library/assets").some((s) => s.url.includes("mode=ai"))).toBe(false);
    expect(screen().textContent).toContain("Press Enter to ask AI");
    expect(names()).toEqual([]);
    await enter();
    expect(asked("ai")).toHaveLength(1);
    await type("lanterns");
    expect(screen().textContent).toContain("Press Enter to ask AI");
    expect(net.to("/v1/library/assets").filter((s) => s.url.includes("mode=ai"))).toHaveLength(1);
  });

  it("with no search model installed, AI says why instead of 'Nothing matches', and asks the engine nothing", async () => {
    await ready();
    await type("lantern");
    await press(() => button("✦ Ask AI for »lantern«")!.click());
    expect(pressed()).toBe("AI");
    const said = screen().textContent!;
    expect(said).toContain("AI search needs a model");
    expect(said).toContain("No search model is installed");
    expect(said).not.toContain("Nothing matches");
    expect(asked("ai")).toHaveLength(0);
    await press(() => button("Open Settings")!.click());
    expect(document.querySelector('[data-screen="settings"]')).not.toBeNull();
  });

  it("the box opens in the mode last used, and every change of mode is written back — the toggle's and an escalation's", async () => {
    installed = ["siglip", "ort"];
    server.prefs = { ...server.prefs, search_mode: "ai" };
    await ready();
    expect(pressed()).toBe("AI");
    await type("lantern");
    expect(screen().textContent).toContain("Press Enter to ask AI");
    await press(() => mode("Tags").click());
    await services.prefs.flush();
    await type("lantern");
    await press(() => button("✦ Ask AI for »lantern«")!.click());
    await services.prefs.flush();
    expect(net.sent.filter((s) => s.method === "PUT" && s.url === "/v1/ui-prefs").map((s) => s.body)).toEqual([{ search_mode: "tags" }, { search_mode: "ai" }]);
  });

  it("an AI result's head reads its ranked matches, and each card its share of the best (ADR-0037)", async () => {
    installed = ["siglip", "ort"];
    await ready();
    await press(() => mode("AI").click());
    await type("glowing stone");
    await enter();
    expect(names()).toEqual(["Rock_Mossy_03", "Rock_Mossy_L", "rock_pickup_01"]);
    const head = () => document.querySelector('[data-anchor="library.toolbar.count"]')?.textContent?.trim();
    expect(head()).toBe('✦ 3 ranked matches for "glowing stone"');
    const chip = (i: number) => cards()[i].querySelector<HTMLElement>("[data-match]");
    expect(chip(0)?.textContent).toContain("✦ 100%");
    expect(chip(0)?.getAttribute("title")).toBe("100% of the best match");
    expect(chip(0)?.getAttribute("data-anchor")).toBe("card.match");
    expect(chip(1)?.textContent).toContain("✦ 97%");
    // Found by its name, not placed by the ranking: no match is claimed.
    expect(chip(2)).toBeNull();

    // Tags: a substring result is not ranked — the head counts assets, no card carries a chip.
    await press(() => mode("Tags").click());
    expect(head()).not.toContain("ranked");
    expect(document.querySelector("[data-match]")).toBeNull();
    // …and back to AI, the same ranking, without asking again.
    await press(() => mode("AI").click());
    expect(head()).toBe('✦ 3 ranked matches for "glowing stone"');
    expect(net.to("/v1/library/assets").filter((s) => s.url.includes("text=glowing") && s.url.includes("mode=ai"))).toHaveLength(1);
  });

  it("sort is inert while an AI result is shown: asked in ranked order, struck with why, the kept sort back for Tags (UI-SPEC §2 item 2)", async () => {
    installed = ["siglip", "ort"];
    server.prefs = { ...server.prefs, sort: "name" };
    await ready();
    const sort = () => document.querySelector<HTMLSelectElement>('[data-anchor="library.sort"]')!;
    expect(sort().getAttribute("aria-disabled")).toBeNull();
    await press(() => mode("AI").click());
    await type("glowing stone");
    await enter();
    // Asked in the ranking's own order, whatever sort is kept: the chips fall down the page.
    const ai = net.to("/v1/library/assets").filter((s) => s.url.includes("mode=ai"));
    expect(ai).toHaveLength(1);
    expect(ai[0].url).not.toContain("sort=");
    expect(names()).toEqual(["Rock_Mossy_03", "Rock_Mossy_L", "rock_pickup_01"]);
    // Drawn inert, by shape too, with the reason — and still reachable from the keyboard.
    expect(sort().getAttribute("aria-disabled")).toBe("true");
    expect(sort().disabled).toBe(false);
    expect(sort().title).toBe("AI results stay in ranked order — switch to Tags to sort");
    expect(sort().classList.contains("struck")).toBe(true);
    expect(sort().value).toBe("name");
    const writes = () => net.sent.filter((s) => s.method === "PUT" && s.url === "/v1/ui-prefs" && "sort" in (s.body as object));
    const key = new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true });
    sort().dispatchEvent(key);
    expect(key.defaultPrevented).toBe(true);
    const click = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    sort().dispatchEvent(click);
    expect(click.defaultPrevented).toBe(true);
    expect(writes()).toEqual([]);

    // Tags: the kept sort is live again and asked for.
    await press(() => mode("Tags").click());
    expect(sort().getAttribute("aria-disabled")).toBeNull();
    expect(net.to("/v1/library/assets").at(-1)?.url).toContain("sort=name");
  });

  it("an AI answer with no matches — the engine ranked by name — claims no ranking", async () => {
    installed = ["siglip", "ort"];
    await ready();
    await type("lantern");
    await press(() => button("✦ Ask AI for »lantern«")!.click());
    expect(names()).toEqual(["Rock_Mossy_03"]);
    expect(document.querySelector('[data-anchor="library.toolbar.count"]')?.textContent).not.toContain("ranked");
    expect(document.querySelector("[data-match]")).toBeNull();
  });

  it("never stored: Tags, and nothing is written until the mode changes", async () => {
    await ready();
    expect(pressed()).toBe("Tags");
    await services.prefs.flush();
    expect(net.sent.filter((s) => s.method === "PUT" && s.url === "/v1/ui-prefs")).toEqual([]);
  });
});

describe("Stats' insights (UI-SPEC §8.1)", () => {
  it("the model with the most triangles is said with its share, and View → opens the Library on it, selected", async () => {
    await ready();
    [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes("Stats"))!.click();
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    const note = [...document.querySelectorAll<HTMLElement>('[data-screen="stats"] .note')].find((n) => n.textContent?.includes("alone is"))!;
    expect(note.textContent).toContain("SM_Asset_0117 alone is 28% of all triangles in the library.");
    [...note.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "View →")!.click();
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    expect(document.querySelector('[data-screen="library"]')).not.toBeNull();
    expect(decodeURIComponent(net.to("/v1/library/assets").at(-1)!.url)).toContain("SM_Asset_0117");
  });
});

describe("Stats' Tag Graph (UI-SPEC §8.2)", () => {
  it("◉ Tag Graph reads tag_graph only once shown; a tag walked to and pressed opens the Library filtered to it", async () => {
    await ready();
    [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes("Stats"))!.click();
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    expect(net.to("/v1/library/tag-graph")).toEqual([]);
    [...document.querySelectorAll<HTMLButtonElement>("[data-stats-view] button")].find((b) => b.textContent?.includes("Tag Graph"))!.click();
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    expect(net.to("/v1/library/tag-graph")).toHaveLength(1);
    // Links as the prototype counts them: each asset's tags (3), and the dependency between the two assets (1).
    expect(document.querySelector("[data-graph-line]")?.textContent).toBe("2 tags · 4 links · 3 assets");
    const stage = document.querySelector<HTMLElement>("[data-graph-stage]")!;
    stage.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    flushSync();
    stage.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    expect(document.querySelector('[data-screen="library"]')).not.toBeNull();
    expect(net.to("/v1/library/assets").some((r) => new URL(r.url, "http://x").searchParams.getAll("tags").includes("rock"))).toBe(true);
  });

  it("the assets are nodes too, named after the tags; one walked to and pressed opens the Library on it", async () => {
    await ready();
    [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes("Stats"))!.click();
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    [...document.querySelectorAll<HTMLButtonElement>("[data-stats-view] button")].find((b) => b.textContent?.includes("Tag Graph"))!.click();
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    const stage = document.querySelector<HTMLElement>("[data-graph-stage]")!;
    expect([...stage.querySelectorAll('[role="option"]')].map((o) => o.textContent)).toEqual([
      "subject:rock · 3 assets",
      "free:moss · 1 asset",
      "Rock_Mossy_03 · Model · 2 tags",
      "Fern_Cluster_01 · Model · 1 tag",
    ]);
    expect(stage.getAttribute("aria-label")).toContain("Tag graph: 2 tags and 2 of 3 tagged assets");
    expect(document.querySelector("[data-stats-graph]")!.textContent).toContain("dependency link");
    for (let i = 0; i < 3; i++) stage.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    flushSync();
    stage.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    expect(document.querySelector('[data-screen="library"]')).not.toBeNull();
    expect(net.to("/v1/library/assets").some((r) => new URL(r.url, "http://x").searchParams.get("text") === "Rock_Mossy_03")).toBe(true);
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
    expect(document.querySelector('[data-anchor="inspector.name"]')?.textContent).toContain("Rock_Mossy_03");
  });
});

describe("Packages (UI-SPEC §4, §15)", () => {
  const nav = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes(label))!;
  const line = (name: string) => [...document.querySelectorAll<HTMLElement>('[data-screen="packages"] li[data-pack]')].find((l) => l.querySelector(".name")?.textContent === name)!;
  const press = (el: ParentNode, label: string) => [...el.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.getAttribute("aria-label") === label || b.textContent?.trim() === label)!.click();
  const flush = async () => {
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
  };
  async function openPackages() {
    await ready();
    nav("Packages").click();
    flushSync();
    await flush();
  }

  it("groups package_overview by publisher, and Browse → opens the Library on that pack", async () => {
    await openPackages();
    expect([...document.querySelectorAll('[data-screen="packages"] section[aria-label]')].map((s) => s.getAttribute("aria-label"))).toEqual(["Synty", "Human3", "Asset Store", "Humble"]);
    expect(line("POLYGON City").textContent).toContain("2 unid");
    press(line("Forest Pack"), "Browse Forest Pack");
    await flush();
    expect(document.querySelector('[data-screen="library"]')).not.toBeNull();
    expect(net.to("/v1/library/assets").some((s) => s.url.includes("package_id=1"))).toBe(true);
  });

  it("◉ Stats shows the pack's figures and folders; its switches write the pack's two marks", async () => {
    await openPackages();
    press(line("Forest Pack"), "Stats of Forest Pack");
    await flush();
    const modal = document.querySelector<HTMLElement>('[data-pack-stats="1"]')!;
    expect(modal.textContent).toContain("CONTENTS");
    expect([...modal.querySelectorAll("[data-folder]")].map((f) => f.getAttribute("data-folder"))).toEqual(["Models", "Models/Rocks"]);
    modal.querySelector<HTMLButtonElement>('[aria-labelledby="pack-pin-1"]')!.click();
    await flush();
    expect(net.to("/v1/packages/1/pinned").map((s) => s.body)).toEqual([{ pinned: true }]);
    expect(modal.querySelector('[aria-labelledby="pack-pin-1"]')!.getAttribute("aria-checked")).toBe("true");
    modal.querySelector<HTMLButtonElement>('[aria-labelledby="pack-keep-1"]')!.click();
    await flush();
    expect(net.to("/v1/packages/1/keep-cached").map((s) => s.body)).toEqual([{ keep: true }]);
  });

  it("◉ Stats draws package_details: the meta line, TAGS IN THIS PACK and HEAVIEST IN PACK, each leading into the Library", async () => {
    await openPackages();
    press(line("Forest Pack"), "Stats of Forest Pack");
    await flush();
    const modal = () => document.querySelector<HTMLElement>('[data-pack-stats="1"]');
    expect(net.to("/v1/packages/1/details")).toHaveLength(1);
    expect(modal()!.textContent).toContain("Synty · Synty EULA · 1 exported to MyRPG");
    expect([...modal()!.querySelectorAll("[data-pack-tag]")].map((c) => c.textContent?.trim()).slice(0, 2)).toEqual(["animal · 1", "creature · 1"]);
    expect([...modal()!.querySelectorAll("[data-pack-heaviest] .title")].map((t) => t.textContent)).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "Fern_Cluster_01"]);
    // A tag: the Library on the pack, filtered to that tag.
    modal()!.querySelector<HTMLButtonElement>('[data-pack-tag="moss"]')!.click();
    await flush();
    expect(modal()).toBeNull();
    const last = net.to("/v1/library/assets").at(-1)!.url;
    expect(last).toContain("package_id=1");
    expect(decodeURIComponent(last)).toMatch(/tags=moss/);
    // A heaviest asset: the Library on the pack, searched to its name.
    nav("Packages").click();
    flushSync();
    await flush();
    press(line("Forest Pack"), "Stats of Forest Pack");
    await flush();
    [...modal()!.querySelectorAll<HTMLButtonElement>("[data-pack-heaviest] button")][0].click();
    await flush();
    const asked = decodeURIComponent(net.to("/v1/library/assets").at(-1)!.url);
    expect(asked).toContain("package_id=1");
    expect(asked).toContain("Beaver_LowPoly");
  });

  it("Retarget… asks for the archive, shows the GUID count, and moves nothing until the person says yes", async () => {
    server.packs[0] = { ...server.packs[0], archive_present: false };
    await openPackages();
    // Cancelled: nothing is counted.
    press(line("Forest Pack"), "Retarget Forest Pack");
    await flush();
    expect(net.to("/v1/packages/1/retarget-preview")).toEqual([]);
    // Refused by the app (no window): said, and nothing else happens.
    server.pickedFile = { status: 503, json: { error: { code: "unavailable", message: "This app has no window to show that on." } } };
    press(line("Forest Pack"), "Retarget Forest Pack");
    await flush();
    expect(toasts()).toContain("This app has no window to show that on.");
    services.toasts.clear();
    // Chosen: the count first, the move only on yes.
    server.pickedFile = "D:/Moved/Forest Pack.unitypackage";
    press(line("Forest Pack"), "Retarget Forest Pack");
    await flush();
    const question = () => [...document.querySelectorAll<HTMLElement>('[role="dialog"], [role="alertdialog"]')].find((d) => d.textContent?.includes("Point the pack at this archive?"));
    expect(question()!.textContent).toContain("◆ 40 of 42 entries matched by GUID — 2 would not resolve");
    press(question()!, "Cancel");
    await flush();
    expect(net.to("/v1/packages/1/retarget")).toEqual([]);
    press(line("Forest Pack"), "Retarget Forest Pack");
    await flush();
    press(question()!, "Retarget");
    await flush();
    expect(net.to("/v1/packages/1/retarget").map((s) => s.body)).toEqual([{ path: "D:/Moved/Forest Pack.unitypackage" }]);
    expect(toasts()).toContain("Forest Pack now points at D:/Moved/Forest Pack.unitypackage");
  });

  it("Settings' EXTRACTED PACKS offers the same Retarget… on a cached pack whose archive has gone — the same dialog, count and write", async () => {
    server.storage = {
      kept_folders: 2, preview_cache_bytes: 0, preview_cache_files: 0, reclaimable_bytes: 0, reclaimable_files: 0, reclaimable_folders: 0,
      packs: [
        { id: 2, name: "Medieval Props", files: 4, keep_cached: true, archive_present: true, package_path: "D:/Packs/Medieval Props.unitypackage" },
        { id: 1, name: "Forest Pack", files: 3, keep_cached: false, archive_present: false, package_path: "D:/Packs/Forest Pack.unitypackage" },
      ],
    };
    await ready();
    nav("Settings").click();
    flushSync();
    await flush();
    const card = () => document.querySelector<HTMLElement>('[data-screen="settings"] [data-settings="workspace"]')!;
    expect(card().textContent).toContain("3 files extracted · evictable · archive missing — never reclaimed");
    expect(card().textContent).not.toContain("Retarget… in Packages");
    expect([...card().querySelectorAll("button")].filter((b) => b.textContent?.trim() === "Retarget…").map((b) => b.getAttribute("aria-label"))).toEqual(["Retarget Forest Pack"]);
    // Refused by the app (no window): said, and nothing is counted — no dialog is ever drawn here.
    server.pickedFile = { status: 503, json: { error: { code: "unavailable", message: "This app has no window to show that on." } } };
    press(card(), "Retarget Forest Pack");
    await flush();
    expect(net.to("/v1/system/pick-file").map((s) => s.body)).toEqual([{ title: "Where is Forest Pack now?", extensions: ["unitypackage"] }]);
    expect(toasts()).toContain("This app has no window to show that on.");
    expect(net.to("/v1/packages/1/retarget-preview")).toEqual([]);
    services.toasts.clear();
    // Chosen: Packages' question, the count first, the move only on yes.
    server.pickedFile = "D:/Moved/Forest Pack.unitypackage";
    press(card(), "Retarget Forest Pack");
    await flush();
    const question = () => [...document.querySelectorAll<HTMLElement>('[role="dialog"], [role="alertdialog"]')].find((d) => d.textContent?.includes("Point the pack at this archive?"));
    expect(question()!.textContent).toContain("◆ 40 of 42 entries matched by GUID — 2 would not resolve");
    press(question()!, "Retarget");
    await flush();
    expect(net.to("/v1/packages/1/retarget").map((s) => s.body)).toEqual([{ path: "D:/Moved/Forest Pack.unitypackage" }]);
    expect(toasts()).toContain("Forest Pack now points at D:/Moved/Forest Pack.unitypackage");
    // The write moved the catalog: the card is measured again.
    expect(net.to("/v1/storage").length).toBeGreaterThan(1);
  });

  it("a pack never unpacked whose archive is there offers Extract, a job", async () => {
    server.packs[1] = { ...server.packs[1], extracted: false };
    await openPackages();
    press(line("Medieval Props"), "Extract Medieval Props");
    await flush();
    expect(net.to("/v1/packages/unpack").map((s) => s.body)).toEqual([{ package_id: 2 }]);
    expect(line("Forest Pack").querySelector('button[aria-label^="Extract"]')).toBeNull();
  });
});

describe("Unity Assets (UI-SPEC §0.2, §19)", () => {
  const nav = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes(label))!;
  const flush = async () => {
    for (let i = 0; i < 3; i++) {
      await settle();
      flushSync();
    }
  };

  it("Add Unity packages… asks for a folder, looks in it as a job, lists what it found once the job is done, and adds what is ticked", async () => {
    server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true } : p));
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    expect([...document.querySelectorAll('[data-screen="unity"] article')].map((a) => a.getAttribute("aria-label"))).toEqual(["Forest Pack"]);
    server.picked = "D:/Packs";
    document.querySelector<HTMLButtonElement>('[data-anchor="unity.add"]')!.click();
    await flush();
    expect(net.to("/v1/packages/discover").map((s) => s.body)).toEqual([{ path: "D:/Packs" }]);
    expect(document.querySelector("[data-import-packs]")).toBeNull(); // not before the search is done
    server.jobs = { active: [], recent: [{ job_id: "d1", kind: "discover", label: "Look for packs in Packs", origin: "user", state: "done", done: 2, total: 2, cancellable: false, changed: 2 }] };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 5, config_gen: 0, origins: ["user"] });
    await flush();
    const dialog = document.querySelector<HTMLElement>("[data-import-packs]")!;
    expect(dialog.textContent).toContain('Already in the library as "POLYGON City"');
    const boxes = [...dialog.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')];
    expect(boxes.map((b) => b.checked)).toEqual([true, false]); // the one already in the catalog is left unticked
    [...dialog.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Add 1 package")!.click();
    await flush();
    expect(net.to("/v1/packages/import").map((s) => s.body)).toEqual([{ path: "D:/Packs", packs: [{ abs_path: "D:/Packs/Trees.unitypackage" }] }]);
    expect(toasts()).toContain("Added 1 package — each is its own library");
    expect(document.querySelector("[data-import-packs]")).toBeNull();
  });

  it("↻ Sync starts sync_package; when its job is done, what it found is a toast", async () => {
    server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true, version: "1.1.0" } : p));
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    expect(document.querySelector('[data-screen="unity"] article')!.textContent).toContain("Synty · v1.1.0");
    document.querySelector<HTMLButtonElement>('button[aria-label="Sync Forest Pack"]')!.click();
    await flush();
    expect(net.to("/v1/packages/1/sync")).toHaveLength(1);
    expect(toasts()).toContain("Re-reading Forest Pack — the tray shows how far it got");
    expect(net.to("/v1/jobs/s1")).toEqual([]); // not before the job is done
    server.jobs = { active: [], recent: [{ job_id: "s1", kind: "sync", label: "Sync a pack", origin: "user", state: "done", done: 1, total: 1, cancellable: false, finished_at: Date.now() / 1000, finished_at_ms: Date.now() }] };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 7, config_gen: 0, origins: ["user"] });
    await flush();
    await flush();
    expect(net.to("/v1/jobs/s1")).toHaveLength(1);
    expect(toasts()).toContain("↻ Synced Forest Pack: 3 entries · 1 new · 1 no longer in the archive — kept, nothing removed");
  });

  it("Open → is the pack's browser: its folders counted in a rail, its entries marked by type; a folder narrows the list; Extract selected pulls only the ticked ones; Browse in Library → leaves for the Library", async () => {
    server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true } : p));
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    document.querySelector<HTMLButtonElement>('button[aria-label="Open Forest Pack"]')!.click();
    await flush();
    const browser = document.querySelector<HTMLElement>('[data-pack-browser="1"]')!;
    // Two reads: the whole archive's folders (limit 1), and the first page of every entry.
    expect(net.to("/v1/packages/1/entries").map((r) => new URL(r.url, "http://x").search).sort()).toEqual(["?limit=1", "?limit=500&offset=0"]);
    const rail = browser.querySelector<HTMLElement>("[data-entry-tree]")!;
    expect([...rail.querySelectorAll("[data-folder]")].map((r) => [r.getAttribute("data-folder"), r.querySelector(".count")?.textContent])).toEqual([
      ["", "5"],
      ["Assets", "5"],
      ["Assets/Forest", "5"],
      ["Assets/Forest/Rocks", "2"],
    ]);
    expect([...browser.querySelectorAll("[data-entry-folder]")].map((g) => g.getAttribute("data-entry-folder"))).toEqual(["Assets/Forest", "Assets/Forest/Rocks"]);
    expect(browser.textContent).toContain("5 ENTRIES IN THE ARCHIVE · 1 SURGICALLY EXTRACTED");
    // The type's mark, from PackEntry.media_type; none for a script.
    const mark = (guid: string) => browser.querySelector(`[data-entry="${guid}"] [role="img"]`)?.getAttribute("aria-label") ?? null;
    expect(["g1", "g4", "g5"].map(mark)).toEqual(["Model", "Texture", null]);
    const extract = browser.querySelector<HTMLButtonElement>("[data-extract-selected]")!;
    expect(extract.disabled).toBe(true);
    browser.querySelector<HTMLInputElement>('[data-entry="g2"] input')!.click();
    flushSync();
    // A folder narrows the list: package_entries of that folder; the tick stays.
    rail.querySelector<HTMLButtonElement>('[data-folder="Assets/Forest/Rocks"]')!.click();
    await flush();
    expect(net.to("/v1/packages/1/entries").some((r) => r.url.includes("folder=Assets%2FForest%2FRocks"))).toBe(true);
    expect([...browser.querySelectorAll("[data-entry]")].map((e) => e.getAttribute("data-entry"))).toEqual(["g3", "g5"]);
    expect(rail.querySelector('[data-folder="Assets/Forest/Rocks"]')!.getAttribute("aria-current")).toBe("true");
    browser.querySelector<HTMLInputElement>('[data-entry="g3"] input')!.click();
    flushSync();
    expect(extract.textContent).toContain("(2)");
    extract.click();
    await flush();
    expect(net.to("/v1/packages/1/extract").map((s) => s.body)).toEqual([{ guids: ["g2", "g3"] }]);
    // Long work is a row in the jobs dock, not a toast (designs 2 §13).
    expect(toasts().filter((t) => t?.startsWith("Extracting"))).toEqual([]);
    [...browser.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes("Browse in Library"))!.click();
    await flush();
    expect(document.querySelector('[data-screen="library"]')).not.toBeNull();
  });

  it("the browser previews an image entry from the archive before extraction, says when there is none, and pages by next_offset", async () => {
    ENTRY_PAGE_CUT = 3;
    server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true } : p));
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    document.querySelector<HTMLButtonElement>('button[aria-label="Open Forest Pack"]')!.click();
    await flush();
    const browser = document.querySelector<HTMLElement>('[data-pack-browser="1"]')!;
    const name = (label: string) => [...browser.querySelectorAll<HTMLButtonElement>("[data-entry] button")].find((b) => b.textContent === label)!;
    // An image entry: its picture is package_entry_preview's URL.
    name("Moss_Albedo.png").click();
    flushSync();
    const preview = () => browser.querySelector<HTMLElement>("[data-entry-preview]");
    expect(preview()!.getAttribute("data-entry-preview")).toBe("g4");
    expect(preview()!.querySelector("img")!.getAttribute("src")).toBe(OPERATIONS.package_entry_preview.path.replace("{package_id}", "1").replace("{guid}", "g4"));
    // The engine refuses it (a picture it cannot draw): the panel says so instead.
    preview()!.querySelector("img")!.dispatchEvent(new Event("error"));
    flushSync();
    expect(preview()!.querySelector("img")).toBeNull();
    expect(preview()!.textContent).toContain("could not draw this picture");
    // A model (FBX): drawn from the archive too, by the same operation.
    name("Fern_Cluster_01.fbx").click();
    flushSync();
    expect(preview()!.querySelector("img")!.getAttribute("src")).toBe(OPERATIONS.package_entry_preview.path.replace("{package_id}", "1").replace("{guid}", "g2"));
    preview()!.querySelector("img")!.dispatchEvent(new Event("error"));
    flushSync();
    expect(preview()!.textContent).toContain("could not draw this model");
    // Paging: the engine cut the page at 3; Next asks from its next_offset, Prev goes back.
    const pager = () => browser.querySelector<HTMLElement>("[data-entry-pager]")!;
    const step = (label: string) => [...pager().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes(label))!;
    expect(pager().textContent).toContain("1–3 of 5");
    expect(step("Prev").disabled).toBe(true);
    step("Next").click();
    await flush();
    expect(net.to("/v1/packages/1/entries").some((r) => r.url.includes("offset=3"))).toBe(true);
    expect([...browser.querySelectorAll("[data-entry]")].map((e) => e.getAttribute("data-entry"))).toEqual(["g3", "g5"]);
    expect(pager().textContent).toContain("4–5 of 5");
    expect(step("Next").disabled).toBe(true);
    // A script: no picture — its text, read from the archive and listed read only (designs 9).
    name("RockSpawner.cs").click();
    flushSync();
    expect(preview()!.querySelector("img")).toBeNull();
    await flush();
    expect(net.to("/v1/packages/1/entries/g5/text")).toHaveLength(1);
    expect(net.to("/v1/packages/1/entries/g5/hierarchy")).toEqual([]);
    const listing = preview()!.querySelector<HTMLElement>('[data-entry-listing="text"]')!;
    expect(listing.querySelector('[data-anchor="pack.pane.listing.head"]')!.textContent).toBe("C# · 1 LINE");
    expect(listing.querySelector('[data-anchor="pack.pane.code.text"]')!.textContent).toBe("public class RockSpawner {}");
    step("Prev").click();
    await flush();
    expect([...browser.querySelectorAll("[data-entry]")].map((e) => e.getAttribute("data-entry"))).toEqual(["g1", "g2", "g4"]);
  });

  it("⇢ Add to project: its dependency count from the archive, disabled with the reason while no project is active, then a job followed to its typed result and the import's own end", async () => {
    server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true } : p));
    wire = { projects: [], batches: [], candidates: [] };
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    document.querySelector<HTMLButtonElement>('button[aria-label="Open Forest Pack"]')!.click();
    await flush();
    const browser = document.querySelector<HTMLElement>('[data-pack-browser="1"]')!;
    // The third column: a picture's size as the engine records it.
    expect(browser.querySelector('[data-entry="g4"] [data-entry-third]')?.textContent).toBe("2048²");
    expect(browser.querySelector('[data-entry="g2"] [data-entry-third]')).toBeNull();
    [...browser.querySelectorAll<HTMLButtonElement>("[data-entry] button")].find((b) => b.textContent === "Fern_Cluster_01.fbx")!.click();
    await flush();
    expect(net.to("/v1/packages/1/entries/g2/dependencies")).toHaveLength(1);
    const deps = browser.querySelector<HTMLElement>('[data-entry-deps="g2"]')!;
    expect(deps.querySelector("strong")!.textContent).toBe("at least 2 dependencies");
    expect(deps.textContent).toContain("there may be more than it found");
    expect(deps.textContent).toContain("1 reference points outside this pack");
    // No project: the button waits, and says why where it can be read.
    const add = browser.querySelector<HTMLButtonElement>("[data-entry-add]")!;
    expect(add.disabled).toBe(true);
    expect(add.title).toContain("No Unity project is active");
    expect(deps.closest("[data-entry-no-project]")).not.toBeNull();
    // A project becomes active (the switcher, elsewhere): the button is offered.
    wire.projects = [{ id: 1, name: "MyRPG", project_path: "D:/Unity/MyRPG", is_active: true, color: null, dest_subfolder: "Imported" }];
    feed().emit("changed", { catalog_gen: ++server.gen, jobs_gen: 0, config_gen: 0, origins: ["user"] });
    await flush();
    expect(add.disabled).toBe(false);
    expect(deps.textContent).toContain("into MyRPG");
    add.click();
    await flush();
    expect(net.to("/v1/packages/1/entries/import").map((s) => s.body)).toEqual([{ guids: ["g2"], project_id: 1 }]);
    expect(toasts()).toContain("Adding Fern_Cluster_01.fbx to MyRPG — what it needs is extracted from the archive first; the tray follows it");
    expect(net.to("/v1/jobs/a1")).toEqual([]); // not before the job is done
    // The person leaves the screen; the job ends: its typed result is said, not_importable named.
    nav("Library").click();
    flushSync();
    await flush();
    server.jobs = {
      active: [{ job_id: "i9", kind: "import", label: "Import 2 assets into MyRPG", origin: "user", state: "queued", done: 0, total: 2, cancellable: true }],
      recent: [{ job_id: "a1", kind: "add_to_project", label: "Add 1 entry to MyRPG", origin: "user", state: "done", done: 1, total: 1, cancellable: false, finished_at: Date.now() / 1000, finished_at_ms: Date.now() }],
    };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 11, config_gen: 0, origins: ["user"] });
    await flush();
    await flush();
    expect(net.to("/v1/jobs/a1")).toHaveLength(1);
    expect(toasts()).toContain(
      "Added Fern_Cluster_01.fbx to MyRPG: 2 assets importing · 2 extracted from the archive — not importable: RockSpawner.cs · 1 reference outside the pack not brought · its references were read only up to the app's bounds",
    );
    // The import's own job (import_job_id) is followed too: when the plugin acks it, that is said.
    server.jobs = { active: [], recent: [{ job_id: "i9", kind: "import", label: "Import 2 assets into MyRPG", origin: "user", state: "done", done: 2, total: 2, cancellable: false, finished_at: Date.now() / 1000, finished_at_ms: Date.now() }] };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 12, config_gen: 0, origins: ["user"] });
    await flush();
    await flush();
    expect(toasts()).toContain("MyRPG took what Fern_Cluster_01.fbx brought — the import is recorded");
  });

  it("an entry ⇢ Add to project could not carry is marked not importable on its row, by GUID (not_importable_guids)", async () => {
    server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true } : p));
    wire = { projects: [{ id: 1, name: "MyRPG", project_path: "D:/Unity/MyRPG", is_active: true, color: null, dest_subfolder: "Imported" }], batches: [], candidates: [] };
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    document.querySelector<HTMLButtonElement>('button[aria-label="Open Forest Pack"]')!.click();
    await flush();
    const browser = document.querySelector<HTMLElement>('[data-pack-browser="1"]')!;
    const marked = () => [...browser.querySelectorAll<HTMLElement>("[data-entry]")].filter((r) => r.textContent?.includes("not importable")).map((r) => r.dataset.entry);
    expect(marked()).toEqual([]);
    [...browser.querySelectorAll<HTMLButtonElement>("[data-entry] button")].find((b) => b.textContent === "Fern_Cluster_01.fbx")!.click();
    await flush();
    browser.querySelector<HTMLButtonElement>("[data-entry-add]")!.click();
    await flush();
    server.jobs = { active: [], recent: [{ job_id: "a1", kind: "add_to_project", label: "Add 1 entry to MyRPG", origin: "user", state: "done", done: 1, total: 1, cancellable: false, finished_at: Date.now() / 1000, finished_at_ms: Date.now() }] };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 11, config_gen: 0, origins: ["user"] });
    await flush();
    await flush();
    // The script the closure reached is marked — by its GUID, not by matching names — and only it.
    expect(marked()).toEqual(["g5"]);
    expect(browser.querySelector('[data-entry="g5"] [data-anchor="pack.entry.skipped"]')?.getAttribute("title")).toContain("brought the assets it uses");
  });

  it("a sound entry is drawn as its waveform from the archive, its length beside its size", async () => {
    const sound = { guid: "g6", pathname: "Assets/Forest/Birds.wav", size_bytes: 400000, extracted: false, media_type: "audio" } as unknown as (typeof ENTRIES)[number];
    ENTRIES.splice(3, 0, sound); // in pathname order, after the folder's other entries
    try {
      server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true } : p));
      await ready();
      nav("Unity Assets").click();
      flushSync();
      await flush();
      document.querySelector<HTMLButtonElement>('button[aria-label="Open Forest Pack"]')!.click();
      await flush();
      const browser = document.querySelector<HTMLElement>('[data-pack-browser="1"]')!;
      [...browser.querySelectorAll<HTMLButtonElement>("[data-entry] button")].find((b) => b.textContent === "Birds.wav")!.click();
      await flush();
      expect(net.to("/v1/packages/1/entries/g6/waveform").map((r) => new URL(r.url, "http://x").searchParams.get("bars"))).toEqual(["24"]);
      const preview = browser.querySelector<HTMLElement>('[data-entry-preview="g6"]')!;
      expect(preview.querySelector('[data-entry-deps-count="0"]')?.textContent).toMatch(/^Adds this file into .+ — it needs nothing else from the archive\.$/);
      expect(preview.querySelector("[data-entry-wave]")!.getAttribute("data-entry-wave")).toBe("24");
      expect(preview.textContent).toContain("sound · 391 KB · 0:03 · in the archive only");
      // ▶ plays it out of the archive (`package_entry_audio`) — an <audio src>, nothing extracted.
      const played: string[] = [];
      const play = HTMLMediaElement.prototype.play;
      const pause = HTMLMediaElement.prototype.pause;
      HTMLMediaElement.prototype.play = function (this: HTMLMediaElement) {
        played.push(this.src);
        return Promise.resolve();
      };
      HTMLMediaElement.prototype.pause = () => {};
      try {
        preview.querySelector<HTMLButtonElement>('[data-entry-play="g6"] button[aria-label="Play Birds.wav"]')!.click();
        await flush();
        expect(played.map((src) => new URL(src).pathname)).toEqual(["/v1/packages/1/entries/g6/audio"]);
        expect(preview.querySelector('[data-entry-play="g6"] button[aria-label="Pause Birds.wav"]')).not.toBeNull();
        expect(net.sent.filter((s) => s.method !== "GET")).toEqual([]);
      } finally {
        HTMLMediaElement.prototype.play = play;
        HTMLMediaElement.prototype.pause = pause;
      }
      // A picture asks for no waveform.
      [...browser.querySelectorAll<HTMLButtonElement>("[data-entry] button")].find((b) => b.textContent === "Moss_Albedo.png")!.click();
      await flush();
      expect(net.to("/v1/packages/1/entries/g4/waveform")).toEqual([]);
    } finally {
      ENTRIES.splice(ENTRIES.indexOf(sound), 1);
    }
  });

  it("a ↻ Sync's result is still said after the person has left Unity Assets", async () => {
    server.packs = server.packs.map((p) => (p.id === 1 ? { ...p, pinned: true } : p));
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    document.querySelector<HTMLButtonElement>('button[aria-label="Sync Forest Pack"]')!.click();
    await flush();
    nav("Library").click();
    flushSync();
    await flush();
    expect(document.querySelector('[data-screen="unity"]')).toBeNull();
    server.jobs = { active: [], recent: [{ job_id: "s1", kind: "sync", label: "Sync a pack", origin: "user", state: "done", done: 1, total: 1, cancellable: false, finished_at: Date.now() / 1000, finished_at_ms: Date.now() }] };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 9, config_gen: 0, origins: ["user"] });
    await flush();
    await flush();
    expect(net.to("/v1/jobs/s1")).toHaveLength(1);
    expect(toasts()).toContain("↻ Synced Forest Pack: 3 entries · 1 new · 1 no longer in the archive — kept, nothing removed");
  });

  it("a cancelled folder dialog starts nothing; a refused one says why", async () => {
    await ready();
    nav("Unity Assets").click();
    flushSync();
    await flush();
    document.querySelector<HTMLButtonElement>('[data-anchor="unity.add"]')?.click();
    await flush();
    expect(net.to("/v1/packages/discover")).toEqual([]);
    server.picked = { status: 503, json: { error: { code: "unavailable", message: "This app has no window to show that on." } } };
    [...document.querySelectorAll<HTMLButtonElement>('[data-screen="unity"] button')].find((b) => b.textContent?.includes("Add Unity packages"))!.click();
    await flush();
    expect(toasts()).toContain("This app has no window to show that on.");
    expect(net.to("/v1/packages/discover")).toEqual([]);
  });
});

describe("Projects: RECENT EXPORTS and the Connect wizard (UI-SPEC §16.1, §17)", () => {
  const flush = async () => {
    for (let i = 0; i < 4; i++) {
      await settle();
      flushSync();
    }
  };
  const chip = () => document.querySelector<HTMLButtonElement>('[data-anchor="topbar.project"]')!;
  const switcher = () => document.querySelector<HTMLElement>("[data-project-switcher]");
  const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]');
  const inDialog = (text: string) => [...dialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(text))!;
  const openSwitcher = async () => {
    chip().click();
    await flush();
  };
  const openWizard = async () => {
    await openSwitcher();
    [...switcher()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes("Connect Unity project…"))!.click();
    await flush();
  };

  beforeEach(() => {
    wire = {
      projects: [{ id: 1, name: "MyRPG", project_path: "D:/Unity/MyRPG", is_active: true, color: "var(--ls-success)", dest_subfolder: "Imported", unity_version: "6000.0.23f1", staged: 0, imported: 4 }],
      batches: [
        { batch_id: "b9", project_id: 2, project_name: "Other", dest: "Assets/X", file_count: 9, imported_at: Date.now() / 1000 - 60 },
        { batch_id: "b1", project_id: 1, project_name: "MyRPG", dest: "Assets/Imported", file_count: 4, imported_at: Date.now() / 1000 - 600 },
      ],
      candidates: [],
    };
  });

  it("RECENT EXPORTS lists the active project's runs; ↩ undo asks, and yes undoes that run and says what it did", async () => {
    await ready();
    await openSwitcher();
    const asked = net.to("/v1/history/imports").map((s) => new URL(s.url, "http://x").searchParams);
    expect(asked.map((p) => [p.get("project_id"), p.get("limit")])).toEqual([["1", "4"]]);
    expect([...switcher()!.querySelectorAll("[data-batch]")].map((r) => r.getAttribute("data-batch"))).toEqual(["b1"]); // not Other's
    switcher()!.querySelector<HTMLButtonElement>('[data-batch="b1"] button')!.click();
    await flush();
    expect(switcher()).toBeNull();
    expect(dialog()!.textContent).toContain("Undo this import?");
    expect(net.to("/v1/history/imports/undo")).toEqual([]); // nothing before yes
    inDialog("Undo import").click();
    await flush();
    expect(net.to("/v1/history/imports/undo").map((s) => s.body)).toEqual([{ batch_id: "b1" }]);
    expect(toasts()).toContain("↩ 3 files from MyRPG removed to the Recycle Bin · 1 left alone (gone already, or outside the run's folder)");
  });

  it("Connect: step 1 lists project_candidates; picking one shows what its files say, and Connect is one register_project with the destination and dot", async () => {
    wire.candidates = [
      { found_by: "unity_hub", name: "SpaceMiner", path: "G:/Projects/SpaceMiner", unity: true, unity_version: "6000.0.32f1", pipeline: "urp" },
      { found_by: "beside_project", name: "CozyFarm", path: "G:/Projects/CozyFarm", unity: true, unity_version: "2022.3.14f1", pipeline: "built_in" },
    ];
    await ready();
    await openWizard();
    expect(net.to("/v1/projects/candidates")).toHaveLength(1);
    expect(dialog()!.querySelector("[data-connect-none]")).toBeNull();
    [...dialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes("CozyFarm"))!.click();
    await flush();
    expect(dialog()!.textContent).toContain("step 2 / 2 · confirm");
    expect(dialog()!.textContent).toContain("Unity 2022.3.14f1 — ProjectVersion.txt");
    expect(dialog()!.textContent).toContain("Built-in RP");
    inDialog("Connect project").click();
    await flush();
    expect(net.to("/v1/projects/register").map((s) => s.body)).toEqual([{ project_path: "G:/Projects/CozyFarm", unity_version: "2022.3.14f1", pipeline: "built_in", dest_subfolder: "Imported", color: "var(--ls-danger)" }]);
    expect(net.to("/v1/projects/2")).toEqual([]); // one write
    expect(toasts()).toContain("✓ Connected CozyFarm — exports land in Assets/Imported/");
  });

  it("Connect: Browse asks the app for the folder, inspects it, step 2 says what its files say, and Connect registers it with its destination and dot", async () => {
    await ready();
    await openWizard();
    expect(switcher()).toBeNull();
    expect(dialog()!.textContent).toContain("step 1 / 2 · pick folder");
    expect(dialog()!.querySelector("[data-connect-none]")?.textContent).toContain("does not look for Unity projects on this profile");
    // A folder that is not a Unity project: said, and step 1 stays.
    server.picked = "G:/Projects/Blender_Exports";
    inDialog("⌕ Browse elsewhere").click();
    await flush();
    expect(toasts()).toContain("Blender_Exports has no ProjectSettings folder — it is not a Unity project");
    expect(dialog()!.textContent).toContain("step 1 / 2");
    services.toasts.clear();
    // Refused by the app (no window to show a dialog on): said, and the wizard stays on step 1.
    server.picked = { status: 503, json: { error: { code: "unavailable", message: "This app has no window to show that on." } } };
    inDialog("⌕ Browse elsewhere").click();
    await flush();
    expect(toasts()).toContain("This app has no window to show that on.");
    expect(dialog()!.textContent).toContain("step 1 / 2");
    // Cancelled: nothing changes.
    server.picked = null;
    inDialog("⌕ Browse elsewhere").click();
    await flush();
    expect(dialog()!.textContent).toContain("step 1 / 2");
    server.picked = "G:/Projects/SpaceMiner";
    inDialog("⌕ Browse elsewhere").click();
    await flush();
    expect(dialog()!.textContent).toContain("step 2 / 2 · confirm");
    expect(dialog()!.textContent).toContain("G:/Projects/SpaceMiner");
    expect(net.to("/v1/projects/inspect").map((s) => new URL(s.url, "http://x").searchParams.get("path"))).toEqual(["G:/Projects/Blender_Exports", "G:/Projects/SpaceMiner"]);
    expect(dialog()!.textContent).toContain("Unity 6000.0.32f1 — ProjectVersion.txt");
    [...dialog()!.querySelectorAll<HTMLButtonElement>('[aria-label="Destination presets"] button')].find((b) => b.textContent?.trim() === "Assets/ThirdParty")!.click();
    flushSync();
    inDialog("Connect project").click();
    await flush();
    expect(net.to("/v1/projects/register").map((s) => s.body)).toEqual([{ project_path: "G:/Projects/SpaceMiner", unity_version: "6000.0.32f1", pipeline: "urp", dest_subfolder: "ThirdParty", color: "var(--ls-danger)" }]);
    expect(net.to("/v1/projects/2")).toEqual([]); // one write
    expect(toasts()).toContain("✓ Connected SpaceMiner — exports land in Assets/ThirdParty/");
    expect(dialog()).toBeNull();
  });

  it("a folder already connected says so, keeps its dot, and connecting it again makes it active", async () => {
    wire.projects = [...wire.projects.map((p) => ({ ...p, is_active: false })), { id: 2, name: "Old", project_path: "D:/Unity/Old", is_active: true, color: null, dest_subfolder: null }];
    await ready();
    await openWizard();
    server.picked = "D:\\Unity\\MyRPG";
    inDialog("⌕ Browse elsewhere").click();
    await flush();
    expect(dialog()!.querySelector("[data-connect-existing]")?.textContent).toContain("Already connected as MyRPG — connecting makes it the active project again");
    expect(dialog()!.querySelector("input")!.value).toBe("Assets/Imported"); // its own destination
    inDialog("Connect project").click();
    await flush();
    // What the folder's files do not say, the catalog's record of it does; no new dot.
    expect(net.to("/v1/projects/register").map((s) => s.body)).toEqual([{ project_path: "D:\\Unity\\MyRPG", unity_version: "6000.0.23f1", dest_subfolder: "Imported" }]);
  });
});

describe("the command palette (UI-SPEC §0.6)", () => {
  const palette = () => document.querySelector<HTMLElement>("[data-palette]");
  const field = () => palette()!.querySelector<HTMLInputElement>('input[role="combobox"]')!;
  const active = () => palette()!.querySelector<HTMLElement>('[role="option"][aria-selected="true"]');
  const options = () => [...palette()!.querySelectorAll<HTMLElement>('[role="option"]')].map((o) => o.querySelector(".label")?.textContent);
  async function flush() {
    for (let i = 0; i < 4; i++) {
      await settle();
      flushSync();
    }
  }
  /** A key as the person presses it: at whatever has focus, bubbling to the window's keymap. */
  async function key(k: string, init: KeyboardEventInit = {}) {
    (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init }));
    await flush();
  }
  const ctrlK = () => key("k", { ctrlKey: true });
  async function type(text: string) {
    field().value = text;
    field().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    // The asset search is asked once typing has paused.
    await new Promise((r) => setTimeout(r, 150));
    await flush();
  }

  it("Ctrl+K opens it anywhere — the search box too — with focus in its field; Escape closes it and gives focus back", async () => {
    await ready();
    const box = document.querySelector<HTMLInputElement>('[data-anchor="topbar.search"] input')!;
    box.focus();
    await ctrlK();
    expect(palette()).not.toBeNull();
    expect(document.activeElement).toBe(field());
    expect(field().getAttribute("aria-activedescendant")).toBe(active()!.id);
    await key("Escape");
    expect(palette()).toBeNull();
    expect(document.activeElement).toBe(box);
    // Nothing was asked of the engine for a palette opened and closed with nothing typed.
    expect(net.to("/v1/library/assets").filter((s) => s.url.includes("limit=6"))).toEqual([]);
  });

  it("finds a screen by what is typed, the arrows move, and Enter goes there", async () => {
    await ready();
    await ctrlK();
    await type("tras");
    expect(active()!.textContent).toContain("Trash");
    await key("ArrowDown");
    await key("ArrowUp");
    expect(active()!.textContent).toContain("Trash");
    await key("Enter");
    expect(palette()).toBeNull();
    expect(document.querySelector('[data-screen="trash"]')).not.toBeNull();
  });

  it("an asset found by name is listed first; Enter shows it in the Library, selected", async () => {
    await ready();
    await ctrlK();
    await type("sword");
    expect(net.to("/v1/library/assets").filter((s) => s.url.includes("limit=6")).map((s) => new URL(s.url, "http://x").searchParams.get("text"))).toEqual(["sword"]);
    expect(options()[0]).toBe("Sword_Iron_02");
    await key("Enter");
    await flush();
    expect(document.querySelector<HTMLInputElement>('[data-anchor="topbar.search"] input')!.value).toBe("Sword_Iron_02");
    expect(net.to("/v1/assets/3/detail")).not.toEqual([]); // the inspector describes it
  });

  it("runs an action on the selection through the asset intent path; a disabled one says why and runs nothing", async () => {
    await ready();
    cards()[1].querySelector<HTMLElement>(".open")!.click();
    await flush();
    await ctrlK();
    await type("play");
    const play = palette()!.querySelector<HTMLElement>('[data-command="action:play"]')!;
    expect(play.getAttribute("aria-disabled")).toBe("true");
    await key("Enter");
    expect(palette()).not.toBeNull();
    expect(palette()!.querySelector('[role="status"]')?.textContent).toContain("Only sounds play");
    await type("add to fav");
    await key("Enter");
    await flush();
    expect(net.to("/v1/assets/favorite").map((s) => s.body)).toEqual([{ asset_ids: [2], on: true }]);
  });

  it("is stopped by an open modal: Ctrl+K behind a dialog opens nothing", async () => {
    await ready();
    cards()[1].querySelector<HTMLElement>(".open")!.click();
    await flush();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true, cancelable: true }));
    await flush();
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain("Remove from the library?");
    await ctrlK();
    expect(palette()).toBeNull();
  });

  it("/ focuses the search box from anywhere, its text selected — never from a text field, nor behind a dialog", async () => {
    await ready();
    const box = document.querySelector<HTMLInputElement>('[data-anchor="topbar.search"] input')!;
    box.value = "rock";
    // From the grid: the box takes focus, and the / is not typed into it.
    cards()[0].querySelector<HTMLElement>(".open")!.focus();
    const slash = new KeyboardEvent("keydown", { key: "/", bubbles: true, cancelable: true });
    document.activeElement!.dispatchEvent(slash);
    await flush();
    expect(document.activeElement).toBe(box);
    expect(slash.defaultPrevented).toBe(true);
    expect([box.selectionStart, box.selectionEnd]).toEqual([0, 4]);
    // In a text field the key is the field's: the box keeps its /, and nothing moves.
    const typed = new KeyboardEvent("keydown", { key: "/", bubbles: true, cancelable: true });
    box.dispatchEvent(typed);
    await flush();
    expect(typed.defaultPrevented).toBe(false);
    // Behind an open dialog it does nothing.
    cards()[1].querySelector<HTMLElement>(".open")!.click();
    await flush();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true, cancelable: true }));
    await flush();
    const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!;
    expect(dialog.textContent).toContain("Remove from the library?");
    const before = document.activeElement;
    await key("/");
    expect(document.activeElement).toBe(before);
    expect(dialog.contains(document.activeElement)).toBe(true);
  });

  it("a tag is listed as stored — namespace:value — and chosen filters the Library by its value; a Settings section is a jump to its card", async () => {
    shelf.vocabTags = [{ id: 9, name: "rock", namespace: "subject", scope: "any", usage: "", color: null, icon: null, count: 3, teach: false }];
    await ready();
    await ctrlK();
    await type("subject:");
    const tag = palette()!.querySelector<HTMLElement>('[data-command="tag:subject:rock"]')!;
    expect(tag.textContent).toContain("subject:rock");
    tag.click();
    await flush();
    expect(palette()).toBeNull();
    expect(net.to("/v1/library/assets").some((s) => new URL(s.url, "http://x").searchParams.getAll("tags").includes("rock"))).toBe(true);
    await ctrlK();
    await type("storage");
    await key("Enter");
    await flush();
    expect(document.querySelector('[data-screen="settings"]')).not.toBeNull();
    expect(document.activeElement?.getAttribute("data-settings")).toBe("storage");
  });
});

describe("drag-in (UI-SPEC §0.6)", () => {
  async function flush() {
    for (let i = 0; i < 4; i++) {
      await settle();
      flushSync();
    }
  }
  const dropDialog = () => document.querySelector<HTMLElement>("[data-drop-dialog]");
  const button = (text: string) => [...dropDialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === text)!;

  it("asks nothing of the desktop until the feed announces a drop; a drag over the window shows the overlay", async () => {
    await ready();
    expect(net.to("/v1/system/drop")).toEqual([]);
    feed().emit("drop", { over: true, id: null });
    flushSync();
    expect(document.querySelector("[data-drop-overlay]")?.textContent).toContain("Files stay where they are");
    feed().emit("drop", { over: false, id: null });
    flushSync();
    expect(document.querySelector("[data-drop-overlay]")).toBeNull();
    expect(net.to("/v1/system/drop")).toEqual([]);
  });

  it("a drop lists each path with what adding it does; Add answers it, and only the new folders start scans", async () => {
    await ready();
    dropped = {
      id: 4,
      items: [
        { path: "D:\\Assets\\Forest", verdict: "add", library: null },
        { path: "D:\\Assets\\Synty\\Props", verdict: "inside", library: "Synty" },
        { path: "D:\\Assets\\rock.png", verdict: "file", library: null },
      ],
      more: 0,
    };
    feed().emit("drop", { over: false, id: 4 });
    await flush();
    expect(dropDialog()!.textContent).toContain("Nothing is copied, moved or changed");
    expect([...dropDialog()!.querySelectorAll("[data-verdict]")].map((li) => li.getAttribute("data-verdict"))).toEqual(["add", "inside", "file"]);
    expect(dropDialog()!.textContent).toContain("inside the library Synty");
    button("Add 1 folder").click();
    await flush();
    expect(net.to("/v1/system/drop/4").map((s) => s.body)).toEqual([{ add: true }]);
    expect(dropDialog()).toBeNull();
    expect(toasts()[0]).toContain("Adding 1 folder");
  });

  it("Escape forgets the drop and adds nothing; a drop with nothing to add offers only Close", async () => {
    await ready();
    dropped = { id: 5, items: [{ path: "D:\\Assets\\rock.png", verdict: "file", library: null }], more: 0 };
    feed().emit("drop", { over: false, id: 5 });
    await flush();
    expect(button("Close — nothing to add")).toBeDefined();
    (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await flush();
    expect(net.to("/v1/system/drop/5").map((s) => s.body)).toEqual([{ add: false }]);
    expect(dropDialog()).toBeNull();
  });
});
describe("first-run onboarding (UI-SPEC §1)", () => {
  async function flush() {
    for (let i = 0; i < 5; i++) {
      await settle();
      flushSync();
    }
  }
  const panel = () => document.querySelector<HTMLElement>("[data-onboarding]");
  const button = (text: string) => [...panel()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(text))!;
  const SETTINGS = { m_kb: 1024, l_kb: 4096, xl_kb: 8192, cap_kb: 10240, confirm_before_trash: true, skip_onboarding: false, auto_identify: true, api_tagging_enabled: false };
  const puts = () => net.to("/v1/settings").filter((s) => s.method === "PUT").map((s) => s.body as Record<string, unknown>);

  it("opens only on a first run the engine has not skipped", async () => {
    await ready();
    expect(panel(), "a returning library: no panel").toBeNull();
  });

  it("a folder chosen is listed, nothing is written until Scan; the scan's jobs are followed, and dismissing is for good", async () => {
    firstRun = { on: true, sources: [], settings: { ...SETTINGS }, candidates: [] };
    server.picked = "D:\\Assets\\Forest";
    await ready();
    await flush();
    expect(panel()?.getAttribute("data-onboarding")).toBe("1");
    expect(panel()!.textContent).toContain("Point it at your hoard.");
    expect(panel()!.textContent).toContain("No Unity cache found");
    expect(panel()!.textContent).toContain("Cloud tagging is off");
    expect(button("⌕ Scan").disabled).toBe(true);
    button("+ Add another folder…").click();
    await flush();
    expect(panel()!.querySelector("[data-source]")?.textContent).toContain("not scanned yet");
    expect(net.sent.filter((s) => s.method !== "GET").map((s) => s.url)).toEqual(["/v1/system/pick-folder"]);
    button("⌕ Scan 1 new source").click();
    await flush();
    expect(net.to("/v1/sources").filter((s) => s.method === "POST").map((s) => s.body)).toEqual([{ path: "D:\\Assets\\Forest" }]);
    expect(panel()?.getAttribute("data-onboarding")).toBe("2");
    expect(panel()!.textContent).toContain("Scanning your libraries…");
    server.jobs = { active: [], recent: [{ job_id: "scan-1", kind: "scan", label: "Scan Forest", origin: "user", state: "done", done: 1, total: 1, cancellable: false, error: null, changed: 12, finished_at: 1 }] };
    feed().emit("changed", { catalog_gen: server.gen, jobs_gen: 11, config_gen: 0, origins: ["user"] });
    await flush();
    expect(panel()!.textContent).toContain("Scan complete.");
    expect(panel()!.querySelector("[data-onboarding-log]")?.textContent).toContain("✓ Scan Forest — 12 assets indexed");
    expect(panel()!.textContent).toContain("Appraisal has started");
    button("Open library →").click();
    await flush();
    expect(panel()).toBeNull();
    expect(puts().map((b) => b.skip_onboarding)).toEqual([true]);
  });

  it("with no folder dialog (503) the path is typed; Skip writes the flag and adds nothing", async () => {
    firstRun = { on: true, sources: [], settings: { ...SETTINGS }, candidates: [{ path: "C:\\Unity\\Asset Store-5.x", packs: 3 }] };
    server.picked = { status: 503, json: { error: { code: "unavailable", message: "this app has no desktop" } } };
    await ready();
    await flush();
    expect(panel()!.querySelector("[data-source]")?.textContent).toContain("Unity Asset Store cache");
    expect(panel()!.textContent).toContain("Unity cache auto-detected");
    expect(button("⌕ Scan 1 new source").disabled).toBe(false);
    button("+ Add another folder…").click();
    await flush();
    const field = panel()!.querySelector<HTMLInputElement>("[data-onboarding-path]")!;
    expect(field).not.toBeNull();
    field.value = "D:\\Typed";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    button("Add folder").click();
    await flush();
    expect([...panel()!.querySelectorAll("[data-source]")].map((r) => r.getAttribute("data-source"))).toEqual(["cache:C:\\Unity\\Asset Store-5.x", "pending:D:\\Typed"]);
    expect(toasts()).toEqual([]);
    button("Skip setup").click();
    await flush();
    expect(panel()).toBeNull();
    expect(net.to("/v1/sources").filter((s) => s.method === "POST")).toEqual([]);
    expect(puts().map((b) => b.skip_onboarding)).toEqual([true]);
  });

  it("the appraisal switch writes auto_identify, and only that", async () => {
    firstRun = { on: true, sources: [], settings: { ...SETTINGS }, candidates: [] };
    await ready();
    await flush();
    panel()!.querySelector<HTMLElement>('[role="switch"]')!.click();
    await flush();
    expect(puts().map((b) => [b.auto_identify, b.skip_onboarding])).toEqual([[false, false]]);
    expect(panel()).not.toBeNull();
  });
});

describe("Settings → missing files (UI-SPEC §11.1)", () => {
  async function flush() {
    for (let i = 0; i < 5; i++) {
      await settle();
      flushSync();
    }
  }
  const screen = () => document.querySelector<HTMLElement>('[data-screen="settings"]')!;
  const byText = (root: ParentNode, text: string) => [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(text))!;

  it("a missing file's verdict is shown before anything is written; Relink writes only the same bytes", async () => {
    lost = {
      files: [{ asset_id: 2, name: "Rock_Mossy_03.fbx", rel_path: "Rocks/Rock_Mossy_03.fbx", media_type: "model_3d", size_bytes: 10 }],
      verdicts: {
        "D:\\Other.fbx": { verdict: "different", ok: false, message: "That file's content is not Rock_Mossy_03.fbx's.", path: "D:\\Other.fbx", rel_path: null, other_id: null, other_name: null },
        "D:\\Libraries\\Moved": { verdict: "same", ok: true, message: "Same bytes as Rock_Mossy_03.fbx was catalogued with.", path: "D:\\Libraries\\Moved\\Rock_Mossy_03.fbx", rel_path: "Moved/Rock_Mossy_03.fbx", other_id: null, other_name: null },
      },
    };
    server.pickedFile = { status: 503, json: { error: { code: "unavailable", message: "this app has no desktop" } } };
    await ready();
    [...document.querySelectorAll<HTMLElement>("nav button, nav a, [role='navigation'] button")].find((b) => b.textContent?.trim().startsWith("Settings"))!.click();
    await flush();
    screen().querySelector<HTMLButtonElement>('button[aria-label="Missing files of Synty"]')!.click();
    await flush();
    const panel = screen().querySelector<HTMLElement>("[data-missing-files]")!;
    expect(panel.textContent).toContain("Rocks/Rock_Mossy_03.fbx");
    byText(panel, "Locate…").click();
    await flush();
    const check = (path: string) => {
      const field = panel.querySelector<HTMLInputElement>("[data-missing-path]")!;
      field.value = path;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
      byText(panel, "Check").click();
    };
    check("D:\\Other.fbx");
    await flush();
    expect(panel.querySelector("[data-verdict]")?.getAttribute("data-verdict")).toBe("different");
    expect([...panel.querySelectorAll("button")].some((b) => b.textContent?.startsWith("Relink"))).toBe(false);
    // The verdict stands in the field's place: Close, then Locate… again for another path.
    expect(panel.querySelector("[data-missing-path]")).toBeNull();
    byText(panel, "Close").click();
    await flush();
    byText(panel, "Locate…").click();
    await flush();
    check("D:\\Libraries\\Moved");
    await flush();
    expect(panel.querySelector("[data-verdict]")?.getAttribute("data-verdict")).toBe("same");
    expect(net.to("/v1/assets/2/relink")).toEqual([]);
    byText(panel, "Relink Rock_Mossy_03.fbx").click();
    await flush();
    expect(net.to("/v1/assets/2/relink").map((s) => s.body)).toEqual([{ path: "D:\\Libraries\\Moved\\Rock_Mossy_03.fbx" }]);
    expect(toasts().some((t) => t?.includes("relinked to Moved/Rock_Mossy_03.fbx"))).toBe(true);
  });

  it("a folder of missing files has Locate folder…: the verdict on all of them first, then Relink N files in one step", async () => {
    const frame = (id: number, name: string) => ({ asset_id: id, name: `${name}.png`, rel_path: `Frames/${name}.png`, media_type: "image", size_bytes: 10 });
    lost = {
      files: [frame(2, "gold"), { asset_id: 9, name: "lone.png", rel_path: "lone.png", media_type: "image", size_bytes: 1 }, frame(3, "silver"), frame(4, "bronze")],
      verdicts: {},
      folders: {
        "D:\\Elsewhere": { verdict: "outside", ok: false, message: "That folder is outside Synty's folder.", rel_path: null, total: 3, matched: 0, absorbs: 0, left: [] },
        "D:\\Libraries\\Frames_v2": { verdict: "matched", ok: true, message: "2 of 3 missing files under Frames are in Frames_v2 with the bytes they were catalogued with.", rel_path: "Frames_v2", total: 3, matched: 2, absorbs: 0, left: [{ why: "different", count: 1 }] },
      },
    };
    server.picked = { status: 503, json: { error: { code: "unavailable", message: "this app has no desktop" } } };
    await ready();
    [...document.querySelectorAll<HTMLElement>("nav button, nav a, [role='navigation'] button")].find((b) => b.textContent?.trim().startsWith("Settings"))!.click();
    await flush();
    screen().querySelector<HTMLButtonElement>('button[aria-label="Missing files of Synty"]')!.click();
    await flush();
    const panel = screen().querySelector<HTMLElement>("[data-missing-files]")!;
    // The folder's files together under its well; the lone file at the library's own folder has none.
    const wells = [...panel.querySelectorAll<HTMLElement>("li")].map((li) => li.getAttribute("data-missing-folder") ?? li.getAttribute("data-missing"));
    expect(wells).toEqual(["Frames", "2", "3", "4", "9"]);
    const well = panel.querySelector<HTMLElement>('[data-missing-folder="Frames"]')!;
    expect(well.textContent).toContain("Frames · 3 missing files");
    byText(well, "Locate folder…").click();
    await flush();
    expect(net.to("/v1/system/pick-folder")).toHaveLength(1);
    const check = (path: string) => {
      const field = well.querySelector<HTMLInputElement>("[data-missing-folder-path]")!;
      field.value = path;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
      byText(well, "Check").click();
    };
    check("D:\\Elsewhere");
    await flush();
    expect(well.querySelector("[data-verdict]")?.getAttribute("data-verdict")).toBe("outside");
    expect([...well.querySelectorAll("button")].some((b) => b.textContent?.startsWith("Relink"))).toBe(false);
    byText(well, "Close").click();
    await flush();
    byText(well, "Locate folder…").click();
    await flush();
    check("D:\\Libraries\\Frames_v2");
    await flush();
    expect(well.querySelector("[data-verdict]")?.getAttribute("data-verdict")).toBe("matched");
    expect(well.textContent).toContain("◆ 2 of 3 missing files under Frames");
    expect(net.to("/v1/sources/1/relink-folder-preview").map((s) => new URL(s.url, "http://x").searchParams.get("from"))).toEqual(["Frames", "Frames"]);
    expect(net.to("/v1/sources/1/relink-folder")).toEqual([]);
    byText(well, "Relink 2 files").click();
    await flush();
    expect(net.to("/v1/sources/1/relink-folder").map((s) => s.body)).toEqual([{ from: "Frames", path: "D:\\Libraries\\Frames_v2" }]);
    expect(toasts().some((t) => t?.includes("2 files relinked to Frames_v2"))).toBe(true);
  });

  it("the library relink takes a typed folder where the app has no folder dialog — its count first, then Relink", async () => {
    lost = { files: [], verdicts: {}, away: true };
    server.picked = { status: 503, json: { error: { code: "unavailable", message: "this app has no desktop" } } };
    await ready();
    [...document.querySelectorAll<HTMLElement>("nav button, nav a, [role='navigation'] button")].find((b) => b.textContent?.trim().startsWith("Settings"))!.click();
    await flush();
    byText(screen(), "Relink…").click();
    await flush();
    expect(net.to("/v1/system/pick-folder")).toHaveLength(1);
    const field = screen().querySelector<HTMLInputElement>('[data-relink-path="1"]')!;
    field.value = "E:\\Libraries";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    byText(screen(), "Count matches").click();
    await flush();
    expect(net.to("/v1/sources/1/relink-preview").map((s) => new URL(s.url, "http://x").searchParams.get("path"))).toEqual(["E:\\Libraries"]);
    expect(net.to("/v1/sources/1/relink")).toEqual([]);
    const confirm = [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Relink 3 assets")!;
    confirm.click();
    await flush();
    expect(net.to("/v1/sources/1/relink").map((s) => s.body)).toEqual([{ path: "E:\\Libraries" }]);
    expect(toasts()).toContain("Synty now points at E:\\Libraries");
  });
});

describe("an unreachable file in the Library and Quick Look (UI-SPEC §11.1)", () => {
  async function flush() {
    for (let i = 0; i < 5; i++) {
      await settle();
      flushSync();
    }
  }
  const card = (name: string) => cards().find((c) => c.querySelector(".open")?.textContent === name)!;
  const dialog = () => document.querySelector<HTMLElement>('[data-anchor="quicklook"]');
  const byText = (root: ParentNode, text: string) => [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(text));

  it("a missing file is a stated plate, ⟡ is inert with its reason, and Quick Look locates it — the verdict first, Relink only on the same bytes", async () => {
    lost = {
      files: [{ asset_id: 2, name: "Rock_Mossy_03", rel_path: "Rocks/Rock_Mossy_03.fbx", media_type: "model_3d", size_bytes: 10 }],
      verdicts: {
        "D:\\Other.fbx": { verdict: "different", ok: false, message: "That file's content is not Rock_Mossy_03's.", path: "D:\\Other.fbx", rel_path: null, other_id: null, other_name: null },
        "D:\\Libraries\\Moved": { verdict: "same", ok: true, message: "Same bytes as Rock_Mossy_03 was catalogued with.", path: "D:\\Libraries\\Moved\\Rock_Mossy_03.fbx", rel_path: "Moved/Rock_Mossy_03.fbx", other_id: null, other_name: null },
      },
      unreachable: new Map([[2, { why: "missing", path: "D:\\Libraries\\Rocks\\Rock_Mossy_03.fbx", library: "Synty", since: null }]]),
    };
    server.pickedFile = { status: 503, json: { error: { code: "unavailable", message: "this app has no desktop" } } };
    await ready();
    const rock = card("Rock_Mossy_03");
    const plate = rock.querySelector<HTMLElement>('[data-unreachable="missing"]')!;
    expect(plate.textContent).toContain("file unavailable");
    expect(plate.querySelector("img")).toBeNull();
    // Inert by shape as well as strength (struck through), and still reachable: its reason is its
    // title, a press does nothing.
    const stage = byText(rock, "+ stage")!;
    expect([stage.disabled, stage.getAttribute("aria-disabled"), stage.classList.contains("struck")]).toEqual([false, "true", true]);
    expect(stage.title).toContain("the import would skip it");
    stage.click();
    await flush();
    expect(net.sent.filter((s) => s.method !== "GET")).toEqual([]);
    // A reachable card is untouched.
    expect(card("Beaver_LowPoly").querySelector("[data-unreachable]")).toBeNull();

    // ⤢ stays live: Quick Look's honest panel, its path, Locate….
    rock.querySelector<HTMLButtonElement>('button[aria-label="Quick Look"]')!.click();
    await flush();
    const panel = dialog()!.querySelector<HTMLElement>('[data-unreachable-panel="missing"]')!;
    expect(panel.textContent).toContain("This file isn't reachable");
    expect(panel.querySelector("[data-unreachable-path]")?.textContent).toBe("D:\\Libraries\\Rocks\\Rock_Mossy_03.fbx");
    // As drawn: where it is and why, then both ways back — this one file, or its whole folder.
    expect(panel.textContent).toContain("Synty · Forest Pack — not found where the library last saw it.");
    expect(byText(panel, "Relink library…")).toBeDefined();
    byText(panel, "⌕ Locate…")!.click();
    await flush();
    expect(net.to("/v1/system/pick-file")).toHaveLength(1);
    const check = (path: string) => {
      const field = panel.querySelector<HTMLInputElement>("[data-missing-path]")!;
      field.value = path;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
      byText(panel, "Check")!.click();
    };
    check("D:\\Other.fbx");
    await flush();
    expect(panel.querySelector("[data-verdict]")?.getAttribute("data-verdict")).toBe("different");
    expect(byText(panel, "Relink Rock_Mossy_03")).toBeUndefined();
    byText(panel, "Close")!.click();
    await flush();
    byText(panel, "⌕ Locate…")!.click();
    await flush();
    check("D:\\Libraries\\Moved");
    await flush();
    expect(panel.querySelector("[data-verdict]")?.getAttribute("data-verdict")).toBe("same");
    expect(net.to("/v1/assets/2/relink")).toEqual([]);
    byText(panel, "Relink Rock_Mossy_03")!.click();
    await flush();
    expect(net.to("/v1/assets/2/relink").map((s) => s.body)).toEqual([{ path: "D:\\Libraries\\Moved\\Rock_Mossy_03.fbx" }]);
    expect(toasts().some((t) => t?.includes("relinked to Moved/Rock_Mossy_03.fbx"))).toBe(true);
    // Reachable again: the panel and the plate are gone.
    expect(dialog()?.querySelector("[data-unreachable-panel]") ?? null).toBeNull();
    expect(card("Rock_Mossy_03").querySelector("[data-unreachable]")).toBeNull();
  });

  it("an unavailable library's asset offers Relink library…, which is Settings' WATCHED SOURCES, and Copy path", async () => {
    lost = { files: [], verdicts: {}, unreachable: new Map([[1, { why: "library_unavailable", path: "E:\\Synty\\Beaver_LowPoly.fbx", library: "Synty", since: Math.floor(Date.now() / 1000) - 2 * 86400 }]]) };
    await ready();
    card("Beaver_LowPoly").querySelector<HTMLButtonElement>('button[aria-label="Quick Look"]')!.click();
    await flush();
    const panel = dialog()!.querySelector<HTMLElement>('[data-unreachable-panel="library_unavailable"]')!;
    expect(panel.textContent).toContain("Synty · Forest Pack — the library's folder cannot be reached, last there 2 days ago.");
    expect(byText(panel, "⌕ Locate")).toBeUndefined();
    byText(panel, "Relink library…")!.click();
    await flush();
    expect(document.querySelector('[data-screen="settings"]')).not.toBeNull();
    expect(net.sent.filter((s) => s.method !== "GET")).toEqual([]);
  });

  it("an asset whose pack's archive is gone names the archive and offers Retarget… alone — the pack's own flow, the count first, the write on yes", async () => {
    lost = { files: [], verdicts: {}, unreachable: new Map([[1, { why: "archive_missing", path: "C:\\Cache\\Forest Pack.unitypackage", library: "Synty", since: null }]]) };
    await ready();
    const beaver = card("Beaver_LowPoly");
    expect(beaver.querySelector<HTMLElement>('[data-unreachable="archive_missing"]')!.title).toBe("File unavailable — Forest Pack's archive is not where it was; Quick Look can retarget it");
    beaver.querySelector<HTMLButtonElement>('button[aria-label="Quick Look"]')!.click();
    await flush();
    const panel = dialog()!.querySelector<HTMLElement>('[data-unreachable-panel="archive_missing"]')!;
    expect(panel.textContent).toContain("Synty · Forest Pack — its pack’s archive is not where it was.");
    expect(panel.querySelector('[data-anchor="quicklook.unreachable.label"]')?.textContent).toBe("ARCHIVE");
    expect(panel.querySelector("[data-unreachable-path]")?.textContent).toBe("C:\\Cache\\Forest Pack.unitypackage");
    // One way back: the pack moves as a whole — no Locate…, no Relink library….
    expect([byText(panel, "⌕ Locate"), byText(panel, "Relink library…")]).toEqual([undefined, undefined]);
    server.pickedFile = "D:/Moved/Forest Pack.unitypackage";
    byText(panel, "Retarget…")!.click();
    await flush();
    expect(net.to("/v1/system/pick-file").map((s) => s.body)).toEqual([{ title: "Where is Forest Pack now?", extensions: ["unitypackage"] }]);
    const question = () => [...document.querySelectorAll<HTMLElement>('[role="dialog"], [role="alertdialog"]')].find((d) => d.textContent?.includes("Point the pack at this archive?"));
    expect(question()!.textContent).toContain("◆ 40 of 42 entries matched by GUID");
    expect(net.to("/v1/packages/1/retarget")).toEqual([]);
    byText(question()!, "Retarget")!.click();
    await flush();
    expect(net.to("/v1/packages/1/retarget").map((s) => s.body)).toEqual([{ path: "D:/Moved/Forest Pack.unitypackage" }]);
    // Reachable again: the panel and the plate are gone.
    expect(dialog()?.querySelector("[data-unreachable-panel]") ?? null).toBeNull();
    expect(card("Beaver_LowPoly").querySelector("[data-unreachable]")).toBeNull();
  });
});

describe("Compare beyond the Library (UI-SPEC §13; designs 10 §1)", () => {
  async function flush() {
    for (let i = 0; i < 5; i++) {
      await settle();
      flushSync();
    }
  }
  const nav = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Main"] button')].find((b) => b.textContent?.includes(label))!;
  const pick = (screen: string, name: string) =>
    [...document.querySelectorAll<HTMLElement>('[data-screen="' + screen + '"] [role="gridcell"]')]
      .find((c) => c.querySelector(".open")?.textContent === name)!
      .querySelector<HTMLElement>(".open")!
      .dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
  const compared = () => [...document.querySelectorAll<HTMLElement>('[data-anchor="compare"] [data-pick]')].map((p) => Number(p.dataset.pick));
  const bulk = () => document.querySelector<HTMLElement>('[data-anchor="bulk"]');

  it("two picks on Favorites open Compare in the inspector's column, as in the Library; leaving the screen leaves the picks", async () => {
    await ready();
    nav("Favorites").click();
    flushSync();
    await flush();
    pick("favorites", "Beaver_LowPoly");
    pick("favorites", "Rock_Mossy_03");
    await flush();
    expect(compared()).toEqual([1, 2]);
    expect(document.querySelector('[data-anchor="compare.count"]')?.textContent).toMatch(/^2 picked · \d+ rows? differs?$/);
    nav("Identify").click();
    flushSync();
    await flush();
    expect(compared()).toEqual([]);
  });

  it("on Identify, three picks are offered as ⇔ Compare 3 beside no ⟡ Stage all, open when asked, and Keep this asks before the others go to the Trash", async () => {
    await ready();
    nav("Identify").click();
    flushSync();
    await flush();
    const backlog = [...document.querySelectorAll<HTMLElement>('[data-screen="identify"] [role="gridcell"] .open')].map((o) => o.textContent!);
    for (const name of backlog.slice(0, 3)) pick("identify", name);
    await flush();
    expect(compared()).toEqual([]);
    expect(bulk()!.querySelector('[data-anchor="bulk.stage"]')).toBeNull();
    bulk()!.querySelector<HTMLButtonElement>("[data-bulk-compare]")!.click();
    await flush();
    const ids = backlog.slice(0, 3).map((n) => ASSETS.find((a) => a.name === n)!.id);
    expect(compared()).toEqual(ids);
    const keeps = [...document.querySelectorAll<HTMLButtonElement>('[data-anchor="compare"] button')].filter((b) => b.textContent?.trim() === "Keep this");
    expect(keeps).toHaveLength(3);
    keeps[0].click();
    await flush();
    expect(net.to("/v1/assets/trash")).toEqual([]); // asked first
  });
});

describe("R8: Confirm, an unavailable library, and appraisal that follows the screen", () => {
  async function flush() {
    for (let i = 0; i < 5; i++) {
      await settle();
      flushSync();
    }
  }
  const inspector = () => document.querySelector<HTMLElement>('aside[aria-label="Inspector"]');
  const library = () => document.querySelector<HTMLElement>('[data-screen="library"]')!;
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const focusCalls = () => net.to("/v1/identify/focus").map((s) => s.body);
  const sidebarButton = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('[data-anchor="sidebar"] button')].find((b) => b.textContent?.trim().startsWith(label))!;

  it("the inspector's ◆ Confirm is the person's write, said in a toast whose Undo names the op", async () => {
    await ready();
    cards().find((c) => c.textContent?.includes("Rock_Mossy_03"))!.querySelector<HTMLElement>(".open")!.click();
    await flush();
    inspector()!.querySelector<HTMLButtonElement>('[data-confirm="on"]')!.click();
    await flush();
    expect(net.to("/v1/assets/confirm").map((s) => s.body)).toEqual([{ asset_ids: [2], on: true }]);
    expect(toasts()).toContain("◆ Confirmed Rock_Mossy_03 — you checked it");
    // The change feed's re-read shows it confirmed: the line now offers the way back.
    expect(inspector()!.querySelector('[data-confirm="off"]')).not.toBeNull();
    const toast = [...document.querySelectorAll<HTMLElement>("[data-toasts] [role='status']")].find((t) => t.textContent?.includes("◆ Confirmed"))!;
    [...toast.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Undo")!.click();
    await flush();
    expect(net.to("/v1/undo").map((s) => s.body)).toEqual([{ op_id: 41 }]);
  });

  it("an unavailable library is marked in the sidebar and banded in the Library — its Relink… goes to Settings, its ✕ dismisses the band", async () => {
    lost = { files: [], verdicts: {}, away: true };
    await ready();
    await flush();
    const row = () => [...document.querySelectorAll<HTMLButtonElement>('[data-anchor="sidebar"] button')].find((b) => b.querySelector(".label")?.textContent === "Synty")!;
    expect(row().classList.contains("unavailable")).toBe(true);
    expect(row().title).toBe("Synty is unavailable — its folder cannot be reached; its assets are still listed");
    expect(row().querySelector(".gone")?.textContent).toBe("✕");
    // The row still selects: filtering to an unavailable library is legitimate.
    expect(row().disabled).toBe(false);
    const band = library().querySelector<HTMLElement>('[data-unavailable-library="1"]')!;
    expect(band.textContent?.replace(/\s+/g, " ")).toContain("Synty is unavailable — 3 assets are still listed, but their files cannot be reached. D:\\Libraries");
    [...band.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Relink…")!.click();
    await flush();
    expect(document.querySelector('[data-screen="settings"]')).not.toBeNull();
    sidebarButton("Library").click();
    await flush();
    library().querySelector<HTMLButtonElement>('[data-unavailable-library="1"] button[aria-label="Dismiss"]')!.click();
    await flush();
    expect(library().querySelector('[data-unavailable-library="1"]')).toBeNull();
    expect(row().classList.contains("unavailable")).toBe(true);
  });

  it("the Library tells the engine what is on screen once it settles — not on every change — and again when the page changes", async () => {
    await ready();
    await flush();
    expect(focusCalls()).toEqual([]); // debounced: nothing yet
    await wait(450);
    // No layout in this window: the whole page counts as on screen.
    expect(focusCalls()).toEqual([{ visible: [1, 2, 3], filtered: [] }]);
    // Two quick changes of page are one call, for the page shown last.
    sidebarButton("Identified").click();
    await flush();
    sidebarButton("Confirmed").click();
    await flush();
    expect(focusCalls()).toHaveLength(1);
    await wait(450);
    expect(focusCalls()).toEqual([
      { visible: [1, 2, 3], filtered: [] },
      { visible: [1], filtered: [] },
    ]);
    // Another screen does not move it.
    sidebarButton("Favorites").click();
    await flush();
    await wait(450);
    expect(focusCalls()).toHaveLength(2);
  });
});

// R9 (UI-SPEC §11.6b): an agent's request opens the approval prompt by itself, with the diff the
// engine worked out (`approval_preview`); Approve ignores its first second; Later leaves it waiting.
import { vi as r9vi } from "vitest";
import { approvals as r9approvals } from "./app/approvals.svelte";

describe("an agent's request and the approval prompt (UI-SPEC §11.6b; R9)", () => {
  async function flush() {
    for (let i = 0; i < 6; i++) {
      await settle();
      flushSync();
    }
  }
  const WAIT = { job_id: "w1", kind: "write_tags", label: "Write tags on 1 asset(s) as ai:codex@this-pc", origin: "agent", state: "awaiting_approval", done: 0, total: 0, cancellable: true, started_at_ms: 1 };
  const PREVIEW = {
    job_id: "w1",
    kind: "write_tags",
    label: WAIT.label,
    origin: "agent",
    asked_at_ms: 1,
    producer: "ai:codex@this-pc",
    assets_total: 1,
    vocabulary: [],
    files: null,
    assets: [
      {
        asset_id: 1,
        name: "Beaver_LowPoly",
        media_type: "model_3d",
        mode: "replace_producer",
        other_tags: 2,
        stale: false,
        description: { before: null, after: "A low-poly beaver." },
        tags: [
          { namespace: "subject", value: "beaver", source: "ai:codex@this-pc", change: "keep", reason: null },
          { namespace: "subject", value: "rodent", source: "ai:codex@this-pc", change: "add", reason: null },
          { namespace: "subject", value: "dog", source: "ai:codex@this-pc", change: "remove", reason: null },
        ],
      },
    ],
  };
  let decided: string[];
  const panel = () => document.querySelector<HTMLElement>("[data-approval]");
  const press = (attr: string) => document.querySelector<HTMLButtonElement>(`[${attr}]`)!.click();

  beforeEach(() => {
    decided = [];
    r9approvals.close();
    const base = net.respond!;
    net.respond = (req) => {
      const path = req.url.split("?")[0];
      if (path === "/v1/jobs/w1/preview")
        return server.jobs.active.length > 0 ? { json: PREVIEW } : { status: 409, json: { error: { code: "conflict", message: "this job is not waiting for approval — it is done" } } };
      const answer = /^\/v1\/jobs\/w1\/(approve|deny)$/.exec(path);
      if (answer) {
        decided.push(answer[1]);
        server.jobs = { active: [], recent: [] };
        return { json: { job_id: "w1", kind: "write_tags", state: answer[1] === "approve" ? "queued" : "cancelled", progress: 0, summary: WAIT.label } };
      }
      return base(req);
    };
  });
  afterEach(() => r9vi.restoreAllMocks());

  it("a waiting request opens it by itself with what it would write; Approve ignores its first second, then approves, and it closes", async () => {
    server.jobs = { active: [WAIT], recent: [] };
    await ready();
    await flush();
    const p = panel()!;
    expect(p).not.toBeNull();
    expect(p.textContent).toContain("An agent is asking to write tags");
    expect([...p.querySelectorAll<HTMLElement>("[data-change]")].map((c) => c.textContent)).toEqual(["subject:beaver", "+ subject:rodent", "− subject:dog"]);
    expect(p.textContent).toContain("A low-poly beaver.");
    expect(net.to("/v1/jobs/w1/preview").length).toBeGreaterThan(0);
    press("data-approval-approve");
    await flush();
    expect(decided).toEqual([]); // landed as the prompt appeared: not the person's yes
    const later = Date.now() + 1500;
    r9vi.spyOn(Date, "now").mockImplementation(() => later);
    press("data-approval-approve");
    await flush();
    expect(decided).toEqual(["approve"]);
    expect(panel()).toBeNull();
    expect(toasts()).toContain(`Approved: ${WAIT.label}`);
  });

  it("Later leaves it waiting in the dock; the dock's Review… opens it again, and Deny there denies", async () => {
    server.jobs = { active: [WAIT], recent: [] };
    await ready();
    await flush();
    press("data-approval-later");
    await flush();
    expect(panel()).toBeNull();
    expect(decided).toEqual([]);
    const row = document.querySelector<HTMLElement>('[data-jobs] [data-job="w1"]')!;
    expect(row.textContent).toContain("waiting for your approval");
    row.querySelector<HTMLButtonElement>("[data-jobs-review]")!.click();
    await flush();
    expect(panel()).not.toBeNull();
    press("data-approval-deny");
    await flush();
    expect(decided).toEqual(["deny"]);
    expect(panel()).toBeNull();
    expect(toasts()).toContain(`Denied: ${WAIT.label}`);
  });
});
