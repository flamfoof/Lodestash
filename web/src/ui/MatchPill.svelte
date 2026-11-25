<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * How close a ranked result sits to what was asked, on its picture: `✦ 91%` in the AI's colour,
   * small and mono, on the translucent backdrop that keeps it legible over a thumbnail (Find
   * similar's cards — contract state `similar`). `score` is 0–1 (a cosine); it is said in words to
   * a screen reader, since the mark alone says nothing.
   */
  let { score, ...rest }: HTMLAttributes<HTMLSpanElement> & { score: number } = $props();

  const pct = $derived(Math.round(Math.max(0, Math.min(1, score)) * 100));
</script>

<span class="match" title="{pct}% match" {...rest}><span aria-hidden="true">✦ {pct}%</span><span class="visually-hidden">{pct}% match</span></span>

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
