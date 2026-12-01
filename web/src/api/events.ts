// The change feed: `GET /v1/events` (spec §6; `crates/lodestash-api/src/events.rs`).
//
// The server sends `status` (the engine's status — first on connect, then on every change),
// `changed` (`{catalog_gen, jobs_gen, config_gen, origins}` — generations and who moved them,
// nothing that names an asset) and, to the UI session only, `drop` (the window's drag-in, `{over,
// id}` — never a path). It drops a client that falls 16 events behind rather than buffer
// for it, so a dropped connection is normal, not exceptional — and **any reconnect means events
// were missed**: `onOpen` says `reconnect: true`, and the cache re-validates what is on screen.
//
// Reconnecting is ours, not the browser's: on an error the `EventSource` is closed and a new one
// opened after a backoff (doubling from `initialMs` to `maxMs`, reset by a connection that opens),
// so a dead app is not hammered and a 401 does not leave the feed silently closed. The server's
// `: heartbeat` comments keep proxies and the server honest; `EventSource` does not surface
// comments, so the client cannot time out on their absence.

/** The engine's status (`GET /v1/status`'s body; `EngineReport` in `lodestash-engine`). */
export type EngineStatus =
  | { state: "starting" }
  | { state: "migrating"; from: number; to: number }
  | { state: "ready" }
  | { state: "failed"; code: string; message: string };

export type StatusReport = EngineStatus & {
  /** Where an unparseable config was moved; the engine runs on defaults until dismissed. */
  config_recovered?: string | null;
  /** Why the config cannot be read; nothing is saved until it can. */
  config_unreadable?: string | null;
  /** While `failed` with `catalog_damaged`: what the integrity check found, and the newest good
   * backup a restore would bring in (DATA-MODEL §13, ADR-0041). */
  catalog_damaged?: CatalogDamage | null;
};

/** A catalog that failed `PRAGMA quick_check` at start. */
export interface CatalogDamage {
  problems: string[];
  /** The newest backup that passes the check; `null` when there is none. */
  backup: CatalogBackupOffer | null;
}

/** A backup beside the catalog: its file name, `daily` | `migration`, and when it was taken
 * (seconds since 1970, UTC). */
export interface CatalogBackupOffer {
  file: string;
  kind: string;
  taken_at: number;
}

/** Who caused a change (ADR-0016). */
export type Origin = "user" | "agent" | "background";

export interface ChangedEvent {
  catalog_gen: number;
  jobs_gen: number;
  config_gen: number;
  origins: Origin[];
}

/**
 * The window's drag-in (UI-SPEC §0.6) — sent to the UI session only, never a path: whether files
 * are being dragged over the window, and the id of the drop waiting for an answer (`null`: none).
 * The paths are read with `dropped_paths`.
 */
export interface DropSignal {
  over: boolean;
  id: number | null;
}

export type FeedState = "connecting" | "open" | "down";

export interface FeedHandlers {
  status?(report: StatusReport): void;
  changed?(event: ChangedEvent): void;
  /** The window's drag-in changed (the UI session's stream only). */
  drop?(signal: DropSignal): void;
  /** A connection opened. `reconnect`: an earlier one existed, so events may have been missed. */
  open?(info: { reconnect: boolean }): void;
  /** The connection failed; another attempt follows after `retryInMs`. */
  down?(info: { retryInMs: number }): void;
  /** A payload that is not what the server sends — a bug on one side, reported, never thrown. */
  malformed?(info: { event: string; data: string }): void;
}

/** The slice of `EventSource` the feed uses — the browser's, or a test's fake. */
export interface EventSourceLike {
  addEventListener(type: string, listener: (event: MessageEvent<string>) => void): void;
  close(): void;
}
export type EventSourceCtor = new (url: string, init?: EventSourceInit) => EventSourceLike;

export interface FeedOptions {
  url?: string;
  EventSource?: EventSourceCtor;
  backoff?: { initialMs?: number; maxMs?: number };
}

export interface Feed {
  readonly state: FeedState;
  close(): void;
}

export const EVENTS_URL = "/v1/events";

function parse<T>(raw: string): T | null {
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null; // reported by the caller as malformed
  }
}

const isChanged = (v: unknown): v is ChangedEvent => {
  const c = v as Partial<ChangedEvent> | null;
  return !!c && [c.catalog_gen, c.jobs_gen, c.config_gen].every((g) => typeof g === "number") && Array.isArray(c.origins);
};
const isDrop = (v: unknown): v is DropSignal => {
  const d = v as Partial<DropSignal> | null;
  return !!d && typeof d.over === "boolean" && (d.id === null || typeof d.id === "number");
};
const STATES: readonly string[] = ["starting", "migrating", "ready", "failed"];

/**
 * An answered status — `get_status`' typed body, or a `status` event's payload — as the union the
 * UI switches on. The wire types `state` as a string; a state this build does not know is not a
 * status it can draw, so this answers null and the caller reports it.
 */
export function asStatus(v: unknown): StatusReport | null {
  const state = (v as { state?: unknown } | null)?.state;
  return typeof state === "string" && STATES.includes(state) ? (v as StatusReport) : null;
}

/** Subscribe to the change feed until `close()`. */
export function connectFeed(handlers: FeedHandlers, options: FeedOptions = {}): Feed {
  const url = options.url ?? EVENTS_URL;
  const Source: EventSourceCtor = options.EventSource ?? (globalThis.EventSource as unknown as EventSourceCtor);
  const initial = options.backoff?.initialMs ?? 500;
  const max = options.backoff?.maxMs ?? 15_000;

  let state: FeedState = "connecting";
  let source: EventSourceLike | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let delay = initial;
  let opened = false;
  let closed = false;

  const malformed = (event: string, data: string) => handlers.malformed?.({ event, data });

  function connect() {
    timer = null;
    if (closed) return;
    state = "connecting";
    const es = new Source(url, { withCredentials: true });
    source = es;
    es.addEventListener("open", () => {
      if (source !== es) return;
      state = "open";
      delay = initial;
      const reconnect = opened;
      opened = true;
      handlers.open?.({ reconnect });
    });
    es.addEventListener("status", (e) => {
      if (source !== es) return;
      const report = parse<unknown>(e.data);
      const status = asStatus(report);
      if (status) handlers.status?.(status);
      else malformed("status", e.data);
    });
    es.addEventListener("changed", (e) => {
      if (source !== es) return;
      const event = parse<unknown>(e.data);
      if (isChanged(event)) handlers.changed?.(event);
      else malformed("changed", e.data);
    });
    es.addEventListener("drop", (e) => {
      if (source !== es) return;
      const signal = parse<unknown>(e.data);
      if (isDrop(signal)) handlers.drop?.(signal);
      else malformed("drop", e.data);
    });
    es.addEventListener("error", () => {
      if (source !== es) return;
      // Ours to retry: the browser's own retry would ignore our backoff, and gives up on a 401.
      es.close();
      source = null;
      state = "down";
      const retryInMs = delay;
      delay = Math.min(delay * 2, max);
      handlers.down?.({ retryInMs });
      if (!closed) timer = setTimeout(connect, retryInMs);
    });
  }

  connect();
  return {
    get state() {
      return state;
    },
    close() {
      closed = true;
      if (timer) clearTimeout(timer);
      source?.close();
      source = null;
      state = "down";
    },
  };
}
