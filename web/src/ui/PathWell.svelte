<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * A path stated in full, under its label (the unreachable panel's DECLARED PATH): mono, in a
   * recessed well, broken anywhere so it is never cut — with its one action (`action`: Copy path)
   * at the well's end. `pathAttrs` reaches the path (the contract gate marks it).
   */
  let { label, path, pathAttrs = {}, action }: { label: string; path: string; pathAttrs?: Record<`data-${string}`, string | undefined>; action?: Snippet } = $props();
</script>

<div>
  <div class="label">{label}</div>
  <div class="well">
    <span class="path" {...pathAttrs}>{path}</span>
    {@render action?.()}
  </div>
</div>

<style>
  .label {
    margin-bottom: var(--space-4);
    font-size: var(--fs-9);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }

  .well {
    display: flex;
    align-items: flex-start;
    gap: var(--space-8);
    padding: var(--space-7) var(--space-11);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .path {
    flex: 1;
    min-width: 0;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text);
    word-break: break-all;
    user-select: text;
  }
</style>
