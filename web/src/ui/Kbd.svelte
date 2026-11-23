<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A key, as in "Space quick-looks": mono, on a small outlined cap. `cap` is the outline alone,
   * 1/6 px, as the command palette draws a command's key and its own `esc`; `dim` is the quieter
   * cap (the palette's `esc`).
   */
  let { cap = false, dim = false, children, ...rest }: HTMLAttributes<HTMLElement> & { cap?: boolean; dim?: boolean; children: Snippet } = $props();
</script>

<kbd class="kbd" class:cap class:dim {...rest}>{@render children()}</kbd>

<style>
  .kbd {
    display: inline-block;
    padding: 0 var(--space-5);
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-muted);
    background: var(--ls-overlay);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-4);
  }

  .cap {
    flex-shrink: 0;
    padding: var(--space-1) var(--space-6);
    background: none;
  }

  .dim {
    color: var(--ls-text-dim);
  }
</style>
