<script lang="ts">
  import { ApiError } from "../api/client";
  import type { CollectionCard } from "../api/generated";
  import { libraryResources } from "../data/library";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import CollectionsScreen from "../screens/CollectionsScreen.svelte";
  import type { Services } from "./services.svelte";

  /**
   * Collections on the engine (UI-SPEC §6, §19): `list_collections` (the staging tray left out),
   * and `create_collection` / `rename_collection` / `delete_collection`. A create is undoable —
   * its toast offers Undo by the op id the write answered. A name the engine refuses (blank,
   * taken, too long: `invalid`, `conflict`) is shown where it was typed, in the engine's words;
   * nothing here decides what a valid name is.
   */
  let { services, onbrowse }: { services: Services; onbrowse: (collection: CollectionCard) => void } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = libraryResources(client);
  const catalog = ["catalog"] as const;
  const writes = {
    create: opMutation(client, "create_collection", catalog),
    rename: opMutation(client, "rename_collection", catalog),
    remove: opMutation(client, "delete_collection", catalog),
  };

  const collections = useResource(cache, () => reads.collections());
  let creating = $state(false);
  let createError = $state<string | null>(null);
  let renameErrors = $state<Record<number, string>>({});

  /** A taken name is a `conflict`, a toast by policy: here it has a field to be said under, once. */
  const NAMED = { inline: ["conflict"] } as const;
  /** What a refused name says — null for a failure that is not about the name (the sink has it). */
  const refusal = (e: unknown): string | null => (e instanceof ApiError && (e.policy === "inline" || NAMED.inline.includes(e.code as "conflict")) ? e.message : null);

  async function create(name: string): Promise<boolean> {
    creating = true;
    try {
      const done = await mutations.run(writes.create, { name }, NAMED);
      createError = null;
      const opId = done.opId;
      toasts.show(`⟡ Created collection "${done.data.name}"`, { action: opId === null ? undefined : { label: "Undo", run: () => void undo(opId, done.data.name) } });
      return true;
    } catch (e) {
      const why = refusal(e);
      if (why === null && !(e instanceof ApiError)) throw e;
      createError = why;
      return false;
    } finally {
      creating = false;
    }
  }

  async function undo(opId: number, name: string) {
    try {
      await mutations.undo(opId);
      toasts.show(`Undone — "${name}" was not created`, { tone: "muted" });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
    }
  }

  async function rename(collection: CollectionCard, name: string) {
    const { [collection.id]: _cleared, ...rest } = renameErrors;
    renameErrors = rest;
    try {
      await mutations.run(writes.rename, { collection_id: collection.id, name }, NAMED);
      toasts.show(`Renamed "${collection.name}" to "${name}"`);
    } catch (e) {
      const why = refusal(e);
      if (why === null && !(e instanceof ApiError)) throw e;
      if (why !== null) renameErrors = { ...renameErrors, [collection.id]: why };
    }
  }

  async function remove(collection: CollectionCard) {
    try {
      await mutations.run(writes.remove, { collection_id: collection.id });
      toasts.show(`Deleted "${collection.name}" — assets untouched`);
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
    }
  }
</script>

<CollectionsScreen
  collections={collections.data ?? []}
  loading={collections.data === undefined && collections.error === null}
  failure={collections.data === undefined ? (collections.error?.message ?? null) : null}
  {creating}
  {createError}
  {renameErrors}
  oncreate={create}
  onrename={rename}
  ondelete={remove}
  {onbrowse}
  onretry={() => void collections.refetch()}
/>
