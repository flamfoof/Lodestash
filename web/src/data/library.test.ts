import { beforeEach, describe, expect, it } from "vitest";
import { ApiError, createClient, type Client } from "../api/client";
import { FakeFetch } from "../api/test/fakes";
import { NO_FILTERS } from "../features/filters/filters";
import { firstPage, libraryMutations, libraryResources, nextPage, pageCount, pageFor, pagesOf, prevPage, queryArgs, tagFacet, type LibraryQueryState } from "./library";
import { QueryCache } from "./query.svelte";

const NOTHING: LibraryQueryState = { query: "", mode: "tags", category: "all", status: "all", library: "all", packageId: null, filters: NO_FILTERS, favoritesOnly: false, sort: "default" };

describe("queryArgs — the view's state as query_assets' input", () => {
  it("with nothing constrained sends nothing: 'no filter' has one spelling", () => {
    expect(queryArgs(NOTHING)).toEqual({});
    // Whitespace is not a query, and a search mode without text is not a mode.
    expect(queryArgs({ ...NOTHING, query: "   ", mode: "ai" })).toEqual({});
  });

  it("puts each constraint on the wire in the wire's own values", () => {
    expect(
      queryArgs({
        query: " mossy rock ",
        mode: "ai",
        category: "image",
        status: "unidentified",
        library: "3",
        packageId: 7,
        filters: { traits: ["rock", "moss"], tris: ["le1k", "ge6k"], sizes: ["S", "XL"] },
        favoritesOnly: true,
        sort: "size_desc",
      }),
    ).toEqual({
      text: "mossy rock",
      mode: "ai",
      // The Images tab is three media types (FEATURES §0.2).
      media_types: ["image", "texture", "sprite"],
      statuses: ["unidentified"],
      library_ids: [3],
      package_id: 7,
      tags: ["rock", "moss"],
      tri_buckets: ["le1k", "ge6k"],
      // The tier letters are upper case on screen and lower case on the wire.
      sizes: ["s", "xl"],
      favorites: true,
      sort: "size_desc",
    });
  });

  it("APPRAISAL's toggle is `failed=true`; off, it is not on the wire at all", async () => {
    expect(queryArgs({ ...NOTHING, filters: { traits: [], tris: [], sizes: [], failed: true } })).toEqual({ failed: true });
    expect(queryArgs({ ...NOTHING, filters: { traits: [], tris: [], sizes: [], failed: false } })).toEqual({});
    const net = new FakeFetch();
    net.respond = () => ({ json: { assets: [], total: 0, next_cursor: null }, gen: 1 });
    const reads = libraryResources(createClient({ fetch: net.fetch }));
    await new QueryCache().fetch(reads.page({ ...queryArgs({ ...NOTHING, filters: { traits: [], tris: [], sizes: [], failed: true } }), limit: 50 }));
    expect(net.sent[0].url).toBe("/v1/library/assets?failed=true&limit=50");
  });

  it("asks for models by the enum's code, underscore and all", () => {
    expect(queryArgs({ ...NOTHING, category: "model" }).media_types).toEqual(["model_3d"]);
    expect(queryArgs({ ...NOTHING, category: "sound" }).media_types).toEqual(["audio"]);
    expect(queryArgs({ ...NOTHING, category: "material" }).media_types).toEqual(["material"]);
  });

  it("reaches the request as repeated keys, sorted", async () => {
    const net = new FakeFetch();
    net.respond = () => ({ json: { assets: [], total: 0, next_cursor: null }, gen: 1 });
    const reads = libraryResources(createClient({ fetch: net.fetch }));
    await new QueryCache().fetch(reads.page({ ...queryArgs({ ...NOTHING, category: "image", sort: "tris" }), limit: 50 }));
    expect(net.sent[0].url).toBe("/v1/library/assets?limit=50&media_types=image&media_types=texture&media_types=sprite&sort=tris");
  });
});

describe("paging over keyset cursors", () => {
  it("counts pages, never fewer than one", () => {
    expect([pageCount(0, 50), pageCount(19, 50), pageCount(19, 8), pageCount(16, 8), pageCount(5, 0)]).toEqual([1, 1, 3, 2, 5]);
  });

  it("reads a lower-bound total as at least that many pages, and never fewer than the pages walked", () => {
    const exact = { total: 250, total_is_lower_bound: false, next_cursor: "c" };
    expect(pagesOf(exact, { index: 0 }, 100)).toEqual({ pages: 3, more: false });
    expect(pagesOf(undefined, { index: 0 }, 100)).toEqual({ pages: 1, more: false });
    const atLeast = { total: 10_000, total_is_lower_bound: true, next_cursor: "c" };
    expect(pagesOf(atLeast, { index: 0 }, 100)).toEqual({ pages: 100, more: true });
    // On the hundredth page another still follows; on the 150th, the last, none does.
    expect(pagesOf(atLeast, { index: 99 }, 100)).toEqual({ pages: 101, more: true });
    expect(pagesOf({ ...atLeast, next_cursor: null }, { index: 149 }, 100)).toEqual({ pages: 150, more: true });
  });

  it("walks forward on the cursor each page answered, and back along the ones it kept", () => {
    let at = firstPage("q");
    expect(at.cursors[at.index]).toBeNull();
    at = nextPage(at, "c1");
    at = nextPage(at, "c2");
    expect([at.index, at.cursors]).toEqual([2, [null, "c1", "c2"]]);
    at = prevPage(at);
    expect(at.cursors[at.index]).toBe("c1");
    // Stepping forward again from page 2 replaces what lay beyond it: the catalog may have moved.
    at = nextPage(at, "c2b");
    expect(at.cursors).toEqual([null, "c1", "c2b"]);
  });

  it("stays put at either end", () => {
    const first = firstPage("q");
    expect(prevPage(first)).toBe(first);
    expect(nextPage(first, null)).toBe(first);
    expect(nextPage(first, undefined)).toBe(first);
  });

  it("starts again when the query is another one: its cursors would be refused", () => {
    const deep = nextPage(nextPage(firstPage("q"), "c1"), "c2");
    expect(pageFor(deep, "q")).toBe(deep);
    expect(pageFor(deep, "other")).toEqual({ key: "other", cursors: [null], index: 0 });
  });
});

