/**
 * The release's third-party notices: one plain-text file, `THIRD-PARTY-NOTICES.txt`, installed
 * beside `lodestash-desktop.exe` (TECH-STACK §6; the desktop README, "Install and uninstall").
 *
 * Four parts, in this order:
 *
 * 1. **Rust crates** compiled into the two exes — `cargo about generate --format json` over the
 *    workspace for x86_64-pc-windows-msvc, normal dependencies only. Its allow-list
 *    (`scripts/notices/about.toml`) is the gate: a crate under any other licence fails the release.
 * 2. **The interface's JavaScript runtime** — what Vite bundles into `web/dist` from
 *    `node_modules`: Svelte's runtime and Vite's module-preload helper (TECH-STACK §5: the UI
 *    ships no other runtime dependency).
 * 3. **Fonts** — every `web/public/fonts/*-OFL.txt` (the fonts the UI serves).
 * 4. **Downloaded on request** — the ONNX Runtime and the AI models, which Lodestash fetches but
 *    does not ship (`scripts/notices/downloads.txt`; revisions as pinned in `models.rs`).
 *
 * `bun run release` writes it (`release.mjs`); `node scripts/notices.mjs <about.json> <out>` runs
 * the assembly alone. Everything but `writeNotices` is pure, so it can be tested.
 */
