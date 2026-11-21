<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * The stat block (DESIGN-GUIDELINES §7): key/value rows in tabular mono, each on a dashed
   * hairline — the key dim on the left, the value on the right. A description list, so a screen
   * reader pairs each value with its key. `anchors` marks the first row for the contract gate.
   * `sm` is a dialog's detail rows (the Connect wizard's Editor / Render pipeline / Bridge): 11 px,
   * with a 12 px gap that keeps a long value off its key.
   */
  let {
    rows,
    size = "md",
    anchors = {},
    ...rest
  }: HTMLAttributes<HTMLDListElement> & {
    rows: readonly (readonly [key: string, value: string])[];
    size?: "md" | "sm";
    anchors?: { row?: string; key?: string; value?: string };
  } = $props();
</script>

<dl class="stats {size}" {...rest}>
  {#each rows as [key, value], i (key)}
    <div class="row" data-anchor={i === 0 ? anchors.row : undefined}>
      <dt data-anchor={i === 0 ? anchors.key : undefined}>{key}</dt>
      <dd data-anchor={i === 0 ? anchors.value : undefined}>{value}</dd>
    </div>
  {/each}
</dl>

<style>
  .stats {
    margin: 0;
    font-family: var(--ff-mono);
    font-size: var(--fs-12);
    user-select: text;
  }

  .row {
    display: flex;
    justify-content: space-between;
    padding: var(--space-4) 0;
    border-bottom: 1px dashed var(--ls-border);
  }

  .sm {
    font-size: var(--fs-11);
  }

  .sm .row {
    gap: var(--space-12);
  }

  .sm dt {
    white-space: nowrap;
  }

  dt {
    color: var(--ls-text-dim);
  }

  dd {
    margin: 0;
    font-weight: var(--fw-500);
    text-align: right;
  }
</style>
