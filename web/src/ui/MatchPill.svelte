<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * How close a ranked result sits to what was asked, on its picture: `✦ 91%` in the AI's colour,
   * small and mono, on the translucent backdrop that keeps it legible over a thumbnail (Find
   * similar's cards — contract state `similar`; an AI result's — `library+ai+results`). `score` is
   * 0–1. It is said in words — to a screen reader, since the mark alone says nothing, and on hover:
   * Find similar's is a closeness (a cosine), `relative` an AI result's share of the best result's
   * score (ADR-0037), which is not a closeness and is not read as one.
   */
  let { score, relative = false, ...rest }: HTMLAttributes<HTMLSpanElement> & { score: number; relative?: boolean } = $props();

  const pct = $derived(Math.round(Math.max(0, Math.min(1, score)) * 100));
  const words = $derived(relative ? `${pct}% of the best match` : `${pct}% match`);
</script>

<span class="match" title={words} {...rest}><span aria-hidden="true">✦ {pct}%</span><span class="visually-hidden">{words}</span></span>

<style>
  .match {
    display: inline-flex;
    padding: var(--space-1) var(--space-7);
    background: var(--ls-bg-a75);
    border: 1px solid var(--ls-arcane-a45);
    border-radius: var(--r-pill);
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-arcane-bright);
    white-space: nowrap;
  }
</style>
