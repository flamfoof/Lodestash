<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * One line of a `GroupCard` (a pack under its publisher, UI-SPEC §4): indented past the head's
   * mark, the name taking the room there is, then `extra` (badges, a warning, an offer), then its
   * figures in mono — `count` in a short column and `size` in a fixed one, right-aligned so they
   * read straight down the card — and last the line's own buttons (`children`), each a tab stop
   * in reading order. A list item, not a control. Lines sit edge to edge on a faint rule.
   * `attrs` reaches the line, its name, its count and its size (the contract gate marks them).
   */
  let {
    name,
    count,
    size,
    attrs = {},
    extra,
    children,
    ...rest
  }: Record<`data-${string}`, string | number | undefined> & {
    name: string;
    count?: string;
    size?: string;
    attrs?: Partial<Record<"line" | "name" | "count" | "size", string | undefined>>;
    extra?: Snippet;
    /** The line's buttons, at its end. */
    children?: Snippet;
  } = $props();
</script>

<li class="line" data-anchor={attrs.line} {...rest}>
  <span class="name" data-anchor={attrs.name}>{name}</span>
  {@render extra?.()}
  {#if count !== undefined}<span class="figure count" data-anchor={attrs.count}>{count}</span>{/if}
  {#if size !== undefined}<span class="figure size" data-anchor={attrs.size}>{size}</span>{/if}
  {@render children?.()}
</li>

<style>
  .line {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-8) var(--space-14) var(--space-8) var(--space-30);
    border-bottom: 1px solid var(--ls-surface-raised);
    font-size: var(--fs-12);
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ls-text);
  }

  .figure {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    text-align: right;
    white-space: nowrap;
  }

  .count {
    min-width: var(--line-count-w);
  }

  .size {
    width: var(--stats-size-w);
  }
</style>
