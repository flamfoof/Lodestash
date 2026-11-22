#!/usr/bin/env node
// gen-api-types.mjs — web/src/api/generated.ts from the protocol's schema export (v2 spec §5, plan
// P6 Task 6.6). The UI's types are derived from the operation catalog, never written by hand, so a
// renamed field is a type error in the client instead of an `undefined` on screen.
//
//   node scripts/gen-api-types.mjs [--schema <file>] [--out <file>] [--check]
//
// **Input** — what `schemars` emits (JSON Schema 2020-12) wrapped in one document:
//
//   { "$defs": { Name: schema, … },                       // optional, shared definitions
//     "operations": [ { "name", "method", "path", "audience", "effect", "summary", "bytes",
//                       "input": schema, "output": schema,
//                       "result"?: schema }, … ] }                   // or an object keyed by name
//
// Each operation's `input`/`output` is a root schema as schemars writes it — `title` names the
// type, its own `$defs` hold what it refers to; they are merged with the document's (the same name
// twice must be the same schema). `input_schema`/`output_schema` are read as aliases. A document
// with no `operations` yields its `$defs` alone. `result` — on a job operation whose finished
// job's `JobStatus.result` is typed — becomes that operation's `result` in `Operations` and
// `OpResult<N>`; an operation without one has no `result` there (`OpResult` is `unknown`).
//
// **Mapped:** `$ref` to `#/$defs/…` (or `#/definitions/…`), `type` (one or a list), `const`,
// `enum`, `oneOf`/`anyOf` (union), `allOf` (intersection), `properties` + `required`,
// `additionalProperties` (false closes the object, a schema is an index signature),
// `patternProperties` (an index signature — wider than the pattern), `items`, `prefixItems`
// (tuples), `true`/`{}` (unknown), `false` (never), `description` (JSDoc). Validation-only keywords
// (`format`, `minimum`, `pattern`, `minItems`, `default`, …) narrow values, not shapes, and are
// ignored. An operation whose answer is a file (`bytes: true`) answers a `Blob`.
//
// **Refused** (exit 1, naming the schema path): `not`, `if`/`then`/`else`, `dependentSchemas`,
// `$dynamicRef`/`$recursiveRef`, and any `$ref` that is not a local definition — TypeScript cannot
// say them, and a silently wider type would hide the drift this generator exists to catch.
//
// **Source today:** the app does not export `protocol.schema.json` yet (plan P3 Task 3.6). Until it
// does, the default input is a fixture dumped from the catalog as of 1ae66c8; once the export
// exists at SCHEMA below, `--check` fails until the file is regenerated from it.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
/** Where the protocol crate's export is expected (plan P3 Task 3.6). */
export const SCHEMA = path.join(ROOT, "crates", "lodestash-protocol", "protocol.schema.json");
/** The catalog as of 1ae66c8, in the export's format — used while SCHEMA does not exist. */
export const FIXTURE = path.join(ROOT, "scripts", "fixtures", "api", "catalog-1ae66c8.schema.json");
export const OUT = path.join(ROOT, "web", "src", "api", "generated.ts");

const ANNOTATIONS = new Set([
  "$schema", "$id", "$comment", "$anchor", "title", "description", "default", "examples", "deprecated",
  "readOnly", "writeOnly", "format", "minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum",
  "multipleOf", "minLength", "maxLength", "pattern", "minItems", "maxItems", "uniqueItems", "contains",
  "minContains", "maxContains", "minProperties", "maxProperties", "required", "dependentRequired",
  "propertyNames", "contentEncoding", "contentMediaType", "contentSchema", "unevaluatedProperties",
  "unevaluatedItems", "$defs", "definitions",
]);
const REFUSED = ["not", "if", "then", "else", "dependentSchemas", "$dynamicRef", "$recursiveRef", "$dynamicAnchor"];
const STRUCTURAL = ["$ref", "type", "const", "enum", "oneOf", "anyOf", "allOf", "properties", "additionalProperties", "patternProperties", "items", "prefixItems"];

class SchemaError extends Error {}

const fail = (where, why) => {
  throw new SchemaError(`${where}: ${why}`);
};

const IDENT = /^[A-Za-z_$][\w$]*$/;
/** A definition's name as a TypeScript identifier. */
export function typeName(name) {
  const id = String(name).replace(/[^\w$]/g, "_");
  return /^\d/.test(id) ? `_${id}` : id;
}
const pascal = (snake) => snake.replace(/(^|_)([a-z0-9])/g, (_, __, c) => c.toUpperCase());
const literal = (v) => JSON.stringify(v);
const key = (k) => (IDENT.test(k) ? k : JSON.stringify(k));

