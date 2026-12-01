// Drive the design prototype in a headless browser: serve docs/design over loopback, route its
// Google Fonts request to the app's bundled TTFs (so measurement is identical offline), and step
// it into a named state.

import { createRequire } from "node:module";
import { pathToFileURL, fileURLToPath } from "node:url";
import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import crypto from "node:crypto";
import path from "node:path";

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
export const DESIGN_DIR = path.join(ROOT, "docs", "design");
export const PROTOTYPE = "Lodestash Prototype.dc.html";
export const VIEWPORT = { width: 1440, height: 900 };

/** playwright-core from the web UI's node_modules (P6), falling back to the old UI's. */
export function loadPlaywright() {
  const roots = [
    process.env.PLAYWRIGHT_ROOT,
    path.join(ROOT, "web"),
    path.join(ROOT, "crates", "lodestash-desktop", "ui"),
  ].filter(Boolean);
  for (const r of roots) {
    try {
      return createRequire(pathToFileURL(path.join(r, "package.json")).href)("playwright-core");
    } catch {
      /* try the next root */
    }
  }
  throw new Error(`playwright-core not found under: ${roots.join(", ")} — run bun install in web/`);
}

/**
 * The three scripts the prototype's runtime (`docs/design/support.js`, `src/cdn.ts`) loads from
 * unpkg, with the integrity it pins them to. They are fetched from the network once and kept on
 * disk, verified against that integrity every time they are read, and served to the page from
 * there — so a run asks unpkg at most three times instead of three times for each of ~130 states.
 * A slow unpkg answer timed a state out on 2026-12-01 (`settings+cloud`, 30 s).
 */
export function runtimeScripts() {
  const src = fs.readFileSync(path.join(DESIGN_DIR, "support.js"), "utf8");
  const found = [...src.matchAll(/var (\w+)_URL = "(https:\/\/unpkg\.com\/[^"]+)";\s*var \1_SRI = "sha384-([^"]+)";/g)];
  if (found.length === 0) throw new Error("support.js: no pinned unpkg scripts found — did its CDN block change?");
  return found.map(([, , url, sha384]) => ({ url, sha384 }));
}

const RUNTIME_CACHE = process.env.LS_DESIGN_RUNTIME_CACHE ?? path.join(os.tmpdir(), "lodestash-design-runtime");
const runtimeBodies = new Map();

const sha384 = (bytes) => crypto.createHash("sha384").update(bytes).digest("base64");

