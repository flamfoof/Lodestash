import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import {
  ABOUT_CONFIG,
  CARGO_ABOUT_VERSION,
  DOWNLOADS_NOTE,
  REPO,
  WEB_RUNTIME,
  aboutArgs,
  crateLicences,
  crateSummary,
  fontLicences,
  renderNotices,
  webPackage,
} from "./notices.mjs";

const crate = (name, version) => ({ crate: { name, version } });
const ABOUT = {
  licenses: [
    { id: "MIT", name: "MIT License", text: "MIT text\r\n", used_by: [crate("zeta", "1.0.0"), crate("alpha", "0.2.0")] },
    { id: "Apache-2.0", name: "Apache License 2.0", text: "Apache text", used_by: [crate("beta", "3.0.0")] },
    { id: "MIT", name: "MIT License", text: "ours", used_by: [crate("lodestash-core", "1.0.0")] },
    { id: "MIT", name: "MIT License", text: "another MIT", used_by: [crate("alpha", "0.2.0"), crate("lodestash-mcp", "1.0.0")] },
  ],
};

test("each licence text once, with its third-party crates; Lodestash's own crates are LICENSE.txt", () => {
  const blocks = crateLicences(ABOUT);
  assert.deepEqual(
    blocks.map((b) => [b.id, b.usedBy, b.text]),
    [
      ["Apache-2.0", ["beta 3.0.0"], "Apache text"],
      ["MIT", ["alpha 0.2.0"], "another MIT"],
      ["MIT", ["alpha 0.2.0", "zeta 1.0.0"], "MIT text"],
    ],
  );
  assert.deepEqual(crateSummary(blocks), {
    crates: 3,
    counts: [
      { id: "MIT", count: 2 },
      { id: "Apache-2.0", count: 1 },
    ],
  });
});

test("the file has its four parts, in order, with every text in it", () => {
  const text = renderNotices({
    version: "1.0.0",
    crates: crateLicences(ABOUT),
    web: [{ name: "svelte", version: "5.0.0", why: "the runtime", text: "Svelte text" }],
    fonts: [{ file: "Inter-OFL.txt", text: "OFL text" }],
    downloads: "ONNX Runtime 1.22.1, MIT",
  });
  assert.ok(text.startsWith("Lodestash 1.0.0 - third-party notices"));
  const parts = ["1. Rust crates (3)", "2. The interface's JavaScript runtime", "3. Fonts", "4. Downloaded on request"];
  const at = parts.map((p) => text.indexOf(`\n${p}\n`));
  assert.ok(at.every((i) => i > 0), "every part is there");
  assert.deepEqual([...at].sort((a, b) => a - b), at, "in order");
  for (const piece of ["Apache text", "another MIT", "MIT text", "Svelte text", "svelte 5.0.0", "OFL text", "ONNX Runtime 1.22.1"]) {
    assert.ok(text.includes(piece), piece);
  }
  assert.ok(!text.includes("ours"), "no lodestash-* block");
  assert.ok(!text.includes("\r"), "line endings are the writer's to choose");
});

test("cargo about runs over the workspace with the committed allow-list, and fails on what it cannot resolve", () => {
  const args = aboutArgs("out.json");
  assert.deepEqual(args.slice(0, 4), ["about", "generate", "--format", "json"]);
  for (const flag of ["--workspace", "--locked", "--fail"]) assert.ok(args.includes(flag), flag);
  assert.equal(args[args.indexOf("-c") + 1], ABOUT_CONFIG);
  const config = readFileSync(ABOUT_CONFIG, "utf8");
  assert.match(config, /targets = \["x86_64-pc-windows-msvc"\]/, "ADR-0039: Windows x64 only");
  assert.match(config, /ignore-dev-dependencies = true/);
  assert.match(config, /ignore-build-dependencies = true/);
  for (const copyleft of ["GPL", "LGPL", "AGPL", "SSPL", "EUPL"]) {
    assert.ok(!new RegExp(`"${copyleft}`).test(config), `${copyleft} is never accepted (TECH-STACK §6)`);
  }
  const techStack = readFileSync(path.join(REPO, "docs", "TECH-STACK.md"), "utf8");
  assert.ok(techStack.includes(`cargo-about\` ${CARGO_ABOUT_VERSION}`), "TECH-STACK names the pinned cargo-about");
});

test("the downloads note names the revisions models.rs pins", () => {
  const note = readFileSync(DOWNLOADS_NOTE, "utf8");
  const models = readFileSync(path.join(REPO, "crates", "lodestash-engine", "src", "models.rs"), "utf8");
  const revisions = [...models.matchAll(/hf!\(\s*"([^"]+)",\s*"([0-9a-f]{40})"/g)].map((m) => [m[1], m[2]]);
  assert.ok(revisions.length > 0, "models.rs pins Hugging Face revisions");
  for (const [repo, rev] of revisions) {
    assert.ok(note.includes(repo), `the note names ${repo}`);
    assert.ok(note.includes(rev), `the note names ${repo}'s revision ${rev}`);
  }
  const ort = /microsoft\.ml\.onnxruntime\/([\d.]+)\//.exec(models)?.[1];
  assert.ok(ort && note.includes(`ONNX Runtime ${ort}`), `the note names ONNX Runtime ${ort}`);
});

test("the web runtime and the fonts are read from what the UI ships", (t) => {
  const fonts = fontLicences();
  assert.deepEqual(fonts.map((f) => f.file), ["Cinzel-OFL.txt", "Inter-OFL.txt", "JetBrainsMono-OFL.txt"]);
  assert.ok(fonts.every((f) => /Open Font License/i.test(f.text)));
  let pkgs;
  try {
    pkgs = WEB_RUNTIME.map((w) => webPackage(w));
  } catch {
    return t.skip("web/node_modules is not installed (bun run setup)");
  }
  assert.deepEqual(pkgs.map((p) => p.name), ["svelte", "vite"]);
  assert.ok(pkgs.every((p) => /MIT License|Permission is hereby granted/.test(p.text)));
  assert.ok(!pkgs[1].text.includes("Licenses of bundled dependencies"), "Vite's build-time bundle is cut");
});
