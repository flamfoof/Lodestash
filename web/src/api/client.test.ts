import { describe, expect, it } from "vitest";
import { ApiError, createClient, policyFor } from "./client";
import { media } from "./media";
import { FakeFetch } from "./test/fakes";
import { encodeQuery } from "./wire";

const signal = () => new AbortController().signal;

function setup() {
  const net = new FakeFetch();
  return { net, client: createClient({ fetch: net.fetch }) };
}

async function failure(p: Promise<unknown>): Promise<ApiError> {
  try {
    await p;
  } catch (e) {
    expect(e).toBeInstanceOf(ApiError);
    return e as ApiError;
  }
  throw new Error("expected the call to fail");
}

describe("client", () => {
  it("sends the session cookie and the caller's signal, and reads the generation", async () => {
    const { net, client } = setup();
    net.respond = () => ({ json: { id: 7 }, gen: 42 });
    const s = signal();
    const answer = await client.call("get_asset", { id: 7 }, { signal: s });
    expect(answer).toEqual({ data: { id: 7 }, gen: 42, status: 200 });
    const [req] = net.sent;
    expect(req.url).toBe("/v1/assets/7");
    expect(req.init.credentials).toBe("same-origin");
    expect(req.signal).toBe(s);
  });

  it("puts an operation's input on the wire as the protocol crate does", async () => {
    const { net, client } = setup();
    net.respond = () => ({ json: {}, gen: 1 });
    await client.call("search_assets", { query: "mossy wall", tags: ["b", "a"], limit: 5 }, { signal: signal() });
    await client.call("semantic_search", { query: "clang" }, { signal: signal() });
    await client.call("get_assets", { asset_ids: [3, 1] }, { signal: signal() });
    expect(net.sent.map((s) => [s.method, s.url, s.body])).toEqual([
      ["GET", "/v1/search?limit=5&query=mossy%20wall&tags=b&tags=a", undefined],
      ["GET", "/v1/search?mode=ai&query=clang", undefined],
      ["POST", "/v1/assets/read", { asset_ids: [3, 1] }],
    ]);
    expect(net.sent[2].init.headers).toMatchObject({ "content-type": "application/json" });
  });

  it("refuses an input it cannot put on the wire, before sending anything", async () => {
    const { net, client } = setup();
    const e = await failure(client.callByName("get_asset", { id: null }, { signal: signal() }));
    expect([e.code, e.kind, e.policy, e.detail]).toEqual(["invalid_argument", "client", "inline", { field: "id" }]);
    await failure(client.callByName("no_such_op", {}, { signal: signal() }));
    expect(() => encodeQuery({ nested: { a: 1 } })).toThrow(/nested/);
    expect(net.sent).toHaveLength(0);
  });

  it("answers a file operation with a Blob", async () => {
    const { net, client } = setup();
    net.respond = () => ({ text: "PNG", headers: { "content-type": "image/png" } });
    const { data } = await client.call("get_asset_preview", { id: 3 }, { signal: signal() });
    // Not `toBeInstanceOf(Blob)`: under jsdom on Node 22 the fetch Response's Blob is Node's,
    // not jsdom's global, so the realm check fails though the value is a Blob (CI, 2026-11-30).
    expect(Object.prototype.toString.call(data)).toBe("[object Blob]");
    expect((data as Blob).type).toBe("image/png");
    expect(await (data as Blob).text()).toBe("PNG");
  });

  it("turns the error envelope into a typed ApiError with its policy", async () => {
    const { net, client } = setup();
    const cases: [number, string, string][] = [
      [422, "invalid", "inline"],
      [400, "invalid_argument", "inline"],
      [429, "busy", "toast"],
      [404, "not_found", "toast"],
      [409, "revision_conflict", "toast"],
      [401, "unauthorized", "blocking"],
      [503, "unavailable", "blocking"],
    ];
    for (const [status, code, policy] of cases) {
      net.respond = () => ({ status, json: { error: { code, message: `m-${code}`, detail: { field: "x" } } } });
      const e = await failure(client.call("get_asset", { id: 1 }, { signal: signal() }));
      expect([e.code, e.message, e.status, e.kind, e.detail, e.policy]).toEqual([code, `m-${code}`, status, "envelope", { field: "x" }, policy]);
    }
  });

  it("types the failures that never reach the envelope", async () => {
    const { net, client } = setup();
    net.respond = () => ({ status: 502, text: "" });
    const bad = await failure(client.call("get_status", {}, { signal: signal() }));
    expect([bad.code, bad.kind, bad.status, bad.policy]).toEqual(["internal", "http", 502, "toast"]);

    net.respond = () => ({ status: 200, text: "{not json" });
    const garbled = await failure(client.call("get_status", {}, { signal: signal() }));
    expect([garbled.kind, garbled.policy]).toEqual(["decode", "toast"]);

    net.respond = null;
    const lost = client.call("get_status", {}, { signal: signal() });
    net.sent.at(-1)!.fail();
    const e = await failure(lost);
    expect([e.code, e.kind, e.status, e.policy]).toEqual(["network", "network", 0, "blocking"]);

    const controller = new AbortController();
    const cancelled = client.call("get_status", {}, { signal: controller.signal });
    controller.abort();
    const a = await failure(cancelled);
    expect([a.kind, a.policy]).toEqual(["aborted", "none"]);
  });

  it("maps codes to policies in one place", () => {
    expect(policyFor({ code: "forbidden_origin", kind: "envelope" })).toBe("blocking");
    expect(policyFor({ code: "path_traversal", kind: "envelope" })).toBe("inline");
    expect(policyFor({ code: "anything_else", kind: "envelope" })).toBe("toast");
    expect(policyFor({ code: "invalid", kind: "aborted" })).toBe("none");
  });
});

describe("media", () => {
  it("builds the byte routes", () => {
    expect(media.thumb(7)).toBe("/v1/assets/7/thumb");
    expect(media.preview(7)).toBe("/v1/assets/7/preview");
    expect(media.mesh(7)).toBe("/v1/assets/7/mesh");
    // A slot is the mesh's slot number (`SlotArgs.slot`), not a name.
    expect(media.slotTexture(7, 2)).toBe("/v1/assets/7/slottex/2");
    expect(media.file(7)).toBe("/v1/assets/7/file");
    expect(() => media.thumb(-1)).toThrow(RangeError);
    expect(() => media.slotTexture(7, 1.5)).toThrow(RangeError);
  });
});
