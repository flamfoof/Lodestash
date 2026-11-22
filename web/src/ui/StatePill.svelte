<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A service's state, as a small mono pill at the end of a card's heading: the MCP card's
   * `● listening · 127.0.0.1:4319` (verdant) or `○ offline` (dim), as the prototype draws it.
   * `warning` is on its way or refused for now; `danger` stopped on its own. The label carries the
   * state in words and a glyph, so the colour is never the only cue (DESIGN-GUIDELINES §9).
   */
  let {
    label,
    tone = "off",
    ...rest
  }: HTMLAttributes<HTMLSpanElement> & {
    label: string;
    tone?: "on" | "off" | "warning" | "danger";
  } = $props();
</script>

<span class="pill {tone}" {...rest}>{label}</span>

<style>
  .pill {
    padding: 1px var(--space-9);
    font-family: var(--ff-mono);
    font-size: var(--fs-9);
    white-space: nowrap;
    border: 1px solid;
    border-radius: var(--r-pill);
  }

  .on {
    color: var(--ls-success);
    border-color: var(--ls-success-a40);
  }

  .off {
    color: var(--ls-text-dim);
    border-color: var(--ls-border-strong);
  }

  .warning {
    color: var(--ls-warning);
    border-color: var(--ls-warning-a40);
  }

  .danger {
    color: var(--ls-danger);
    border-color: var(--ls-danger-a40);
  }
</style>
