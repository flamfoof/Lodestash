// Test doubles for the network: a fetch whose answers a test hands out one by one, and an
// EventSource a test drives. No test touches a socket.

import type { FetchLike } from "../client";
import type { EventSourceLike } from "../events";

export interface Reply {
  status?: number;
  /** A JSON body. */
  json?: unknown;
  /** A raw body (wins over `json`). */
  text?: string;
  /** Sent as `X-Lodestash-Gen`. */
  gen?: number;
  headers?: Record<string, string>;
}

export interface Sent {
  method: string;
  /** Path and query, as requested. */
  url: string;
  /** The parsed JSON body, if any. */
  body: unknown;
  init: RequestInit;
  signal: AbortSignal;
  /** Answer it (a no-op once answered). */
  reply(reply: Reply): void;
  /** Fail it as a dropped connection does. */
  fail(error?: unknown): void;
  answered: boolean;
}

function response(r: Reply): Response {
  const headers = new Headers(r.headers);
  if (r.gen !== undefined) headers.set("x-lodestash-gen", String(r.gen));
  const body = r.text ?? (r.json === undefined ? "" : JSON.stringify(r.json));
  if (r.json !== undefined && !headers.has("content-type")) headers.set("content-type", "application/json");
  const status = r.status ?? 200;
  return new Response(status === 204 || status === 304 ? null : body, { status, headers });
}

/**
 * A fetch that holds every request until the test answers it (`sent[i].reply(...)`), or answers at
 * once when `respond` returns a reply. By default an abort rejects the request as a browser does;
 * `ignoreAbort` models a server whose answer is already on the wire.
 */
export class FakeFetch {
  readonly sent: Sent[] = [];
  respond: ((req: Sent) => Reply | undefined) | null = null;
  ignoreAbort = false;

  readonly fetch: FetchLike = (url, init) =>
    new Promise<Response>((resolve, reject) => {
      const signal = init.signal ?? new AbortController().signal;
      const req: Sent = {
        method: init.method ?? "GET",
        url,
        body: typeof init.body === "string" ? JSON.parse(init.body) : undefined,
        init,
        signal,
        answered: false,
        reply: (r) => {
          if (req.answered) return;
          req.answered = true;
          resolve(response(r));
        },
        fail: (e) => {
          if (req.answered) return;
          req.answered = true;
          reject(e ?? new TypeError("Failed to fetch"));
        },
      };
      this.sent.push(req);
      signal.addEventListener("abort", () => {
        if (!this.ignoreAbort) req.fail(new DOMException("The operation was aborted.", "AbortError"));
      });
      const auto = this.respond?.(req);
      if (auto) req.reply(auto);
    });

  /** Requests to `path` (query ignored), in the order sent. */
  to(path: string): Sent[] {
    return this.sent.filter((s) => s.url.split("?")[0] === path);
  }

  /** The requests not answered yet. */
  get pending(): Sent[] {
    return this.sent.filter((s) => !s.answered);
  }
}

/** Let promise callbacks run (answers are delivered over several microtasks). */
export async function settle(rounds = 10): Promise<void> {
  for (let i = 0; i < rounds; i++) await Promise.resolve();
  await new Promise<void>((r) => setTimeout(r, 0));
}

type Listener = (event: MessageEvent<string>) => void;

export class FakeEventSource implements EventSourceLike {
  static instances: FakeEventSource[] = [];
  readonly listeners = new Map<string, Set<Listener>>();
  closed = false;

  constructor(
    readonly url: string,
    readonly init?: EventSourceInit,
  ) {
    FakeEventSource.instances.push(this);
  }

  static reset(): void {
    FakeEventSource.instances = [];
  }

  static get last(): FakeEventSource {
    const es = FakeEventSource.instances.at(-1);
    if (!es) throw new Error("no EventSource was opened");
    return es;
  }

  addEventListener(type: string, listener: Listener): void {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)!.add(listener);
  }

  close(): void {
    this.closed = true;
  }

  #dispatch(type: string, data = ""): void {
    if (this.closed) return;
    for (const l of this.listeners.get(type) ?? []) l(new MessageEvent(type, { data }));
  }

  open(): void {
    this.#dispatch("open");
  }

  emit(type: "status" | "changed" | string, payload: unknown): void {
    this.#dispatch(type, typeof payload === "string" ? payload : JSON.stringify(payload));
  }

  /** The connection failed or the server ended the stream. */
  fail(): void {
    this.#dispatch("error");
  }
}
