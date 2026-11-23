import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { asStatus, connectFeed, type ChangedEvent, type StatusReport } from "./events";
import { FakeEventSource } from "./test/fakes";

beforeEach(() => {
  FakeEventSource.reset();
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

const CHANGED: ChangedEvent = { catalog_gen: 3, jobs_gen: 1, config_gen: 0, origins: ["agent"] };

function start() {
  const seen = { status: [] as StatusReport[], changed: [] as ChangedEvent[], opens: [] as boolean[], downs: [] as number[], malformed: [] as string[] };
  const feed = connectFeed(
    {
      status: (s) => seen.status.push(s),
      changed: (c) => seen.changed.push(c),
      open: ({ reconnect }) => seen.opens.push(reconnect),
      down: ({ retryInMs }) => seen.downs.push(retryInMs),
      malformed: ({ event }) => seen.malformed.push(event),
    },
    { EventSource: FakeEventSource, backoff: { initialMs: 500, maxMs: 2000 } },
  );
  return { feed, seen };
}

describe("the change feed", () => {
  it("surfaces status and changed, and reports a payload it cannot read", () => {
    const { feed, seen } = start();
    const es = FakeEventSource.last;
    expect(es.url).toBe("/v1/events");
    es.open();
    es.emit("status", { state: "ready", config_recovered: null, config_unreadable: null });
    es.emit("changed", CHANGED);
    es.emit("changed", "{not json");
    es.emit("changed", { catalog_gen: "3" });
    expect(feed.state).toBe("open");
    expect(seen.opens).toEqual([false]);
    expect(seen.status).toEqual([{ state: "ready", config_recovered: null, config_unreadable: null }]);
    expect(seen.changed).toEqual([CHANGED]);
    expect(seen.malformed).toEqual(["changed", "changed"]);
  });

  it("a status is one of the four states the UI can draw — from the feed or from get_status — or it is not a status", () => {
    expect(asStatus({ state: "ready", config_recovered: "config.json.unreadable-1" })).toMatchObject({ state: "ready", config_recovered: "config.json.unreadable-1" });
    expect(asStatus({ state: "migrating", from: 31, to: 33 })).toMatchObject({ from: 31, to: 33 });
    expect([asStatus({ state: "hibernating" }), asStatus({ status: "ready" }), asStatus(undefined), asStatus(null)]).toEqual([null, null, null, null]);
    // The feed reports a state it does not know rather than hand it on as if it could be drawn.
    const { seen } = start();
    FakeEventSource.last.open();
    FakeEventSource.last.emit("status", { state: "hibernating" });
    expect([seen.status, seen.malformed]).toEqual([[], ["status"]]);
  });

  it("reconnects with a doubling backoff, reset by a connection that opens", () => {
    const { feed, seen } = start();
    FakeEventSource.last.fail();
    expect(feed.state).toBe("down");
    expect(FakeEventSource.instances[0].closed).toBe(true);
    vi.advanceTimersByTime(499);
    expect(FakeEventSource.instances).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(FakeEventSource.instances).toHaveLength(2);
    FakeEventSource.last.fail();
    vi.advanceTimersByTime(1000);
    FakeEventSource.last.fail();
    vi.advanceTimersByTime(2000);
    FakeEventSource.last.fail();
    expect(seen.downs).toEqual([500, 1000, 2000, 2000]);
    vi.advanceTimersByTime(2000);
    FakeEventSource.last.open();
    FakeEventSource.last.fail();
    expect(seen.downs.at(-1)).toBe(500);
    expect(seen.opens).toEqual([false]);
  });

  it("says a later open is a reconnect — events may have been missed", () => {
    const { seen } = start();
    FakeEventSource.last.open();
    FakeEventSource.last.fail();
    vi.advanceTimersByTime(500);
    FakeEventSource.last.open();
    expect(seen.opens).toEqual([false, true]);
  });

  it("ignores a closed source's events, and stops for good on close", () => {
    const { feed, seen } = start();
    const first = FakeEventSource.last;
    first.fail();
    vi.advanceTimersByTime(500);
    // The first source is closed; even if it spoke again, its events would not count.
    first.closed = false;
    first.emit("changed", CHANGED);
    expect(seen.changed).toEqual([]);
    feed.close();
    expect(FakeEventSource.last.closed).toBe(true);
    vi.advanceTimersByTime(60_000);
    expect(FakeEventSource.instances).toHaveLength(2);
  });
});
