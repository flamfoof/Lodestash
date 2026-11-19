<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A name behind its own dot: a project in the staging tray's head ("● MyRPG"). The dot's colour
   * is the thing's own, from data; the name is what identifies it — the dot only helps the eye
   * find it again. One line, cut with an ellipsis (the full name is the tooltip).
   * `dotAttrs` reaches the dot (the contract gate marks it).
   */
  let {
    label,
    dot,
    dotAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLSpanElement> & {
    label: string;
    /** A CSS colour. Without one the dot is the dim neutral. */
    dot?: string;
    dotAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<span class="dot-label" title={label} {...rest}>
  <i class="dot" style:--dot={dot} aria-hidden="true" {...dotAttrs}></i>
  <span class="name">{label}</span>
</span>

<style>
  .dot-label {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    min-width: 0;
    font-size: var(--fs-11);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .dot {
    width: var(--space-7);
    height: var(--space-7);
    flex: none;
    border-radius: var(--r-pill);
    background: var(--dot, var(--ls-text-dim));
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
