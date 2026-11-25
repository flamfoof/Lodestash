<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A folder's path as the heading of the rows under it (the pack browser's entry list, contract
   * state `unity+pack`): the section-heading type in mono — 10 px, semibold, letter-spaced, dim —
   * the path written as it is, in the list's own gutter.
   */
  let { path, ...rest }: HTMLAttributes<HTMLHeadingElement> & { path: string } = $props();
</script>

<h3 class="heading" {...rest}>{path}</h3>

<style>
  .heading {
    margin: 0;
    padding: var(--space-10) var(--space-20) var(--space-4);
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }
</style>
