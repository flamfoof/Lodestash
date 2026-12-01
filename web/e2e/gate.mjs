#!/usr/bin/env node
// gate.mjs — the design-contract gate (spec §10.4, ADR-0023; plan P6 Tasks 6.4–6.5).
//
//   node web/e2e/gate.mjs --gallery     the specimens, on fixtures (this file)
//   node web/e2e/gate.mjs --app         the app, on the engine and a fixture catalog (lib/app.mjs)
//   LS_APP_BIN=<lodestash-desktop.exe> node web/e2e/gate.mjs --app   the same, on a release binary
//
// `--gallery` builds web/, serves the build on loopback, opens each specimen page in headless Edge at the
// contract's viewport (1440×900, DPR 1) and measures every element marked `data-anchor` with the
// same in-page ruler the contract extractor used (scripts/design/lib/measure.mjs). Each anchor is
// compared with its page's state in docs/design/contract.json by the groups anchors.mjs lists for
// it, exempting only the (state, anchor, property) triples docs/design/DEVIATIONS.md records.
//   - primitive specimens (gallery.html): positions are not compared — a specimen is not where the
//     prototype draws it;
//   - screen specimens (gallery.html#shell, #library, …): the shell with fixture data, every
//     anchor of the state, positions included.
// Every contract anchor must be measured by a page of its state or listed in DEFERRED with the
// plan task that will measure it; a missing specimen is a failure, never a skip. Writes
// test-reports/MM-DD-HH-MM.csv.
// Exit 1 on any failure. `LS_BROWSER_CHANNEL=""` uses Playwright's bundled Chromium.

import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { ANCHORS, FRAME_ANCHORS } from "../../scripts/design/anchors.mjs";
import { compare, describe, exemptionsFor, readDeviations } from "../../scripts/design/lib/compare.mjs";
import { measureInPage } from "../../scripts/design/lib/measure.mjs";
import { loadPlaywright, serveDir } from "../../scripts/design/lib/prototype.mjs";
import { createReport } from "./lib/report.mjs";

const WEB = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const ROOT = path.resolve(WEB, "..");

// ---- which specimen measures which anchor ----

/** Reproduced by one primitive on its own (web/src/gallery/Gallery.svelte). */
const GALLERY = [
  "topbar.wordmark",
  "topbar.mode",
  "topbar.mode.on",
  "topbar.mode.off",
  "topbar.category",
  "topbar.category.on",
  "topbar.meter",
  "topbar.meter.label",
  "topbar.project",
  "topbar.hardware",
  "sidebar.nav",
  "sidebar.nav.on",
  "sidebar.nav.badge",
  "sidebar.heading",
  "sidebar.facet",
  "sidebar.addSource",
  "library.banner.action",
  "library.sort",
  "library.favorites",
  "library.filters",
  "library.density",
  "library.density.on",
  "card.chip.lead",
  "card.chip",
  "card.chip.more",
  "card.size",
  "card.stage",
  "card.favorite",
  "card.status",
];

/**
 * The pages measured, each against one contract state. `skip` lists compare groups a page cannot
 * answer for (a primitive on the specimen sheet is not where the prototype draws it).
 */
