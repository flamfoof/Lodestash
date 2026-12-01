// The resource cache — the only place server data lives in the UI (spec §9.2 rules 1–2; plan P6
// Task 6.7). It exists to make review R2, U2, U3 and U7 impossible rather than fixed again:
//
// - **A resource is a key → `{data, error, status, gen}`.** Components read it through
//   `useResource`; they never fetch, never keep a copy, never bump a counter. Two components asking
//   for one key share one resource and one request (deduplicated while in flight).
// - **A newer request supersedes an older one.** Each fetch of a resource aborts the one before and
//   carries a sequence number; an answer that is not the latest request's is dropped — a late
//   answer can never land on screen after a newer one (U7). A resource no one shows any more is
//   aborted, so its late answer lands nowhere.
// - **An older generation never overwrites a newer one.** Every read says the catalog generation
//   it reflects (`X-Lodestash-Gen`); an answer older than what a resource holds is dropped.
// - **The change feed invalidates; active resources refetch.** A `changed` event invalidates the
//   resources whose tag moved (catalog / jobs / config); those on screen refetch, the rest are
//   marked stale and refetch when next shown. A catalog resource that already reflects the
//   event's generation is left alone. A reconnect assumes events were missed and re-validates
//   everything on screen (`connectLive`, `live.ts`).
// - **A write is visible to the writer** (U3). A mutation's answer carries the generation it
//   committed at; invalidating with it sets a floor, and a catalog read older than the floor is
//   refetched, not shown (`mutations.ts`).
// - **A refetch the feed caused says so** (`x-lodestash-cause: feed`, `markFeed`): it is the
//   window keeping up, not the person using the app, and the app's backlog lane hurries only while
//   nobody is (KANBAN R10). Unmarked, every vector the lane stored would slow it down again.

import { untrack } from "svelte";
import { ApiError, markFeed, type Answer } from "../api/client";
import type { ChangedEvent } from "../api/events";

/** What a resource depends on — the change feed's domains (`changed` events' generations). */
export type Tag = "catalog" | "jobs" | "config";
export const TAGS: readonly Tag[] = ["catalog", "jobs", "config"];

/**
 * `idle` — never fetched (or abandoned before its first answer); `loading` — the first answer is
 * on its way; `ready` — `data` holds an answer; `error` — the latest fetch failed (`data` may still
 * hold an earlier answer).
 */
export type ResourceStatus = "idle" | "loading" | "ready" | "error";

export interface ResourceSpec<T> {
  /** One key, one resource: equal keys must mean the same request. */
  key: string;
  /** The domains whose changes make this resource stale. */
  tags: readonly Tag[];
  /** Fetch it once. Called by the cache only, with the signal that supersedes it. */
  load(signal: AbortSignal): Promise<Answer<T>>;
}

/** How many times a read older than a known write is retried before it is reported. */
const STALE_RETRIES = 2;

function asApiError(e: unknown): ApiError {
  if (e instanceof ApiError) return e;
  return new ApiError("internal", e instanceof Error ? e.message : String(e), 0, "client");
}

export class Resource<T = unknown> {
  readonly key: string;
  tags: readonly Tag[];
  data = $state.raw<T | undefined>(undefined);
  error = $state.raw<ApiError | null>(null);
  status = $state<ResourceStatus>("idle");
  /** The catalog generation `data` reflects; null when unknown. */
  gen = $state<number | null>(null);
  /** A request is in flight; `data`, if any, is the previous answer. */
  fetching = $state(false);
  /** Invalidated and not re-read yet. */
  stale = $state(false);

  /** Components showing it now. */
  active = 0;
  #load: (signal: AbortSignal) => Promise<Answer<T>>;
  #report: (e: ApiError) => void;
  #seq = 0;
  #controller: AbortController | null = null;
  #inflight: Promise<void> | null = null;
  /** The catalog generation a write is known to have reached: an answer below it is stale. */
  #floor = 0;
  #retries = 0;

  constructor(spec: ResourceSpec<T>, report: (e: ApiError) => void) {
    this.key = spec.key;
    this.tags = spec.tags;
    this.#load = spec.load;
    this.#report = report;
  }

  /** Take a newer spec for the same key (the loader may close over fresher arguments). */
  respec(spec: ResourceSpec<T>): void {
    this.tags = spec.tags;
    this.#load = spec.load;
  }

