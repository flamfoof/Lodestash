// SEAM — answers the catalog does not type yet.
//
// Three things the Library draws come from operations whose output the operation catalog still
// declares as free JSON (`unknown` in `api/generated.ts`), so there is no generated shape to hold
// them to. Until the engine types them, they are read here and nowhere else: each reader takes the
// two or three fields the UI draws, checks them, and answers nothing for a row it does not
// recognise. When an operation gains a typed output, its reader is deleted and the generated type
// used directly. The list is an API gap (plan P6 Task 6.8 "As built"):
//
// - `list_collections` — the inspector's COLLECTIONS chips need `{id, name}` (and must leave out
//   the staging tray, which this operation lists as a collection).
// - `list_tags` — the ⚑ popover's TRAIT group needs every tag with its count, most used first.
//   `library_counts` has no tag facet, and `list_traits` is only the person's own vocabulary.
// - `get_status` — the engine's status (the feed's `status` event carries the same body).

import type { Answer, Client } from "../api/client";
import type { StatusReport } from "../api/events";
import type { Collection } from "../features/asset/model";
import type { TraitCount } from "../features/filters/filters";
import type { ResourceSpec } from "./query.svelte";

const rows = (data: unknown, field: string): Record<string, unknown>[] => {
  const list = (data as Record<string, unknown> | null)?.[field];
  return Array.isArray(list) ? list.filter((r): r is Record<string, unknown> => r !== null && typeof r === "object") : [];
};

/** `list_collections`' named collections — not the staging tray. */
export function collectionsOf(data: unknown): Collection[] {
  return rows(data, "collections").flatMap((r) => (typeof r.id === "number" && typeof r.name === "string" && r.is_staging !== true ? [{ id: r.id, name: r.name }] : []));
}

/** `list_tags`' vocabulary as the ⚑ popover offers it; the operation answers most used first. */
export function tagCountsOf(data: unknown): TraitCount[] {
  return rows(data, "tags").flatMap((r) => (typeof r.value === "string" && typeof r.count === "number" && r.count > 0 ? [{ name: r.value, count: r.count }] : []));
}

/** `get_status`' body, when it is one. */
export function statusOf(data: unknown): StatusReport | null {
  return typeof (data as { state?: unknown } | null)?.state === "string" ? (data as StatusReport) : null;
}

const mapped = <T>(load: Promise<Answer<unknown>>, read: (data: unknown) => T): Promise<Answer<T>> => load.then((a) => ({ ...a, data: read(a.data) }));

export function untypedResources(client: Client) {
  return {
    collections: (): ResourceSpec<Collection[]> => ({
      key: "list_collections {}",
      tags: ["catalog"],
      load: (signal) => mapped(client.call("list_collections", {}, { signal }), collectionsOf),
    }),
    /** The largest vocabulary the popover will offer; it has its own search field. */
    tagCounts: (limit = 500): ResourceSpec<TraitCount[]> => ({
      key: `list_tags {"limit":${limit}}`,
      tags: ["catalog"],
      load: (signal) => mapped(client.call("list_tags", { limit }, { signal }), tagCountsOf),
    }),
  };
}