const PAGES = [
  { label: "gallery", hash: "", state: "library", anchors: GALLERY, skip: ["pos"] },
  // The shell alone: every frame anchor, with positions.
  { label: "shell", hash: "#shell", state: "library", anchors: [...FRAME_ANCHORS], skip: [] },
  // The Library screen in the shell, on the prototype's data: the whole state, with positions.
  { label: "library", hash: "#library", state: "library", anchors: Object.keys(ANCHORS.library), skip: [] },
  // The same with the first asset selected: the Inspector, and what its column moves.
  { label: "inspector", hash: "#library-inspector", state: "library+inspector", anchors: Object.keys(ANCHORS["library+inspector"]), skip: [] },
  // The Library's overlays (plan P7b), each page the whole of its state, with positions.
  screen("filters", "#library-filters", "library+filters"),
  screen("picks", "#library-picks", "library+picks"),
  // Compare in the inspector's column (drawn 2026-11-23; plan 2026-11-23-v2-conform-1 §2).
  screen("compare", "#library-compare", "library+compare"),
  screen("compare-4", "#library-compare-4", "library+compare+4"),
  // Compare beyond the Library (plan 2026-11-30-v2-designs-10 §1): Favorites, Identify.
  screen("favorites-compare", "#favorites-compare", "favorites+compare"),
  screen("identify-compare", "#identify-compare", "identify+compare"),
  screen("list", "#library-list", "library+list"),
  // …with a row picked by its box (drawn 2026-11-26; plan 2026-11-26-v2-designs-3 §1).
  screen("list-picks", "#library-list-picks", "library+list+picks"),
  // The active-filter bar's other chips (drawn 2026-11-26; plan 2026-11-26-v2-designs-3 §5).
  screen("library-constrained", "#library-constrained", "library+constrained"),
  screen("library-pack", "#library-pack", "library+pack"),
  // The engine's config notices as built (plan 2026-11-26-v2-designs-3 §7).
  screen("library-config", "#library-config", "library+config"),
  screen("library-config-unreadable", "#library-config-unreadable", "library+config+unreadable"),
  // A damaged catalog and its restore confirm (ADR-0041; plan 2026-12-01-r5-scale-safety).
  screen("damaged", "#damaged", "damaged"),
  screen("damaged-ask", "#damaged-ask", "damaged+ask"),
  // The Folders view (drawn 2026-11-23; plan 2026-11-25-v2-conform-3 §1).
  screen("folders", "#library-folders", "library+folders"),
  screen("folders-pack", "#library-folders-pack", "library+folders+pack"),
  // …and its narrow fold (drawn 2026-11-25; plan 2026-11-25-v2-conform-5 §1).
  screen("folders-narrow", "#library-folders-narrow", "library+folders+narrow"),
  screen("folders-narrow-open", "#library-folders-narrow-open", "library+folders+narrow+open"),
  screen("quicklook", "#quicklook", "quicklook"),
  screen("quicklook-sound", "#quicklook-sound", "quicklook+sound"),
  screen("quicklook-image", "#quicklook-image", "quicklook+image"),
  // A material on its shader ball (designs 11).
  screen("quicklook-material", "#quicklook-material", "quicklook+material"),
  // Find similar and an unreachable file (drawn 2026-11-23; plan 2026-11-25-v2-conform-3 §4–§5).
  screen("similar", "#similar", "similar"),
  screen("similar-unencoded", "#similar-unencoded", "similar+unencoded"),
  // The ranking in the ☰ list: a row's match chip (designs 7 §3).
  screen("similar-list", "#similar-list", "similar+list"),
  // Its other two empty states, and the Library's own (drawn 2026-11-25; plan 2026-11-25-v2-conform-4 §4–§5).
  screen("similar-nomodel", "#similar-nomodel", "similar+nomodel"),
  screen("similar-none", "#similar-none", "similar+none"),
  screen("library-nomatch", "#library-nomatch", "library+nomatch"),
  // The pager and the lower-bound count (designs 2 §21; plan 2026-11-25-v2-conform-6 §3).
  screen("library-paged", "#library-paged", "library+paged"),
  screen("library-paged-exact", "#library-paged-exact", "library+paged+exact"),
  screen("library-paged-last", "#library-paged-last", "library+paged+last"),
  screen("library-ai-waiting", "#library-ai-waiting", "library+ai+waiting"),
  // An AI result: the head's label and each card's match (plan designs 13; ADR-0037).
  screen("library-ai-results", "#library-ai-results", "library+ai+results"),
  screen("library-ai-nomodel", "#library-ai-nomodel", "library+ai+nomodel"),
  screen("library-missing", "#library-missing", "library+missing"),
  // An unavailable library: the Library's band and the sidebar's ✕ (KANBAN R8; UI-SPEC §11.1, §0.2).
  screen("library-unavailable", "#library-unavailable", "library+unavailable"),
  screen("quicklook-unreachable", "#quicklook-unreachable", "quicklook+unreachable"),
  screen("quicklook-archive", "#quicklook-archive", "quicklook+archive"),
  screen("staging", "#staging", "staging"),
  screen("staging-empty", "#staging-empty", "staging+empty"),
  // The import run: the dup-guard's question and the log (UI-SPEC §16.2; plan 2026-11-30-v2-tray-conflict).
  screen("staging-conflict", "#staging-conflict", "staging+conflict"),
  screen("staging-running", "#staging-running", "staging+running"),
  // The screens after the Library (plan P7 Screens A), each the whole of its state.
  screen("trash", "#trash", "trash"),
  screen("trash-empty", "#trash-empty", "trash+empty"),
  // An asset inside a package: the reason where Delete file… would be (designs 2 §12).
  screen("trash-packed", "#trash-packed", "trash+packed"),
  screen("favorites", "#favorites", "favorites"),
  screen("favorites-empty", "#favorites-empty", "favorites+empty"),
  screen("collections", "#collections", "collections"),
  // A collection's ✕ and a trait's ✕ ask first: the drawn confirm (designs 2 §11).
  screen("collections-ask", "#collections-ask", "collections+ask"),
  // …and a taken name refused under the field (designs 2 §11; plan 2026-11-25-v2-conform-5 §2).
  screen("collections-refused", "#collections-refused", "collections+refused"),
  // …and a name renamed in place (designs 2 §20; plan 2026-11-25-v2-conform-5 §7).
  screen("collections-rename", "#collections-rename", "collections+rename"),
  screen("traits-ask", "#traits-ask", "traits+ask"),
  screen("identify", "#identify", "identify"),
  // Identify as built: the run's row, and a failed stage (drawn 2026-11-25; plan 2026-11-25-v2-conform-5 §5).
  screen("identify-paused", "#identify-paused", "identify+paused"),
  screen("identify-failed", "#identify-failed", "identify+failed"),
  screen("inspector-failed", "#library-inspector-failed", "library+inspector+failed"),
  screen("filters-failed", "#library-filters-failed", "library+filters+failed"),
  // The duplicate review's queue (drawn 2026-11-23; plan 2026-11-23-v2-conform-1 §1).
  screen("duplicates", "#duplicates", "duplicates"),
  screen("duplicates-three", "#duplicates-three", "duplicates+three"),
  screen("duplicates-done", "#duplicates-done", "duplicates+done"),
  screen("stats", "#stats", "stats"),
  // …and its Tag Graph as built (designs 2 §19; plan 2026-11-25-v2-conform-5 §8).
  screen("stats-graph", "#stats-graph", "stats+graph"),
  // The last screens (plan P7 Screens B).
  screen("packages", "#packages", "packages"),
  // Pack stats, with its folders and switches (designs 2 §17; plan 2026-11-25-v2-conform-6 §1).
  screen("packstats", "#packstats", "packstats"),
  screen("unity", "#unity", "unity"),
  // Its ASSET STORE CACHE card, the same page (designs 2 §18; plan 2026-11-25-v2-conform-5 §9).
  screen("unity-cache", "#unity", "unity+cache"),
  // The pack browser behind Open → (drawn 2026-11-25; plan 2026-11-25-v2-conform-4 §1).
  screen("unity-pack", "#unity-pack", "unity+pack"),
  screen("unity-pack-model", "#unity-pack-model", "unity+pack+model"),
  screen("unity-pack-image", "#unity-pack-image", "unity+pack+image"),
  screen("unity-pack-sound", "#unity-pack-sound", "unity+pack+sound"),
  screen("unity-pack-nopreview", "#unity-pack-nopreview", "unity+pack+nopreview"),
  screen("unity-pack-prefab", "#unity-pack-prefab", "unity+pack+prefab"),
  screen("unity-pack-script", "#unity-pack-script", "unity+pack+script"),
  screen("unity-pack-added", "#unity-pack-added", "unity+pack+added"),
  screen("unity-pack-synced", "#unity-pack-synced", "unity+pack+synced"),
  // The jobs dock over it (drawn 2026-11-25; plan 2026-11-25-v2-conform-5 §3).
  screen("jobs", "#jobs", "jobs"),
  screen("jobs-done", "#jobs-done", "jobs+done"),
  screen("jobs-stopped", "#jobs-stopped", "jobs+stopped"),
  // An agent's request (R9; plan 2026-12-01-r9-approvals): the approval prompt, and after Later the dock's waiting row.
  screen("approval", "#approval", "approval"),
  screen("jobs-waiting", "#jobs-waiting", "jobs+waiting"),
  screen("traits", "#traits", "traits"),
  // Its Mapping tab (drawn 2026-11-25; plan 2026-11-25-v2-conform-5 §4).
  screen("traits-mapping", "#traits-mapping", "traits+mapping"),
  screen("traits-mapping-rules", "#traits-mapping-rules", "traits+mapping+rules"),
  screen("settings", "#settings", "settings"),
  // Settings → MCP switched on (plan 2026-11-22-v2-p8-mcp-settings).
  screen("settings-mcp", "#settings-mcp", "settings+mcp"),
  // …and its lower half, FILE BYTES TO AGENTS (plan 2026-11-23-v2-conform-2 §1).
  screen("settings-mcp-review", "#settings-mcp-review", "settings+mcp+review"),
  screen("settings-mcp-remote", "#settings-mcp-remote", "settings+mcp+remote"),
  screen("settings-mcp-nobytes", "#settings-mcp-nobytes", "settings+mcp+nobytes"),
  // …with a second destination (drawn 2026-11-26; plan 2026-11-26-v2-designs-3 §6).
  screen("settings-mcp-two", "#settings-mcp-two", "settings+mcp+two"),
  // …ALLOWED ACTIONS' Read-only pressed, and a destination with its own token (R14; plan 2026-12-01-r14-agent-safety).
  screen("settings-mcp-readonly", "#settings-mcp-readonly", "settings+mcp+readonly"),
  screen("settings-mcp-token", "#settings-mcp-token", "settings+mcp+token"),
  // IDENTIFY PROFILE's local models and the destructive confirm (drawn 2026-11-25; plan 2026-11-25-v2-conform-4 §3).
  screen("settings-models", "#settings-models", "settings+models"),
  screen("settings-models-ask", "#settings-models-ask", "settings+models+ask"),
  screen("settings-models-none", "#settings-models-none", "settings+models+none"),
  // A library's missing files and Locate… (drawn 2026-11-25; plan 2026-11-25-v2-conform-4 §7).
  screen("settings-missing", "#settings-missing", "settings+missing"),
  screen("settings-missing-locate", "#settings-missing-locate", "settings+missing+locate"),
  screen("settings-missing-verdict", "#settings-missing-verdict", "settings+missing+verdict"),
  screen("settings-missing-refused", "#settings-missing-refused", "settings+missing+refused"),
  screen("settings-missing-folder", "#settings-missing-folder", "settings+missing+folder"),
  screen("settings-missing-folder-verdict", "#settings-missing-folder-verdict", "settings+missing+folder+verdict"),
  // Settings as built: CLOUD TAGGING, STORAGE's rows, AGENT REQUESTS, RECENT IMPORTS AND EXPORTS
  // (designs 2 §16; plan 2026-11-25-v2-conform-6 §2).
  screen("settings-cloud", "#settings-cloud", "settings+cloud"),
  screen("settings-cloud-tested", "#settings-cloud-tested", "settings+cloud+tested"),
  screen("settings-storage", "#settings-storage", "settings+storage"),
  screen("settings-requests", "#settings-requests", "settings+requests"),
  screen("settings-about", "#settings-about", "settings+about"),
  // The Connect wizard (plan P7 Screens C), each step the whole of its state.
  screen("connect", "#connect", "connect"),
  screen("connect-confirm", "#connect-confirm", "connect+confirm"),
  // …and a refused destination (drawn 2026-11-25; plan 2026-11-25-v2-conform-4 §8).
  screen("connect-refused", "#connect-refused", "connect+refused"),
  // First-run onboarding (plan 2026-11-23-v2-onboarding-relink): step 1, the whole of its state.
  screen("onboarding", "#onboarding", "onboarding"),
  // …and as built (drawn 2026-11-25; plan 2026-11-25-v2-conform-4 §2): the typed path, then step 2.
  screen("onboarding-typed", "#onboarding-typed", "onboarding+typed"),
  screen("onboarding-scan", "#onboarding-scan", "onboarding+scan"),
  screen("onboarding-done", "#onboarding-done", "onboarding+done"),
  screen("onboarding-done-off", "#onboarding-done-off", "onboarding+done+off"),
  // The command palette and drag-in over the Library (plan 2026-11-23-v2-conform-2 §2–§3).
  screen("palette", "#palette", "palette"),
  screen("palette-query", "#palette-query", "palette+query"),
  screen("palette-refused", "#palette-refused", "palette+refused"),
  screen("palette-none", "#palette-none", "palette+none"),
  screen("drop-over", "#drop-over", "drop+over"),
  screen("drop-ask", "#drop-ask", "drop+ask"),
  // The drop with nothing to add (drawn 2026-11-25; plan 2026-11-25-v2-conform-4 §6).
  screen("drop-none", "#drop-none", "drop+none"),
  // Edit tags… and Add to collection… (drawn 2026-11-23; plan 2026-11-25-v2-conform-3 §2–§3).
  screen("tags", "#tags", "tags"),
  screen("tags-set", "#tags-set", "tags+set"),
  screen("tags-refused", "#tags-refused", "tags+refused"),
  screen("collect", "#collect", "collect"),
  screen("collect-refused", "#collect-refused", "collect+refused"),
];

