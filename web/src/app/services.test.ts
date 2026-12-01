import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ApiError, createClient } from "../api/client";
import { FakeEventSource, FakeFetch, settle, type Reply, type Sent } from "../api/test/fakes";
import { opResource } from "../data/resources";
import { createServices, EngineState, type Services } from "./services.svelte";

let net: FakeFetch;
let services: Services;
/** What `GET /v1/status` answers; a function so a test can change the engine's mind. */
let status: () => Reply;

beforeEach(() => {
  FakeEventSource.reset();
  net = new FakeFetch();
  status = () => ({ json: { state: "ready" } });
  services = createServices({ client: createClient({ fetch: net.fetch }), live: { EventSource: FakeEventSource } });
});
afterEach(() => services.close());

const answer = (other: (req: Sent) => Reply | undefined) => {
  net.respond = (req) => (req.url === "/v1/status" ? status() : other(req));
};
const feed = () => FakeEventSource.instances.at(-1)!;
const envelope = (code: string, message: string, http = 400): Reply => ({ status: http, json: { error: { code, message } } });

describe("the app's services", () => {
  it("listens to the change feed from the moment they exist — before anything mounts", () => {
    expect(FakeEventSource.instances).toHaveLength(1);
    expect(feed().url).toBe("/v1/events");
    expect(services.engine.view).toEqual({ kind: "connecting" });
  });

  it("the feed's status is the engine's state", () => {
    feed().emit("status", { state: "starting" });
    expect(services.engine.view).toEqual({ kind: "starting" });
    feed().emit("status", { state: "migrating", from: 31, to: 33 });
    expect(services.engine.view).toEqual({ kind: "migrating", from: 31, to: 33 });
    feed().emit("status", { state: "failed", code: "catalog_locked", message: "Another Lodestash has this library open." });
    expect(services.engine.view).toEqual({ kind: "failed", code: "catalog_locked", message: "Another Lodestash has this library open." });
    const backup = { file: "catalog.db.daily-20261201-093000.bak", kind: "daily", taken_at: 1796117400 };
    feed().emit("status", { state: "failed", code: "catalog_damaged", message: "damaged", catalog_damaged: { problems: ["malformed"], backup } });
    expect(services.engine.view).toEqual({ kind: "failed", code: "catalog_damaged", message: "damaged", backup });
    feed().emit("status", { state: "ready" });
    expect(services.engine.view).toEqual({ kind: "ready" });
  });

  it("a toast failure is a toast, and the engine is not asked about it", async () => {
    answer(() => envelope("busy", "The writer is busy.", 429));
    await services.cache.fetch(opResource(services.client, "library_counts", {}, ["catalog"]));
    expect(services.toasts.items.map((t) => [t.tone, t.message])).toEqual([["danger", "The writer is busy."]]);
    expect(net.to("/v1/status")).toHaveLength(0);
  });

  it("a 401 anywhere is the signed-out screen — confirmed by the engine's own answer", async () => {
    feed().emit("status", { state: "ready" });
    status = () => envelope("unauthorized", "Sign in.", 401);
    answer(() => envelope("unauthorized", "Sign in.", 401));
    await services.cache.fetch(opResource(services.client, "library_counts", {}, ["catalog"]));
    await settle();
    expect(services.engine.view).toEqual({ kind: "signed-out" });
    expect(services.toasts.items).toEqual([]);
  });

  it("no answer at all is the unreachable screen", async () => {
    feed().emit("status", { state: "ready" });
    net.respond = null;
    const read = services.cache.fetch(opResource(services.client, "library_counts", {}, ["catalog"]));
    net.sent[0].fail(new TypeError("Failed to fetch"));
    await read;
    await settle();
    net.to("/v1/status")[0].fail(new TypeError("Failed to fetch"));
    await settle();
    expect(services.engine.view.kind).toBe("unreachable");
  });

  it("a blocking code that is one operation's refusal — the engine says it is ready — is a toast, not a dead window", async () => {
    feed().emit("status", { state: "ready" });
    // `unavailable` is also what reveal answers from an app with no desktop to do it on.
    answer(() => undefined);
    services.report(new ApiError("unavailable", "This app cannot open a file manager.", 503, "envelope"));
    await settle();
    expect(net.to("/v1/status")).toHaveLength(1);
    expect(services.engine.view).toEqual({ kind: "ready" });
    expect(services.toasts.items.map((t) => t.message)).toEqual(["This app cannot open a file manager."]);
  });

  it("a burst of blocking failures asks the engine once", async () => {
    net.respond = null;
    for (let i = 0; i < 3; i++) services.report(new ApiError("unavailable", "no", 503, "envelope"));
    expect(net.to("/v1/status")).toHaveLength(1);
    net.to("/v1/status")[0].reply({ json: { state: "starting" } });
    await settle();
    expect(services.engine.view).toEqual({ kind: "starting" });
    expect(services.toasts.items).toEqual([]); // the engine's state explains it; no toast on top
  });

  it("when the feed drops, the engine is asked why — the feed itself cannot say", async () => {
    feed().emit("status", { state: "ready" });
    status = () => envelope("unauthorized", "Sign in.", 401);
    answer(() => undefined);
    feed().fail();
    await settle();
    expect(services.engine.view).toEqual({ kind: "signed-out" });
  });

  it("the next ready status clears a blocking failure", async () => {
    const engine = new EngineState();
    engine.blocked(new ApiError("network", "The app did not answer.", 0, "network"));
    expect(engine.view.kind).toBe("unreachable");
    engine.status({ state: "ready" });
    expect(engine.view).toEqual({ kind: "ready" });
    engine.blocked(new ApiError("forbidden_origin", "Wrong origin.", 403, "envelope"));
    expect(engine.view).toEqual({ kind: "refused", code: "forbidden_origin", message: "Wrong origin." });
  });

  it("probe answers whether the engine answered, for the screen's Try again", async () => {
    answer(() => undefined);
    expect(await services.probe()).toBe(true);
    expect(services.engine.view).toEqual({ kind: "ready" });
    status = () => ({ json: { nonsense: true } });
    expect(await services.probe()).toBe(false);
    expect(services.engine.view.kind).toBe("refused");
  });
});
