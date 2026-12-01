// Runes are allowed here (the file name carries .svelte): `useResource` runs inside `$effect.root`.
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createClient, type ApiError } from "../api/client";
import { FakeEventSource, FakeFetch, settle } from "../api/test/fakes";
import { connectLive } from "./live";
import { QueryCache, useResource, type ResourceSpec, type Tag } from "./query.svelte";
import { opResource, stableKey } from "./resources";

let net: FakeFetch;
let reported: ApiError[];
let cache: QueryCache;
let client: ReturnType<typeof createClient>;
const roots: (() => void)[] = [];

beforeEach(() => {
  net = new FakeFetch();
  reported = [];
  cache = new QueryCache({ report: (e) => reported.push(e) });
  client = createClient({ fetch: net.fetch });
  FakeEventSource.reset();
});
afterEach(() => {
  roots.splice(0).forEach((stop) => stop());
});

/** A resource for asset `id`, as a screen would declare it. */
const asset = (id: number, tags: readonly Tag[] = ["catalog"]): ResourceSpec<unknown> => ({ ...opResource(client, "get_asset", { id }, tags) });

/** Show `spec()` the way a component does; returns the view. */
function show<T>(spec: () => ResourceSpec<T> | null) {
  let view!: ReturnType<typeof useResource<T>>;
  roots.push(
    $effect.root(() => {
      view = useResource(cache, spec);
    }),
  );
  flushSync();
  return view;
}

