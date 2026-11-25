<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import MiniWave from "./MiniWave.svelte";
  import Thumb from "./Thumb.svelte";
  import TypeMark, { type TypeTone } from "./TypeMark.svelte";

  /**
   * One side of a comparison in the duplicate review (UI-SPEC §5): its 160 px picture — a sound's
   * waveform, an Unidentified asset's faded picture behind a `?` — then the type diamond and its
   * name over one mono line of where it is from. The one to keep carries a gold **★ keeper**
   * ribbon and a gold edge; the ribbon's words say it, the edge only helps the eye.
   * `ribbonAttrs`, `thumbAttrs`, `nameAttrs`, `metaAttrs` reach the parts (the contract gate).
   */
  let {
    name,
    meta,
    src,
    tone,
    sound = false,
    unknown = false,
    keeper = false,
    ribbonAttrs = {},
    thumbAttrs = {},
    nameAttrs = {},
    metaAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    name: string;
    /** `library · pack`. */
    meta: string;
    src?: string | null;
    tone: TypeTone;
    /** A sound: its waveform stands in for a picture. */
    sound?: boolean;
    /** Unidentified: the picture fades behind a `?`. */
    unknown?: boolean;
    keeper?: boolean;
    ribbonAttrs?: Record<`data-${string}`, string | undefined>;
    thumbAttrs?: Record<`data-${string}`, string | undefined>;
    nameAttrs?: Record<`data-${string}`, string | undefined>;
    metaAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<figure class="member" class:keeper {...rest}>
  {#if keeper}<span class="ribbon" {...ribbonAttrs}>★ keeper</span>{/if}
  <Thumb size="preview" src={sound ? null : src} unknown={unknown && !sound} {...thumbAttrs}>
    {#if sound}<MiniWave size="lg" {unknown} />{/if}
  </Thumb>
  <figcaption class="text">
    <div class="name"><TypeMark {tone} /><span class="cut" title={name} {...nameAttrs}>{name}</span></div>
    <div class="meta" {...metaAttrs}>{meta}</div>
  </figcaption>
</figure>

<style>
  .member {
    position: relative;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
  }

  .keeper {
    border-color: var(--ls-gold-a50);
  }

  .ribbon {
    position: absolute;
    top: var(--space-6);
    left: var(--space-6);
    z-index: var(--z-sticky);
    padding: var(--space-1) var(--space-7);
    background: var(--grad-gold);
    border-radius: var(--r-4);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    color: var(--ls-on-gold);
  }

  .text {
    padding: var(--space-8) var(--space-10);
  }

  .name {
    display: flex;
    align-items: center;
    gap: var(--space-6);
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
