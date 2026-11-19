import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ApiError, createClient, type Client } from "../api/client";
import type { OperationSpec } from "../api/generated";
import { FakeFetch, settle, type Reply, type Sent } from "../api/test/fakes";
import { Mutations, opMutation, opUndo } from "./mutations";
import { QueryCache } from "./query.svelte";
import { opResource } from "./resources";
import TagChips from "./test/TagChips.svelte";

// The UI operations are plan P3 Task 3.6's; until generated.ts has them, a test declares the
// shapes this layer is written against.
const UI_OPS: Record<string, OperationSpec> = {
  tag_assets: { method: "POST", path: "/v1/tags/assign", audience: "ui", effect: "write", bytes: false },
  undo: { method: "POST", path: "/v1/undo", audience: "ui", effect: "write", bytes: false },
  redo: { method: "POST", path: "/v1/redo", audience: "ui", effect: "write", bytes: false },
};

let net: FakeFetch;
let client: Client;
let cache: QueryCache;
let reported: ApiError[];
let muts: Mutations;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  net = new FakeFetch();
  client = createClient({ fetch: net.fetch, operations: UI_OPS });
  reported = [];
  cache = new QueryCache({ report: (e) => reported.push(e) });
  muts = new Mutations(cache, opUndo(client), { report: (e) => reported.push(e) });
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const tagAssets = () => opMutation<{ ids: number[]; tag: string }>(client, "tag_assets", ["catalog"]);

describe("mutations", () => {
  it("undo sends the op id the person's write returned — not the newest op, which is an agent's", async () => {
    let gen = 10;
    net.respond = (req) => {
      if (req.url === "/v1/tags/assign") return { json: { op_id: "op-7", gen: ++gen, changed: [7] } };
      if (req.url === "/v1/undo" || req.url === "/v1/redo") return { json: { op_id: null, gen: ++gen, changed: [7] } };
      return { json: {}, gen };
    };
    const outcome = await muts.run(tagAssets(), { ids: [7], tag: "rusty" });
    expect([outcome.opId, outcome.gen]).toEqual(["op-7", 11]);
    expect(muts.undoTarget).toBe("op-7");

    // An agent writes meanwhile: the log's newest op is now op-8.
    gen = 12;
    await cache.applyChanged({ catalog_gen: 12, jobs_gen: 0, config_gen: 0, origins: ["agent"] });

    await muts.undo();
    expect(net.to("/v1/undo").map((s) => s.body)).toEqual([{ op_id: "op-7" }]);
    expect([muts.undoTarget, muts.redoTarget]).toEqual([null, "op-7"]);
    // Nothing of this person's is left to undo: undo does not fall back to "the newest".
    expect(await muts.undo()).toBeNull();
    expect(net.to("/v1/undo")).toHaveLength(1);

    await muts.redo();
    expect(net.to("/v1/redo").map((s) => s.body)).toEqual([{ op_id: "op-7" }]);
    expect(muts.undoTarget).toBe("op-7");
  });

  it("a new write clears what could be redone", async () => {
    let n = 0;
    net.respond = (req) => ({ json: { op_id: req.url === "/v1/tags/assign" ? `op-${++n}` : null, gen: 1 } });
    await muts.run(tagAssets(), { ids: [1], tag: "a" });
    await muts.undo();
    expect(muts.redoTarget).toBe("op-1");
    await muts.run(tagAssets(), { ids: [1], tag: "b" });
    expect([muts.undoTarget, muts.redoTarget]).toEqual(["op-2", null]);
  });

  it("throws every failure as an ApiError, and reports only what is not the form's to show", async () => {
    net.respond = () => ({ status: 422, json: { error: { code: "invalid", message: "Unknown tag." } } });
    await expect(muts.run(tagAssets(), { ids: [1], tag: "" })).rejects.toMatchObject({ code: "invalid", policy: "inline" });
    expect(reported).toEqual([]);
    net.respond = () => ({ status: 429, json: { error: { code: "busy", message: "The writer is busy." } } });
    await expect(muts.run(tagAssets(), { ids: [1], tag: "x" })).rejects.toBeInstanceOf(ApiError);
    expect(reported.map((e) => e.code)).toEqual(["busy"]);
  });
});

describe("a component never sees a stale value after a write it made (review U3)", () => {
  /** The app's state, and a hook for holding or scripting reads of asset 7. */
  function server() {
    const s = { tags: ["oak"], gen: 10, hold: false, script: [] as Reply[] };
    net.ignoreAbort = true; // answers already on the wire still arrive
    net.respond = (req: Sent) => {
      if (req.url === "/v1/tags/assign") {
        s.tags = [...s.tags, (req.body as { tag: string }).tag];
        s.gen += 1;
        return { json: { op_id: "op-1", gen: s.gen, changed: [7] } };
      }
      if (s.hold) return undefined;
      return s.script.shift() ?? { json: { tags: s.tags }, gen: s.gen };
    };
    return s;
  }

  function mountChips() {
    const rendered: string[][] = [];
    app = mount(TagChips, {
      target: document.body,
      props: { cache, id: 7, spec: (id: number) => opResource(client, "get_asset", { id }, ["catalog"]) as never, rendered: (t: string[]) => rendered.push(t) },
    });
    flushSync();
    return rendered;
  }
  const chips = () => [...document.querySelectorAll(".chip")].map((c) => c.textContent);

  it("a read in flight when the write lands is dropped, and the write's own result shows", async () => {
    const s = server();
    const rendered = mountChips();
    await settle();
    expect(chips()).toEqual(["oak"]);

    // Something else asks for a re-read; the app answers it from before the write, late.
    s.hold = true;
    void cache.invalidate(["catalog"]);
    const before = net.pending.at(-1)!;
    s.hold = false;

    await muts.run(tagAssets(), { ids: [7], tag: "rusty" });
    flushSync();
    const afterWrite = rendered.length;
    expect(chips()).toEqual(["oak", "rusty"]);

    before.reply({ json: { tags: ["oak"] }, gen: 10 });
    await settle();
    flushSync();
    expect(chips()).toEqual(["oak", "rusty"]);
    expect(rendered.slice(afterWrite - 1)).toEqual([["oak", "rusty"]]);
  });

  it("a read answered after the write but from before it is re-read, never shown", async () => {
    const s = server();
    const rendered = mountChips();
    await settle();
    // The first read after the write reflects generation 10 — older than the write's 11.
    s.script.push({ json: { tags: ["oak"] }, gen: 10 });
    await muts.run(tagAssets(), { ids: [7], tag: "rusty" });
    flushSync();
    expect(chips()).toEqual(["oak", "rusty"]);
    // Once the write's tag was shown, nothing without it ever was.
    const shown = rendered.findIndex((t) => t.includes("rusty"));
    expect(shown).toBeGreaterThan(0);
    expect(rendered.slice(shown).every((t) => t.includes("rusty"))).toBe(true);
    expect(net.to("/v1/assets/7")).toHaveLength(3); // the first read, the stale one, its retry
  });
});