describe("the resource cache", () => {
  it("deduplicates: two viewers and an imperative fetch of one key send one request", async () => {
    const a = show(() => asset(7));
    const b = show(() => asset(7));
    const fetched = cache.fetch(asset(7));
    expect(net.sent).toHaveLength(1);
    expect(a.status).toBe("loading");
    net.sent[0].reply({ json: { id: 7, name: "Crate" }, gen: 5 });
    await fetched;
    expect([a.data, b.data, a.gen, a.status]).toEqual([{ id: 7, name: "Crate" }, { id: 7, name: "Crate" }, 5, "ready"]);
    expect(net.sent).toHaveLength(1);
  });

  it("discards a late answer for a key the view has left, and aborts its request", async () => {
    net.ignoreAbort = true; // the server's answer is already on its way when the view moves on
    const props = $state({ id: 1 });
    const view = show(() => asset(props.id));
    const old = net.sent[0];
    props.id = 2;
    flushSync();
    expect(old.signal.aborted).toBe(true);
    net.sent[1].reply({ json: { id: 2 }, gen: 9 });
    await settle();
    old.reply({ json: { id: 1 }, gen: 8 }); // the server had already answered
    await settle();
    expect(view.data).toEqual({ id: 2 });
    expect(cache.peek("get_asset " + stableKey({ id: 1 }))?.data).toBeUndefined();
  });

  it("drops a superseded answer of the same key, whatever order they arrive in", async () => {
    net.ignoreAbort = true;
    const view = show(() => asset(7));
    const first = net.sent[0];
    void cache.peek("get_asset " + stableKey({ id: 7 }))!.revalidate();
    net.sent[1].reply({ json: { name: "new" }, gen: 6 });
    await settle();
    first.reply({ json: { name: "old" }, gen: 6 });
    await settle();
    expect(view.data).toEqual({ name: "new" });
  });

  it("never lets an older generation overwrite a newer one", async () => {
    net.respond = () => ({ json: { name: "at 12" }, gen: 12 });
    const view = show(() => asset(7));
    await settle();
    net.respond = () => ({ json: { name: "at 11" }, gen: 11 });
    await view.refetch();
    expect([view.data, view.gen]).toEqual([{ name: "at 12" }, 12]);
    net.respond = () => ({ json: { name: "at 13" }, gen: 13 });
    await view.refetch();
    expect([view.data, view.gen]).toEqual([{ name: "at 13" }, 13]);
  });

  it("refetches on `changed` what is shown, and only marks what is not", async () => {
    net.respond = () => ({ json: {}, gen: 4 });
    const shown = show(() => asset(1));
    await cache.fetch(asset(2)); // cached, not shown
    await settle();
    expect(net.sent.map((s) => s.url)).toEqual(["/v1/assets/1", "/v1/assets/2"]);

    net.respond = () => ({ json: {}, gen: 5 });
    await cache.applyChanged({ catalog_gen: 5, jobs_gen: 0, config_gen: 0, origins: ["agent"] });
    expect(net.sent.map((s) => s.url)).toEqual(["/v1/assets/1", "/v1/assets/2", "/v1/assets/1"]);
    expect(shown.stale).toBe(false);
    const hidden = cache.peek("get_asset " + stableKey({ id: 2 }))!;
    expect(hidden.stale).toBe(true);

    // Shown again, it re-reads then.
    show(() => asset(2));
    expect(net.sent.at(-1)!.url).toBe("/v1/assets/2");
  });

  it("says a refetch the feed caused is the feed's, and a person's own read is not (KANBAN R10)", async () => {
    const cause = (i: number) => (net.sent[i].init.headers as Record<string, string>)["x-lodestash-cause"];
    net.respond = () => ({ json: {}, gen: 4 });
    const shown = show(() => asset(1));
    await settle();
    expect(cause(0)).toBeUndefined();
    net.respond = () => ({ json: {}, gen: 5 });
    await cache.applyChanged({ catalog_gen: 5, jobs_gen: 0, config_gen: 0, origins: ["background"] });
    expect(cause(1)).toBe("feed");
    await cache.revalidateActive();
    expect(cause(2)).toBe("feed");
    await shown.refetch();
    expect(cause(3)).toBeUndefined();
    // A write's own invalidation follows the person, not the feed.
    net.respond = () => ({ json: {}, gen: 9 });
    await cache.invalidate(["catalog"], { gen: 9 });
    expect(cause(4)).toBeUndefined();
  });

  it("leaves a catalog resource alone when it already reflects the event's generation", async () => {
    net.respond = () => ({ json: {}, gen: 9 });
    show(() => asset(1));
    await settle();
    await cache.applyChanged({ catalog_gen: 9, jobs_gen: 0, config_gen: 0, origins: ["user"] });
    expect(net.sent).toHaveLength(1);
  });

  it("invalidates by tag: a jobs change refetches jobs resources only", async () => {
    net.respond = () => ({ json: {}, gen: 1 });
    show(() => asset(1, ["catalog"]));
    show(() => opResource(client, "get_job_status", { job_id: "j1" }, ["jobs"]));
    await settle();
    await cache.applyChanged({ catalog_gen: 1, jobs_gen: 0, config_gen: 0, origins: [] });
    const before = net.sent.length;
    await cache.applyChanged({ catalog_gen: 1, jobs_gen: 1, config_gen: 0, origins: ["background"] });
    expect(net.sent.slice(before).map((s) => s.url)).toEqual(["/v1/jobs/j1"]);
  });

  it("re-validates what is shown when the feed reconnects", async () => {
    vi.useFakeTimers();
    try {
      net.respond = () => ({ json: {}, gen: 3 });
      const feed = connectLive(cache, { EventSource: FakeEventSource });
      FakeEventSource.last.open();
      show(() => asset(1));
      await cache.fetch(asset(2));
      await vi.advanceTimersByTimeAsync(0);
      const before = net.sent.length;
      FakeEventSource.last.fail();
      await vi.advanceTimersByTimeAsync(500);
      FakeEventSource.last.open();
      await vi.advanceTimersByTimeAsync(0);
      expect(net.sent.slice(before).map((s) => s.url)).toEqual(["/v1/assets/1"]);
      expect(cache.peek("get_asset " + stableKey({ id: 2 }))!.stale).toBe(true);
      // A `changed` through the feed reaches the cache.
      FakeEventSource.last.emit("changed", { catalog_gen: 4, jobs_gen: 0, config_gen: 0, origins: ["agent"] });
      await vi.advanceTimersByTimeAsync(0);
      expect(net.sent.at(-1)!.url).toBe("/v1/assets/1");
      feed.close();
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps an inline error on the resource and reports a toast one", async () => {
    net.respond = () => ({ status: 422, json: { error: { code: "invalid", message: "No." } } });
    const form = show(() => asset(1));
    await settle();
    expect([form.status, form.error?.code, form.error?.policy]).toEqual(["error", "invalid", "inline"]);
    expect(reported).toEqual([]);
    net.respond = () => ({ status: 429, json: { error: { code: "busy", message: "Later." } } });
    show(() => asset(2));
    await settle();
    expect(reported.map((e) => e.code)).toEqual(["busy"]);
  });

  it("forgets resources no one shows beyond its bound", async () => {
    const small = new QueryCache({ keepInactive: 1 });
    net.respond = () => ({ json: {}, gen: 1 });
    await small.fetch(asset(1));
    await small.fetch(asset(2));
    expect(small.peek("get_asset " + stableKey({ id: 1 }))).toBeUndefined();
    expect(small.peek("get_asset " + stableKey({ id: 2 }))).toBeDefined();
  });
});
