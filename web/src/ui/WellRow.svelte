<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * One row of a list inside a dialog, as a recessed well (the tag editor's tag rows): the
   * background's own colour inside a hairline, its parts on one line.
   */
  let { children, ...rest }: HTMLAttributes<HTMLDivElement> & { children: Snippet } = $props();
</script>

<div class="well" {...rest}>{@render children()}</div>

<style>
  .well {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-5) var(--space-8);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }
</style>