import { readFileSync, readdirSync, writeFileSync, existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const NOTICES_FILE = "THIRD-PARTY-NOTICES.txt";
export const ABOUT_CONFIG = path.join(REPO, "scripts", "notices", "about.toml");
export const DOWNLOADS_NOTE = path.join(REPO, "scripts", "notices", "downloads.txt");
export const FONTS_DIR = path.join(REPO, "web", "public", "fonts");
/** The cargo-about the notices are made with; `bun run release` says how to install it. */
export const CARGO_ABOUT_VERSION = "0.9.3";
export const CARGO_ABOUT_INSTALL = `cargo install cargo-about --locked --version ${CARGO_ABOUT_VERSION} --features cli`;

/**
 * The web runtime: the packages whose code Vite puts in `web/dist`. `cut` drops what a licence
 * file says about the package's *own* bundled build tooling, which never reaches the browser.
 */
export const WEB_RUNTIME = [
  { name: "svelte", why: "the interface's runtime" },
  { name: "vite", why: "its module-preload helper", cut: "# Licenses of bundled dependencies" },
];

/** `cargo about` arguments: JSON for the whole workspace, failing on any unresolved licence. */
export function aboutArgs(outFile, config = ABOUT_CONFIG) {
  return ["about", "generate", "--format", "json", "--workspace", "--locked", "--fail", "-c", config, "-o", outFile];
}

const lf = (text) => text.replace(/\r\n?/g, "\n").trimEnd();

/**
 * cargo-about's JSON as licence blocks: each distinct licence text once, with the crates that use
 * it, Lodestash's own crates left out (they are LICENSE.txt). Blocks no third party uses are
 * dropped. Sorted by licence id, then by first crate, so the file is stable between runs.
 */
export function crateLicences(about, own = (name) => name.startsWith("lodestash-")) {
  const blocks = [];
  for (const lic of about.licenses ?? []) {
    const usedBy = (lic.used_by ?? [])
      .map((u) => u.crate)
      .filter((c) => !own(c.name))
      .map((c) => `${c.name} ${c.version}`);
    if (usedBy.length === 0) continue;
    usedBy.sort();
    blocks.push({ id: lic.id, name: lic.name, text: lf(lic.text), usedBy: [...new Set(usedBy)] });
  }
  blocks.sort((a, b) => a.id.localeCompare(b.id) || a.usedBy.join().localeCompare(b.usedBy.join()));
  return blocks;
}

/** How many third-party crates, and how many under each licence id. */
export function crateSummary(blocks) {
  const crates = new Set();
  const byId = new Map();
  for (const b of blocks) {
    for (const c of b.usedBy) {
      crates.add(c);
      if (!byId.has(b.id)) byId.set(b.id, new Set());
      byId.get(b.id).add(c);
    }
  }
  const counts = [...byId].map(([id, set]) => ({ id, count: set.size }));
  counts.sort((a, b) => b.count - a.count || a.id.localeCompare(b.id));
  return { crates: crates.size, counts };
}

const RULE = "-".repeat(78);
const HEAVY = "=".repeat(78);

/** Wrap a comma list to 78 columns, indented under its label. */
function wrapList(label, items) {
  const lines = [];
  let line = label;
  for (const [i, item] of items.entries()) {
    const piece = item + (i < items.length - 1 ? "," : "");
    if (line.length + 1 + piece.length > 78 && line.trim().length > label.trim().length) {
      lines.push(line);
      line = " ".repeat(label.length) + piece;
    } else {
      line += (line.endsWith(" ") || line === label ? "" : " ") + piece;
    }
  }
  lines.push(line);
  return lines.join("\n");
}

/**
 * The whole file. `crates` from `crateLicences`; `web` as `{ name, version, why, text }`;
 * `fonts` as `{ file, text }`; `downloads` the hand-kept note's text.
 */
export function renderNotices({ version, crates, web, fonts, downloads }) {
  const { crates: crateCount, counts } = crateSummary(crates);
  const out = [];
  out.push(`Lodestash ${version} - third-party notices`, HEAVY, "");
  out.push(
    "Lodestash is copyright (c) 2026 flamfoof and released under the MIT licence: LICENSE.txt,",
    "installed beside this file. It is built from, ships or fetches the work of others listed",
    "below; each keeps its own licence, reproduced here.",
    "",
    `  1. Rust crates compiled into lodestash-desktop.exe and lodestash-mcp.exe (${crateCount})`,
    `  2. The interface's JavaScript runtime (${web.map((w) => w.name).join(", ")})`,
    `  3. Fonts (${fonts.map((f) => f.file.replace(/-OFL\.txt$/, "")).join(", ")})`,
    "  4. Downloaded on request: the ONNX Runtime and the AI models",
    "",
  );

  out.push(HEAVY, `1. Rust crates (${crateCount})`, HEAVY, "");
  out.push(wrapList("Licences: ", counts.map((c) => `${c.id} (${c.count})`)), "");
  out.push(
    "A crate offered under a choice of licences (\"MIT OR Apache-2.0\") is listed under the one",
    "Lodestash takes. Each distinct licence text appears once, with the crates it covers.",
    "",
  );
  for (const b of crates) {
    out.push(RULE, `${b.id} - ${b.name}`, wrapList("Used by: ", b.usedBy), RULE, "", b.text, "");
  }

  out.push(HEAVY, "2. The interface's JavaScript runtime", HEAVY, "");
  for (const w of web) {
    out.push(RULE, `${w.name} ${w.version} - ${w.why}`, RULE, "", lf(w.text), "");
  }

  out.push(HEAVY, "3. Fonts", HEAVY, "");
  for (const f of fonts) {
    out.push(RULE, f.file, RULE, "", lf(f.text), "");
  }

  out.push(HEAVY, "4. Downloaded on request", HEAVY, "", lf(downloads), "");
  return out.join("\n");
}

/** A web runtime package's version and licence text, from `web/node_modules`. */
export function webPackage({ name, why, cut }, webDir = path.join(REPO, "web")) {
  const dir = path.join(webDir, "node_modules", name);
  const pkg = JSON.parse(readFileSync(path.join(dir, "package.json"), "utf8"));
  const file = readdirSync(dir).find((f) => /^licen[cs]e/i.test(f));
  if (!file) throw new Error(`${name} has no licence file in ${dir}`);
  let text = readFileSync(path.join(dir, file), "utf8");
  if (cut && text.includes(cut)) text = text.slice(0, text.indexOf(cut));
  return { name, version: pkg.version, why, text };
}

/** Every font licence the UI serves. */
export function fontLicences(dir = FONTS_DIR) {
  return readdirSync(dir)
    .filter((f) => f.endsWith("-OFL.txt"))
    .sort()
    .map((file) => ({ file, text: readFileSync(path.join(dir, file), "utf8") }));
}

/** Assemble and write the file from cargo-about's JSON. Returns its path. */
export function writeNotices({ aboutJson, outFile, version }) {
  const about = JSON.parse(readFileSync(aboutJson, "utf8"));
  const crates = crateLicences(about);
  if (crates.length === 0) throw new Error(`${aboutJson} lists no third-party crate`);
  const text = renderNotices({
    version,
    crates,
    web: WEB_RUNTIME.map((w) => webPackage(w)),
    fonts: fontLicences(),
    downloads: readFileSync(DOWNLOADS_NOTE, "utf8"),
  });
  writeFileSync(outFile, text.replace(/\n/g, "\r\n"));
  return outFile;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [aboutJson, outFile] = process.argv.slice(2);
  if (!aboutJson || !outFile || !existsSync(aboutJson)) {
    console.error("usage: node scripts/notices.mjs <cargo-about.json> <out.txt>");
    process.exit(2);
  }
  const version = JSON.parse(readFileSync(path.join(REPO, "web", "package.json"), "utf8")).version;
  console.log(writeNotices({ aboutJson, outFile, version }));
}
