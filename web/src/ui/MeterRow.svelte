<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * One line of a breakdown: a name, a quiet bar for its share, the figure, and the line's own
   * action — Identify's "where the backlog is" (a library, how much of the backlog is in it, how
   * many assets that is, ✦ Appraise). The bar is decoration for the figure beside it, never the
   * only statement of it; `share` is 0–1 of the largest line's.
   */
  let {
    label,
    share,
    figure,
    tone = "slate",
    action,
    labelAttrs = {},
    trackAttrs = {},
    figureAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLLIElement> & {
    label: string;
    share: number;
    /** The number the bar stands for, as text ("3"). */
    figure: string;
    tone?: "slate" | "gold";
    action?: Snippet;
    /** Reach the name, the bar's track and the figure (the contract gate marks them). */
    labelAttrs?: Record<string, string | undefined>;
    trackAttrs?: Record<string, string | undefined>;
    figureAttrs?: Record<string, string | undefined>;
  } = $props();

  const pct = $derived(Math.round(Math.max(0, Math.min(1, share)) * 100));
</script>

<li class="line" {...rest}>
  <span class="label" title={label} {...labelAttrs}>{label}</span>
  <span class="track" aria-hidden="true" {...trackAttrs}><span class="fill {tone}" style:width="{pct}%"></span></span>
  <span class="figure" {...figureAttrs}>{figure}</span>
  {#if action}<span class="action">{@render action()}</span>{/if}
</li>

<style>
  .line {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    min-width: 0;
    font-size: var(--fs-12);
    color: var(--ls-text);
  }

  .label {
    flex: none;
    width: var(--record-name-w);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track {
    flex: 1;
    min-width: var(--space-42);
    height: var(--space-6);
    overflow: hidden;
    background: var(--ls-overlay);
    border-radius: var(--r-pill);
  }

  .fill {
    display: block;
    height: 100%;
    border-radius: var(--r-pill);
  }

  .slate {
    background: var(--ls-status-unidentified);
  }

  .gold {
    background: var(--ls-gold);
  }

  .figure {
    flex: none;
    min-width: var(--space-32);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
    text-align: right;
  }

  .action {
    display: flex;
    flex: none;
  }
</style>
