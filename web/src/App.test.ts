import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createClient } from "./api/client";
import { FakeEventSource, FakeFetch, settle, type Reply, type Sent } from "./api/test/fakes";
import App from "./App.svelte";
import { keymap } from "./app/keymap.svelte";
import { createServices, type Services } from "./app/services.svelte";
import { ASSETS, LIBRARIES, PROJECT, TRAITS } from "./fixtures/library";

// The app on a scripted engine: the fixture's assets answered as the operations answer them.
// What the real engine does with them is the app gate's (`web/e2e/gate.mjs --app`); this is the
// wiring the gate cannot easily force — the engine screen's states, and a write that fails.

let net: FakeFetch;
let services: Services;
let app: ReturnType<typeof mount> | null = null;
let server: { favorites: Set<number>; gen: number; failWrites: Reply | null };

const page = (ids: number[]) => ASSETS.filter((a) => ids.includes(a.id)).map((a) => ({ ...a, favorite: server.favorites.has(a.id) }));

function respond(req: Sent): Reply | undefined {
  const path = req.url.split("?")[0];
  const gen = server.gen;
  if (path === "/v1/status") return { json: { state: "ready" } };
  if (path === "/v1/library/counts")
    return { json: { total: 19, unidentified: 5, identified: 9, confirmed: 5, favorites: server.favorites.size, trashed: 0, staged: 0, in_pack: 0, duplicate_groups: 1, tabs: [], media_types: [], libraries: LIBRARIES }, gen };
  if (path === "/v1/settings") return { json: { m_kb: 1024, l_kb: 4096, xl_kb: 8192, cap_kb: 10240, confirm_before_trash: true }, gen };
  if (path === "/v1/traits") return { json: { traits: TRAITS }, gen };
  if (path === "/v1/stage/tray") return { json: { assets: [], closure: { files: 0, missing: 0 }, project: PROJECT }, gen };
  if (path === "/v1/collections") return { json: { collections: [{ id: 1, name: "Dungeon tileset picks", is_staging: false }] }, gen };
  if (path === "/v1/tags") return { json: { tags: [{ value: "rock", count: 3 }] }, gen };
  if (path === "/v1/library/assets") return { json: { assets: page([1, 2, 3]), total: 3, next_cursor: null }, gen };
  if (path === "/v1/assets/favorite") {
    if (server.failWrites) return server.failWrites;
    const body = req.body as { asset_ids: number[]; on: boolean };
    for (const id of body.asset_ids) (body.on ? server.favorites.add(id) : server.favorites.delete(id));
    return { json: { op_id: null, changed: body.asset_ids.length, gen: ++server.gen } };
  }
  return { status: 404, json: { error: { code: "not_found", message: `no route for ${req.url}` } } };
}

beforeEach(() => {
  FakeEventSource.reset();
  keymap.reset();
  server = { favorites: new Set(), gen: 1, failWrites: null };
  net = new FakeFetch();
  net.respond = respond;
  services = createServices({ client: createClient({ fetch: net.fetch }), live: { EventSource: FakeEventSource } });
  app = mount(App, { target: document.body, props: { services } });
  flushSync();
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  services.toasts.clear();
  services.close();
  document.body.innerHTML = "";
});

const feed = () => FakeEventSource.last;
const cards = () => [...document.querySelectorAll<HTMLElement>('[role="gridcell"]')];
const names = () => cards().map((c) => c.querySelector(".open")?.textContent);
const toasts = () => [...document.querySelectorAll("[data-toasts] [role='status'], [data-toasts] [role='alert']")].map((t) => t.querySelector(".msg")?.textContent);

async function ready() {
  feed().emit("status", { state: "ready" });
  flushSync();
  await settle();
  flushSync();
  await settle();
  flushSync();
}

const favButton = (name: string) => cards().find((c) => c.textContent?.includes(name))!.querySelector<HTMLButtonElement>('button[aria-label$="Favorites"]')!;