  /** Fetch unless the data is current or a fetch is already on its way (deduplicated). */
  ensure(): Promise<void> {
    if (this.#inflight) return this.#inflight;
    if (this.status === "ready" && !this.stale) return Promise.resolve();
    return this.revalidate();
  }

  /** Fetch now, superseding any request in flight. `feed`: the change feed caused it, not the person. */
  revalidate(feed = false): Promise<void> {
    this.#controller?.abort();
    const controller = new AbortController();
    if (feed) markFeed(controller.signal);
    const seq = ++this.#seq;
    this.#controller = controller;
    this.fetching = true;
    if (this.status === "idle") this.status = "loading";
    let pending: Promise<Answer<T>>;
    try {
      pending = this.#load(controller.signal);
    } catch (e) {
      pending = Promise.reject(e); // a loader that throws instead of rejecting fails the same way
    }
    const run = pending.then(
      (answer) => this.#settle(seq, answer),
      (e: unknown) => this.#fail(seq, asApiError(e)),
    );
    this.#inflight = run;
    return run;
  }

  /**
   * Mark stale; refetch if shown. With `floor` (a catalog generation a write reached), a resource
   * that already reflects it is left alone, and an answer below it will not be shown.
   */
  invalidate(floor?: number, feed = false): Promise<void> {
    if (floor !== undefined) {
      if (this.gen !== null && this.gen >= floor) return this.#inflight ?? Promise.resolve();
      this.#floor = Math.max(this.#floor, floor);
    }
    this.stale = true;
    return this.active > 0 ? this.revalidate(feed) : Promise.resolve();
  }

  /** The app may have restarted (a reconnect): generations start again, so forget them. */
  forgetGenerations(): void {
    this.gen = null;
    this.#floor = 0;
    this.stale = true;
  }

  /** No one shows it any more: abort what is in flight, so its answer lands nowhere. */
  abandon(): void {
    if (!this.#controller) return;
    this.#controller.abort();
    this.#controller = null;
    this.#inflight = null;
    this.#seq++;
    this.fetching = false;
    this.stale = true;
    if (this.status === "loading") this.status = "idle";
  }

  #done(seq: number): boolean {
    if (seq !== this.#seq) return false; // superseded: a newer request owns the resource
    this.#controller = null;
    this.#inflight = null;
    this.fetching = false;
    return true;
  }

  #settle(seq: number, answer: Answer<T>): Promise<void> | void {
    if (!this.#done(seq)) return;
    const gen = answer.gen;
    if (gen !== null && this.gen !== null && gen < this.gen) {
      // Older than what is shown: keep what is shown.
      this.stale = this.gen < this.#floor;
      return;
    }
    if (gen !== null && gen < this.#floor) {
      // Read before a write this client knows was committed: not something to show.
      if (this.#retries++ < STALE_RETRIES) return this.revalidate();
      this.#retries = 0;
      return this.#fail(seq, new ApiError("stale_read", `The app kept answering generation ${gen}, older than ${this.#floor}.`, answer.status, "client"), true);
    }
    this.#retries = 0;
    this.data = answer.data;
    this.gen = gen;
    this.error = null;
    this.status = "ready";
    this.stale = false;
  }

  #fail(seq: number, error: ApiError, settled = false): void {
    if (!settled && !this.#done(seq)) return;
    if (error.kind === "aborted") return;
    this.error = error;
    this.status = "error";
    const policy = error.policy;
    if (policy === "toast" || policy === "blocking") this.#report(error);
  }
}

export interface CacheOptions {
  /**
   * Where a failure goes that is not the component's to show — the toast and blocking-screen
   * policies (`policyFor`). Inline failures stay on `resource.error` for the form beside them.
   */
  report?(error: ApiError): void;
  /** Resources no one shows that are kept for when they are shown again. Default 200. */
  keepInactive?: number;
}

export class QueryCache {
  #entries = new Map<string, Resource<unknown>>();
  /** Inactive keys, least recently released first. */
  #idle = new Set<string>();
  #seen: Record<Tag, number | null> = { catalog: null, jobs: null, config: null };
  #report: (e: ApiError) => void;
  #keep: number;

  constructor(options: CacheOptions = {}) {
    this.#report = (e) => options.report?.(e);
    this.#keep = options.keepInactive ?? 200;
  }

  /** The resource for `spec.key`, created if new. Fetches nothing. */
  resource<T>(spec: ResourceSpec<T>): Resource<T> {
    let entry = this.#entries.get(spec.key) as Resource<T> | undefined;
    if (entry) entry.respec(spec);
    else {
      entry = new Resource(spec, this.#report);
      this.#entries.set(spec.key, entry as Resource<unknown>);
      this.#idle.add(spec.key);
      this.#evict();
    }
    return entry;
  }

  /** Is `key` cached? (Tests and diagnostics.) */
  peek<T>(key: string): Resource<T> | undefined {
    return this.#entries.get(key) as Resource<T> | undefined;
  }

  /** A component shows `res`: fetch it if needed. Returns the release. */
  acquire(res: Resource<unknown>): () => void {
    res.active++;
    this.#idle.delete(res.key);
    void res.ensure();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      res.active--;
      if (res.active > 0) return;
      res.abandon();
      if (this.#entries.get(res.key) === res) {
        this.#idle.add(res.key);
        this.#evict();
      }
    };
  }

  /** Fetch `spec` (deduplicated) without showing it; resolves to the resource once settled. */
  async fetch<T>(spec: ResourceSpec<T>): Promise<Resource<T>> {
    const res = this.resource(spec);
    await res.ensure();
    return res;
  }

  /**
   * Invalidate every resource tagged with one of `tags`; those shown refetch. `gen` is a catalog
   * generation a write reached: catalog resources that reflect it are left alone, and none shows a
   * read older than it. Resolves when the refetches settle.
   */
  async invalidate(tags: readonly Tag[], options: { gen?: number | null; feed?: boolean } = {}): Promise<void> {
    const floor = options.gen ?? undefined;
    const work: Promise<void>[] = [];
    for (const res of this.#entries.values()) {
      if (!res.tags.some((t) => tags.includes(t))) continue;
      // The floor is a catalog generation; a resource invalidated only through jobs or config
      // compares nothing against it.
      const viaCatalog = tags.includes("catalog") && res.tags.includes("catalog");
      const onlyCatalog = viaCatalog && !res.tags.some((t) => t !== "catalog" && tags.includes(t));
      work.push(res.invalidate(onlyCatalog ? floor : undefined, options.feed ?? false));
    }
    await Promise.allSettled(work);
  }

  /** A `changed` event: invalidate the domains whose generation moved past what was seen. */
  async applyChanged(event: ChangedEvent): Promise<void> {
    const gens: Record<Tag, number> = { catalog: event.catalog_gen, jobs: event.jobs_gen, config: event.config_gen };
    const work: Promise<void>[] = [];
    for (const tag of TAGS) {
      const seen = this.#seen[tag];
      if (seen !== null && gens[tag] <= seen) continue;
      this.#seen[tag] = gens[tag];
      work.push(this.invalidate([tag], tag === "catalog" ? { gen: gens.catalog, feed: true } : { feed: true }));
    }
    await Promise.allSettled(work);
  }

  /**
   * Events may have been missed (the feed reconnected): every resource is stale, those shown
   * refetch now. The app may have restarted in between, so generations are forgotten too.
   */
  async revalidateActive(): Promise<void> {
    this.#seen = { catalog: null, jobs: null, config: null };
    const work: Promise<void>[] = [];
    for (const res of this.#entries.values()) {
      res.forgetGenerations();
      if (res.active > 0) work.push(res.revalidate(true));
    }
    await Promise.allSettled(work);
  }

  #evict(): void {
    for (const key of this.#idle) {
      if (this.#idle.size <= this.#keep) break;
      const res = this.#entries.get(key);
      this.#idle.delete(key);
      if (res && res.active === 0) this.#entries.delete(key);
    }
  }
}

/** What a component reads: the resource of the moment, through getters (never a copy). */
export interface ResourceView<T> {
  readonly data: T | undefined;
  readonly error: ApiError | null;
  readonly status: ResourceStatus;
  readonly gen: number | null;
  readonly fetching: boolean;
  readonly stale: boolean;
  /** Fetch again now (a retry button). */
  refetch(): Promise<void>;
}

/**
 * Show the resource `spec()` names in a component (or any `$effect` scope). When `spec()` names
 * another key, the old resource is released (and its request aborted if no one else shows it) and
 * the new one acquired; `null` shows nothing.
 */
export function useResource<T>(cache: QueryCache, spec: () => ResourceSpec<T> | null): ResourceView<T> {
  const current = $derived.by(() => {
    const s = spec();
    return s ? cache.resource(s) : null;
  });
  $effect(() => {
    const res = current;
    if (!res) return;
    // Acquiring reads and writes the resource's state; this effect depends on `current` alone.
    return untrack(() => cache.acquire(res as Resource<unknown>));
  });
  return {
    get data() {
      return current?.data;
    },
    get error() {
      return current?.error ?? null;
    },
    get status() {
      return current?.status ?? "idle";
    },
    get gen() {
      return current?.gen ?? null;
    },
    get fetching() {
      return current?.fetching ?? false;
    },
    get stale() {
      return current?.stale ?? false;
    },
    refetch: () => current?.revalidate() ?? Promise.resolve(),
  };
}

/** One of `useResources`' resources, by key. */
export interface ResourceSet<T> {
  /** The answer held for `key`; undefined while it has none (or `key` is not shown). */
  data(key: string): T | undefined;
  error(key: string): ApiError | null;
}

/**
 * `useResource` for a set that changes: every spec `specs()` names is shown, each as its own
 * resource. A key that joins the set is acquired and one that leaves is released — the others are
 * left alone, so opening one more level of a tree refetches none of the levels already open.
 */
export function useResources<T>(cache: QueryCache, specs: () => readonly ResourceSpec<T>[]): ResourceSet<T> {
  const current = $derived.by(() => new Map(specs().map((s) => [s.key, cache.resource(s)] as const)));
  const held = new Map<string, () => void>();
  $effect(() => {
    const now = current;
    untrack(() => {
      for (const [key, release] of held)
        if (!now.has(key)) {
          release();
          held.delete(key);
        }
      for (const [key, res] of now) if (!held.has(key)) held.set(key, cache.acquire(res as Resource<unknown>));
    });
  });
  $effect(() => () => {
    for (const release of held.values()) release();
    held.clear();
  });
  return {
    data: (key) => current.get(key)?.data,
    error: (key) => current.get(key)?.error ?? null,
  };
}
