<script lang="ts">
  import { ApiError } from "../api/client";
  import { libraryMutations, libraryResources } from "../data/library";
  import { useResource } from "../data/query.svelte";
  import type { AssetSummary } from "../features/asset/model";
  import TagEditor from "../features/tags/TagEditor.svelte";
  import { tagKey, type TagName, type TagRow } from "../features/tags/tags";
  import type { Services } from "./services.svelte";

  /**
   * Edit tags…, on the engine (UI-SPEC §2.4a): `edit(ids)` opens the editor on those assets; each
   * add, keep or remove is one write — `tag_assets` (as the person, `manual`) or `untag_assets`
   * (every source) — with a toast that offers Undo by its op id. The editor draws the assets the
   * owner hands in (`live`: the page and the tray), so a write shows once the catalog is re-read;
   * nothing here keeps a copy of a tag. The vocabulary (`list_tags`) and the traits are read only
   * while it is open.
   */
  let { services, live }: { services: Services; live: readonly AssetSummary[] } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = libraryResources(client);
  const writes = libraryMutations(client);

  let ids = $state.raw<readonly number[]>([]);
  /** The assets as they were when it opened: what is drawn for one the page no longer holds. */
  let opened = new Map<number, AssetSummary>();
  let busy = $state(false);
  const open = $derived(ids.length > 0);

  const vocabulary = useResource(cache, () => (open ? reads.vocabulary() : null));
  const traits = useResource(cache, () => (open ? reads.traits() : null));
  const namespaces = useResource(cache, () => (open ? reads.writableNamespaces() : null));
  const targets = $derived(ids.flatMap((id) => live.find((a) => a.id === id) ?? opened.get(id) ?? []));

  export function edit(next: readonly number[]): void {
    const found = next.flatMap((id) => live.find((a) => a.id === id) ?? []);
    if (found.length === 0) return;
    opened = new Map(found.map((a) => [a.id, a]));
    ids = found.map((a) => a.id);
  }

  async function write(tag: TagName, on: boolean, asset_ids: number[]) {
    if (busy || asset_ids.length === 0) return;
    busy = true;
    try {
      const done = await mutations.run(on ? writes.tag : writes.untag, { asset_ids, namespace: tag.namespace, value: tag.value });
      const opId = done.opId;
      const named = asset_ids.length === 1 ? (targets.find((a) => a.id === asset_ids[0])?.name ?? "1 asset") : `${asset_ids.length} assets`;
      toasts.show(`${on ? "Added" : "Removed"} "${tagKey(tag)}" ${on ? "to" : "from"} ${named}`, {
        action: opId === null ? undefined : { label: "Undo", run: () => void undo(opId) },
      });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
    } finally {
      busy = false;
    }
  }

  async function undo(opId: number) {
    try {
      await mutations.undo(opId);
      toasts.show("Undone", { tone: "gold" });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
    }
  }
</script>

<TagEditor
  open={open}
  {targets}
  vocabulary={vocabulary.data?.tags ?? []}
  traits={traits.data?.traits ?? []}
  namespaces={namespaces.data ?? null}
  {busy}
  onadd={(tag, to) => void write(tag, true, to)}
  onremove={(row: TagRow) => void write(row, false, row.on)}
  onclose={() => (ids = [])}
/>
