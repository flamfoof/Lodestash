<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * One thing a waiting request would change, as the approval prompt draws it (UI-SPEC §11.6b,
   * KANBAN R9; contract state `approval`): a recessed well — the background's own colour inside a
   * hairline — headed by its name (12 px, semibold) and a mono line of what it is (10 px, dim);
   * then the caller's chips (`children`); then, when the request writes a caption, **Description**
   * with the stored one struck through → the new one; then a dim closing line (`foot`: the tags of
   * other sources it leaves). `metaTone="warning"` says the line is a problem (no longer there).
   *
   * `attrs` reach the parts the design contract measures.
   */
  let {
    title,
    meta = "",
    metaTone = "dim",
    caption = null,
    foot = null,
    notes = [],
    attrs = {},
    children,
    ...rest
  }: {
    title: string;
    meta?: string;
    metaTone?: "dim" | "warning";
    /** The caption it would write over the stored one (`before` null: none stored). */
    caption?: { before?: string | null; after: string } | null;
    /** A closing line. */
    foot?: string | null;
    /** Lines under the chips (a review's reasons). */
    notes?: readonly string[];
    attrs?: Partial<Record<"well" | "title" | "meta" | "caption" | "foot", string>>;
    children?: Snippet;
    [key: `data-${string}`]: string | undefined;
  } = $props();
</script>

<div class="well" data-anchor={attrs.well} {...rest}>
  <span class="head">
    <span class="title" data-anchor={attrs.title}>{title}</span>
    {#if meta}<span class="meta {metaTone}" data-anchor={attrs.meta}>{meta}</span>{/if}
  </span>
  {#if children}<span class="chips">{@render children()}</span>{/if}
  {#each notes as note, i (i)}<span class="note">{note}</span>{/each}
  {#if caption}
    <span class="caption" data-approval-caption data-anchor={attrs.caption}>
      <span class="label">Description</span>
      {#if caption.before}<span class="before">{caption.before}</span><span class="label" aria-hidden="true">→</span>{/if}
      <span class="after">{caption.after}</span>
    </span>
  {/if}
  {#if foot}<span class="note" data-anchor={attrs.foot}>{foot}</span>{/if}
</div>

<style>
  .well {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    padding: var(--space-9) var(--space-12);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-7);
  }

  .head {
    display: flex;
    align-items: baseline;
    gap: var(--space-8);
    min-width: 0;
  }

  .title {
    flex-shrink: 0;
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .meta {
    min-width: 0;
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta.dim {
    color: var(--ls-text-dim);
  }

  .meta.warning {
    color: var(--ls-warning);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }

  .caption {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-6);
    font-size: var(--fs-11);
  }

  .label {
    color: var(--ls-text-dim);
  }

  .before {
    color: var(--ls-text-dim);
    text-decoration: line-through;
  }

  .after {
    color: var(--ls-text);
  }

  .note {
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }
</style>
