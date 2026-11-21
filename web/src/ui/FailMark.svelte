<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * An asset an appraisal stage failed on (ADR-0028): a small amber "!" on its card, beside the
   * status gem. `label` says which stages — it is the mark's accessible name and its tooltip, so
   * the mark is not colour alone.
   */
  let { label, ...rest }: HTMLAttributes<HTMLSpanElement> & { label: string } = $props();
</script>

<span class="fail" role="img" aria-label={label} title={label} {...rest}>!</span>

<style>
  .fail {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--space-14);
    height: var(--space-14);
    font-size: var(--fs-10);
    font-weight: var(--fw-700);
    color: var(--ls-warning);
    background: var(--ls-bg-a70);
    border: 1px solid var(--ls-warning-a40);
    border-radius: var(--r-pill);
  }
</style>