describe("the app", () => {
  it("shows the engine screen, and asks for nothing, until the engine says it is ready", async () => {
    expect(document.querySelector("[data-engine]")?.getAttribute("data-engine")).toBe("connecting");
    expect(net.sent).toEqual([]);
    feed().emit("status", { state: "migrating", from: 31, to: 33 });
    flushSync();
    expect(document.querySelector("[data-engine]")?.getAttribute("data-engine")).toBe("migrating");
    expect(document.querySelector('[data-screen="library"]')).toBeNull();
    expect(net.sent).toEqual([]);
  });

  it("draws the Library from what the operations answer", async () => {
    await ready();
    expect(document.querySelector("[data-engine]")).toBeNull();
    expect(names()).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]);
    expect(document.querySelector('[data-anchor="library.toolbar.count"]')?.textContent).toBe("3 assets · all libraries");
    // The first page is asked for at the preferred page size, with no filter.
    expect(net.to("/v1/library/assets").map((s) => s.url)).toEqual(["/v1/library/assets?limit=50"]);
    // The project chip is the tray's project; no operation answers the device, so no chip.
    expect(document.querySelector('[data-anchor="topbar.project"]')?.textContent).toContain("MyRPG · Unity");
    expect(document.querySelector('[data-anchor="topbar.hardware"]')).toBeNull();
  });

  it("a write is one operation, and the page shows its result without keeping a copy", async () => {
    await ready();
    favButton("Rock_Mossy_03").click();
    await settle();
    flushSync();
    expect(net.to("/v1/assets/favorite").map((s) => s.body)).toEqual([{ asset_ids: [2], on: true }]);
    expect(favButton("Rock_Mossy_03").getAttribute("aria-label")).toBe("Remove from Favorites");
    expect(toasts()).toEqual(["★ Added Rock_Mossy_03 to Favorites"]);
    // The catalog's resources were re-read at the write's generation; nothing else was.
    expect(net.to("/v1/library/assets")).toHaveLength(2);
    expect(net.to("/v1/settings")).toHaveLength(1);
  });

  it("a write that fails says so in a toast, and the page still shows what is stored", async () => {
    await ready();
    server.failWrites = { status: 500, json: { error: { code: "write_failed", message: "The favourite was not saved." } } };
    favButton("Rock_Mossy_03").click();
    await settle();
    flushSync();
    expect(toasts()).toEqual(["The favourite was not saved."]);
    expect(document.querySelector("[data-toasts] [role='alert']")).not.toBeNull();
    expect(favButton("Rock_Mossy_03").getAttribute("aria-label")).toBe("Add to Favorites");
    expect(document.querySelector("[data-engine]")).toBeNull(); // a failed write is not a dead engine
  });

  it("a change made elsewhere arrives by the feed", async () => {
    await ready();
    server.favorites.add(3);
    server.gen = 7;
    feed().emit("changed", { catalog_gen: 7, jobs_gen: 0, config_gen: 0, origins: ["agent"] });
    await settle();
    flushSync();
    expect(favButton("Sword_Iron_02").getAttribute("aria-label")).toBe("Remove from Favorites");
  });

  it("a result that cannot be read says so — never 'nothing matches', never the answer before it", async () => {
    await ready();
    const real = net.respond!;
    net.respond = (req) => (req.url.startsWith("/v1/library/assets?") && req.url.includes("text=") ? { status: 500, json: { error: { code: "internal", message: "The search index is unavailable." } } } : real(req));
    const search = document.querySelector<HTMLInputElement>('[data-anchor="topbar.search"] input')!;
    search.value = "rock";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await settle();
    flushSync();
    expect(names()).toEqual([]);
    const body = document.querySelector('[data-screen="library"]')!.textContent;
    expect(body).toContain("The library could not be listed");
    expect(body).toContain("The search index is unavailable.");
    expect(body).not.toContain("Nothing matches");
    // Try again asks again; this time the engine answers.
    net.respond = real;
    [...document.querySelectorAll<HTMLButtonElement>('[data-screen="library"] button')].find((b) => b.textContent?.trim() === "Try again")!.click();
    await settle();
    flushSync();
    expect(names()).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "Sword_Iron_02"]);
  });

  it("the Library leaves the screen when the engine does", async () => {
    await ready();
    feed().emit("status", { state: "failed", code: "catalog_unreadable", message: "The library file cannot be read." });
    flushSync();
    expect(document.querySelector('[data-screen="library"]')).toBeNull();
    expect(document.querySelector("[data-engine]")?.textContent).toContain("The library file cannot be read. (catalog_unreadable)");
  });
});