/** A screen specimen: one page that reproduces every anchor of one state, positions included. */
function screen(label, hash, state) {
  return { label, hash, state, anchors: Object.keys(ANCHORS[state]), skip: [] };
}

/**
 * Anchors no page reproduces yet, per state, and the plan task that will measure them:
 * `{ "<state>": { "<anchor>": "<what will measure it — plan task>" } }`. A new screen's anchors
 * start here (`defer(state, task)`) and leave when its specimen page exists.
 *
 * Empty since conform 6 (plan docs/superpowers/plans/2026-11-25-v2-conform-6.md): every surface
 * drawn into the prototype through designs 2 has its specimen.
 */
const defer = (state, task) => Object.fromEntries(Object.keys(ANCHORS[state]).map((name) => [name, task]));
const DEFERRED = {};
const deferredCount = Object.values(DEFERRED).reduce((n, d) => n + Object.keys(d).length, 0);

// ---- run ----

const args = process.argv.slice(2).filter((a) => a !== "--");
if (args.includes("--app") === args.includes("--gallery")) {
  console.error("usage: node web/e2e/gate.mjs --gallery [--only <page>]   the specimens, on fixtures\n       node web/e2e/gate.mjs --app                      the app, on the engine and the fixture catalog");
  process.exit(2);
}
if (args.includes("--app")) {
  // The other gate: the real app on real data (lib/app.mjs says what it checks). Nothing below runs.
  const { runApp } = await import("./lib/app.mjs");
  process.exit(await runApp({ ROOT, WEB }));
}
// While building one page: measure it alone. A partial run says so and is never a gate result.
const only = args.includes("--only") ? args[args.indexOf("--only") + 1] : null;
if (only && !PAGES.some((p) => p.label === only)) {
  console.error(`--only: no page "${only}" (${PAGES.map((p) => p.label).join(", ")})`);
  process.exit(2);
}
const RUN = only ? PAGES.filter((p) => p.label === only) : PAGES;

