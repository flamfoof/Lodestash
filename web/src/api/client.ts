// The one door to the app's /v1 API (spec §9.1–§9.2; plan P6 Task 6.6). Nothing outside
// `web/src/api` calls `fetch` or opens an `EventSource` — `scripts/design/check-imports.mjs` fails
// the build if anything does.
//
// - **Every call takes an `AbortSignal`.** It is a required option, so a caller cannot forget it:
//   the resource cache aborts what a newer request supersedes (review U7).
// - **Every failure is an `ApiError`** — the envelope `{error:{code,message,detail}}` the server
//   answers (ENGINE-API §4), and the failures that never reach it: no answer at all (`network`), an
//   answer that is not the envelope (`http`), a body that is not JSON (`decode`), a call the caller
//   aborted (`aborted`). Nothing else is thrown from here.
// - **One error policy.** `policyFor` is the only place a code is mapped to how the UI presents it:
//   a toast (transient), inline beside the form that sent it, or the blocking engine screen.
// - **Every read says the generation it reflects** (`X-Lodestash-Gen`, spec §4.3); the cache uses
//   it so an older answer never overwrites a newer one.
// - Cookies ride along (`credentials: "same-origin"`): the UI is the session cookie's caller.

import { OPERATIONS, type OperationName, type OperationSpec, type OpInput, type OpOutput } from "./generated";
import { toRequest, WireError, type Method } from "./wire";

/** How the UI presents a failure (spec §9.2 rule 5). `none` is a call the caller itself aborted. */
export type ErrorPolicy = "toast" | "inline" | "blocking" | "none";

/**
 * Where a failure came from: the server's envelope, an HTTP answer that is not one, no answer, an
 * answer that is not JSON, the caller's own abort, or an input refused before it was sent (`client`).
 */
export type ErrorKind = "envelope" | "http" | "network" | "decode" | "aborted" | "client";

export class ApiError extends Error {
  override readonly name = "ApiError";

  constructor(
    /** The envelope's stable code; `network`, `aborted`, `http_<status>` or `internal` otherwise. */
    readonly code: string,
    message: string,
    /** The HTTP status; 0 when no answer arrived. */
    readonly status: number,
    readonly kind: ErrorKind,
    /** The envelope's `detail` — `""` when the server sent none, `null` when there was no envelope. */
    readonly detail: unknown = null,
  ) {
    super(message);
  }

  /** How this failure is presented. */
  get policy(): ErrorPolicy {
    return policyFor(this);
  }
}

/** A form's input was refused: say so next to the field, not in a toast. */
const INLINE = new Set(["invalid", "invalid_argument", "invalid_request", "invalid_cursor", "path_traversal", "forbidden_destination"]);
/**
 * Nothing will work until this changes: the session is gone, the app was reached by a wrong
 * address, or the engine has no catalog to serve. The engine status screen shows it.
 */
const BLOCKING = new Set(["unauthorized", "misdirected_request", "forbidden_origin", "unavailable", "network"]);

/** The one map from a failure to its presentation (spec §9.2 rule 5). */
export function policyFor(e: Pick<ApiError, "code" | "kind">): ErrorPolicy {
  if (e.kind === "aborted") return "none";
  if (BLOCKING.has(e.code)) return "blocking";
  if (INLINE.has(e.code)) return "inline";
  return "toast";
}

/** A successful answer: the body, and the catalog generation it reflects (null when not a read). */
export interface Answer<T> {
  data: T;
  gen: number | null;
  status: number;
}

export interface CallOptions {
  /** Required: the cache aborts a request a newer one supersedes. */
  signal: AbortSignal;
}

export interface RequestOptions extends CallOptions {
  /** Encoded as `wire.ts` encodes a query. */
  query?: Readonly<Record<string, unknown>>;
  /** Sent as JSON. */
  body?: unknown;
  /** The answer is a file's bytes (a `Blob`), not JSON. */
  bytes?: boolean;
}

export interface Client {
  /** One HTTP request to `path` (under `/v1`). */
  request<T>(method: Method, path: string, options: RequestOptions): Promise<Answer<T>>;
  /** A catalog operation by name, with its generated input and answer types. */
  call<N extends OperationName>(name: N, input: OpInput<N>, options: CallOptions): Promise<Answer<OpOutput<N>>>;
  /**
   * A catalog operation by a name the generated table may not have yet — the seam for operations
   * declared after `generated.ts` was last written (`createClient({ operations })`). Untyped.
   */
  callByName(name: string, input: Readonly<Record<string, unknown>>, options: CallOptions): Promise<Answer<unknown>>;
}

export type FetchLike = (input: string, init: RequestInit) => Promise<Response>;

export interface ClientOptions {
  /** Defaults to the global `fetch`, read at call time. */
  fetch?: FetchLike;
  /** Prefix for every path (tests, a dev proxy). Default: same origin. */
  base?: string;
  /** Operations beyond the generated table, by name; a generated one of the same name wins. */
  operations?: Readonly<Record<string, OperationSpec>>;
}

