<script lang="ts">
  import { ApiError } from "../api/client";
  import { libraryMutations, libraryResources } from "../data/library";
  import { useResource } from "../data/query.svelte";
  import type { AssetSummary } from "../features/asset/model";
  import CollectionPicker from "../features/collections/CollectionPicker.svelte";
  import type { Services } from "./services.svelte";

  /**
   * Add to collection…, on the engine (UI-SPEC §2.4b): `collect(ids)` opens the picker on those
   * assets. A chip is `collection_add` / `collection_remove` with every asset named; the field is
   * `create_collection`, then `collection_add` into what it made. For one asset its membership is
   * the catalog's (`asset_detail.collection_ids`, re-read after each write); for a set the picker
   * remembers what it added while open. A name the engine refuses (blank, taken, too long) is said
   * under the field, in the engine's words — nothing here decides what a valid name is.
   */
  let { services, live }: { services: Services; live: readonly AssetSummary[] } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = libraryResources(client);
  const writes = libraryMutations(client);
  /** A taken name is a `conflict`, a toast by policy: here it has a field to be said under. */
  const NAMED = { inline: ["conflict"] } as const;

  let ids = $state.raw<readonly number[]>([]);
  let name = $state<string | undefined>(undefined);
  let added = $state.raw<readonly number[]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);
  const open = $derived(ids.length > 0);

  const collections = useResource(cache, () => (open ? reads.collections() : null));
  const detail = useResource(cache, () => (ids.length === 1 ? reads.detail(ids[0]) : null));
  const memberOf = $derived(ids.length === 1 ? (detail.data?.id === ids[0] ? detail.data.collection_ids : []) : undefined);

  export function collect(next: readonly number[]): void {
    if (next.length === 0) return;
    name = next.length === 1 ? live.find((a) => a.id === next[0])?.name : undefined;
    added = [];
    error = null;
    ids = [...next];
  }

  const what = () => (ids.length === 1 ? (name ?? "1 asset") : `${ids.length} assets`);
  const nameOf = (id: number) => collections.data?.find((c) => c.id === id)?.name ?? "the collection";

  /** Run a write; a refusal with no field beside it is said as a toast. */
  async function attempt<T>(work: () => Promise<T>): Promise<T | null> {
    busy = true;
    try {
      return await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      return null;
    } finally {
      busy = false;
    }
  }

  async function add(collection_id: number) {
    const done = await attempt(() => mutations.run(writes.collect, { collection_id, asset_ids: [...ids] }));
    if (!done) return;
    added = [...added, collection_id];
    const already = ids.length - done.data.changed;
    toasts.show(`Added ${what()} to ${nameOf(collection_id)}${ids.length > 1 && already > 0 ? ` (${already} already in)` : ""}`);
  }

  async function remove(collection_id: number) {
    const done = await attempt(() => mutations.run(writes.uncollect, { collection_id, asset_ids: [...ids] }));
    if (!done) return;
    added = added.filter((id) => id !== collection_id);
    toasts.show(`Removed ${what()} from ${nameOf(collection_id)}`, { tone: "muted" });
  }

  async function create(typed: string) {
    busy = true;
    try {
      const made = await mutations.run(writes.createCollection, { name: typed }, NAMED);
      error = null;
      busy = false;
      const done = await attempt(() => mutations.run(writes.collect, { collection_id: made.data.id, asset_ids: [...ids] }));
      if (!done) return;
      added = [...added, made.data.id];
      toasts.show(`⟡ Created "${made.data.name}" and added ${what()}`);
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      error = e.policy === "inline" || NAMED.inline.includes(e.code as "conflict") ? e.message : null;
    } finally {
      busy = false;
    }
  }
</script>

<CollectionPicker
  {open}
  count={ids.length}
  {name}
  collections={collections.data ?? []}
  {memberOf}
  {added}
  {busy}
  {error}
  onadd={(id) => void add(id)}
  onremove={(id) => void remove(id)}
  oncreate={(typed) => void create(typed)}
  onclose={() => (ids = [])}
/>
