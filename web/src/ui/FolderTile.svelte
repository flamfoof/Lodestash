<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";

  /**
   * A folder to open, as the Folders view lays out the folders of the one it is in
   * (DESIGN-GUIDELINES §7 "Browse views"): the folder glyph, its name, and how many assets are at
   * or under it, in mono. A button — pressing it opens the folder.
   */
  let { name, count, ...rest }: HTMLButtonAttributes & { name: string; count: number | string } = $props();
</script>

<button type="button" class="tile" title={name} {...rest}>
  <Icon name="folder" size="16" />
  <span class="name">{name}</span>
  <span class="count">{count}</span>
</button>

<style>
  .tile {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    min-width: 0;
    padding: var(--space-8) var(--space-12);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    color: var(--ls-text);
    font-size: var(--fs-12);
    text-align: left;
    transition: border-color var(--dur-120) ease;
  }

  .tile:hover {
    border-color: var(--ls-gold);
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }
</style>
