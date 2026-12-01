// The prototype's runtime scripts (React, ReactDOM, Babel) are served to the extractor from
// verified local copies: found in support.js with their pins, fetched at most once, refused when
// the bytes do not match, and read from the disk cache after that.

import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const cache = fs.mkdtempSync(path.join(os.tmpdir(), "ls-design-runtime-test-"));
process.env.LS_DESIGN_RUNTIME_CACHE = cache;
const { runtimeScripts, runtimeScript } = await import("./prototype.mjs");

const pin = (bytes) => crypto.createHash("sha384").update(bytes).digest("base64");
const answering = (bytes, calls) => async () => {
  calls.n += 1;
  return { ok: true, status: 200, arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) };
};

test.after(() => fs.rmSync(cache, { recursive: true, force: true }));

test("support.js pins three unpkg scripts, each with a sha384", () => {
  const scripts = runtimeScripts();
  assert.equal(scripts.length, 3);
  for (const s of scripts) {
    assert.match(s.url, /^https:\/\/unpkg\.com\/.+@\d+\.\d+\.\d+\//, "a versioned unpkg URL");
    assert.equal(Buffer.from(s.sha384, "base64").length, 48, "a sha384 digest");
  }
});

test("bytes that do not match the pin are refused, after three tries, and nothing is cached", async () => {
  const calls = { n: 0 };
  const spec = { url: "https://unpkg.com/wrong@1.0.0/x.js", sha384: pin(Buffer.from("the real one")) };
  await assert.rejects(runtimeScript(spec, answering(Buffer.from("something else"), calls)), /do not match the integrity/);
  assert.equal(calls.n, 3);
  assert.deepEqual(fs.existsSync(cache) ? fs.readdirSync(cache) : [], []);
});

test("matching bytes are fetched once, then come from memory and from the disk cache", async () => {
  const bytes = Buffer.from("window.Fake = 1;");
  const spec = { url: "https://unpkg.com/right@1.0.0/x.js", sha384: pin(bytes) };
  const calls = { n: 0 };
  assert.deepEqual(await runtimeScript(spec, answering(bytes, calls)), bytes);
  assert.deepEqual(await runtimeScript(spec, answering(bytes, calls)), bytes);
  assert.equal(calls.n, 1, "the second ask did not fetch");
  assert.equal(fs.readdirSync(cache).length, 1, "kept on disk");

  // Another URL with the same pin reads the disk copy: no fetch at all.
  const again = { url: "https://unpkg.com/right@1.0.0/y.js", sha384: spec.sha384 };
  const never = async () => assert.fail("a cached script was fetched again");
  assert.deepEqual(await runtimeScript(again, never), bytes);
});

test("a cached file that no longer matches its pin is fetched again, not served", async () => {
  const bytes = Buffer.from("window.Good = 1;");
  const spec = { url: "https://unpkg.com/tampered@1.0.0/x.js", sha384: pin(bytes) };
  const file = path.join(cache, spec.sha384.replace(/[^A-Za-z0-9]/g, "_") + ".js");
  fs.writeFileSync(file, "window.Bad = 1;");
  const calls = { n: 0 };
  assert.deepEqual(await runtimeScript(spec, answering(bytes, calls)), bytes);
  assert.equal(calls.n, 1);
  assert.deepEqual(fs.readFileSync(file), bytes, "the bad copy was replaced");
});