const report = createReport({ origin: "web/e2e/gate.mjs", root: ROOT });
const contract = JSON.parse(fs.readFileSync(path.join(ROOT, "docs", "design", "contract.json"), "utf8"));
const STATES = Object.keys(ANCHORS);

console.log(`\ndesign gate — ${PAGES.map((p) => p.label).join(", ")} against contract states ${STATES.join(", ")}\n`);

let deviations = [];
await report.check("DEVIATIONS.md parses", async () => {
  deviations = readDeviations(fs.readFileSync(path.join(ROOT, "docs", "design", "DEVIATIONS.md"), "utf8"));
  return `${deviations.length} row(s) exempt measured properties`;
});

for (const state of STATES) {
  await report.check(`${state}: every contract anchor has a specimen or a deferral`, async () => {
    const names = Object.keys(contract.states[state]?.anchors ?? {});
    if (names.length === 0) throw new Error(`contract.json has no anchors for state "${state}"`);
    const measured = new Set(PAGES.filter((p) => p.state === state).flatMap((p) => p.anchors));
    const deferred = Object.keys(DEFERRED[state] ?? {});
    const uncovered = names.filter((n) => !measured.has(n) && !deferred.includes(n));
    const unknown = [...measured, ...deferred].filter((n) => !names.includes(n));
    if (uncovered.length) throw new Error(`no specimen and no deferral: ${uncovered.join(", ")}`);
    if (unknown.length) throw new Error(`not in the contract: ${unknown.join(", ")}`);
    return `${names.length} anchors: ${measured.size} measured here, ${deferred.filter((n) => !measured.has(n)).length} deferred`;
  });
}

