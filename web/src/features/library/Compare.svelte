<script lang="ts" module>
  /** The compare pane's width for `n` picks (UI-SPEC §13): 460 px for two, 120 px more per pick past two. */
  export const compareWidth = (n: number): number => 460 + 120 * Math.max(0, n - 2);
</script>

<script lang="ts">
  import { Button, CompareTable, differs, IconButton, PanelBar, PickCard, SidePanel, Text } from "../../ui";
  import { compareRows, whereLine, type Side } from "../asset/compare";
  import { typeTone, userStatus } from "../asset/present";

  /**
   * Compare (UI-SPEC §13): two to four picks side by side in the inspector's column — a preview
   * per pick (its ✕ takes it out), one stat table with a column each, gold where any differ, and
   * a **Keep** under each column: Keep left / Keep right for two, Keep this for more. Keep keeps
   * that pick and asks to Remove the others (`onkeep` — its owner sends the `trash` intent, through
   * confirm-before-Trash, with Undo).
   *
   * Composition and layout only; every look is a primitive's. It holds nothing: the picks are its
   * owner's, each with its library's name once `asset_detail` has answered.
   */
  let {
    picks,
    onclose,
    onunpick,
    onkeep,
  }: {
    picks: readonly Side[];
    /** ✕ in the bar: clear the picks. */
    onclose?: () => void;
    /** A pick's own ✕. */
    onunpick?: (id: number) => void;
    /** Keep this one; the others go to the Trash. */
    onkeep?: (id: number) => void;
  } = $props();

  const rows = $derived(compareRows(picks));
  const differing = $derived(rows.filter(differs).length);
  const n = $derived(picks.length);
  const keepLabel = (i: number) => (n === 2 ? ["Keep left", "Keep right"][i] : "Keep this");
</script>

{#snippet close()}
  <IconButton variant="media" icon="action-clear" label="Clear the picks" onclick={() => onclose?.()} data-anchor="compare.close" />
{/snippet}

<SidePanel label="Compare" data-anchor="compare">
  <PanelBar
    label="COMPARE"
    count="{n} picked · {differing} {differing === 1 ? 'row differs' : 'rows differ'}"
    end={close}
    labelAttrs={{ "data-anchor": "compare.heading" }}
    countAttrs={{ "data-anchor": "compare.count" }}
  />
  <div class="body" style:--picks={n}>
    <div class="columns">
      <div></div>
      {#each picks as side, i (side.asset.id)}
        {@const a = side.asset}
        <PickCard
          name={a.name}
          meta={whereLine(side)}
          src={a.preview_url}
          tone={typeTone(a.media_type)}
          sound={a.media_type === "audio"}
          unknown={userStatus(a.status) === "unidentified"}
          onunpick={() => onunpick?.(a.id)}
          data-pick={a.id}
          thumbAttrs={{ "data-anchor": i === 0 ? "compare.thumb" : undefined }}
          nameAttrs={{ "data-anchor": i === 0 ? "compare.name" : undefined }}
          metaAttrs={{ "data-anchor": i === 0 ? "compare.pack" : undefined }}
        />
      {/each}
    </div>
    <CompareTable {rows} variant="compare" data-anchor="compare.table" anchors={{ row: "compare.row", key: "compare.key", differ: "compare.differ", same: "compare.same" }} />
    <div class="line"><Text variant="note">{differing ? "Gold rows differ; rows that agree stay dim." : "Every row agrees."}</Text></div>
    <div class="columns keeps">
      <div></div>
      {#each picks as side, i (side.asset.id)}
        <Button variant="outline-gold" size="block-xs" title="Keep {side.asset.name}; Remove the other picks to the Trash" onclick={() => onkeep?.(side.asset.id)} data-anchor={i === 0 ? "compare.keep" : undefined}>
          {keepLabel(i)}
        </Button>
      {/each}
    </div>
    <div class="line">
      <Text variant="note" data-anchor="compare.keep.line">Keep removes the other {n === 2 ? "one" : n - 1} from the library — to the Trash, catalog-only. Files stay on disk.</Text>
    </div>
  </div>
</SidePanel>

<style>
  /* Layout only. */
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-10);
    padding: var(--space-12) var(--space-14);
  }

  .columns {
    display: grid;
    grid-template-columns: var(--compare-key-w) repeat(var(--picks), minmax(0, 1fr));
    gap: var(--space-8);
  }

  .keeps {
    padding-top: var(--space-10);
    border-top: 1px solid var(--ls-border);
  }

  /* A flex box, so the line's own 10 px sets its height (not the panel's 13 px strut). */
  .line {
    display: flex;
  }
</style>
