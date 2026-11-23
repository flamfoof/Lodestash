<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * How far a review queue has got, at the end of its screen's head (UI-SPEC §5): `n / N groups
   * reviewed` in mono over a thin gold bar. A `progressbar` with its value; the words are its
   * label. `labelAttrs`, `trackAttrs` reach the parts (the contract gate marks them).
   */
  let {
    value,
    max,
    label,
    labelAttrs = {},
    trackAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    value: number;
    max: number;
    /** What is shown over the bar, and its accessible text. */
    label: string;
    labelAttrs?: Record<`data-${string}`, string | undefined>;
    trackAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();

  const pct = $derived(max > 0 ? Math.round((Math.max(0, Math.min(value, max)) / max) * 100) : 0);
</script>

<div class="progress" {...rest}>
  <div class="label" aria-hidden="true"><span {...labelAttrs}>{label}</span></div>
  <div class="track" role="progressbar" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={max} {...trackAttrs}>
    <div class="fill" style:width="{pct}%"></div>
  </div>
</div>

<style>
  .progress {
    width: var(--queue-progress-w);
    flex-shrink: 0;
  }

  .label {
    margin-bottom: var(--space-5);
    text-align: right;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
  }

  .track {
    height: var(--space-4);
    overflow: hidden;
    border-radius: var(--r-pill);
    background: var(--ls-border);
  }

  .fill {
    height: 100%;
    background: var(--grad-gold-bar);
    transition: width var(--dur-200) ease;
  }
</style>
