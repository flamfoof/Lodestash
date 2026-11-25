<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import IconButton from "./IconButton.svelte";
  import MiniWave from "./MiniWave.svelte";
  import Thumb from "./Thumb.svelte";
  import TypeMark, { type TypeTone } from "./TypeMark.svelte";

  /**
   * One pick at the head of its column in the compare pane (UI-SPEC §13): a 96 px preview — a
   * sound's mark, an Unidentified asset's faded picture behind a `?` — with its own ✕ that takes
   * it out of the comparison, then the type diamond and name over `library · pack` in mono.
   * `thumbAttrs`, `nameAttrs`, `metaAttrs` reach the parts (the contract gate marks them).
   */
  let {
    name,
    meta,
    src,
    tone,
    sound = false,
    unknown = false,
    onunpick,
    thumbAttrs = {},
    nameAttrs = {},
    metaAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    name: string;
    meta: string;
    src?: string | null;
    tone: TypeTone;
    sound?: boolean;
    unknown?: boolean;
    onunpick?: () => void;
    thumbAttrs?: Record<`data-${string}`, string | undefined>;
    nameAttrs?: Record<`data-${string}`, string | undefined>;
    metaAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<div class="pick" {...rest}>
  <Thumb size="pick" src={sound ? null : src} unknown={unknown && !sound} {...thumbAttrs}>
    {#if sound}<MiniWave {unknown} />{/if}
    {#if onunpick}
      <span class="out"><IconButton variant="pick" icon="action-clear" iconSize="11" label="Take {name} out of the comparison" onclick={() => onunpick?.()} /></span>
    {/if}
  </Thumb>
  <div class="name"><TypeMark {tone} /><span class="cut" title={name} {...nameAttrs}>{name}</span></div>
  <div class="meta"><span {...metaAttrs}>{meta}</span></div>
</div>

<style>
  .pick {
    min-width: 0;
  }

  .out {
    position: absolute;
    top: var(--space-6);
    right: var(--space-6);
    z-index: var(--z-sticky);
    display: flex;
  }

  .name {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    margin-top: var(--space-6);
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .cut,
  .meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }
</style>