// Building takes longer than a check's 5 s: vite compiles every component.
const build = await report.check(
  "build web/",
  () =>
    new Promise((resolve, reject) => {
      const vite = path.join(WEB, "node_modules", "vite", "bin", "vite.js");
      const child = spawn(process.execPath, [vite, "build", "--logLevel", "warn"], { cwd: WEB, stdio: ["ignore", "inherit", "inherit"] });
      child.on("error", reject);
      child.on("exit", (code) => (code === 0 ? resolve() : reject(new Error(`vite build exited ${code}`))));
    }),
  { budget: 90_000 },
);

let browser = null;
let site = null;
let setupError = build.ok ? null : "the build failed";

if (!setupError) {
  // Launching a browser is a cold start of Edge: allow it longer than a check.
  const launched = await report.check(
    "launch browser and serve the build",
    async () => {
      site = await serveDir(path.join(WEB, "dist"));
      const { chromium } = loadPlaywright();
      const channel = process.env.LS_BROWSER_CHANNEL ?? "msedge";
      browser = await chromium.launch({ headless: true, ...(channel ? { channel } : {}) });
      return channel || "bundled chromium";
    },
    { budget: 30_000 },
  );
  if (!launched.ok) setupError = "the browser did not start";
}

async function openPage(hash, viewport = contract.viewport) {
  const page = await browser.newPage({ viewport: { width: viewport.width, height: viewport.height }, deviceScaleFactor: 1 });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("requestfailed", (r) => errors.push(`request failed: ${r.url()}`));
  page.on("response", (r) => r.status() >= 400 && errors.push(`${r.status()} ${r.url()}`));
  await page.goto(`${site.base}gallery.html${hash}`, { waitUntil: "networkidle", timeout: 4000 });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(150); // entry animations (none are longer)
  return { page, errors };
}

