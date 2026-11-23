// The cache, kept current by the change feed (spec §9.2 rule 2). The app connects this once, before
// it mounts a screen.
//
// - `changed` → the cache invalidates the domains whose generation moved; what is on screen
//   refetches.
// - Every open of the feed re-validates what is on screen: a reconnect means events were missed
//   while it was down, and a first open may follow reads made before the feed was listening. (The
//   first open usually finds nothing to re-read: the app connects before it mounts.)
// - `status` is passed through: the engine's state belongs to the blocking screen, not the cache;
//   so is `drop`, the window's drag-in (the app's `DropFlow`).

import { connectFeed, type Feed, type FeedHandlers, type FeedOptions } from "../api/events";
import type { QueryCache } from "./query.svelte";

export interface LiveOptions extends FeedOptions {
  status?: FeedHandlers["status"];
  down?: FeedHandlers["down"];
  drop?: FeedHandlers["drop"];
  malformed?: FeedHandlers["malformed"];
}

export function connectLive(cache: QueryCache, options: LiveOptions = {}): Feed {
  const { status, down, drop, malformed, ...feed } = options;
  return connectFeed(
    {
      changed: (event) => void cache.applyChanged(event),
      open: () => void cache.revalidateActive(),
      status,
      down,
      drop,
      malformed,
    },
    feed,
  );
}
