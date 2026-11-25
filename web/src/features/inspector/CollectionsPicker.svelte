<script lang="ts">
  import { Chip, SectionHeading, TextLink } from "../../ui";
  import type { Collection } from "../asset/model";

  /**
   * COLLECTIONS (UI-SPEC §13.7): one toggle chip per collection — "+ name" to add the asset,
   * "✓ name" (gold) when it is in. Membership is read from the asset every time (`memberOf`); a
   * toggle reports what was asked (`ontoggle`) and waits to be told the result. **⟡ Add to
   * collection…** at the heading's end opens the dialog that can also make one (§2 item 4b).
   */
  let {
    collections,
    memberOf,
    anchored = false,
    ontoggle,
    onmore,
  }: {
    /** Open Add to collection… on the asset. */
    onmore?: () => void;
    collections: readonly Collection[];
    /** Ids of the collections the asset is in. */
    memberOf: readonly number[];
    anchored?: boolean;
    ontoggle?: (id: number, on: boolean) => void;
  } = $props();
</script>

<section aria-label="Collections">
  <div class="heading">
    <SectionHeading text="COLLECTIONS" flush />
    <TextLink tone="muted" size="10" title="Add it to a collection, or make one" onclick={() => onmore?.()} data-inspector-collect>⟡ Add to collection…</TextLink>
  </div>
  <div class="chips">
    {#each collections as collection, i (collection.id)}
      {@const on = memberOf.includes(collection.id)}
      <Chip
        tone="toggle"
        size="md"
        label="{on ? '✓' : '+'} {collection.name}"
        selected={on}
        aria-label="{on ? 'Remove from' : 'Add to'} {collection.name}"
        onclick={() => ontoggle?.(collection.id, !on)}
        data-anchor={anchored && i === 0 ? "inspector.collection" : undefined}
      />
    {/each}
  </div>
</section>

<style>
  /* The heading, and the dialog's link at its row's end. */
  .heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-8);
    margin-bottom: var(--space-6);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }
</style>
