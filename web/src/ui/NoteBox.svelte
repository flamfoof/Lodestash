<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * What an action will do, said under it in a recessed box (the pack browser's note under
   * **⇢ Add to project**, contract states `unity+pack+model`, `+nopreview`): 11 px on the pane
   * fill inside a hairline, a `<strong>` in it bright (the count), and under the sentence each
   * `caveat` on a line of its own in amber — what the action cannot promise.
   * `caveatAttrs` reaches the first caveat (the contract gate marks it).
   */
  let {
    caveats = [],
    caveatAttrs = {},
    children,
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    caveats?: readonly string[];
    caveatAttrs?: Record<`data-${string}`, string | undefined>;
    children: Snippet;
  } = $props();
</script>

<div class="note" {...rest}>
  {@render children()}
  {#each caveats as caveat, i (caveat)}<span class="caveat" {...i === 0 ? caveatAttrs : {}}>{caveat}</span>{/each}
</div>

<style>
  .note {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    padding: var(--space-10) var(--space-13);
    background: var(--ls-pane);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }

  .note :global(strong) {
    color: var(--ls-text);
  }

  .caveat {
    color: var(--ls-warning);
  }
</style>
