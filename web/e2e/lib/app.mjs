// The app gate (spec §10.4; plan P6 Task 6.8): the real app, on the real engine, on a catalog
// built for the purpose.
//
//   node web/e2e/gate.mjs --app
//
// It builds `web/` and the two binaries, builds the fixture catalog into a fresh temp directory
// (`fixture-catalog`, the prototype's 19 assets), starts `lodestash-desktop --serve` on it — the
// catalog, config, cache and handshake all named by environment, all inside that directory — and
// follows the one sign-in URL the app prints. Nothing here can reach the owner's catalog, config,
// keychain, recycle bin or `engine.json`: the gate refuses to start the app unless every one of
// those paths is inside its own temp directory, and no window is opened (`--serve` has none).
//
// **The desktop seam stays shut.** Under a `LODESTASH_*` override a window-less app has no desktop:
// `pick_folder`, `open_external`, `reveal_asset` and `open_asset` answer `503 unavailable`
// (ENGINE-API §2; `lodestash-desktop` `boot.rs`). The gate does not answer for the app any more —
// it watches those four requests, and its last behaviour check is that the page made only the
// ones a check expected and that the app refused every one. A seam request the app *answered*
// would mean a dialog, a browser or a file manager opened on this machine: that fails the gate.

import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { ANCHORS } from "../../../scripts/design/anchors.mjs";
import { compare, describe, exemptionsFor, GROUPS, readDeviations } from "../../../scripts/design/lib/compare.mjs";
import { measureInPage } from "../../../scripts/design/lib/measure.mjs";
import { loadPlaywright } from "../../../scripts/design/lib/prototype.mjs";
import { createReport } from "./report.mjs";

const EXE = process.platform === "win32" ? ".exe" : "";

/** Why the approval prompt's panel is taller on real data than in the drawing (R9). */
const WHY_APPROVAL_OTHERS =
  "Beaver_LowPoly carries the fixture's own tags, so its well adds the line saying how many tags from other sources stay — a 10 px line and its 6 px gap the drawing's Beaver, which has none, does not draw; the centred panel is that much taller and starts half of it higher";

/** A loopback port nothing listens on now. */
function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

/** Whether nothing holds `port` on loopback. */
function portFree(port) {
  return new Promise((resolve) => {
    const server = net.createServer();
    server.once("error", () => resolve(false));
    server.listen(port, "127.0.0.1", () => server.close(() => resolve(true)));
  });
}

/**
 * `lodestash-mcp` over stdio, as a host runs it: one JSON-RPC message a line each way. `request`
 * resolves the reply with its id; a line on stdout that is not JSON fails the session (a log line
 * there would break a host). `close` ends stdin, as a host leaving does, and resolves the exit code.
 */
function mcpStdio(exe, env) {
  const child = spawn(exe, [], { env, stdio: ["pipe", "pipe", "pipe"] });
  let buf = "";
  let stderr = "";
  let broken = null;
  const waiting = new Map();
  let next = 1;
  child.stderr.on("data", (d) => (stderr = (stderr + d).slice(-4000)));
  child.stdout.on("data", (d) => {
    buf += d;
    let nl;
    while ((nl = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, nl).trim();
      buf = buf.slice(nl + 1);
      if (!line) continue;
      let msg;
      try {
        msg = JSON.parse(line);
      } catch {
        broken = `stdout carried a line that is not JSON-RPC: ${line.slice(0, 120)}`;
        for (const w of waiting.values()) w.reject(new Error(broken));
        waiting.clear();
        continue;
      }
      if (msg.id !== undefined && waiting.has(msg.id)) {
        waiting.get(msg.id).resolve(msg);
        waiting.delete(msg.id);
      }
    }
  });
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve(code)));
  const send = (msg) => child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...msg })}\n`);
  return {
    request(method, params = {}) {
      if (broken) return Promise.reject(new Error(broken));
      const id = next++;
      const reply = new Promise((resolve, reject) => waiting.set(id, { resolve, reject }));
      send({ id, method, params });
      return reply;
    },
    notify: (method, params = {}) => send({ method, params }),
    close() {
      child.stdin.end();
      return exited;
    },
    kill: () => child.kill(),
    stderr: () => stderr,
  };
}

/** A Windows exe's PE subsystem: 2 a windowed program (no console), 3 a console one. */
function peSubsystem(exe) {
  const fd = fs.openSync(exe, "r");
  try {
    const head = Buffer.alloc(1024);
    fs.readSync(fd, head, 0, head.length, 0);
    if (head.toString("latin1", 0, 2) !== "MZ") throw new Error(`${exe} is not an exe`);
    const pe = head.readUInt32LE(0x3c);
    if (head.toString("latin1", pe, pe + 4) !== "PE\0\0") throw new Error(`${exe} has no PE header`);
    // The optional header follows the 20-byte file header; Subsystem is at 68 in PE32 and PE32+.
    return head.readUInt16LE(pe + 4 + 20 + 68);
  } finally {
    fs.closeSync(fd);
  }
}

/** `tools/list` at an MCP endpoint with `token`: the status, and the tool names when answered. */
async function mcpList(endpoint, token) {
  try {
    const res = await fetch(endpoint, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json", accept: "application/json, text/event-stream", "mcp-protocol-version": "2025-11-25" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list", params: {} }),
    });
    const body = res.status === 200 ? await res.json() : null;
    return { status: res.status, names: (body?.result?.tools ?? []).map((t) => t.name) };
  } catch {
    return { status: 0, names: [] };
  }
}

/** `tools/call` of `name` (no arguments) at an MCP endpoint: the HTTP status and the tool result. */
async function mcpCall(endpoint, token, name) {
  try {
    const res = await fetch(endpoint, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json", accept: "application/json, text/event-stream", "mcp-protocol-version": "2025-11-25" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/call", params: { name, arguments: {} } }),
    });
    const body = res.status === 200 ? await res.json() : null;
    return { status: res.status, result: body?.result ?? null };
  } catch {
    return { status: 0, result: null };
  }
}

/** `tools/call` of `name` with `args`: the HTTP status and the tool's structured answer. */
async function mcpTool(endpoint, token, name, args) {
  const res = await fetch(endpoint, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json", accept: "application/json, text/event-stream", "mcp-protocol-version": "2025-11-25" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 3, method: "tools/call", params: { name, arguments: args } }),
  });
  const result = res.status === 200 ? (await res.json()).result : null;
  let answer = result?.structuredContent ?? null;
  if (!answer && result?.content?.[0]?.text) {
    try {
      answer = JSON.parse(result.content[0].text);
    } catch {
      answer = { text: result.content[0].text };
    }
  }
  return { status: res.status, error: result?.isError === true, answer };
}

/**
 * An OpenAI-compatible vision endpoint the gate serves itself, on loopback (settings+cloud+tested):
 * CLOUD TAGGING's Test is answered without a byte leaving the machine. It answers every
 * `/chat/completions` with the one word `ready`, and counts what it was asked.
 */
function localTagger() {
  return new Promise((resolve, reject) => {
    const stub = { asked: 0, url: "", close: () => {} };
    const server = http.createServer((req, res) => {
      req.resume();
      req.on("end", () => {
        if (req.method === "POST" && req.url.endsWith("/chat/completions")) {
          stub.asked++;
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify({ id: "gate", object: "chat.completion", choices: [{ index: 0, finish_reason: "stop", message: { role: "assistant", content: "ready" } }] }));
        } else {
          res.writeHead(404);
          res.end();
        }
      });
    });
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      stub.url = `http://127.0.0.1:${server.address().port}`;
      stub.close = () => new Promise((r) => server.close(() => r()));
      resolve(stub);
    });
  });
}

// ---- why real data differs from the prototype's ----

const WHY = {
  noDescription:
    "the fixture catalog's heaviest assets carry no description (asset.description is NULL), so each line is library · pack, not the drawing's library · pack — description, and HEAVIEST ASSETS takes half the row where the prototype's long lines make it 16 px wider than INSIGHTS",
  order:
    "query_assets' default order is by name (plan P3 Task 3.6), the prototype's is the order its data was written in: the first card is ambience_cave_loop — a sound, identified, not imported, three traits — where the prototype's is Beaver_LowPoly",
  tagOrder: "the engine answers an asset's tags by source, then name (ai before manual); the prototype lists them in the order its data was written in",
  links: "the fixture catalog has no in-pack links (they would be assets beyond the 19): Beaver_LowPoly has no LINKED FILES section, and a staged pick brings no linked files",
  device: "the engine's inference device is the CPU (models_status.device: the only one this build uses), so the chip reads \"local · CPU\" where the prototype's reads \"local · RTX 4070\" — narrower, and the search well takes the room",
  importPath: "an import record's dest_path is the file's path in the project (Assets/Imported/Beaver_LowPoly.fbx), which wraps onto a second line; the prototype prints the folder",
  wave: "the bars are the sound's own peaks (asset_waveform); the prototype draws a seeded stand-in",
  publisher:
    "the fixture's eight packs group under its four libraries' names as publishers (Asset Store, Human3, Humble, Synty — package_overview orders by publisher), not as the prototype's four publishers hold them: the first card holds a different number of packs, so it is another height and the second starts elsewhere",
  packOrder:
    "package_overview orders packs by publisher, then name (catalog package_overview): RPG SFX (publisher Asset Store) is the first card and Forest Pack (Synty) the second — the prototype's first card is a model pack, so the first kind pill is the sound colour here; the card's other parts, and the second card, match",
  sources: "the fixture catalog has four libraries (Synty, Human3, Asset Store, Humble), the prototype's Settings three sources: one more 52 px row and its 8 px gap, so the card is 60 px taller and the next one starts that much lower",
  candidates:
    "the gate's profile is not the person's own, so project_candidates does not look (searched: false — the owner's Unity Hub data is never read under an override): step 1 lists none and says why (connect.ts noCandidatesLine) — the panel is shorter, and being centred, everything in it sits lower",
  inPack:
    "the prototype's 19, which every state is measured on, are all pack members — extracted into the catalog's workspace — so the engine answers delete_blocked for every one: the row says why where Delete file… would be (UI-SPEC §7). The files of their own are a second fixture (--loose-files), where Delete is driven into the bin",
  fifthSource:
    "the --missing-file fixture lists the lost file in a library of its own, Moved files — the fourth row of five sources, where the prototype's is its third of three — so its row, and the panel under it, start one 52 px row and its 8 px gap lower",
  firstRun:
    "a first run on the gate's profile has no source to list: unity_cache_candidates finds no cache (the owner's Unity folders are never read under an override) and no folder is chosen yet, so the panel says \"No folder yet — …\" where the prototype's first run lists a cache and a folder — two 57 px rows shorter, and being centred, it starts lower",
  oneSource:
    "the typed folder is the only source (no Unity cache is found under an override), where the prototype lists the cache above it: the panel is one 57 px row and its 8 px gap shorter, and being centred, starts lower",
  noCache:
    "unity_cache_candidates finds no cache on the gate's profile (the owner's Unity folders are never read under an override), so the card lists the fixture's cache library alone — no found cache and its Use as a library — one 52 px row and its 8 px gap shorter",
  noPass:
    "fixture-catalog records the failed stage itself, with no appraisal pass run, so the head has no last pass's bar (`5 / 5 appraised`) over the band: it sits 28 px higher",
  deeper:
    "the fixture's RPG SFX keeps its sounds a folder down (RPG SFX/RPG SFX — the pack lists a tile, not cards), so the two are picked there: the toolbar's count names that place and wraps to a third line, so everything under the toolbar starts 17.5 px lower",
  declaredPath:
    "the band ends in the library's declared folder — the --missing-file fixture's Moved files, a path in the gate's temp directory far longer than the prototype's D:/Downloads/HumbleBundle — so its line wraps to a second: the band is taller, Relink… and its ✕ (centred) lower, and the Unidentified nudge under it starts that much lower",
  setAside:
    "the engine names the file it set aside by its full path in the gate's temp profile — far longer than the prototype's config.json.corrupt-<ts> — so the notice's line wraps to a second: the band is taller, its ✕ (centred) lower, and the toolbar under it starts that much lower",
  failedBand:
    "the fixture records a failed stage (SM_Asset_0117's Visual search), which the prototype's Identify has not yet: its amber band sits in the head, under the title row (12 px and its 33.5 px)",
  failedBandNarrow:
    "the fixture records a failed stage (SM_Asset_0117's Visual search), which the prototype's Identify has not yet: its amber band sits in the head, and beside Compare's 580 px column its line wraps to a second — the head is 63 px taller, so everything under it starts that much lower",
  archives:
    "every .unitypackage the fixture lists is on disk — the sealed Stone Cliffs is the line that offers Extract — so no line says *archive missing* or offers Retarget…; the gate cannot take a pack's archive away without unseating the pack-browser states that read Stone Cliffs' (the gallery measures both, on the prototype's Nature Textures)",
  sealed: "Stone Cliffs is the fixture's sealed pack — its archive is on disk and nothing of it is extracted or catalogued — so it has no asset to take a kind from and no entry reads ✓ extracted; the City Pack is 1,240 models with two entries extracted",
  packFolders: "Stone Cliffs' archive is Assets/Stone Cliffs — one folder under Assets, a level less deep than the City Pack's Assets/PolygonCity/Models — so the rail's measured folder is the third row, at the second level's indent",
  packFirst: "package_entries lists by pathname and Stone Cliffs' first entry is one Lodestash does not catalogue: no type diamond (the 8 px slot is empty), and neither a length nor dimensions in the third column; the City Pack's first is a sound",
  onePage: "Stone Cliffs' archive fits one page of 500, so no pager is drawn; the City Pack has 1,318 entries",
  packDeps: "what ⇢ Add to project brings is package_entry_dependencies' answer for this model in this archive — a different count and caveats than the sample's \"3 dependencies\", so the note is another height",
  packTree:
    "the fixture keeps Forest Pack's three models at the pack's top (Forest Pack/Beaver_LowPoly.fbx), where the prototype's are a folder down (Forest Pack/Models): package_tree answers the pack's own row alone, so FOLDERS has no row inside it to measure, and the modal is that 25.5 px row shorter — being centred, everything in it sits 12.75 px lower, and what follows FOLDERS 12.75 px higher",
  packPrefab:
    "Stone Cliffs' prefab (SM_Cliff_01.prefab) references two entries of its own pack — its mesh and its script — and nothing outside it: package_entry_dependencies says \"at least 2 dependencies\" (the fixture's FBX carries no asset.meta to read) with the bounds caveat alone, where the sample's prefab adds a second caveat for two references leaving the pack, so the note is a line shorter",
};

const CHIP = ["w", "color", "background", "borderColor"];

/**
 * Per state, the anchors real data cannot reproduce: `{ ignore: [property…], why }` exempts those
 * properties and still checks the rest; `{ absent: true, why }` is an element the data gives the
 * app no reason to draw. Each entry is verified to be needed.
 */
const REAL_DATA = {
  library: {
    // The search well takes the room the chips beside it leave.
    "topbar.search": { ignore: ["w"], why: WHY.device },
    "card.type": { ignore: ["background"], why: WHY.order },
    "card.imported": { absent: true, why: WHY.order },
    "card.chip.lead": { ignore: CHIP, why: `${WHY.order}; ${WHY.tagOrder}` },
    "card.chip": { ignore: ["w"], why: WHY.order },
    "card.chip.more": { absent: true, why: WHY.order },
    "card.size": { ignore: ["color", "borderColor"], why: WHY.order },
    "card.status": { ignore: ["color"], why: WHY.order },
  },
  "library+inspector": {
    "inspector.chip.lead": { ignore: CHIP, why: WHY.tagOrder },
    "inspector.chip": { ignore: ["w"], why: WHY.tagOrder },
    "inspector.link": { absent: true, why: WHY.links },
    "inspector.link.name": { absent: true, why: WHY.links },
    "inspector.link.state": { absent: true, why: WHY.links },
    "inspector.provenance": { ignore: ["h"], why: WHY.importPath },
    "inspector.stage": { ignore: ["y"], why: WHY.links },
    "inspector.reidentify": { ignore: ["y"], why: WHY.links },
  },
  "library+folders+pack": {
    "library.grid": { absent: true, why: "the fixture's packs keep their files in folders of their own (RPG SFX/Audio/…), so the pack lists a tile and no asset of its own; the prototype's folders stop at the pack, whose assets are its cards" },
  },
  // The active-filter bar's library chip (designs 3 §5): the --missing-file fixture's library is "Moved files", not "Humble".
  "library+missing": {
    "filterbar.chip.lib": { ignore: ["w"], why: "the --missing-file fixture lists the lost file in a library of its own, Moved files — a longer name than the prototype's Humble, so its chip is wider" },
  },
  // An unavailable library (KANBAN R8): its band names the folder it was declared at — the fixture's own, in the gate's temp directory.
  "library+unavailable": {
    "library.unavailable": { ignore: ["h"], why: WHY.declaredPath },
    "library.unavailable.relink": { ignore: ["y"], why: WHY.declaredPath },
    "library.unavailable.dismiss": { ignore: ["y"], why: WHY.declaredPath },
    "library.banner": { ignore: ["y"], why: WHY.declaredPath },
  },
  // The config notice (designs 3 §7): the engine names the set-aside file by its path in the gate's temp profile.
  "library+config": {
    config: { ignore: ["h"], why: WHY.setAside },
    "config.dismiss": { ignore: ["y"], why: WHY.setAside },
    "library.toolbar": { ignore: ["y"], why: WHY.setAside },
  },
  "collections+refused": {
    "collections.name.why": { ignore: ["x"], why: "the refusal is the engine's sentence (`a collection is already called \"forest ambience\"`, Catalog::collection_name), shorter than the prototype's; right-aligned under the field, it starts further right" },
  },
  // The narrow fold, a folder down in the fixture's RPG SFX (its sounds are in RPG SFX/RPG SFX).
  "library+folders+narrow": {
    "folders.crumbs": { ignore: ["y"], why: WHY.deeper },
    "folders.toggle": { ignore: ["y"], why: WHY.deeper },
  },
  "library+folders+narrow+open": {
    "folders.toggle": { ignore: ["y"], why: WHY.deeper },
    "folders.overlay": { ignore: ["h", "y"], why: WHY.deeper },
    "folders.overlay.heading": { ignore: ["y"], why: WHY.deeper },
    "folders.overlay.row.on": { ignore: ["y", "padding"], why: `${WHY.deeper}; the folder shown is a level deeper, so it is indented 12 px more and drawn a row lower` },
    "folders.overlay.row": { ignore: ["y"], why: `${WHY.deeper}; and a row lower, under the deeper folder` },
  },
  "tags+set": {
    "tags.dialog": { ignore: ["h", "y"], why: "the engine's vocabulary offers eight suggestions (two lines of chips) where the prototype's fixed four fill one: the dialog is a line taller, and being centred, starts higher" },
    "tags.title": { ignore: ["y"], why: "the same: the taller dialog starts higher" },
  },
  "quicklook+unreachable": {
    "quicklook.unreachable.panel": { ignore: ["h", "y"], why: "the declared path is the fixture's own — a temp directory's, a line longer than the prototype's sample path — so the panel is taller and, centred on the stage, starts higher" },
  },
  // The duplicate review, on the `--duplicates` fixture (the prototype's four groups).
  duplicates: {
    "duplicates.stat.differ": { ignore: ["y"], why: "the first group is Sword_Iron_02 and its copy — the same file, so Format, Tris, Materials and Size agree and the first row that differs is Library; the prototype's first group (Rock_Mossy_03 / Rock_Mossy_L, a near pair) differs from Format down" },
  },
  "duplicates+three": {
    "duplicates.row.on": { ignore: ["y"], why: "the queue lists byte-identical groups first, then near ones (UI-SPEC §5 as built), each by the bytes a removal would free: the three-member near group is the fourth row, the prototype's third" },
  },
  "library+list": {
    "row.type": { ignore: ["background"], why: WHY.order },
    "row.size": { ignore: ["color"], why: WHY.order },
    "row.status": { ignore: ["color"], why: WHY.order },
  },
  quicklook: {
    "quicklook.chip.lead": { ignore: CHIP, why: WHY.tagOrder },
    "quicklook.chip": { ignore: ["w"], why: WHY.tagOrder },
  },
  "quicklook+sound": {
    "quicklook.chip.lead": { ignore: CHIP, why: WHY.tagOrder },
    "quicklook.wave.bar": { ignore: ["h", "y"], why: WHY.wave },
    "quicklook.wave.bar.last": { ignore: ["h", "y"], why: WHY.wave },
  },
  "quicklook+image": {
    "quicklook.chip.lead": { ignore: CHIP, why: WHY.tagOrder },
  },
  settings: {
    "settings.card": { ignore: ["h"], why: WHY.sources },
    "settings.card.second": { ignore: ["y"], why: WHY.sources },
  },
  packages: {
    "packages.group": { ignore: ["h"], why: WHY.publisher },
    "packages.group.second": { ignore: ["y"], why: WHY.publisher },
    "packages.pack.missing": { absent: true, why: WHY.archives },
    "packages.pack.retarget": { absent: true, why: WHY.archives },
  },
  // EXTRACTED PACKS' Retarget… (designs 6 §2): no cached pack of the fixture has lost its archive either.
  "settings+storage": {
    "storage.retarget": { absent: true, why: WHY.archives },
  },
  unity: {
    "unity.card.kind": { ignore: ["color", "borderColor"], why: WHY.packOrder },
  },
  connect: {
    connect: { ignore: ["h", "y"], why: WHY.candidates },
    "connect.mark": { ignore: ["y"], why: WHY.candidates },
    "connect.title": { ignore: ["y"], why: WHY.candidates },
    "connect.step": { ignore: ["y"], why: WHY.candidates },
    "connect.close": { ignore: ["y"], why: WHY.candidates },
    "connect.caption": { ignore: ["y"], why: WHY.candidates },
    "connect.browse": { ignore: ["y"], why: WHY.candidates },
    ...Object.fromEntries(
      ["", ".mark", ".name", ".path", ".badge", ".meta", ".off", ".off.name", ".off.badge"].map((part) => [`connect.candidate${part}`, { absent: true, why: WHY.candidates }]),
    ),
  },
  trash: {
    "trash.delete": { absent: true, why: WHY.inPack },
    // Restore sits left of whatever ends the row: the reason is not the button's width.
    "trash.restore": { ignore: ["x"], why: WHY.inPack },
  },
  // First-run onboarding, on `fixture-catalog --empty`.
  onboarding: {
    onboarding: { ignore: ["h", "y"], why: WHY.firstRun },
    ...Object.fromEntries(["", ".name", ".path", ".count", ".tag"].map((part) => [`onboarding.source${part}`, { absent: true, why: WHY.firstRun }])),
  },
  "onboarding+typed": {
    onboarding: { ignore: ["h", "y"], why: WHY.oneSource },
  },
  // A library's missing files, on the `--missing-file` fixture: everything in the panel sits a row
  // and a gap lower; the buttons after a verdict follow the file's own name.
  ...Object.fromEntries(
    [
      ["settings+missing", []],
      ["settings+missing+locate", ["missing.path", "missing.check", "missing.path.note"]],
      ["settings+missing+refused", ["missing.verdict", "missing.cancel"]],
      ["settings+missing+verdict", ["missing.verdict"]],
    ].map(([state, more]) => [
      state,
      {
        ...Object.fromEntries(["missing.chip", "missing.panel", "missing.heading", "missing.note", "missing.file", "missing.file.name", "missing.locate", ...more].map((name) => [name, { ignore: ["y"], why: WHY.fifthSource }])),
        ...(state === "settings+missing+verdict"
          ? {
              "missing.relink": { ignore: ["y", "w"], why: `${WHY.fifthSource}; and the button names the file, Relink Ember.png, a shorter name than ui_frame_gold` },
              "missing.cancel": { ignore: ["x", "y"], why: `${WHY.fifthSource}; and Cancel follows Relink Ember.png, a narrower button than Relink ui_frame_gold` },
            }
          : {}),
      },
    ]),
  ),
  // The pager (designs 2 §21): the fixture's 19 at 10 a page, where the drawing's audio bundle is 100 a page.
  ...Object.fromEntries(
    ["library+paged+exact", "library+paged+last"].map((state) => [
      state,
      { "pager.perpage": { ignore: ["w"], why: "the fixture's 19 are past one page at 10 a page, not the drawing's 100 (its 12,480-asset audio bundle): the choice reads \"10 per page\", a figure narrower" } },
    ]),
  ),
  // The approval prompt (R9) on a real write_tags: Beaver_LowPoly carries the fixture's own tags,
  // so its well says how many other sources' tags stay — a line and its gap the drawing's Beaver,
  // which has none, does not have; the panel, centred, is that much taller and starts half of it higher.
  approval: {
    approval: { ignore: ["h", "y"], why: WHY_APPROVAL_OTHERS },
    ...Object.fromEntries(["approval.title", "approval.summary", "approval.note", "approval.asset", "approval.asset.name", "approval.deny", "approval.approve"].map((name) => [name, { ignore: ["y"], why: WHY_APPROVAL_OTHERS }])),
  },
  // AGENT REQUESTS (designs 2 §16): the request is a real agent's export_asset into the gate's own folder.
  "settings+requests": {
    "requests.row": { ignore: ["h"], why: "the waiting request is the export an agent asked for, and its label names where the files would go — a folder in the gate's temp directory — so it wraps to a second line where the prototype's \"Write 12 tags to 4 assets\" takes one" },
  },
  // Stats' HEAVIEST ASSETS and INSIGHTS share a row by `fr`, which gives way to content: the
  // drawing's long `library · pack — description` lines widen its first column by 16 px. The app
  // draws a description where the asset has one (designs 8 §2), but the fixture catalog's assets
  // have none, so its lines are `library · pack` and the two columns are equal.
  stats: {
    "stats.heaviest": { ignore: ["w"], why: WHY.noDescription },
    "stats.heavy": { ignore: ["w"], why: WHY.noDescription },
    "stats.insights": { ignore: ["w", "x"], why: WHY.noDescription },
    "stats.insight": { ignore: ["x"], why: WHY.noDescription },
    "stats.insight.mark": { ignore: ["x"], why: WHY.noDescription },
  },
  // Pack stats (designs 2 §17): Forest Pack's folders, as the fixture lays them out.
  packstats: {
    packstats: { ignore: ["h", "y"], why: WHY.packTree },
    "packstats.title": { ignore: ["y"], why: WHY.packTree },
    "packstats.folders.heading": { ignore: ["y"], why: WHY.packTree },
    "packstats.folder": { absent: true, why: WHY.packTree },
    "packstats.folder.count": { absent: true, why: WHY.packTree },
    "packstats.pin": { ignore: ["y"], why: WHY.packTree },
    "packstats.keep": { ignore: ["y"], why: WHY.packTree },
    "packstats.browse": { ignore: ["y"], why: WHY.packTree },
  },
  // The ASSET STORE CACHE card: under an override the engine never looks in the person's Unity folders.
  "unity+cache": {
    "unity.cache": { ignore: ["h"], why: WHY.noCache },
    "unity.cache.found": { absent: true, why: WHY.noCache },
    "unity.cache.use": { absent: true, why: WHY.noCache },
  },
  // A failed stage (designs 2 §15): the fixture records SM_Asset_0117's, with no pass run.
  identify: {
    "screen.head": { ignore: ["h"], why: WHY.failedBand },
    // WHERE THE BACKLOG IS and the cards follow the head (designs 3 §2).
    ...Object.fromEntries(["identify.where", "identify.where.heading", "identify.where.line", "identify.where.bar", "identify.where.appraise", "library.grid", "card"].map((name) => [name, { ignore: ["y"], why: `${WHY.failedBand} — so everything under the head starts that much lower` }])),
  },
  // Compare on Identify (designs 10 §1): the head carries the fixture's failed band, so all under it starts lower.
  "identify+compare": {
    ...Object.fromEntries(["library.grid", "bulk", "bulk.count"].map((name) => [name, { ignore: ["y"], why: WHY.failedBandNarrow }])),
    "card.pick.on": { absent: true, why: "the fixture lists the backlog in its own order — audio_23_final first, not one of the three picked — so the first card's box is the unpicked one; the prototype's first card is SM_Asset_0117" },
  },
  "identify+failed": {
    "identify.failed": { ignore: ["y"], why: WHY.noPass },
    "identify.failed.retry": { ignore: ["y"], why: WHY.noPass },
  },
  "library+filters+failed": {
    "filters.appraisal": { ignore: ["y"], why: `${WHY.noPass}; and the prototype's pass gave its five their AI tags, so ⚑'s TRAIT group holds two more rows of chips above APPRAISAL` },
    "filters.failed.on": { ignore: ["y"], why: `${WHY.noPass}; and the prototype's pass gave its five their AI tags, so ⚑'s TRAIT group holds two more rows of chips above APPRAISAL` },
  },
  // The pack browser, on the fixture's sealed pack (Stone Cliffs).
  "unity+pack": {
    "pack.kind": { absent: true, why: WHY.sealed },
    "pack.folder": { ignore: ["y", "padding"], why: WHY.packFolders },
    "pack.entry.type": { ignore: ["w", "h", "background", "radius"], why: WHY.packFirst },
    "pack.entry.third": { ignore: ["h"], why: WHY.packFirst },
    "pack.entry.extracted": { absent: true, why: WHY.sealed },
    ...Object.fromEntries(["prev", "line", "next"].map((part) => [`pack.pager.${part}`, { absent: true, why: WHY.onePage }])),
  },
  "unity+pack+model": {
    "pack.kind": { absent: true, why: WHY.sealed },
    "pack.folder": { ignore: ["y", "padding"], why: WHY.packFolders },
    "pack.entry.type": { ignore: ["w", "h", "background", "radius"], why: WHY.packFirst },
    "pack.pane.note": { ignore: ["h"], why: WHY.packDeps },
  },
  "unity+pack+sound": {
    "pack.pane.wave.bar": { ignore: ["h"], why: WHY.wave },
  },
  "unity+pack+prefab": {
    "pack.pane.note": { ignore: ["h"], why: WHY.packPrefab },
  },
  "unity+pack+image": {
    "pack.kind": { ignore: ["color", "borderColor"], why: "the one asset Stone Cliffs holds once its picture is extracted is that image, so the pack's kind is Images, in the image blue; the City Pack's is 3D Models, in the model violet" },
    "pack.folder.on": { ignore: ["y", "padding"], why: WHY.packFolders },
    "pack.folder": { absent: true, why: `${WHY.packFolders}; with that one folder shown there is no other leaf folder to measure` },
    "pack.folder.count": { absent: true, why: `${WHY.packFolders}; with that one folder shown there is no other leaf folder to measure` },
    "pack.entry.type": { ignore: ["w", "h", "background", "radius"], why: WHY.packFirst },
    "pack.entry.name": { ignore: ["color"], why: `${WHY.packFirst}; the texture shown is a later row, so the first row's name keeps the resting colour` },
    "pack.entry.third": { ignore: ["h"], why: WHY.packFirst },
  },
};

/**
 * The prototype's mapping library (designs 2 §14), written through the engine's own operations
 * for the Mapping states: Fantasy RPG, active, its categories in the order the drawing made them
 * and its six rules; beside it Sci-fi shooter, with none.
 */
const MAPPING_SAMPLE = {
  libraries: ["Fantasy RPG", "Sci-fi shooter"],
  categories: [["Environment"], ["Rock", "Environment"], ["Foliage", "Environment"], ["Props"], ["Weapons", "Props"], ["Audio"], ["SFX", "Audio"]],
  rules: [
    ["Environment/Rock", "exact_tag", "free:rock", 100],
    ["Environment/Rock", "glob_path", "**/Rocks/**", 200],
    ["Environment/Foliage", "exact_tag", "free:foliage", 100],
    ["Props/Weapons", "exact_tag", "free:weapon", 100],
    ["Audio/SFX", "exact_tag", "free:sfx", 100],
    ["Audio/SFX", "media_type", "audio", 300],
  ],
};

/** Screens whose finished state is photographed at the contract's viewport (test-reports/screens/). */
const SHOTS = ["trash", "trash+empty", "favorites", "favorites+empty", "collections", "identify", "stats", "packages", "unity", "traits", "settings", "library+compare", "library+compare+4", "library+folders", "library+folders+pack", "library+folders+narrow", "library+folders+narrow+open", "traits+mapping", "traits+mapping+rules", "identify+failed", "library+inspector+failed", "library+filters+failed", "tags", "tags+set", "tags+refused", "collect", "collect+refused", "similar", "similar+nomodel", "library+nomatch", "library+ai+nomodel"];

/** `pick_folder`, `open_external`, `reveal_asset`, `open_asset`: what would act on the person's desktop. */
const DESKTOP_SEAM = /\/v1\/system\/|\/v1\/assets\/\d+\/(reveal|open)$/;

// ---- processes ----

/** Run a command to its end; resolves its stdout, rejects with the tail of what it printed. */
function run(cmd, args, { cwd, env } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, { cwd, env: env ?? process.env, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let err = "";
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (err += d));
    child.on("error", reject);
    child.on("exit", (code) => (code === 0 ? resolve(out) : reject(new Error(`${cmd} ${args[0] ?? ""} exited ${code}: ${(err || out).trim().split("\n").slice(-3).join(" | ")}`))));
  });
}

const inside = (dir, p) => {
  const rel = path.relative(path.resolve(dir), path.resolve(p));
  return rel !== "" && !rel.startsWith("..") && !path.isAbsolute(rel);
};

/**
 * The app's environment on a fixture: what `fixture-catalog` printed, the built web, and the
 * SigLIP towers pointed at files that do not exist inside `dir`. The engine's SigLIP lookup
 * (`paths::siglip_model_paths`) does not follow the profile rule `models::models_root` keeps — an
 * overridden profile has no models — and read the person's own `<data>/Lodestash/models/siglip`:
 * every identify pass then loaded that model (≈ 6 s a pass in a debug build, more on a cold disk —
 * the `jobs: Identify…` check's 12 s timeouts). Its `SIGLIP_*` override wins over that lookup,
 * so naming nothing keeps the gate off the person's models folder (plan P7 Screens E, API gaps).
 * `web` null (a release binary, `LS_APP_BIN`): no `LODESTASH_WEB_DIST`, so the UI served is the
 * one compiled into the binary.
 */
function fixtureEnv(built, dir, web) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LODESTASH_") && !k.startsWith("SIGLIP_")));
  const none = path.join(dir, "no-models", "siglip");
  return Object.assign(env, built.env, web ? { LODESTASH_WEB_DIST: path.join(web, "dist") } : {}, {
    RUST_LOG: "warn",
    SIGLIP_VISION: path.join(none, "vision.onnx"),
    SIGLIP_TEXT: path.join(none, "text.onnx"),
    SIGLIP_TOKENIZER: path.join(none, "tokenizer.json"),
  });
}

/** Start `lodestash-desktop --serve`; resolves once it has printed its sign-in URL. */
function startApp(exe, env) {
  const child = spawn(exe, ["--serve"], { env, stdio: ["pipe", "pipe", "pipe"] });
  let log = "";
  child.stderr.on("data", (d) => (log = (log + d).slice(-4000)));
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve(code)));
  const url = new Promise((resolve, reject) => {
    let buf = "";
    child.stdout.on("data", (d) => {
      buf += d;
      const nl = buf.indexOf("\n");
      if (nl >= 0) resolve(buf.slice(0, nl).trim());
    });
    child.on("error", reject);
    exited.then((code) => reject(new Error(`the app exited (${code}) before printing its URL: ${log.trim().split("\n").slice(-2).join(" | ")}`)));
  });
  return {
    url,
    exited,
    /** Closing stdin is how `--serve` is told to stop. */
    stop() {
      child.stdin.end();
      return exited;
    },
    kill: () => child.kill(),
    log: () => log,
  };
}

/** The gate's own ear on the change feed: the catalog generation, and a wait for it to move. */
async function listen(origin, cookie) {
  const abort = new AbortController();
  const res = await fetch(`${origin}/v1/events`, { headers: { cookie, accept: "text/event-stream" }, signal: abort.signal });
  if (!res.ok) throw new Error(`/v1/events answered ${res.status}`);
  let gen = -1;
  let waiters = [];
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  (async () => {
    let buf = "";
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        buf += decoder.decode(value, { stream: true });
        let end;
        while ((end = buf.indexOf("\n\n")) >= 0) {
          const block = buf.slice(0, end);
          buf = buf.slice(end + 2);
          if (!/^event: changed$/m.test(block)) continue;
          const data = /^data: (.*)$/m.exec(block)?.[1];
          if (!data) continue;
          gen = Math.max(gen, JSON.parse(data).catalog_gen);
          waiters = waiters.filter((w) => (gen > w.past ? (w.resolve(gen), false) : true));
        }
      }
    } catch {
      /* the gate closed the stream */
    }
  })();
  return {
    get gen() {
      return gen;
    },
    /** Resolves once a `changed` event carries a catalog generation above `past`. */
    past(past) {
      if (gen > past) return Promise.resolve(gen);
      return new Promise((resolve) => waiters.push({ past, resolve }));
    },
    close: () => abort.abort(),
  };
}

// ---- the gate ----

export async function runApp({ ROOT, WEB }) {
  const report = createReport({ origin: "web/e2e/gate.mjs --app", root: ROOT });
  const contract = JSON.parse(fs.readFileSync(path.join(ROOT, "docs", "design", "contract.json"), "utf8"));
  const VIEWPORT = { width: contract.viewport.width, height: contract.viewport.height };
  console.log("\napp gate — lodestash-desktop --serve on the fixture catalog, against the design contract\n");
  // While building one part: `LS_APP_ONLY=pack,onboarding` runs only those parts — `states` (the
  // contract states on the main fixture), `behaviour` (every behaviour check), or a fixture's own
  // block (`onboarding`, `duplicates`, `missing`, `pack`, `models`, `drop`). A partial run says
  // so and is never a gate result.
  const ONLY = (process.env.LS_APP_ONLY ?? "").split(",").map((s) => s.trim()).filter(Boolean);
  const wants = (part) => ONLY.length === 0 || ONLY.includes(part);
  // `LS_APP_BIN=<path to lodestash-desktop(.exe)>` runs the gate on that binary instead of the debug
  // build — a release, e.g. the portable zip's extracted into a temp folder (KANBAN R12). Its
  // `lodestash-mcp` is the one beside it, as an installed release has it; the UI is the one compiled
  // into it (no `LODESTASH_WEB_DIST`), and `web/` and the app are not built. Only `fixture-catalog`
  // still comes from the debug build. Every profile override is set exactly as for the debug run.
  const APP_BIN = process.env.LS_APP_BIN ? path.resolve(process.env.LS_APP_BIN) : null;
  if (APP_BIN) console.log(`LS_APP_BIN: ${APP_BIN} (its own UI, and the lodestash-mcp beside it)\n`);
  /** The `web/` whose `dist` the app is pointed at; none for a release binary, which embeds its own. */
  const UI = APP_BIN ? null : WEB;

  let deviations = [];
  await report.check("DEVIATIONS.md parses", async () => {
    deviations = readDeviations(fs.readFileSync(path.join(ROOT, "docs", "design", "DEVIATIONS.md"), "utf8"));
    return `${deviations.length} row(s) exempt measured properties`;
  });

  await report.check("REAL_DATA names only anchors and properties the contract has", async () => {
    const properties = new Set(Object.values(GROUPS).flat());
    const wrong = [];
    for (const [state, entries] of Object.entries(REAL_DATA)) {
      for (const [anchor, e] of Object.entries(entries)) {
        if (!ANCHORS[state]?.[anchor]) wrong.push(`${state}: ${anchor} is not an anchor`);
        if (!e.why) wrong.push(`${state}: ${anchor} gives no reason`);
        for (const p of e.ignore ?? []) if (!properties.has(p)) wrong.push(`${state}: ${anchor}: ${p} is not a measured property`);
      }
    }
    if (wrong.length) throw new Error(wrong.join("; "));
    return `${Object.values(REAL_DATA).reduce((n, e) => n + Object.keys(e).length, 0)} anchor(s) differ on real data, each with its reason`;
  });

  // ---- build ----
  let setupError = null;
  const need = async (name, fn, budget) => {
    if (setupError) return report.notRun(name, setupError);
    const r = await report.check(name, fn, { budget });
    if (!r.ok) setupError = `"${name}" failed`;
    return r;
  };

  const target = process.env.CARGO_TARGET_DIR ? path.resolve(ROOT, process.env.CARGO_TARGET_DIR) : path.join(ROOT, "target");
  const bin = (name) => path.join(target, "debug", name + EXE);
  /** The app the gate runs, and the MCP server beside it (Settings → MCP runs that one: boot.rs `mcp_launch`). */
  const desktopExe = APP_BIN ?? bin("lodestash-desktop");
  const mcpExe = path.join(path.dirname(desktopExe), "lodestash-mcp" + EXE);

  if (APP_BIN) {
    await need("LS_APP_BIN names a lodestash-desktop with lodestash-mcp beside it", async () => {
      if (path.basename(APP_BIN).toLowerCase() !== `lodestash-desktop${EXE}`) throw new Error(`${APP_BIN} is not lodestash-desktop${EXE}`);
      for (const exe of [desktopExe, mcpExe]) if (!fs.statSync(exe, { throwIfNoEntry: false })?.isFile()) throw new Error(`${exe} is not there`);
      return path.dirname(APP_BIN);
    });
    // Only the fixture's builder is the debug build's; a cold build of the engine is minutes.
    await need("build fixture-catalog", () => run("cargo", ["build", "--quiet", "-p", "lodestash-engine", "--bin", "fixture-catalog"], { cwd: ROOT }).then(() => ""), 40 * 60_000);
  } else {
    // vite compiles every component: longer than a check's 5 s.
    await need(
      "build web/",
      () => run(process.execPath, [path.join(WEB, "node_modules", "vite", "bin", "vite.js"), "build", "--logLevel", "warn"], { cwd: WEB }).then(() => ""),
      90_000,
    );
    // A cold Rust build of the app is minutes; a warm one is seconds. Either is the build, not a hang.
    // `lodestash-mcp` too: Settings → MCP runs it from beside the app (boot.rs `mcp_launch`).
    await need("build lodestash-desktop, lodestash-mcp and fixture-catalog", () => run("cargo", ["build", "--quiet", "-p", "lodestash-desktop", "-p", "lodestash-engine", "-p", "lodestash-mcp", "--bins"], { cwd: ROOT }).then(() => ""), 40 * 60_000);
  }

  // ---- the fixture, in a directory of its own ----
  const sandbox = fs.mkdtempSync(path.join(os.tmpdir(), "lodestash-app-gate-"));
  let env = null;
  await need(
    "build the fixture catalog in a temp directory",
    async () => {
      const out = await run(bin("fixture-catalog"), [path.join(sandbox, "fixture")]);
      const built = JSON.parse(out.trim().split("\n").at(-1));
      if (built.assets !== 19) throw new Error(`the fixture has ${built.assets} assets, not the prototype's 19`);
      // Every LODESTASH_* and SIGLIP_* the gate itself inherited is dropped: only the fixture's reach the app.
      env = fixtureEnv(built, sandbox, UI);
      for (const key of ["LODESTASH_CATALOG", "LODESTASH_CONFIG_DIR", "LODESTASH_CACHE_DIR", "LODESTASH_ENGINE_JSON", "SIGLIP_VISION", "SIGLIP_TEXT", "SIGLIP_TOKENIZER"]) {
        if (!env[key] || !inside(sandbox, env[key])) throw new Error(`${key} (${env[key]}) is not inside the gate's temp directory — refusing to start the app`);
      }
      // An upgraded profile, as the prototype's sample is: the one old byte switch on and no agent
      // destinations yet, so the engine carries it over flagged for review (ADR-0032) — what states
      // settings+mcp+review, +nobytes and +remote measure. Only the gate's own temp config is written.
      const cfgFile = path.join(env.LODESTASH_CONFIG_DIR, "config.json");
      if (!inside(sandbox, cfgFile)) throw new Error(`${cfgFile} is not inside the gate's temp directory`);
      const cfg = JSON.parse(fs.readFileSync(cfgFile, "utf8"));
      delete cfg.agent_destinations;
      cfg.mcp_bytes_enabled = true;
      fs.writeFileSync(cfgFile, JSON.stringify(cfg, null, 2));
      return "19 assets; catalog, config, cache, handshake and (absent) models inside the temp directory; bytes to agents carried over";
    },
    20_000, // creating a catalog runs every migration
  );

  // ---- the app ----
  let app = null;
  let origin = "";
  let signIn = "";
  await need(
    "start lodestash-desktop --serve (no window) and read its sign-in URL",
    async () => {
      app = startApp(desktopExe, env);
      signIn = await app.url;
      const u = new URL(signIn);
      if (u.hostname !== "127.0.0.1" || u.pathname !== "/session" || !u.searchParams.get("code")) throw new Error("the printed line is not a sign-in URL");
      origin = u.origin;
      return origin;
    },
    60_000, // a debug build starting, opening the catalog and loading what models the machine has
  );

  let browser = null;
  let context = null;
  let page = null;
  /** Requests for the desktop seam the page made, each with the status the app answered. */
  const fenced = [];
  const errors = [];
  /** Requests the gate expects to fail, by a substring of the URL (each said where it is added). */
  // `/mesh`: the fixture's models are stand-in text, so Quick Look's orbit viewport asks the engine
  // for each one's mesh and is answered 404 "Nothing to show" — and keeps the pre-render, which is
  // what state `quicklook` measures ("quick look: …" below checks both paths).
  const expected = ["/mesh"];
  /** A page of the gate's: its steps fail in 6 s, and what it asks of the desktop and what goes wrong in it are watched. */
  function watch(p) {
    // A step that waits on the page fails in 6 s, naming what it waited for, inside its check's budget.
    p.setDefaultTimeout(6000);
    // Watched, not answered: the app itself must refuse to act on this machine's desktop.
    p.on("response", (r) => {
      const pathname = new URL(r.url()).pathname;
      if (DESKTOP_SEAM.test(pathname)) fenced.push({ pathname, status: r.status() });
    });
    const unexpected = (url) => !expected.some((part) => url.includes(part));
    p.on("pageerror", (e) => errors.push(e.message));
    p.on("console", (m) => m.type() === "error" && unexpected(m.location()?.url ?? "") && errors.push(m.text()));
    p.on("response", (r) => r.status() >= 400 && unexpected(r.url()) && errors.push(`${r.status()} ${new URL(r.url()).pathname}`));
  }
  await need(
    "launch the browser and follow the sign-in URL",
    async () => {
      const { chromium } = loadPlaywright();
      const channel = process.env.LS_BROWSER_CHANNEL ?? "msedge";
      browser = await chromium.launch({ headless: true, ...(channel ? { channel } : {}) });
      context = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: 1 });
      page = await context.newPage();
      watch(page);
      await page.goto(signIn, { waitUntil: "load", timeout: 20_000 });
      if (new URL(page.url()).pathname !== "/") throw new Error(`signing in ended at ${page.url()}`);
      return channel || "bundled chromium";
    },
    30_000, // a cold start of Edge
  );

  let feed = null;
  let cookie = "";
  await need("the gate listens to the change feed with the session's cookie", async () => {
    cookie = (await context.cookies(origin)).map((c) => `${c.name}=${c.value}`).join("; ");
    if (!cookie) throw new Error("the session set no cookie");
    feed = await listen(origin, cookie);
  });

  // ---- driving the page ----

  const q = (name) => `[data-anchor="${name}"]`;
  /** The tag writes an approval state had approved (R9), undone by the next reset. */
  let agentTagOps = [];
  const card = (name) => page.locator('[role="gridcell"]').filter({ has: page.locator(".open", { hasText: new RegExp(`^${name}$`) }) });
  const names = () => page.locator('[role="gridcell"] .open').allTextContents();
  /**
   * Ctrl-click a card's name: into, or out of, the pick set. Never two within 800 ms: Edge reads
   * Ctrl pressed twice quickly with the pointer over a picture as its own gesture (it magnifies the
   * image), and a headless window that has taken that gesture delivers no further input to the page.
   */
  let lastPick = 0;
  async function pick(cell) {
    const wait = lastPick + 800 - Date.now();
    if (wait > 0) await page.waitForTimeout(wait);
    await cell.locator(".open").click({ modifiers: ["ControlOrMeta"] });
    lastPick = Date.now();
  }
  const text = (selector) => page.locator(selector).first().textContent();

  /** Ask the app something as the person, from outside the page (the session's cookie). */
  async function api(method, path, body) {
    const res = await fetch(`${origin}${path}`, { method, headers: { cookie, origin, ...(body === undefined ? {} : { "content-type": "application/json" }) }, body: body === undefined ? undefined : JSON.stringify(body) });
    if (!res.ok) throw new Error(`${method} ${path} answered ${res.status}: ${(await res.text()).slice(0, 200)}`);
    return res.status === 204 ? null : res.json();
  }

  /** The preferences a new profile starts with — what `fresh` puts back. */
  const DEFAULT_PREFS = { sort: "default", grid_size: "cozy", layout: "grid", inspector_width: 300, page_size: 100, folder: { library_id: null, path: "" }, search_mode: "tags" };

  /**
   * The Library as a person finds it on opening the app: no filter, nothing selected, nothing
   * staged, the view as a new profile has it. The view preferences and the tray are the engine's
   * to keep, so they are put back there — emptying browser storage no longer resets them.
   */
  async function fresh() {
    // Leave the page first: a view change it made in its last 400 ms is still to be written, and a
    // write landing after the reset below would bring that view back. Leaving kills the timer; the
    // pause lets a write already sent arrive before the reset.
    await page.evaluate(() => localStorage.clear()).catch(() => {});
    // Never `page.clock` here: any call of it installs Playwright's fake clock in the whole browser
    // context, for good. A state that stops the clock has a context of its own (`ownPage`).
    await page.goto("about:blank");
    await new Promise((r) => setTimeout(r, 600));
    await api("PUT", "/v1/ui-prefs", DEFAULT_PREFS);
    await api("DELETE", "/v1/stage");
    // Collections the checks made: only the fixture's two are a new profile's.
    for (const c of (await api("GET", "/v1/collections")).collections) {
      if (!c.is_staging && !["Dungeon tileset picks", "Forest ambience"].includes(c.name)) await api("DELETE", `/v1/collections/${c.id}`);
      else if (c.name === "Forest ambience" && c.asset_count !== 2) throw new Error("a check changed the fixture's collections");
    }
    const starred = (await api("GET", "/v1/library/assets?favorites=true&limit=500")).assets.map((a) => a.id);
    if (starred.length) await api("POST", "/v1/assets/favorite", { asset_ids: starred, on: false });
    // Traits a check made, taught or restyled; mapping libraries a check made.
    const FIXTURE_TRAITS = { "hero-prop": ["#ffd98a", "★"], loopable: ["--ls-type-sound", "∞"], "trim-sheet": ["--ls-type-image", "▦"] };
    for (const t of (await api("GET", "/v1/traits")).traits) {
      const style = FIXTURE_TRAITS[t.name];
      if (!style) await api("POST", `/v1/traits/${t.id}/demote`, {});
      else if (t.teach || t.color !== style[0] || t.icon !== style[1]) await api("PUT", `/v1/traits/${t.id}`, { teach: false, color: style[0], icon: style[1] });
    }
    // (The prototype's two, which the Mapping states write, go too: a new profile has none.)
    for (const t of (await api("GET", "/v1/taxonomies")).taxonomies) if (t.name.startsWith("Gate") || MAPPING_SAMPLE.libraries.includes(t.name)) await api("DELETE", `/v1/taxonomies/${t.id}`);
    // A source a check paused; Settings' confirm-before-Remove, which a check turns off and on.
    for (const s of (await api("GET", "/v1/sources")).sources) if (!s.watch_enabled) await api("PUT", `/v1/sources/${s.id}/watch`, { watch: true });
    // The agent's tags an approval state wrote go again (R9): a new profile has none of codex@gate's.
    for (const op_id of agentTagOps) await api("POST", "/v1/undo", { op_id });
    agentTagOps = [];
    // An agent's request a state left waiting is denied; an export a state ran is undone (its files
    // leave the gate's own folder) — a new profile has neither (settings+requests).
    for (const job of (await api("GET", "/v1/jobs")).active) if (job.state === "awaiting_approval") await api("POST", `/v1/jobs/${job.job_id}/deny`, {});
    // An import a state left running is stopped; one that copied into MyRPG (staging+running — no
    // plugin polls the gate's app, so it is Level 1) is undone: its files leave the fixture's
    // project and its records go, the fixture's own run kept.
    for (const job of (await api("GET", "/v1/jobs")).active) if (job.kind === "import") await api("POST", `/v1/jobs/${job.job_id}/cancel`, {});
    for (const p of (await api("GET", "/v1/projects")).projects)
      for (const b of (await api("GET", `/v1/history/imports?project_id=${p.id}&limit=50`)).batches) if (b.batch_id !== "fixture-imports") await api("POST", "/v1/history/imports/undo", { batch_id: b.batch_id });
    for (const b of (await api("GET", "/v1/history/exports")).batches) await api("POST", "/v1/history/exports/undo", { batch_id: b.batch_id });
    const kept = await api("GET", "/v1/settings");
    if ((kept.agent_destinations ?? []).length > 1) {
      // A destination settings+mcp+two added goes again: the profile keeps the one it had.
      const { api_key_configured: _read, agent_bytes_released: _released, ...write } = kept;
      await api("PUT", "/v1/settings", { ...write, agent_destinations: kept.agent_destinations.slice(0, 1) });
      Object.assign(kept, await api("GET", "/v1/settings"));
    }
    for (const d of kept.agent_destinations ?? []) {
      // A destination's own token a state or a check made (R14) is taken away: a new profile has none.
      if (d.own_token) await api("DELETE", `/v1/settings/mcp/destinations/${encodeURIComponent(d.id)}/token`);
    }
    if ((kept.agent_destinations ?? []).some((d) => d.own_token)) Object.assign(kept, await api("GET", "/v1/settings"));
    if (kept.agent_producer_id) {
      // The agent producer the approval states set (R9) goes again: a new profile has none.
      const { api_key_configured: _read, agent_bytes_released: _released, ...write } = kept;
      await api("PUT", "/v1/settings", { ...write, agent_producer_id: "" });
      Object.assign(kept, await api("GET", "/v1/settings"));
    }
    if (kept.api_tagging_enabled || kept.api_base_url || kept.api_key_configured) {
      // CLOUD TAGGING, which settings+cloud+tested points at the gate's loopback stand-in, goes off again.
      const { api_key_configured: _read, agent_bytes_released: _released, ...write } = kept;
      await api("PUT", "/v1/settings", { ...write, api_tagging_enabled: false, api_base_url: "", api_model: null, clear_api_key: true });
      Object.assign(kept, await api("GET", "/v1/settings"));
    }
    if (!kept.confirm_before_trash || kept.mcp_http_enabled || kept.mcp_disabled_tools.length || !kept.mcp_bytes_enabled) {
      // Settings → MCP, which a state and a check switch on, goes off again: its child leaves;
      // every agent tool a check switched off is on again (ALLOWED ACTIONS' default); the byte
      // switch a state turned off is on again (the profile's carried-over destination stays as a
      // write leaves it — a carried-over flag cannot be raised again, so the state that answers it
      // is measured last).
      const { api_key_configured: _read, agent_bytes_released: _released, ...write } = kept;
      await api("PUT", "/v1/settings", { ...write, confirm_before_trash: true, mcp_http_enabled: false, mcp_disabled_tools: [], mcp_bytes_enabled: true });
    }    // Duplicate groups a check kept.
    for (const kind of ["exact", "near"]) for (const g of (await api("GET", `/v1/duplicates?kind=${kind}&dismissed=only`)).groups) await api("POST", "/v1/duplicates/restore", { kind: g.kind ?? kind, key: g.key });
    // Packs a check pinned or kept: a new profile has neither.
    for (const p of (await api("GET", "/v1/packages/overview")).packages) {
      if (p.pinned) await api("PUT", `/v1/packages/${p.id}/pinned`, { pinned: false });
      if (p.keep_cached) await api("PUT", `/v1/packages/${p.id}/keep-cached`, { keep: false });
    }
    const removed = (await api("GET", "/v1/library/assets?trash=true&limit=500")).assets.map((a) => a.id);
    if (removed.length) await api("POST", "/v1/assets/restore", { asset_ids: removed });
    await page.goto(`${origin}/`, { waitUntil: "load" });
    try {
      await page.locator(`${q("library.grid")} [role="gridcell"]`).first().waitFor({ timeout: 6000 });
    } catch {
      // Say what the window shows instead of the Library's first card.
      const seen = await page.evaluate(() => ({ screen: document.querySelector("[data-screen]")?.getAttribute("data-screen"), busy: !!document.querySelector('[aria-busy="true"]'), engine: document.querySelector("[data-engine]")?.getAttribute("data-engine"), list: !!document.querySelector('[data-anchor="list"]'), text: document.body.innerText.slice(0, 160) }));
      throw new Error(`the Library's first card did not appear after a reload: ${JSON.stringify(seen)}`);
    }
    await settled();
  }

  /**
   * Make `page` a page in a browser context of its own, signed in as the main one is, until
   * `close()` puts the main page back — for a state that stops the page's clock (`clock: true`).
   * Playwright installs its fake clock in the whole context, and nothing uninstalls it: the first
   * `page.clock` call of any kind (a `resume()` too) puts every later page of that context on fake
   * timers. With the state in its own context, no other state or behaviour runs on them (V2-Q1).
   */
  async function ownPage() {
    const main = page;
    const ctx = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: 1, storageState: await context.storageState() });
    page = await ctx.newPage();
    watch(page);
    return {
      close: async () => {
        page = main;
        await ctx.close();
      },
    };
  }

  /** The result drawn is the one asked for; fonts in, pictures decoded, entry animations over. */
  async function settled() {
    await page.waitForFunction(() => !document.querySelector('[data-screen] [aria-busy="true"], [data-screen][aria-busy="true"]'), null, { timeout: 4000 });
    await page.evaluate(() => document.fonts.ready);
    await page.waitForFunction(() => [...document.images].every((i) => i.complete), null, { timeout: 4000 });
    await page.waitForTimeout(200);
  }

  /** Wait until `probe` (run in the page) is true; says what it last saw when it never is. */
  async function until(what, probe, arg) {
    try {
      // Never while the grid still shows the answer before the one asked for.
      await page.waitForFunction(() => !document.querySelector('[data-screen="library"] [aria-busy="true"]'), null, { timeout: 4000 });
      await page.waitForFunction(probe, arg, { timeout: 4000 });
    } catch {
      throw new Error(`never happened: ${what}`);
    }
  }

  // ---- (a) the contract on real data ----

  /**
   * Two models and a sound staged, as the prototype's tray has — the sound being the first card,
   * which is where the contract's "staged" card button is measured.
   */
  async function stageThree() {
    for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "ambience_cave_loop"]) {
      const before = feed.gen;
      const cell = card(name);
      await cell.scrollIntoViewIfNeeded();
      await cell.hover();
      await cell.locator("button", { hasText: "+ stage" }).click();
      await feed.past(before);
    }
    await page.locator(q("staging")).waitFor();
    await page.locator(q("library.grid")).evaluate((g) => g.closest(".body")?.scrollTo(0, 0));
    await page.mouse.move(0, 0);
  }

  const STATES = [
    { state: "library", reach: async () => {} },
    { state: "library+inspector", reach: async () => void (await card("Beaver_LowPoly").locator(".open").click()) },
    {
      state: "library+filters",
      reach: async () => {
        await page.locator(q("library.filters")).click();
        const panel = page.locator(q("filters"));
        await panel.getByRole("button", { name: "rock", exact: true }).click();
        await panel.getByRole("button", { name: "≤ 1k", exact: true }).click();
        await panel.getByRole("button", { name: /^Size M,/ }).click();
        await until("the filtered result (2 assets)", (s) => document.querySelector(s)?.textContent?.startsWith("2 assets"), q("library.toolbar.count"));
      },
    },
    {
      state: "library+picks",
      reach: async () => {
        for (const cell of (await page.locator('[role="gridcell"]').all()).slice(0, 3)) await pick(cell);
        await page.locator(q("bulk")).waitFor();
        await page.mouse.move(0, 0); // off the cards: nothing hovered
      },
    },
    {
      // Compare (UI-SPEC §13): the near pair picked, as the prototype picks them — Compare opens.
      state: "library+compare",
      reach: async () => {
        for (const name of ["Rock_Mossy_03", "Rock_Mossy_L"]) await pick(card(name));
        await page.locator(q("compare")).waitFor({ timeout: 4000 });
        await page.locator(q("compare.keep")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // Four picked — three models and a sound — and the bulk bar's ⇔ Compare 4 pressed.
      state: "library+compare+4",
      reach: async () => {
        for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "Rock_Mossy_L", "rock_pickup_01"]) {
          const cell = card(name);
          await cell.scrollIntoViewIfNeeded();
          await pick(cell);
        }
        await page.locator("[data-bulk-compare]").click();
        await page.locator(q("compare")).waitFor({ timeout: 4000 });
        await page.locator(q("library.grid")).evaluate((g) => g.closest(".body")?.scrollTo(0, 0));
        await page.mouse.move(0, 0);
      },
    },
    { state: "library+list", reach: async () => void (await page.getByRole("button", { name: "List view" }).click()) },
    {
      // The first row picked by its own box (designs 3 §1): the box shows under the pointer, and
      // once anything is picked on every row.
      state: "library+list+picks",
      reach: async () => {
        await page.getByRole("button", { name: "List view" }).click();
        const first = page.locator('[role="gridcell"]').first();
        await first.hover(); // the box shows, and takes the pointer, under it
        await first.getByRole("checkbox").click();
        await page.locator(q("bulk")).waitFor();
        await page.mouse.move(0, 0);
      },
    },
    { state: "quicklook", reach: () => quickLook("Beaver_LowPoly") },
    { state: "quicklook+sound", reach: () => quickLook("rock_pickup_01") },
    { state: "quicklook+image", reach: () => quickLook("bark_oak_albedo") },
    // (quicklook+material — a material on its shader ball, designs 11 — is the gallery's alone: the
    // fixture catalogues no material. Vitest's orbit test and the engine's tests_viewer drive it.)
    { state: "staging+empty", reach: async () => void (await page.locator(q("staging.tab")).click()) },
    { state: "staging", reach: stageThree },
    {
      // The import run (UI-SPEC §16.2): the same three, then Import all. Beaver_LowPoly's copy is
      // in MyRPG (the fixture's earlier import left it there), so the engine answers the dup-guard's
      // question (`import_staged {existing: "ask"}`) and the tray asks.
      state: "staging+conflict",
      reach: async () => {
        await stageThree();
        await page.locator(q("staging.import")).click();
        await page.locator(q("staging.conflict")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // …answered Skip existing: a job, and the log's three lines — resolve, skipping 1, copying. No
      // plugin polls the gate's app, so the app copies into the fixture's project itself (Level 1,
      // UI-SPEC §16.3); the page's clock is stopped first, as the gallery stops the prototype's, so
      // the log stays at its copying line while it is measured — the done line and the picks
      // giving way wait on it. `fresh` undoes the copy. The stopped clock stays in the state's own
      // browser context (`clock`, `ownPage`), so nothing after it runs on a fake clock.
      state: "staging+running",
      clock: true,
      reach: async () => {
        await stageThree();
        await page.locator(q("staging.import")).click();
        // Stopped, not merely faked: install() alone lets the page's time run on.
        await page.clock.install();
        await page.clock.pauseAt(Date.now() + 1000);
        await page.locator(q("staging.skip")).click();
        await page.locator(q("staging.log")).waitFor({ timeout: 4000 });
        const lines = await page.locator(`${q("staging.log")} > div`).allTextContents();
        if (lines.length !== 3 || !lines[1].startsWith("⟡ skipping 1 ") || !lines[2].startsWith("⟡ copying → ")) throw new Error(`the run's log reads ${JSON.stringify(lines)}`);
        await page.mouse.move(0, 0);
        await page.waitForTimeout(300); // each line rises in over 200 ms
      },
    },
    // ---- the screens after the Library (plan P7 Screens A) ----
    {
      // As the prototype reaches it: the duplicate (Rock_Mossy_L) is removed, then the Trash opened.
      state: "trash",
      reach: async () => {
        await removeFromLibrary("Rock_Mossy_L");
        await goTo("Trash");
        await page.locator(q("trash.row")).waitFor({ timeout: 4000 });
      },
    },
    { state: "trash+empty", reach: () => goTo("Trash") },
    {
      // An asset inside a package has no file of its own to delete: on the fixture that is every
      // one of the 19 (WHY.inPack), so the same removal reaches the drawn row — Restore, then the reason.
      state: "trash+packed",
      reach: async () => {
        await removeFromLibrary("Rock_Mossy_L");
        await goTo("Trash");
        await page.locator(q("trash.nodelete")).waitFor({ timeout: 4000 });
      },
    },
    {
      // A collection's ✕ asks first: the drawn confirm, Cancel focused (designs 2 §11).
      state: "collections+ask",
      reach: async () => {
        await goTo("Collections");
        await page.locator('[data-screen="collections"] article').first().getByRole("button", { name: /^Delete / }).click();
        await page.locator(q("confirm")).waitFor({ timeout: 4000 });
        await page.waitForTimeout(250); // the panel's rise
        await page.mouse.move(0, 0);
      },
    },
    {
      // A taken name typed in the head and + Create pressed: the engine refuses it (409), said under the field.
      state: "collections+refused",
      reach: async () => {
        await goTo("Collections");
        expected.push("/v1/collections"); // the 409 is the engine's refusal of a taken name
        await page.locator(q("collections.name")).fill("forest ambience");
        await page.locator(q("collections.create")).click();
        await page.locator(q("collections.name.why")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // A card's name pressed: the field in its place, focused (designs 2 §20); nothing is written.
      state: "collections+rename",
      reach: async () => {
        await goTo("Collections");
        await page.locator('[data-screen="collections"] article').first().locator('button[title="Rename (F2)"]').click();
        await page.locator(`${q("collections.rename")}:focus`).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // …and a trait's ✕.
      state: "traits+ask",
      reach: async () => {
        await goTo("Traits");
        await page.locator('[data-screen="traits"] article').first().getByRole("button", { name: /^Remove the trait / }).click();
        await page.locator(q("confirm")).waitFor({ timeout: 4000 });
        await page.waitForTimeout(250);
        await page.mouse.move(0, 0);
      },
    },
    {
      // The prototype's three: starred from their cards in the Library, then the screen.
      state: "favorites",
      reach: async () => {
        for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]) await star(name);
        await goTo("Favorites");
        await page.locator(`[data-screen="favorites"] [role="gridcell"]`).nth(2).waitFor({ timeout: 4000 });
      },
    },
    { state: "favorites+empty", reach: () => goTo("Favorites") },
    {
      // The active-filter bar's other chips (designs 3 §5): footstep_grass_03 starred, then ♪ Sounds,
      // the Identified facet and ★ Favorites — one asset left, under a type's, a status's and the star's chip.
      state: "library+constrained",
      reach: async () => {
        await star("footstep_grass_03");
        await page.getByRole("tab", { name: "Sounds" }).click();
        await page.locator(q("sidebar")).getByRole("button", { name: /^Identified/ }).click();
        await page.locator(q("library.favorites")).click();
        await until("one starred, identified sound", (s) => document.querySelector(s)?.textContent?.startsWith("1 asset"), q("library.toolbar.count"));
        await page.mouse.move(0, 0);
      },
    },
    {
      // Packages' Browse → on Forest Pack: the Library on that pack, its chip in the bar.
      state: "library+pack",
      reach: async () => {
        await goTo("Packages");
        await page.getByRole("button", { name: "Browse Forest Pack" }).click();
        await until("Forest Pack's three", (s) => document.querySelector(s)?.textContent?.startsWith("3 assets"), q("library.toolbar.count"));
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "identify",
      reach: async () => {
        await goTo("Identify");
        await page.locator('[data-screen="identify"] [role="gridcell"]').nth(4).waitFor({ timeout: 4000 });
        await page.locator("[data-identify-where]").waitFor({ timeout: 4000 });
      },
    },
    // ---- Compare beyond the Library (plan 2026-11-30-v2-designs-10 §1): the Library's pane on
    // Favorites and on Identify, picked as the prototype picks them. ----
    {
      state: "favorites+compare",
      reach: async () => {
        for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]) await star(name);
        await goTo("Favorites");
        await page.locator('[data-screen="favorites"] [role="gridcell"]').nth(2).waitFor({ timeout: 4000 });
        for (const name of ["Beaver_LowPoly", "Rock_Mossy_03"]) await pick(card(name));
        await page.locator(q("compare.keep")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "identify+compare",
      reach: async () => {
        await goTo("Identify");
        await page.locator('[data-screen="identify"] [role="gridcell"]').nth(4).waitFor({ timeout: 4000 });
        // The prototype's three, by name: two models and a picture (the fixture lists the backlog in
        // its own order, a sound first).
        for (const name of ["SM_Asset_0117", "mesh_export_final2", "tex_0042"]) await pick(card(name));
        await page.locator("[data-bulk-compare]").click();
        await page.locator(q("compare.keep")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    // (quicklook+archive — a pack's archive gone, Retarget… in Quick Look, designs 10 §3 — is the
    // gallery's alone: every archive the fixture lists is on disk (WHY.archives). Vitest's App test
    // and the engine's tests_unreachable drive it.)
    // ---- a failed stage (designs 2 §15; plan 2026-11-25-v2-conform-5 §5): the fixture records one —
    // SM_Asset_0117's Visual search — so Identify's band, that asset's inspector and ⚑'s chip are
    // reached as they are. `identify+paused` is the gallery's: a pass over the fixture's five ends in
    // a fraction of a second with no model in the gate's profile, before Pause could reach it. ----
    {
      state: "identify+failed",
      reach: async () => {
        await goTo("Identify");
        await page.locator(q("identify.failed.retry")).waitFor({ timeout: 4000 });
      },
    },
    {
      state: "library+inspector+failed",
      reach: async () => {
        const cell = card("SM_Asset_0117");
        await cell.scrollIntoViewIfNeeded();
        await cell.locator(".open").click();
        await page.locator(q("inspector.problems")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "library+filters+failed",
      reach: async () => {
        await page.locator(q("library.filters")).click();
        await page.locator(q("filters")).getByRole("button", { name: "! stage failed" }).click();
        await page.locator(q("filters.failed.on")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "stats",
      reach: async () => {
        await goTo("Stats");
        await page.locator(q("stats.insight")).waitFor({ timeout: 4000 });
      },
    },
    {
      // ◉ Tag Graph (designs 2 §19): the canvas, its zoom, the legend and the label.
      state: "stats+graph",
      reach: async () => {
        await goTo("Stats");
        await page.locator("[data-stats-view]").getByRole("button", { name: /Tag Graph/ }).click();
        await page.locator(q("graph.label")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "collections",
      reach: async () => {
        await goTo("Collections");
        await page.locator(q("collection.second")).waitFor({ timeout: 4000 });
      },
    },
    // ---- the last screens (plan P7 Screens B) ----
    {
      state: "packages",
      reach: async () => {
        await goTo("Packages");
        await page.locator(q("packages.pack.browse")).waitFor({ timeout: 4000 });
      },
    },
    {
      // Forest Pack's ◉ Stats (designs 2 §17; plan 2026-11-25-v2-conform-6 §1): the modal, read
      // whole — its tags, heaviest assets and folders answered — with the switches as a new profile has them.
      state: "packstats",
      reach: async () => {
        await goTo("Packages");
        await page.getByRole("button", { name: "Stats of Forest Pack" }).click();
        await page.locator("[data-pack-tree]").waitFor({ timeout: 4000 });
        await page.locator("[data-pack-heaviest]").waitFor({ timeout: 4000 });
        await page.locator("[data-pack-tags]").waitFor({ timeout: 4000 });
        await page.waitForTimeout(200); // the panel's rise
        await page.mouse.move(0, 0);
      },
    },
    {
      // As a person gets there: two packs added to the library from Packages' ◉ Stats, then the
      // screen. A pack of models and one of sounds, as the prototype's two cards are.
      state: "unity",
      reach: async () => {
        for (const name of ["Forest Pack", "RPG SFX"]) await addToLibrary(name);
        await goTo("Unity Assets", "unity");
        await page.locator(q("unity.card.second")).waitFor({ timeout: 4000 });
      },
    },
    {
      // The ASSET STORE CACHE card under the pack cards (designs 2 §18), as Unity Assets opens.
      state: "unity+cache",
      reach: async () => {
        for (const name of ["Forest Pack", "RPG SFX"]) await addToLibrary(name);
        await goTo("Unity Assets", "unity");
        await page.locator(q("unity.cache")).waitFor({ timeout: 4000 });
        await page.locator('[data-unity-cache] [aria-busy], [data-unity-cache] [role="status"]').first().waitFor({ state: "detached", timeout: 4000 }).catch(() => {});
      },
    },
    {
      // The prototype teaches hero-prop and loopable; the fixture's three start paused, so they are
      // taught first by their own toggles, as a person would.
      state: "traits",
      reach: async () => {
        await goTo("Traits");
        for (const name of ["hero-prop", "loopable"]) {
          await afterFeedOf(() => page.getByRole("button", { name: `Teach the identifier ${name}` }).click());
          await page.locator(`[data-screen="traits"] article[aria-label="${name}"]`).getByText("✦ teaching identifier").waitFor({ timeout: 4000 });
        }
        await page.locator(q("traits.promote.tag")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    // ---- Traits' Mapping tab (designs 2 §14; plan 2026-11-25-v2-conform-5 §4), on the prototype's
    // mapping library written through the engine; then its Rock chosen ----
    { state: "traits+mapping", reach: () => openMapping() },
    {
      state: "traits+mapping+rules",
      reach: async () => {
        await openMapping();
        await page.locator('[data-mapping] [data-category="Environment/Rock"]').getByRole("button", { name: "Rock", exact: true }).click();
        await page.locator(q("mapping.rule")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "settings",
      reach: async () => {
        await goTo("Settings");
        await page.locator(q("settings.source.switch")).waitFor({ timeout: 4000 });
        await page.locator(q("settings.card.second")).waitFor({ timeout: 4000 });
      },
    },
    // MODEL CONTEXT PROTOCOL switched on: the real lodestash-mcp, listening — on a free loopback
    // port, never 4319, which may be the owner's own server.
    {
      state: "settings+mcp",
      reach: async () => {
        const port = await freePort();
        const { api_key_configured: _read, ...write } = await api("GET", "/v1/settings");
        await api("PUT", "/v1/settings", { ...write, mcp_http_enabled: true, mcp_http_port: port });
        await goTo("Settings");
        await page.locator('[data-mcp-state="listening"]').waitFor({ timeout: 10_000 });
        await page.mouse.move(0, 0);
      },
    },
    // MODEL CONTEXT PROTOCOL's lower half (plan 2026-11-23-v2-conform-2 §1) on the gate's upgraded
    // profile: Review → pressed; the master switch off; then ☁ Remote — last, since marking the
    // destination answers the carried-over notice for good.
    {
      state: "settings+mcp+review",
      reach: async () => {
        await goTo("Settings");
        const notice = page.locator("[data-mcp-carried]");
        await notice.getByRole("button", { name: "Review →" }).click();
        await page.locator('[data-anchor="settings.mcp.dest.field"]:focus').waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0); // off Review →, which a pointer over it would brighten
      },
    },
    {
      state: "settings+mcp+nobytes",
      reach: async () => {
        await goTo("Settings");
        await page.locator("[data-mcp-bytes]").click();
        await page.locator('[data-mcp-bytes][aria-checked="false"]').waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "settings+mcp+remote",
      reach: async () => {
        await goTo("Settings");
        await page.locator("[data-mcp-where]").getByRole("button", { name: "☁ Remote" }).click();
        await page.locator("[data-mcp-audio]:disabled").waitFor({ timeout: 4000 });
        await page.locator("[data-mcp-carried]").waitFor({ state: "detached", timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // A second destination (designs 3 §6; ADR-0032's list): + Add destination — each then has Remove.
      // `fresh` takes the profile back to its one destination.
      state: "settings+mcp+two",
      reach: async () => {
        await goTo("Settings");
        await page.locator("[data-mcp-add-destination]").click();
        await page.locator("[data-mcp-destination]").nth(1).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // ALLOWED ACTIONS' Read-only (R14): every tool whose catalog effect is not a read goes off in
      // one write; the preset is then inert. `fresh` switches every tool on again.
      state: "settings+mcp+readonly",
      reach: async () => {
        await goTo("Settings");
        await page.locator("[data-mcp-readonly]").click();
        await page.locator('[data-mcp-readonly][aria-disabled="true"]').waitFor({ timeout: 4000 });
        await page.locator(q("settings.mcp.tools.label")).scrollIntoViewIfNeeded();
        await page.mouse.move(0, 0);
      },
    },
    {
      // The destination given its own token (R14, ADR-0044): + Own token, then dots until Show.
      // `fresh` takes it away again.
      state: "settings+mcp+token",
      reach: async () => {
        await goTo("Settings");
        await page.locator("[data-mcp-token-create]").first().click();
        await page.locator(q("settings.mcp.dest.token.value")).waitFor({ timeout: 4000 });
        await page.locator(q("settings.mcp.dest.token")).scrollIntoViewIfNeeded();
        await page.mouse.move(0, 0);
      },
    },
    // ---- Settings as built (designs 2 §16; plan 2026-11-25-v2-conform-6 §2): CLOUD TAGGING as a new
    // profile has it, then switched on and Test answered by the gate's loopback stand-in; STORAGE's
    // two cards; an agent's request waiting, under an export it ran and the fixture's imports ----
    {
      state: "settings+cloud",
      reach: async () => {
        await goTo("Settings");
        await page.locator(q("cloud.field")).scrollIntoViewIfNeeded();
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "settings+cloud+tested",
      reach: async () => {
        const stub = await localTagger();
        try {
          const { api_key_configured: _read, agent_bytes_released: _released, ...write } = await api("GET", "/v1/settings");
          await api("PUT", "/v1/settings", { ...write, api_tagging_enabled: true, api_base_url: `${stub.url}/v1`, api_model: "gate-vision", api_key: "gate-key" });
          await goTo("Settings");
          await page.locator(q("cloud.test")).click();
          await page.locator('[data-tagger="ok"]').waitFor({ timeout: 8000 });
          if (stub.asked !== 1) throw new Error(`the loopback endpoint was asked ${stub.asked} times, not once`);
          await page.locator(`${q("cloud.switch")}[aria-checked="true"]`).waitFor({ timeout: 4000 });
          await page.locator(q("cloud.answer")).scrollIntoViewIfNeeded();
          await page.mouse.move(0, 0);
          await page.waitForTimeout(300); // the switch's track eases to gold
        } finally {
          await stub.close();
        }
      },
    },
    {
      // STORAGE's two cards (UI-SPEC §11.6; designs 4), scrolled as the contract's step scrolls:
      // PREVIEW CACHE's heading to the top, so both heads and the second card's start have positions.
      state: "settings+storage",
      reach: async () => {
        await goTo("Settings");
        await page.locator(q("storage.rows")).waitFor({ timeout: 8000 });
        // As the contract's step scrolls; only the column moves (main has no scroll range: designs 5 §2).
        await page.locator(q("storage.cache.heading")).evaluate((h) => h.scrollIntoView({ block: "start" }));
        await page.mouse.move(0, 0);
        await page.waitForTimeout(300); // the contract's step settles as long
      },
    },
    {
      // ABOUT (UI-SPEC §11.8; release review M9): the last card on the gate's own profile — its
      // folders are the sandbox's, its log folder the profile's `config/logs` — scrolled to its
      // heading as the contract's step scrolls.
      state: "settings+about",
      reach: async () => {
        await goTo("Settings");
        await page.locator(q("about.version")).waitFor({ timeout: 8000 });
        await page.locator(q("about.heading")).evaluate((h) => h.scrollIntoView({ block: "start" }));
        await page.mouse.move(0, 0);
        await settled();
      },
    },
    {
      // As an agent asks: MODEL CONTEXT PROTOCOL on (a free loopback port), then export_asset twice
      // into the gate's own folder — the first approved by the person (a run to list), the second
      // left waiting (the request).
      state: "settings+requests",
      reach: async () => {
        const port = await freePort();
        const { api_key_configured: _read, agent_bytes_released: _released, ...write } = await api("GET", "/v1/settings");
        await api("PUT", "/v1/settings", { ...write, mcp_http_enabled: true, mcp_http_port: port });
        for (let i = 0; (await api("GET", "/v1/settings/mcp")).state !== "listening"; i++) {
          if (i > 100) throw new Error("the MCP server never listened");
          await new Promise((r) => setTimeout(r, 100));
        }
        const { token } = await api("POST", "/v1/settings/mcp/token");
        const endpoint = `http://127.0.0.1:${port}/mcp`;
        const asset = (await api("GET", "/v1/library/assets?limit=1")).assets[0];
        const dest = path.join(sandbox, "agent-exports");
        const ask = async () => {
          const r = await mcpTool(endpoint, token, "export_asset", { asset_ids: [asset.id], dest_path: dest });
          const id = r.answer?.job_id;
          if (r.status !== 200 || r.error || !id) throw new Error(`export_asset answered ${r.status}: ${JSON.stringify(r.answer)}`);
          return id;
        };
        await api("POST", `/v1/jobs/${await ask()}/approve`, {});
        for (let i = 0; (await api("GET", "/v1/history/exports")).batches.length === 0; i++) {
          if (i > 100) throw new Error("the approved export never ran");
          await new Promise((r) => setTimeout(r, 100));
        }
        const waiting = await ask();
        // The request opens the approval prompt by itself (R9); Later leaves it waiting here.
        await page.locator(`[data-approval="${waiting}"]`).waitFor({ timeout: 6000 });
        await page.locator(q("approval.later")).click({ timeout: 4000 });
        await page.locator(q("approval")).waitFor({ state: "detached", timeout: 4000 });
        await goTo("Settings");
        await page.locator(q("requests.row")).waitFor({ timeout: 4000 });
        await page.locator(q("runs.export")).waitFor({ timeout: 4000 });
        await page.locator(q("runs")).scrollIntoViewIfNeeded();
        await page.mouse.move(0, 0);
      },
    },
    // ---- an agent's request (R9; plan 2026-12-01-r9-approvals): a real write_tags through the
    // app's MCP server, as the prototype's sample is — the producer's rock and pebble on
    // Rock_Mossy_03 approved first, then rock, boulder and moss replacing them with a caption, and
    // style:low poly added to Beaver_LowPoly. The prompt opens by itself on the second; after
    // Later it waits in the jobs dock with Review…. ----
    {
      state: "approval",
      reach: async () => {
        await agentWrites();
        await page.locator(`${q("approval")} [data-approval-asset]`).first().waitFor({ timeout: 6000 });
        await page.mouse.move(0, 0);
        await settled();
      },
    },
    {
      state: "jobs+waiting",
      reach: async () => {
        await agentWrites();
        await page.locator(q("approval.later")).click({ timeout: 6000 });
        await page.locator(q("jobs.review")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
        await settled();
      },
    },
    // ---- the pager (designs 2 §21; plan 2026-11-25-v2-conform-6 §3): the fixture's 19 at 10 a
    // page — two pages, the count exact — on its first page, then on its last ----
    {
      state: "library+paged+exact",
      reach: async () => {
        await pagedBy(10);
        await until("Page 1 / 2", () => document.querySelector("[data-pager-page]")?.textContent?.trim() === "Page 1 / 2");
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "library+paged+last",
      reach: async () => {
        await pagedBy(10);
        await page.locator("[data-pager-next]").click();
        await until("Page 2 / 2, Next at its end", () => document.querySelector("[data-pager-page]")?.textContent?.trim() === "Page 2 / 2" && document.querySelector("[data-pager-next]")?.disabled === true);
        await page.mouse.move(0, 0);
      },
    },
    // ---- the command palette (plan 2026-11-23-v2-conform-2 §2), over the Library ----
    { state: "palette", reach: () => openPalette("") },
    { state: "palette+query", reach: () => openPalette("rock", () => page.locator('[data-palette] [data-command^="asset:"]').first().waitFor({ timeout: 4000 })) },
    {
      state: "palette+refused",
      reach: () =>
        openPalette("stage", async () => {
          await page.keyboard.press("Enter");
          await page.locator('[data-anchor="palette.status.refused"]').waitFor({ timeout: 4000 });
        }),
    },
    { state: "palette+none", reach: () => openPalette("xyzzy", () => page.locator('[data-anchor="palette.none"]').waitFor({ timeout: 4000 })) },
    // ---- the Folders view (plan 2026-11-25-v2-conform-3 §1): the view toggle's third stop, then
    // the tree's Asset Store (its folders as tiles), then its RPG SFX ----
    {
      state: "library+folders",
      reach: async () => {
        await openFolders();
        await treeItem("Asset Store").click();
        await page.locator(q("folders.tile")).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      state: "library+folders+pack",
      reach: async () => {
        await openFolders();
        await treeItem("Asset Store").click();
        await page.locator(q("folders.tile")).waitFor({ timeout: 4000 });
        await treeItem("RPG SFX").click();
        await until("the breadcrumb ends at RPG SFX", () => document.querySelector("[data-folder-crumbs] [aria-current]")?.textContent?.trim() === "RPG SFX");
        await page.mouse.move(0, 0);
      },
    },
    // ---- the narrow fold (designs 2 §10; plan 2026-11-25-v2-conform-5 §1): in RPG SFX, its first two
    // cards picked — Compare's 460 px leave the view under 900 px, so the tree folds behind
    // ▤ Folders; then the toggle pressed, the keyboard on the folder shown ----
    { state: "library+folders+narrow", reach: () => narrowFolders() },
    {
      state: "library+folders+narrow+open",
      reach: async () => {
        await narrowFolders();
        await page.locator("[data-folder-tree-toggle]").click();
        await page.locator('[data-folder-tree-pane][data-open="true"] [role="treeitem"][aria-selected="true"]:focus').waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    // ---- Edit tags… and Add to collection… (§2–§3), from the entry points the prototype draws:
    // the inspector's TRAITS and COLLECTIONS headings, and the bulk bar ----
    {
      state: "tags",
      reach: async () => {
        await card("Beaver_LowPoly").locator(".open").click();
        await page.locator("[data-inspector-edit-tags]").click();
        await page.locator(q("tags.row")).waitFor({ timeout: 4000 });
        await page.locator(q("tags.offer")).waitFor({ timeout: 4000 });
      },
    },
    {
      state: "tags+set",
      reach: async () => {
        for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "Rock_Mossy_L"]) {
          const cell = card(name);
          await cell.scrollIntoViewIfNeeded();
          await pick(cell);
        }
        await page.locator("[data-bulk-edit-tags]").click();
        await page.locator(q("tags.all")).waitFor({ timeout: 4000 });
        await page.locator(q("tags.offer")).waitFor({ timeout: 4000 });
      },
    },
    {
      state: "tags+refused",
      reach: async () => {
        await card("Beaver_LowPoly").locator(".open").click();
        await page.locator("[data-inspector-edit-tags]").click();
        await page.locator(q("tags.offer")).waitFor({ timeout: 4000 });
        await page.locator("[data-tag-field]").fill("colour:red");
        await page.locator(q("tags.refusal")).waitFor({ timeout: 4000 });
      },
    },
    {
      state: "collect",
      reach: async () => {
        await card("Beaver_LowPoly").locator(".open").click();
        await page.locator("[data-inspector-collect]").click();
        await page.locator(q("collect.chip")).waitFor({ timeout: 4000 });
      },
    },
    {
      state: "collect+refused",
      reach: async () => {
        await card("Beaver_LowPoly").locator(".open").click();
        await page.locator("[data-inspector-collect]").click();
        await page.locator(q("collect.chip")).waitFor({ timeout: 4000 });
        expected.push("/v1/collections"); // the 409 is the engine's refusal of a taken name, said under the field
        await page.locator("[data-collection-field]").fill("forest ambience");
        await page.locator("[data-collection-field]").press("Enter");
        await page.locator(q("collect.refusal")).waitFor({ timeout: 4000 });
      },
    },
    // ---- Find similar (§4), from SIMILAR IN YOUR HOARD's ⌕ Find similar → ----
    {
      state: "similar",
      reach: async () => {
        await card("Beaver_LowPoly").locator(".open").click();
        await page.locator('section[aria-label="Similar in your hoard"]').getByRole("button", { name: "⌕ Find similar →" }).click();
        await page.locator(`[data-screen="similar"] ${q("card.match")}`).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // The same ranking in the ☰ list (designs 7 §3): the toggle is the Library's, so the list
      // is chosen first; Find similar keeps it.
      state: "similar+list",
      reach: async () => {
        await page.getByRole("button", { name: "List view" }).click();
        await page.locator(q("list")).waitFor({ timeout: 4000 });
        await card("Beaver_LowPoly").locator(".open").click();
        await page.locator('section[aria-label="Similar in your hoard"]').getByRole("button", { name: "⌕ Find similar →" }).click();
        await page.locator(`[data-screen="similar"] ${q("row.match")}`).waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // An asset the engine has no embedding for — whichever the fixture has (its Unidentified ones)
      // — on a profile with no model to encode it: *Find similar needs a model* (UI-SPEC §2 item 8).
      // `similar+unencoded` (*Not encoded yet*, ✦ Identify now) needs a model that could, which an
      // overridden profile never has (`models_status` answers the ONNX Runtime installed on the
      // person's own profile only): the gallery measures it.
      state: "similar+nomodel",
      reach: async () => {
        let bare = null;
        for (const a of (await api("GET", "/v1/library/assets?limit=500")).assets) {
          if (!(await api("GET", `/v1/library/similar/${a.id}`)).embedded) {
            bare = a.name;
            break;
          }
        }
        if (!bare) throw new Error("every asset of the fixture is encoded: the state cannot be reached on it");
        const cell = card(bare);
        await cell.scrollIntoViewIfNeeded();
        await cell.locator(".open").click();
        await page.locator('section[aria-label="Similar in your hoard"]').getByRole("button", { name: "⌕ Find similar →" }).click();
        try {
          await page.locator('[data-screen="similar"]').waitFor({ timeout: 4000 });
          await page.locator('[data-screen="similar"] [data-similar]').waitFor({ timeout: 4000 });
        } catch {
          const seen = await page.evaluate(() => `${document.querySelector("[data-screen]")?.getAttribute("data-screen")}: ${(document.querySelector("[data-screen]")?.innerText ?? "").replace(/\s+/g, " ").slice(0, 160)} | toasts: ${document.querySelector("[data-toasts]")?.innerText ?? ""}`);
          throw new Error(`Find similar on ${bare} (not encoded) shows — ${seen}`);
        }
        await page.locator('[data-similar="no-model"]').waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    // ---- the Library's empty states (ADR-0029; plan 2026-11-25-v2-conform-4 §4) ----
    {
      // Tags mode, a description nothing matches: the block, and ✦ Ask AI as its one action.
      state: "library+nomatch",
      reach: async () => {
        await page.locator(`${q("topbar.search")} input`).fill("mossy boulder");
        await page.locator('[data-search="tags"]').waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    {
      // AI mode with text, on a profile with no search model: it says why and asks the engine nothing.
      // `library+ai+waiting` (*Press Enter to ask AI*) needs a model that could answer, which an
      // overridden profile never has: the gallery measures it. So does `library+ai+results` (designs
      // 13): an AI ranking, and its matches, need a model to encode the text. What the real engine
      // can show here is the other half of ADR-0037 — AI mode answered by name claims no match.
      state: "library+ai+nomodel",
      reach: async () => {
        const byName = await api("GET", "/v1/library/assets?text=rock&mode=ai&limit=5");
        if (!byName.assets?.length || "matches" in byName) throw new Error(`AI mode with no model answers by name, with no matches: ${JSON.stringify(byName).slice(0, 200)}`);
        await page.locator(q("topbar.mode")).getByRole("button", { name: /AI/ }).click();
        await page.locator(`${q("topbar.search")} input`).fill("pickup sound for rocks");
        await page.locator('[data-search="ai-unavailable"]').waitFor({ timeout: 4000 });
        await page.mouse.move(0, 0);
      },
    },
    // ---- the Connect wizard (plan P7 Screens C) — step 1; step 2 starts at the folder dialog,
    // which this profile refuses (503), so `connect+confirm` is measured in the gallery only ----
    {
      state: "connect",
      reach: async () => {
        await page.locator(q("topbar.project")).click();
        await page.locator("[data-project-switcher]").getByRole("button", { name: /Connect Unity project/ }).click();
        await page.locator(q("connect.browse")).waitFor({ timeout: 4000 });
        await page.waitForTimeout(250); // the panel's rise
        await page.mouse.move(0, 0);
      },
    },
  ];

  /** The view toggle's third stop, with the tree drawn. */
  async function openFolders() {
    await page.getByRole("button", { name: "Folders view" }).click();
    await page.locator("[data-folder-tree] [role='treeitem']").nth(1).waitFor({ timeout: 4000 });
    await settled();
  }
  /** The prototype's mapping library written through the engine (`fresh` takes it away again); then Traits → ⇢ Mapping. */
  async function openMapping() {
    const [main, other] = MAPPING_SAMPLE.libraries;
    await api("POST", "/v1/taxonomies", { name: main, activate: true });
    await api("POST", "/v1/taxonomies", { name: other, activate: false });
    const id = (await api("GET", "/v1/taxonomies")).taxonomies.find((t) => t.name === main).id;
    const ids = new Map();
    for (const [label, parent] of MAPPING_SAMPLE.categories) {
      await api("POST", `/v1/taxonomies/${id}/categories`, { label, parent_id: parent ? ids.get(parent) : null });
      for (const c of (await api("GET", `/v1/taxonomies/${id}`)).categories) ids.set(c.path, c.id);
    }
    for (const [path, match_type, pattern, priority] of MAPPING_SAMPLE.rules) await api("POST", `/v1/taxonomies/${id}/rules`, { category_id: ids.get(path), match_type, pattern, priority });
    await goTo("Traits");
    await page.locator("[data-traits-tabs]").getByRole("button", { name: /Mapping/ }).click();
    await page.locator(q("mapping.category.child")).waitFor({ timeout: 4000 });
    await page.mouse.move(0, 0);
  }

  /** The Folders view in RPG SFX with its first two cards picked: Compare narrows the view, the tree folds. */
  async function narrowFolders() {
    await openFolders();
    await treeItem("Asset Store").click();
    await page.locator(q("folders.tile")).waitFor({ timeout: 4000 });
    await treeItem("RPG SFX").click();
    await until("the breadcrumb ends at RPG SFX", () => document.querySelector("[data-folder-crumbs] [aria-current]")?.textContent?.trim() === "RPG SFX");
    // The fixture's pack keeps its sounds a folder down (REAL_DATA "library+folders+pack").
    await page.locator("[data-folder-tile]").first().click();
    await page.locator('[role="gridcell"]').nth(1).waitFor({ timeout: 4000 });
    for (const cell of (await page.locator('[role="gridcell"]').all()).slice(0, 2)) await pick(cell);
    await page.locator(q("compare")).waitFor({ timeout: 4000 });
    await page.locator("[data-folder-tree-toggle]").waitFor({ timeout: 4000 });
    await page.mouse.move(0, 0);
  }
  /** A row of the Folders tree, by the folder's name. */
  const treeItem = (name) => page.locator("[data-folder-tree] [role='treeitem']").filter({ has: page.locator(".label", { hasText: new RegExp(`^${name}$`) }) });

  /** Packages → ◉ Stats → Add to Library, for one pack; resolves once the feed has announced it. */
  async function addToLibrary(name) {
    await goTo("Packages");
    await page.getByRole("button", { name: `Stats of ${name}` }).click();
    const toggle = page.getByRole("dialog").getByRole("switch", { name: "Add to Library" });
    await afterFeedOf(() => toggle.click());
    await page.keyboard.press("Escape");
    await page.getByRole("dialog").waitFor({ state: "detached", timeout: 4000 });
  }

  /**
   * The Library past one page (designs 2 §21): the fixture's 19 at `size` a page. The pager is drawn
   * only past one page, so the size is set where it is kept — the engine's view preferences — and
   * the window reloaded, as a person's stored choice would open it.
   */
  async function pagedBy(size) {
    await api("PUT", "/v1/ui-prefs", { ...DEFAULT_PREFS, page_size: size });
    await page.goto(`${origin}/`, { waitUntil: "load" });
    await page.locator("[data-pager-page]").waitFor({ timeout: 6000 });
    await settled();
  }

  /** Ctrl+K over the Library, `typed` into its field, then `then` — the palette as a person opens it. */
  async function openPalette(typed, then) {
    await page.locator(`${q("topbar.search")} input`).focus();
    await page.keyboard.press("Control+k");
    await page.locator("[data-palette]").waitFor({ timeout: 4000 });
    if (typed) await page.locator("[data-palette]").getByRole("combobox").fill(typed);
    await then?.();
    await page.waitForTimeout(200); // the panel's rise
    await page.mouse.move(0, 0);
  }

  /** `afterFeed`, for the states (it is declared with the behaviours, below). */
  async function afterFeedOf(act) {
    const before = feed.gen;
    await act();
    return announced(before);
  }

  /** The feed's next catalog generation after `before` — or a failure that says the write was not announced. */
  function announced(before) {
    return Promise.race([feed.past(before), new Promise((_, reject) => setTimeout(() => reject(new Error(`no change event announced a catalog generation past ${before} within 6 s`)), 6000))]);
  }

  /** ★ on a card, pressed; resolves once the change feed has announced it. */
  async function star(name, label = "Add to Favorites") {
    const cell = card(name);
    await cell.scrollIntoViewIfNeeded();
    await cell.hover();
    const before = feed.gen;
    await cell.getByRole("button", { name: label }).click();
    await feed.past(before);
  }

  /** A sidebar destination, pressed. */
  /**
   * As an agent writes tags (R9): the person sets the agent producer and switches the MCP server on
   * (a free loopback port); the vocabulary is `open` while the agent asks, so the sample's words
   * are admitted, and put back after. The first write is approved through the person's own
   * `approve_job`; the second is left waiting — what the approval states measure.
   */
  async function agentWrites() {
    const port = await freePort();
    const before = await api("GET", "/v1/settings");
    const { api_key_configured: _read, agent_bytes_released: _released, ...write } = before;
    await api("PUT", "/v1/settings", { ...write, mcp_http_enabled: true, mcp_http_port: port, agent_producer_id: "codex@gate", mcp_vocabulary_policy: "open" });
    for (let i = 0; (await api("GET", "/v1/settings/mcp")).state !== "listening"; i++) {
      if (i > 100) throw new Error("the MCP server never listened");
      await new Promise((r) => setTimeout(r, 100));
    }
    const { token } = await api("POST", "/v1/settings/mcp/token");
    const endpoint = `http://127.0.0.1:${port}/mcp`;
    const all = (await api("GET", "/v1/library/assets?limit=500")).assets;
    const id = (name) => all.find((a) => a.name === name)?.id ?? null;
    const [rock, beaver] = [id("Rock_Mossy_03"), id("Beaver_LowPoly")];
    if (rock === null || beaver === null) throw new Error("the fixture has no Rock_Mossy_03 or Beaver_LowPoly");
    const revision = async (asset) => (await api("GET", `/v1/assets/${asset}`)).annotation_revision;
    const tag = (namespace, value) => ({ namespace, value });
    const writeTags = async (request_id, assets) => {
      const r = await mcpTool(endpoint, token, "write_tags", { request_id, assets });
      const job = r.answer?.job_id;
      if (r.status !== 200 || r.error || !job) throw new Error(`write_tags answered ${r.status}: ${JSON.stringify(r.answer)}`);
      return job;
    };
    const first = await writeTags(crypto.randomUUID(), [
      { asset_id: rock, expected_revision: await revision(rock), producer_id: "codex@gate", mode: "append", tags: [tag("subject", "rock"), tag("subject", "pebble")] },
    ]);
    await api("POST", `/v1/jobs/${first}/approve`, {});
    for (let i = 0; (await api("GET", `/v1/jobs/${first}`)).state !== "done"; i++) {
      if (i > 100) throw new Error("the approved write never ran");
      await new Promise((r) => setTimeout(r, 100));
    }
    const done = await api("GET", `/v1/jobs/${first}`);
    if (typeof done.result?.operation_id === "number") agentTagOps.push(done.result.operation_id);
    await writeTags(crypto.randomUUID(), [
      { asset_id: rock, expected_revision: await revision(rock), producer_id: "codex@gate", mode: "replace_producer", tags: [tag("subject", "rock"), tag("subject", "boulder"), tag("material", "moss")], description: "A mossy boulder split down one side." },
      { asset_id: beaver, expected_revision: await revision(beaver), producer_id: "codex@gate", mode: "append", tags: [tag("style", "low poly")] },
    ]);
    const now = await api("GET", "/v1/settings");
    const { api_key_configured: _r, agent_bytes_released: _b, ...keep } = now;
    await api("PUT", "/v1/settings", { ...keep, mcp_vocabulary_policy: before.mcp_vocabulary_policy });
    // A fresh window: the approved first write is history, not news in the dock; the waiting one
    // opens the prompt by itself.
    await page.goto(`${origin}/`, { waitUntil: "load" });
  }

  async function goTo(label, screen = label.toLowerCase()) {
    await page.locator('nav[aria-label="Main"] button', { hasText: label }).click();
    await page.locator(`[data-screen="${screen}"]`).waitFor({ timeout: 4000 });
    await page.mouse.move(0, 0);
  }

  /** Remove an asset the way a person does: select its card, press Delete, answer the question. */
  async function removeFromLibrary(name) {
    await card(name).locator(".open").click();
    await page.keyboard.press("Delete");
    const dialog = page.getByRole("dialog", { name: "Remove from the library?" });
    await dialog.waitFor({ timeout: 4000 });
    const before = feed.gen;
    await dialog.getByRole("button", { name: "Remove", exact: true }).click();
    await feed.past(before);
  }

  async function quickLook(name) {
    const cell = card(name);
    await cell.scrollIntoViewIfNeeded();
    await cell.hover();
    await cell.getByRole("button", { name: "Quick Look" }).click();
    await page.locator(q("quicklook")).waitFor();
  }

  // ---- the binary itself: what a release differs in (KANBAN R12), checked on either build ----

  if (wants("binary")) {
    const binary = (name, fn, budget) => (setupError ? report.notRun(name, setupError) : report.check(name, fn, budget ? { budget } : undefined));
    const cargoVersion = /\[workspace\.package\][^[]*?\nversion\s*=\s*"([^"]+)"/.exec(fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8"))?.[1];
    const notices = path.join(path.dirname(desktopExe), "THIRD-PARTY-NOTICES.txt");

    await binary("ABOUT answers Cargo's version, the build's commit and whether the notices are beside the exe; the card says the same", async () => {
      const about = await api("GET", "/v1/about");
      if (about.version !== cargoVersion) throw new Error(`version ${about.version}, Cargo.toml says ${cargoVersion}`);
      if (!/^[0-9a-f]{7,}$/.test(about.build ?? "")) throw new Error(`build is ${JSON.stringify(about.build)}, not a commit's short hash`);
      const beside = fs.existsSync(notices);
      if (about.notices !== beside) throw new Error(`notices: the app says ${about.notices}, the file beside the exe ${beside ? "is" : "is not"} there`);
      if (APP_BIN && !beside) throw new Error(`a release has ${notices} beside it`);
      // Opening them: with the file there the app goes as far as the desktop, which an overridden
      // profile does not have (503); without it, not_found (404). Asked from here, not the page.
      const res = await fetch(`${origin}/v1/system/open-place`, { method: "POST", headers: { cookie, origin, "content-type": "application/json" }, body: JSON.stringify({ place: "notices" }) });
      if (res.status !== (beside ? 503 : 404)) throw new Error(`open_app_place notices answered ${res.status}`);
      await goTo("Settings");
      const title = (await text(q("about.version.title"))).trim();
      const line = (await text(q("about.version.line"))).trim();
      if (title !== `Lodestash ${cargoVersion}` || !line.includes(`build ${about.build}`)) throw new Error(`the card reads "${title}" / "${line}"`);
      const struck = await page.locator(q("about.notices")).getAttribute("aria-disabled");
      if ((struck === "true") === beside) throw new Error(`View third-party notices is ${struck === "true" ? "struck" : "offered"} with the notices ${beside ? "there" : "absent"}`);
      return `${title} · ${line} · notices ${beside ? "beside the exe, offered" : "absent, struck"} (open → ${res.status})`;
    });

    await binary("the app writes its log file inside the gate's profile", async () => {
      const logs = (await api("GET", "/v1/about")).folders.find((f) => f.place === "logs");
      if (!logs?.path || !inside(sandbox, logs.path)) throw new Error(`the log folder is ${logs?.path}, not inside ${sandbox}`);
      const files = fs.existsSync(logs.path) ? fs.readdirSync(logs.path).filter((f) => /^lodestash-app\..+\.log$/.test(f)) : [];
      if (!files.length) throw new Error(`no lodestash-app.<date>.log in ${logs.path}`);
      return `${path.relative(sandbox, logs.path)}: ${files.join(", ")}`;
    });

    if (APP_BIN) {
      await binary("the release exe is a windowed program (no console); lodestash-mcp a console one (stdio)", async () => {
        if (process.platform !== "win32") return "not Windows: no PE subsystem to read";
        const app = peSubsystem(desktopExe);
        const mcp = peSubsystem(mcpExe);
        if (app !== 2) throw new Error(`lodestash-desktop's subsystem is ${app}, not 2 (windows)`);
        if (mcp !== 3) throw new Error(`lodestash-mcp's subsystem is ${mcp}, not 3 (console)`);
        return "lodestash-desktop: windows (2) · lodestash-mcp: console (3)";
      });

      await binary("the UI is the one compiled into the release: no LODESTASH_WEB_DIST, and / serves it", async () => {
        if (env.LODESTASH_WEB_DIST !== undefined) throw new Error(`LODESTASH_WEB_DIST is set (${env.LODESTASH_WEB_DIST})`);
        const res = await fetch(`${origin}/`);
        const html = await res.text();
        const script = /<script[^>]+type="module"[^>]+src="([^"]+)"/.exec(html)?.[1];
        if (res.status !== 200 || !script) throw new Error(`/ answered ${res.status} with no module script`);
        const js = await fetch(new URL(script, origin));
        if (js.status !== 200) throw new Error(`${script} answered ${js.status}`);
        return `/ → ${script} (${(await js.arrayBuffer()).byteLength} bytes)`;
      });

      // The release carries the app only (KANBAN R25): `web/dist` also holds the specimen gallery
      // and a source map beside every script, and neither is compiled in (`lodestash-api`'s
      // `embed.rs`). A name with an extension and no file is a 404, never the index page.
      await binary("the release serves neither the specimen gallery nor a source map", async () => {
        const html = await (await fetch(`${origin}/`)).text();
        const script = /<script[^>]+type="module"[^>]+src="([^"]+)"/.exec(html)?.[1];
        if (!script) throw new Error("/ has no module script to look for a map beside");
        const tried = [];
        for (const name of ["/gallery.html", `${new URL(script, origin).pathname}.map`]) {
          const res = await fetch(`${origin}${name}`);
          await res.arrayBuffer();
          if (res.status !== 404) throw new Error(`${name} answered ${res.status}, not 404`);
          tried.push(`${name} 404`);
        }
        return tried.join(" · ");
      });
    }

    await binary(
      "lodestash-mcp beside the app, over stdio on the gate's profile: initialize, tools/list, get_server_info and search_assets answer from this app",
      async () => {
        const mcpEnv = { ...env, LODESTASH_APP: desktopExe };
        for (const key of ["LODESTASH_CATALOG", "LODESTASH_CONFIG_DIR", "LODESTASH_CACHE_DIR", "LODESTASH_ENGINE_JSON"]) {
          if (!mcpEnv[key] || !inside(sandbox, mcpEnv[key])) throw new Error(`${key} (${mcpEnv[key]}) is not inside the gate's temp directory — refusing to start lodestash-mcp`);
        }
        const mcp = mcpStdio(mcpExe, mcpEnv);
        try {
          const init = await mcp.request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "lodestash app gate", version: "0" } });
          const server = init.result?.serverInfo;
          if (!init.result?.protocolVersion || !server) throw new Error(`initialize answered ${JSON.stringify(init).slice(0, 200)}`);
          mcp.notify("notifications/initialized");
          const tools = (await mcp.request("tools/list")).result?.tools ?? [];
          for (const want of ["get_server_info", "search_assets"]) if (!tools.some((t) => t.name === want)) throw new Error(`tools/list has no ${want} (${tools.length} tools)`);
          const call = async (name, args) => {
            const r = (await mcp.request("tools/call", { name, arguments: args })).result;
            if (!r || r.isError) throw new Error(`${name} answered ${JSON.stringify(r).slice(0, 200)}`);
            return r.structuredContent;
          };
          const info = await call("get_server_info", {});
          if (info.app !== cargoVersion) throw new Error(`get_server_info: the app is ${info.app}`);
          if (info.mcp?.transport !== "stdio") throw new Error(`get_server_info: transport ${info.mcp?.transport}`);
          const found = (await call("search_assets", { query: "beaver" })).results ?? [];
          if (!found.some((a) => /beaver/i.test(a.name))) throw new Error(`search_assets "beaver" found ${JSON.stringify(found.map((a) => a.name))}`);
          const code = await Promise.race([mcp.close(), new Promise((r) => setTimeout(() => r("still running"), 3000))]);
          if (code !== 0) throw new Error(`lodestash-mcp did not exit 0 within 3 s of stdin closing: ${code}`);
          // Its log file is the profile's too, beside the app's (the desktop README's "Logs").
          const logs = path.join(mcpEnv.LODESTASH_CONFIG_DIR, "logs");
          const own = fs.existsSync(logs) ? fs.readdirSync(logs).filter((f) => /^lodestash-mcp\..+\.log$/.test(f)) : [];
          if (!own.length) throw new Error(`no lodestash-mcp.<date>.log in ${logs}`);
          return `${server.name} ${server.version}, protocol ${init.result.protocolVersion} · ${tools.length} tools · app ${info.app} over ${info.mcp.transport} · search_assets "beaver" → ${found.map((a) => a.name).join(", ")} · exit 0 · ${own.join(", ")} in the profile`;
        } catch (e) {
          mcp.kill();
          throw new Error(`${e.message} — stderr: ${mcp.stderr().trim().split("\n").slice(-2).join(" | ")}`);
        }
      },
      15_000, // a process start, four exchanges with the app, and the exit
    );
  }

  const tally = [];
  /** States whose main holds wider content than its box, and how many were looked at. */
  const spills = [];
  let swept = 0;
  // A state can be named on its own in LS_APP_ONLY (`library+nomatch`), as `states` names them all.
  for (const { state, reach, clock } of wants("states") ? STATES : STATES.filter((s) => ONLY.includes(s.state))) {
    const anchors = Object.keys(ANCHORS[state]);
    const real = REAL_DATA[state] ?? {};
    if (setupError) {
      for (const n of anchors) report.notRun(`${state}: ${n}`, setupError);
      tally.push({ state, passed: 0, of: anchors.length });
      continue;
    }
    errors.length = 0;
    let own = null;
    try {
      const reached = await report.check(`${state}: the app reaches the state on real data, cleanly`, async () => {
        if (clock) own = await ownPage();
        await fresh();
        await reach();
        await settled();
        if (errors.length) throw new Error([...new Set(errors)].join("; "));
        if (SHOTS.includes(state)) {
          const file = path.join(ROOT, "test-reports", "screens", `${state.replace("+", "-")}.png`);
          fs.mkdirSync(path.dirname(file), { recursive: true });
          await page.screenshot({ path: file });
          return path.relative(ROOT, file);
        }
      }, { budget: 15_000 }); // a page load, a handful of clicks and each write's change event
      tally.push({ state, passed: await measureAnchors(state, reached.ok), of: anchors.length });
      // Designs 6 §3: what spills sideways out of the shell's main (`overflow: hidden`) is cut off unseen.
      if (reached.ok) {
        const spill = await page.evaluate(() => {
          const main = document.querySelector("main");
          return main && main.scrollWidth > main.clientWidth ? `${main.scrollWidth} px in ${main.clientWidth}` : null;
        });
        if (spill) spills.push(`${state}: ${spill}`);
        swept++;
      }
    } finally {
      await own?.close();
    }
  }
  if (wants("states") || STATES.some((s) => ONLY.includes(s.state))) {
    if (setupError) report.notRun("no state's main holds content wider than its box, on real data", setupError);
    else
      await report.check("no state's main holds content wider than its box, on real data", async () => {
        if (spills.length) throw new Error(spills.join("; "));
        return `${swept} states swept`;
      });
  }

  /** Every anchor of `state` on the page as it is now, against the contract; how many matched. */
  async function measureAnchors(state, reached) {
    const real = REAL_DATA[state] ?? {};
    let passed = 0;
    for (const name of Object.keys(ANCHORS[state])) {
      if (!reached) {
        report.notRun(`${state}: ${name}`, "the state was not reached");
        continue;
      }
      const r = await report.check(`${state}: ${name}`, async () => {
        const entry = real[name];
        const m = await page.evaluate(measureInPage, { anchor: name });
        if (entry?.absent) {
          if (m.ok) throw new Error(`REAL_DATA says this is not drawn on real data, but it is — remove the entry (${entry.why})`);
          return `not drawn on real data: ${entry.why}`;
        }
        if (!m.ok) throw new Error(`missing — ${m.reason}`);
        const expectedBox = contract.states[state].anchors[name];
        const groups = ANCHORS[state][name].compare;
        const design = exemptionsFor(deviations, state, name);
        const diffs = compare(expectedBox, m, groups, { ignore: [...design, ...(entry?.ignore ?? [])] });
        if (diffs.length) throw new Error(describe(diffs));
        if (entry) {
          // The exemption must be what makes it pass: every property it names really differs.
          const without = compare(expectedBox, m, groups, { ignore: [...design] }).map((d) => d.property);
          const idle = entry.ignore.filter((p) => !without.includes(p));
          if (idle.length) throw new Error(`REAL_DATA exempts ${idle.join(", ")}, which match — remove them`);
          return `real data differs in ${entry.ignore.join(", ")}: ${entry.why}`;
        }
        return design.size ? `exempt by DEVIATIONS: ${[...design].join(", ")}` : "";
      });
      if (r.ok) passed++;
    }
    return passed;
  }

  /**
   * A third app on a **first run** (`fixture-catalog --empty`: no library, the panel on, a folder
   * of two files beside it to add). While `fn` runs, the page, the session and the feed the
   * helpers use are this instance's; the page has loaded with the first-run panel showing.
   */
  async function onEmptyFixture(fn, tag = "") {
    const dir = path.join(sandbox, `first-run${tag}`);
    const built = JSON.parse((await run(bin("fixture-catalog"), [dir, "--empty"])).trim().split("\n").at(-1));
    if (!built.first_library || !inside(dir, built.first_library)) throw new Error(`fixture-catalog --empty printed no folder inside its directory (${built.first_library})`);
    const env3 = fixtureEnv(built, dir, UI);
    for (const key of ["LODESTASH_CATALOG", "LODESTASH_CONFIG_DIR", "LODESTASH_CACHE_DIR", "LODESTASH_ENGINE_JSON", "SIGLIP_VISION", "SIGLIP_TEXT", "SIGLIP_TOKENIZER"]) {
      if (!env3[key] || !inside(dir, env3[key])) throw new Error(`${key} (${env3[key]}) is not inside the first-run fixture's temp directory — refusing to start the app`);
    }
    const third = startApp(desktopExe, env3);
    const saved = { page, origin, cookie, feed };
    const ctx = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: 1 });
    try {
      const url = await third.url;
      page = await ctx.newPage();
      page.setDefaultTimeout(6000);
      page.on("response", (r) => {
        const pathname = new URL(r.url()).pathname;
        if (DESKTOP_SEAM.test(pathname)) fenced.push({ pathname, status: r.status() });
      });
      page.on("pageerror", (e) => errors.push(e.message));
      page.on("response", (r) => r.status() >= 400 && !expected.some((part) => r.url().includes(part)) && errors.push(`${r.status()} ${new URL(r.url()).pathname}`));
      await page.goto(url, { waitUntil: "load", timeout: 20_000 });
      origin = new URL(url).origin;
      cookie = (await ctx.cookies(origin)).map((c) => `${c.name}=${c.value}`).join("; ");
      feed = await listen(origin, cookie);
      await page.locator('[data-onboarding="1"]').waitFor({ timeout: 8000 });
      await page.evaluate(() => document.fonts.ready);
      return await fn(dir, built);
    } finally {
      feed?.close();
      ({ page, origin, cookie, feed } = saved);
      await ctx.close();
      await Promise.race([third.stop(), new Promise((r) => setTimeout(r, 5000))]);
      third.kill();
    }
  }

  // ---- first-run onboarding (UI-SPEC §1), on its own fixture: the contract states, then the flow ----
  // `onboarding` is the panel as it opens; `onboarding+typed` + Add another folder… where there is no
  // folder dialog (the gate's profile), the folder typed and listed; `onboarding+done` step 2 once
  // its scan ended, appraisal started. `onboarding+done+off` is the same on a second first run, with
  // "Appraise new assets on this machine" switched off before the scan. `onboarding+scan` is the
  // gallery's alone: a real scan of the fixture's two files ends before a state could be held.
  if (wants("onboarding")) {
    const FIRST_RUN = ["onboarding", "onboarding+typed", "onboarding+done", "onboarding+done+off"];
    if (setupError) {
      for (const state of FIRST_RUN) {
        for (const n of Object.keys(ANCHORS[state])) report.notRun(`${state}: ${n}`, setupError);
        tally.push({ state, passed: 0, of: Object.keys(ANCHORS[state]).length });
      }
    } else {
      const shot = async (state) => {
        const file = path.join(ROOT, "test-reports", "screens", `${state.replace(/\+/g, "-")}.png`);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        await page.screenshot({ path: file });
        return path.relative(ROOT, file);
      };
      /** + Add another folder… (the dialog refused), the fixture's folder typed, Add folder, the field focused again. */
      const typeFolder = async (panel, first) => {
        expected.push("/v1/system/pick-folder");
        const asked = fenced.length;
        await panel.getByRole("button", { name: "+ Add another folder…" }).click();
        const field = panel.locator("[data-onboarding-path]");
        await field.waitFor({ timeout: 4000 });
        if (fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join() !== "/v1/system/pick-folder 503") throw new Error("+ Add another folder… did not ask the desktop, or was answered");
        if (!(await field.evaluate((el) => el === document.activeElement))) throw new Error("the path field did not take the focus as it opened");
        await field.fill(first);
        await panel.getByRole("button", { name: "Add folder", exact: true }).click();
        await panel.locator('[data-source^="pending:"]').waitFor({ timeout: 4000 });
        const listed = await panel.locator('[data-source^="pending:"]').getAttribute("data-source");
        if (listed !== `pending:${first}`) throw new Error(`the row is ${listed}`);
        if ((await api("GET", "/v1/sources")).sources.length) throw new Error("a folder was added before ⌕ Scan");
        if (!(await panel.getByRole("button", { name: "Add folder", exact: true }).isDisabled())) throw new Error("Add folder is not waiting on an empty field");
        await field.focus(); // as drawn: the field has the focus, empty again
        await page.mouse.move(0, 0);
        await page.waitForTimeout(400); // the row's entry animation
      };
      /** ⌕ Scan, followed to "Scan complete."; the log as read. */
      const scanToEnd = async (panel) => {
        await panel.getByRole("button", { name: "⌕ Scan 1 new source" }).click();
        const step2 = page.locator('[data-onboarding="2"]');
        await step2.waitFor({ timeout: 4000 });
        await step2.getByRole("heading", { name: "Scan complete." }).waitFor({ timeout: 12_000 });
        await page.mouse.move(0, 0);
        await page.waitForTimeout(400); // the callout's entry animation
        return (await step2.locator("[data-onboarding-log]").textContent()).trim();
      };
      /** The appraisal switch, set and read back from the engine (`update_settings` `auto_identify`). */
      const appraise = async (panel, on) => {
        const toggle = panel.getByRole("switch", { name: "Appraise new assets on this machine" });
        if ((await toggle.getAttribute("aria-checked")) !== String(on)) await toggle.click();
        await until(`the switch reads ${on}`, (want) => document.querySelector('[data-onboarding="1"] [role="switch"]')?.getAttribute("aria-checked") === want, String(on));
        for (let i = 0; i < 20 && (await api("GET", "/v1/settings")).auto_identify !== on; i++) await page.waitForTimeout(100);
        if ((await api("GET", "/v1/settings")).auto_identify !== on) throw new Error(`the switch did not write auto_identify ${on}`);
      };
      const measured = {};
      /** The folder the first-run fixture holds, as typed; its files' bytes before anything ran. */
      let first = null;
      await onEmptyFixture(async (_dir, built) => {
        first = built.first_library;
        const before = Object.fromEntries(fs.readdirSync(first).map((f) => [f, fs.readFileSync(path.join(first, f)).toString("base64")]));
        const panel = page.locator('[data-onboarding="1"]');
        errors.length = 0;
        let r = await report.check("onboarding: the app opens the panel on a first run, cleanly", async () => {
          await page.mouse.move(0, 0);
          await page.waitForTimeout(400); // the panel's rise
          if (await panel.locator("[data-onboarding-path]").count()) throw new Error("the path field is drawn before + Add another folder… was pressed");
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return shot("onboarding");
        }, { budget: 15_000 });
        measured["onboarding"] = await measureAnchors("onboarding", r.ok);

        errors.length = 0;
        r = await report.check("onboarding+typed: Appraise new assets on this machine switched on (the fixture's profile has it off); no folder dialog, so the path is typed — the field takes the focus, the folder is listed and nothing is written yet", async () => {
          await appraise(panel, true);
          await typeFolder(panel, first);
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return shot("onboarding+typed");
        }, { budget: 15_000 });
        const typed = r.ok;
        measured["onboarding+typed"] = await measureAnchors("onboarding+typed", typed);

        errors.length = 0;
        let log = "";
        r = await report.check("onboarding+done+off: with the switch off again, ⌕ Scan adds the folder (a job, followed to its end): the summary, and the callout that says Identify appraises on request", async () => {
          if (!typed) throw new Error("the folder was not typed");
          await appraise(panel, false);
          log = await scanToEnd(panel);
          if (!/✓ .*2 assets indexed/.test(log)) throw new Error(`the log reads "${log}"`);
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return shot("onboarding+done+off");
        }, { budget: 30_000 }); // a real scan of two files in a debug build
        const scanned = r.ok;
        measured["onboarding+done+off"] = await measureAnchors("onboarding+done+off", scanned);

        errors.length = 0;
        await report.check("onboarding: Open library → is the Library on the scanned folder, and the panel never opens again — the engine keeps that, and the folder's files are untouched", async () => {
          if (!scanned) throw new Error("the scan did not end");
          const step2 = page.locator('[data-onboarding="2"]');
          const sources = (await api("GET", "/v1/sources")).sources;
          if (sources.length !== 1 || path.resolve(sources[0].root_path) !== path.resolve(first)) throw new Error(`the libraries are ${JSON.stringify(sources.map((s) => s.root_path))}`);
          await step2.getByRole("button", { name: "Open library →" }).click();
          await step2.waitFor({ state: "detached", timeout: 4000 });
          await page.locator('[role="gridcell"]').first().waitFor({ timeout: 6000 });
          const drawn = (await names()).sort();
          if (drawn.length !== 2 || !/^Chime/.test(drawn[0]) || !/^Pebble/.test(drawn[1])) throw new Error(`the Library shows ${drawn}`);
          const settings = await api("GET", "/v1/settings");
          if (settings.skip_onboarding !== true) throw new Error("dismissing it did not write skip_onboarding");
          await page.reload({ waitUntil: "load" });
          await page.locator('[role="gridcell"]').first().waitFor({ timeout: 6000 });
          await page.waitForTimeout(500);
          if (await page.locator("[data-onboarding]").count()) throw new Error("the panel opened again after a reload");
          const after = Object.fromEntries(fs.readdirSync(first).map((f) => [f, fs.readFileSync(path.join(first, f)).toString("base64")]));
          if (JSON.stringify(after) !== JSON.stringify(before)) throw new Error(`the folder changed: ${Object.keys(after)}`);
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return `${log.split("\n")[0]}; Library: ${drawn.join(", ")}; skip_onboarding stored, not shown after a reload`;
        }, { budget: 30_000 }); // the Library on two files, then a reload
      }).catch((e) => {
        report.check("onboarding: the first-run app started", async () => {
          throw e;
        });
      });

      // The arcane callout: a second first run, the appraisal switch on when the scan ends.
      await onEmptyFixture(async (_dir, built) => {
        const panel = page.locator('[data-onboarding="1"]');
        errors.length = 0;
        const r = await report.check("onboarding+done: with Appraise new assets on this machine switched on — written to the engine — the scan ends on the callout that appraisal has started", async () => {
          await appraise(panel, true);
          await typeFolder(panel, built.first_library);
          await scanToEnd(panel);
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return shot("onboarding+done");
        }, { budget: 45_000 });
        measured["onboarding+done"] = await measureAnchors("onboarding+done", r.ok);
      }, "-on").catch((e) => {
        report.check("onboarding+done: the second first-run app started", async () => {
          throw e;
        });
      });
      for (const state of FIRST_RUN) tally.push({ state, passed: measured[state] ?? 0, of: Object.keys(ANCHORS[state]).length });
    }
  }

  // ---- the duplicate review (UI-SPEC §5), on its own fixture: the prototype's four groups ----
  // `fixture-catalog --duplicates` adds the other packs' copies (assets beyond the 19, so not on the
  // fixture every other state is measured on). The three states are one walk through the queue:
  // as opened; the first group kept and ↓ to the three-member one; every group decided.
  if (wants("duplicates")) {
    const DUP_STATES = ["duplicates", "duplicates+three", "duplicates+done"];
    if (setupError) {
      for (const state of DUP_STATES) {
        for (const n of Object.keys(ANCHORS[state])) report.notRun(`${state}: ${n}`, setupError);
        tally.push({ state, passed: 0, of: Object.keys(ANCHORS[state]).length });
      }
    } else {
      const shot = async (state) => {
        const file = path.join(ROOT, "test-reports", "screens", `${state.replace(/\+/g, "-")}.png`);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        await page.screenshot({ path: file });
        return path.relative(ROOT, file);
      };
      const rowsOf = () => page.locator('[data-screen="duplicates"] [role="option"]');
      const keepShown = async () => {
        const member = await page.locator("[data-review]").getAttribute("data-member");
        await afterFeedOf(() => page.locator(q("duplicates.keep")).click());
        await page.locator(`[data-review][data-member="${member}"]`).waitFor({ state: "detached", timeout: 4000 });
      };
      const done = await onLooseFixture(async (_dir, built) => {
        if ((built.copies ?? []).length !== 4) throw new Error(`fixture-catalog --duplicates printed ${JSON.stringify(built.copies)}`);
        const measured = {};
        // As opened.
        errors.length = 0;
        let r = await report.check("duplicates: the app reaches the state on the --duplicates fixture, cleanly", async () => {
          await goTo("Duplicates");
          await page.locator(q("duplicates.member.other")).waitFor({ timeout: 4000 });
          await settled();
          if ((await rowsOf().count()) !== 4) throw new Error(`the queue lists ${await rowsOf().count()} groups, not the prototype's four`);
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return shot("duplicates");
        }, { budget: 15_000 });
        measured.duplicates = await measureAnchors("duplicates", r.ok);
        // The first group kept (Keep both on its one member), then ↓ — by keyboard — to the three-member group.
        errors.length = 0;
        r = await report.check("duplicates+three: Keep both decides the first group and the cursor moves on; ↓ ↓ reach the three-member group, the row focused", async () => {
          await keepShown();
          await page.locator(`${q("duplicates.row.outcome")}`).waitFor({ timeout: 4000 });
          await page.locator('[data-screen="duplicates"] [role="option"][aria-selected="true"]').focus();
          for (let i = 0; i < 2; i++) await page.keyboard.press("ArrowDown");
          await page.locator(q("duplicates.cycle")).waitFor({ timeout: 4000 });
          const focused = await page.evaluate(() => document.activeElement?.getAttribute("aria-selected"));
          if (focused !== "true") throw new Error("the keyboard's focus is not on the row the cursor is on");
          await page.mouse.move(0, 0);
          await settled();
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return shot("duplicates+three");
        }, { budget: 15_000 });
        measured["duplicates+three"] = await measureAnchors("duplicates+three", r.ok);
        // Every group decided: the three-member group one member at a time — the first kept apart in
        // the engine (listed without it, also after a reload) — then the rest.
        errors.length = 0;
        r = await report.check("duplicates+done: in a group of three, Keep both keeps the member shown apart in the engine (a pair, listed without it after a reload); every group decided, the rows stay with their outcomes", async () => {
          const grass = (await api("GET", "/v1/duplicates?kind=near")).groups[0];
          await keepShown();
          const now = (await api("GET", "/v1/duplicates?kind=near")).groups[0];
          if (now?.assets.length !== 2 || now.key !== grass.key) throw new Error(`after keeping one member the engine lists ${JSON.stringify(now?.assets.map((a) => a.name))}`);
          await page.reload({ waitUntil: "load" });
          await goTo("Duplicates");
          await page.locator(q("duplicates.member.other")).waitFor({ timeout: 4000 });
          const grassRow = page.locator(`[data-group="near:${grass.key}"]`);
          if (!(await grassRow.textContent()).includes("×2")) throw new Error(`after a reload the group's row reads "${await grassRow.textContent()}"`);
          // A reload forgets the session's outcomes; decide every open group again from the top.
          for (let i = 0; i < 8 && (await page.locator("[data-review]").count()); i++) await keepShown();
          await page.locator(q("duplicates.empty.title")).waitFor({ timeout: 4000 });
          if ((await api("GET", "/v1/duplicates?kind=exact")).groups.length + (await api("GET", "/v1/duplicates?kind=near")).groups.length) throw new Error("the engine still lists a group");
          await page.mouse.move(0, 0);
          await settled();
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          return shot("duplicates+done");
        }, { budget: 20_000 });
        measured["duplicates+done"] = await measureAnchors("duplicates+done", r.ok);
        return measured;
      }, ["--duplicates"]).catch((e) => {
        report.check("duplicates: the --duplicates app started", async () => {
          throw e;
        });
        return {};
      });
      for (const state of DUP_STATES) tally.push({ state, passed: done[state] ?? 0, of: Object.keys(ANCHORS[state]).length });
    }
  }

  // ---- Find similar with nothing near (UI-SPEC §2 item 8; plan 2026-11-25-v2-conform-6 §4), on its
  // own fixture: `fixture-catalog --lone-sound` encodes ambience_cave_loop under a model no other
  // asset has (as the first asset a newly installed model re-encoded is) — the 19 are otherwise as
  // they are, but on the main fixture the other sounds would lose a neighbour. Find similar on it is
  // `similar+none`: encoded, and nothing sits near it ----
  if (wants("lone")) {
    const state = "similar+none";
    if (setupError) {
      for (const n of Object.keys(ANCHORS[state])) report.notRun(`${state}: ${n}`, setupError);
      tally.push({ state, passed: 0, of: Object.keys(ANCHORS[state]).length });
    } else {
      const passed = await onLooseFixture(async (_dir, built) => {
        if (!built.lone?.id) throw new Error(`fixture-catalog --lone-sound printed ${JSON.stringify(built.lone)}`);
        errors.length = 0;
        const r = await report.check(`${state}: Find similar on ${built.lone.name}, which is encoded and alone in its model's space, says nothing is close — on the --lone-sound fixture, cleanly`, async () => {
          const answer = await api("GET", `/v1/library/similar/${built.lone.id}`);
          if (!answer.embedded || answer.assets.length) throw new Error(`the engine answers embedded ${answer.embedded} with ${answer.assets.length} neighbour(s)`);
          await card(built.lone.name).locator(".open").click();
          await page.locator('section[aria-label="Similar in your hoard"]').getByRole("button", { name: "⌕ Find similar →" }).click();
          await page.locator('[data-similar="none"]').waitFor({ timeout: 4000 });
          await page.mouse.move(0, 0);
          await settled();
          if (errors.length) throw new Error([...new Set(errors)].join("; "));
          const file = path.join(ROOT, "test-reports", "screens", "similar-none.png");
          fs.mkdirSync(path.dirname(file), { recursive: true });
          await page.screenshot({ path: file });
          return path.relative(ROOT, file);
        }, { budget: 15_000 });
        return measureAnchors(state, r.ok);
      }, ["--lone-sound"]).catch((e) => {
        report.check(`${state}: the --lone-sound app started`, async () => {
          throw e;
        });
        return 0;
      });
      tally.push({ state, passed, of: Object.keys(ANCHORS[state]).length });
    }
  }

  // ---- the engine's config notice (designs 3 §7; ENGINE-API §2 get_status, ADR-0024), on its own
  // fixture: the main fixture with its config.json overwritten by bytes that do not parse, before the
  // app starts — the engine sets the file aside, runs on defaults and says so. Only the fixture's own
  // temp config is written. `library+config+unreadable` is the gallery's: a config that cannot be
  // *read* (held open, access denied) cannot be made so on loopback without a hook in the engine. ----
  if (wants("config")) {
    const state = "library+config";
    if (setupError) {
      for (const n of Object.keys(ANCHORS[state])) report.notRun(`${state}: ${n}`, setupError);
      tally.push({ state, passed: 0, of: Object.keys(ANCHORS[state]).length });
    } else {
      const corrupt = (dir) => {
        const find = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? find(path.join(d, e.name)) : e.name === "config.json" ? [path.join(d, e.name)] : []));
        const files = find(dir);
        if (files.length !== 1 || !inside(dir, files[0])) throw new Error(`expected the fixture's one config.json inside ${dir}, found ${files.join(", ") || "none"}`);
        fs.writeFileSync(files[0], "{ this is not json");
        return {};
      };
      await onLooseFixture(
        async () => {
          errors.length = 0;
          const r = await report.check(`${state}: a config.json that does not parse is set aside at start, and the Library says so across the top`, async () => {
            await page.locator(q("config")).waitFor({ timeout: 6000 });
            const said = await page.locator(q("config.line")).textContent();
            if (!/set aside as .*config\.json\.corrupt-/.test(said ?? "")) throw new Error(`the notice reads "${said}"`);
            await page.mouse.move(0, 0);
            await settled();
            if (errors.length) throw new Error([...new Set(errors)].join("; "));
            return said.trim().slice(0, 90);
          }, { budget: 15_000 });
          tally.push({ state, passed: await measureAnchors(state, r.ok), of: Object.keys(ANCHORS[state]).length });
          await report.check(`${state}: ✕ dismisses it, and the engine stops reporting it (dismiss_config_recovered)`, async () => {
            await page.locator(q("config.dismiss")).click();
            await page.locator(q("config")).waitFor({ state: "detached", timeout: 4000 });
            const status = await api("GET", "/v1/status");
            if (status?.config_recovered) throw new Error(`the engine still reports ${status.config_recovered}`);
          });
        },
        [],
        "-corrupt-config",
        corrupt,
      );
    }
  }

  // ---- an unreachable file (UI-SPEC §11.1, §14), on its own fixture ----
  // `fixture-catalog --missing-file` adds one asset whose file a scan could not find (Ember.png, in
  // a library of its own — the 19 are unchanged). `library+missing` is that library, where its card
  // is the plate; `quicklook+unreachable` its Quick Look, the panel over the hatched stage.
  if (wants("missing")) {
    const LOST_STATES = ["library+missing", "quicklook+unreachable", "settings+missing", "settings+missing+locate", "settings+missing+refused", "settings+missing+verdict", "library+unavailable"];
    // (settings+missing+folder and +verdict — a folder of missing files, designs 12 §2 — are the gallery's
    // alone: the fixture's one missing file has no folder of its own. The behaviour "relink: a folder of
    // missing files" drives Locate folder… and Relink 2 files on real files in this fixture's temp dir.)
    if (setupError) {
      for (const state of LOST_STATES) {
        for (const n of Object.keys(ANCHORS[state])) report.notRun(`${state}: ${n}`, setupError);
        tally.push({ state, passed: 0, of: Object.keys(ANCHORS[state]).length });
      }
    } else {
      const shot = async (state) => {
        const file = path.join(ROOT, "test-reports", "screens", `${state.replace(/\+/g, "-")}.png`);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        await page.screenshot({ path: file });
        return path.relative(ROOT, file);
      };
      const done = await onLooseFixture(
        async (_dir, built) => {
          const m = built.missing;
          const measured = {};
          errors.length = 0;
          let r = await report.check("library+missing: the app reaches the state on the --missing-file fixture, cleanly", async () => {
            // The library that holds it, as the prototype's state is the Humble library.
            await page.locator(q("sidebar")).getByRole("button", { name: /^Moved files/ }).click();
            await until("the library lists its one asset", () => document.querySelectorAll('[data-screen="library"] [role="gridcell"]').length === 1);
            await page.locator(q("card.missing")).waitFor({ timeout: 4000 });
            await page.mouse.move(0, 0);
            await settled();
            if (errors.length) throw new Error([...new Set(errors)].join("; "));
            return shot("library+missing");
          }, { budget: 15_000 });
          measured["library+missing"] = await measureAnchors("library+missing", r.ok);
          errors.length = 0;
          r = await report.check("quicklook+unreachable: ⤢ on the unreachable card opens Quick Look's panel over the hatched stage; Stage and Import are inert by shape, with the reason", async () => {
            await quickLook(m.name);
            await page.locator(q("quicklook.unreachable.panel")).waitFor({ timeout: 4000 });
            // Stage and Import are an identified asset's; where they are drawn, they are inert by shape.
            for (const name of (await page.locator(q("quicklook.stage")).count()) ? ["quicklook.stage", "quicklook.import"] : []) {
              const inert = await page.locator(q(name)).evaluate((el) => ({ aria: el.getAttribute("aria-disabled"), deco: getComputedStyle(el).textDecorationLine, title: el.title }));
              if (inert.aria !== "true" || inert.deco !== "line-through" || !/File unavailable/.test(inert.title)) throw new Error(`${name} is ${JSON.stringify(inert)}`);
            }
            await page.mouse.move(0, 0);
            await settled();
            if (errors.length) throw new Error([...new Set(errors)].join("; "));
            return shot("quicklook+unreachable");
          }, { budget: 15_000 });
          measured["quicklook+unreachable"] = await measureAnchors("quicklook+unreachable", r.ok);
          // Settings → the library's missing files (UI-SPEC §11.1): the chip, the panel, Locate…
          // where there is no file dialog, and the engine's verdict — refused, then the same bytes.
          // Nothing is relinked here: the behaviour check `relink:` does that on its own fixture.
          const lost = async (name, what, reach) => {
            errors.length = 0;
            const r = await report.check(`${name}: ${what}`, async () => {
              await reach();
              await page.mouse.move(0, 0);
              await settled();
              if (errors.length) throw new Error([...new Set(errors)].join("; "));
              return shot(name);
            }, { budget: 15_000 });
            measured[name] = await measureAnchors(name, r.ok);
          };
          const panel = page.locator("[data-missing-files]");
          const field = panel.locator("[data-missing-path]");
          const locate = async () => {
            expected.push("/v1/system/pick-file");
            await panel.getByRole("button", { name: "Locate…" }).click();
            await field.waitFor({ timeout: 4000 });
          };
          await lost("settings+missing", "the library's amber chip opens its missing files — a well for the file a scan lost", async () => {
            await page.keyboard.press("Escape");
            await page.locator(q("quicklook")).waitFor({ state: "detached", timeout: 4000 });
            await goTo("Settings");
            await page.getByRole("button", { name: "Missing files of Moved files" }).click();
            await panel.getByText(m.name, { exact: true }).first().waitFor({ timeout: 4000 });
          });
          await lost("settings+missing+locate", "Locate… — the file dialog refused — opens the path field in the well, focused, Check waiting", async () => {
            await locate();
            if (!(await field.evaluate((el) => el === document.activeElement))) throw new Error("the path field did not take the focus");
            if (!(await panel.getByRole("button", { name: "Check" }).isDisabled())) throw new Error("Check is not waiting on an empty field");
          });
          await lost("settings+missing+refused", "another file's path, checked: the verdict stands in the field's place, in amber, with Close alone — nothing written", async () => {
            await field.fill(m.edited);
            await panel.getByRole("button", { name: "Check" }).click();
            await panel.locator('[data-verdict="different"]').waitFor({ timeout: 4000 });
            if (await panel.getByRole("button", { name: /^Relink / }).count()) throw new Error("a different file offers Relink");
          });
          await lost("settings+missing+verdict", "the folder it moved to, checked: the same bytes — Relink and Cancel — and still nothing written", async () => {
            await panel.getByRole("button", { name: "Close" }).click();
            await locate();
            await field.fill(path.dirname(m.moved_to));
            await panel.getByRole("button", { name: "Check" }).click();
            await panel.locator('[data-verdict="same"]').waitFor({ timeout: 4000 });
            if ((await api("GET", "/v1/sources")).sources.find((s) => s.name === "Moved files").missing !== 1) throw new Error("a verdict wrote something");
          });
          // An unavailable library (KANBAN R8; UI-SPEC §11.1, §0.2): the library's folder — inside this
          // fixture's own temp directory, never anywhere else — moved aside, the engine's source check
          // asked, and the Library shows its band and the sidebar its ✕. Put back after.
          const moved = (await api("GET", "/v1/sources")).sources.find((s) => s.name === "Moved files");
          const away = `${moved.root_path}.away`;
          await lost("library+unavailable", "the library's folder gone: the engine's source check says unavailable — a band over the Library, a ✕ on its dimmed sidebar row", async () => {
            if (!inside(_dir, moved.root_path)) throw new Error(`Moved files' folder (${moved.root_path}) is not inside the fixture's temp directory — refusing to move it`);
            fs.renameSync(moved.root_path, away);
            await api("POST", "/v1/sources/refresh", {});
            const state = (await api("GET", "/v1/sources")).sources.find((s) => s.name === "Moved files").state;
            if (state !== "unavailable") throw new Error(`the source check says ${state}`);
            await goTo("Library");
            await page.locator(q("sidebar")).getByRole("button", { name: /^All libraries/ }).click();
            await page.locator(q("library.unavailable")).waitFor({ timeout: 4000 });
            await page.locator(q("sidebar.library.unavailable")).waitFor({ timeout: 4000 });
          });
          if (fs.existsSync(away)) {
            fs.renameSync(away, moved.root_path);
            await api("POST", "/v1/sources/refresh", {});
          }
          return measured;
        },
        ["--missing-file"],
        "-states",
      ).catch((e) => {
        report.check("library+missing: the --missing-file app started", async () => {
          throw e;
        });
        return {};
      });
      for (const state of LOST_STATES) tally.push({ state, passed: done[state] ?? 0, of: Object.keys(ANCHORS[state]).length });
    }
  }

  // ---- the pack browser (UI-SPEC §4), on a fixture of its own ----
  // The fixture's sealed pack — Stone Cliffs, the one whose `.unitypackage` is really on disk — in
  // an app of its own, because reaching `unity+pack+image` extracts a texture for real (a 20th
  // asset), and every other state measures the prototype's 19.
  if (wants("pack")) {
    const PACK_STATES = ["unity+pack", "unity+pack+model", "unity+pack+sound", "unity+pack+nopreview", "unity+pack+prefab", "unity+pack+script", "unity+pack+image", "unity+pack+synced", "jobs+done"];
    if (setupError) {
      for (const state of PACK_STATES) {
        for (const n of Object.keys(ANCHORS[state])) report.notRun(`${state}: ${n}`, setupError);
        tally.push({ state, passed: 0, of: Object.keys(ANCHORS[state]).length });
      }
    } else {
      const shot = async (state) => {
        const file = path.join(ROOT, "test-reports", "screens", `${state.replace(/\+/g, "-")}.png`);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        await page.screenshot({ path: file });
        return path.relative(ROOT, file);
      };
      const done = await onLooseFixture(
        async () => {
          const measured = {};
          const sealed = (await api("GET", "/v1/packages/overview")).packages.find((p) => p.name === "Stone Cliffs");
          if (!sealed) throw new Error("the fixture has no Stone Cliffs pack");
          const browser = page.locator(`[data-pack-browser="${sealed.id}"]`);
          const base = (e) => e.pathname.split("/").pop();
          const row = (e) => browser.locator(`[data-entry="${e.guid}"]`);
          const show = async (e) => {
            await row(e).getByRole("button", { name: base(e), exact: true }).click();
            await browser.locator(`[data-entry-preview="${e.guid}"]`).waitFor({ timeout: 4000 });
            // What ⇢ Add to project brings is read from the archive: wait for the note's answer.
            await until(`what ${base(e)} needs is read`, (guid) => !document.querySelector(`[data-entry-deps="${guid}"]`)?.textContent?.includes("Reading what it needs"), e.guid);
            await page.mouse.move(0, 0);
          };
          const state = async (name, what, reach) => {
            errors.length = 0;
            const r = await report.check(`${name}: ${what}`, async () => {
              await reach();
              await settled();
              if (errors.length) throw new Error([...new Set(errors)].join("; "));
              return shot(name);
            }, { budget: 20_000 }); // a read of the archive per entry shown, in a debug build
            measured[name] = await measureAnchors(name, r.ok);
          };
          let wire = null;
          const one = (pred, what) => {
            const e = wire.entries.find(pred);
            if (!e) throw new Error(`Stone Cliffs has no ${what} entry`);
            return e;
          };

          await state("unity+pack", "Open → on the sealed pack is its browser — the head, the bar, the rail and the entries of its archive", async () => {
            await addToLibrary("Stone Cliffs");
            await goTo("Unity Assets", "unity");
            await page.locator(`[data-screen="unity"] article[aria-label="Stone Cliffs"]`).getByRole("button", { name: "Open Stone Cliffs" }).click();
            await browser.locator("[data-entry]").first().waitFor({ timeout: 6000 });
            wire = await api("GET", `/v1/packages/${sealed.id}/entries`);
            if (await page.locator(q("screen.head")).count()) throw new Error("the Unity Assets head is still drawn over the browser");
            await page.mouse.move(0, 0);
          });
          await state("unity+pack+model", "two entries ticked — Extract selected (2) — and a model shown: orbited from the archive (designs 14), or its still where it cannot be", async () => {
            for (const e of wire.entries.slice(0, 2)) await row(e).locator("input").check();
            await browser.getByRole("button", { name: "▶ Extract selected (2)" }).waitFor({ timeout: 4000 });
            const model = one((e) => e.media_type === "model_3d", "model");
            await show(model);
            // The sealed entry is orbited (package_entry_mesh); the still stands until it is drawn,
            // and stays only if it cannot be — so wait for the viewport to settle either way.
            await until("the model is drawn from the archive", (s) => {
              const view = document.querySelector(`${s} [data-viewer]`)?.getAttribute("data-viewer");
              const img = document.querySelector(`${s} img`);
              return view === "ready" || (view === "failed" && !!img && img.complete && img.naturalWidth > 0);
            }, `[data-entry-preview="${model.guid}"]`);
          });
          await state("unity+pack+sound", "a sound shown: its waveform from the archive over the transport", async () => {
            for (const e of wire.entries.slice(0, 2)) await row(e).locator("input").uncheck();
            const sound = one((e) => e.media_type === "audio", "sound");
            await show(sound);
            await browser.locator(`[data-entry-preview="${sound.guid}"] [data-entry-wave]`).waitFor({ timeout: 6000 });
          });
          await state("unity+pack+nopreview", "an entry with no picture and nothing to read (the readme PDF) shown: why the pane has neither", async () => {
            const plain = one((e) => e.pathname?.endsWith(".pdf"), "PDF");
            await show(plain);
            await page.locator(q("pack.pane.reason")).waitFor({ timeout: 4000 });
          });
          // Designs 9: what a prefab and a script say, read from the archive by the engine.
          await state("unity+pack+prefab", "a prefab shown: its hierarchy read from the archive (package_entry_hierarchy), listed where a picture would be", async () => {
            const prefab = one((e) => e.pathname?.endsWith(".prefab"), "prefab");
            await show(prefab);
            await browser.locator(`[data-entry-preview="${prefab.guid}"] [data-entry-listing="hierarchy"]`).waitFor({ timeout: 6000 });
          });
          await state("unity+pack+script", "a script shown: its text read from the archive (package_entry_text), listed read only", async () => {
            const script = one((e) => e.pathname?.endsWith(".cs"), "script");
            await show(script);
            await browser.locator(`[data-entry-preview="${script.guid}"] [data-entry-listing="text"]`).waitFor({ timeout: 6000 });
          });
          await state("unity+pack+image", "a texture extracted for real — a job, its row reading ✓ extracted — its folder shown in the rail and the texture in the pane", async () => {
            const picture = one((e) => e.media_type === "image" || e.media_type === "texture", "picture");
            await show(picture);
            await browser.locator(`[data-entry-preview="${picture.guid}"]`).getByRole("button", { name: "▶ Extract this file" }).click();
            await row(picture).getByText("✓ extracted", { exact: true }).waitFor({ timeout: 10_000 }); // the job, then the writer's materialisation
            const folder = picture.pathname.slice(0, picture.pathname.lastIndexOf("/"));
            await browser.locator(`[data-entry-tree] [data-folder="${folder}"]`).click();
            await until("the rail shows the folder", (f) => document.querySelector(`[data-entry-tree] [data-folder="${f}"]`)?.getAttribute("aria-current") === "true", folder);
            await until("the texture is drawn", (s) => {
              const img = document.querySelector(s);
              return !!img && img.complete && img.naturalWidth > 0;
            }, `[data-entry-preview="${picture.guid}"] img`);
            await page.mouse.move(0, 0);
          });
          await state("unity+pack+synced", "↻ Sync in the browser's head: a job, said in a toast", async () => {
            await browser.getByRole("button", { name: "Sync Stone Cliffs" }).click();
            await page.locator(q("toast")).waitFor({ timeout: 6000 });
          });
          // The jobs dock (designs 2 §13): what ran before is dismissed once it has ended, then the
          // first two entries are ticked and ▶ Extract selected (2) pressed — a job, followed to its
          // end in the dock. `jobs` (one of two in) and `jobs+stopped` are the gallery's: two small
          // entries are extracted before a running row, or a Stop, could be held.
          await state("jobs+done", "two entries ticked and ▶ Extract selected (2): a job, a row in the dock — no toast — that ends saying the archive was only read", async () => {
            const dock = page.locator("[data-jobs]");
            if (await dock.count()) {
              await dock.locator("[data-jobs-dismiss]").click({ timeout: 10_000 }); // offered once nothing runs
              await dock.waitFor({ state: "detached", timeout: 4000 });
            }
            for (const e of wire.entries.slice(0, 2)) await row(e).locator("input").check();
            await browser.getByRole("button", { name: "▶ Extract selected (2)" }).click();
            await dock.locator('[data-job][data-state="done"]').waitFor({ timeout: 10_000 });
            const said = (await dock.locator("[data-job]").first().textContent()).replace(/\s+/g, " ").trim();
            if (!/^✓ Extract 2 entries from Stone Cliffs in the workspace — the archive was only read$/.test(said)) throw new Error(`the row reads "${said}"`);
            if (await page.locator("[data-toasts]").getByText(/^Extracting/).count()) throw new Error("the extraction was said in a toast too");
            await page.mouse.move(0, 0);
          });
          return measured;
        },
        [],
        "-pack",
      ).catch((e) => {
        report.check("unity+pack: the pack fixture's app started", async () => {
          throw e;
        });
        return {};
      });
      for (const state of PACK_STATES) tally.push({ state, passed: done[state] ?? 0, of: Object.keys(ANCHORS[state]).length });
    }
  }

  // ---- the local models (UI-SPEC §11.2), on a fixture of its own ----
  // An app whose models folder is the gate's: `LODESTASH_MODELS_DIR` names a folder inside the
  // fixture's temp directory holding stand-in files under the names the engine looks for, so
  // `models_status` answers SigLIP and CLAP installed — and **Remove models** removes those files
  // and no others (the gate refuses to start the app unless that folder is its own). Nothing here
  // runs a model: the stand-ins are never loaded (no AI search is sent, nothing is identified).
  if (wants("models")) {
    const MODEL_STATES = ["settings+models", "settings+models+ask", "settings+models+none"];
    if (setupError) {
      for (const state of MODEL_STATES) {
        for (const n of Object.keys(ANCHORS[state])) report.notRun(`${state}: ${n}`, setupError);
        tally.push({ state, passed: 0, of: Object.keys(ANCHORS[state]).length });
      }
    } else {
      const STANDINS = { siglip: ["vision.onnx", "text.onnx", "tokenizer.json"], clap: ["audio.onnx", "text.onnx", "tokenizer.json"] };
      const shot = async (state) => {
        const file = path.join(ROOT, "test-reports", "screens", `${state.replace(/\+/g, "-")}.png`);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        await page.screenshot({ path: file });
        return path.relative(ROOT, file);
      };
      const done = await onLooseFixture(
        async (dir) => {
          const measured = {};
          const root = path.join(dir, "models");
          const kept = () => Object.entries(STANDINS).flatMap(([model, files]) => files.map((f) => path.join(root, model, f))).filter((f) => fs.existsSync(f));
          const state = async (name, what, reach) => {
            errors.length = 0;
            const r = await report.check(`${name}: ${what}`, async () => {
              await reach();
              await page.mouse.move(0, 0);
              await settled();
              if (errors.length) throw new Error([...new Set(errors)].join("; "));
              return shot(name);
            }, { budget: 15_000 });
            measured[name] = await measureAnchors(name, r.ok);
          };
          const identify = page.locator('[data-settings="identify"]');
          await state("settings+models", "Settings → IDENTIFY PROFILE lists the local models as models_status answers them — installed, in the gate's own models folder — with Remove models…", async () => {
            const status = await api("GET", "/v1/models");
            if (!status.models_dir || path.resolve(status.models_dir) !== path.resolve(root)) throw new Error(`models_status names ${status.models_dir}, not the gate's models folder`);
            const have = status.models.filter((m) => m.installed).map((m) => m.id).join();
            if (have !== "siglip,clap") throw new Error(`models_status answers ${have || "none"} installed`);
            await goTo("Settings");
            await identify.getByRole("button", { name: "Remove models…" }).waitFor({ timeout: 4000 });
            await identify.scrollIntoViewIfNeeded();
            if (await identify.getByRole("button", { name: /^Download (SigLIP|CLAP)/ }).count()) throw new Error("an installed model offers Download");
          });
          await state("settings+models+ask", "Remove models… asks first — the destructive confirm, Cancel focused — and nothing is removed yet", async () => {
            await identify.getByRole("button", { name: "Remove models…" }).click();
            const dialog = page.getByRole("dialog", { name: "Remove the local models?" });
            await dialog.waitFor({ timeout: 4000 });
            if (!(await dialog.getByRole("button", { name: "Cancel" }).evaluate((el) => el === document.activeElement))) throw new Error("Cancel does not have the focus");
            if (kept().length !== 6) throw new Error("a model file left the folder before the answer");
          });
          await state("settings+models+none", "Remove models removes the gate's stand-in files and nothing else; each model then reads not downloaded and offers Download", async () => {
            const dialog = page.getByRole("dialog", { name: "Remove the local models?" });
            await dialog.getByRole("button", { name: "Remove models", exact: true }).click();
            await dialog.waitFor({ state: "detached", timeout: 4000 });
            await identify.getByRole("button", { name: /^Download SigLIP/ }).waitFor({ timeout: 6000 });
            if (kept().length) throw new Error(`still in the models folder: ${kept().map((f) => path.relative(root, f)).join(", ")}`);
            if (!fs.existsSync(root) || !inside(dir, root)) throw new Error("the models folder itself is gone, or is not the gate's");
            if (await identify.getByRole("button", { name: "Remove models…" }).count()) throw new Error("Remove models… is still offered with nothing installed");
            await page.locator("[data-toasts]").getByText(/./).first().waitFor({ state: "detached", timeout: 8000 }).catch(() => {});
          });
          return measured;
        },
        [],
        "-models",
        (dir) => {
          const root = path.join(dir, "models");
          for (const [model, files] of Object.entries(STANDINS)) {
            fs.mkdirSync(path.join(root, model), { recursive: true });
            for (const f of files) fs.writeFileSync(path.join(root, model, f), "a stand-in for the gate: never loaded\n");
          }
          return { LODESTASH_MODELS_DIR: root };
        },
      ).catch((e) => {
        report.check("settings+models: the models fixture's app started", async () => {
          throw e;
        });
        return {};
      });
      for (const state of MODEL_STATES) tally.push({ state, passed: done[state] ?? 0, of: Object.keys(ANCHORS[state]).length });
    }
  }

  // ---- (b) behaviour, read back from the UI after the change feed fires ----

  const behaviour = async (name, fn) => {
    if (!wants("behaviour")) return;
    if (setupError) return report.notRun(name, setupError);
    errors.length = 0;
    await report.check(
      name,
      async () => {
        await fresh();
        let said;
        try {
          said = await fn();
        } catch (e) {
          // What the window was saying when the step failed: its toasts, and what the page logged.
          const toasts = await page.locator("[data-toasts] .msg").allTextContents().catch(() => []);
          const context = [...toasts.map((t) => `toast "${t}"`), ...new Set(errors)];
          throw context.length ? new Error(`${e.message.split("\n")[0]} — ${context.join("; ")}`) : e;
        }
        if (errors.length) throw new Error([...new Set(errors)].join("; "));
        return said;
      },
      { budget: 20_000 }, // a page load, the steps, and a change event per write
    );
  };

  /** Do `act` (a write), and resolve once the feed has announced a newer catalog generation. */
  async function afterFeed(act) {
    const before = feed.gen;
    await act();
    return announced(before);
  }

  const count = () => text(q("library.toolbar.count"));
  const badge = (label) => page.locator(`nav[aria-label="Main"] button`, { hasText: label }).locator(q("sidebar.nav.badge")).count();

  // ---- Quick Look's orbit viewport (plan 2026-11-23-v2-orbit-viewport) ----

  /**
   * Watch the page's WebGL: every webgl2 context made (to ask, after, whether each was given back)
   * and every animation frame asked for (to tell "drawn on change" from a loop). `__lsNoWebgl`
   * makes the page a browser without WebGL2. Installed once; the page is reloaded to take it.
   */
  let glWatched = false;
  async function watchGl() {
    if (!glWatched) {
      await context.addInitScript(() => {
        const get = HTMLCanvasElement.prototype.getContext;
        window.__lsGl = [];
        window.__lsRaf = 0;
        HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
          if (window.__lsNoWebgl && String(type).startsWith("webgl")) return null;
          const made = get.call(this, type, ...rest);
          if (type === "webgl2" && made && !window.__lsGl.includes(made)) window.__lsGl.push(made);
          return made;
        };
        const raf = window.requestAnimationFrame.bind(window);
        window.requestAnimationFrame = (cb) => {
          window.__lsRaf++;
          return raf(cb);
        };
      });
      glWatched = true;
    }
    await page.reload({ waitUntil: "load" });
    await page.locator(`${q("library.grid")} [role="gridcell"]`).first().waitFor({ timeout: 6000 });
  }

  /** An `LSM1` cube (lodestash_ingest::mesh::encode_meshes' layout), no slot trailer. */
  function lsm1Cube() {
    const pos = [];
    const nor = [];
    const faces = [
      [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
      [[-1, 0, 0], [0, 0, 1], [0, 1, 0]],
      [[0, 1, 0], [0, 0, 1], [1, 0, 0]],
      [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
      [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
      [[0, 0, -1], [0, 1, 0], [1, 0, 0]],
    ];
    for (const [n, u, v] of faces) {
      const at = (a, b) => [0, 1, 2].map((i) => n[i] + u[i] * a + v[i] * b);
      for (const [a, b] of [[-1, -1], [1, -1], [1, 1], [-1, -1], [1, 1], [-1, 1]]) {
        pos.push(...at(a, b));
        nor.push(...n);
      }
    }
    const verts = pos.length / 3;
    const name = Buffer.from("cube");
    const u32 = (v) => {
      const b = Buffer.alloc(4);
      b.writeUInt32LE(v);
      return b;
    };
    const f32 = (a) => {
      const b = Buffer.alloc(a.length * 4);
      a.forEach((v, i) => b.writeFloatLE(v, i * 4));
      return b;
    };
    const idx = Buffer.alloc(verts * 4);
    for (let i = 0; i < verts; i++) idx.writeUInt32LE(i, i * 4);
    return Buffer.concat([Buffer.from("LSM1"), u32(1), u32(name.length), name, u32(verts), f32(pos), Buffer.from([1]), u32(verts), f32(nor), Buffer.from([0]), u32(verts), idx, Buffer.from([176, 124, 82, 255])]);
  }

  const viewerState = () => page.locator("[data-viewer]").getAttribute("data-viewer").catch(() => null);
  const caption = () => text(q("quicklook.caption"));
  /** What the viewport's canvas holds: how many pixels are drawn, and a fingerprint of them. */
  const pixels = () =>
    page.locator("[data-viewer] canvas").evaluate((c) => {
      const gl = c.getContext("webgl2");
      const px = new Uint8Array(4 * c.width * c.height);
      gl.readPixels(0, 0, c.width, c.height, gl.RGBA, gl.UNSIGNED_BYTE, px);
      let drawn = 0;
      let hash = 0;
      for (let i = 0; i < px.length; i += 4) {
        if (px[i + 3] > 0) drawn++;
        hash = (hash * 31 + px[i] + px[i + 1] * 7 + px[i + 2] * 13) | 0;
      }
      return { drawn, hash };
    });

  await behaviour("quick look: the orbit viewport on the engine's own answer — a stand-in model has no mesh (asset_mesh 404), so its pre-render stays and the caption says why", async () => {
    const beaver = (await api("GET", "/v1/library/assets?limit=500")).assets.find((a) => a.name === "Beaver_LowPoly");
    const answered = await fetch(`${origin}/v1/assets/${beaver.id}/mesh`, { headers: { cookie, origin } });
    if (answered.status !== 404) throw new Error(`the engine answered the stand-in's mesh ${answered.status}, not 404 — this check has nothing to read`);
    await quickLook("Beaver_LowPoly");
    await until("the viewport gives up on the stand-in", () => document.querySelector("[data-viewer]")?.getAttribute("data-viewer") === "failed");
    const said = await caption();
    if (said !== "low-res pre-render · no 3D view: no mesh could be read from this file") throw new Error(`the caption reads "${said}"`);
    if ((await page.locator(`${q("quicklook.preview")} img`).count()) !== 1) throw new Error("the pre-render is not shown");
    return `asset_mesh ${answered.status}; "${said}"; the pre-render stays`;
  });

  await behaviour("quick look: the orbit viewport draws a mesh on the GPU, on demand — drag, keys, wheel and F move it; twenty-five opens give every context back; with no WebGL2 the pre-render stays and nothing is asked", async () => {
    await watchGl();
    // Asked of a throwaway canvas, whose context is given back at once (it is watched like any other).
    const webgl2 = await page.evaluate(() => {
      const gl = document.createElement("canvas").getContext("webgl2");
      gl?.getExtension("WEBGL_lose_context")?.loseContext();
      return !!gl;
    });
    const cube = lsm1Cube();
    let meshAsks = 0;
    await page.route(/\/v1\/assets\/\d+\/mesh$/, (route) => {
      meshAsks++;
      return route.fulfill({ status: 200, contentType: "application/octet-stream", body: cube });
    });
    try {
      // A browser without WebGL2: no context, nothing asked of the engine, the still picture.
      await page.evaluate(() => (window.__lsNoWebgl = true));
      await quickLook("Beaver_LowPoly");
      await until("the viewport says there is no WebGL2", () => document.querySelector("[data-viewer]")?.getAttribute("data-viewer") === "failed");
      const noGl = await caption();
      if (noGl !== "low-res pre-render · no 3D view: WebGL2 is unavailable here") throw new Error(`with no WebGL2 the caption reads "${noGl}"`);
      if (meshAsks !== 0) throw new Error(`with no WebGL2 the mesh was asked for ${meshAsks} time(s)`);
      await page.keyboard.press("Escape");
      await page.evaluate(() => (window.__lsNoWebgl = false));
      if (!webgl2) return `this browser has no WebGL2: only the fallback was checked ("${noGl}")`;

      await quickLook("Beaver_LowPoly");
      await until("the cube is drawn", () => document.querySelector("[data-viewer]")?.getAttribute("data-viewer") === "ready");
      await page.waitForTimeout(100);
      const home = await pixels();
      if (home.drawn < 2000) throw new Error(`the viewport drew ${home.drawn} pixels of the cube`);
      const said = await caption();
      if (said !== "drag to orbit · right-drag pans · scroll zooms · F fits") throw new Error(`the caption reads "${said}"`);
      if ((await page.locator(`${q("quicklook.preview")} img`).count()) !== 0) throw new Error("the pre-render is still drawn under the live model");

      // Idle: no frame is asked for while nothing moves.
      const idle = await page.evaluate(() => window.__lsRaf);
      await page.waitForTimeout(500);
      const idleAfter = await page.evaluate(() => window.__lsRaf);
      if (idleAfter !== idle) throw new Error(`${idleAfter - idle} animation frame(s) asked for in 500 ms with nothing moving — a render loop`);

      const box = await page.locator("[data-viewer] canvas").boundingBox();
      await page.mouse.move(box.x + 200, box.y + 200);
      await page.mouse.down();
      await page.mouse.move(box.x + 300, box.y + 160, { steps: 10 });
      await page.mouse.up();
      await page.waitForTimeout(100);
      const turned = await pixels();
      if (turned.hash === home.hash) throw new Error("a drag did not turn the model");
      // The focused viewport keeps → (it orbits); Quick Look stays on the same asset.
      await page.locator("[data-viewer] canvas").focus();
      await page.keyboard.press("ArrowRight");
      await page.waitForTimeout(100);
      const keyed = await pixels();
      if (keyed.hash === turned.hash) throw new Error("→ on the focused viewport did not orbit");
      if ((await text(q("quicklook.name"))) !== "Beaver_LowPoly") throw new Error("→ on the focused viewport stepped to the next asset");
      await page.mouse.move(box.x + 220, box.y + 210);
      await page.mouse.wheel(0, -400);
      await page.waitForTimeout(100);
      const nearer = await pixels();
      if (nearer.drawn <= keyed.drawn) throw new Error(`the wheel did not bring the model nearer (${keyed.drawn} → ${nearer.drawn} pixels)`);
      await page.keyboard.press("f");
      await page.waitForTimeout(100);
      const fitted = await pixels();
      if (fitted.hash !== home.hash) throw new Error("F did not return to the home view");
      await page.keyboard.press("Escape");

      // Open and close it many times: each open is one context, and each is given back.
      const before = await page.evaluate(() => window.__lsGl.length);
      const OPENS = 25; // inside the check's 20 s budget: ~0.3 s an open on a debug build
      for (let i = 0; i < OPENS; i++) {
        await quickLook("Beaver_LowPoly");
        await until("the cube is drawn again", () => document.querySelector("[data-viewer]")?.getAttribute("data-viewer") === "ready");
        await page.keyboard.press("Escape");
        await page.locator(q("quicklook")).waitFor({ state: "detached" });
      }
      const gl = await page.evaluate(() => ({ made: window.__lsGl.length, live: window.__lsGl.filter((g) => !g.isContextLost()).length }));
      if (gl.made - before !== OPENS) throw new Error(`${OPENS} opens made ${gl.made - before} contexts`);
      if (gl.live !== 0) throw new Error(`${gl.live} context(s) still live after Quick Look closed`);
      return `${home.drawn} px drawn; drag, →, wheel and F each redraw; idle: no frame in 500 ms; ${OPENS} opens, 0 contexts live; no WebGL2 → "${noGl}", nothing asked`;
    } finally {
      await page.unroute(/\/v1\/assets\/\d+\/mesh$/);
    }
  });

  await behaviour("favourite: ★ on a card is stored, counted in the toolbar, and comes off again", async () => {
    const cell = card("Fern_Cluster_01");
    await cell.scrollIntoViewIfNeeded();
    await cell.hover();
    await afterFeed(() => cell.getByRole("button", { name: "Add to Favorites" }).click());
    await cell.getByRole("button", { name: "Remove from Favorites" }).waitFor({ timeout: 4000 });
    await until("the Favorites button counts 1", (s) => document.querySelector(s)?.textContent?.includes("1"), q("library.favorites"));
    // ★ Favorites narrows the result to it — the engine's answer, not a client filter.
    await page.locator(q("library.favorites")).click();
    await until("only the favourite is listed", () => document.querySelectorAll('[role="gridcell"]').length === 1);
    if ((await names()).join() !== "Fern_Cluster_01") throw new Error(`★ lists ${await names()}`);
    await page.locator(q("library.favorites")).click();
    await until("all 19 again", () => document.querySelectorAll('[role="gridcell"]').length === 19);
    await cell.hover();
    await afterFeed(() => cell.getByRole("button", { name: "Remove from Favorites" }).click());
    await cell.getByRole("button", { name: "Add to Favorites" }).waitFor({ timeout: 4000 });
    return "stored, counted, filtered by, removed";
  });

  await behaviour("remove: Delete asks, removes to the Trash, and Undo brings the asset back", async () => {
    await card("Fern_Cluster_01").locator(".open").click();
    await page.keyboard.press("Delete");
    const dialog = page.getByRole("dialog", { name: "Remove from the library?" });
    await dialog.waitFor({ timeout: 4000 });
    await afterFeed(() => dialog.getByRole("button", { name: "Remove", exact: true }).click());
    await until("the card is gone and 18 assets are counted", (s) => document.querySelector(s)?.textContent?.startsWith("18 assets") && document.querySelectorAll('[role="gridcell"]').length === 18, q("library.toolbar.count"));
    if ((await names()).includes("Fern_Cluster_01")) throw new Error("the removed asset is still listed");
    await until("the Trash row shows 1", () => [...document.querySelectorAll('nav[aria-label="Main"] button')].some((b) => /Trash/.test(b.textContent) && /1/.test(b.textContent)));
    const toast = page.locator("[data-toasts]").getByRole("status").filter({ hasText: "Removed Fern_Cluster_01" });
    await afterFeed(() => toast.getByRole("button", { name: "Undo" }).click());
    await until("the card is back and 19 assets are counted", (s) => document.querySelector(s)?.textContent?.startsWith("19 assets") && document.querySelectorAll('[role="gridcell"]').length === 19, q("library.toolbar.count"));
    if (!(await names()).includes("Fern_Cluster_01")) throw new Error("undo did not bring the asset back");
    if (await badge("Trash")) throw new Error("the Trash row still shows a count");
    return "removed (18), undone by op id (19)";
  });

  await behaviour("tags: the bulk bar writes a tag to the picked assets, the inspector shows it, and Undo takes it off", async () => {
    for (const name of ["Fern_Cluster_01", "Cart_Wooden"]) await pick(card(name));
    await page.locator(q("bulk.tag")).fill("gate-checked");
    await afterFeed(() => page.locator(q("bulk.add")).click());
    await page.locator(q("bulk.clear")).click();
    await card("Cart_Wooden").locator(".open").click();
    const traits = page.locator(q("inspector")).getByRole("region", { name: "Traits" });
    await traits.getByRole("button", { name: /gate-checked/ }).waitFor({ timeout: 4000 });
    const toast = page.locator("[data-toasts]").getByRole("status").filter({ hasText: 'Added "gate-checked"' });
    await afterFeed(() => toast.getByRole("button", { name: "Undo" }).click());
    await until("the tag has left the inspector", (s) => !document.querySelector(s)?.textContent?.includes("gate-checked"), q("inspector"));
    return "written to 2 assets, read back in the inspector, undone";
  });

  await behaviour("confirm (KANBAN R8): the bulk bar's ◆ Confirm and the inspector's ◆ Confirm / Unconfirm are the person's set_confirmed, stored; the toast's Undo returns what the appraisal earned", async () => {
    const all = (await api("GET", "/v1/library/assets?limit=500")).assets;
    const idOf = (name) => all.find((a) => a.name === name).id;
    const status = async (name) => (await api("GET", `/v1/assets/${idOf(name)}/detail`)).status;
    const earned = await status("Cart_Wooden");
    if (earned === "confirmed") throw new Error("Cart_Wooden starts confirmed — the fixture changed");
    for (const name of ["Fern_Cluster_01", "Cart_Wooden"]) await pick(card(name));
    await afterFeed(() => page.locator('[data-bulk-confirm="on"]').click());
    for (const name of ["Fern_Cluster_01", "Cart_Wooden"]) if ((await status(name)) !== "confirmed") throw new Error(`${name} is ${await status(name)} after ◆ Confirm`);
    const toast = page.locator("[data-toasts]").getByRole("status").filter({ hasText: "◆ Confirmed 2 assets" });
    await afterFeed(() => toast.getByRole("button", { name: "Undo" }).click());
    if ((await status("Cart_Wooden")) !== earned) throw new Error(`Undo left Cart_Wooden ${await status("Cart_Wooden")}, not ${earned}`);
    await page.locator(q("bulk.clear")).click();
    await card("Cart_Wooden").locator(".open").click();
    await afterFeed(() => page.locator(q("inspector")).locator('[data-confirm="on"]').click());
    await page.locator(q("inspector")).locator('[data-confirm="off"]').waitFor({ timeout: 4000 });
    if ((await status("Cart_Wooden")) !== "confirmed") throw new Error("the inspector's ◆ Confirm was not stored");
    await afterFeed(() => page.locator(q("inspector")).locator('[data-confirm="off"]').click());
    if ((await status("Cart_Wooden")) !== earned) throw new Error("Unconfirm did not return what was earned");
    return `two confirmed and undone; one confirmed and unconfirmed from the inspector (back to ${earned})`;
  });

  await behaviour("appraisal follows the screen (KANBAN R8; UI-SPEC §3): a page change sends the Library's cards — on screen, then the rest of the page — as set_appraise_focus, once the screen settles", async () => {
    const asked = [];
    const listen = (r) => r.url().includes("/v1/identify/focus") && asked.push(JSON.parse(r.postData() ?? "{}"));
    page.on("request", listen);
    try {
      await page.locator(q("sidebar")).getByRole("button", { name: /^Identified/ }).click();
      await until("the Identified page", () => document.querySelectorAll('[role="gridcell"]').length > 0 && document.querySelectorAll('[role="gridcell"]').length < 19);
      const shown = await page.locator('[data-screen="library"] [role="gridcell"][data-id]').evaluateAll((cells) => cells.map((c) => Number(c.dataset.id)));
      // Debounced (400 ms after the screen settles): wait for the ask that names this page.
      const named = () => asked.some((f) => [...f.visible, ...f.filtered].length === shown.length);
      for (let i = 0; i < 40 && !named(); i++) await page.waitForTimeout(50);
      const last = asked.at(-1);
      if (!last) throw new Error("no set_appraise_focus was asked");
      // The cards on screen first, then the rest of the page in its own order — each card once.
      const expected = [...last.visible, ...shown.filter((id) => !last.visible.includes(id))];
      if (last.visible.length === 0 || [...last.visible, ...last.filtered].join() !== expected.join() || expected.length !== shown.length) throw new Error(`the focus ${JSON.stringify(last)} is not the page ${shown}`);
      const n = asked.length;
      await page.waitForTimeout(600); // the screen is still: nothing more is asked
      if (asked.length !== n) throw new Error(`the same screen was asked ${asked.length - n} more times`);
      return `${last.visible.length} on screen, ${last.filtered.length} more of the page; ${asked.length} ask(s) for the change`;
    } finally {
      page.off("request", listen);
    }
  });

  await behaviour("stat block: a model's Rig and a picture's Color space are the engine's (asset_detail.stats bones, color_space), worded as the prototype words them", async () => {
    const rows = async (name) => {
      const cell = card(name);
      await cell.scrollIntoViewIfNeeded();
      await cell.locator(".open").click();
      await page.locator(q("inspector")).getByText(name, { exact: true }).first().waitFor({ timeout: 4000 });
      const dl = page.locator(q("inspector")).locator("dl").first();
      return dl.locator(".row").evaluateAll((rs) => rs.map((r) => `${r.querySelector("dt").textContent}: ${r.querySelector("dd").textContent}`));
    };
    const want = {
      Beaver_LowPoly: ["Materials: 2", "Rig: none"],
      cliff_rock_normal: ["Channels: RGB", "Color space: linear"],
      bark_oak_albedo: ["Color space: sRGB"],
    };
    for (const [name, lines] of Object.entries(want)) {
      const got = await rows(name);
      const missing = lines.filter((l) => !got.includes(l));
      if (missing.length) throw new Error(`${name}: no ${missing.join(", ")} in ${JSON.stringify(got)}`);
    }
    const rock = await rows("Rock_Mossy_03");
    if (rock.some((l) => l.startsWith("Rig:"))) throw new Error(`Rock_Mossy_03's bones are not known, yet a Rig row is drawn: ${JSON.stringify(rock)}`);
    return "Beaver_LowPoly Rig: none; cliff_rock_normal Color space: linear; bark_oak_albedo sRGB; no Rig row where bones are unknown";
  });

  await behaviour("filter and sort: a type tab, a status facet and each sort order are the engine's answers", async () => {
    const SIZE = ["SM_Asset_0117", "Cart_Wooden", "untitled_scan_08", "Beaver_LowPoly", "mesh_export_final2", "Sword_Iron_02", "Rock_Mossy_L", "Rock_Mossy_03", "Fern_Cluster_01"];
    const TRIS = ["SM_Asset_0117", "Cart_Wooden", "untitled_scan_08", "Sword_Iron_02", "mesh_export_final2", "Beaver_LowPoly", "Rock_Mossy_L", "Rock_Mossy_03", "Fern_Cluster_01"];
    const listed = async (what, want) => {
      await until(`${what}: ${want.join(", ")}`, (w) => [...document.querySelectorAll('[role="gridcell"] .open')].map((e) => e.textContent).join() === w, want.join());
    };
    await page.getByRole("tab", { name: "Models" }).click();
    await until("9 models", (s) => document.querySelector(s)?.textContent?.startsWith("9 assets"), q("library.toolbar.count"));
    await listed("by name", [...SIZE].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase())));
    await page.locator(q("library.sort")).selectOption("size_desc");
    await listed("largest first", SIZE);
    await page.locator(q("library.sort")).selectOption("size_asc");
    await listed("smallest first", [...SIZE].reverse());
    await page.locator(q("library.sort")).selectOption("tris");
    await listed("most triangles first", TRIS);
    await page.locator(q("sidebar")).getByRole("button", { name: /^Unidentified/ }).click();
    await listed("unidentified models, most triangles first", ["SM_Asset_0117", "untitled_scan_08", "mesh_export_final2"]);
    await page.getByRole("button", { name: "Clear all", exact: true }).click();
    await until("19 assets again", (s) => document.querySelector(s)?.textContent?.startsWith("19 assets"), q("library.toolbar.count"));
    return "Models (9) · name, size ↓, size ↑, tris · Unidentified (3) · cleared (19)";
  });

  await behaviour("search: an empty Tags result escalates to AI on Enter; with no model AI says why and asks nothing (ADR-0029)", async () => {
    // The gate's profile has no models: AI search cannot run, and the engine would answer a name
    // search under the AI label. The app must say so rather than ask — and never on a keystroke.
    const aiAsks = [];
    const watch = (r) => {
      if (r.url().includes("/v1/library/assets") && new URL(r.url()).searchParams.get("mode") === "ai") aiAsks.push(r.url());
    };
    page.on("request", watch);
    try {
      const box = page.locator(`${q("topbar.search")} input`);
      const words = "something to light a dungeon corridor";
      await box.fill(words);
      const ask = `✦ Ask AI for »${words}«`;
      await until("the empty Tags result offers the escalation first", (label) => document.querySelector('[data-search="tags"] .action button')?.textContent?.trim() === label, ask);
      if (!(await page.locator('[data-search="tags"]').textContent()).includes("Nothing matches")) throw new Error("the empty Tags result does not say nothing matches");
      await box.press("Enter");
      await until("AI mode, saying why it cannot run", (on) => /AI/.test(document.querySelector(on)?.textContent ?? "") && !!document.querySelector('[data-search="ai-unavailable"]'), q("topbar.mode.on"));
      const said = await page.locator('[data-search="ai-unavailable"]').textContent();
      if (!said.includes("No search model is installed")) throw new Error(`AI with no model says "${said}"`);
      if (said.includes("Nothing matches")) throw new Error("AI with no model says nothing matches");
      await box.fill("rock");
      await page.locator(q("topbar.mode")).getByRole("button", { name: /Tags/ }).click();
      await until("Tags mode lists the rocks again", () => [...document.querySelectorAll('[role="gridcell"] .open')].some((e) => e.textContent === "Rock_Mossy_03"));
      await page.locator(q("topbar.mode")).getByRole("button", { name: /AI/ }).click();
      await page.locator('[data-search="ai-unavailable"]').getByRole("button", { name: "Open Settings" }).click();
      await page.locator('[data-screen="settings"]').waitFor({ timeout: 4000 });
      // The mode is the engine's to keep (FEATURES §0.2): written after a pause, and a reload with
      // browser storage emptied opens the box in AI.
      for (let i = 0; i < 30 && (await api("GET", "/v1/ui-prefs")).search_mode !== "ai"; i++) await page.waitForTimeout(100);
      const kept = (await api("GET", "/v1/ui-prefs")).search_mode;
      if (kept !== "ai") throw new Error(`the engine kept the search mode as ${kept}, not ai`);
      await page.evaluate(() => {
        localStorage.clear();
        sessionStorage.clear();
      });
      await page.goto(`${origin}/`, { waitUntil: "load" });
      await until("the box opens in AI", (on) => /AI/.test(document.querySelector(on)?.textContent ?? ""), q("topbar.mode.on"));
      // `/` (UI-SPEC §0.4): from the page, focus goes to the box and the key is not typed into it.
      await page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
      await page.keyboard.press("/");
      await until("/ puts focus in the search box", (sel) => document.activeElement === document.querySelector(sel) && document.activeElement.value === "", `${q("topbar.search")} input`);
      if (aiAsks.length) throw new Error(`the engine was asked an AI search with no model to run it: ${aiAsks.join(", ")}`);
    } finally {
      page.off("request", watch);
    }
    return "Tags: nothing matches → ✦ Ask AI first; Enter → AI, \"No search model is installed\"; Tags lists Rock_Mossy_03 again; Open Settings; no mode=ai request; the engine keeps AI and a reload opens in it; / focuses the box";
  });

  await behaviour("paging: at 8 per page the 19 assets are three pages, each asset once, and Prev returns", async () => {
    // One page of 100 draws no pager (designs 2 §21): from a stored 10 a page, Custom… makes it 8.
    await pagedBy(10);
    await page.locator("[data-pager-size]").selectOption("custom");
    await page.locator("[data-pager-custom]").fill("8");
    await page.locator("[data-pager-custom]").press("Enter");
    const at = (label, n) => until(`${label} with ${n} cards`, ([l, k]) => document.querySelector("[data-pager-page]")?.textContent?.trim() === l && document.querySelectorAll('[role="gridcell"]').length === k, [label, n]);
    await at("Page 1 / 3", 8);
    const one = await names();
    await page.locator("[data-pager-next]").click();
    await at("Page 2 / 3", 8);
    const two = await names();
    await page.locator("[data-pager-next]").click();
    await at("Page 3 / 3", 3);
    const three = await names();
    if (!(await page.locator("[data-pager-next]").isDisabled())) throw new Error("Next is offered on the last page");
    const all = [...one, ...two, ...three];
    if (new Set(all).size !== 19) throw new Error(`the pages hold ${new Set(all).size} distinct assets of ${all.length} listed`);
    await page.locator("[data-pager-prev]").click();
    await at("Page 2 / 3", 8);
    if ((await names()).join() !== two.join()) throw new Error("Prev did not return to the page that was shown");
    if ((await count()) !== "19 assets · all libraries") throw new Error(`the toolbar counts "${await count()}" on a page of 8`);
    return "8 + 8 + 3, no asset twice, Prev returns to page 2";
  });

  await behaviour("the change feed: a write by another client appears without a reload", async () => {
    const id = Number(await card("Cart_Wooden").getAttribute("data-id"));
    const write = (on) =>
      fetch(`${origin}/v1/assets/favorite`, { method: "POST", headers: { cookie, origin, "content-type": "application/json" }, body: JSON.stringify({ asset_ids: [id], on }) }).then((r) => {
        if (!r.ok) throw new Error(`set_favorite answered ${r.status}`);
      });
    await afterFeed(() => write(true));
    await card("Cart_Wooden").hover();
    await card("Cart_Wooden").getByRole("button", { name: "Remove from Favorites" }).waitFor({ timeout: 4000 });
    await afterFeed(() => write(false));
    await card("Cart_Wooden").getByRole("button", { name: "Add to Favorites" }).waitFor({ timeout: 4000 });
    return "favourited and unfavourited from outside the page; the card followed both";
  });

  // ---- Edit tags…, Add to collection…, Find similar (plan 2026-11-23-v2-tags-collections-similar) ----

  const fromMenu = async (name, item) => {
    await card(name).locator(".open").click({ button: "right" });
    await page.getByRole("menuitem", { name: item }).click();
  };
  const tagsOf = async (name) => {
    const id = Number(await card(name).getAttribute("data-id"));
    return (await api("GET", `/v1/assets/${id}/detail`)).tags.map((t) => `${t.namespace}:${t.value}:${t.source}`);
  };

  await behaviour("edit tags: a tag typed with its namespace is written as the person's, read back from the engine, and ✕ takes it off", async () => {
    await fromMenu("Cart_Wooden", "Edit tags…");
    const editor = page.locator("[data-tag-editor]");
    await editor.locator("[data-tag-field]").fill("style:gate-edited");
    await afterFeed(() => editor.locator("[data-tag-field]").press("Enter"));
    await editor.locator('[data-tag="style:gate-edited"]').waitFor({ timeout: 4000 });
    if (!(await tagsOf("Cart_Wooden")).includes("style:gate-edited:manual")) throw new Error(`the engine does not hold style:gate-edited as the person's: ${await tagsOf("Cart_Wooden")}`);
    await afterFeed(() => editor.getByRole("button", { name: "Remove style:gate-edited" }).click());
    await editor.locator('[data-tag="style:gate-edited"]').waitFor({ state: "detached", timeout: 4000 });
    if ((await tagsOf("Cart_Wooden")).some((t) => t.startsWith("style:gate-edited"))) throw new Error("the engine still holds style:gate-edited after ✕");
    await page.keyboard.press("Escape");
    return "style:gate-edited written as manual, read back, removed";
  });

  await behaviour("add to collection: a new collection is made with the asset in it, and a taken name is refused under the field", async () => {
    await fromMenu("Cart_Wooden", "Add to collection…");
    const picker = page.locator("[data-collection-picker]");
    await picker.locator("[data-collection-field]").fill("Gate shelf");
    await afterFeed(() => picker.locator("[data-collection-field]").press("Enter"));
    await picker.getByRole("button", { name: "Remove from Gate shelf" }).waitFor({ timeout: 4000 });
    const made = (await api("GET", "/v1/collections")).collections.find((c) => c.name === "Gate shelf");
    if (made?.asset_count !== 1) throw new Error(`Gate shelf holds ${made?.asset_count} assets, not 1`);
    expected.push("/v1/collections"); // the 409 below is the engine's refusal, said where it was typed
    await picker.locator("[data-collection-field]").fill("forest AMBIENCE");
    await picker.locator("[data-collection-field]").press("Enter");
    await picker.locator("#collection-picker-error").waitFor({ timeout: 4000 });
    if ((await page.locator("[data-toasts] .msg").allTextContents()).some((t) => /already/.test(t))) throw new Error("the refusal was also a toast");
    await page.keyboard.press("Escape");
    return "Gate shelf made with Cart_Wooden in it; a taken name refused in place";
  });

  await behaviour("find similar: the Library ranked by the asset's neighbours in the engine's order (similar_assets), and ← Library goes back", async () => {
    const before = (await names()).length;
    const id = Number(await card("Rock_Mossy_03").getAttribute("data-id"));
    const answer = await api("GET", `/v1/library/similar/${id}`);
    await fromMenu("Rock_Mossy_03", "Find similar");
    await page.locator('[data-screen="similar"] [data-similar-head]').waitFor({ timeout: 4000 });
    if (!(await page.locator("[data-similar-head]").textContent()).includes("Similar to Rock_Mossy_03")) throw new Error("the head does not name the asset");
    let said;
    if (answer.assets.length > 0) {
      // The fixture's assets carry stand-in vectors: the cards are the engine's ranking, in order.
      const want = answer.assets.map((a) => a.name);
      await until("the cards are the engine's neighbours, nearest first", (w) => JSON.stringify([...document.querySelectorAll('[data-screen="similar"] [role="gridcell"] .open')].map((e) => e.textContent)) === JSON.stringify(w), want);
      if (want.includes("Rock_Mossy_03")) throw new Error("the asset is among its own neighbours");
      said = `${want.length} neighbours in the engine's order, nearest ${want[0]}`;
    } else {
      const state = answer.embedded ? "none" : "no-model";
      await page.locator(`[data-similar="${state}"]`).waitFor({ timeout: 4000 });
      said = `nothing listed, said as ${state}`;
    }
    await page.locator("[data-similar-head]").getByRole("button", { name: "← Library" }).click();
    await until("the Library is back", (n) => document.querySelectorAll('[role="gridcell"]').length === n, before);
    return `${said}; back to the page`;
  });
  // ---- the frame (plan P7 Screens A, item 0) ----

  const trayCount = () => text(q("staging.count"));
  const stageButton = (name, label) => card(name).locator("button", { hasText: label });

  await behaviour("staging: a staged card unstages by name, and clear empties the tray in one step", async () => {
    for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "Cart_Wooden"]) {
      const cell = card(name);
      await cell.scrollIntoViewIfNeeded();
      await cell.hover();
      await afterFeed(() => stageButton(name, "+ stage").click());
    }
    await until("the tray counts 3", (s) => document.querySelector(s)?.textContent === "3 assets", q("staging.count"));
    await card("Rock_Mossy_03").hover();
    await afterFeed(() => stageButton("Rock_Mossy_03", "✓ staged").click());
    await until("the tray counts 2", (s) => document.querySelector(s)?.textContent === "2 assets", q("staging.count"));
    await stageButton("Rock_Mossy_03", "+ stage").waitFor({ timeout: 4000 });
    const left = (await api("GET", "/v1/stage/tray")).assets.map((a) => a.name);
    if (left.join() !== "Beaver_LowPoly,Cart_Wooden") throw new Error(`the engine's tray holds ${left}`);
    await afterFeed(() => page.locator(q("staging.clear")).click());
    await until("the tray is put away as its tab", ([tray, tab]) => !document.querySelector(tray) && !!document.querySelector(tab), [q("staging"), q("staging.tab")]);
    if ((await api("GET", "/v1/stage/tray")).assets.length) throw new Error("clear left picks in the engine's tray");
    return "3 staged, 1 unstaged from its card, the rest cleared";
  });

  await behaviour("staging: Import all asks about the copy already in MyRPG, Skip existing copies the rest into the fixture's project (Level 1 — no plugin polls), and what landed leaves the tray", async () => {
    const project = (await api("GET", "/v1/projects")).projects.find((p) => p.is_active);
    const dir = `${project.project_path}/Assets/Imported`;
    const before = fs.readdirSync(dir).sort();
    await stageThree();
    await page.locator(q("staging.import")).click();
    await until("the tray asks about the copy already there", (s) => !!document.querySelector(s), q("staging.conflict"));
    const asked = await text(q("staging.conflict.text"));
    if (!asked.startsWith("⚠ 1 of these already exists in MyRPG")) throw new Error(`the tray asks "${asked}"`);
    await page.locator(q("staging.skip")).click();
    // The log's lines as they come: copying (the drawing's line — the app copies), then the done line.
    const logged = (line) => until(`the log reads "${line}"`, ([s, l]) => [...document.querySelectorAll(s)].some((e) => e.textContent === l), [`${q("staging.log")} > div`, line]);
    await logged("⟡ copying → Assets/Imported/");
    await logged("✓ imported — Unity 6 imports on next editor focus");
    // Then the run gives way to the tab: what landed left the tray, and the toast says it.
    const toast = page.locator("[data-toasts]").getByText(/^✓ .* → MyRPG \/ Assets\/Imported\//).first();
    await until("the tray is put away as its tab", ([tray, tab]) => !document.querySelector(tray) && !!document.querySelector(tab), [q("staging"), q("staging.tab")]);
    await toast.waitFor({ timeout: 4000 });
    const said = await toast.textContent();
    const job = (await api("GET", "/v1/jobs")).recent.find((j) => j.kind === "import");
    const result = job ? (await api("GET", `/v1/jobs/${job.job_id}`)).result : null;
    // The two picks and what they link to (the closure), all copied: the toast says how many.
    if (!result || result.bridge !== "copy" || result.unreachable !== 0 || said !== `✓ ${result.recorded} files → MyRPG / Assets/Imported/`) throw new Error(`the toast says "${said}"; the import's result is ${JSON.stringify(result)}`);
    // On disk: the two new picks beside the fixture's earlier copy, which Skip existing left as it was.
    const after = fs.readdirSync(dir).sort();
    const added = after.filter((f) => !before.includes(f));
    const copies = added.filter((f) => !f.endsWith(".meta"));
    if (copies.length !== result.recorded || !["Rock_Mossy_03.", "ambience_cave_loop."].every((n) => copies.some((f) => f.startsWith(n)))) throw new Error(`the copy added ${JSON.stringify(added)} to ${dir}`);
    if (added.some((f) => f.endsWith(".lodestash-tmp"))) throw new Error(`the copy left ${JSON.stringify(added)}`);
    // ADR-0040: a file whose pack carries its `asset.meta` brings it along — the fixture's lone sound
    // does, the other entries carry none — so its GUID survives the copy; nothing else gets a .meta.
    const metas = added.filter((f) => f.endsWith(".meta"));
    const sound = copies.find((f) => f.startsWith("ambience_cave_loop."));
    if (metas.join() !== `${sound}.meta` || result.guids_kept !== 1 || result.guids_reassigned !== 0 || result.outside !== 0) throw new Error(`the copy wrote ${JSON.stringify(metas)} beside ${JSON.stringify(copies)}; the import's result is ${JSON.stringify(result)}`);
    const carried = fs.readFileSync(`${dir}/${sound}.meta`, "utf8");
    if (!/^fileFormatVersion: 2\nguid: [0-9a-f]{32}\nAudioImporter:/.test(carried)) throw new Error(`the sound's .meta is not its pack's: ${JSON.stringify(carried)}`);
    if (fs.readFileSync(`${dir}/Beaver_LowPoly.fbx`, "utf8") !== "a copy an earlier import left in the project") throw new Error("Skip existing changed the copy already there");
    // The fixture as it was: the run is undone — its files leave the project, its records go.
    const [run] = (await api("GET", `/v1/history/imports?project_id=${project.id}&limit=1`)).batches;
    if (run.file_count !== result.recorded) throw new Error(`the run recorded ${run.file_count} files, the job ${result.recorded}`);
    await api("POST", "/v1/history/imports/undo", { batch_id: run.batch_id });
    if (fs.readdirSync(dir).sort().join() !== before.join()) throw new Error("undo left the copies (or the carried .meta) in the project");
    return `asked about Beaver_LowPoly, skipped it, copied ${copies.join(", ")} into MyRPG with ${sound}'s own .meta; the tray emptied — "${said}"; undone`;
  });

  await behaviour("view preferences are the engine's: sort, layout, the inspector's width and the page size survive a reload with browser storage emptied", async () => {
    // One page of 100 draws no pager (designs 2 §21): from a stored 10 a page, Custom… makes it 9 — three pages.
    await pagedBy(10);
    await card("Beaver_LowPoly").locator(".open").click();
    const handle = page.getByRole("separator", { name: "Inspector width" });
    await handle.focus();
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowLeft");
    await page.locator(q("library.sort")).selectOption("name");
    await page.locator("[data-pager-size]").selectOption("custom");
    await page.locator("[data-pager-custom]").fill("9");
    await page.locator("[data-pager-custom]").press("Enter");
    await page.getByRole("button", { name: "List view" }).click();
    await page.locator(q("list")).waitFor({ timeout: 4000 });
    // The write is debounced; the engine has it once it answers these values.
    const want = { sort: "name", grid_size: "cozy", layout: "list", inspector_width: 332, page_size: 9 };
    const stored = async () => JSON.stringify(await api("GET", "/v1/ui-prefs"), Object.keys(want).sort());
    for (let i = 0; i < 40 && (await stored()) !== JSON.stringify(want, Object.keys(want).sort()); i++) await page.waitForTimeout(100);
    if ((await stored()) !== JSON.stringify(want, Object.keys(want).sort())) throw new Error(`the engine stored ${await stored()}`);
    await page.evaluate(() => {
      localStorage.clear();
      sessionStorage.clear();
    });
    await page.goto(`${origin}/`, { waitUntil: "load" });
    await page.locator(q("list")).waitFor({ timeout: 4000 });
    await settled();
    if ((await page.locator(q("library.sort")).inputValue()) !== "name") throw new Error("the sort was not restored");
    if ((await page.locator("[data-pager-size]").inputValue()) !== "9") throw new Error("the page size was not restored");
    const order = await names();
    if (order.join() !== [...order].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase())).join()) throw new Error(`restored as "name" but listed ${order.slice(0, 4)}…`);
    await card("Beaver_LowPoly").locator(".open").click();
    await page.locator(q("inspector")).waitFor({ timeout: 4000 });
    const width = await page.locator(q("inspector")).evaluate((el) => el.getBoundingClientRect().width);
    if (Math.abs(width - 333) > 1) throw new Error(`the inspector reopened ${width} px wide, not the 332 px (+ its hairline) it was left at`);
    return "sort name · list · inspector 332 px · 9 per page, restored from the engine";
  });

  await behaviour("folders: 📁 is the view toggle's third stop — the tree is library_folders' levels, walked by keyboard (→ ↓ Enter); a folder lists what query_assets?folder= answers; Backspace is up; the place survives a reload", async () => {
    const tree = page.locator("[data-folder-tree]");
    const items = tree.locator('[role="treeitem"]');
    const crumbs = async () => (await page.locator("[data-folder-crumbs] > button, [data-folder-crumbs] > [aria-current]").allTextContents()).map((t) => t.trim()).join(" / ");
    await page.getByRole("button", { name: "Folders view" }).click();
    await items.first().waitFor({ timeout: 4000 });
    await settled();
    // The top: All libraries (the tree's first row, counting every match), then every library
    // holding an asset under it, counted as the engine counts it.
    const top = await api("GET", "/v1/library/folders");
    const root = await items.first().evaluate((e) => `${e.querySelector(".label")?.textContent} ${e.querySelector(".count")?.textContent} ${e.getAttribute("aria-level")} ${e.getAttribute("aria-expanded")}`);
    const all = top.folders.reduce((n, f) => n + f.recursive, 0);
    if (root !== `All libraries ${all} 1 true`) throw new Error(`the tree's first row is "${root}", not "All libraries ${all} 1 true"`);
    const drawnTop = await items.evaluateAll((els) => els.filter((e) => e.getAttribute("aria-level") === "2").map((e) => `${e.querySelector(".label")?.textContent} ${e.querySelector(".count")?.textContent} ${e.getAttribute("aria-setsize")}`));
    const wantTop = top.folders.map((f) => `${f.name} ${f.recursive} ${top.total}`);
    if (drawnTop.join() !== wantTop.join()) throw new Error(`the tree's libraries are ${drawnTop}; library_folders answers ${wantTop}`);
    if (top.folders.length < 2) throw new Error("the fixture has one library: the view would have stepped into it");
    // The tree is one tab stop; the keyboard walks it: open the first library, step into it, open its first folder, step in, choose.
    const lib = top.folders[0];
    const inLib = await api("GET", `/v1/library/folders?library_id=${lib.library_id}`);
    const pack = inLib.folders[0];
    const inPack = await api("GET", `/v1/library/folders?library_id=${lib.library_id}&path=${encodeURIComponent(pack.path)}`);
    const leaf = inPack.folders[0];
    if (!leaf) throw new Error(`${lib.name}/${pack.name} has no folder to walk into`);
    const stops = await items.evaluateAll((els) => els.filter((e) => e.tabIndex === 0).length);
    if (stops !== 1) throw new Error(`the tree has ${stops} tab stops, not one`);
    await items.first().focus();
    for (const key of ["ArrowDown", "ArrowRight", "ArrowDown", "ArrowRight", "ArrowDown", "Enter"]) {
      await page.keyboard.press(key);
      await page.waitForTimeout(120);
    }
    const focused = await page.evaluate(() => document.activeElement?.getAttribute("data-key"));
    if (focused !== `${lib.library_id}:${leaf.path}`) throw new Error(`focus is on ${focused}, not ${lib.library_id}:${leaf.path}`);
    const want = (await api("GET", `/v1/library/assets?library_ids=${lib.library_id}&folder=${encodeURIComponent(leaf.path)}&limit=500`)).assets.map((a) => a.name).sort();
    await until(`the grid lists ${want.length} assets of ${leaf.path}`, (n) => document.querySelectorAll('[data-screen="library"] [role="gridcell"]').length === n, want.length);
    const shown = (await names()).sort();
    if (shown.join() !== want.join()) throw new Error(`${leaf.path} lists ${shown}; query_assets?folder= answers ${want}`);
    const trail = ["All libraries", lib.name, ...leaf.path.split("/")].join(" / ");
    if ((await crumbs()) !== trail) throw new Error(`the breadcrumb reads "${await crumbs()}", not "${trail}"`);
    if ((await count()) !== `${want.length} ${want.length === 1 ? "asset" : "assets"} · ${lib.name} / ${leaf.path.split("/").join(" / ")}`) throw new Error(`the toolbar counts "${await count()}"`);
    // Kept by the engine, not by the page.
    let stored = await api("GET", "/v1/ui-prefs");
    for (let i = 0; i < 30 && stored.folder?.path !== leaf.path; i++) {
      await page.waitForTimeout(100);
      stored = await api("GET", "/v1/ui-prefs");
    }
    if (stored.layout !== "folders" || stored.folder?.library_id !== lib.library_id || stored.folder?.path !== leaf.path) throw new Error(`the engine kept ${JSON.stringify({ layout: stored.layout, folder: stored.folder })}`);
    // Backspace: up one level — the pack, whose folders are tiles and whose own assets (none) are not listed.
    await page.locator('[data-screen="library"] [role="gridcell"]').first().focus();
    await page.keyboard.press("Backspace");
    await until("the breadcrumb ends at the pack", (name) => document.querySelector("[data-folder-crumbs] [aria-current]")?.textContent?.trim() === name, pack.name);
    const tiles = await page.locator("[data-folder-tile]").evaluateAll((els) => els.map((e) => e.getAttribute("data-folder-tile")));
    if (tiles.join() !== inPack.folders.map((f) => f.path).join()) throw new Error(`the pack's tiles are ${tiles}; library_folders answers ${inPack.folders.map((f) => f.path)}`);
    // A reload with the browser's storage emptied comes back to the same place.
    await page.evaluate(() => {
      localStorage.clear();
      sessionStorage.clear();
    });
    await page.waitForTimeout(600); // the place is written after a pause
    await page.goto(`${origin}/`, { waitUntil: "load" });
    await page.locator("[data-folder-crumbs]").waitFor({ timeout: 4000 });
    await until("the place is restored", (name) => document.querySelector("[data-folder-crumbs] [aria-current]")?.textContent?.trim() === name, pack.name);
    // All libraries: the libraries as tiles, and no asset listed — every asset is in one.
    await page.locator("[data-folder-crumbs]").getByRole("button", { name: "All libraries" }).click();
    await until("the libraries are tiles", (n) => document.querySelectorAll("[data-folder-tile]").length === n && document.querySelectorAll('[data-screen="library"] [role="gridcell"]').length === 0, top.folders.length);
    // Each tile says what it holds as the engine counts it: its folders (when it has any), then its assets.
    const plural = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;
    const wantMeta = top.folders.map((f) => (f.folders > 0 ? `${plural(f.folders, "folder")} · ` : "") + plural(f.recursive, "asset"));
    const metas = await page.locator("[data-folder-tile] .meta").allTextContents();
    if (metas.join() !== wantMeta.join()) throw new Error(`the library tiles say ${metas}; library_folders answers ${wantMeta}`);
    if (!top.folders.some((f) => f.folders > 0)) throw new Error("no library of the fixture holds a folder: the tiles' folder count is not exercised");
    return `${top.folders.length} libraries (tiles: ${metas.join("; ")}); ${lib.name} → ${pack.name} → ${leaf.name} by keyboard lists ${want.length} assets; Backspace, a reload and All libraries land where they say`;
  });

  await behaviour("folders, narrow: under 900 px of its own width the tree folds behind ▤ Folders (DESIGN-GUIDELINES §4 ladder) — opened, it lies over the folder; Escape folds it, focus back on the toggle; wide again, the tree is back", async () => {
    const wide = page.viewportSize();
    const pane = page.locator("[data-folder-tree-pane]");
    const toggle = page.locator("[data-folder-tree-toggle]");
    const shown = (loc) => loc.evaluate((el) => getComputedStyle(el).display !== "none" && el.getBoundingClientRect().width > 0);
    let narrow = 0;
    await page.getByRole("button", { name: "Folders view" }).click();
    await page.locator("[data-folder-tree] [role='treeitem']").first().waitFor({ timeout: 4000 });
    await settled();
    if (!(await shown(pane))) throw new Error("at the contract's width the tree is not drawn");
    if (await shown(toggle)) throw new Error("at the contract's width ▤ Folders is drawn");
    try {
      await page.setViewportSize({ width: 900, height: 700 });
      await until("the tree folds", () => {
        const el = document.querySelector("[data-folder-tree-pane]");
        return !!el && getComputedStyle(el).display === "none";
      });
      if (!(await shown(toggle))) throw new Error("the tree folded but ▤ Folders is not drawn");
      const view = await page.locator("[data-folders-view]").evaluate((el) => el.getBoundingClientRect().width);
      narrow = view;
      await toggle.click();
      await until("the tree opens", () => document.querySelector("[data-folder-tree-pane]")?.getAttribute("data-open") === "true");
      if (!(await shown(pane))) throw new Error("the opened tree is not drawn");
      const over = await pane.evaluate((el) => getComputedStyle(el).position);
      if (over !== "absolute") throw new Error(`the opened tree is laid out ${over}, not over the folder`);
      const after = await page.locator("[data-folders-view]").evaluate((el) => el.getBoundingClientRect().width);
      if (Math.abs(after - view) > 1) throw new Error(`opening the tree changed the view's width ${view} → ${after}: the folder must keep it`);
      const inTree = await page.evaluate(() => document.activeElement?.getAttribute("role"));
      if (inTree !== "treeitem") throw new Error(`focus is on ${inTree}, not in the tree`);
      await page.keyboard.press("Escape");
      await until("Escape folds it", () => document.querySelector("[data-folder-tree-pane]")?.getAttribute("data-open") === "false");
      const back = await page.evaluate(() => document.activeElement?.hasAttribute("data-folder-tree-toggle"));
      if (!back) throw new Error("focus did not go back to ▤ Folders");
    } finally {
      if (wide) await page.setViewportSize(wide);
    }
    await until("wide again, the tree is back", () => {
      const el = document.querySelector("[data-folder-tree-pane]");
      return !!el && getComputedStyle(el).display !== "none";
    });
    if (await shown(toggle)) throw new Error("wide, ▤ Folders is still drawn");
    return `folded in a ${Math.round(narrow)} px view (a 900 × 700 window), opened over the folder, Escape, back when wide`;
  });

  await behaviour("list: virtualised, it draws the rows the page holds in view and keeps the keyboard's place (End reaches the last row)", async () => {
    await page.getByRole("button", { name: "List view" }).click();
    await page.locator(q("list")).waitFor({ timeout: 4000 });
    await settled();
    const all = (await api("GET", "/v1/library/assets?limit=100")).assets.length;
    const frame = page.locator(q("list"));
    const drawn = Number(await frame.getAttribute("data-rows-drawn"));
    const rowcount = Number(await page.locator('[role="grid"]').getAttribute("aria-rowcount"));
    if (rowcount !== all) throw new Error(`aria-rowcount is ${rowcount}, the page holds ${all}`);
    if (drawn < 1 || drawn > all) throw new Error(`${drawn} rows drawn of ${all}`);
    await page.locator('[role="gridcell"]').first().click();
    await page.keyboard.press("End");
    await page.waitForTimeout(150);
    const at = await page.evaluate(() => document.activeElement?.getAttribute("aria-rowindex"));
    if (at !== String(all)) throw new Error(`End put focus on row ${at}, not ${all}`);
    return `${drawn} of ${all} rows drawn; aria-rowcount ${rowcount}; End focuses row ${at}`;
  });

  await behaviour("play: a sound card's ▶ takes the click itself — the card's stretched open action stays under it — and the sound's bytes are fetched", async () => {
    const name = "footstep_grass_03";
    const cell = card(name);
    await cell.hover();
    const fetched = page.waitForResponse((r) => /\/v1\/assets\/\d+\/file$/.test(new URL(r.url()).pathname), { timeout: 4000 });
    // Not forced: Playwright refuses a click another element would receive.
    await cell.getByRole("button", { name: `Play ${name}` }).click({ timeout: 4000 });
    const res = await fetched;
    if (![200, 206].includes(res.status())) throw new Error(`the sound's file answered ${res.status()}`);
    const type = res.headers()["content-type"];
    await cell.getByRole("button", { name: `Play ${name}` }).click({ timeout: 4000 }); // ▶ again pauses
    if (await page.locator("[data-toasts]").getByRole("alert").count()) throw new Error(`playing said: ${await page.locator("[data-toasts]").textContent()}`);
    return `▶ on the card fetched ${res.status()} ${type}; pressed again, paused`;
  });

  await behaviour("jobs: Identify on an asset starts a job, the tray shows it, and it ends there", async () => {
    if (await page.locator("[data-jobs]").count()) throw new Error("the jobs tray is drawn with nothing to report");
    // Not SM_Asset_0117: identifying it clears its recorded failure (R26), which later checks read.
    await card("mesh_export_final2").locator(".open").click({ button: "right" });
    await page.getByRole("menuitem", { name: /^Identify/ }).click();
    const tray = page.locator("[data-jobs]");
    await tray.waitFor({ timeout: 4000 });
    // With no model in the gate's profile (`fixtureEnv`) the pass has little to do: ~0.15 s in a
    // debug build. It used to load the person's SigLIP model, and a 12 s wait still timed out.
    await tray.locator('[data-job][data-state="done"]').waitFor({ timeout: 4000 });
    const said = (await tray.locator("[data-job]").first().textContent()).replace(/\s+/g, " ").trim();
    await tray.locator("[data-jobs-dismiss]").click();
    await until("the tray leaves once dismissed", () => !document.querySelector("[data-jobs]"));
    return `tray: "${said}"; dismissed`;
  });

  await behaviour("export: Export to folder… asks the app for a folder dialog first — refused (the app has no window), the window says so and starts nothing", async () => {
    expected.push("/v1/system/pick-folder"); // 503: a window-less app under an override has no desktop
    const before = (await api("GET", "/v1/jobs")).recent.length;
    const asked = fenced.length;
    await card("Beaver_LowPoly").locator(".open").click({ button: "right" });
    await page.getByRole("menuitem", { name: "Export to folder…" }).click();
    const toast = page.locator("[data-toasts]").getByRole("alert");
    await toast.waitFor({ timeout: 4000 });
    const said = (await toast.first().textContent()).trim();
    const made = fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join();
    if (made !== "/v1/system/pick-folder 503") throw new Error(`Export asked the desktop for: ${made}`);
    if (await page.locator("[data-engine]").count()) throw new Error("one operation's refusal blanked the window");
    const jobs = await api("GET", "/v1/jobs");
    if (jobs.active.length || jobs.recent.length !== before) throw new Error("an export job was started without a destination");
    return `toast: "${said.slice(0, 80)}"`;
  });

  await behaviour("the project switcher: choosing a project makes it the active one, and each project keeps its own tray", async () => {
    const chip = page.locator(q("topbar.project"));
    const cell = card("Beaver_LowPoly");
    await cell.hover();
    await afterFeed(() => stageButton("Beaver_LowPoly", "+ stage").click());
    await until("MyRPG's tray counts 1", (s) => document.querySelector(s)?.textContent === "1 asset", q("staging.count"));
    // A second editor registers itself (as the Unity plugin would): it becomes the active project.
    const second = path.join(sandbox, "projects", "Platformer");
    fs.mkdirSync(path.join(second, "Assets"), { recursive: true });
    await afterFeed(() => api("POST", "/v1/projects/register", { project_path: second, unity_version: "2022.3.10f1", pipeline: "built_in" }));
    await until("the chip names Platformer", (s) => document.querySelector(s)?.textContent?.includes("Platformer"), q("topbar.project"));
    await until("Platformer's tray is empty: the tab, not MyRPG's pick", ([tray, tab]) => !document.querySelector(tray) && !!document.querySelector(tab), [q("staging"), q("staging.tab")]);
    // By keyboard: the chip opens the switcher, Escape closes it and focus returns to the chip.
    await chip.focus();
    await page.keyboard.press("Enter");
    const switcher = page.locator("[data-project-switcher]");
    await switcher.waitFor({ timeout: 4000 });
    await switcher.locator("[data-project]").nth(1).waitFor({ timeout: 4000 });
    const rows = await switcher.locator("[data-project]").evaluateAll((els) => els.map((el) => `${el.querySelector(".title").textContent}${el.getAttribute("aria-current") ? " ✓" : ""}`));
    if (rows.join() !== "Platformer ✓,MyRPG") throw new Error(`the switcher lists ${rows}`);
    // Each row counts its own tray and what was imported into it, as list_projects answers.
    const wire = (await api("GET", "/v1/projects")).projects;
    for (const p of wire) {
      const row = switcher.locator(`[data-project="${p.id}"]`);
      const staged = await row.locator("[data-staged]").count() ? (await row.locator("[data-staged]").textContent()).trim() : null;
      const imported = (await row.locator("[data-imported]").textContent()).trim();
      if (staged !== (p.staged ? `${p.staged} staged` : null) || imported !== `${p.imported} imported`) throw new Error(`${p.name} reads ${staged ?? "no staged badge"} / ${imported}; list_projects answers ${p.staged} / ${p.imported}`);
    }
    if (wire.find((p) => p.name === "MyRPG")?.staged !== 1) throw new Error("list_projects does not count MyRPG's one pick");
    await page.keyboard.press("Escape");
    await switcher.waitFor({ state: "detached", timeout: 4000 });
    if (!(await chip.evaluate((el) => el === document.activeElement))) throw new Error("Escape did not return focus to the chip");
    // Choosing MyRPG switches back, and its pick is still in its tray.
    await chip.click();
    await afterFeed(() => switcher.locator("[data-project]", { hasText: "MyRPG" }).click());
    await until("the chip names MyRPG", (s) => document.querySelector(s)?.textContent?.includes("MyRPG"), q("topbar.project"));
    await until("MyRPG's tray still counts 1", (s) => document.querySelector(s)?.textContent === "1 asset", q("staging.count"));
    return `switched Platformer → MyRPG; trays kept apart (${await trayCount()})`;
  });

  // ---- the switcher's RECENT EXPORTS and the Connect wizard (plan P7 Screens C) ----

  await behaviour("RECENT EXPORTS: the active project's runs as recent_imports answers them; ↩ undo asks, and Escape keeps the run", async () => {
    const chip = page.locator(q("topbar.project"));
    const active = (await api("GET", "/v1/projects")).projects.find((p) => p.is_active);
    // What the switcher asks: the active project's newest four (`recent_imports` `project_id`).
    const runs = (await api("GET", `/v1/history/imports?project_id=${active.id}&limit=4`)).batches;
    if (runs.some((b) => b.project_id !== active.id)) throw new Error("recent_imports?project_id answered another project's run");
    if (!runs.length) throw new Error(`the fixture has no import run into ${active.name} to list`);
    await chip.click();
    const switcher = page.locator("[data-project-switcher]");
    await switcher.locator("[data-project-history]").waitFor({ timeout: 4000 });
    const heading = await switcher.getByText(/^RECENT EXPORTS · /).textContent();
    if (heading.trim() !== `RECENT EXPORTS · ${active.name}`) throw new Error(`the section is headed "${heading}"`);
    const drawn = await switcher.locator("[data-batch]").evaluateAll((els) => els.map((el) => [el.getAttribute("data-batch"), el.querySelector(".label").textContent]));
    const want = runs.map((b) => [b.batch_id, `${b.file_count} ${b.file_count === 1 ? "file" : "files"} → ${b.dest || b.project_name}`]);
    if (JSON.stringify(drawn) !== JSON.stringify(want)) throw new Error(`the rows read ${JSON.stringify(drawn)}; recent_imports answers ${JSON.stringify(want)}`);
    // ↩ undo asks first — the run is not touched until yes (an undo on real data would take the
    // fixture's import records away from every later check; the yes runs in Vitest).
    await switcher.locator(`[data-batch="${runs[0].batch_id}"]`).getByRole("button").click();
    const dialog = page.getByRole("dialog", { name: "Undo this import?" });
    await dialog.waitFor({ timeout: 4000 });
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached", timeout: 4000 });
    const still = (await api("GET", "/v1/history/imports?limit=50")).batches.some((b) => b.batch_id === runs[0].batch_id);
    if (!still) throw new Error("Escape undid the run");
    return `${runs.length} run(s) against recent_imports; undo asked, Escape kept it`;
  });

  await behaviour("Connect wizard: opened by keyboard from the switcher; with no candidates it says why; Browse reaches the seam's 503 and says so; Escape returns to the chip", async () => {
    const chip = page.locator(q("topbar.project"));
    await chip.focus();
    await page.keyboard.press("Enter");
    const switcher = page.locator("[data-project-switcher]");
    const connect = switcher.getByRole("button", { name: /Connect Unity project/ });
    await connect.waitFor({ timeout: 4000 });
    if (await connect.isDisabled()) throw new Error("Connect is disabled");
    await connect.focus();
    await page.keyboard.press("Enter");
    const wizard = page.getByRole("dialog", { name: "Connect a Unity project" });
    await wizard.waitFor({ timeout: 4000 });
    // The gate's profile is not the person's own: project_candidates does not look, and step 1 says so.
    const found = await api("GET", "/v1/projects/candidates");
    if (found.searched !== false || found.candidates.length !== 0) throw new Error(`project_candidates looked on the gate's profile: ${JSON.stringify(found)}`);
    // The line says "Looking for Unity projects…" until project_candidates answers.
    await wizard.locator("[data-connect-none]").getByText("does not look for Unity projects on this profile").waitFor({ timeout: 4000 });
    const none = (await wizard.locator("[data-connect-none]").textContent()).trim();
    // Focus starts on Browse (nothing else to choose); Enter asks the app for a folder.
    const focused = await page.evaluate(() => document.activeElement?.textContent?.trim());
    if (focused !== "⌕ Browse elsewhere…") throw new Error(`focus starts on "${focused}"`);
    expected.push("/v1/system/pick-folder");
    const before = fenced.length;
    await page.keyboard.press("Enter");
    await page.locator("[data-toasts]").getByRole("alert").first().waitFor({ timeout: 4000 });
    const asked = fenced.slice(before).filter((f) => f.pathname.endsWith("/pick-folder"));
    if (asked.length !== 1 || asked[0].status !== 503) throw new Error(`the folder dialog was asked ${asked.length} time(s), answered ${asked.map((a) => a.status)}`);
    if ((await wizard.getAttribute("data-connect")) !== "pick") throw new Error("the wizard left step 1 without a folder");
    await page.keyboard.press("Escape");
    await wizard.waitFor({ state: "detached", timeout: 4000 });
    if (!(await chip.evaluate((el) => el === document.activeElement))) throw new Error("Escape did not return focus to the chip");
    return `project_candidates searched: false → "${none.slice(0, 60)}…"; Browse → 503 said; Escape → chip`;
  });

  await behaviour("the failed filter: ⚑ APPRAISAL's chip lists what query_assets?failed=true answers, the bar shows it, and its ✕ brings the 19 back", async () => {
    const answer = await api("GET", "/v1/library/assets?failed=true&limit=500");
    // The fixture records a failed stage (SM_Asset_0117's visual_embed): an empty answer would pass silently.
    if (answer.total < 1) throw new Error("query_assets?failed=true answers nothing — the fixture's failed stage is missing");
    await page.locator(q("library.filters")).click();
    await page.locator(q("filters")).getByRole("group", { name: "Appraisal" }).getByRole("button").click();
    const want = `${answer.total} ${answer.total === 1 ? "asset" : "assets"}`;
    await until(`the result counts ${want}`, ([s, w]) => document.querySelector(s)?.textContent?.startsWith(w), [q("library.toolbar.count"), want]);
    const listed = (await names()).sort();
    const expectedNames = answer.assets.map((a) => a.name).sort();
    if (listed.join() !== expectedNames.join()) throw new Error(`the grid lists ${listed}; the engine answers ${expectedNames}`);
    await page.keyboard.press("Escape");
    const token = page.locator('[data-active-filters] [data-axis="failed"]');
    await token.waitFor({ timeout: 4000 });
    await token.getByRole("button").click();
    await until("all 19 again", (s) => document.querySelector(s)?.textContent?.startsWith("19 assets"), q("library.toolbar.count"));
    return `${answer.total} failed asset(s) (${expectedNames.join(", ") || "none"}); the chip off again`;
  });

  // ---- Favorites (plan P7 Screens A, item 2; UI-SPEC §0.3) ----

  const starredCount = () => text(q("favorites.count"));

  await behaviour("favorites: starred assets are listed and counted; unstarring one here takes it off the screen; F toggles the lead", async () => {
    for (const name of ["Fern_Cluster_01", "Cart_Wooden"]) await star(name);
    await goTo("Favorites");
    await until("two cards, counted 2", (s) => document.querySelectorAll('[data-screen="favorites"] [role="gridcell"]').length === 2 && document.querySelector(s)?.textContent?.trim() === "2 starred", q("favorites.count"));
    if ((await names()).join() !== "Cart_Wooden,Fern_Cluster_01") throw new Error(`Favorites lists ${await names()}`);
    // It is the Library's card: the inspector opens on it, and the keys act on it.
    await card("Cart_Wooden").locator(".open").click();
    await page.locator(q("inspector")).waitFor({ timeout: 4000 });
    await afterFeed(() => page.keyboard.press("f"));
    await until("Cart_Wooden has left, 1 starred", (s) => document.querySelectorAll('[data-screen="favorites"] [role="gridcell"]').length === 1 && document.querySelector(s)?.textContent?.trim() === "1 starred", q("favorites.count"));
    await star("Fern_Cluster_01", "Remove from Favorites");
    await until("nothing starred: the empty state", (s) => !!document.querySelector(s), q("favorites.empty"));
    if ((await starredCount()).trim() !== "0 starred") throw new Error(`the head counts "${await starredCount()}"`);
    // The grid is one tab stop, as in the Library; with nothing in it, the way out is the button.
    await page.locator(q("favorites.empty.action")).focus();
    await page.keyboard.press("Enter");
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    await until("the Library, all 19", (s) => document.querySelector(s)?.textContent?.startsWith("19 assets"), q("library.toolbar.count"));
    return "2 starred → F unstars the lead (1) → ★ off (0, empty state) → Browse Library";
  });

  await behaviour("favorites: the grid is one tab stop with the Library's keys, and staging works from it", async () => {
    for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]) await star(name);
    await goTo("Favorites");
    await page.locator('[data-screen="favorites"] [role="gridcell"]').nth(2).waitFor({ timeout: 4000 });
    const stops = await page.locator('[data-screen="favorites"] [role="grid"] [tabindex="0"]').count();
    if (stops !== 1) throw new Error(`the grid has ${stops} tab stops`);
    await page.locator('[data-screen="favorites"] [role="gridcell"][tabindex="0"]').focus();
    await page.keyboard.press("ArrowRight");
    const focused = await page.evaluate(() => document.activeElement?.closest('[role="gridcell"]')?.querySelector(".open")?.textContent);
    if (focused !== "Rock_Mossy_03") throw new Error(`→ moved focus to ${focused}`);
    await card("Rock_Mossy_03").hover();
    await afterFeed(() => stageButton("Rock_Mossy_03", "+ stage").click());
    await until("the tray counts 1", (s) => document.querySelector(s)?.textContent === "1 asset", q("staging.count"));
    return "one tab stop; → moves the lead; staged from Favorites";
  });

  // ---- Identify (plan P7 Screens A, item 4; UI-SPEC §3) ----

  await behaviour("identify: the backlog is counted and placed by library; a card is the Library's without its stage button, and the inspector identifies one asset", async () => {
    await goTo("Identify");
    await page.locator('[data-screen="identify"] [role="gridcell"]').nth(4).waitFor({ timeout: 4000 });
    if ((await text(q("identify.count"))).replace(/\s+/g, " ").trim() !== "5 unidentified") throw new Error(`the head counts "${await text(q("identify.count"))}"`);
    const lines = await page.locator("[data-identify-where] li").evaluateAll((els) => els.map((el) => `${el.querySelector(".label").textContent} ${el.querySelector(".figure").textContent}`));
    const want = (await api("GET", "/v1/identify/progress")).libraries.filter((l) => l.remaining > 0).sort((a, b) => b.remaining - a.remaining || a.name.localeCompare(b.name)).map((l) => `${l.name} ${l.remaining}`);
    if (lines.join() !== want.join()) throw new Error(`where the backlog is: ${lines} — the engine says ${want}`);
    const listed = await names();
    if (listed.length !== 5) throw new Error(`the session set lists ${listed}`);
    const cell = card(listed[0]);
    await cell.hover();
    if (await cell.locator("button", { hasText: "stage" }).count()) throw new Error("an Identify card offers the stage button");
    // Nor does its context menu: Stage is left out here, as it is on the card.
    await cell.locator(".open").click({ button: "right" });
    await page.getByRole("menuitem", { name: /^Identify/ }).waitFor({ timeout: 4000 });
    if (await page.getByRole("menuitem", { name: /^(Stage|Unstage)$/ }).count()) throw new Error("Identify's context menu offers Stage");
    await page.keyboard.press("Escape");
    const stops = await page.locator('[data-screen="identify"] [role="grid"] [tabindex="0"]').count();
    if (stops !== 1) throw new Error(`the grid has ${stops} tab stops`);
    await cell.locator(".open").click();
    const now = page.locator(q("inspector")).getByRole("button", { name: /Identify now/ });
    await now.waitFor({ timeout: 4000 });
    await now.click();
    const tray = page.locator("[data-jobs]");
    await tray.locator('[data-job][data-state="done"]').waitFor({ timeout: 12_000 }); // the writer's turn, then the pass
    return `5 unidentified · ${lines.join(", ")} · no stage on a card · Identify now ran as a job`;
  });

  // With no model in the gate's profile (`fixtureEnv`) a pass over the fixture ends in a fraction of
  // a second — too quickly to watch it run. These two checks used to watch it, and could only
  // because the engine loaded the person's own SigLIP model (plan P7 Screens E). The running row
  // is Vitest's (IdentifyScreen.test.ts); here the pass's outcome, and the paused row — a state
  // that holds still — with ▶ Resume pressed for real.
  await behaviour("identify: ✦ Appraise on a library — by keyboard — runs a pass as a job, asks no cloud question, and Identify all is offered again once it ends", async () => {
    await goTo("Identify");
    const where = page.locator("[data-identify-where]");
    await where.waitFor({ timeout: 4000 });
    const first = where.locator("li").first();
    const name = (await first.locator(":scope > .label").textContent()).trim();
    const known = new Set([...(await api("GET", "/v1/jobs")).active, ...(await api("GET", "/v1/jobs")).recent].map((j) => j.job_id));
    await first.getByRole("button", { name: `Appraise ${name}` }).focus();
    await page.keyboard.press("Enter");
    // No model in the gate's profile, so nothing is sent anywhere: no cloud question is asked.
    if (await page.getByRole("dialog", { name: "Send assets to the cloud tagger?" }).count()) throw new Error("a local run asked the cloud question");
    let job = null;
    for (let i = 0; i < 40 && !job; i++) {
      const jobs = await api("GET", "/v1/jobs");
      job = [...jobs.active, ...jobs.recent].find((j) => !known.has(j.job_id) && ["identify", "appraise"].includes(j.kind) && ["done", "error", "cancelled"].includes(j.state)) ?? null;
      if (!job) await page.waitForTimeout(100);
    }
    if (!job) throw new Error("✦ Appraise started no pass that ended within 4 s");
    if (job.state !== "done") throw new Error(`the pass ended ${job.state}: ${job.error}`);
    await until("Identify all is offered again", (s) => document.querySelector(s)?.textContent?.trim() === "✦ Identify all (5)", q("identify.all"));
    return `${name}: "${job.label}" ${job.state} · no cloud question · Identify all (5) again`;
  });

  await behaviour("identify: paused, the head says so and offers ▶ Resume — by keyboard — which resume_identify answers; Stop, with no pass to stop, says why in words", async () => {
    await api("POST", "/v1/identify/pause");
    try {
      await goTo("Identify");
      const head = page.locator(q("screen.head"));
      const row = head.locator(q("identify.run"));
      await row.filter({ hasText: "Paused" }).waitFor({ timeout: 4000 });
      const said = (await row.textContent()).replace(/\s+/g, " ").trim();
      if (!said.startsWith("Paused — what is appraised stays appraised")) throw new Error(`the head says "${said}"`);
      const stop = head.getByRole("button", { name: "Stop", exact: true });
      if (await stop.isDisabled()) {
        const why = await stop.getAttribute("title");
        if (!why || !(await head.textContent()).includes(why)) throw new Error(`Stop is disabled without its reason in words (title: ${why})`);
      }
      await head.getByRole("button", { name: "▶ Resume", exact: true }).focus();
      await page.keyboard.press("Enter");
      await page.locator(q("identify.run")).waitFor({ state: "detached", timeout: 4000 }); // the run's row goes; the last pass's bar may stay
      const progress = await api("GET", "/v1/identify/progress");
      if (progress.paused) throw new Error("▶ Resume did not lift the pause");
      return `"${said.slice(0, 45)}…" · Stop explained · Resume (Enter) → identify_progress paused: false`;
    } finally {
      await api("POST", "/v1/identify/resume");
    }
  });

  await behaviour("identify: stages that failed are counted by stage, an asset's reasons are in its inspector, and Retry — there and for all — asks the engine to try again", async () => {
    // A pass over the fixture's backlog: three of its models are files no loader can read.
    await api("POST", "/v1/identify/backlog", {});
    for (let i = 0; i < 40 && (await api("GET", "/v1/jobs")).active.length > 0; i++) await page.waitForTimeout(300);
    const wire = await api("GET", "/v1/identify/progress");
    if (!wire.failed_assets) throw new Error("the pass recorded no failed stage on the fixture — this check has nothing to read");
    await goTo("Identify");
    const notice = page.locator("[data-identify-failed]");
    await notice.waitFor({ timeout: 4000 });
    const said = (await notice.textContent()).replace(/\s+/g, " ").trim();
    const perStage = wire.stage_failures.reduce((n, c) => n + c.count, 0);
    if (!said.startsWith(`! ${wire.failed_assets} ${wire.failed_assets === 1 ? "asset" : "assets"} could not be fully appraised`) || !said.includes(`Visual search ${perStage}`)) throw new Error(`the notice reads "${said}"; the engine says ${wire.failed_assets} assets, ${JSON.stringify(wire.stage_failures)}`);
    // One of them, in its inspector: a line per failed stage, with the engine's reason.
    const first = (await api("GET", "/v1/identify/failures")).failures[0];
    const detail = await api("GET", `/v1/assets/${first.asset_id}/detail`);
    await card(first.name).locator(".open").click();
    const problems = page.locator(q("inspector")).locator("[data-stage-failures]");
    await problems.waitFor({ timeout: 4000 });
    const lines = await problems.locator("li").allTextContents();
    if (lines.length !== detail.stage_failures.length || !lines[0].includes(first.reason)) throw new Error(`the inspector lists ${JSON.stringify(lines)}; the engine says ${JSON.stringify(detail.stage_failures)}`);
    // Retry, with the keyboard: that asset's failures are cleared for another try.
    await problems.getByRole("button", { name: "Retry", exact: true }).focus();
    await page.keyboard.press("Enter");
    await page.locator("[data-toasts]").getByRole("status").filter({ hasText: /Retrying 1 failed stage/ }).waitFor({ timeout: 4000 });
    // Retry failed, for everything still recorded (the lane may already have failed that one again).
    const left = (await api("GET", "/v1/identify/progress")).failed_assets;
    if (left > 0) {
      await notice.locator("[data-identify-retry]").click();
      await page.locator("[data-toasts]").getByRole("status").filter({ hasText: /Retrying \d+ failed stages?|Nothing was waiting/ }).last().waitFor({ timeout: 4000 });
    }
    return `"${said.slice(0, 96)}…" · ${first.name}: ${lines[0].slice(0, 70)} · retried`;
  });

  // ---- Stats (plan P7 Screens A, item 6; UI-SPEC §8.1) ----

  await behaviour("stats: the tiles and breakdowns are library_stats' figures; a pack, a heaviest asset and an insight each lead where they say — by keyboard", async () => {
    await goTo("Stats");
    await page.locator(q("stats.insight")).waitFor({ timeout: 4000 });
    const wire = await api("GET", "/v1/library/stats");
    const tiles = await page.locator(`${q("stats.tiles")} > div`).evaluateAll((els) => els.map((el) => [...el.children].map((c) => c.textContent.trim())));
    const pct = Math.round((wire.identified / wire.total_assets) * 100);
    const want = [String(wire.total_assets), `${wire.libraries} libraries · ${wire.packs} packs`, `${(wire.triangles_total / 1000).toFixed(1)}k`, `${wire.models} models`, `${pct}%`, `${wire.unidentified} remaining`];
    const drawn = tiles.flat();
    const missing = want.filter((w) => !drawn.includes(w));
    if (missing.length) throw new Error(`the tiles ${JSON.stringify(tiles)} do not say ${missing.join(", ")}`);
    const packs = await page.locator(`${q("stats.packs")} button`).evaluateAll((els) => els.map((el) => el.querySelector(".label").textContent));
    if (packs.join() !== wire.by_pack.map((p) => p.name).join()) throw new Error(`packs drawn ${packs}; the engine answered ${wire.by_pack.map((p) => p.name)}`);
    const heavy = await page.locator(`${q("stats.heaviest")} button .title`).allTextContents();
    if (heavy.join() !== wire.heaviest.map((a) => a.name).join()) throw new Error(`heaviest drawn ${heavy}`);
    // Each heaviest line ends with its description when it has one (heaviest_descriptions).
    const lines = await page.locator(`${q("stats.heaviest")} button .detail`).allTextContents();
    const described = (wire.heaviest_descriptions ?? []).map((d, i) => (d ? lines[i]?.endsWith(` — ${d}`) || lines[i] === d : !lines[i]?.includes(" — ")));
    if (described.includes(false)) throw new Error(`the heaviest lines ${JSON.stringify(lines)} do not end with ${JSON.stringify(wire.heaviest_descriptions)}`);
    // The model with the most triangles (most_triangles): its insight, and View → is the Library on it.
    const lead = wire.most_triangles;
    if (!lead) throw new Error("the fixture's models have triangles, but library_stats named no model with the most");
    const said = `${lead.asset.name} alone is ${lead.percent}% of all triangles in the library.`;
    const insight = page.locator(q("stats.insights")).locator(".note").filter({ hasText: said });
    if ((await insight.count()) !== 1) throw new Error(`no insight says "${said}"`);
    await insight.getByRole("button", { name: "View →" }).focus();
    await page.keyboard.press("Enter");
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    await page.locator(q("inspector.name")).filter({ hasText: lead.asset.name }).waitFor({ timeout: 4000 });
    await goTo("Stats");
    await page.locator(q("stats.insight")).waitFor({ timeout: 4000 });
    // A pack's line, with the keyboard: its Pack stats (UI-SPEC §15) — and the modal's Browse → is
    // the way to the Library on that pack.
    await page.locator(`${q("stats.packs")} button`).first().focus();
    await page.keyboard.press("Enter");
    const modal = page.getByRole("dialog");
    await modal.waitFor({ timeout: 4000 });
    if (!(await modal.textContent()).includes(packs[0])) throw new Error(`the modal a pack's line opened is not ${packs[0]}'s`);
    await modal.getByRole("button", { name: /Browse/ }).first().click();
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    await until(`the Library shows ${packs[0]}`, ([s, name, n]) => document.querySelector(s)?.textContent === `${n} ${n === 1 ? "asset" : "assets"} · ${name}`, [q("library.toolbar.count"), packs[0], wire.by_pack[0].count]);
    // A heaviest asset: the Library with it selected.
    await goTo("Stats");
    await page.locator(`${q("stats.heaviest")} button`).first().click();
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    await page.locator(q("inspector.name")).filter({ hasText: heavy[0] }).waitFor({ timeout: 4000 });
    // An insight: where it says.
    await goTo("Stats");
    await page.locator(q("stats.insights")).getByRole("button", { name: "Identify →" }).click();
    await page.locator('[data-screen="identify"]').waitFor({ timeout: 4000 });
    return `${want[0]} assets · ${want[2]} tris · ${want[4]} identified · ${packs.length} packs · "${said}" → ${lead.asset.name} in the inspector · pack → Library, ${heavy[0]} → inspector, insight → Identify`;
  });

  await behaviour("library: a card's pack name, and a list row's, open that pack's Pack stats (UI-SPEC §15) — Packages with the modal up", async () => {
    const opened = [];
    for (const layout of ["Grid view", "List view"]) {
      await page.getByRole("button", { name: layout }).click();
      const link = page.locator('[data-screen="library"] button[title="Open pack stats"]').first();
      await link.waitFor({ timeout: 4000 });
      const name = (await link.textContent()).trim();
      await link.click();
      const modal = page.getByRole("dialog");
      await modal.waitFor({ timeout: 4000 });
      await page.locator('[data-screen="packages"]').waitFor({ timeout: 4000 });
      if (!(await modal.textContent()).includes(name)) throw new Error(`the modal ${layout} opened is not ${name}'s`);
      await page.keyboard.press("Escape");
      await modal.waitFor({ state: "detached", timeout: 4000 });
      opened.push(name);
      await goTo("Library");
    }
    await page.getByRole("button", { name: "Grid view" }).click();
    return `card → ${opened[0]}, list row → ${opened[1]}: Pack stats on Packages`;
  });

  await behaviour("stats: ◉ Tag Graph — by keyboard — counts tag_graph's tags, links and assets in the head, names every tag and asset it draws, says the Unidentified left out, and a tag walked to and pressed opens the Library on that tag", async () => {
    await goTo("Stats");
    const toggle = page.locator("[data-stats-view]");
    await toggle.getByRole("button", { name: "◉ Tag Graph" }).focus();
    await page.keyboard.press("Enter");
    const wire = await api("GET", "/v1/library/tag-graph");
    const line = page.locator("[data-graph-line]");
    await line.waitFor({ timeout: 4000 });
    const n = (v, one, many) => `${v.toLocaleString("en-US")} ${v === 1 ? one : many}`;
    // Links as the prototype counts its edges: each asset's tags, and the dependencies between two assets sent (tag pairs from an engine that sends no assets).
    const sent = new Set((wire.assets ?? []).map((a) => a.id));
    const links = wire.assets ? wire.assets.reduce((s, a) => s + a.tags.length, 0) + wire.dependency_edges.filter((e) => sent.has(e.from) && sent.has(e.to)).length : wire.links.length;
    const want = `${n(wire.tags.length, "tag", "tags")} · ${n(links, "link", "links")} · ${n(wire.asset_count, "asset", "assets")}`;
    if ((await line.textContent()).trim() !== want) throw new Error(`the head reads "${await line.textContent()}"; tag_graph answers "${want}"`);
    if (wire.tags.length === 0) throw new Error("the fixture's tag graph has no tags to draw");
    const stage = page.locator("[data-graph-stage]");
    const named = await stage.locator('[role="option"]').allTextContents();
    const top = [...wire.tags].sort((a, b) => b.count - a.count || a.value.localeCompare(b.value)).slice(0, 160);
    // Then each asset sent that carries a tag drawn (at most 400), in the engine's order: name · type · its tags.
    const TYPE = { model_3d: "Model", texture: "Texture", audio: "Sound", image: "Image", sprite: "Sprite", material: "Material", font: "Font" };
    const drawnTags = new Set(top.map((t) => t.id));
    const assetsNamed = (wire.assets ?? []).filter((a) => a.tags.some((id) => drawnTags.has(id))).slice(0, 400).map((a) => `${a.name} · ${TYPE[a.media_type] ?? a.media_type} · ${n(a.tags.length, "tag", "tags")}`);
    const wantNamed = [...top.map((t) => `${t.namespace}:${t.value} · ${n(t.count, "asset", "assets")}`), ...assetsNamed];
    if (named.join("|") !== wantNamed.join("|")) throw new Error(`the graph names ${named.slice(0, 3)}… (${named.length}); tag_graph's tags and assets are ${wantNamed.slice(0, 3)}… (${wantNamed.length})`);
    if (wire.assets && assetsNamed.length === 0) throw new Error("tag_graph sends no tagged asset the graph can draw — the fixture's identified assets carry tags");
    if (wire.unidentified > 0) await page.locator("[data-graph-footnote]").getByText(`${wire.unidentified} Unidentified`).waitFor({ timeout: 4000 });
    // The canvas is drawn (a debug build's first frame), and one tab stop: → walks to the first tag, Enter searches it.
    if (!(await page.locator("[data-graph-canvas]").evaluate((c) => c.width > 0 && c.height > 0))) throw new Error("the graph's canvas has no size");
    await stage.focus();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Enter");
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    const tagged = (await api("GET", `/v1/library/assets?limit=500&tags=${encodeURIComponent(top[0].value)}`)).assets.length;
    const count = `${tagged} ${tagged === 1 ? "asset" : "assets"}`;
    await until(`the Library lists ${count} tagged ${top[0].value}`, ([w, s]) => document.querySelector(s)?.textContent?.startsWith(w), [count, q("library.toolbar.count")]);
    // An asset: walked to (past every tag) and pressed — the Library on it, selected (as a heaviest asset opens).
    await goTo("Stats");
    await toggle.getByRole("button", { name: "◉ Tag Graph" }).click();
    await line.waitFor({ timeout: 4000 });
    await stage.focus();
    for (let i = 0; i <= top.length; i++) await page.keyboard.press("ArrowRight");
    const walkedTo = await stage.evaluate((el) => document.getElementById(el.getAttribute("aria-activedescendant") ?? "")?.textContent ?? null);
    if (walkedTo !== assetsNamed[0]) throw new Error(`walking past the ${top.length} tags reached "${walkedTo}", not the first asset "${assetsNamed[0]}"`);
    await page.keyboard.press("Enter");
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    const opened = assetsNamed[0].split(" · ")[0];
    try {
      await page.locator(q("inspector.name")).filter({ hasText: opened }).waitFor({ timeout: 4000 });
    } catch {
      const seen = await page.evaluate(([s]) => ({ inspector: document.querySelector(s)?.textContent ?? null, search: document.querySelector('[data-anchor="topbar.search"] input')?.value ?? null }), [q("inspector.name")]);
      throw new Error(`${opened} was pressed in the graph; the Library shows ${JSON.stringify(seen)}`);
    }
    return `"${want}" · ${top.length} tags and ${assetsNamed.length} assets named · footnote ${wire.unidentified} · → Enter: ${top[0].value} → "${count}" · asset ${opened} → the Library on it`;
  });

  // ---- Duplicates (plan P7 Screens A, item 5; UI-SPEC §5) ----

  await behaviour("duplicates: the pane names the keeper against the member; Merge tags answers; Remove duplicate — by keyboard — asks, removes the member alone, the row stays with its outcome, and Undo opens it again; Keep both is the engine's, so it survives a reload", async () => {
    await goTo("Duplicates");
    const review = page.locator("[data-review]");
    await review.waitFor({ timeout: 4000 });
    const wire = (await api("GET", "/v1/duplicates")).groups[0];
    const keeper = wire.assets.find((a) => a.id === wire.keeper_id).name;
    const dupe = wire.assets.find((a) => a.id !== wire.keeper_id).name;
    const drawn = await review.locator("figure").evaluateAll((els) => els.map((el) => `${el.querySelector(".cut").textContent}${el.querySelector(".ribbon") ? " ★" : ""}`));
    if (drawn.join() !== `${keeper} ★,${dupe}`) throw new Error(`the pane draws ${drawn}; the engine's keeper is ${keeper}`);
    if ((await page.locator(q("duplicates.group.reason")).textContent()).trim() !== wire.reason) throw new Error("the reason line is not the engine's");
    // A near group's row says how alike the engine measured it (IDENTIFICATION-AND-SEARCH §8).
    for (const near of (await api("GET", "/v1/duplicates?kind=near")).groups) {
      if (typeof near.similarity !== "number" || !near.reason.includes(`${near.similarity}% similar`)) throw new Error(`near group ${near.key} answers similarity ${near.similarity}, reason ${near.reason}`);
      const line = (await page.locator(`[data-group="${near.kind}:${near.key}"]`).textContent()).replace(/\s+/g, " ");
      if (!line.includes(`near-identical · ${near.similarity}%`)) throw new Error(`the near row reads "${line.trim()}", not near-identical · ${near.similarity}%`);
    }
    const row = page.locator(`[data-group="${wire.kind}:${wire.key}"]`);
    // The Library row is each side's own library (asset_detail).
    const libraries = await Promise.all(wire.assets.map(async (a) => (await api("GET", `/v1/assets/${a.id}/detail`)).library.name));
    const libraryRow = await review.locator('[role="row"]').filter({ hasText: "Library" }).locator('[role="cell"]').allTextContents();
    if (libraryRow.join() !== libraries.join()) throw new Error(`the Library row reads ${libraryRow}, the engine says ${libraries}`);
    // Merge tags is answered either way: tags written to the keeper, or "nothing to merge".
    const before = (await api("GET", `/v1/assets/${wire.keeper_id}/detail`)).tags.length;
    await page.locator(q("duplicates.merge")).click();
    const merged = page.locator("[data-toasts]").getByRole("status").filter({ hasText: /Merged \d+ tags? onto|Nothing to merge/ });
    await merged.waitFor({ timeout: 4000 });
    const said = (await merged.first().textContent()).trim();
    const after = (await api("GET", `/v1/assets/${wire.keeper_id}/detail`)).tags.length;
    if (/^Merged/.test(said) ? after <= before : after !== before) throw new Error(`"${said}", but the keeper went from ${before} to ${after} tags`);
    // Remove duplicate, by keyboard: the question, then only the member shown leaves.
    await page.locator(q("duplicates.trash")).focus();
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("dialog", { name: "Remove the duplicate from the library?" });
    await dialog.waitFor({ timeout: 4000 });
    if (!(await dialog.textContent()).includes(dupe) || !(await dialog.textContent()).includes(`${keeper} stays`)) throw new Error("the question does not name the duplicate and the keeper");
    await afterFeed(() => dialog.getByRole("button", { name: "Remove", exact: true }).click());
    await until("the row stays, with its outcome, and the pane says there is nothing left", () => document.querySelector('[data-screen="duplicates"]')?.textContent?.includes("No duplicates left to review."));
    if (!(await row.textContent()).includes("✓ removed 1")) throw new Error(`the row reads "${await row.textContent()}"`);
    if ((await page.locator('[data-screen="duplicates"] [role="progressbar"]').getAttribute("aria-label")) !== "1 / 1 groups reviewed") throw new Error("the head does not count the decision");
    const live = (await api("GET", "/v1/library/assets?limit=500")).assets.map((a) => a.name);
    if (live.includes(dupe) || !live.includes(keeper)) throw new Error("the wrong member left the library");
    if (await badge("Duplicates")) throw new Error("the Duplicates row still shows a count");
    const toast = page.locator("[data-toasts]").getByRole("status").filter({ hasText: `Removed ${dupe}` });
    await afterFeed(() => toast.getByRole("button", { name: "Undo" }).click());
    await review.waitFor({ timeout: 4000 });
    if (!(await row.textContent()).includes("×2")) throw new Error("Undo did not open the group again");
    // Keep both: the engine keeps the pair; the row stays decided; a reload lists nothing to review.
    await afterFeed(() => page.locator(q("duplicates.keep")).click());
    await until("the kept group's row says so", (sel) => document.querySelector(sel)?.textContent?.includes("✓ kept both"), `[data-group="${wire.kind}:${wire.key}"]`);
    if ((await api("GET", "/v1/duplicates")).groups.length) throw new Error("the engine still lists the kept group");
    await page.reload({ waitUntil: "load" });
    await goTo("Duplicates");
    await page.locator('[data-screen="duplicates"]').getByText("No duplicates left to review.").waitFor({ timeout: 4000 });
    return `${keeper} ★ + ${dupe} · "${said.slice(0, 50)}" · removed ${dupe} (asked first; row ✓ removed 1) · Undo opened it · Keep both kept after a reload`;
  });

  // ---- Compare and SIMILAR IN YOUR HOARD (UI-SPEC §13; plan 2026-11-23-v2-conform-1 §2) ----

  await behaviour("compare: two picks open it; Keep right is the Remove intent on the other — asked first, the kept one is the lead, Undo brings the other back", async () => {
    for (const name of ["Rock_Mossy_03", "Rock_Mossy_L"]) await pick(card(name));
    const pane = page.locator(q("compare"));
    await pane.waitFor({ timeout: 4000 });
    const width = await pane.evaluate((el) => el.getBoundingClientRect().width);
    if (Math.abs(width - 461) > 1) throw new Error(`the compare column is ${width} px, not 460 and its hairline`);
    const picked = await pane.locator("[data-pick]").evaluateAll((els) => els.map((el) => el.querySelector(".cut").textContent));
    if (picked.join() !== "Rock_Mossy_03,Rock_Mossy_L") throw new Error(`the columns are ${picked}`);
    await pane.getByRole("button", { name: "Keep right" }).click();
    const dialog = page.getByRole("dialog", { name: "Remove from the library?" });
    await dialog.waitFor({ timeout: 4000 });
    if (!(await dialog.textContent()).includes("Rock_Mossy_03")) throw new Error("the question does not name the pick that goes");
    await afterFeed(() => dialog.getByRole("button", { name: "Remove", exact: true }).click());
    await pane.waitFor({ state: "detached", timeout: 4000 });
    await until("the inspector describes the kept one", (s) => document.querySelector(s)?.textContent === "Rock_Mossy_L", q("inspector.name"));
    const live = (await api("GET", "/v1/library/assets?limit=500")).assets.map((a) => a.name);
    if (live.includes("Rock_Mossy_03") || !live.includes("Rock_Mossy_L")) throw new Error("the wrong pick left the library");
    const toast = page.locator("[data-toasts]").getByRole("status").filter({ hasText: "Removed Rock_Mossy_03" });
    await afterFeed(() => toast.getByRole("button", { name: "Undo" }).click());
    await card("Rock_Mossy_03").waitFor({ timeout: 4000 });
    return `460 px; Keep right asked, removed Rock_Mossy_03, kept Rock_Mossy_L as the lead; Undo`;
  });

  await behaviour("compare: three or four picks are offered as ⇔ Compare N, and open only when asked; a pick's ✕ takes it out", async () => {
    for (const name of ["Beaver_LowPoly", "Rock_Mossy_03", "Rock_Mossy_L"]) await pick(card(name));
    const offer = page.locator("[data-bulk-compare]");
    await offer.waitFor({ timeout: 4000 });
    if ((await offer.textContent()).trim() !== "⇔ Compare 3") throw new Error(`the bulk bar offers "${await offer.textContent()}"`);
    if (await page.locator(q("compare")).count()) throw new Error("three picks opened Compare by themselves");
    await offer.click();
    const pane = page.locator(q("compare"));
    await pane.waitFor({ timeout: 4000 });
    const width = await pane.evaluate((el) => el.getBoundingClientRect().width);
    if (Math.abs(width - 581) > 1) throw new Error(`three picks: the column is ${width} px, not 580 and its hairline`);
    await pane.getByRole("button", { name: "Take Beaver_LowPoly out of the comparison" }).click();
    await until("two picks are left side by side", (s) => document.querySelectorAll(`${s} [data-pick]`).length === 2, q("compare"));
    return "⇔ Compare 3 → 580 px; ✕ → two picks";
  });

  await behaviour("similar in your hoard: the inspector lists the engine's three nearest with their match %, a row opens that asset, ⌕ Find similar → is the Library ranked against it", async () => {
    const id = Number(await card("Beaver_LowPoly").getAttribute("data-id"));
    const answer = await api("GET", `/v1/library/similar/${id}?limit=3`);
    await card("Beaver_LowPoly").locator(".open").click();
    const section = page.locator("[data-similar-section]");
    await section.waitFor({ timeout: 4000 });
    const rows = await section.locator("[data-similar]").evaluateAll((els) => els.map((el) => [el.querySelector(".name").textContent, el.querySelector(".match").textContent]));
    const want = answer.assets.map((a, i) => [a.name, `${Math.round(Math.max(0, Math.min(1, answer.scores[i])) * 100)}%`]);
    if (JSON.stringify(rows) !== JSON.stringify(want)) throw new Error(`the section lists ${JSON.stringify(rows)}, the engine ${JSON.stringify(want)}`);
    await section.locator("[data-similar]").first().click();
    await until("the inspector describes the neighbour", (n) => document.querySelector('[data-anchor="inspector.name"]')?.textContent === n, want[0][0]);
    await page.locator("[data-similar-section]").getByRole("button", { name: "⌕ Find similar →" }).click();
    await page.locator('[data-screen="similar"] [data-similar-head]').waitFor({ timeout: 4000 });
    if (!(await page.locator("[data-similar-head]").textContent()).includes(`Similar to ${want[0][0]}`)) throw new Error("Find similar is not ranked against the asset");
    return `${rows.map((r) => r.join(" ")).join(", ")}; → ${want[0][0]}; ⌕ Find similar → its screen`;
  });

  // ---- Collections (plan P7 Screens A, item 3; UI-SPEC §6) ----

  const collectionCard = (name) => page.locator(`[data-screen="collections"] article[aria-label="${name}"]`);
  const collectionNames = () => page.locator('[data-screen="collections"] article').evaluateAll((els) => els.map((el) => el.getAttribute("aria-label")));

  await behaviour("collections: create by keyboard, refuse a taken name where it was typed, rename in place, and Undo a create", async () => {
    await goTo("Collections");
    await collectionCard("Forest ambience").waitFor({ timeout: 4000 });
    const field = page.locator(q("collections.name"));
    await field.fill("Gate picks");
    await afterFeed(() => field.press("Enter"));
    await collectionCard("Gate picks").waitFor({ timeout: 4000 });
    if ((await field.inputValue()) !== "") throw new Error("the field kept the name after the collection was made");
    if (!(await collectionCard("Gate picks").textContent()).includes("0 assets")) throw new Error("a new collection does not say it is empty");
    // A taken name (case ignored) is the engine's refusal, said under the field; nothing is made.
    expected.push("/v1/collections");
    await field.fill("gate picks");
    await field.press("Enter");
    const refused = page.locator("#collection-create-error");
    await refused.waitFor({ timeout: 4000 });
    const why = (await refused.textContent()).trim();
    // Said once, where it was typed — not also as a toast.
    if (await page.locator("[data-toasts]").getByRole("alert").count()) throw new Error("the refused name is also a toast");
    if ((await collectionNames()).length !== 3) throw new Error(`a refused name made a collection: ${await collectionNames()}`);
    // Rename in place: the name is a button; F2 starts, Enter commits, focus returns to the name.
    const name = collectionCard("Gate picks").getByRole("button", { name: "Gate picks", exact: true });
    await name.focus();
    await page.keyboard.press("F2");
    await page.keyboard.press("End"); // the field opens with the name selected: keep it, add to it
    await page.keyboard.type(" renamed");
    await afterFeed(() => page.keyboard.press("Enter"));
    await collectionCard("Gate picks renamed").waitFor({ timeout: 4000 });
    if (!(await collectionCard("Gate picks renamed").getByRole("button", { name: "Gate picks renamed", exact: true }).evaluate((el) => el === document.activeElement))) throw new Error("focus did not return to the name after the rename");
    // Escape abandons an edit.
    await page.keyboard.press("F2");
    await page.keyboard.type("nonsense");
    await page.keyboard.press("Escape");
    if (!(await collectionNames()).includes("Gate picks renamed")) throw new Error("Escape renamed the collection");
    // A second one, undone from its toast by op id.
    await field.fill("Undo me");
    await afterFeed(() => field.press("Enter"));
    await collectionCard("Undo me").waitFor({ timeout: 4000 });
    const toast = page.locator("[data-toasts]").getByRole("status").filter({ hasText: 'Created collection "Undo me"' });
    await afterFeed(() => toast.getByRole("button", { name: "Undo" }).click());
    await until("the undone collection is gone", () => !document.querySelector('[data-screen="collections"] article[aria-label="Undo me"]'));
    return `created (Enter) · "${why.slice(0, 60)}" · renamed (F2, Enter) · Esc abandons · Undo removes`;
  });

  await behaviour("collections: Browse → opens the Library filtered to the collection, its chip clears it; ✕ deletes after asking and leaves the assets", async () => {
    await goTo("Collections");
    await collectionCard("Dungeon tileset picks").getByRole("button", { name: "Browse Dungeon tileset picks" }).click();
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    await until("the Library lists the collection's 3", (s) => document.querySelector(s)?.textContent === "3 assets · Dungeon tileset picks", q("library.toolbar.count"));
    if ((await names()).join() !== "Rock_Mossy_03,Sword_Iron_02,untitled_scan_08") throw new Error(`the collection lists ${await names()}`);
    await page.getByRole("button", { name: "Clear all", exact: true }).click();
    await until("19 assets again", (s) => document.querySelector(s)?.textContent?.startsWith("19 assets"), q("library.toolbar.count"));
    // A collection made for the purpose, with one member, deleted through the question.
    const made = await api("POST", "/v1/collections", { name: "Gate delete" });
    const member = (await api("GET", "/v1/library/assets?limit=500")).assets.find((a) => a.name === "Cart_Wooden").id;
    await api("POST", `/v1/collections/${made.id}/add`, { asset_ids: [member] });
    await goTo("Collections");
    const card = collectionCard("Gate delete");
    await card.waitFor({ timeout: 4000 });
    await until("the card counts its member", (n) => document.querySelector(`[data-screen="collections"] article[aria-label="${n}"]`)?.textContent?.includes("1 asset"), "Gate delete");
    const opener = card.getByRole("button", { name: "Delete Gate delete" });
    await opener.click();
    const dialog = page.getByRole("dialog", { name: "Delete »Gate delete«?" });
    await dialog.waitFor({ timeout: 4000 });
    if (!/stays in your library, untouched/.test(await dialog.textContent())) throw new Error("the question does not say the assets stay");
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached", timeout: 4000 });
    if (!(await opener.evaluate((el) => el === document.activeElement))) throw new Error("Escape did not return focus to ✕");
    await opener.click();
    await afterFeed(() => dialog.getByRole("button", { name: "Delete collection" }).click());
    await until("the card is gone", () => !document.querySelector('[data-screen="collections"] article[aria-label="Gate delete"]'));
    await page.locator("[data-toasts]").getByRole("status").filter({ hasText: "assets untouched" }).waitFor({ timeout: 4000 });
    if (!(await api("GET", "/v1/library/assets?limit=500")).assets.some((a) => a.id === member)) throw new Error("deleting the collection removed its asset");
    return "browsed (3, chip, cleared) · delete: asked, Esc kept it, confirmed, asset still in the library";
  });

  // ---- Trash (plan P7 Screens A, item 1; UI-SPEC §7, ADR-0027) ----

  const trashRow = (name) => page.locator('[data-screen="trash"] li[data-id]').filter({ has: page.locator(".name", { hasText: new RegExp(`^${name}$`) }) });
  const trashRows = () => page.locator('[data-screen="trash"] li[data-id] .name').allTextContents();

  await behaviour("trash: Remove lands in the Trash and is counted; Restore — by keyboard — returns it to the Library", async () => {
    await removeFromLibrary("Fern_Cluster_01");
    await until("the Trash row counts 1", () => [...document.querySelectorAll('nav[aria-label="Main"] button')].some((b) => /Trash/.test(b.textContent) && /1/.test(b.textContent)));
    await goTo("Trash");
    await trashRow("Fern_Cluster_01").waitFor({ timeout: 4000 });
    if ((await trashRows()).join() !== "Fern_Cluster_01") throw new Error(`the Trash lists ${await trashRows()}`);
    const meta = (await trashRow("Fern_Cluster_01").locator(".meta").textContent()).trim();
    if (meta !== "Synty · Forest Pack · 420 tris · 922 KB") throw new Error(`the row reads "${meta}", not library · pack · stats`);
    // Every button of a row is a tab stop, in reading order; Restore is pressed with the keyboard.
    const stops = await trashRow("Fern_Cluster_01").locator("button").evaluateAll((els) => els.map((b) => `${b.textContent.trim()}:${b.tabIndex}`));
    if (stops[0] !== "↩ Restore:0") throw new Error(`the row's buttons are ${stops}`);
    await trashRow("Fern_Cluster_01").getByRole("button", { name: "Restore Fern_Cluster_01" }).focus();
    await afterFeed(() => page.keyboard.press("Enter"));
    await until("the Trash is empty again", () => document.querySelector('[data-screen="trash"]')?.textContent?.includes("Trash is empty."));
    if (await badge("Trash")) throw new Error("the Trash row still shows a count");
    await goTo("Library");
    await until("19 assets, the restored one among them", (s) => document.querySelector(s)?.textContent?.startsWith("19 assets"), q("library.toolbar.count"));
    if (!(await names()).includes("Fern_Cluster_01")) throw new Error("the restored asset is not back in the Library");
    return `removed → Trash ("${meta}") → restored with Enter → Library (19)`;
  });

  await behaviour("delete: for a pack member — every one of the prototype's 19 — the Trash row and Shift+Delete say why there is no Delete file…", async () => {
    await removeFromLibrary("Cart_Wooden");
    await goTo("Trash");
    const row = trashRow("Cart_Wooden");
    await row.waitFor({ timeout: 4000 });
    if (await row.getByRole("button", { name: /Delete file/ }).count()) throw new Error("Delete file… is offered for an asset the engine says it would refuse");
    const note = row.locator("[data-delete-blocked]");
    const [said, why] = [(await note.textContent()).trim(), await note.getAttribute("title")];
    if (!/no file of its own/.test(said) || !/inside a package/.test(why ?? "")) throw new Error(`the row says "${said}" (title: ${why})`);
    // Shift+Delete on a Library selection asks for the same Delete: it says why, and opens no modal.
    await goTo("Library");
    await card("Beaver_LowPoly").locator(".open").click();
    await page.keyboard.press("Shift+Delete");
    const toast = page.locator("[data-toasts]").getByRole("status").filter({ hasText: "Beaver_LowPoly cannot be deleted" });
    await toast.waitFor({ timeout: 4000 });
    if (await page.locator("[data-delete-dialog]").count()) throw new Error("the danger modal opened for a file that cannot be deleted");
    if ((await api("GET", "/v1/library/assets?limit=500")).assets.length !== 18) throw new Error("something left the library besides the asset removed");
    return `"${said}"; Shift+Delete: "${(await toast.textContent()).trim().slice(0, 60)}…"`;
  });

  /**
   * A second app on a second fixture, built with `--loose-files` (P8 plan, Task 8a): the
   * prototype's 19 and two assets with files of their own, in a library of their own. Kept apart
   * so the 19 stay exactly what every contract state measures. While `fn` runs, the page, the
   * session and the feed the helpers use are this instance's.
   *
   * `prepare(dir)` may add to the app's environment before it starts — every path it names must be
   * inside the fixture's own directory, or the app is not started (the models fixture's
   * `LODESTASH_MODELS_DIR`: a models folder of stand-in files, the only one the app may remove from).
   */
  async function onLooseFixture(fn, flags = ["--loose-files"], tag = "", prepare = null) {
    const dir = path.join(sandbox, `loose${flags.join("")}${tag}`);
    const built = JSON.parse((await run(bin("fixture-catalog"), [dir, ...flags])).trim().split("\n").at(-1));
    if (flags.includes("--loose-files") && !built.loose?.length) throw new Error("fixture-catalog --loose-files printed no loose assets");
    if (flags.includes("--missing-file") && !built.missing) throw new Error("fixture-catalog --missing-file printed no missing asset");
    const extra = prepare ? prepare(dir) : {};
    const env2 = Object.assign(fixtureEnv(built, dir, UI), extra);
    for (const key of ["LODESTASH_CATALOG", "LODESTASH_CONFIG_DIR", "LODESTASH_CACHE_DIR", "LODESTASH_ENGINE_JSON", "SIGLIP_VISION", "SIGLIP_TEXT", "SIGLIP_TOKENIZER", ...Object.keys(extra)]) {
      if (!env2[key] || !inside(dir, env2[key])) throw new Error(`${key} (${env2[key]}) is not inside the loose fixture's temp directory — refusing to start the app`);
    }
    for (const l of built.loose ?? []) if (!inside(dir, l.path)) throw new Error(`${l.name}'s file (${l.path}) is not inside the loose fixture's temp directory`);
    const second = startApp(desktopExe, env2);
    const saved = { page, origin, cookie, feed };
    const ctx = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: 1 });
    try {
      const url = await second.url;
      page = await ctx.newPage();
      page.setDefaultTimeout(6000);
      page.on("response", (r) => {
        const pathname = new URL(r.url()).pathname;
        if (DESKTOP_SEAM.test(pathname)) fenced.push({ pathname, status: r.status() });
      });
      page.on("pageerror", (e) => errors.push(e.message));
      page.on("response", (r) => r.status() >= 400 && !expected.some((part) => r.url().includes(part)) && errors.push(`${r.status()} ${new URL(r.url()).pathname}`));
      await page.goto(url, { waitUntil: "load", timeout: 20_000 });
      origin = new URL(url).origin;
      cookie = (await ctx.cookies(origin)).map((c) => `${c.name}=${c.value}`).join("; ");
      feed = await listen(origin, cookie);
      await page.locator(`${q("library.grid")} [role="gridcell"]`).first().waitFor({ timeout: 8000 });
      await settled();
      return await fn(dir, built);
    } finally {
      feed?.close();
      ({ page, origin, cookie, feed } = saved);
      await ctx.close();
      await Promise.race([second.stop(), new Promise((r) => setTimeout(r, 5000))]);
      second.kill();
    }
  }

  await behaviour("delete: Delete file… goes through the danger modal into the temp profile's folder bin (a second fixture, with files of their own)", () =>
    onLooseFixture(async (dir) => {
      const all = (await api("GET", "/v1/library/assets?limit=500")).assets;
      const loose = all.find((a) => !a.delete_blocked);
      if (!loose) throw new Error("the loose-files fixture lists no asset with a file of its own — Delete file… cannot be driven into the bin");
    // A file of its own: it may only ever be one inside the gate's temp directory.
    const file = (await api("GET", `/v1/assets/${loose.id}/detail`)).abs_path;
    if (!file || !inside(dir, file)) throw new Error(`${loose.name}'s file (${file}) is not inside the gate's temp directory — refusing to delete it`);
    await removeFromLibrary(loose.name);
    await goTo("Trash");
    const opener = trashRow(loose.name).getByRole("button", { name: `Delete file… ${loose.name}` });
    await opener.click();
    const modal = page.locator("[data-delete-dialog]");
    await modal.waitFor({ timeout: 4000 });
    const text = await modal.textContent();
    if (!/Delete 1 file\?/.test(text) || !/Recycle Bin/.test(text)) throw new Error(`the modal reads "${text.slice(0, 120)}"`);
    await modal.getByRole("button", { name: "Show paths" }).click();
    if (!(await modal.locator("[data-delete-paths]").textContent()).includes(file)) throw new Error("Show paths does not show the file's path");
    // Escape closes it, deletes nothing, and focus returns to the button that opened it.
    await page.keyboard.press("Escape");
    await modal.waitFor({ state: "detached", timeout: 4000 });
    if (!fs.existsSync(file)) throw new Error("the file left its folder though the modal was cancelled");
    if (!(await opener.evaluate((el) => el === document.activeElement))) throw new Error("Escape did not return focus to Delete file…");
    await opener.click();
    await modal.getByRole("button", { name: "Delete file", exact: true }).waitFor({ timeout: 4000 });
    await afterFeed(() => modal.getByRole("button", { name: "Delete file", exact: true }).click());
    await until("the row has left the Trash", (name) => ![...document.querySelectorAll('[data-screen="trash"] .name')].some((n) => n.textContent === name), loose.name);
    if (fs.existsSync(file)) throw new Error("the file is still in its folder");
    const walk = (dir, out = []) => {
      for (const e of fs.readdirSync(dir, { withFileTypes: true })) (e.isDirectory() ? walk(path.join(dir, e.name), out) : out.push(path.join(dir, e.name)));
      return out;
    };
    // The folder bin keeps a deleted file under a unique prefix: `<uuid>-<name>` (engine `recycle.rs`).
    const bin = path.join(dir, "config", "recycle-bin");
    const binned = (fs.existsSync(bin) ? walk(bin) : []).filter((f) => path.basename(f).endsWith(`-${path.basename(file)}`));
    if (binned.length !== 1) throw new Error(`expected the file once in the temp profile's folder bin (${path.relative(sandbox, bin)}), found ${binned.length}: ${fs.existsSync(bin) ? walk(bin).map((f) => path.basename(f)).join(", ") : "no bin"}`);
    if ((await api("GET", "/v1/library/assets?limit=500")).assets.some((a) => a.id === loose.id)) throw new Error("the deleted asset is back in the library");
    return `${loose.name}: modal (count, Recycle Bin, path) → Esc → confirmed → ${path.relative(sandbox, binned[0])}`;
    }),
  );

  await behaviour("relink: a missing file (a fourth fixture, --missing-file) is listed in Settings, where a different file is refused with its reason and the folder it moved to is the same bytes (nothing written); in the Library it is a stated `file unavailable` plate with ⟡ inert and its reason, and ⤢ opens Quick Look's \"This file isn't reachable\" panel, whose Locate… — the dialog refused, the path typed — relinks it: the same asset, drawn again, no file touched", () =>
    onLooseFixture(async (dir, built) => {
      const m = built.missing;
      for (const p of [m.was, m.moved_to, m.edited]) if (!inside(dir, p)) throw new Error(`${p} is not inside the fixture's temp directory`);
      const bytes = () => [m.moved_to, m.edited].map((p) => fs.readFileSync(p).toString("base64")).join();
      const before = bytes();
      const shown = (await api("GET", "/v1/library/counts")).total;
      const listed = (await api("GET", "/v1/library/assets?limit=500")).assets.find((a) => a.id === m.id);
      if (listed?.unreachable?.why !== "missing" || path.resolve(listed.unreachable.path) !== path.resolve(m.was)) throw new Error(`the missing asset is listed as ${JSON.stringify(listed?.unreachable)}`);
      await goTo("Settings");
      await page.getByRole("button", { name: "Missing files of Moved files" }).click();
      const panel = page.locator("[data-missing-files]");
      await panel.getByText("Ember.png", { exact: true }).first().waitFor({ timeout: 4000 });
      // The file dialog is the desktop's, refused here: the path is typed under the row.
      expected.push("/v1/system/pick-file");
      let asked = fenced.length;
      await panel.getByRole("button", { name: "Locate…" }).click();
      const field = panel.locator("[data-missing-path]");
      await field.waitFor({ timeout: 4000 });
      if (fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join() !== "/v1/system/pick-file 503") throw new Error("Locate… did not ask the desktop, or was answered");
      await field.fill(m.edited);
      await panel.getByRole("button", { name: "Check" }).click();
      await panel.locator('[data-verdict="different"]').waitFor({ timeout: 4000 });
      const refused = (await panel.locator('[data-verdict="different"]').textContent()).trim();
      if (await panel.getByRole("button", { name: "Relink Ember.png" }).count()) throw new Error("a different file offers Relink");
      // The verdict stands in the field's place: Close, then Locate… again for the other path.
      if (await field.count()) throw new Error("the path field is still drawn under a verdict");
      await panel.getByRole("button", { name: "Close" }).click();
      expected.push("/v1/system/pick-file");
      await panel.getByRole("button", { name: "Locate…" }).click();
      await field.waitFor({ timeout: 4000 });
      await field.fill(path.dirname(m.moved_to));
      await panel.getByRole("button", { name: "Check" }).click();
      await panel.locator('[data-verdict="same"]').waitFor({ timeout: 4000 });
      await panel.getByRole("button", { name: "Cancel" }).click();
      if ((await api("GET", `/v1/sources`)).sources.find((s) => s.name === "Moved files").missing !== 1) throw new Error("a verdict wrote something");

      // The Library: the missing file is drawn, a stated plate, ⟡ inert with its reason.
      await goTo("Library");
      const ember = card("Ember.png");
      await ember.waitFor({ timeout: 4000 });
      const plate = ember.locator('[data-unreachable="missing"]');
      if (!(await plate.textContent()).includes("file unavailable")) throw new Error(`the plate reads "${await plate.textContent()}"`);
      if (await plate.locator("img").count()) throw new Error("the plate draws a picture");
      // Inert by shape as well as strength — struck through — with the reason; a press stages nothing.
      const stage = ember.getByRole("button", { name: "+ stage" });
      const inert = await stage.evaluate((el) => ({ aria: el.getAttribute("aria-disabled"), deco: getComputedStyle(el).textDecorationLine }));
      if (inert.aria !== "true" || inert.deco !== "line-through") throw new Error(`⟡ is not drawn inert: ${JSON.stringify(inert)}`);
      const why = await stage.getAttribute("title");
      if (!/the import would skip it/.test(why ?? "")) throw new Error(`⟡ says "${why}"`);
      await ember.hover();
      await stage.click({ force: true }); // a press on an aria-disabled control: Playwright would wait for it to be enabled
      await page.waitForTimeout(300);
      if ((await api("GET", "/v1/stage/tray")).assets.length) throw new Error("⟡ staged a file the import would skip");
      // ⤢ stays live: Quick Look's honest panel, then Locate… from there.
      await ember.hover();
      await ember.getByRole("button", { name: "Quick Look" }).click();
      const ql = page.locator('[data-unreachable-panel="missing"]');
      await ql.waitFor({ timeout: 4000 });
      if (!(await ql.textContent()).includes("This file isn't reachable")) throw new Error("Quick Look does not say the file is not reachable");
      const declared = (await ql.locator("[data-unreachable-path]").textContent()).trim();
      if (path.resolve(declared) !== path.resolve(m.was)) throw new Error(`Quick Look declares ${declared}`);
      // Both ways back are offered a missing file: this one file, or its whole folder.
      if (!(await ql.getByRole("button", { name: "Relink library…" }).count())) throw new Error("Quick Look does not offer Relink library… beside Locate…");
      asked = fenced.length;
      await ql.getByRole("button", { name: "Locate…" }).click();
      const typed = ql.locator("[data-missing-path]");
      await typed.waitFor({ timeout: 4000 });
      if (fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join() !== "/v1/system/pick-file 503") throw new Error("Quick Look's Locate… did not ask the desktop, or was answered");
      await typed.fill(m.edited);
      await ql.getByRole("button", { name: "Check" }).click();
      await ql.locator('[data-verdict="different"]').waitFor({ timeout: 4000 });
      if (await ql.getByRole("button", { name: "Relink Ember.png" }).count()) throw new Error("a different file offers Relink in Quick Look");
      await ql.locator("button").filter({ hasText: /^\s*Close\s*$/ }).click();
      expected.push("/v1/system/pick-file");
      await ql.getByRole("button", { name: "Locate…" }).click();
      await typed.waitFor({ timeout: 4000 });
      await typed.fill(path.dirname(m.moved_to));
      await ql.getByRole("button", { name: "Check" }).click();
      await ql.locator('[data-verdict="same"]').waitFor({ timeout: 4000 });
      await afterFeed(() => ql.getByRole("button", { name: "Relink Ember.png" }).click());
      await page.locator("[data-toasts]").getByText("relinked to Moved/Ember.png", { exact: false }).waitFor({ timeout: 4000 });
      await ql.waitFor({ state: "detached", timeout: 4000 });
      await page.keyboard.press("Escape");
      await until("the plate is gone", (id) => !document.querySelector(`[role="gridcell"] [data-unreachable]`) && !!document.querySelector(`[data-id="${id}"]`), m.id);
      const detail = await api("GET", `/v1/assets/${m.id}/detail`);
      if (path.resolve(detail.abs_path) !== path.resolve(m.moved_to)) throw new Error(`the asset points at ${detail.abs_path}`);
      if (detail.unreachable) throw new Error("the relinked asset still says it is unreachable");
      if ((await api("GET", "/v1/library/counts")).total !== shown) throw new Error("the relink changed how many assets are listed");
      if ((await api("GET", `/v1/sources`)).sources.find((s) => s.name === "Moved files").missing !== 0) throw new Error("it is still missing");
      if (bytes() !== before || fs.existsSync(m.was)) throw new Error("a file was written, moved or restored");
      return `Settings refused "${refused.slice(0, 50)}…"; plate + ⟡ "${why.slice(0, 40)}…"; Quick Look relinked ${m.name} → Moved/${m.name}, asset ${m.id} kept`;
    }, ["--missing-file"]),
  );

  // A folder moved by hand (designs 12 §2), on real files in the --missing-file fixture's temp dir:
  // three frames scanned in `Frames/`, taken out of the library and scanned again (missing), then
  // put back under `Frames_v2/` — one saved again on the way — with nothing scanned since.
  await behaviour("relink: a folder of missing files (the --missing-file fixture, three frames moved by hand) has Locate folder… in Settings — the dialog refused, the folder typed — whose verdict counts two of three the same bytes and writes nothing; Relink 2 files relinks them in one step, the same assets, the edited one left missing, no file touched", () =>
    onLooseFixture(async (dir, built) => {
      const library = built.missing.library;
      if (!inside(dir, library)) throw new Error(`${library} is not inside the fixture's temp directory`);
      const source = () => api("GET", "/v1/sources").then((r) => r.sources.find((s) => s.name === "Moved files"));
      const src = await source();
      const png = fs.readFileSync(built.missing.edited);
      const names = ["frame_a.png", "frame_b.png", "frame_c.png"];
      const bytes = names.map((_, i) => Buffer.concat([png, Buffer.from([i + 1])]));
      const old = path.join(library, "Frames");
      const away = path.join(dir, "away");
      fs.mkdirSync(old, { recursive: true });
      names.forEach((n, i) => fs.writeFileSync(path.join(old, n), bytes[i]));
      const scan = async (missing) => {
        const job = await api("POST", `/v1/sources/${src.id}/rescan`, {});
        const by = Date.now() + 20_000;
        while (!["done", "failed", "cancelled"].includes((await api("GET", `/v1/jobs/${job.job_id}`)).state)) {
          if (Date.now() > by) throw new Error("the rescan did not finish in 20 s");
          await new Promise((r) => setTimeout(r, 200));
        }
        if ((await source()).missing !== missing) throw new Error(`the rescan left ${(await source()).missing} missing, not ${missing}`);
      };
      // Off the Library first: it draws the three new frames' thumbnails as the scan announces them,
      // and a thumbnail asked for after the frames are moved away is a 404 the gate counts as an
      // error (R12: it failed both builds' runs that way). The rest of the check is in Settings.
      await goTo("Settings");
      // The scan follows Ember.png to Moved/ by its bytes (the fixture's one missing file), so none is left.
      await scan(0);
      fs.renameSync(old, away);
      await scan(3);
      const v2 = path.join(library, "Frames_v2");
      fs.renameSync(away, v2);
      fs.writeFileSync(path.join(v2, "frame_c.png"), Buffer.concat([png, Buffer.from("saved again")]));
      const onDisk = () => names.map((n) => fs.readFileSync(path.join(v2, n)).toString("base64")).join();
      const before = onDisk();
      const base = (f) => f.rel_path.split("/").pop();
      const ids = Object.fromEntries((await api("GET", `/v1/sources/${src.id}/missing`)).files.filter((f) => names.includes(base(f))).map((f) => [base(f), f.asset_id]));
      if (Object.keys(ids).length !== 3) throw new Error(`missing_files lists ${JSON.stringify(ids)}`);

      await page.getByRole("button", { name: "Missing files of Moved files" }).click();
      const panel = page.locator("[data-missing-files]");
      const well = panel.locator('[data-missing-folder="Frames"]');
      await well.waitFor({ timeout: 4000 });
      if (!(await well.textContent()).includes("Frames · 3 missing files")) throw new Error(`the folder's well reads "${(await well.textContent()).trim()}"`);
      expected.push("/v1/system/pick-folder");
      const asked = fenced.length;
      await well.getByRole("button", { name: "Locate folder…" }).click();
      const field = well.locator("[data-missing-folder-path]");
      await field.waitFor({ timeout: 4000 });
      if (fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join() !== "/v1/system/pick-folder 503") throw new Error("Locate folder… did not ask the desktop, or was answered");
      await field.fill(v2);
      await well.getByRole("button", { name: "Check" }).click();
      await well.locator('[data-verdict="matched"]').waitFor({ timeout: 8000 });
      const verdict = (await well.locator('[data-verdict="matched"]').textContent()).trim();
      if (!verdict.startsWith("◆ 2 of 3 missing files under Frames are in Frames_v2")) throw new Error(`the verdict reads "${verdict}"`);
      if ((await source()).missing !== 3) throw new Error("a verdict wrote something");
      await afterFeed(() => well.getByRole("button", { name: "Relink 2 files" }).click());
      await page.locator("[data-toasts]").getByText("2 files relinked to Frames_v2", { exact: false }).waitFor({ timeout: 4000 });
      if ((await source()).missing !== 1) throw new Error(`after the relink ${(await source()).missing} are missing, not 1`);
      for (const n of ["frame_a.png", "frame_b.png"]) {
        const detail = await api("GET", `/v1/assets/${ids[n]}/detail`);
        if (path.resolve(detail.abs_path) !== path.resolve(v2, n)) throw new Error(`${n} (asset ${ids[n]}) points at ${detail.abs_path}`);
      }
      const left = (await api("GET", `/v1/sources/${src.id}/missing`)).files.map(base).sort();
      if (left.join() !== "frame_c.png") throw new Error(`still missing: ${left}`);
      if (onDisk() !== before || fs.existsSync(old)) throw new Error("a file was written, moved or restored");
      return `"${verdict.slice(0, 60)}…"; frame_a, frame_b relinked (assets ${ids["frame_a.png"]}, ${ids["frame_b.png"]} kept); frame_c left missing`;
    }, ["--missing-file"], "-folder"),
  );

  // ---- Unity Assets (plan P7 Screens B, item 2; UI-SPEC §0.2, §19) ----

  const unityCard = (name) => page.locator(`[data-screen="unity"] article[aria-label="${name}"]`);

  await behaviour("unity: a card per pack added to the library, as package_overview answers, publisher · version; ↻ Sync starts sync_package's job, says so, and says its result; Open → — by keyboard — is the pack browser on package_entries, Extract selected a job, and Browse in Library → the Library on it; Add Unity packages… asks the desktop for a folder and is refused", async () => {
    await goTo("Unity Assets", "unity");
    await page.getByText("No Unity packages imported yet.").waitFor({ timeout: 4000 });
    await addToLibrary("Forest Pack");
    await goTo("Unity Assets", "unity");
    const wire = (await api("GET", "/v1/packages/overview")).packages.filter((p) => p.pinned);
    await unityCard(wire[0].name).waitFor({ timeout: 4000 });
    const drawn = await page.locator('[data-screen="unity"] article[aria-label]').evaluateAll((els) => els.map((el) => el.getAttribute("aria-label")));
    if (drawn.join() !== wire.map((p) => p.name).join()) throw new Error(`the cards are ${drawn}; the pinned packs are ${wire.map((p) => p.name)}`);
    const figures = (await unityCard(wire[0].name).locator(".figures").textContent()).trim();
    if (!figures.startsWith(`${wire[0].count} assets · `)) throw new Error(`the card reads "${figures}"; the engine counts ${wire[0].count}`);
    // The line under the name: publisher · v<version>, as package_overview answers them.
    const meta = (await unityCard(wire[0].name).locator(q("unity.card.meta")).textContent()).trim();
    const wantMeta = wire[0].version ? `${wire[0].publisher} · v${wire[0].version.replace(/^v/i, "")}` : wire[0].publisher;
    if (meta !== wantMeta) throw new Error(`the card's line reads "${meta}"; the engine answers ${JSON.stringify({ publisher: wire[0].publisher, version: wire[0].version })}`);
    // ↻ Sync: `sync_package`, a job re-reading that pack's archive — started, said, and in list_jobs.
    const sync = unityCard(wire[0].name).getByRole("button", { name: `Sync ${wire[0].name}` });
    if (!(await sync.isEnabled())) throw new Error("↻ Sync is disabled though sync_package exists");
    const jobsBefore = (await api("GET", "/v1/jobs")).recent.length + (await api("GET", "/v1/jobs")).active.length;
    await sync.click();
    const why = (await page.locator("[data-toasts]").getByText(`Re-reading ${wire[0].name}`).first().textContent()).trim();
    const jobsNow = await api("GET", "/v1/jobs");
    if (jobsNow.recent.length + jobsNow.active.length <= jobsBefore) throw new Error("↻ Sync started no job");
    // When the job is done, its {entries, added, gone} is the second toast — the job's own result.
    const synced = page.locator("[data-toasts]").getByText(`Synced ${wire[0].name}:`).first();
    await synced.waitFor({ timeout: 4000 });
    const job = [...(await api("GET", "/v1/jobs")).recent].find((j) => j.kind === "sync" && j.state === "done");
    const result = job ? (await api("GET", `/v1/jobs/${job.job_id}`)).result : null;
    const said = (await synced.textContent()).trim();
    if (!result || !said.includes(`${result.entries} ${result.entries === 1 ? "entry" : "entries"}`)) throw new Error(`the toast says "${said}"; the job's result is ${JSON.stringify(result)}`);
    // Add Unity packages…: the folder dialog is the desktop's, refused under the gate's profile.
    expected.push("/v1/system/pick-folder");
    const asked = fenced.length;
    await page.locator(q("unity.add")).click();
    await page.locator("[data-toasts]").getByRole("alert").first().waitFor({ timeout: 4000 });
    const made = fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join();
    if (made !== "/v1/system/pick-folder 503") throw new Error(`Add Unity packages… asked the desktop for: ${made}`);
    if ((await api("GET", "/v1/jobs")).active.some((j) => j.kind === "discover")) throw new Error("a search started without a folder");
    // Open →, by keyboard: the pack's browser — package_entries under their folders.
    await unityCard(wire[0].name).getByRole("button", { name: `Open ${wire[0].name}` }).focus();
    await page.keyboard.press("Enter");
    const browser = page.locator(`[data-pack-browser="${wire[0].id}"]`);
    await browser.waitFor({ timeout: 4000 });
    const listed = await api("GET", `/v1/packages/${wire[0].id}/entries`);
    if (listed.entries.length === 0) throw new Error(`package_entries lists nothing for ${wire[0].name} (the fixture records its archive's entries)`);
    await browser.locator("[data-entry]").first().waitFor({ timeout: 4000 });
    const rows = await browser.locator("[data-entry]").evaluateAll((els) => els.map((el) => el.getAttribute("data-entry")));
    if (rows.join() !== listed.entries.map((e) => e.guid).join()) throw new Error(`the browser lists ${rows}; package_entries answers ${listed.entries.map((e) => e.guid)}`);
    // The third column: a sound's length or a picture's size, as package_entries records them (PACK-DIRECTORY-NAV §6).
    const thirdOf = (e) => {
      if (e.duration_ms > 0) {
        const sec = Math.max(1, Math.round(e.duration_ms / 1000));
        return `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, "0")}`;
      }
      return e.width_px > 0 && e.height_px > 0 ? (e.width_px === e.height_px ? `${e.width_px}²` : `${e.width_px}×${e.height_px}`) : "";
    };
    const thirds = await browser.locator("[data-entry]").evaluateAll((els) => els.map((el) => el.querySelector("[data-entry-third]")?.textContent ?? ""));
    const wantThirds = listed.entries.map(thirdOf);
    if (thirds.join("|") !== wantThirds.join("|")) throw new Error(`the third column reads ${thirds.join("|")}; package_entries answers ${wantThirds.join("|")}`);
    // One page holds the fixture's pack: no pager (package_entries answers no next_offset).
    if (listed.next_offset != null) throw new Error(`package_entries pages ${wire[0].name} (next_offset ${listed.next_offset})`);
    if (await browser.locator("[data-entry-pager]").count()) throw new Error("the browser draws a pager for a pack one page holds");
    // A folder in the rail narrows the list to package_entries of that folder.
    const deepest = [...(listed.folders ?? [])].sort((a, b) => b.depth - a.depth)[0];
    if (deepest) {
      await browser.locator(`[data-entry-tree] [data-folder="${deepest.path}"]`).click();
      const narrowed = await api("GET", `/v1/packages/${wire[0].id}/entries?folder=${encodeURIComponent(deepest.path)}`);
      await until(`the list narrows to ${deepest.path}`, ([sel, n]) => document.querySelectorAll(sel).length === n, [`[data-pack-browser="${wire[0].id}"] [data-entry]`, narrowed.entries.length]);
      await browser.locator('[data-entry-tree] [data-folder=""]').click();
      await until("All entries lists every entry again", ([sel, n]) => document.querySelectorAll(sel).length === n, [`[data-pack-browser="${wire[0].id}"] [data-entry]`, listed.entries.length]);
    }
    // Extract selected: the one ticked entry, a job (the archive is only read; the workspace is the temp profile's).
    const pick = listed.entries[0];
    await browser.locator(`[data-entry="${pick.guid}"] input`).check();
    const extracts = (await api("GET", "/v1/jobs")).recent.length + (await api("GET", "/v1/jobs")).active.length;
    await browser.locator("[data-extract-selected]").click();
    // Long work is a row in the jobs dock, not a toast (designs 2 §13).
    await page.locator("[data-jobs] [data-job]").getByText(`Extract 1 entry from ${wire[0].name}`).first().waitFor({ timeout: 4000 });
    if (await page.locator("[data-toasts]").getByText(/^Extracting/).count()) throw new Error("Extract selected still says it in a toast");
    const after = await api("GET", "/v1/jobs");
    if (after.recent.length + after.active.length <= extracts) throw new Error("Extract selected started no job");
    // Browse in Library →: the Library on that pack.
    await browser.getByRole("button", { name: "Browse in Library →" }).click();
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    const want = `${wire[0].count} ${wire[0].count === 1 ? "asset" : "assets"} · ${wire[0].name}`;
    await until(`the Library lists ${want}`, ([w, s]) => document.querySelector(s)?.textContent === w, [want, q("library.toolbar.count")]);
    return `empty, then ${drawn.length} card(s) ("${meta}", "${figures}") · ↻ Sync: "${why.slice(0, 50)}…" → "${said}" · Add → pick-folder 503 · Open (Enter) → ${rows.length} entries (third column ${wantThirds.filter(Boolean).length} filled), 1 extracted as a job · Browse in Library → "${want}"`;
  });

  await behaviour("unity: the caches found and the cache libraries' state are the engine's; Sync cache is answered (here: no cache on this profile); Check again — by keyboard — asks the engine to look", async () => {
    await goTo("Unity Assets", "unity");
    const box = page.locator("[data-unity-cache]");
    await box.waitFor({ timeout: 4000 });
    const candidates = (await api("GET", "/v1/unity-cache/candidates")).candidates;
    const caches = (await api("GET", "/v1/sources")).sources.filter((s) => s.kind !== "folder");
    await until("the candidates are read", () => !document.querySelector('[data-unity-cache] [aria-label="Looking for the Asset Store cache"]'));
    // A found cache is a row of its own (designs 2 §18): as many as the engine found.
    const found = await box.getByText("A cache that is not a library yet").count();
    if (found !== candidates.length) throw new Error(`${found} found-cache row(s); the engine found ${candidates.length}`);
    const states = await box.locator("[data-cache-state]").evaluateAll((els) => els.map((el) => el.getAttribute("data-cache-state")));
    if (states.join() !== caches.map((s) => s.state).join()) throw new Error(`the cache libraries read ${states}; the engine says ${caches.map((s) => s.state)}`);
    // Sync cache: this profile looks nowhere for Unity's cache, and the engine says so.
    expected.push("/v1/unity-cache/sync");
    await box.getByRole("button", { name: "↻ Sync cache" }).click();
    const refused = page.locator("[data-toasts] .msg", { hasText: /cache/ });
    await refused.first().waitFor({ timeout: 4000 });
    const said = (await refused.first().textContent()).trim();
    let check = "";
    if (caches.length) {
      await box.getByRole("button", { name: "Check again" }).focus();
      await page.keyboard.press("Enter");
      await page.locator("[data-toasts]").getByRole("status").filter({ hasText: "Checked where each cache library is" }).waitFor({ timeout: 4000 });
      check = ` · Check again (Enter) → ${caches.map((s) => `${s.name} ${s.state}`).join(", ")}`;
    }
    return `${candidates.length} candidate(s) · Sync cache → "${said.slice(0, 70)}"${check}`;
  });
  // ---- Traits (plan P7 Screens B, item 3; UI-SPEC §9) ----

  const traitCard = (name) => page.locator(`[data-screen="traits"] article[aria-label="${name}"]`);

  await behaviour("traits: add a trait by keyboard (its name normalised), a taken name refused where it was typed; teach toggles and is stored; ⌕ find tagged searches the Library; Stats' Trait library insight lands here", async () => {
    await goTo("Traits");
    const field = page.locator(q("traits.name"));
    await field.fill("Gate Trait");
    await afterFeed(() => field.press("Enter"));
    await traitCard("gate-trait").waitFor({ timeout: 4000 });
    const made = (await api("GET", "/v1/traits")).traits.find((t) => t.name === "gate-trait");
    if (!made || made.scope !== "any") throw new Error(`the engine stored ${JSON.stringify(made)}`);
    if ((await field.inputValue()) !== "") throw new Error("the field kept the name after the trait was made");
    // A taken name: the engine's refusal, under the field, not also a toast.
    expected.push("/v1/traits");
    await field.fill("gate-trait");
    await field.press("Enter");
    const refused = page.locator("#trait-create-error");
    await refused.waitFor({ timeout: 4000 });
    const why = (await refused.textContent()).trim();
    if (await page.locator("[data-toasts]").getByRole("alert").count()) throw new Error("the refused name is also a toast");
    // Teach, by keyboard; stored.
    await traitCard("gate-trait").getByRole("button", { name: "Teach the identifier gate-trait" }).focus();
    await afterFeed(() => page.keyboard.press("Enter"));
    await traitCard("gate-trait").getByText("✦ teaching identifier").waitFor({ timeout: 4000 });
    if (!(await api("GET", "/v1/traits")).traits.find((t) => t.name === "gate-trait").teach) throw new Error("teaching was not stored");
    // ⌕ find tagged: the Library, searched to the trait.
    await traitCard("hero-prop").getByRole("button", { name: "Find assets tagged hero-prop" }).click();
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    const searched = await page.locator(`${q("topbar.search")} input`).inputValue();
    if (searched !== "hero-prop") throw new Error(`the Library is searched for "${searched}"`);
    // Stats' insight about teaching traits opens this screen.
    await goTo("Stats");
    await page.locator('[data-screen="stats"]').getByRole("button", { name: "Trait library →" }).click();
    await page.locator('[data-screen="traits"]').waitFor({ timeout: 4000 });
    return `added "Gate Trait" as gate-trait · "${why.slice(0, 50)}" · taught (Enter), stored · find → "${searched}" · Stats insight → Traits`;
  });

  await behaviour("traits: ✎ style stores a colour and a glyph; ✕ asks, Escape keeps the trait, confirmed demotes it; a tag in use is promoted with one press", async () => {
    await api("POST", "/v1/traits", { value: "gate-style" });
    await goTo("Traits");
    const card = traitCard("gate-style");
    await card.waitFor({ timeout: 4000 });
    await card.getByRole("button", { name: "Style of gate-style" }).click();
    await afterFeed(() => card.getByRole("button", { name: "Colour green" }).click());
    await afterFeed(() => card.getByRole("button", { name: "Icon ⚑" }).click());
    const styled = (await api("GET", "/v1/traits")).traits.find((t) => t.name === "gate-style");
    if (styled.color !== "#5bd897" || styled.icon !== "⚑") throw new Error(`the engine stored ${styled.color} ${styled.icon}`);
    const remove = card.getByRole("button", { name: "Remove the trait gate-style" });
    await remove.click();
    const dialog = page.getByRole("dialog", { name: "Remove the trait »gate-style«?" });
    await dialog.waitFor({ timeout: 4000 });
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached", timeout: 4000 });
    if (!(await remove.evaluate((el) => el === document.activeElement))) throw new Error("Escape did not return focus to ✕");
    await remove.click();
    await afterFeed(() => dialog.getByRole("button", { name: "Remove trait" }).click());
    await until("the card is gone", () => !document.querySelector('[data-screen="traits"] article[aria-label="gate-style"]'));
    if ((await api("GET", "/v1/traits")).traits.some((t) => t.name === "gate-style")) throw new Error("the trait is still listed");
    // Promote: the first offer becomes a trait.
    const offer = page.locator(q("traits.promote.tag"));
    const label = (await offer.textContent()).trim();
    const name = /^\+ (.+) · \d+$/.exec(label)?.[1];
    await afterFeed(() => offer.click());
    await traitCard(name).waitFor({ timeout: 4000 });
    if (!(await api("GET", "/v1/traits")).traits.some((t) => t.name === name)) throw new Error(`${name} was not promoted`);
    return `gate-style: green ⚑ stored · ✕ asked, Esc kept, confirmed demoted · promoted "${label}"`;
  });

  await behaviour("mapping: a new library, a category and an exact-tag rule — the raw tag then reads mapped; Apply is answered", async () => {
    await goTo("Traits");
    await page.locator("[data-traits-tabs]").getByRole("radio", { name: /Mapping/ }).or(page.locator("[data-traits-tabs]").getByRole("button", { name: /Mapping/ })).first().click();
    const tab = page.locator("[data-mapping]");
    await tab.waitFor({ timeout: 4000 });
    await tab.getByRole("textbox", { name: "New mapping library" }).fill("Gate mapping");
    // The mapping library's writes are read back by the window itself; the feed need not move.
    await tab.getByRole("button", { name: "+ New taxonomy" }).click();
    await tab.getByRole("textbox", { name: "New category" }).waitFor({ timeout: 4000 });
    await tab.getByRole("textbox", { name: "New category" }).fill("Gate Nature");
    await tab.getByRole("button", { name: "+ Top level" }).click();
    const cat = tab.locator('[data-category="Gate Nature"]');
    await cat.waitFor({ timeout: 4000 });
    await cat.getByRole("button", { name: "Gate Nature", exact: true }).click();
    const tag = await tab.locator("[data-raw-tag]").first().getAttribute("data-raw-tag");
    await tab.getByRole("textbox", { name: "Pattern" }).fill(tag);
    await tab.getByRole("button", { name: "+ Add rule" }).click();
    await until(`${tag} reads mapped`, (t) => document.querySelector(`[data-raw-tag="${t}"]`)?.textContent?.includes("→ Gate Nature"), tag);
    const wire = (await api("GET", "/v1/taxonomies")).taxonomies.find((t) => t.name === "Gate mapping");
    const detail = await api("GET", `/v1/taxonomies/${wire.id}`);
    // An exact-tag rule names the tag as the engine stores it: `<namespace>:<value>`.
    if (detail.rules.length !== 1 || !detail.rules[0].pattern.endsWith(`:${tag}`) ||detail.rules[0].category_path !== "Gate Nature") throw new Error(`the engine stored ${JSON.stringify(detail.rules)}`);
    await tab.getByRole("button", { name: "Apply Gate mapping" }).click();
    const applied = page.locator("[data-toasts]").getByRole("status").filter({ hasText: 'Applied "Gate mapping"' }).first();
    await applied.waitFor({ timeout: 4000 });
    // The counts are apply_mapping's typed answer: one rule ran and assigned the assets carrying the tag.
    const tagged = (await api("GET", `/v1/library/assets?tags=${encodeURIComponent(tag)}&limit=500`)).total;
    const appliedText = (await applied.textContent()).trim();
    if (!appliedText.includes(`(1 rule) — assigned ${tagged} ${tagged === 1 ? "asset" : "assets"}`)) throw new Error(`Apply says "${appliedText}"; ${tagged} asset(s) carry "${tag}"`);
    return `Gate mapping (active: ${wire.is_active}) · Gate Nature · exact_tag "${tag}" → mapped · "${appliedText}"`;
  });
  // ---- Settings (plan P7 Screens B, item 4; UI-SPEC §11) ----

  const sourceRow = (name) => page.locator('[data-settings="sources"] .setting').filter({ has: page.locator(`#source-${name}`) });

  await behaviour("settings: the sources are list_sources'; pausing watching is stored and undone; an exclusion is added and removed; Add source asks the desktop for a folder and is refused", async () => {
    await goTo("Settings");
    const wire = (await api("GET", "/v1/sources")).sources;
    await page.locator(q("settings.source")).waitFor({ timeout: 4000 });
    const drawn = await page.locator('[data-settings="sources"] .setting .title').allTextContents();
    if (drawn.join() !== wire.map((s) => s.name).join()) throw new Error(`the rows are ${drawn}; list_sources answers ${wire.map((s) => s.name)}`);
    const first = wire[0];
    const row = sourceRow(first.id);
    await afterFeed(() => row.getByRole("switch").click());
    let stored = (await api("GET", "/v1/sources")).sources.find((s) => s.id === first.id);
    if (stored.watch_enabled || stored.state !== "paused") throw new Error(`pausing stored ${stored.watch_enabled} / ${stored.state}`);
    await afterFeed(() => row.getByRole("switch").click());
    stored = (await api("GET", "/v1/sources")).sources.find((s) => s.id === first.id);
    if (!stored.watch_enabled) throw new Error("watching was not resumed");
    // Exclusions: open, add a folder, see it, remove it.
    await row.getByRole("button", { name: `Exclusions of ${first.name}` }).click();
    await row.getByText("Nothing is excluded").waitFor({ timeout: 4000 });
    await row.getByRole("textbox", { name: "A folder or file to exclude" }).fill("gate-skip");
    await row.getByRole("button", { name: "⊘ folder" }).click();
    await row.getByRole("button", { name: "Stop excluding gate-skip" }).waitFor({ timeout: 4000 });
    const listed = (await api("GET", `/v1/sources/${first.id}/excludes`)).excludes;
    if (listed.map((e) => `${e.kind}:${e.value}`).join() !== "folder:gate-skip") throw new Error(`the engine lists ${JSON.stringify(listed)}`);
    // The chip counts it, as list_sources' `excludes` does.
    const counted = (await api("GET", "/v1/sources")).sources.find((s) => s.id === first.id).excludes;
    if (counted !== 1) throw new Error(`list_sources counts ${counted} exclusion(s) for ${first.name}`);
    await row.getByRole("button", { name: `Exclusions of ${first.name}` }).getByText("1 excluded").waitFor({ timeout: 4000 });
    await row.getByRole("button", { name: "Stop excluding gate-skip" }).click();
    await row.getByText("Nothing is excluded").waitFor({ timeout: 4000 });
    await row.getByRole("button", { name: `Exclusions of ${first.name}` }).getByText("exclusions").waitFor({ timeout: 4000 });
    // + Add source: the folder dialog, refused here.
    expected.push("/v1/system/pick-folder");
    const asked = fenced.length;
    await page.locator(q("settings.add")).click();
    await page.locator("[data-toasts]").getByRole("alert").first().waitFor({ timeout: 4000 });
    if (fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join() !== "/v1/system/pick-folder 503") throw new Error("Add source did not ask the desktop, or was answered");
    return `${wire.length} sources · ${first.name} paused and resumed · gate-skip excluded and restored · Add source → pick-folder 503`;
  });

  await behaviour("settings: a model download on this profile is refused before anything is fetched, and said; Confirm before Remove is stored and the Library follows it; Test with nothing configured says so; storage and history are the engine's", async () => {
    const status = await api("GET", "/v1/models");
    // Never start a download that could reach the network: only a profile with no models folder is pressed.
    if (status.models_dir !== null && status.models_dir !== undefined) throw new Error(`this profile has a models folder (${status.models_dir}) — a download could be real; not pressed`);
    await goTo("Settings");
    const model = status.models.find((m) => !m.installed);
    let refusal = "every model installed — nothing to press";
    if (model) {
      expected.push("/v1/models/download");
      const before = (await api("GET", "/v1/jobs")).recent.length;
      await page.getByRole("button", { name: `Download ${model.label}` }).click();
      const toast = page.locator("[data-toasts]").getByRole("alert").filter({ hasText: /models folder/ });
      await toast.waitFor({ timeout: 4000 });
      refusal = (await toast.textContent()).trim();
      const jobs = await api("GET", "/v1/jobs");
      if (jobs.active.some((j) => j.kind === "download") || jobs.recent.length !== before) throw new Error("a download job was started");
    }
    // Confirm before Remove: off — the Library removes without asking; on again — it asks.
    const confirm = page.getByRole("switch", { name: "Confirm before Remove" });
    const was = (await api("GET", "/v1/settings")).confirm_before_trash;
    if (!was) throw new Error("the fixture does not confirm before Remove");
    await confirm.click();
    await until("the switch reads off", () => document.querySelector('[aria-labelledby="set-confirm"]')?.getAttribute("aria-checked") === "false");
    if ((await api("GET", "/v1/settings")).confirm_before_trash !== false) throw new Error("Confirm before Remove was not stored");
    await goTo("Library");
    await card("Cart_Wooden").locator(".open").click();
    await afterFeed(() => page.keyboard.press("Delete"));
    if (await page.getByRole("dialog", { name: "Remove from the library?" }).count()) throw new Error("the Library asked though Settings says not to");
    await goTo("Settings");
    await page.getByRole("switch", { name: "Confirm before Remove" }).click();
    await until("the switch reads on", () => document.querySelector('[aria-labelledby="set-confirm"]')?.getAttribute("aria-checked") === "true");
    // Test: only with no endpoint configured — then no request is made, and the window says why.
    // so it is pressed only where nothing is configured. Otherwise the window must say, before the
    // press, that the endpoint is remote and that Test sends a request — and it is not pressed.
    const settings = await api("GET", "/v1/settings");
    let test;
    if (settings.api_base_url) {
      const where = (await page.locator("[data-endpoint-where]").textContent()).trim();
      const button = (await page.locator('[data-settings="cloud"]').getByRole("button", { name: /^Test/ }).textContent()).trim();
      if (!/remote/.test(where) || !/sends a request/.test(button)) throw new Error(`a remote endpoint is configured, and the window says "${where}" / "${button}"`);
      test = `NOT PRESSED — the fixture names ${settings.api_base_url}; the window says "${where}" and "${button}"`;
    } else {
      await page.locator('[data-settings="cloud"]').getByRole("button", { name: /^Test/ }).click();
      const said = page.locator('[data-tagger="error"]');
      await said.waitFor({ timeout: 4000 });
      test = `with nothing configured: "${(await said.textContent()).trim().slice(0, 50)}"`;
    }
    // Storage and history, as the engine answers them.
    const storage = await api("GET", "/v1/storage");
    const files = (await page.locator('[data-settings="storage"]').textContent()).includes(`${storage.preview_cache_files} file`);
    if (!files) throw new Error("the preview cache's file count is not the engine's");
    const history = (await api("GET", "/v1/history/imports")).batches.length + (await api("GET", "/v1/history/exports")).batches.length;
    const rows = await page.locator('[data-settings="history"] .setting').count();
    if (rows !== history) throw new Error(`history draws ${rows} runs; the engine lists ${history}`);
    return `download refused: "${refusal.slice(0, 60)}" · confirm off → removed without asking, on again · Test ${test} · storage, ${history} run(s)`;
  });
  // ---- Settings → MCP (UI-SPEC §11.5; plan 2026-11-22-v2-p8-mcp-settings) ----

  await behaviour("settings: Enable MCP server runs the real lodestash-mcp on loopback — the token Show reveals lets a client list the tools and no other token does; ↻ Regenerate asks first and locks the old token out; off releases the port", async () => {
    const port = await freePort();
    await goTo("Settings");
    const mcp = page.locator('[data-settings="mcp"]');
    await mcp.getByLabel("Port (1024–65535)").fill(String(port));
    await mcp.getByRole("button", { name: "Save port" }).click();
    await until(`the card says port ${port}`, (p) => document.querySelector('[data-settings="mcp"]')?.textContent?.includes(`on port ${p}`), port);
    await mcp.getByRole("switch", { name: "Enable MCP server" }).click();
    await page.locator('[data-mcp-state="listening"]').waitFor({ timeout: 10_000 });
    const shown = async () => {
      await mcp.getByRole("button", { name: "Show" }).click();
      await until("the token is shown", (s) => document.querySelector(s)?.textContent?.startsWith("lode-mcp-"), q("settings.mcp.token.value"));
      const token = (await page.locator(q("settings.mcp.token.value")).textContent()).trim();
      await mcp.getByRole("button", { name: "Hide" }).click();
      return token;
    };
    const token = await shown();
    const endpoint = `http://127.0.0.1:${port}/mcp`;
    const tools = await mcpList(endpoint, token);
    if (tools.status !== 200 || !tools.names.includes("search_assets")) throw new Error(`tools/list with the token answered ${tools.status}: ${tools.names.join(", ")}`);
    if ((await mcpList(endpoint, "not-the-token-0123456789abcdefghijkl")).status !== 401) throw new Error("another token was let in");
    // ALLOWED ACTIONS (plan 2026-11-22-v2-p8-mcp-allowed): the person switches get_server_info
    // off in the card; the real server refuses it (still listed) while the rest answer; on again.
    const info = () => mcpCall(endpoint, token, "get_server_info");
    const answered = (r) => r.status === 200 && r.result && r.result.isError !== true;
    if (!answered(await info())) throw new Error("get_server_info was refused while switched on");
    const toolSwitch = mcp.locator('[data-mcp-tool="get_server_info"]');
    const flip = async (want) => {
      await toolSwitch.click();
      const by = Date.now() + 5000;
      while ((await api("GET", "/v1/settings/mcp/tools")).tools.find((t) => t.name === "get_server_info").enabled !== want) {
        if (Date.now() > by) throw new Error(`the get_server_info switch never saved ${want}`);
        await new Promise((r) => setTimeout(r, 100));
      }
      await until(`the switch shows ${want}`, ([s, w]) => document.querySelector(s)?.getAttribute("aria-checked") === String(w), ['[data-mcp-tool="get_server_info"]', want]);
    };
    await flip(false);
    if (!(await api("GET", "/v1/settings")).mcp_disabled_tools.includes("get_server_info")) throw new Error("the switch is not in the saved settings");
    const off = await info();
    if (off.status !== 200 || off.result?.isError !== true || !JSON.stringify(off.result).includes("tool_disabled")) throw new Error(`a switched-off tool answered: ${JSON.stringify(off)}`);
    if (!(await mcpList(endpoint, token)).names.includes("get_server_info")) throw new Error("a switched-off tool left tools/list (the docs keep it listed)");
    if (!answered(await mcpCall(endpoint, token, "list_tags"))) throw new Error("a neighbour of the switched-off tool was refused");
    await flip(true);
    if (!answered(await info())) throw new Error("get_server_info stayed refused after it was switched on");
    // ↻ Regenerate asks first; yes restarts the server on a new token, and the old one is refused.
    await mcp.getByRole("button", { name: "↻ Regenerate" }).click();
    const ask = page.getByRole("dialog", { name: "Regenerate the MCP access token?" });
    await ask.waitFor({ timeout: 4000 });
    await ask.getByRole("button", { name: "Regenerate", exact: true }).click();
    await page.locator('[data-mcp-state="listening"]').waitFor({ timeout: 10_000 });
    const fresh = await shown();
    if (fresh === token) throw new Error("Regenerate kept the token");
    const deadline = Date.now() + 10_000;
    while ((await mcpList(endpoint, fresh)).status !== 200) {
      if (Date.now() > deadline) throw new Error("the restarted server never let the new token in");
      await new Promise((r) => setTimeout(r, 200));
    }
    if ((await mcpList(endpoint, token)).status !== 401) throw new Error("the old token still works");
    // The token is never in the settings, the status, or the page once hidden.
    const leaked = [JSON.stringify(await api("GET", "/v1/settings")), JSON.stringify(await api("GET", "/v1/settings/mcp")), await page.content()].some((t) => t.includes(fresh));
    if (leaked) throw new Error("the token is in a read or on the page after Hide");
    await mcp.getByRole("switch", { name: "Enable MCP server" }).click();
    await page.locator('[data-mcp-state="off"]').waitFor({ timeout: 10_000 });
    const released = Date.now() + 5000;
    while (!(await portFree(port))) {
      if (Date.now() > released) throw new Error(`port ${port} is still held after the switch went off`);
      await new Promise((r) => setTimeout(r, 100));
    }
    return `listening on ${endpoint}: ${tools.names.length} tools with the token, 401 without · get_server_info switched off in the card: tool_disabled, still listed, list_tags answers; on again: answers · regenerated: old token 401, new 200 · off: port ${port} free`;
  });

  // ---- Agent safety (R14; plan 2026-12-01-r14-agent-safety, ADR-0044) ----

  await behaviour("settings: ◇ Read-only switches off every tool that writes in one write and its Undo puts them back; a destination's own token made in the card is admitted by the real server and named by get_server_info, the shared token is not, and Revoke (asked first) locks it out", async () => {
    const port = await freePort();
    const { api_key_configured: _read, agent_bytes_released: _released, ...write } = await api("GET", "/v1/settings");
    await api("PUT", "/v1/settings", { ...write, mcp_http_enabled: true, mcp_http_port: port });
    await goTo("Settings");
    const mcp = page.locator('[data-settings="mcp"]');
    await page.locator('[data-mcp-state="listening"]').waitFor({ timeout: 10_000 });
    const poll = async (what, probe) => {
      const by = Date.now() + 10_000;
      for (;;) {
        const got = await probe();
        if (got) return got;
        if (Date.now() > by) throw new Error(`never happened: ${what}`);
        await new Promise((r) => setTimeout(r, 150));
      }
    };
    // Read-only: what writes is the catalog's effect; reads stay on.
    const before = (await api("GET", "/v1/settings/mcp/tools")).tools;
    const writers = before.filter((t) => t.effect !== "read").length;
    await mcp.locator("[data-mcp-readonly]").click();
    const after = await poll("every tool that writes is off", async () => {
      const tools = (await api("GET", "/v1/settings/mcp/tools")).tools;
      return tools.every((t) => t.effect === "read" || !t.enabled) ? tools : null;
    });
    if (after.some((t) => t.effect === "read" && !t.enabled)) throw new Error("Read-only switched a read off");
    await page.locator(".toast").getByRole("button", { name: "Undo" }).click();
    await poll("Undo puts every switch back", async () => (await api("GET", "/v1/settings/mcp/tools")).tools.every((t) => t.enabled));
    // A destination's own token, made in the card and shown on Show.
    const id = (await api("GET", "/v1/settings")).agent_destinations[0].id;
    const well = mcp.locator(`[data-mcp-destination-token="${id}"]`);
    await well.locator("[data-mcp-token-create]").click();
    await poll("the destination has its own token", async () => (await api("GET", "/v1/settings")).agent_destinations[0].own_token);
    await well.getByRole("button", { name: "Show" }).click();
    await until("its token is shown", (s) => document.querySelector(s)?.textContent?.startsWith("lode-dst-"), q("settings.mcp.dest.token.value"));
    const own = (await page.locator(q("settings.mcp.dest.token.value")).textContent()).trim();
    await well.getByRole("button", { name: "Hide" }).click();
    const endpoint = `http://127.0.0.1:${port}/mcp`;
    const named = await poll("the restarted server lets the destination's token in, and the app names it", async () => {
      const r = await mcpTool(endpoint, own, "get_server_info", {}).catch(() => null);
      return r?.answer?.agent_destination === id ? r : null;
    });
    const shared = (await api("POST", "/v1/settings/mcp/token")).token;
    const anyone = await mcpTool(endpoint, shared, "get_server_info", {});
    if (anyone.status !== 200 || anyone.answer?.agent_destination !== undefined) throw new Error(`the shared token was named a destination: ${JSON.stringify(anyone.answer)}`);
    const leaked = [JSON.stringify(await api("GET", "/v1/settings")), JSON.stringify(await api("GET", "/v1/settings/mcp")), await page.content()].some((t) => t.includes(own));
    if (leaked) throw new Error("the destination's token is in a read or on the page after Hide");
    // Revoke asks first; yes locks the host out.
    await well.getByRole("button", { name: /^Revoke the access token of/ }).click();
    const ask = page.getByRole("dialog", { name: /^Revoke .*'s token\?$/ });
    await ask.waitFor({ timeout: 4000 });
    await ask.getByRole("button", { name: "Revoke", exact: true }).click();
    await poll("the token is taken away", async () => !(await api("GET", "/v1/settings")).agent_destinations[0].own_token);
    await poll("the restarted server refuses the revoked token", async () => (await mcpList(endpoint, own)).status === 401);
    if ((await mcpList(endpoint, shared)).status !== 200) throw new Error("the shared token stopped working");
    const { api_key_configured: _r2, agent_bytes_released: _r3, ...off } = await api("GET", "/v1/settings");
    await api("PUT", "/v1/settings", { ...off, mcp_http_enabled: false });
    await page.locator('[data-mcp-state="off"]').waitFor({ timeout: 10_000 });
    return `Read-only: ${writers} of ${before.length} tools off, reads on; Undo: all on · own token ${own.slice(0, 9)}… admitted, named ${named.answer.agent_destination}; the shared token named none · revoked (asked first): 401, the shared token 200`;
  });

  // ---- An agent's one-tag write waits for the person (R21; plan 2026-12-01-r21-agent-writes, ADR-0047) ----

  await behaviour("agents: an add_tag through the real lodestash-mcp waits for approval — nothing written while it waits; the prompt opens by itself asking to add a tag, + subject:gate-parked; Deny there writes nothing; approved, it is written as the agent producer's, never ai:legacy-agent", async () => {
    const port = await freePort();
    const before = await api("GET", "/v1/settings");
    const { api_key_configured: _read, agent_bytes_released: _released, ...write } = before;
    await api("PUT", "/v1/settings", { ...write, mcp_http_enabled: true, mcp_http_port: port, agent_producer_id: "codex@gate", mcp_vocabulary_policy: "open" });
    await goTo("Settings");
    await page.locator('[data-mcp-state="listening"]').waitFor({ timeout: 10_000 });
    const { token } = await api("POST", "/v1/settings/mcp/token");
    const endpoint = `http://127.0.0.1:${port}/mcp`;
    const rock = (await api("GET", "/v1/library/assets?limit=500")).assets.find((a) => a.name === "Rock_Mossy_03")?.id;
    if (rock === undefined) throw new Error("the fixture has no Rock_Mossy_03");
    const holders = async () => (await api("GET", `/v1/assets/${rock}`)).tag_provenance.filter((t) => t.value === "gate-parked").map((t) => t.source);
    const ask = async () => {
      const r = await mcpTool(endpoint, token, "add_tag", { asset_id: rock, namespace: "subject", value: "gate-parked" });
      if (r.status !== 200 || r.error || r.answer?.kind !== "add_tag" || r.answer?.state !== "awaiting_approval") throw new Error(`add_tag answered ${r.status}: ${JSON.stringify(r.answer)}`);
      return r.answer.job_id;
    };
    const settledAs = async (job, want) => {
      for (let i = 0; ; i++) {
        const state = (await api("GET", `/v1/jobs/${job}`)).state;
        if (state === want) return;
        if (i > 100 || !["awaiting_approval", "queued", "running"].includes(state)) throw new Error(`job ${job} is ${state}, not ${want}`);
        await new Promise((r) => setTimeout(r, 100));
      }
    };
    // A request decided while the prompt shows it (Deny there, or approved below from outside the
    // page) is no longer waiting: the prompt's next read of its preview is the engine's 409, on
    // which it closes (ApprovalFlow) — expected here, and only for this check.
    expected.push("/preview");
    try {
      const first = await ask();
      if ((await holders()).length) throw new Error("the tag was written before the person approved");
      const prompt = page.locator(q("approval"));
      await prompt.waitFor({ timeout: 6000 });
      const title = (await page.locator(q("approval.title")).textContent()).trim();
      if (title !== "An agent is asking to add a tag") throw new Error(`the prompt is titled "${title}"`);
      await prompt.getByText("+ subject:gate-parked").waitFor({ timeout: 4000 });
      await page.locator(q("approval.deny")).click();
      await prompt.waitFor({ state: "detached", timeout: 4000 });
      await settledAs(first, "cancelled");
      if ((await holders()).length) throw new Error("a denied add_tag wrote its tag");
      // Asked again and approved: written as the producer's.
      const second = await ask();
      await api("POST", `/v1/jobs/${second}/approve`, {});
      await settledAs(second, "done");
      const done = await api("GET", `/v1/jobs/${second}`);
      if (typeof done.result?.operation_id === "number") agentTagOps.push(done.result.operation_id);
      const sources = await holders();
      if (sources.join() !== "ai:codex@gate") throw new Error(`the approved tag is held by ${sources.join(", ") || "nobody"}`);
      await prompt.waitFor({ state: "detached", timeout: 4000 });
      const now = await api("GET", "/v1/settings");
      const { api_key_configured: _r, agent_bytes_released: _b, ...keep } = now;
      await api("PUT", "/v1/settings", { ...keep, mcp_vocabulary_policy: before.mcp_vocabulary_policy, mcp_http_enabled: false });
      await page.locator('[data-mcp-state="off"]').waitFor({ timeout: 10_000 });
      return `add_tag parked (kind add_tag, awaiting_approval), nothing written · prompt "${title}" with + subject:gate-parked · Deny: cancelled, nothing written · approved: held by ${sources.join()}`;
    } finally {
      expected.splice(expected.indexOf("/preview"), 1);
    }
  });

  // ---- Import into the project (UI-SPEC §16.2; typed answers, P8 Task 8a) ----

  await behaviour("import: an asset already in the project is answered as such, nothing started; another starts an import the tray follows", async () => {
    const importInto = async (name) => {
      await card(name).locator(".open").click({ button: "right" });
      await page.getByRole("menuitem", { name: /^Import into MyRPG/ }).click();
    };
    const before = (await api("GET", "/v1/jobs")).active.length;
    await importInto("Beaver_LowPoly"); // the fixture's import record: Beaver_LowPoly is in MyRPG
    await page.locator("[data-toasts]").getByRole("status").filter({ hasText: "Already in MyRPG" }).waitFor({ timeout: 4000 });
    if ((await api("GET", "/v1/jobs")).active.length !== before) throw new Error("an import was started for an asset already in the project");
    await importInto("Fern_Cluster_01");
    await page.locator("[data-toasts]").getByRole("status").filter({ hasText: "Importing Fern_Cluster_01 → MyRPG" }).waitFor({ timeout: 4000 });
    const tray = page.locator("[data-jobs]");
    await tray.waitFor({ timeout: 4000 });
    const jobs = await api("GET", "/v1/jobs");
    const job = [...jobs.active, ...jobs.recent].find((j) => j.kind === "import");
    if (!job) throw new Error("no import job is listed");
    const said = (await tray.locator(`[data-job]`).first().textContent()).replace(/\s+/g, " ").trim();
    // No editor is attached to drain the queue: a job still waiting is stopped, so nothing lingers.
    if (job.cancellable && !["done", "error", "cancelled"].includes(job.state)) await api("POST", `/v1/jobs/${job.job_id}/cancel`);
    return `Beaver_LowPoly: already in MyRPG, nothing started · Fern_Cluster_01: ${job.state} — tray "${said.slice(0, 70)}"`;
  });
  // ---- Packages (plan P7 Screens B, item 1; UI-SPEC §4, §15) ----

  const packLine = (name) => page.locator('[data-screen="packages"] li[data-pack]').filter({ has: page.locator(".name", { hasText: new RegExp(`^${name}$`) }) });

  await behaviour("packages: grouped by publisher with the engine's counts; ◉ Stats shows the pack's figures and folders, Escape returns focus; Browse — by keyboard — opens the Library on that pack", async () => {
    await goTo("Packages");
    const wire = (await api("GET", "/v1/packages/overview")).packages;
    await page.locator(q("packages.pack")).waitFor({ timeout: 4000 });
    const groups = await page.locator('[data-screen="packages"] section[aria-label]').evaluateAll((els) => els.map((el) => el.getAttribute("aria-label")));
    const publishers = [...new Set(wire.map((p) => p.publisher))];
    if (groups.join() !== publishers.join()) throw new Error(`the cards are ${groups}; the engine's publishers are ${publishers}`);
    for (const p of wire) {
      const figures = await packLine(p.name).locator(".figure").allTextContents();
      if (figures[0] !== String(p.count)) throw new Error(`${p.name} reads ${figures[0]} assets; the engine counts ${p.count}`);
      if (!/\d/.test(figures[1] ?? "")) throw new Error(`${p.name} draws no size`);
      const unid = await packLine(p.name).getByText(/\d+ unid$/).count();
      if ((p.unidentified > 0) !== (unid === 1)) throw new Error(`${p.name}: ${p.unidentified} unidentified, pill drawn ${unid}`);
    }
    // ◉ Stats: the pack's tiles and its folders, as package_tree answers them.
    const first = wire[0];
    const opener = packLine(first.name).getByRole("button", { name: `Stats of ${first.name}` });
    await opener.click();
    const modal = page.locator(`[data-pack-stats="${first.id}"]`);
    await modal.waitFor({ timeout: 4000 });
    if (!new RegExp(`${first.count}\\s*assets`).test(await modal.textContent())) throw new Error("the modal's tiles do not count the pack's assets");
    const tree = (await api("GET", `/v1/packages/${first.id}/tree`)).folders.filter((f) => f.depth === 1).map((f) => f.name);
    if (tree.length) {
      await modal.locator("[data-pack-tree]").waitFor({ timeout: 4000 });
      const drawn = await modal.locator("[data-folder]").evaluateAll((els) => els.map((el) => el.getAttribute("data-folder")).filter((p) => !p.includes("/")));
      if (drawn.join() !== tree.join()) throw new Error(`the tree draws ${drawn}; package_tree answers ${tree}`);
    } else await modal.getByText("No folders").waitFor({ timeout: 4000 });
    // §15's extras are package_details': the tags (tag · count, in its order), the three heaviest, the meta line.
    const details = await api("GET", `/v1/packages/${first.id}/details`);
    if (details.tags.length) {
      await modal.locator("[data-pack-tags]").waitFor({ timeout: 4000 });
      const chips = (await modal.locator("[data-pack-tag]").allTextContents()).map((t) => t.trim());
      const want = details.tags.map((t) => `${t.tag} · ${t.count}`);
      if (chips.join() !== want.join()) throw new Error(`TAGS IN THIS PACK draws ${chips}; package_details answers ${want}`);
    } else await modal.getByText("no tags yet").waitFor({ timeout: 4000 });
    await modal.locator("[data-pack-heaviest]").waitFor({ timeout: 4000 });
    const heavy = await modal.locator("[data-pack-heaviest] .title").allTextContents();
    if (heavy.join() !== details.heaviest.map((a) => a.name).join()) throw new Error(`HEAVIEST IN PACK draws ${heavy}; package_details answers ${details.heaviest.map((a) => a.name)}`);
    const metaText = await modal.locator(".desc").first().textContent();
    const exported = details.active_project ? `${details.imported_to_active} exported to ${details.active_project}` : `${details.imported_anywhere} exported`;
    if (!metaText.includes(exported) || (first.license && !metaText.includes(first.license))) throw new Error(`the meta line reads "${metaText}"; want the licence (${first.license}) and "${exported}"`);
    await page.keyboard.press("Escape");
    await modal.waitFor({ state: "detached", timeout: 4000 });
    if (!(await opener.evaluate((el) => el === document.activeElement))) throw new Error("Escape did not return focus to ◉ Stats");
    // Browse →, by keyboard: the Library on that pack.
    await packLine(first.name).getByRole("button", { name: `Browse ${first.name}` }).focus();
    await page.keyboard.press("Enter");
    await page.locator('[data-screen="library"]').waitFor({ timeout: 4000 });
    const want = `${first.count} ${first.count === 1 ? "asset" : "assets"} · ${first.name}`;
    await until(`the Library lists ${want}`, ([w, s]) => document.querySelector(s)?.textContent === w, [want, q("library.toolbar.count")]);
    return `${groups.length} publisher(s), ${wire.length} packs counted · ${first.name}: tiles, ${tree.length} top folder(s), ${details.tags.length} tag(s), heaviest ${heavy.length}, "${metaText.trim()}", Esc → ◉ Stats · Browse (Enter) → "${want}"`;
  });

  await behaviour("packages: Add to Library and Keep cached are written and read back; Retarget… asks the desktop for the archive and is refused, saying so", async () => {
    await goTo("Packages");
    const first = (await api("GET", "/v1/packages/overview")).packages[0];
    await packLine(first.name).getByRole("button", { name: `Stats of ${first.name}` }).click();
    const modal = page.locator(`[data-pack-stats="${first.id}"]`);
    await modal.waitFor({ timeout: 4000 });
    for (const [title, field] of [["Add to Library", "pinned"], ["Keep cached", "keep_cached"]]) {
      const toggle = modal.getByRole("switch", { name: title });
      await afterFeed(() => toggle.click());
      await modal.locator(`[aria-labelledby="${field === "pinned" ? "pack-pin" : "pack-keep"}-${first.id}"][aria-checked="true"]`).waitFor({ timeout: 4000 });
      const stored = (await api("GET", "/v1/packages/overview")).packages.find((p) => p.id === first.id)[field];
      if (stored !== true) throw new Error(`${title}: the engine stored ${stored}`);
      await afterFeed(() => toggle.click());
      if ((await api("GET", "/v1/packages/overview")).packages.find((p) => p.id === first.id)[field] !== false) throw new Error(`${title} did not come off`);
    }
    await page.keyboard.press("Escape");
    await modal.waitFor({ state: "detached", timeout: 4000 });
    // Retarget… is offered where the archive is gone (every pack of the fixture: no archive is written).
    const missing = (await api("GET", "/v1/packages/overview")).packages.find((p) => !p.archive_present);
    if (!missing) return "pinned and kept, both read back; no pack has a missing archive, so Retarget… is not offered";
    expected.push("/v1/system/pick-file"); // 503: a window-less app under an override has no desktop
    const asked = fenced.length;
    await packLine(missing.name).getByRole("button", { name: `Retarget ${missing.name}` }).click();
    const toast = page.locator("[data-toasts]").getByRole("alert");
    await toast.waitFor({ timeout: 4000 });
    const made = fenced.slice(asked).map((r) => `${r.pathname} ${r.status}`).join();
    if (made !== "/v1/system/pick-file 503") throw new Error(`Retarget asked the desktop for: ${made}`);
    if (await page.getByRole("dialog", { name: "Point the pack at this archive?" }).count()) throw new Error("the retarget question opened without an archive chosen");
    return `pinned and kept, both read back · Retarget… → pick-file 503 → "${(await toast.first().textContent()).trim().slice(0, 70)}"`;
  });

  // ---- The sealed pack's first extraction (plan P7 Screens E, item 2; UI-SPEC §0.2) ----
  //
  // LAST among the behaviours (with the one after it, which needs its extraction), on purpose: the
  // extraction is real and mints the fixture's 20th asset, and every state and check above measures
  // the prototype's 19. A check added after these sees 20.

  const MARK = { model_3d: "Model", texture: "Texture", audio: "Sound", image: "Image", sprite: "Sprite", material: "Material", font: "Font" };

  await behaviour("unity: Stone Cliffs, never extracted — the rail counts package_entries' folders, each entry carries its type's mark; a picture (with its archived .meta's colour space) and a model are drawn from the archive before extraction, a script's text and a prefab's hierarchy are listed as the engine reads them (designs 9); Extract this file is a real first extraction: the entry reads extracted and the library counts a 20th asset", async () => {
    const sealed = (await api("GET", "/v1/packages/overview")).packages.find((p) => p.name === "Stone Cliffs");
    if (!sealed) throw new Error("the fixture has no Stone Cliffs pack");
    if (sealed.count !== 0 || sealed.extracted) throw new Error(`Stone Cliffs is not sealed: ${sealed.count} asset(s), extracted ${sealed.extracted}`);
    const assets = async () => (await api("GET", "/v1/library/assets?limit=500")).assets.length;
    if ((await assets()) !== 19) throw new Error(`the library holds ${await assets()} assets before the extraction, not the 19`);
    await addToLibrary("Stone Cliffs");
    await goTo("Unity Assets", "unity");
    await unityCard("Stone Cliffs").getByRole("button", { name: "Open Stone Cliffs" }).click();
    const browser = page.locator(`[data-pack-browser="${sealed.id}"]`);
    await browser.locator("[data-entry]").first().waitFor({ timeout: 4000 });
    const wire = await api("GET", `/v1/packages/${sealed.id}/entries`);
    if (wire.entries.some((e) => e.extracted)) throw new Error("an entry of the sealed pack is extracted already");
    // The rail: All entries, then every folder package_entries counts, as it counts them.
    await browser.locator('[data-entry-tree] [data-folder=""]').waitFor({ timeout: 4000 });
    const rail = await browser.locator("[data-entry-tree] [data-folder]").evaluateAll((els) => els.map((el) => `${el.getAttribute("data-folder")}=${el.querySelector(".count")?.textContent}`));
    const wantRail = [`=${wire.total}`, ...(wire.folders ?? []).map((f) => `${f.path}=${f.recursive}`)];
    if (rail.join() !== wantRail.join()) throw new Error(`the rail reads ${rail}; package_entries answers ${wantRail}`);
    // Each entry's mark is its media_type's; none where the engine says null.
    for (const e of wire.entries) {
      const drawn = (await browser.locator(`[data-entry="${e.guid}"] [role="img"]`).count()) ? await browser.locator(`[data-entry="${e.guid}"] [role="img"]`).getAttribute("aria-label") : null;
      const want = e.media_type ? MARK[e.media_type] : null;
      if (drawn !== want) throw new Error(`${e.pathname} is marked ${drawn}; its media_type is ${e.media_type}`);
    }
    const base = (e) => e.pathname.split("/").pop();
    const picture = wire.entries.find((e) => e.media_type === "image" || e.media_type === "texture");
    const model = wire.entries.find((e) => e.media_type === "model_3d");
    if (!picture || !model) throw new Error("Stone Cliffs has no picture or no model entry to preview");
    // The picture, drawn from the archive (package_entry_preview) before anything is extracted.
    await browser.locator(`[data-entry="${picture.guid}"]`).getByRole("button", { name: base(picture), exact: true }).click();
    const shown = `[data-entry-preview="${picture.guid}"] img`;
    await until(`${base(picture)} is drawn from the archive`, (s) => {
      const img = document.querySelector(s);
      return !!img && img.complete && img.naturalWidth > 0;
    }, shown);
    const size = await page.locator(shown).evaluate((img) => `${img.naturalWidth}×${img.naturalHeight}`);
    // Its import colour space, off its asset.meta in the archive (PackEntry.color_space), in its line.
    if (picture.color_space !== "srgb") throw new Error(`package_entries says ${base(picture)}'s colour space is ${picture.color_space}, not srgb`);
    await browser.locator(`[data-entry-preview="${picture.guid}"]`).getByText(" · sRGB · in the archive only").waitFor({ timeout: 4000 });
    // A model: drawn from the archive too (package_entry_preview renders it), before extraction.
    // Its live view waits until the still is read: the still goes once the model is drawn.
    let releaseMesh;
    const meshHeld = new Promise((resolve) => (releaseMesh = resolve));
    const meshRoute = /\/v1\/packages\/\d+\/entries\/[^/]+\/mesh$/;
    // Each answer's status: a `busy` (both heavy-work slots taken by the still's render) is asked
    // again by the viewer (`whenFree`), so only the answered reads are counted.
    const meshAnswers = [];
    await page.route(meshRoute, async (route) => {
      await meshHeld;
      const response = await route.fetch();
      meshAnswers.push(response.status());
      await route.fulfill({ response });
    });
    let modelSize, orbited;
    try {
      await browser.locator(`[data-entry="${model.guid}"]`).getByRole("button", { name: base(model), exact: true }).click();
      const modelShown = `[data-entry-preview="${model.guid}"] img`;
      await until(`${base(model)} is drawn from the archive`, (s) => {
        const img = document.querySelector(s);
        return !!img && img.complete && img.naturalWidth > 0;
      }, modelShown);
      modelSize = await page.locator(modelShown).evaluate((img) => `${img.naturalWidth}×${img.naturalHeight}`);
      // …and orbited before extraction (designs 14 §3): the sealed entry is no asset, so its own
      // mesh is read out of the archive (package_entry_mesh), untextured, and the caption says how
      // to move it. The engine's answer first, as the viewport will read it.
      const answered = await fetch(`${origin}/v1/packages/${sealed.id}/entries/${model.guid}/mesh`, { headers: { cookie, origin } });
      const lsm = Buffer.from(await answered.arrayBuffer());
      if (answered.status !== 200 || lsm.subarray(0, 4).toString() !== "LSM1") throw new Error(`package_entry_mesh answered ${answered.status}, ${lsm.length} bytes`);
      const pane = `[data-entry-preview="${model.guid}"]`;
      const asked = Date.now();
      releaseMesh();
      await until(`${base(model)} is orbited`, (s) => document.querySelector(`${s} [data-viewer]`)?.getAttribute("data-viewer") === "ready", pane);
      const ms = Date.now() - asked;
      const facts = await page.locator(`${pane} [data-viewer]`).evaluate((v) => ({ tris: Number(v.getAttribute("data-triangles")), painted: Number(v.getAttribute("data-painted")) }));
      const said = await page.locator(`${pane} [data-anchor="pack.pane.caption"]`).textContent();
      if (said !== "drag to orbit · scroll zooms · double-click fits") throw new Error(`the caption reads "${said}"`);
      if (!(facts.tris > 0) || facts.painted !== 0) throw new Error(`the viewport reports ${JSON.stringify(facts)}`);
      const read = meshAnswers.filter((s) => s === 200).length;
      if (read !== 1 || meshAnswers.some((s) => s !== 200 && s !== 429)) throw new Error(`the entry's mesh was answered ${JSON.stringify(meshAnswers)} — read ${read} time(s), not once`);
      if ((await page.locator(`${pane} img`).count()) !== 0) throw new Error("the still is drawn under the live model");
      orbited = `orbited from package_entry_mesh (${lsm.length} B LSM1, ${facts.tris} triangles, untextured) ${ms} ms after it was let through`;
    } finally {
      releaseMesh();
      await page.unroute(meshRoute);
    }
    // A script: its text, read from the archive (package_entry_text) and listed as the engine
    // answers it, line for line (designs 9).
    const script = wire.entries.find((e) => e.pathname?.endsWith(".cs"));
    if (!script) throw new Error("Stone Cliffs has no script entry");
    await browser.locator(`[data-entry="${script.guid}"]`).getByRole("button", { name: base(script), exact: true }).click();
    const code = browser.locator(`[data-entry-preview="${script.guid}"] [data-entry-listing="text"]`);
    await code.waitFor({ timeout: 6000 });
    const read = await api("GET", `/v1/packages/${sealed.id}/entries/${script.guid}/text`);
    const listedText = await code.locator('[data-anchor="pack.pane.code.text"]').textContent();
    if (listedText !== read.text.replace(/\n$/, "")) throw new Error(`the pane lists ${JSON.stringify(listedText)}; package_entry_text answers ${JSON.stringify(read.text)}`);
    const gutter = (await code.locator('[data-anchor="pack.pane.code.gutter"]').textContent()).split("\n").length;
    if (gutter !== read.lines || read.truncated) throw new Error(`the gutter numbers ${gutter} lines; package_entry_text says ${read.lines}, truncated ${read.truncated}`);
    // A prefab: its hierarchy (package_entry_hierarchy), a row per node as the engine answers it.
    const prefab = wire.entries.find((e) => e.pathname?.endsWith(".prefab"));
    if (!prefab) throw new Error("Stone Cliffs has no prefab entry");
    await browser.locator(`[data-entry="${prefab.guid}"]`).getByRole("button", { name: base(prefab), exact: true }).click();
    const tree = browser.locator(`[data-entry-preview="${prefab.guid}"] [data-entry-listing="hierarchy"]`);
    await tree.waitFor({ timeout: 6000 });
    const nodes = (await api("GET", `/v1/packages/${sealed.id}/entries/${prefab.guid}/hierarchy`)).nodes;
    const rows = await tree.locator(".row").evaluateAll((els) => els.map((el) => el.querySelector(".name")?.textContent));
    if (rows.join("|") !== nodes.map((n) => n.name).join("|")) throw new Error(`the pane lists ${rows}; package_entry_hierarchy answers ${nodes.map((n) => n.name)}`);
    const spawner = nodes.find((n) => n.components.includes("CliffSpawner"));
    if (!spawner) throw new Error(`no node of ${base(prefab)} carries CliffSpawner by its script's name: ${JSON.stringify(nodes)}`);
    if ((await api("GET", `/v1/packages/${sealed.id}/entries`)).entries.some((e) => e.extracted)) throw new Error("reading a prefab or a script extracted something");
    if (await browser.locator(`[data-entry="${model.guid}"]`).getByText("✓ extracted", { exact: true }).count()) throw new Error("drawing the model extracted it");
    // Extract this file, on the picture: a job; the entry then reads extracted and is an asset.
    await browser.locator(`[data-entry="${picture.guid}"]`).getByRole("button", { name: base(picture), exact: true }).click();
    await browser.locator(`[data-entry-preview="${picture.guid}"]`).getByRole("button", { name: "▶ Extract this file" }).click();
    await page.locator("[data-jobs] [data-job]").getByText("Extract 1 entry from Stone Cliffs").first().waitFor({ timeout: 4000 });
    await browser.locator(`[data-entry="${picture.guid}"]`).getByText("✓ extracted", { exact: true }).waitFor({ timeout: 8000 }); // the job, then the writer's materialisation
    const after = (await api("GET", `/v1/packages/${sealed.id}/entries`)).entries.find((e) => e.guid === picture.guid);
    if (!after.extracted || after.asset_id == null) throw new Error(`after the extraction package_entries says ${JSON.stringify(after)}`);
    if ((await assets()) !== 20) throw new Error(`the library holds ${await assets()} assets after the first extraction, not 20`);
    return `rail ${rail.length} rows as counted · ${wire.entries.length} entries marked · ${base(picture)} drawn ${size} before extraction · sRGB said · ${base(model)} drawn ${modelSize} before extraction, ${orbited} · ${base(script)}: ${read.lines} lines of ${read.language} listed as read · ${base(prefab)}: ${nodes.length} objects listed as read, ${spawner.name} carrying CliffSpawner · extracted → asset ${after.asset_id}, 20 in the library`;
  });

  await behaviour("unity: Stone Cliffs' preview pane — a sound is drawn as its waveform from the archive before extraction; ⇢ Add to project counts what the extracted picture needs, and adds it to the active project as a job whose typed result is said", async () => {
    const sealed = (await api("GET", "/v1/packages/overview")).packages.find((p) => p.name === "Stone Cliffs");
    const project = (await api("GET", "/v1/projects")).projects.find((p) => p.is_active);
    if (!project) throw new Error("the fixture has no active project");
    await addToLibrary("Stone Cliffs"); // each behaviour starts on a new profile's pins
    await goTo("Unity Assets", "unity");
    await unityCard("Stone Cliffs").getByRole("button", { name: "Open Stone Cliffs" }).click();
    const browser = page.locator(`[data-pack-browser="${sealed.id}"]`);
    await browser.locator("[data-entry]").first().waitFor({ timeout: 4000 });
    const wire = await api("GET", `/v1/packages/${sealed.id}/entries`);
    const base = (e) => e.pathname.split("/").pop();
    const sound = wire.entries.find((e) => e.media_type === "audio" && !e.extracted);
    const picture = wire.entries.find((e) => (e.media_type === "image" || e.media_type === "texture") && e.extracted);
    if (!sound || !picture) throw new Error("Stone Cliffs has no unextracted sound or no extracted picture (the check before extracts it)");
    // The sound: package_entry_waveform's 24 bars, drawn before extraction, its length in the line.
    await browser.locator(`[data-entry="${sound.guid}"]`).getByRole("button", { name: base(sound), exact: true }).click();
    const wave = await api("GET", `/v1/packages/${sealed.id}/entries/${sound.guid}/waveform?bars=24`);
    await browser.locator(`[data-entry-preview="${sound.guid}"] [data-entry-wave="${wave.peaks.length}"]`).waitFor({ timeout: 4000 });
    const sec = Math.max(1, Math.round(wave.duration_s));
    const length = `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, "0")}`;
    await browser.locator(`[data-entry-preview="${sound.guid}"]`).getByText(` · ${length} · in the archive only`).waitFor({ timeout: 4000 });
    if (await browser.locator(`[data-entry="${sound.guid}"]`).getByText("✓ extracted", { exact: true }).count()) throw new Error("drawing the waveform extracted the sound");
    // ▶ plays it out of the archive (package_entry_audio): its own bytes, typed, served with a range.
    const audioPath = `/v1/packages/${sealed.id}/entries/${sound.guid}/audio`;
    const heard = page.waitForResponse((r) => new URL(r.url()).pathname === audioPath, { timeout: 6000 });
    await browser.locator(`[data-entry-play="${sound.guid}"]`).getByRole("button", { name: `Play ${base(sound)}` }).click();
    const served = await heard;
    const type = served.headers()["content-type"] ?? "";
    if (![200, 206].includes(served.status()) || !type.startsWith("audio/")) throw new Error(`${audioPath} answered ${served.status()} ${type}`);
    const ranged = await fetch(`${origin}${audioPath}`, { headers: { cookie, range: "bytes=0-11" } });
    const head = Buffer.from(await ranged.arrayBuffer());
    if (ranged.status !== 206 || head.length !== 12 || head.subarray(0, 4).toString() !== "RIFF") throw new Error(`a range of the sound answered ${ranged.status}, ${head.length} bytes`);
    await browser.locator(`[data-entry-play="${sound.guid}"]`).getByRole("button", { name: `Pause ${base(sound)}` }).waitFor({ timeout: 4000 });
    await browser.locator(`[data-entry-play="${sound.guid}"]`).getByRole("button", { name: `Pause ${base(sound)}` }).click();
    if (await browser.locator(`[data-entry="${sound.guid}"]`).getByText("✓ extracted", { exact: true }).count()) throw new Error("playing the sound extracted it");
    // The picture: what it needs from the archive (package_entry_dependencies), said beside ⇢ Add to project.
    await browser.locator(`[data-entry="${picture.guid}"]`).getByRole("button", { name: base(picture), exact: true }).click();
    const deps = await api("GET", `/v1/packages/${sealed.id}/entries/${picture.guid}/dependencies`);
    const counted = browser.locator(`[data-entry-deps="${picture.guid}"] [data-entry-deps-count="${deps.entries.length}"]`);
    await counted.waitFor({ timeout: 4000 });
    const countLine = (await counted.textContent()).trim();
    if (!countLine.includes(project.name)) throw new Error(`the count says "${countLine}", not the active project ${project.name}`);
    // ⇢ Add to project, by keyboard: a job of kind add_to_project, said as it starts and once it is done.
    const add = browser.locator(`[data-entry-preview="${picture.guid}"] [data-entry-add]`);
    if (!(await add.isEnabled())) throw new Error("⇢ Add to project is disabled with a project active");
    await add.focus();
    await page.keyboard.press("Enter");
    await page.locator("[data-toasts]").getByText(`Adding ${base(picture)} to ${project.name}`).first().waitFor({ timeout: 4000 });
    const done = page.locator("[data-toasts]").getByText(new RegExp(`^(Added ${base(picture)} to|Nothing new for) ${project.name}`)).first();
    await done.waitFor({ timeout: 8000 });
    const job = (await api("GET", "/v1/jobs")).recent.find((j) => j.kind === "add_to_project" && j.state === "done");
    const result = job ? (await api("GET", `/v1/jobs/${job.job_id}`)).result : null;
    const said = (await done.textContent()).trim();
    if (!result) throw new Error(`no finished add_to_project job with a result; the toast says "${said}"`);
    const queued = `${result.queued} ${result.queued === 1 ? "asset" : "assets"} importing`;
    if (result.queued > 0 ? !said.includes(queued) : !said.startsWith("Nothing new")) throw new Error(`the toast says "${said}"; the job's result is ${JSON.stringify(result)}`);
    if (result.extracted !== 0) throw new Error(`an extracted picture was extracted again: ${JSON.stringify(result)}`);
    return `${base(sound)}: ${wave.peaks.length} bars, ${length}, ▶ ${type} (a range: 206), still in the archive only · ${base(picture)}: "${countLine.slice(0, 60)}…" · ⇢ Add (Enter) → "${said}"`;
  });

  // ---- the command palette and drag-in (UI-SPEC §0.6) ----

  const palette = () => page.locator("[data-palette]");
  const paletteField = () => palette().getByRole("combobox");
  const paletteActive = () => palette().locator('[role="option"][aria-selected="true"] .label').textContent();

  await behaviour("palette: Ctrl+K opens it from the search box with focus in its field; typed for, Enter goes to that screen; Escape closes it and gives focus back; behind a dialog it never opens", async () => {
    const box = page.locator(`${q("topbar.search")} input`);
    await box.focus();
    await page.keyboard.press("Control+k");
    await palette().waitFor({ timeout: 4000 });
    if (!(await paletteField().evaluate((el) => el === document.activeElement))) throw new Error("the palette's field does not have focus");
    await page.keyboard.press("Escape");
    await palette().waitFor({ state: "detached", timeout: 4000 });
    if (!(await box.evaluate((el) => el === document.activeElement))) throw new Error("Escape did not give focus back to the search box");
    await page.keyboard.press("Control+k");
    await paletteField().fill("tras");
    const first = (await paletteActive()).trim();
    if (first !== "Trash") throw new Error(`"tras" put the cursor on ${first}`);
    await page.keyboard.press("Enter");
    await page.locator('[data-screen="trash"]').waitFor({ timeout: 4000 });
    // A modal's blocking scope stops the key: Remove's question is up, Ctrl+K opens nothing.
    await page.locator('nav[aria-label="Main"] button', { hasText: "Library" }).click();
    await card("Fern_Cluster_01").locator(".open").click();
    await page.keyboard.press("Delete");
    const ask = page.getByRole("dialog", { name: "Remove from the library?" });
    await ask.waitFor({ timeout: 4000 });
    await page.keyboard.press("Control+k");
    await page.waitForTimeout(200);
    if (await palette().count()) throw new Error("Ctrl+K opened the palette over a dialog");
    await page.keyboard.press("Escape");
    await ask.waitFor({ state: "detached", timeout: 4000 });
    return 'opened from the box, closed by Escape (focus back), "tras" → Trash, stopped behind Remove\'s question';
  });

  await behaviour("palette: an asset found by the engine's name search is shown in the Library, selected; an action on it runs through the asset intents and is stored", async () => {
    await page.keyboard.press("Control+k");
    await paletteField().fill("cart_wood");
    await palette().locator('[data-command^="asset:"]').first().waitFor({ timeout: 4000 });
    const found = (await paletteActive()).trim();
    if (found !== "Cart_Wooden") throw new Error(`the palette's first asset is ${found}`);
    await page.keyboard.press("Enter");
    await until("the inspector describes Cart_Wooden", (s) => document.querySelector(s)?.textContent?.includes("Cart_Wooden"), q("inspector.name"));
    await page.keyboard.press("Control+k");
    await paletteField().fill("add to fav");
    await palette().locator('[data-command="action:favorite"]').waitFor({ timeout: 4000 });
    await afterFeed(() => page.keyboard.press("Enter"));
    const starred = (await api("GET", "/v1/library/assets?favorites=true&limit=50")).assets.map((a) => a.name);
    if (starred.join() !== "Cart_Wooden") throw new Error(`favorites after the palette's action: ${starred}`);
    return `"cart_wood" → Cart_Wooden selected; "add to fav" → set_favorite stored`;
  });

  // Designs 5 §2: a jump's scrollIntoView reaches every scroll container above the card, the
  // shell's main (`overflow: hidden`) among them. While a box in the column was positioned against
  // main, main had a scroll range, and a jump scrolled it under the screen head for good.
  await behaviour("palette: Settings › jumps scroll only Settings' column — the card lands in it, the shell's main never moves and the screen head stays in view", async () => {
    const said = [];
    // Designs 6 §1: EXTRACTED PACKS — WORKSPACE has its own jump, found by "workspace", "reclaim" and its name.
    for (const [typed, section] of [["watched sources", "sources"], ["storage", "storage"], ["workspace", "workspace"], ["reclaim", "workspace"], ["extracted", "workspace"], ["recent imports", "history"]]) {
      await page.keyboard.press("Control+k");
      await paletteField().fill(typed);
      await palette().locator(`[data-command="settings:${section}"]`).click();
      await palette().waitFor({ state: "detached", timeout: 4000 });
      await page.locator(`[data-screen="settings"] [data-settings="${section}"]:focus`).waitFor({ timeout: 4000 });
      await page.waitForTimeout(100);
      const at = await page.evaluate((section) => {
        const main = document.querySelector("main#main");
        const card = document.querySelector(`[data-screen="settings"] [data-settings="${section}"]`);
        const column = document.querySelector('[data-anchor="settings.body"]').parentElement;
        const top = (el) => Math.round(el.getBoundingClientRect().top);
        // What gives main a scroll range: boxes positioned against main itself, so no inner scroller clips them.
        const escaped = [...main.querySelectorAll("*")].filter((e) => e.offsetParent === main && column.contains(e) && /absolute|fixed/.test(getComputedStyle(e).position)).map((e) => `${e.tagName.toLowerCase()}.${[...e.classList].join(".")} in ${e.closest("[data-anchor]")?.dataset.anchor}`);
        return { escaped, mainHeight: `${main.scrollHeight} in ${main.clientHeight}`, mainScroll: main.scrollTop, main: top(main), head: top(document.querySelector('[data-screen="settings"] [data-anchor="screen.head"]')), column: top(column), columnBottom: Math.round(column.getBoundingClientRect().bottom), card: top(card), cardBottom: Math.round(card.getBoundingClientRect().bottom), columnScroll: column.scrollTop, columnMax: column.scrollHeight - column.clientHeight };
      }, section);
      if (at.mainScroll !== 0) throw new Error(`Settings › ${section} scrolled the shell's main by ${at.mainScroll} px (screen head at ${at.head}, main at ${at.main}; main ${at.mainHeight} px, held past its box by ${at.escaped.join(", ") || "nothing positioned in the column"})`);
      if (at.head < at.main) throw new Error(`Settings › ${section} left the screen head ${at.main - at.head} px above main`);
      // At the column's top, or as far as the column scrolls (the last card cannot reach the top).
      const landed = Math.abs(at.card - at.column) <= 1 || (at.columnScroll >= at.columnMax - 1 && at.cardBottom <= at.columnBottom + 1);
      if (!landed) throw new Error(`Settings › ${section}'s card is at ${at.card}, the column's top at ${at.column} (scrolled ${at.columnScroll} of ${at.columnMax})`);
      said.push(`${section}: card ${at.card - at.column} px from the column's top, column ${at.columnScroll}/${at.columnMax}, main 0`);
    }
    return said.join(" · ");
  });

  if (setupError) report.notRun("drag-in: under the gate's profile the window-less app has no desktop — dropped_paths is refused, and the page never asked", setupError);
  else
    await report.check("drag-in: under the gate's profile the window-less app has no desktop — dropped_paths is refused, and the page never asked", async () => {
      // The OS drag itself cannot be driven from a browser: the engine and API tests cover the
      // drop with temp folders (`crates/lodestash-api/tests/drops.rs`). What the gate can see is
      // that the seam stays shut here, and that no check's page asked it anything.
      const res = await fetch(`${origin}/v1/system/drop`, { headers: { cookie } });
      if (res.status !== 503) throw new Error(`dropped_paths answered ${res.status}`);
      const asked = fenced.filter((r) => r.pathname.startsWith("/v1/system/drop"));
      if (asked.length) throw new Error(`the page asked for a drop no feed announced: ${asked.map((r) => r.pathname).join()}`);
      return "503 unavailable; no page request";
    });

  if (setupError) report.notRun("the page reached the desktop seam only where a check expected it, and the app refused every time", setupError);
  else {
    await report.check("the page reached the desktop seam only where a check expected it, and the app refused every time", async () => {
      const acted = fenced.filter((r) => r.status !== 503);
      if (acted.length) throw new Error(`the app ANSWERED a desktop request instead of refusing it — something opened on this machine: ${acted.map((r) => `${r.pathname} ${r.status}`).join(", ")}`);
      const stray = fenced.filter((r) => !expected.includes(r.pathname));
      if (stray.length) throw new Error(`asked of the desktop, and not expected by any check: ${[...new Set(stray.map((r) => r.pathname))].join(", ")}`);
      return `${fenced.length} request(s), each refused by the app with 503`;
    });
  }

  // ---- the engine screen ----

  if (setupError) report.notRun("a window with no session is told it is signed out", setupError);
  else {
    await report.check("a window with no session is told it is signed out", async () => {
      const stranger = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: 1 });
      const p = await stranger.newPage();
      await p.goto(`${origin}/`, { waitUntil: "load" });
      await p.locator('[data-engine="signed-out"]').waitFor({ timeout: 4000 });
      const library = await p.locator('[data-screen="library"]').count();
      await stranger.close();
      if (library) throw new Error("the Library is drawn for a window that is not signed in");
    });
  }

  feed?.close();
  if (setupError || !app) report.notRun("stopping the app is seen by the open window, and the app exits", setupError ?? "the app did not start");
  else {
    await report.check(
      "stopping the app is seen by the open window, and the app exits",
      async () => {
        // The page's requests fail from here on: that is the point of the check.
        expected.push(origin);
        const code = await app.stop();
        if (code !== 0) throw new Error(`the app exited ${code}`);
        // The window's feed fails, it asks the engine's status, and gets no answer.
        await page.locator('[data-engine="unreachable"]').waitFor({ timeout: 8000 });
        return "exit 0; the window shows the engine screen";
      },
      { budget: 15_000 }, // the app closes its catalog; the page notices on its feed's next attempt
    );
  }

  if (browser) await browser.close();
  app?.kill();
  if (app) await Promise.race([app.exited, new Promise((r) => setTimeout(r, 3000))]);
  await report.check("the temp directory is removed", async () => {
    fs.rmSync(sandbox, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
    if (fs.existsSync(sandbox)) throw new Error(`${sandbox} is still there`);
  });

  const file = report.write();
  const failures = report.failures;
  const exempt = Object.values(REAL_DATA).reduce((n, e) => n + Object.keys(e).length, 0);
  console.log(
    `\n${tally.map((t) => `${t.passed}/${t.of} ${t.state}`).join(", ")} match the contract on real data (with positions); ` +
      `${exempt} of them differ where real data does, each with its reason.\n` +
      `${report.rows.length} checks, ${failures.length} failed — ${path.relative(process.cwd(), file)}\n` +
      (ONLY.length ? `PARTIAL RUN (LS_APP_ONLY=${ONLY.join(",")}): the other parts did not run — this is not a gate result.\n` : ""),
  );
  return failures.length || report.rows.length === 0 || ONLY.length ? 1 : 0;
}
