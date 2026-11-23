import { test } from "node:test";
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { engineProxy, originForEngine } from "./dev-proxy.mjs";

const ENGINE = "http://127.0.0.1:51731";

test("the dev server's own page is presented as the engine's origin", () => {
  assert.equal(originForEngine({ host: "localhost:5180", origin: "http://localhost:5180" }, ENGINE), ENGINE);
  assert.equal(originForEngine({ host: "LOCALHOST:5180", origin: "http://localhost:5180" }, ENGINE), ENGINE);
});

test("any other origin is left for the engine to refuse", () => {
  for (const origin of [
    "https://example.com",
    "http://localhost:5181",
    "http://127.0.0.1:5180", // not the Host this request addressed
    "https://localhost:5180",
    "http://localhost:5180.example.com",
    "null",
  ]) {
    assert.equal(originForEngine({ host: "localhost:5180", origin }, ENGINE), undefined, origin);
  }
});

test("a request with no Origin gets none", () => {
  assert.equal(originForEngine({ host: "localhost:5180" }, ENGINE), undefined);
  assert.equal(originForEngine({ origin: "http://localhost:5180" }, ENGINE), undefined);
});

test("the proxy rewrites the header only under that rule, on both paths", () => {
  const routes = engineProxy(ENGINE);
  assert.deepEqual(Object.keys(routes), ["/v1", "/session"]);
  for (const route of Object.values(routes)) {
    assert.equal(route.target, ENGINE);
    assert.equal(route.changeOrigin, true);
    const proxy = new EventEmitter();
    route.configure(proxy);
    const sent = (headers) => {
      const set = {};
      proxy.emit("proxyReq", { setHeader: (k, v) => (set[k] = v) }, { headers });
      return set;
    };
    assert.deepEqual(sent({ host: "localhost:5180", origin: "http://localhost:5180" }), { origin: ENGINE });
    assert.deepEqual(sent({ host: "localhost:5180", origin: "https://example.com" }), {});
    assert.deepEqual(sent({ host: "localhost:5180" }), {});
  }
});
