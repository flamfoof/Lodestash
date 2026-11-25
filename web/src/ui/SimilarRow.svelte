<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import Thumb from "./Thumb.svelte";

  /**
   * One neighbour in the inspector's SIMILAR IN YOUR HOARD (UI-SPEC §13 item 8): its 26 px thumb
   * (a sound's mark where it has no picture), its name over its pack in mono, and at its end how
   * close it is — the match %, in the AI's colour, because it is the embedding's answer. A button:
   * pressing it opens that asset.
   */
  let {
    name,
    pack,
    match,
    src,
    sound = false,
    ...rest
  }: HTMLButtonAttributes & {
    name: string;
    pack: string;
    /** "91%". */
    match: string;
    src?: string | null;
    sound?: boolean;
  } = $props();
</script>

<button type="button" class="row" {...rest}>
  <Thumb size="row" src={sound ? null : src}>
    {#if sound}<Icon name="type-sound" size="12" />{/if}
  </Thumb>
  <span class="text">
    <span class="name">{name}</span>
    <span class="pack">{pack}</span>
  </span>
  <span class="match">{match}</span>
</button>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-9);
    width: 100%;
    padding: var(--space-5) var(--space-9);
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
    transition: border-color var(--dur-120) ease;
  }

  .row:hover {
    border-color: var(--ls-arcane);
  }

  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .name,
  .pack {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    font-size: var(--fs-11);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .pack {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .match {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-arcane-bright);
  }
</style>