/** One pinned runtime script's bytes: from memory, else the disk cache, else unpkg (3 tries). */
export async function runtimeScript({ url, sha384: want }, fetchImpl = fetch) {
  if (runtimeBodies.has(url)) return runtimeBodies.get(url);
  const file = path.join(RUNTIME_CACHE, want.replace(/[^A-Za-z0-9]/g, "_") + ".js");
  let body = null;
  try {
    const cached = fs.readFileSync(file);
    if (sha384(cached) === want) body = cached;
  } catch {
    /* not cached yet */
  }
  let last = null;
  for (let attempt = 0; body === null && attempt < 3; attempt++) {
    try {
      const res = await fetchImpl(url, { signal: AbortSignal.timeout(20000) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const got = Buffer.from(await res.arrayBuffer());
      if (sha384(got) !== want) throw new Error("the bytes do not match the integrity support.js pins");
      body = got;
      fs.mkdirSync(RUNTIME_CACHE, { recursive: true });
      const tmp = `${file}.${process.pid}.tmp`;
      fs.writeFileSync(tmp, got);
      fs.renameSync(tmp, file);
    } catch (e) {
      last = e;
    }
  }
  if (body === null) throw new Error(`the prototype's runtime script ${url} could not be had: ${last?.message ?? last}`);
  runtimeBodies.set(url, body);
  return body;
}

/** The bundled fonts, wherever the UI keeps them. */
export function fontsDir() {
  const dirs = [path.join(ROOT, "web", "public", "fonts"), path.join(ROOT, "crates", "lodestash-desktop", "ui", "public", "fonts")];
  const found = dirs.find((d) => fs.existsSync(path.join(d, "Inter.ttf")));
  if (!found) throw new Error(`bundled fonts not found in: ${dirs.join(", ")}`);
  return found;
}

const TYPES = {
  ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml",
  ".png": "image/png", ".jpg": "image/jpeg", ".json": "application/json", ".ttf": "font/ttf",
};

/** Serve `dir` on 127.0.0.1 with path-traversal refused. Returns { base, close }. */
export async function serveDir(dir) {
  const rootDir = path.resolve(dir);
  const server = http.createServer((req, res) => {
    const rel = decodeURIComponent(new URL(req.url, "http://x").pathname).replace(/^\/+/, "");
    const full = path.resolve(rootDir, rel);
    if (!full.startsWith(rootDir) || !fs.existsSync(full) || fs.statSync(full).isDirectory()) {
      res.writeHead(404);
      res.end();
      return;
    }
    // The fonts are served from a second loopback origin: without CORS the browser refuses them and
    // the page silently renders in fallback fonts (which is how contract.json was first measured).
    res.writeHead(200, {
      "content-type": TYPES[path.extname(full)] ?? "application/octet-stream",
      "access-control-allow-origin": "*",
    });
    fs.createReadStream(full).pipe(res);
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return { base: `http://127.0.0.1:${server.address().port}/`, close: () => server.close() };
}

/** The page clock's fixed start, and where it stops once the first screen is drawn (`stopClock`). */
const CLOCK_START = Date.parse("2026-11-30T12:00:00Z");
const CLOCK_STOP_AFTER = 10 * 60_000;

/** The bundled faces, as the prototype's Google Fonts link declares them (weights as ranges). */
const FACES = [
  { family: "Inter", file: "Inter.ttf", weight: "100 900" },
  { family: "Cinzel", file: "Cinzel.ttf", weight: "400 900" },
  { family: "JetBrains Mono", file: "JetBrainsMono.ttf", weight: "100 800" },
];
let fontCss;

/**
 * CSS equivalent to the prototype's Google Fonts link, with each face's bytes inline as a `data:`
 * URL (V2-Q2). The faces used to be fetched from a second loopback server; a fetch that failed —
 * the only way a bundled face reaches `error` (a slow one is waited for) — failed the whole run.
 * Bytes inline, no fetch can: a face is the file's bytes, decoded, or a decode error, every time.
 */
function localFontCss() {
  fontCss ??= FACES.map(
    ({ family, file, weight }) =>
      `@font-face{font-family:"${family}";src:url("data:font/ttf;base64,${fs.readFileSync(path.join(fontsDir(), file)).toString("base64")}") format("truetype");font-weight:${weight};font-display:block}`,
  ).join("\n");
  return fontCss;
}

/**
 * Launch a browser on the prototype. Returns { browser, page, close, errors }.
 * The browser channel defaults to Edge (always present on Windows); set LS_BROWSER_CHANNEL=""
 * to use Playwright's bundled Chromium. LS_CPU_THROTTLE=<n> slows the page's CPU n times
 * (Chromium's own emulation) — the loaded machine on demand, to prove the waits below.
 */
export async function openPrototype({ viewport = VIEWPORT } = {}) {
  const { chromium } = loadPlaywright();
  const site = await serveDir(DESIGN_DIR);
  const channel = process.env.LS_BROWSER_CHANNEL ?? "msedge";
  const browser = await chromium.launch({ headless: true, ...(channel ? { channel } : {}) });
  const page = await browser.newPage({ viewport, deviceScaleFactor: 1 });
  const throttle = Number(process.env.LS_CPU_THROTTLE ?? 1);
  if (throttle > 1) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: throttle });
  }
  const errors = [];
  const consoleLines = [];
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (m) => consoleLines.push(m.text()));
  await page.route(/fonts\.googleapis\.com/, (route) =>
    route.fulfill({ status: 200, contentType: "text/css", body: localFontCss() }),
  );
  await page.route(/fonts\.gstatic\.com/, (route) => route.abort());
  // The runtime's React, ReactDOM and Babel: verified local copies, never unpkg per state. The
  // page still checks each against its integrity, which needs the CORS header.
  const pinned = new Map();
  for (const script of runtimeScripts()) pinned.set(script.url, await runtimeScript(script));
  await page.route(/^https:\/\/unpkg\.com\//, (route) => {
    const body = pinned.get(route.request().url());
    if (!body) return route.abort();
    return route.fulfill({
      status: 200,
      contentType: "text/javascript; charset=utf-8",
      headers: { "access-control-allow-origin": "*" },
      body,
    });
  });
  // Virtual time (`stopClock`) unless LS_VIRTUAL_TIME=0 asks for the wall clock, to compare. The
  // clock starts at a fixed moment and runs while the page loads and boots.
  const virtual = process.env.LS_VIRTUAL_TIME !== "0";
  if (virtual) await page.clock.install({ time: CLOCK_START });
  await page.goto(site.base + encodeURIComponent(PROTOTYPE), { waitUntil: "networkidle", timeout: 30000 });
  await settle(page);
  page.clockInstalled = virtual;
  page.consoleLines = consoleLines;
  const close = async () => {
    await browser.close();
    site.close();
  };
  return { browser, page, close, errors };
}

