<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * One side of a comparison (a member of a duplicate group, UI-SPEC §5): its picture — or its
   * type's mark where it has none — its name, and one mono line of where it is from and what it
   * weighs. The one to keep carries a gold **★ keeper** ribbon and a gold edge; the ribbon's words
   * say it, the edge only helps the eye.
   * `ribbonAttrs`, `thumbAttrs`, `nameAttrs`, `metaAttrs` reach the parts (the contract gate).
   */
  let {
    name,
    meta,
    src,
    fallback,
    keeper = false,
    ribbonAttrs = {},
    thumbAttrs = {},
    nameAttrs = {},
    metaAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    name: string;
    meta: string;
    src?: string | null;
    /** The mark drawn where there is no picture. */
    fallback: IconName;
    keeper?: boolean;
    ribbonAttrs?: Record<`data-${string}`, string | undefined>;
    thumbAttrs?: Record<`data-${string}`, string | undefined>;
    nameAttrs?: Record<`data-${string}`, string | undefined>;
    metaAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<figure class="member" class:keeper {...rest}>
  {#if keeper}<span class="ribbon" {...ribbonAttrs}>★ keeper</span>{/if}
  <div class="thumb" {...thumbAttrs}>
    {#if src}<img {src} alt="" loading="lazy" />{:else}<Icon name={fallback} size="24" />{/if}
  </div>
  <figcaption class="text">
    <div class="name" title={name} {...nameAttrs}>{name}</div>
    <div class="meta" {...metaAttrs}>{meta}</div>
  </figcaption>
</figure>

<style>
  .member {
    position: relative;
    box-sizing: content-box;
    width: var(--member-w);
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
    z-index: var(--z-raised);
    padding: var(--space-1) var(--space-7);
    background: var(--grad-gold);
    border-radius: var(--r-4);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    color: var(--ls-on-gold);
  }

  .thumb {
    display: flex;
    align-items: center;
    justify-content: center;
    height: var(--space-80);
    overflow: hidden;
    background: var(--ls-thumb);
    color: var(--ls-text-dim);
  }

  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .text {
    padding: var(--space-8) var(--space-10);
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .meta {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }
</style>
