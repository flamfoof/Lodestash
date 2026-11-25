<script lang="ts">
  import type { AssetSummary } from "../features/asset/model";
  import { typeLabel, typeTone } from "../features/asset/present";
  import Pager from "../features/library/Pager.svelte";
  import { trashMeta } from "../features/trash/trash";
  import { Button, EmptyState, RecordRow, RowFrame, ScreenHead, Spinner, Text } from "../ui";

  /**
   * Trash (UI-SPEC §7; ADR-0027): where **removed** assets wait. Remove is catalog-only, so every
   * row can come back — **↩ Restore** — and its file is still on disk; **Delete file…** sends that
   * file to the Recycle Bin, always through the danger modal (the owner opens it: this screen only
   * says which asset). An asset with no file of its own — inside a package — has no Delete button:
   * the row says why in its place, in words (a tooltip alone is pointer-only), with the engine's
   * full sentence as the tooltip.
   *
   * It holds nothing: the rows are `assets` (one page of `query_assets` with `trash`), a library's
   * name comes from `libraries`, and every button is an intent. Loading, failure and empty are
   * states of the same pane, under the same head.
   */
  let {
    assets,
    libraries = {},
    loading = false,
    failure = null,
    busy = [],
    pager,
    anchored = false,
    onrestore,
    ondelete,
    onretry,
    onpage,
    onperpage,
  }: {
    /** The removed assets on this page, in the engine's order (by name). */
    assets: readonly AssetSummary[];
    /** Library names by id (`library_counts.libraries`). */
    libraries?: Readonly<Record<number, string>>;
    loading?: boolean;
    /** Why the Trash could not be listed. */
    failure?: string | null;
    /** Ids of assets a Restore or a Delete is under way for: their buttons wait. */
    busy?: readonly number[];
    /** Present when the Trash is longer than a page. */
    pager?: { page: number; pages: number; more?: boolean; perPage: number; busy: boolean };
    /** Mark the parts the contract gate measures. */
    anchored?: boolean;
    onrestore?: (asset: AssetSummary) => void;
    ondelete?: (asset: AssetSummary) => void;
    onretry?: () => void;
    onpage?: (dir: 1 | -1) => void;
    onperpage?: (perPage: number) => void;
  } = $props();

  const mark = (name: string, on = true) => (anchored && on ? name : undefined);
</script>

<section class="screen" data-screen="trash" aria-label="Trash" aria-busy={loading}>
  <ScreenHead
    title="Trash"
    subtitle="Removed from the library — files stay on disk. Restore any time, or delete the file to the Recycle Bin."
    data-anchor={mark("screen.head")}
    titleAttrs={{ "data-anchor": mark("screen.title") }}
    subtitleAttrs={{ "data-anchor": mark("screen.subtitle") }}
  />
  <div class="body">
    {#if failure}
      <EmptyState icon="nav-trash" title="The Trash could not be listed" line={failure}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    {:else if loading}
      <div class="waiting"><Spinner label="Loading the Trash" size="24" /></div>
    {:else if assets.length === 0}
      <EmptyState icon="nav-trash" title="Trash is empty." data-anchor={mark("trash.empty")} titleAttrs={{ "data-anchor": mark("trash.empty.line") }} />
    {:else}
      <RowFrame role="list" aria-label="Removed assets" data-anchor={mark("trash.list")}>
        {#each assets as asset, i (asset.id)}
          <RecordRow
            name={asset.name}
            meta={trashMeta(asset, libraries[asset.source_id])}
            tone={typeTone(asset.media_type)}
            typeLabel={typeLabel(asset.media_type)}
            data-id={asset.id}
            data-anchor={mark("trash.row", i === 0)}
            markAttrs={{ "data-anchor": mark("trash.row.type", i === 0) }}
            nameAttrs={{ "data-anchor": mark("trash.row.name", i === 0) }}
            metaAttrs={{ "data-anchor": mark("trash.row.meta", i === 0) }}
          >
            {#snippet actions()}
              <Button variant="outline-success" size="row" disabled={busy.includes(asset.id)} aria-label="Restore {asset.name}" onclick={() => onrestore?.(asset)} data-anchor={mark("trash.restore", i === 0)}>
                ↩ Restore
              </Button>
              {#if asset.delete_blocked}
                <span class="blocked" data-delete-blocked="" title={asset.delete_blocked}><Text variant="hint" data-anchor={mark("trash.nodelete", i === 0)}>inside a package — no file of its own to delete</Text></span>
              {:else}
                <Button variant="danger" size="row" disabled={busy.includes(asset.id)} aria-label="Delete file… {asset.name}" onclick={() => ondelete?.(asset)} data-anchor={mark("trash.delete", i === 0)}>
                  Delete file…
                </Button>
              {/if}
            {/snippet}
          </RecordRow>
        {/each}
      </RowFrame>
    {/if}
  </div>
  {#if pager && pager.pages > 1}
    <Pager page={pager.page} pages={pager.pages} more={pager.more} perPage={pager.perPage} busy={pager.busy} onstep={(dir) => onpage?.(dir)} onperpage={(n) => onperpage?.(n)} />
  {/if}
</section>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-16);
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }

  .blocked {
    display: flex;
    flex: none;
  }
</style>
