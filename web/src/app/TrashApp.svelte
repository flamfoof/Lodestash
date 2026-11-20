<script lang="ts">
  import { ApiError } from "../api/client";
  import { firstPage, libraryMutations, libraryResources, nextPage, pageCount, pageFor, prevPage, type PageState } from "../data/library";
  import { useResource } from "../data/query.svelte";
  import { stableKey } from "../data/resources";
  import type { AssetSummary } from "../features/asset/model";
  import TrashScreen from "../screens/TrashScreen.svelte";
  import type { Services } from "./services.svelte";

  /**
   * The Trash on the engine (UI-SPEC §7, §19): `query_assets` with `trash` — one page, in name
   * order, with the Library's pager when there are more — `library_counts` for the libraries'
   * names, and **Restore** as `restore_assets`. Delete is the frame's (`DeleteFlow`): this asks
   * for it and the row leaves when the catalog says the asset is gone.
   */
  let { services, ondelete }: { services: Services; ondelete: (assets: readonly AssetSummary[]) => void } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts, prefs } = services;
  const reads = libraryResources(client);
  const writes = libraryMutations(client);

  const perPage = $derived(prefs.perPage);
  const resultKey = $derived(stableKey({ trash: true, limit: perPage }));
  let paging = $state.raw<PageState>(firstPage(""));
  const at = $derived(pageFor(paging, resultKey));
  const page = useResource(cache, () => reads.page({ trash: true, sort: "name", limit: perPage, cursor: at.cursors[at.index] ?? undefined }));
  const counts = useResource(cache, () => reads.counts());

  // The answer before the one asked for stands in while a page is on its way — never after a failure.
  let previous = $state.raw<typeof page.data>(undefined);
  $effect(() => {
    if (page.data) previous = page.data;
  });
  const result = $derived(page.data ?? (page.error ? undefined : previous));

  $effect(() => {
    // A cursor the engine no longer accepts, or a page emptied by a Restore: start again / step back.
    if (page.error?.code === "invalid_cursor") paging = firstPage(resultKey);
    else if (page.data && page.data.assets.length === 0 && at.index > 0) paging = prevPage(at);
  });

  const libraries = $derived(Object.fromEntries((counts.data?.libraries ?? []).map((l) => [l.id, l.name])));
  let busy = $state<number[]>([]);

  async function restore(asset: AssetSummary) {
    busy = [...busy, asset.id];
    try {
      await mutations.run(writes.restore, { asset_ids: [asset.id] });
      toasts.show(`Restored ${asset.name} — back in the library with its tags`, { tone: "success" });
    } catch (e) {
      if (e instanceof ApiError && e.policy === "inline") toasts.error(e);
      else if (!(e instanceof ApiError)) throw e;
    } finally {
      busy = busy.filter((id) => id !== asset.id);
    }
  }
</script>

<TrashScreen
  assets={result?.assets ?? []}
  {libraries}
  loading={result === undefined && page.error === null}
  failure={result === undefined ? (page.error?.message ?? null) : null}
  {busy}
  pager={{ page: at.index + 1, pages: pageCount(result?.total ?? 0, perPage), perPage, busy: page.data === undefined }}
  anchored
  onrestore={restore}
  ondelete={(asset) => ondelete([asset])}
  onretry={() => void page.refetch()}
  onpage={(dir) => (paging = dir === 1 ? nextPage(at, page.data?.next_cursor) : prevPage(at))}
  onperpage={(n) => prefs.setPerPage(n)}
/>
