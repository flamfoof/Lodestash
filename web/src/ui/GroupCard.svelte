<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * A group of lines under a raised head (Packages, UI-SPEC §4: a publisher and its packs): a
   * hairline card whose head band holds a mark in gold, the group's name and a dim mono count,
   * over its `GroupLine`s. A `<section>` named by its title; the lines are a list.
   *
   * The mark is the icon ladder's 16 rung in a slot of its own (DESIGN-GUIDELINES §5).
   * `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    title,
    count,
    icon,
    attrs = {},
    children,
  }: {
    title: string;
    /** What the group holds, as said beside its name ("3 assets"). */
    count: string;
    icon: IconName;
    attrs?: Partial<Record<"card" | "head" | "mark" | "title" | "count", string | undefined>>;
    children: Snippet;
  } = $props();
</script>

<section class="group" aria-label={title} data-anchor={attrs.card}>
  <div class="head" data-anchor={attrs.head}>
    <span class="mark" data-anchor={attrs.mark}><Icon name={icon} size="16" /></span>
    <h3 class="title" data-anchor={attrs.title}>{title}</h3>
    <span class="count" data-anchor={attrs.count}>{count}</span>
  </div>
  <ul class="lines">
    {@render children()}
  </ul>
</section>

<style>
  .group {
    flex: none;
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-10);
    overflow: hidden;
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-9) var(--space-14);
    background: var(--ls-surface-raised);
    border-bottom: 1px solid var(--ls-border);
  }

  .mark {
    display: flex;
    color: var(--ls-gold);
  }

  .title {
    margin: 0;
    font-size: var(--fs-13);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .count {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .lines {
    display: flex;
    margin: 0;
    padding: 0;
    list-style: none;
    flex-direction: column;
  }
</style>
