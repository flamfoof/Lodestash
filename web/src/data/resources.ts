// Resource specs for catalog operations: a key derived from the operation and its input, and a
// loader that calls it. Screens declare their resources with these (plan P6 Task 6.8 onward).

import type { Client } from "../api/client";
import type { OperationName, OpInput, OpOutput } from "../api/generated";
import type { ResourceSpec, Tag } from "./query.svelte";

/** JSON with object keys sorted at every level, so equal inputs make equal keys. */
export function stableKey(value: unknown): string {
  return JSON.stringify(value, (_key, v: unknown) =>
    v && typeof v === "object" && !Array.isArray(v)
      ? Object.fromEntries(Object.entries(v as Record<string, unknown>).filter(([, x]) => x !== undefined).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : v,
  );
}

/** The resource "operation `name` with `input`", invalidated by `tags`. */
export function opResource<N extends OperationName>(client: Client, name: N, input: OpInput<N>, tags: readonly Tag[]): ResourceSpec<OpOutput<N>> {
  return {
    key: `${name} ${stableKey(input)}`,
    tags,
    load: (signal) => client.call(name, input, { signal }),
  };
}