/**
 * The header a read carries when the change feed caused it (`markFeed`): the window keeping up
 * with the catalog, not the person using the app — the app's backlog lane hurries only while
 * nobody is (ENGINE-API §1, KANBAN R10).
 */
export const CAUSE_HEADER = "x-lodestash-cause";

const feedSignals = new WeakSet<AbortSignal>();

/** Mark a request's signal: the request is a refetch the change feed caused (`CAUSE_HEADER`). */
export function markFeed(signal: AbortSignal): void {
  feedSignals.add(signal);
}

/** The header every read answer carries: the catalog generation it reflects. */
export const GEN_HEADER = "x-lodestash-gen";

function readGen(res: Response): number | null {
  const raw = res.headers.get(GEN_HEADER);
  if (raw === null || raw.trim() === "") return null;
  const n = Number(raw);
  return Number.isSafeInteger(n) && n >= 0 ? n : null;
}

const aborted = () => new ApiError("aborted", "The request was cancelled.", 0, "aborted");

/** Put an input on the wire, or refuse it as the server would — before anything is sent. */
function onWire<T>(what: string, build: () => T): T {
  try {
    return build();
  } catch (e) {
    if (!(e instanceof WireError)) throw e;
    throw new ApiError("invalid_argument", `${what}: ${e.message}`, 0, "client", { field: e.field });
  }
}

/** The server's envelope, if `text` is one. */
function envelopeOf(text: string, status: number): ApiError | null {
  let body: unknown;
  try {
    body = JSON.parse(text);
  } catch {
    return null; // not JSON: the caller reports the answer as `http`, from its status
  }
  const error = (body as { error?: unknown } | null)?.error as { code?: unknown; message?: unknown; detail?: unknown } | undefined;
  if (!error || typeof error.code !== "string" || typeof error.message !== "string") return null;
  return new ApiError(error.code, error.message, status, "envelope", error.detail ?? "");
}

export function createClient(options: ClientOptions = {}): Client {
  const base = options.base ?? "";
  const send: FetchLike = options.fetch ?? ((input, init) => globalThis.fetch(input, init));
  const table: Readonly<Record<string, OperationSpec>> = { ...options.operations, ...OPERATIONS };

  async function request<T>(method: Method, path: string, opts: RequestOptions): Promise<Answer<T>> {
    const { signal } = opts;
    if (signal.aborted) throw aborted();
    const target = opts.query ? onWire("request", () => toRequest("GET", path, opts.query ?? {})).target : path;
    const headers: Record<string, string> = { accept: opts.bytes ? "*/*" : "application/json" };
    if (feedSignals.has(signal)) headers[CAUSE_HEADER] = "feed";
    const init: RequestInit = { method, credentials: "same-origin", signal, headers };
    if (opts.body !== undefined) {
      headers["content-type"] = "application/json";
      init.body = JSON.stringify(opts.body);
    }

    let res: Response;
    try {
      res = await send(base + target, init);
    } catch (cause) {
      if (signal.aborted) throw aborted();
      throw new ApiError("network", `The app did not answer (${cause instanceof Error ? cause.message : String(cause)}).`, 0, "network");
    }

    try {
      if (!res.ok) {
        const text = await res.text();
        throw (
          envelopeOf(text, res.status) ??
          new ApiError(res.status >= 500 ? "internal" : `http_${res.status}`, `The app answered ${res.status}${res.statusText ? ` ${res.statusText}` : ""}.`, res.status, "http")
        );
      }
      const gen = readGen(res);
      if (opts.bytes) return { data: (await res.blob()) as T, gen, status: res.status };
      const text = await res.text();
      if (text.trim() === "") return { data: undefined as T, gen, status: res.status };
      try {
        return { data: JSON.parse(text) as T, gen, status: res.status };
      } catch (parseError) {
        throw new ApiError("internal", `The app's answer is not JSON (${(parseError as Error).message}).`, res.status, "decode");
      }
    } catch (e) {
      if (e instanceof ApiError) throw e;
      // Reading the body failed: aborted while it streamed, or the connection dropped.
      if (signal.aborted) throw aborted();
      throw new ApiError("network", `The app's answer was cut off (${e instanceof Error ? e.message : String(e)}).`, res.status, "network");
    }
  }

  async function callByName(name: string, input: Readonly<Record<string, unknown>>, opts: CallOptions): Promise<Answer<unknown>> {
    const spec = table[name];
    if (!spec) throw new ApiError("not_found", `The app has no operation called ${name}.`, 0, "client");
    const wire = onWire(name, () => toRequest(spec.method, spec.path, input));
    return request(spec.method, wire.target, { signal: opts.signal, body: wire.body, bytes: spec.bytes });
  }

  return {
    request,
    callByName,
    call: <N extends OperationName>(name: N, input: OpInput<N>, opts: CallOptions) =>
      callByName(name, input as unknown as Readonly<Record<string, unknown>>, opts) as Promise<Answer<OpOutput<N>>>,
  };
}

/** The app's client: same origin, the global `fetch`. */
export const api: Client = createClient();
