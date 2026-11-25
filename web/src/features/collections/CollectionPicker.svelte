<script lang="ts">
  import { Button, Chip, Dialog, Input, SectionHeading, Text } from "../../ui";
  import type { Collection } from "../asset/model";

  /**
   * Add to collection… (UI-SPEC §2.4b), as the prototype draws it (contract states `collect`,
   * `collect+refused`): every named collection as a membership chip — "+ name" to add what is
   * being collected, "✓ name" (gold) when it is in — and, under NEW COLLECTION, a field that makes
   * one and adds to it in one step.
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

  const who = $derived(count === 1 && name ? name : `${count} ${count === 1 ? "asset" : "assets"}`);
  const isIn = (id: number) => (memberOf ?? added).includes(id);
  /** The first chip that is not in yet: the one the contract measures. */
  const firstOut = $derived(collections.find((c) => !isIn(c.id))?.id ?? null);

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

<Dialog
  bind:open
  title="Add to collection"
  {who}
  description="A collection holds references — the asset stays where it is. Press one to add or take it out."
  size="ask"
  onclose={() => onclose?.()}
  panelAttrs={{ "data-collection-picker": "", "data-anchor": "collect.dialog" }}
  titleAttrs={{ "data-anchor": "collect.title" }}
>
  {#if collections.length === 0}
    <div class="chips"><Text variant="empty">No collections yet — name one below.</Text></div>
  {:else}
    <div class="chips" role="group" aria-label="Collections">
      {#each collections as collection (collection.id)}
        {@const on = isIn(collection.id)}
        <Chip
          tone="toggle"
          size="lg"
          label="{on ? '✓' : '+'} {collection.name}"
          selected={on}
          aria-disabled={busy}
          title={collection.asset_count === undefined ? undefined : `${collection.asset_count} asset${collection.asset_count === 1 ? "" : "s"}`}
          aria-label="{on ? 'Remove from' : 'Add to'} {collection.name}"
          onclick={() => !busy && (on ? onremove?.(collection.id) : onadd?.(collection.id))}
          data-anchor={collection.id === firstOut ? "collect.chip" : undefined}
        />
      {/each}
    </div>
  {/if}

  <section aria-label="New collection" class="new">
    <SectionHeading text="NEW COLLECTION" flush textAttrs={{ "data-anchor": "collect.heading" }} />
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
          size="dialog"
          fill
          bind:value={text}
          placeholder="new collection name…"
          autocomplete="off"
          aria-invalid={error ? "true" : undefined}
          aria-describedby={error ? "collection-picker-error" : undefined}
          data-autofocus=""
          data-collection-field=""
          data-anchor="collect.field"
        />
      </span>
      <Button type="submit" size="action" variant="outline-gold" disabled={busy} title={text.trim() ? undefined : "Type a name first"} data-anchor="collect.create">+ Create &amp; add</Button>
    </form>
    {#if error}<div id="collection-picker-error"><Text variant="refusal" data-anchor="collect.refusal">{error}</Text></div>{/if}
  </section>

  {#snippet footer()}
    <Button variant="secondary" size="dialog" onclick={() => ((open = false), onclose?.())} data-anchor="collect.done">Done</Button>
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-6);
    max-height: 40vh;
    margin-bottom: var(--space-16);
    overflow-y: auto;
  }

  /* Done sits 10 px under the form, or under the refusal 6 px below it (the dialog's foot keeps 16: the section gives 6 back). */
  .new {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin-bottom: calc(-1 * var(--space-6));
  }


  .create {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .field {
    display: flex;
    flex: 1;
    min-width: 0;
  }
</style>
