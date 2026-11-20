<script lang="ts">
  import TypeMark, { type TypeTone } from "./TypeMark.svelte";

  /**
   * One line of a breakdown by share (Stats, UI-SPEC §8.1): a name, its figures, and a bar.
   * - `type` — a media type's share of the disk: its diamond, a bold label, the size at the far
   *   end, a bar in the type's colour, and a mono line of counts under it. Static.
   * - `pack` — a pack's weight: its name, how many assets, the size in a fixed column, and a thin
   *   gold bar scaled to the heaviest pack. With `onclick` the whole line is a button.
   * The bar is decoration for the figures beside it; `share` is 0–1.
   * `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    variant,
    label,
    size,
    share,
    tone,
    count,
    meta,
    title,
    onclick,
    attrs = {},
  }: {
    variant: "type" | "pack";
    label: string;
    size: string;
    share: number;
    /** `type`: the media type's tone. */
    tone?: TypeTone;
    /** `pack`: "3 assets". */
    count?: string;
    /** `type`: the line under the bar. */
    meta?: string;
    title?: string;
    onclick?: () => void;
    attrs?: Partial<Record<"row" | "mark" | "label" | "count" | "size" | "bar" | "meta", string | undefined>>;
  } = $props();

  const pct = $derived(Math.round(Math.max(0, Math.min(1, share)) * 100));
</script>

{#snippet body()}
  <span class="line">
    {#if variant === "type" && tone}<TypeMark {tone} data-anchor={attrs.mark} />{/if}
    <span class="label" data-anchor={attrs.label}>{label}</span>
    {#if count}<span class="count" data-anchor={attrs.count}>{count}</span>{/if}
    <span class="size" data-anchor={attrs.size}>{size}</span>
  </span>
  <span class="track" aria-hidden="true" data-anchor={attrs.bar}><span class="fill {tone ?? ''}" style:width="{pct}%"></span></span>
  {#if meta}<span class="meta" data-anchor={attrs.meta}>{meta}</span>{/if}
{/snippet}

{#if onclick}
  <button type="button" class="row {variant} press" {title} {onclick} data-anchor={attrs.row}>{@render body()}</button>
{:else}
  <div class="row {variant}" {title} data-anchor={attrs.row}>{@render body()}</div>
{/if}

<style>
  .row {
    display: block;
    width: 100%;
    text-align: left;
  }

  .press {
    transition: opacity var(--dur-120) ease;
  }

  .press:hover {
    opacity: var(--op-85);
  }

  .line {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .label {
    flex: 1;
    min-width: 0;
    color: var(--ls-text);
  }

  .size,
  .count,
  .meta {
    font-family: var(--ff-mono);
  }

  .track {
    display: block;
    overflow: hidden;
    background: var(--ls-overlay);
    border-radius: var(--r-pill);
  }

  .fill {
    display: block;
    height: 100%;
    border-radius: var(--r-pill);
  }

  /* ---- a media type's share ---- */
  .type .line {
    font-size: var(--fs-12);
  }

  .type .label {
    font-weight: var(--fw-600);
  }

  .type .size {
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
  }

  .type .track {
    height: var(--space-5);
    margin: var(--space-5) 0 var(--space-3);
  }

  .meta {
    display: block;
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .model {
    background: var(--ls-type-model);
  }

  .material {
    background: var(--ls-type-material);
  }

  .sound {
    background: var(--ls-type-sound);
  }

  .image {
    background: var(--ls-type-image);
  }

  .texture {
    background: var(--ls-type-texture);
  }

  .sprite {
    background: var(--ls-type-sprite);
  }

  .font {
    background: var(--ls-type-font);
  }

  /* ---- a pack's weight ---- */
  .pack .line {
    font-size: var(--fs-11);
  }

  .pack .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pack .count {
    color: var(--ls-text-dim);
  }

  .pack .size {
    width: var(--stats-size-w);
    color: var(--ls-text-muted);
    text-align: right;
  }

  .pack .track {
    height: var(--space-4);
    margin-top: var(--space-4);
  }

  .pack .fill {
    background: var(--grad-gold-bar);
  }
</style>
