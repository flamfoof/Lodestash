<script lang="ts" module>
  /** One row of a comparison: its key, and one value per column (`—` where a side has none). */
  export interface CompareRow {
    key: string;
    values: readonly string[];
  }

  /** Whether the sides of a row disagree. */
  export const differs = (row: CompareRow): boolean => row.values.some((v) => v !== row.values[0]);
</script>

<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * One stat table for two or more things side by side (UI-SPEC §5's duplicate review, §13's
   * compare): a key column and a column per side. A row where the sides **differ** is gold on
   * every side; a row where they agree stays dim — the eye lands on what decides it. The rule is
   * shape as well as colour: the line under the table counts the rows that differ.
   *
   * `variant="review"` is the duplicate review's (96 px keys, the panel's surface, 12 px gutters);
   * `variant="compare"` the compare pane's (80 px keys, the sunken well, 8 px gutters).
   * `anchors` names the parts the contract gate measures: the first row (`row`), its key, the first
   * differing value and the first agreeing one.
   */
  let {
    rows,
    variant = "review",
    anchors = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    rows: readonly CompareRow[];
    variant?: "review" | "compare";
    anchors?: { row?: string; key?: string; differ?: string; same?: string };
  } = $props();

  const columns = $derived(Math.max(2, ...rows.map((r) => r.values.length)));
  const firstDiffer = $derived(rows.findIndex(differs));
  const firstSame = $derived(rows.findIndex((r) => !differs(r)));
</script>

<div class="table {variant}" role="table" style:--sides={columns} {...rest}>
  {#each rows as row, i (row.key)}
    {@const differ = differs(row)}
    <div class="row" class:ruled={i > 0} class:differ role="row" data-anchor={i === 0 ? anchors.row : undefined}>
      <span class="key" role="rowheader" data-anchor={i === 0 ? anchors.key : undefined}>{row.key}</span>
      {#each row.values as value, c (c)}
        <span
          class="value"
          role="cell"
          title={value}
          data-anchor={c === 0 ? (i === firstDiffer ? anchors.differ : i === firstSame ? anchors.same : undefined) : undefined}>{value}</span
        >
      {/each}
    </div>
  {/each}
</div>

<style>
  .table {
    overflow: hidden;
    border: 1px solid var(--ls-border);
  }

  .review {
    --keys: var(--legend-w);
    --gutter: var(--space-12);
    background: var(--ls-surface);
    border-radius: var(--r-8);
  }

  .compare {
    --keys: var(--compare-key-w);
    --gutter: var(--space-8);
    background: var(--ls-bg);
    border-radius: var(--r-7);
  }

  .row {
    display: grid;
    grid-template-columns: var(--keys) repeat(var(--sides), minmax(0, 1fr));
    gap: var(--gutter);
    border-top: 1px solid transparent;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
  }

  .review .row {
    padding: var(--space-6) var(--space-12);
  }

  .compare .row {
    padding: var(--space-5) var(--space-10);
  }

  .ruled {
    border-top-color: var(--ls-border);
  }

  .key {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ls-text-dim);
  }

  .value {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ls-text-dim);
  }

  .differ .value {
    color: var(--ls-gold);
  }
</style>
