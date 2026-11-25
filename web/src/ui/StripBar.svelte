<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A strip under a head that says what the panes below hold and carries their one action (the
   * pack browser's `1,318 ENTRIES IN THE ARCHIVE · …` with **▶ Extract selected**, contract state
   * `unity+pack`): the line in the section-heading type — written in capitals, not transformed —
   * and `end` at the far end, on a hairline. `lineAttrs` reaches the line (the contract gate).
   */
  let {
    line,
    end,
    lineAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & { line: string; end?: Snippet; lineAttrs?: Record<`data-${string}`, string | undefined> } = $props();
</script>

<div class="bar" {...rest}>
  <span class="line" aria-live="polite" {...lineAttrs}>{line}</span>
  {#if end}<span class="end">{@render end()}</span>{/if}
</div>

<style>
  .bar {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: var(--space-12);
    padding: var(--space-8) var(--space-20);
    border-bottom: 1px solid var(--ls-border);
  }

  .line {
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }

  .end {
    display: flex;
    margin-left: auto;
  }
</style>
