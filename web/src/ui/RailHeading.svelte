<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A group heading in the rail ("STATUS", "LIBRARIES"): 10 px, letter-spaced, dim. Written in
   * capitals as the prototype writes it (not transformed). `inset="tree"` is the heading of a
   * tree that has its own padding (the Folders view's "FOLDERS").
   */
  let { text, id, inset = "rail", ...rest }: HTMLAttributes<HTMLHeadingElement> & { text: string; inset?: "rail" | "tree" } = $props();
</script>

<h2 class="heading" class:tree={inset === "tree"} {id} {...rest}>{text}</h2>

<style>
  .heading {
    margin: 0;
    padding: 0 var(--space-14) var(--space-6);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1_2);
    color: var(--ls-text-dim);
  }

  .tree {
    padding: var(--space-2) var(--space-8) var(--space-8);
  }
</style>
