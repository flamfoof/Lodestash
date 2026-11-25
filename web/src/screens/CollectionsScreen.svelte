<script lang="ts">
  import type { CollectionCard as Collection } from "../api/generated";
  import { asMediaType } from "../features/asset/model";
  import { typeTone } from "../features/asset/present";
  import { Button, CollectionCard, ConfirmDialog, EmptyState, Input, ScreenHead, Spinner, Text } from "../ui";

  /**
   * Collections (UI-SPEC §6): the person's pinned loadouts, as cards — the mark, the name, how
   * many assets, up to five of its first members — with an inline **create** in the head.
   * **Browse →** opens the Library filtered to the collection; ✕ deletes it, after asking, and
   * never touches an asset. A name is renamed in place (the card's name is a button: click or F2).
   *
   * It holds only what is being typed and which collection a delete is asking about. The cards
   * are `collections` (`list_collections`, without the staging tray); every change is an intent,
   * and a refusal — a blank or taken name — comes back as a sentence shown where it was typed.
   */
  let {
    collections,
    loading = false,
    failure = null,
    creating = false,
    createError = null,
    renameErrors = {},
    oncreate,
    onrename,
    ondelete,
    onbrowse,
    onretry,
  }: {
    collections: readonly Collection[];
    loading?: boolean;
    /** Why the collections could not be listed. */
    failure?: string | null;
    /** A create is under way: the field and the button wait. */
    creating?: boolean;
    /** Why the last create was refused, in the app's words. */
    createError?: string | null;
    /** Why a collection's last rename was refused, by collection id. */
    renameErrors?: Readonly<Record<number, string>>;
    /** Create one with this name. Resolves true when it was made: the field is then cleared. */
    oncreate?: (name: string) => Promise<boolean> | boolean | void;
    onrename?: (collection: Collection, name: string) => void;
    /** The person confirmed the delete. */
    ondelete?: (collection: Collection) => void;
    onbrowse?: (collection: Collection) => void;
    onretry?: () => void;
  } = $props();

  let draft = $state("");
  let asking = $state<Collection | null>(null);

  async function create(event?: Event) {
    event?.preventDefault();
    const name = draft.trim();
    if (!name || creating) return;
    if ((await oncreate?.(name)) === true) draft = "";
  }

  const count = (n: number) => `${n} ${n === 1 ? "asset" : "assets"}`;
  const tiles = (c: Collection) => c.preview.map((m) => ({ label: m.name, tone: typeTone(asMediaType(m.media_type)), src: m.preview_url }));
</script>

<section class="screen" data-screen="collections" aria-label="Collections" aria-busy={loading}>
  <ScreenHead
    title="Collections"
    subtitle="Pinned loadouts of assets per project or theme — stash tabs for your hoard. Add from any asset's inspector."
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
  >
    {#snippet end()}
      <form class="create" onsubmit={create}>
        <div class="row">
          <div class="name">
            <Input label="New collection name" hideLabel size="head" fill placeholder="new collection name…" maxlength={80} bind:value={draft} disabled={creating} aria-invalid={createError ? "true" : undefined} aria-describedby={createError ? "collection-create-error" : undefined} data-anchor="collections.name" />
          </div>
          <Button variant="primary" size="lg" type="submit" disabled={creating || draft.trim() === ""} data-anchor="collections.create">+ Create</Button>
        </div>
        <!-- Hung under the field's row: the head's height, and the cards under it, do not move. -->
        {#if createError}<span class="why" id="collection-create-error" role="alert"><Text variant="refusal" data-anchor="collections.name.why">{createError}</Text></span>{/if}
      </form>
    {/snippet}
  </ScreenHead>
  {#if failure}
    <div class="state">
      <EmptyState icon="nav-collections" title="The collections could not be listed" line={failure}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    </div>
  {:else if loading}
    <div class="state waiting"><Spinner label="Loading collections" size="24" /></div>
  {:else if collections.length === 0}
    <div class="state">
      <EmptyState icon="nav-collections" title="No collections yet" line="Name one above, then add assets to it from any asset's inspector." />
    </div>
  {:else}
    <div class="grid" data-anchor="collections.grid">
      {#each collections as collection, i (collection.id)}
        <CollectionCard
          name={collection.name}
          count={count(collection.asset_count)}
          tiles={tiles(collection)}
          onrename={onrename ? (name) => onrename(collection, name) : undefined}
          data-collection={collection.id}
          data-anchor={i === 0 ? "collection" : i === 1 ? "collection.second" : undefined}
          markAttrs={{ "data-anchor": i === 0 ? "collection.mark" : undefined }}
          nameAttrs={{ "data-anchor": i === 0 ? "collection.name" : undefined }}
          countAttrs={{ "data-anchor": i === 0 ? "collection.count" : undefined }}
          tilesAttrs={{ "data-anchor": i === 0 ? "collection.thumbs" : undefined }}
          tileAttrs={{ "data-anchor": i === 0 ? "collection.thumb" : undefined }}
        >
          {#snippet note()}
            {#if renameErrors[collection.id]}<span role="alert"><Text variant="warning">{renameErrors[collection.id]}</Text></span>{/if}
          {/snippet}
          {#snippet actions()}
            <Button variant="gold-line" size="card-wide" aria-label="Browse {collection.name}" onclick={() => onbrowse?.(collection)} data-anchor={i === 0 ? "collection.browse" : undefined}>Browse →</Button>
            <Button variant="quiet-danger" size="card" icon="action-clear" iconSize="10" aria-label="Delete {collection.name}" title="Delete this collection — its assets are untouched" onclick={() => (asking = collection)} data-anchor={i === 0 ? "collection.delete" : undefined} />
          {/snippet}
        </CollectionCard>
      {/each}
    </div>
  {/if}
</section>

<ConfirmDialog
  open={asking !== null}
  title={asking ? `Delete »${asking.name}«?` : ""}
  message={asking ? `The collection goes; the ${count(asking.asset_count)} in it ${asking.asset_count === 1 ? "stays" : "stay"} in your library, untouched. This cannot be undone.` : ""}
  confirmLabel="Delete collection"
  destructive
  onconfirm={() => {
    const collection = asking;
    asking = null;
    if (collection) ondelete?.(collection);
  }}
  oncancel={() => (asking = null)}
/>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .create {
    position: relative;
  }

  .why {
    position: absolute;
    top: calc(100% + var(--space-3));
    right: 0;
    white-space: nowrap;
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .name {
    display: flex;
    width: var(--collection-name-w);
  }

  .grid {
    display: grid;
    flex: 1;
    grid-template-columns: repeat(auto-fill, minmax(var(--collection-min-w), 1fr));
    align-content: start;
    gap: var(--space-14);
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-16);
  }

  .state {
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
</style>
