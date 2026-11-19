// node --test scripts/design/check-imports.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { checkFile } from "./check-imports.mjs";

const file = (name, text) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ls-imports-"));
  const f = path.join(dir, name);
  fs.writeFileSync(f, text);
  return f;
};
const lines = (f) => checkFile(f).map((x) => x.line);

test("a module that calls the network itself is flagged at its line", () => {
  const f = file(
    "Bad.ts",
    [
      'const a = await fetch("/v1/assets");',
      "const b = window.fetch(url);",
      "const c = globalThis?.fetch;",
      'const es = new EventSource("/v1/events");',
      "const x = new XMLHttpRequest();",
      'navigator.sendBeacon("/v1/x");',
    ].join("\n"),
  );
  assert.deepEqual(lines(f), [1, 2, 3, 4, 5, 6]);
});

test("the cache's own methods, fakes, option keys and comments pass", () => {
  const f = file(
    "Good.svelte",
    [
      "<script lang=\"ts\">",
      "  await cache.fetch(spec);",
      "  const net = new FakeFetch(); net.fetch(url, init);",
      "  connectLive(cache, { EventSource: FakeEventSource });",
      "  // never fetch(…) here",
      "  /* new EventSource(url) */",
      "  const link = 'http://example.com'; // fetch(",
      "</script>",
      "<!-- fetch('/nope') -->",
    ].join("\n"),
  );
  assert.deepEqual(checkFile(f), []);
});