describe("answers are narrowed where they enter the UI", () => {
  let net: FakeFetch;
  let client: Client;
  let reported: ApiError[];
  let cache: QueryCache;
  const asset = (over: object) => ({ id: 1, name: "a", media_type: "model_3d", status: "indexed", tags: [], stats: {}, ...over });

  beforeEach(() => {
    net = new FakeFetch();
    client = createClient({ fetch: net.fetch });
    reported = [];
    cache = new QueryCache({ report: (e) => reported.push(e) });
  });

  it("a page, a detail and the tray carry assets whose vocabularies were checked", async () => {
    net.respond = (req) => {
      if (req.url.startsWith("/v1/library/assets")) return { json: { assets: [asset({})], total: 1 }, gen: 1 };
      if (req.url === "/v1/stage/tray") return { json: { assets: [asset({ id: 2 })], closure: { files: 3, missing: 1 } }, gen: 1 };
      return { json: asset({ id: 3, links: [] }), gen: 1 };
    };
    const reads = libraryResources(client);
    const page = await cache.fetch(reads.page({}));
    expect(page.data).toMatchObject({ total: 1, next_cursor: null, assets: [{ media_type: "model_3d", status: "indexed" }] });
    const tray = await cache.fetch(reads.tray());
    expect(tray.data).toMatchObject({ project: null, closure: { files: 3, missing: 1 }, assets: [{ id: 2 }] });
    expect((await cache.fetch(reads.detail(3))).data?.id).toBe(3);
    expect(net.sent.map((s) => s.url)).toEqual(["/v1/library/assets", "/v1/stage/tray", "/v1/assets/3/detail"]);
  });

  it("a media type or status this build does not know fails the read, loudly — it is never drawn as something else", async () => {
    net.respond = () => ({ json: { assets: [asset({ media_type: "hologram" })], total: 1 }, gen: 1 });
    const page = await cache.fetch(libraryResources(client).page({}));
    expect(page.data).toBeUndefined();
    expect(page.error).toMatchObject({ kind: "decode" });
    expect(page.error?.message).toContain("hologram");
    expect(reported).toHaveLength(1);

    net.respond = () => ({ json: asset({ status: "blessed", links: [] }), gen: 1 });
    expect((await cache.fetch(libraryResources(client).detail(9))).error?.message).toContain("blessed");
  });

  it("every write is one catalog operation that invalidates the catalog", () => {
    const writes = libraryMutations(client);
    expect(Object.fromEntries(Object.entries(writes).map(([k, w]) => [k, w.name]))).toEqual({
      favorite: "set_favorite",
      confirm: "set_confirmed",
      remove: "trash_assets",
      restore: "restore_assets",
      tag: "tag_assets",
      untag: "untag_assets",
      collect: "collection_add",
      uncollect: "collection_remove",
      createCollection: "create_collection",
      stage: "stage_assets",
      unstage: "unstage_assets",
      clearStage: "clear_stage",
      project: "update_project",
    });
    expect(Object.values(writes).every((w) => w.invalidates.includes("catalog"))).toBe(true);
  });
});

describe("what the typed answers are read for", () => {
  let net: FakeFetch;
  beforeEach(() => {
    net = new FakeFetch();
  });

  it("collections: the person's named ones — the staging tray is listed by the engine and is not one to offer", async () => {
    net.respond = () => ({
      json: {
        collections: [
          { id: 1, name: "Picks", is_staging: false, asset_count: 3, preview: [] },
          { id: 3, name: "Staging", is_staging: true, asset_count: 0, preview: [] },
        ],
      },
      gen: 1,
    });
    const cache = new QueryCache();
    const answer = await cache.fetch(libraryResources(createClient({ fetch: net.fetch })).collections());
    expect(answer.data?.map((c) => [c.id, c.name])).toEqual([[1, "Picks"]]);
    expect(net.sent.map((s) => s.url)).toEqual(["/v1/collections"]);
  });

  it("the tag facet: name and count in the order answered, without the unused — and nothing before the counts arrive", () => {
    expect(tagFacet({ tags: [{ key: "rock", count: 3 }, { key: "old", count: 0 }, { key: "moss", count: 2 }] })).toEqual([
      { name: "rock", count: 3 },
      { name: "moss", count: 2 },
    ]);
    expect(tagFacet(undefined)).toEqual([]);
  });
});
