<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A raised panel over a stage that has nothing to show (Quick Look, for an asset whose file
   * cannot be reached — contract state `quicklook+unreachable`): the stage is hatched
   * (`--grad-hatch`, the card's plate at the stage's size), and the panel in its middle states
   * the fact — a red ✕ and a Cinzel title — then holds whatever leads back. Shape and words, not
   * colour alone. `panelAttrs` and `titleAttrs` reach the parts (the contract gate marks them).
   */
  let {
    title,
    panelAttrs = {},
    titleAttrs = {},
    children,
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    title: string;
    panelAttrs?: Record<`data-${string}`, string | undefined>;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    children: Snippet;
  } = $props();
</script>

<div class="stage" {...rest}>
  <div class="panel" {...panelAttrs}>
    <div class="head"><span class="x" aria-hidden="true">✕</span><span class="title" {...titleAttrs}>{title}</span></div>
    {@render children()}
  </div>
</div>

<style>
  .stage {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-26);
    background: var(--grad-hatch);
    overflow-y: auto;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-10);
    width: 100%;
    max-height: 100%;
    padding: var(--space-16) var(--space-18);
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-10);
    box-shadow: var(--shadow-8-24-a45);
    overflow-y: auto;
    text-align: left;
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .x {
    font-size: var(--fs-16);
    color: var(--ls-danger);
  }

  .title {
    font-family: var(--ff-display);
    font-size: var(--fs-15);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-0_5);
    color: var(--ls-text);
  }
</style>