async function measureAll({ label, hash, state, anchors: names, skip }) {
  const expected = contract.states[state]?.anchors ?? {};
  const defs = ANCHORS[state];
  let opened = null;
  if (!setupError) {
    const r = await report.check(`${label}: page loads cleanly`, async () => {
      opened = await openPage(hash);
      // The sprite must parse and hold every icon the page uses, or icons render as empty boxes.
      const missing = await opened.page.evaluate(async () => {
        const text = await (await fetch("/icons.svg")).text();
        const doc = new DOMParser().parseFromString(text, "image/svg+xml");
        if (doc.querySelector("parsererror")) return ["icons.svg does not parse"];
        const ids = new Set([...doc.querySelectorAll("symbol")].map((s) => s.id));
        const used = [...document.querySelectorAll("use")].map((u) => (u.getAttribute("href") ?? "").split("#")[1]);
        return [...new Set(used.filter((id) => !ids.has(id)))].map((id) => `icon not in sprite: ${id}`);
      });
      const problems = [...opened.errors, ...missing];
      if (problems.length) throw new Error(problems.join("; "));
    });
    if (!r.ok && !opened) {
      for (const n of names) report.notRun(`${label}: ${n}`, "the page did not open");
      return 0;
    }
  } else {
    for (const n of names) report.notRun(`${label}: ${n}`, setupError);
    return 0;
  }

  let passed = 0;
  for (const name of names) {
    const r = await report.check(`${label}: ${name}`, async () => {
      const m = await opened.page.evaluate(measureInPage, { anchor: name });
      if (!m.ok) throw new Error(`specimen missing — ${m.reason}`);
      const ignore = exemptionsFor(deviations, state, name);
      const diffs = compare(expected[name], m, defs[name].compare, { ignore: [...ignore], skip });
      if (diffs.length) throw new Error(describe(diffs));
      return ignore.size ? `exempt by DEVIATIONS: ${[...ignore].join(", ")}` : "";
    });
    if (r.ok) passed++;
  }
  // Designs 6 §3: what spills sideways out of the shell's main (`overflow: hidden`) is cut off
  // unseen — a control under the next column. Every screen page is swept.
  if (hash) {
    const spill = await opened.page.evaluate(() => {
      const main = document.querySelector("main");
      return main && main.scrollWidth > main.clientWidth ? `${main.scrollWidth} px in ${main.clientWidth}` : null;
    });
    if (spill) spills.push(`${label} (${hash}): ${spill}`);
    swept++;
  }
  await opened.page.close();
  return passed;
}