function doc(schema, indent) {
  const text = typeof schema === "object" && schema && typeof schema.description === "string" ? schema.description.trim() : "";
  if (!text) return "";
  const lines = text.replace(/\*\//g, "*\\/").split(/\r?\n/);
  if (lines.length === 1) return `${indent}/** ${lines[0]} */\n`;
  return `${indent}/**\n${lines.map((l) => `${indent} *${l ? ` ${l}` : ""}`).join("\n")}\n${indent} */\n`;
}

/** The operators `|` and `&` that sit outside every bracket and string of `e`. */
function topLevel(e) {
  const ops = new Set();
  let depth = 0;
  let quote = false;
  for (let i = 0; i < e.length; i++) {
    const c = e[i];
    if (!quote && e.startsWith("/*", i)) {
      const end = e.indexOf("*/", i + 2);
      i = end < 0 ? e.length : end + 1;
    } else if (quote) {
      if (c === "\\") i++;
      else if (c === '"') quote = false;
    } else if (c === '"') quote = true;
    else if ("{[(<".includes(c)) depth++;
    else if ("}])>".includes(c)) depth--;
    else if (depth === 0 && (c === "|" || c === "&")) ops.add(c);
  }
  return ops;
}
const wrap = (p, when) => ([...topLevel(p)].some((o) => when.includes(o)) ? `(${p})` : p);
const union = (parts) => {
  const seen = [...new Set(parts)];
  if (seen.includes("unknown")) return "unknown";
  const kept = seen.filter((p) => p !== "never");
  return kept.length === 0 ? "never" : kept.join(" | ");
};
const intersection = (parts) => {
  const kept = [...new Set(parts)].filter((p) => p !== "unknown");
  if (kept.length === 0) return "unknown";
  if (kept.length === 1) return kept[0];
  return kept.map((p) => wrap(p, "|")).join(" & ");
};

/** The type expression for `schema`, found at JSON-pointer-ish `where`. */
function expr(schema, where, indent, refs) {
  if (schema === true) return "unknown";
  if (schema === false) return "never";
  if (typeof schema !== "object" || schema === null || Array.isArray(schema)) fail(where, "a schema is an object or a boolean");
  for (const k of REFUSED) if (k in schema) fail(where, `\`${k}\` cannot be said in TypeScript`);
  for (const k of Object.keys(schema)) {
    if (!ANNOTATIONS.has(k) && !STRUCTURAL.includes(k)) fail(where, `unknown keyword \`${k}\``);
  }

  const parts = [];
  if ("$ref" in schema) {
    const m = /^#\/(\$defs|definitions)\/(.+)$/.exec(schema.$ref);
    if (!m) fail(where, `only local definitions can be referred to, not ${schema.$ref}`);
    const name = decodeURIComponent(m[2].replace(/~1/g, "/").replace(/~0/g, "~"));
    if (!refs.has(name)) fail(where, `${schema.$ref} is not defined`);
    parts.push(typeName(name));
  }
  if ("const" in schema) parts.push(literal(schema.const));
  if ("enum" in schema) {
    if (!Array.isArray(schema.enum)) fail(where, "`enum` is a list");
    parts.push(union(schema.enum.map(literal)));
  }
  for (const k of ["oneOf", "anyOf"]) {
    if (k in schema) parts.push(union(schema[k].map((s, i) => expr(s, `${where}/${k}/${i}`, indent, refs))));
  }
  if ("allOf" in schema) parts.push(intersection(schema.allOf.map((s, i) => expr(s, `${where}/allOf/${i}`, indent, refs))));

  // A `const` or `enum` names its values; a `type` beside it (schemars writes both) adds nothing.
  const shaped = !("const" in schema || "enum" in schema) && ["type", "properties", "additionalProperties", "patternProperties", "items", "prefixItems"].some((k) => k in schema);
  if (shaped) {
    let types = schema.type === undefined ? [] : Array.isArray(schema.type) ? schema.type : [schema.type];
    if (types.length === 0) {
      if ("properties" in schema || "additionalProperties" in schema || "patternProperties" in schema) types = ["object"];
      else if ("items" in schema || "prefixItems" in schema) types = ["array"];
    }
    parts.push(union(types.map((t) => typeOf(t, schema, where, indent, refs))));
  }
  return parts.length === 0 ? "unknown" : intersection(parts);
}

function typeOf(t, schema, where, indent, refs) {
  switch (t) {
    case "string":
      return "string";
    case "integer":
    case "number":
      return "number";
    case "boolean":
      return "boolean";
    case "null":
      return "null";
    case "array":
      return arrayOf(schema, where, indent, refs);
    case "object":
      return objectOf(schema, where, indent, refs);
    default:
      return fail(where, `unknown type ${literal(t)}`);
  }
}

function arrayOf(schema, where, indent, refs) {
  const item = (s, w) => wrap(expr(s, w, indent, refs), "|&");
  if (Array.isArray(schema.prefixItems)) {
    const fixed = schema.prefixItems.map((s, i) => expr(s, `${where}/prefixItems/${i}`, indent, refs));
    if (schema.items === false) return `[${fixed.join(", ")}]`;
    const rest = schema.items === undefined ? "unknown" : item(schema.items, `${where}/items`);
    return `[${[...fixed, `...${rest}[]`].join(", ")}]`;
  }
  if (Array.isArray(schema.items)) fail(`${where}/items`, "a list of item schemas is draft-07; 2020-12 says prefixItems");
  return schema.items === undefined ? "unknown[]" : `${item(schema.items, `${where}/items`)}[]`;
}

function objectOf(schema, where, indent, refs) {
  const props = schema.properties ?? {};
  const required = new Set(schema.required ?? []);
  const inner = `${indent}  `;
  const lines = Object.entries(props).map(([name, s]) => {
    const type = expr(s, `${where}/properties/${name}`, inner, refs);
    return `${doc(s, inner)}${inner}${key(name)}${required.has(name) ? "" : "?"}: ${type};`;
  });
  const extra = [];
  if (schema.additionalProperties !== undefined && schema.additionalProperties !== false) {
    extra.push(expr(schema.additionalProperties, `${where}/additionalProperties`, inner, refs));
  }
  for (const [pattern, s] of Object.entries(schema.patternProperties ?? {})) {
    extra.push(expr(s, `${where}/patternProperties/${pattern}`, inner, refs));
  }
  const body = lines.length ? `{\n${lines.join("\n")}\n${indent}}` : null;
  if (!extra.length) return body ?? (schema.additionalProperties === false ? "Record<string, never>" : "Record<string, unknown>");
  const map = `Record<string, ${union(extra)}>`;
  return body ? `${body} & ${map}` : map;
}

/** Is this schema a plain object type — one an `interface` can declare? */
const isInterface = (s) =>
  typeof s === "object" && s !== null && (s.type === "object" || (s.type === undefined && "properties" in s)) &&
  !STRUCTURAL.some((k) => k !== "type" && k !== "properties" && k in s && !(k === "additionalProperties" && s[k] === false));

function declare(name, schema, refs) {
  const where = `#/$defs/${name}`;
  const id = typeName(name);
  if (isInterface(schema)) {
    const body = objectOf(schema, where, "", refs);
    if (body.startsWith("{")) return `${doc(schema, "")}export interface ${id} ${body}\n`;
  }
  return `${doc(schema, "")}export type ${id} = ${expr(schema, where, "", refs)};\n`;
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** What a schema says beyond its annotations — is it anything but "any value"? */
const constrains = (s) => s === false || (typeof s === "object" && s !== null && [...STRUCTURAL, ...REFUSED].some((k) => k in s));

/** The text of generated.ts for `document` (`source` is named in the header). */
export function generate(document, { source, note } = {}) {
  const defs = new Map();
  const define = (name, schema, from) => {
    if (defs.has(name) && !same(defs.get(name), schema)) fail(from, `two different schemas are both called ${name}`);
    defs.set(name, schema);
  };
  const absorb = (schema, from) => {
    if (typeof schema !== "object" || schema === null) return;
    for (const bag of ["$defs", "definitions"]) {
      for (const [n, s] of Object.entries(schema[bag] ?? {})) define(n, s, `${from}/${bag}/${n}`);
    }
  };
  absorb(document, "#");

  const rawOps = document.operations ?? [];
  const ops = Array.isArray(rawOps) ? rawOps : Object.entries(rawOps).map(([name, op]) => ({ name, ...op }));
  const roots = []; // [opName, "input"|"output", type expression source]
  const strip = (s) => {
    if (typeof s !== "object" || s === null) return s;
    const { $schema: _s, $defs: _d, definitions: _f, title: _t, ...rest } = s;
    return rest;
  };
  // A root's name: its title, unless that title is already a different definition.
  const rootType = (op, side, schema) => {
    const from = `#/operations/${op.name}/${side}`;
    if (schema === undefined || !constrains(schema)) return null;
    absorb(schema, from);
    const body = strip(schema);
    const title = typeof schema.title === "string" ? schema.title : null;
    const suffix = { input: "Input", output: "Output", result: "Result" }[side];
    const name = title && (!defs.has(title) || same(defs.get(title), body)) ? title : `${pascal(op.name)}${suffix}`;
    define(name, body, from);
    return name;
  };
  for (const op of ops) {
    if (typeof op.name !== "string" || !/^[a-z][a-z0-9_]*$/.test(op.name)) fail("#/operations", `an operation needs a snake_case name, not ${literal(op.name)}`);
    const input = rootType(op, "input", op.input ?? op.input_schema);
    const output = op.bytes ? "Blob" : rootType(op, "output", op.output ?? op.output_schema);
    const result = op.result === undefined ? null : rootType(op, "result", op.result);
    roots.push({ op, input, output, result });
  }

  const names = [...defs.keys()].sort();
  const ids = new Map();
  for (const n of names) {
    const id = typeName(n);
    if (ids.has(id) && ids.get(id) !== n) fail(`#/$defs/${n}`, `its identifier ${id} is also ${ids.get(id)}'s`);
    ids.set(id, n);
  }
  const refs = new Set(names);

  let out = `// Generated by scripts/gen-api-types.mjs from ${source ?? "a schema"} — do not edit.\n`;
  if (note) out += `// ${note}\n`;
  out += "\n";
  for (const n of names) out += `${declare(n, defs.get(n), refs)}\n`;

  out += "/** Every operation's input and answer, by name. */\nexport interface Operations {\n";
  for (const { op, input, output, result } of roots) {
    const ref = (n) => (n === null ? "unknown" : n === "Blob" ? "Blob" : typeName(n));
    const typed = result === null ? "" : `; result: ${ref(result)}`;
    out += `${doc({ description: op.summary }, "  ")}  ${op.name}: { input: ${input === null ? "Record<string, never>" : ref(input)}; output: ${ref(output)}${typed} };\n`;
  }
  out += "}\n\nexport type OperationName = keyof Operations;\n";
  out += "export type OpInput<N extends OperationName> = Operations[N][\"input\"];\n";
  out += "export type OpOutput<N extends OperationName> = Operations[N][\"output\"];\n";
  out += "/** A job operation's `JobStatus.result` once done, where the catalog types it; `unknown` otherwise. */\n";
  out += "export type OpResult<N extends OperationName> = Operations[N] extends { result: infer R } ? R : unknown;\n\n";
  out += `export interface OperationSpec {
  method: "GET" | "POST" | "PUT" | "DELETE";
  /** The path template; \`{field}\` is filled from the input field of that name, and a trailing \`?k=v\` is a fixed query. */
  path: string;
  audience: "agent" | "engine" | "ui";
  effect: "read" | "write" | "job" | "gated";
  /** The answer is a file's bytes, not JSON. */
  bytes: boolean;
}

/** Where and how each operation is called — the catalog's \`OPERATIONS\`, as data. */
export const OPERATIONS = {\n`;
  for (const { op } of roots) {
    const spec = {
      method: String(op.method ?? "").toUpperCase(),
      path: op.path,
      audience: String(op.audience ?? "").toLowerCase(),
      effect: String(op.effect ?? "").toLowerCase(),
      bytes: Boolean(op.bytes),
    };
    if (!["GET", "POST", "PUT", "DELETE"].includes(spec.method)) fail(`#/operations/${op.name}`, `unknown method ${literal(op.method)}`);
    if (typeof spec.path !== "string" || !spec.path.startsWith("/")) fail(`#/operations/${op.name}`, "the path must start with /");
    out += `  ${op.name}: { method: ${literal(spec.method)}, path: ${literal(spec.path)}, audience: ${literal(spec.audience)}, effect: ${literal(spec.effect)}, bytes: ${spec.bytes} },\n`;
  }
  out += "} as const satisfies Record<OperationName, OperationSpec>;\n";
  return out;
}

function arg(name) {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : undefined;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const given = arg("--schema");
  const schemaFile = path.resolve(given ?? (fs.existsSync(SCHEMA) ? SCHEMA : FIXTURE));
  const out = path.resolve(arg("--out") ?? OUT);
  const rel = (p) => path.relative(ROOT, p).replace(/\\/g, "/");
  const note =
    schemaFile === FIXTURE ? "A fixture: the app does not export protocol.schema.json yet (plan P3 Task 3.6)." : undefined;
  let text;
  try {
    text = generate(JSON.parse(fs.readFileSync(schemaFile, "utf8")), { source: rel(schemaFile), note });
  } catch (e) {
    if (!(e instanceof SchemaError) && !(e instanceof SyntaxError)) throw e;
    console.error(`gen-api-types: ${rel(schemaFile)}: ${e.message}`);
    process.exit(1);
  }
  if (process.argv.includes("--check")) {
    const current = fs.existsSync(out) ? fs.readFileSync(out, "utf8").replace(/\r\n/g, "\n") : "";
    if (current !== text) {
      console.error(`stale: ${rel(out)} — run node scripts/gen-api-types.mjs`);
      process.exit(1);
    }
    console.log(`gen-api-types: ${rel(out)} matches ${rel(schemaFile)}.`);
  } else {
    fs.mkdirSync(path.dirname(out), { recursive: true });
    fs.writeFileSync(out, text);
    console.log(`wrote ${rel(out)} from ${rel(schemaFile)}`);
  }
}
