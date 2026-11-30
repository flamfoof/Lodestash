#!/usr/bin/env node
// render-states.mjs — render contract states of the design prototype to PNG, for review.
//
// The same headless render the contract extractor measures (lib/prototype.mjs: the canvas
// runtime, the app's bundled fonts, 1440×900, DPR 1), stepped into each named state of
// states.mjs, then screenshotted. Nothing is measured or written but the pictures.
//
//   node scripts/design/render-states.mjs <out-dir> [state …]     (no state: every state)
// Exit 1 if a state's screen does not appear or the page throws.

import fs from "node:fs";
import path from "node:path";
import { openPrototype, assertFontsLoaded, finishMotionInPage } from "./lib/prototype.mjs";
import { STATES } from "./states.mjs";

const [outDir, ...wanted] = process.argv.slice(2);
if (!outDir) {
  console.error("usage: node scripts/design/render-states.mjs <out-dir> [state …]");
  process.exit(2);
}
const names = wanted.length ? wanted : Object.keys(STATES);
const unknown = names.filter((n) => !STATES[n]);
if (unknown.length) {
  console.error(`unknown state(s): ${unknown.join(", ")}`);
  process.exit(2);
}
fs.mkdirSync(outDir, { recursive: true });

let failed = 0;
for (const name of names) {
  const state = STATES[name];
  const { page, close, errors } = await openPrototype();
  try {
    await state.steps(page);
    const shown = await page.evaluate(
      (label) => [...document.querySelectorAll(`[data-screen-label="${label}"]`)].some((e) => e.getBoundingClientRect().width > 0),
      state.screen,
    );
    if (!shown) throw new Error(`screen "${state.screen}" not visible after its steps`);
    if (errors.length) throw new Error(errors.join("; "));
    await assertFontsLoaded(page);
    await page.evaluate(finishMotionInPage);
    const file = path.join(outDir, `${name.replace(/\+/g, "_")}.png`);
    await page.screenshot({ path: file });
    console.log(`wrote ${path.relative(process.cwd(), file)}`);
  } catch (e) {
    console.error(`${name}: ${e.message}`);
    failed++;
  } finally {
    await close();
  }
}
process.exit(failed ? 1 : 0);