/**
 * Every bundled face loaded — checked after a state's steps, on its own screen (V2-Q2). A page
 * whose fonts did not load still reports the declared family in `getComputedStyle`, so a
 * measurement taken in fallback fonts looks right everywhere except in its widths — check, never
 * assume. Not at the page's load: the prototype boots after `networkidle` (states.mjs `booted`),
 * and a step can bring in text in a face nothing used before. Every face of the three families
 * must be `loaded`, not merely not `error`.
 */
export async function assertFontsLoaded(page) {
  const problems = await page.evaluate(async (families) => {
    const wanted = ['400 12px "Inter"', '700 16px "Cinzel"', '400 11px "JetBrains Mono"'];
    await Promise.all(wanted.map((f) => document.fonts.load(f).catch(() => [])));
    await document.fonts.ready;
    const ours = [...document.fonts].filter((f) => families.includes(f.family.replace(/["']/g, "")));
    const notLoaded = ours.filter((f) => f.status !== "loaded").map((f) => `${f.family} is ${f.status}`);
    const missing = wanted.filter((f) => !document.fonts.check(f)).map((f) => `${f} is not available`);
    return [...notLoaded, ...missing];
  }, FACES.map((f) => f.family));
  if (problems.length) {
    const said = (page.consoleLines ?? []).filter((l) => /font|OTS/i.test(l));
    throw new Error(`bundled fonts: ${problems.join("; ")}${said.length ? ` — the page said: ${said.join(" | ")}` : ""}`);
  }
}

/**
 * Nothing in flight (V2-Q2): finish every finite CSS animation and transition — move it to its
 * end, which is what `settle` waits for and a loaded machine does not always reach (an `lsRise`
 * caught at opacity 0.778; under 10× CPU throttling four states were measured mid-flight).
 * Finished through the Web Animations API rather than an injected `animation:none`, which would
 * also zero the computed durations the motion vocabulary is read from. Infinite animations are
 * left running (no measured state has one). Runs in the page, self-contained: call it in the
 * same synchronous task as the measurement (`snapshotInPage`), or a timer can start a new one in
 * between. Returns how many it finished.
 */
export function finishMotionInPage() {
  let finished = 0;
  for (const a of document.getAnimations()) {
    if (a.playState !== "finished" && Number.isFinite(a.effect?.getComputedTiming().endTime)) {
      a.finish();
      finished++;
    }
  }
  return finished;
}

/**
 * One synchronous in-page task: motion finished, then the vocabulary walked and every anchor
 * measured — nothing else can run in between. `fns` are self-contained in-page functions
 * (measure.mjs), passed as source. Returns { vocab, anchors: { name: measurement } }.
 */
export async function snapshotInPage(page, { vocabularyInPage, measureInPage }, root, anchors) {
  const expr = `(() => {
    const finishMotion = ${finishMotionInPage};
    const vocabularyInPage = ${vocabularyInPage};
    const measureInPage = ${measureInPage};
    finishMotion();
    const vocab = vocabularyInPage(${JSON.stringify(root)});
    const anchors = {};
    for (const [name, proto] of ${JSON.stringify(anchors)}) anchors[name] = measureInPage(proto);
    return { vocab, anchors };
  })()`;
  return page.evaluate(expr);
}

/**
 * From here on the page runs on virtual time (V2-Q2), once it has drawn its first screen
 * (states.mjs `booted`): its clock stops, and only `settle` moves it. The prototype's own timers
 * — the watched-folder drop 9 s after the Library opens, a toast's 3.2 s, a job's ticks — then
 * fire at the same point of a state's steps on every run, however long the steps took in real
 * time. On the wall clock, thirteen states were measured within 1.5 s of one of them, and a
 * faster or slower run captured a toast, a dropped file or a finished job differently.
 */
export async function stopClock(page) {
  if (!page.clockInstalled || page.virtualTime) return;
  // A fixed moment, not "now + ε": the clock is running, and under load "now" was already past
  // by the time the pause arrived (`Cannot fast-forward to the past`). Ten minutes after the
  // start is past any load and boot; the jump fires what boot left pending, once.
  await page.clock.pauseAt(CLOCK_START + CLOCK_STOP_AFTER);
  page.virtualTime = true;
}

/**
 * Let `ms` pass for the page: its timers fire and their renders land before the next step. On
 * virtual time (`page.virtualTime`) the page's clock is advanced exactly `ms` and the page is
 * then let go quiet; in real time it is a plain wait.
 */
export async function settle(page, ms = 700) {
  if (!page.virtualTime) {
    await page.waitForTimeout(ms);
    return;
  }
  await page.clock.runFor(ms);
  await quiet(page);
  // CSS animations run on the document's own timeline, not the fake clock: the time that just
  // passed covers them (every settle is ≥ 250 ms; lsRise is 360 ms at most with its delay — and a
  // step must not act on a layout still rising, as scrollIntoView did, 8 px short).
  await page.evaluate(finishMotionInPage);
  await quiet(page);
}

/**
 * Let the page finish what its timers set off. React renders and runs effects in tasks it posts
 * through a MessageChannel (not a timer, so not on the fake clock), first-in first-out with ours:
 * a few round trips of our own come back only after that work — including the renders its
 * effects start.
 */
async function quiet(page) {
  await page.evaluate(
    () =>
      new Promise((resolve) => {
        const ch = new MessageChannel();
        let n = 0;
        ch.port1.onmessage = () => (++n < 8 ? ch.port2.postMessage(0) : resolve());
        ch.port2.postMessage(0);
      }),
  );
}

/** Click the nth visible element whose own text equals `text` exactly. */
export async function clickText(page, text, nth = 0) {
  const ok = await page.evaluate(
    ([text, nth]) => {
      const own = (el) =>
        [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent).join(" ").replace(/\s+/g, " ").trim();
      const hits = [...document.querySelectorAll("*")].filter((e) => {
        const r = e.getBoundingClientRect();
        return own(e) === text && r.width > 0 && r.height > 0;
      });
      const el = hits[nth];
      if (!el) return false;
      el.click();
      return true;
    },
    [text, nth],
  );
  if (!ok) throw new Error(`clickText: no visible element with own text "${text}" (#${nth})`);
  await settle(page);
}

/** Click the nth visible element matching `css` — for controls that are a bare glyph (⤢, a pick box). */
export async function clickCss(page, css, nth = 0) {
  const ok = await page.evaluate(
    ([css, nth]) => {
      const hits = [...document.querySelectorAll(css)].filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width > 0 && r.height > 0;
      });
      const el = hits[nth];
      if (!el) return false;
      el.click();
      return true;
    },
    [css, nth],
  );
  if (!ok) throw new Error(`clickCss: no visible element matching "${css}" (#${nth})`);
  await settle(page);
}