const passed = [];
/** Screen pages whose main holds wider content than its box, and how many were looked at. */
const spills = [];
let swept = 0;
for (const page of RUN) passed.push(await measureAll(page));
if (setupError) report.notRun("no screen page's main holds content wider than its box", setupError);
else
  await report.check("no screen page's main holds content wider than its box", async () => {
    if (spills.length) throw new Error(spills.join("; "));
    return `${swept} pages swept`;
  });

// The window floor (ADR-0009): at 900 × 600 nothing in the frame overflows and the rail is the
// 48 px icon rail; below the floor the frame stops shrinking and the page scrolls instead.
const FLOOR = [
  {
    name: "shell at 900×600: top bar and rail fit, rail is icons only",
    viewport: { width: 900, height: 600 },
    probe: () => {
      const bar = document.querySelector('[data-anchor="topbar"]');
      const rail = document.querySelector('[data-anchor="sidebar"]');
      const problems = [];
      if (!bar || !rail) return ["the shell did not render"];
      if (bar.scrollWidth > bar.clientWidth) problems.push(`top bar overflows by ${bar.scrollWidth - bar.clientWidth} px`);
      if (document.documentElement.scrollWidth > innerWidth) problems.push("the page scrolls sideways");
      const w = rail.getBoundingClientRect().width;
      if (Math.abs(w - 48) > 0.5) problems.push(`rail is ${w} px wide, not the 48 px icon rail`);
      const search = document.querySelector('[data-anchor="topbar.search"]').getBoundingClientRect().width;
      if (search < 120) problems.push(`search well is only ${search} px`);
      return problems;
    },
  },
  {
    name: "shell below the floor (800×500) scrolls instead of shrinking",
    viewport: { width: 800, height: 500 },
    probe: () => {
      const shell = document.querySelector('[data-anchor="topbar"]')?.closest(".shell") ?? document.body.firstElementChild;
      const r = shell.getBoundingClientRect();
      const problems = [];
      if (r.width < 900) problems.push(`frame shrank to ${r.width} px`);
      if (r.height < 600) problems.push(`frame shrank to ${r.height} px tall`);
      if (document.documentElement.scrollWidth <= innerWidth) problems.push("the page does not scroll sideways");
      return problems;
    },
  },
  {
    name: "library at 900×600: the toolbar fits, the hint is folded, the inspector overlays the grid",
    hash: "#library-inspector",
    viewport: { width: 900, height: 600 },
    probe: () => {
      const q = (name) => document.querySelector(`[data-anchor="${name}"]`);
      const toolbar = q("library.toolbar");
      const grid = q("library.grid");
      const panel = q("inspector");
      const problems = [];
      if (!toolbar || !grid || !panel) return ["the library did not render"];
      if (toolbar.scrollWidth > toolbar.clientWidth) problems.push(`toolbar overflows by ${toolbar.scrollWidth - toolbar.clientWidth} px`);
      if (document.documentElement.scrollWidth > innerWidth) problems.push("the page scrolls sideways");
      if (q("library.hint")?.getBoundingClientRect().width) problems.push("the keyboard hint is still shown below 1400 px");
      const g = grid.getBoundingClientRect();
      const p = panel.getBoundingClientRect();
      // ADR-0009: below 1280 px the inspector overlays the grid instead of pushing it.
      if (Math.abs(p.right - innerWidth) > 0.5) problems.push(`the inspector ends at ${p.right}, not the window's edge`);
      if (g.right <= p.left) problems.push("the inspector pushes the grid instead of overlaying it");
      const cards = [...grid.querySelectorAll('[role="gridcell"]')].map((c) => c.getBoundingClientRect());
      if (cards.some((c) => c.width < 150)) problems.push("a card is narrower than its minimum");
      return problems;
    },
  },
  {
    // Designs 6 §3: Compare's 700 px column for four leaves the view 528 px at 1440 — the window's
    // ladder sees a wide window, so the toolbar folds by the view's own width (ADR-0009, 2026-11-30).
    name: "library+compare+4 at 1440×900: the view is 528 px, its toolbar fits — the hint gone, sort and grid size behind ⋯",
    hash: "#library-compare-4",
    viewport: { width: 1440, height: 900 },
    probe: () => {
      const q = (name) => document.querySelector(`[data-anchor="${name}"]`);
      const main = document.querySelector("main");
      const toolbar = q("library.toolbar");
      if (!main || !toolbar || !q("compare")) return ["Compare did not render"];
      const problems = [];
      const shown = (el) => !!el && el.getBoundingClientRect().width > 0;
      if (main.clientWidth !== 528) problems.push(`the view is ${main.clientWidth} px, not 528`);
      if (main.scrollWidth > main.clientWidth) problems.push(`main holds ${main.scrollWidth} px in ${main.clientWidth}`);
      if (toolbar.scrollWidth > toolbar.clientWidth) problems.push(`toolbar overflows by ${toolbar.scrollWidth - toolbar.clientWidth} px`);
      const view = q("library.view").getBoundingClientRect();
      if (view.right > main.getBoundingClientRect().right) problems.push(`the view toggle ends at ${view.right}, under Compare`);
      if (shown(q("library.hint"))) problems.push("the keyboard hint is still shown");
      if (shown(q("library.sort")) || shown(q("library.density"))) problems.push("sort or grid size is still in the bar");
      if (!shown(toolbar.querySelector('[aria-label="Sort and grid size"]'))) problems.push("no ⋯ for sort and grid size");
      return problems;
    },
  },
  {
    name: "library at 1280×720: the inspector pushes the grid, and each card states the row and column it is drawn in",
    hash: "#library-inspector",
    viewport: { width: 1280, height: 720 },
    probe: () => {
      const grid = document.querySelector('[data-anchor="library.grid"]');
      const panel = document.querySelector('[data-anchor="inspector"]');
      if (!grid || !panel) return ["the library did not render"];
      const problems = [];
      if (grid.getBoundingClientRect().right > panel.getBoundingClientRect().left) problems.push("the inspector overlaps the grid at 1280 px");
      // The row and column a card states for itself must be the row and column it is drawn in:
      // the count the grid measured is the count the browser laid out.
      const cells = [...grid.querySelectorAll('[role="gridcell"]')].map((c) => {
        const r = c.getBoundingClientRect();
        return { row: c.getAttribute("aria-rowindex"), col: c.getAttribute("aria-colindex"), top: Math.round(r.top), left: Math.round(r.left) };
      });
      const tops = [...new Set(cells.map((c) => c.top))].sort((x, y) => x - y);
      const lefts = [...new Set(cells.map((c) => c.left))].sort((x, y) => x - y);
      const wrong = cells.filter((c) => Number(c.row) !== tops.indexOf(c.top) + 1 || Number(c.col) !== lefts.indexOf(c.left) + 1);
      if (wrong.length) problems.push(`${wrong.length} card(s) state a row or column they are not drawn in`);
      if (Number(grid.getAttribute("aria-colcount")) !== lefts.length) problems.push(`aria-colcount is ${grid.getAttribute("aria-colcount")}, drawn columns ${lefts.length}`);
      return problems;
    },
  },
];
for (const f of only ? [] : FLOOR) {
  if (setupError) {
    report.notRun(f.name, setupError);
    continue;
  }
  await report.check(f.name, async () => {
    const { page, errors } = await openPage(f.hash ?? "#shell", f.viewport);
    const problems = [...errors, ...(await page.evaluate(f.probe))];
    await page.close();
    if (problems.length) throw new Error(problems.join("; "));
  });
}

if (browser) await browser.close();
site?.close();

const file = report.write();
// (floor checks are counted among report.rows / failures)
const failures = report.failures;
const tally = RUN.map((p, i) => `${passed[i]}/${p.anchors.length} ${p.label}${p.skip.includes("pos") ? "" : " (with positions)"}`);
console.log(
  `\n${tally.join(", ")} match the contract; ${deferredCount} deferred.\n` +
    `${report.rows.length} checks, ${failures.length} failed — ${path.relative(process.cwd(), file)}\n` +
    (only ? `PARTIAL RUN (--only ${only}): the other pages and the floor checks did not run — this is not a gate result.\n` : ""),
);
const allPassed = RUN.every((p, i) => passed[i] === p.anchors.length);
process.exit(failures.length || report.rows.length === 0 || !allPassed ? 1 : 0);
