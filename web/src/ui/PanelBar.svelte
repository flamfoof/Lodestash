<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * The bar across the top of a side panel that is not an asset's (the compare pane, UI-SPEC §13):
   * a capitals label, a mono count beside it, and `end` at the far end (✕) — on a hairline.
   * `labelAttrs`, `countAttrs` reach the parts (the contract gate marks them).
   */
  let {
    label,
    count,
    end,
    labelAttrs = {},
    countAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    label: string;
    count?: string;
    end?: Snippet;
    labelAttrs?: Record<`data-${string}`, string | undefined>;
    countAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<div class="bar" {...rest}>
  <h2 class="label" {...labelAttrs}>{label}</h2>
  {#if count}<span class="count" aria-live="polite"><span {...countAttrs}>{count}</span></span>{/if}
  {#if end}<span class="end">{@render end()}</span>{/if}
</div>

<style>
  .bar {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-12) var(--space-14);
    border-bottom: 1px solid var(--ls-border);
  }

  .label {
    margin: 0;
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1_2);
    color: var(--ls-text-dim);
  }

  .count {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-muted);
  }

  .end {
    display: flex;
    margin-left: auto;
  }
</style>
