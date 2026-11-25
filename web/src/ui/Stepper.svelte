<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * `‹ 2 of 3 ›` — steps through a set one at a time (the duplicate review's members against the
   * keeper, UI-SPEC §5). Both arrows wrap; `prevLabel` / `nextLabel` name them for assistive
   * technology and as their tooltips. `labelAttrs` reaches the count (the contract gate marks it).
   */
  let {
    label,
    prevLabel = "Previous",
    nextLabel = "Next",
    onprev,
    onnext,
    labelAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    label: string;
    prevLabel?: string;
    nextLabel?: string;
    onprev?: () => void;
    onnext?: () => void;
    labelAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<div class="stepper" role="group" {...rest}>
  <button type="button" class="step" aria-label={prevLabel} title={prevLabel} onclick={() => onprev?.()}>‹</button>
  <span class="label" aria-live="polite" {...labelAttrs}>{label}</span>
  <button type="button" class="step" aria-label={nextLabel} title={nextLabel} onclick={() => onnext?.()}>›</button>
</div>

<style>
  .stepper {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2);
    background: var(--ls-overlay);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-6);
  }

  .step {
    padding: var(--space-1) var(--space-8);
    border-radius: var(--r-4);
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .step:hover {
    color: var(--ls-text);
  }

  .label {
    padding: 0 var(--space-4);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text);
  }
</style>
