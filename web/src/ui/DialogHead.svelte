<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import IconButton from "./IconButton.svelte";

  /**
   * The head of a dialog that draws its own (a `bare` Dialog — the Connect wizard, UI-SPEC §17):
   * the gold diamond, the title in the display face, a mono `note` beside it ("step 1 / 2 · pick
   * folder"), and the close button at the far end. The title is a heading with `titleId`, so the
   * dialog can be labelled by it. `markAttrs`, `titleAttrs`, `noteAttrs`, `closeAttrs` reach the
   * parts (the contract gate marks them).
   */
  let {
    title,
    titleId,
    note,
    onclose,
    markAttrs = {},
    titleAttrs = {},
    noteAttrs = {},
    closeAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    title: string;
    titleId?: string;
    note?: string;
    onclose?: () => void;
    markAttrs?: Record<`data-${string}`, string | undefined>;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    noteAttrs?: Record<`data-${string}`, string | undefined>;
    closeAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<header class="head" {...rest}>
  <i class="mark" aria-hidden="true" {...markAttrs}></i>
  <h2 class="title" id={titleId} {...titleAttrs}>{title}</h2>
  {#if note}<span class="note" {...noteAttrs}>{note}</span>{/if}
  {#if onclose}<span class="close"><IconButton icon="action-clear" label="Close" onclick={onclose} {...closeAttrs} /></span>{/if}
</header>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    margin-bottom: var(--space-4);
  }

  .mark {
    flex: none;
    width: var(--space-10);
    height: var(--space-10);
    border-radius: var(--r-2);
    background: var(--ls-gold);
    transform: rotate(45deg);
  }

  .title {
    margin: 0;
    font-family: var(--ff-display);
    font-size: var(--fs-17);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-0_5);
    color: var(--ls-text);
  }

  .note {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .close {
    display: flex;
    margin-left: auto;
  }
</style>
