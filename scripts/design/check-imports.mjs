#!/usr/bin/env node
// check-imports.mjs — only web/src/api talks to the network (spec §9.1–§9.2, plan P6 Task 6.6).
//
// Server data reaches the UI through the client and the resource cache, never through a request a
// component makes for itself (review R2, U7). So in web/src, outside web/src/api, this rejects:
// a call to the global `fetch` (bare, or through `globalThis`/`window`/`self`), opening an
// `EventSource`, `XMLHttpRequest`, `WebSocket` and `navigator.sendBeacon`. Comments are ignored;
// a method called `fetch` on an object (`cache.fetch(…)`) is not the global one and passes.
//
//   node scripts/design/check-imports.mjs [dir…]     (default: web/src)
// Exit 1 on any finding; each prints file:line.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

const RULES = [
  { re: /(?<![\w$.])fetch\s*\(/, why: "calls fetch — go through web/src/api (client.ts) and the resource cache" },
  { re: /\b(?:globalThis|window|self)\s*(?:\?\.|\.)\s*fetch\b/, why: "calls fetch — go through web/src/api (client.ts) and the resource cache" },
  { re: /\bnew\s+EventSource\b|(?<![\w$.])EventSource\s*\(|\b(?:globalThis|window|self)\s*(?:\?\.|\.)\s*EventSource\b/, why: "opens an EventSource — the change feed is web/src/api/events.ts" },
  { re: /\bXMLHttpRequest\b|\bnew\s+WebSocket\b|\bsendBeacon\s*\(/, why: "talks to the network — only web/src/api does" },
];

/** `text` with comments blanked out, line structure kept (so line numbers stay right). */
export function stripComments(text) {
  const blank = (s) => s.replace(/[^\n]/g, " ");
  return text
    .replace(/<!--[\s\S]*?-->/g, blank)
    .replace(/\/\*[\s\S]*?\*\//g, blank)
    .replace(/(^|[^:"'`\\])\/\/[^\n]*/g, (m, lead) => lead + blank(m.slice(lead.length)));
}

export function checkFile(file) {
  const lines = stripComments(fs.readFileSync(file, "utf8")).split("\n");
  const findings = [];
  lines.forEach((line, i) => {
    const rule = RULES.find((r) => r.re.test(line));
    if (rule) findings.push({ file, line: i + 1, text: line.trim(), why: rule.why });
  });
  return findings;
}

function walk(dir, skip, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) {
      if (path.resolve(p) !== skip) walk(p, skip, out);
    } else if (/\.(svelte|ts|js|mjs)$/.test(e.name)) out.push(p);
  }
  return out;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const dirs = process.argv.slice(2);
  const roots = dirs.length ? dirs : [path.join(ROOT, "web", "src")];
  const api = path.resolve(ROOT, "web", "src", "api");
  const findings = roots.flatMap((d) => walk(path.resolve(d), api)).flatMap(checkFile);
  for (const f of findings) console.error(`${path.relative(process.cwd(), f.file)}:${f.line}  ${f.text}  — ${f.why}`);
  console.log(`check-imports: ${findings.length} finding(s).`);
  process.exit(findings.length ? 1 : 0);
}
