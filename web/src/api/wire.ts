// From an operation's input to the request that performs it — the same rule the protocol crate
// writes down ("From input to request", `crates/lodestash-protocol/src/{lib,wire}.rs`), so the UI
// and the MCP forwarder put a given input on the wire identically.
//
// - Each `{field}` of the path is taken out of the input and written into its one segment,
//   percent-encoded; a missing one, or one that would leave its segment (`""`, `.`, `..`), is
//   refused before anything is sent.
// - GET and DELETE send the rest as the query: keys sorted, an array as one pair per element, null
//   and the empty array absent, anything nested refused. POST and PUT send it as a JSON object.
// - Null is absent.

export type Method = "GET" | "POST" | "PUT" | "DELETE";
export type QueryScalar = string | number | boolean;
export type QueryValue = QueryScalar | readonly QueryScalar[] | null | undefined;

/** Why an input cannot be put on the wire; the client turns it into an `invalid_argument`. */
export class WireError extends Error {
  constructor(
    message: string,
    readonly field: string,
  ) {
    super(message);
    this.name = "WireError";
  }
}

/** Percent-encode everything but RFC 3986's unreserved characters (as `wire.rs` does). */
export function percentEncode(s: string): string {
  let out = "";
  for (const b of new TextEncoder().encode(s)) {
    const c = String.fromCharCode(b);
    out += /[A-Za-z0-9\-._~]/.test(c) ? c : `%${b.toString(16).toUpperCase().padStart(2, "0")}`;
  }
  return out;
}

const isScalar = (v: unknown): v is QueryScalar => typeof v === "string" || typeof v === "number" || typeof v === "boolean";

/** The query string for `fields` (no leading `?`). */
export function encodeQuery(fields: Readonly<Record<string, unknown>>): string {
  const pairs: string[] = [];
  for (const key of Object.keys(fields).sort()) {
    const value = fields[key];
    if (value === null || value === undefined) continue;
    for (const item of Array.isArray(value) ? value : [value]) {
      if (!isScalar(item)) throw new WireError(`${key}: a query carries strings, numbers, booleans and lists of them`, key);
      if (typeof item === "number" && !Number.isFinite(item)) throw new WireError(`${key}: ${item} is not a number the app can read`, key);
      pairs.push(`${percentEncode(key)}=${percentEncode(String(item))}`);
    }
  }
  return pairs.join("&");
}

/**
 * Fill `template`'s `{field}` segments from `input`. Returns the path (with the template's fixed
 * query, if any) and the fields left over.
 */
export function bindPath(template: string, input: Readonly<Record<string, unknown>>): { path: string; rest: Record<string, unknown> } {
  const rest: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(input)) if (v !== null && v !== undefined) rest[k] = v;
  const [route, fixed] = template.split("?", 2) as [string, string | undefined];
  const segments = route.split("/").map((segment) => {
    const m = /^\{(.+)\}$/.exec(segment);
    if (!m) return segment;
    const field = m[1];
    const value = rest[field];
    delete rest[field];
    if (value === undefined) throw new WireError(`${field} is required`, field);
    if (typeof value === "number" && Number.isInteger(value)) return String(value);
    if (typeof value === "string") {
      if (value === "" || value === "." || value === "..") throw new WireError(`${field} must name something: it is empty, \`.\` or \`..\``, field);
      return percentEncode(value);
    }
    throw new WireError(`${field} must be an integer or a string`, field);
  });
  if (fixed !== undefined) {
    // The fixed query selects the operation; the input cannot override it.
    for (const pair of fixed.split("&")) delete rest[pair.split("=", 1)[0]];
  }
  return { path: segments.join("/") + (fixed !== undefined ? `?${fixed}` : ""), rest };
}

/** The request target and body for an operation declared at `method` `template`. */
export function toRequest(method: Method, template: string, input: Readonly<Record<string, unknown>>): { target: string; body?: Record<string, unknown> } {
  const { path, rest } = bindPath(template, input);
  if (method === "POST" || method === "PUT") return { target: path, body: rest };
  const query = encodeQuery(rest);
  if (!query) return { target: path };
  return { target: `${path}${path.includes("?") ? "&" : "?"}${query}` };
}
