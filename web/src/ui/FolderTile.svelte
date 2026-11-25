<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";

  /**
   * A folder to open, as the Folders view lays out the folders of the one it is in
   * (DESIGN-GUIDELINES §7 "Browse views"; contract state `library+folders`): the gold folder
   * mark, its name over what it holds in mono ("3 assets"), and a chevron at the end. A button —
   * pressing it opens the folder. `anchors` marks the contract's anchors on the name and the line.
   */
  let {
    name,
    meta,
    anchors,
    ...rest
  }: HTMLButtonAttributes & { name: string; meta: string; anchors?: { name?: string; meta?: string } } = $props();
</script>

<button type="button" class="tile" title={name} {...rest}>
  <span class="mark"><Icon name="folder" size="20" /></span>
  <span class="words">
    <span class="name" data-anchor={anchors?.name}>{name}</span>
    <span class="meta" data-anchor={anchors?.meta}>{meta}</span>
  </span>
  <span class="go" aria-hidden="true">›</span>
</button>

<style>
  .tile {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    min-width: 0;
    padding: var(--space-10) var(--space-12);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    color: var(--ls-text);
    text-align: left;
    transition:
      border-color var(--dur-120) ease,
      background var(--dur-120) ease;
  }

  .tile:hover {
    border-color: var(--ls-gold);
    background: var(--ls-surface-raised);
  }

  .mark {
    display: flex;
    flex: none;
    color: var(--ls-gold);
  }

  .words {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .name {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .go {
    color: var(--ls-text-dim);
  }
</style>
