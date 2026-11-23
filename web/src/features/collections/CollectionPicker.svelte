<script lang="ts">
  import { Button, Chip, Dialog, Input, SectionHeading, Text } from "../../ui";
  import type { Collection } from "../asset/model";

  /**
   * Add to collection… (UI-SPEC §2.4b): every named collection as a membership chip — "+ name" to
   * add what is being collected, "✓ name" (gold) when it is in — and a field that makes a new
   * collection and adds to it in one step.
   *
   * For **one asset** a chip shows its membership as the catalog has it (`memberOf`) and toggles
   * it, as the inspector's COLLECTIONS chips do (§13.7). For **a pick set** membership is not read
   * per asset: "+ name" adds the whole set (an asset already in stays in, once), and a chip turns
   * ✓ once added here (`added`), where pressing it again takes the set back out.
   *
   * It holds the name being typed and nothing else; every press reports what was asked.
   */
  let {
    open = $bindable(false),
    count,
    name,
    collections,
    memberOf,
    added = [],
    busy = false,
    error = null,
    onadd,
    onremove,
    oncreate,
    onclose,
  }: {
    open?: boolean;
    /** How many assets are being collected. */
    count: number;
    /** The asset's name, when it is one. */
    name?: string;
    collections: readonly (Collection & { asset_count?: number })[];
    /** One asset: the collections it is in. Undefined for a set. */
    memberOf?: readonly number[];
    /** A set: the collections it was added to while this was open. */
    added?: readonly number[];
    busy?: boolean;
    /** Why the name typed was refused, in the engine's words. */
    error?: string | null;
    onadd?: (id: number) => void;
    onremove?: (id: number) => void;
    oncreate?: (name: string) => void;
    onclose?: () => void;
  } = $props();

  let text = $state("");
  $effect(() => {
    if (!open) text = "";
  });

  const title = $derived(count === 1 && name ? `Add ${name} to a collection` : `Add ${count} assets to a collection`);
  const isIn = (id: number) => (memberOf ?? added).includes(id);

  /** The field is cleared by its owner's answer: `error` stays null once the create went through. */
  let asked = $state<string | null>(null);
  $effect(() => {
    if (asked !== null && !busy) {
      if (error === null) text = "";
      asked = null;
    }
  });

  function create() {
    const typed = text.trim();
    if (!typed || busy) return;
    asked = typed;
    oncreate?.(typed);
  }
</script>

<Dialog bind:open {title} size="md" onclose={() => onclose?.()} panelAttrs={{ "data-collection-picker": "" }}>
  <section aria-label="Collections" class="block">
    <SectionHeading text="COLLECTIONS" />
    {#if collections.length === 0}
      <Text variant="empty">No collections yet — name one below.</Text>
    {:else}
      <div class="chips">
        {#each collections as collection (collection.id)}
          {@const on = isIn(collection.id)}
          <Chip
            tone="toggle"
            size="md"
            label="{on ? '✓' : '+'} {collection.name}"
            selected={on}
            aria-disabled={busy}
            title={collection.asset_count === undefined ? undefined : `${collection.asset_count} asset${collection.asset_count === 1 ? "" : "s"}`}
            aria-label="{on ? 'Remove from' : 'Add to'} {collection.name}"
            onclick={() => !busy && (on ? onremove?.(collection.id) : onadd?.(collection.id))}
          />
        {/each}
      </div>
    {/if}
  </section>

  <form
    class="create"
    onsubmit={(e) => {
      e.preventDefault();
      create();
    }}
  >
    <span class="field">
      <Input
        label="New collection"
        hideLabel
        size="form"
        fill
        bind:value={text}
        placeholder="new collection name…"
        autocomplete="off"
        aria-invalid={error ? "true" : undefined}
        aria-describedby={error ? "collection-picker-error" : undefined}
        data-autofocus=""
        data-collection-field=""
      />
    </span>
    <Button type="submit" size="form" variant="primary" disabled={busy || !text.trim()}>+ Create &amp; add</Button>
  </form>
  {#if error}<div id="collection-picker-error"><Text variant="warning">{error}</Text></div>{/if}

  {#snippet footer()}
    <Button variant="secondary" onclick={() => ((open = false), onclose?.())}>Done</Button>
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .block {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
    max-height: 40vh;
    overflow-y: auto;
  }

  .create {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-top: var(--space-14);
  }

  .field {
    flex: 1;
    min-width: 0;
  }
</style>
