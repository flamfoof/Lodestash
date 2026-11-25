<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * The line over something being reviewed (the duplicate review's pane, UI-SPEC §5): a mark in
   * the warning colour, the title, why it is up for review in mono — and, at its end, `end` (the
   * `‹ 2 of 3 ›` stepper). `titleAttrs`, `reasonAttrs` reach the parts (the contract gate).
   */
  let {
    icon,
    title,
    reason,
    end,
    titleAttrs = {},
    reasonAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    icon: IconName;
    title: string;
    reason: string;
    end?: Snippet;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    reasonAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<div class="head" {...rest}>
  <span class="mark"><Icon name={icon} size="12" /></span>
  <span class="title"><span {...titleAttrs}>{title}</span></span>
  <span class="reason"><span {...reasonAttrs}>{reason}</span></span>
  {#if end}<span class="end">{@render end()}</span>{/if}
</div>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-bottom: var(--space-12);
    font-size: var(--fs-12);
  }

  .mark {
    display: flex;
    color: var(--ls-warning);
  }

  .title {
    font-weight: var(--fw-600);
    color: var(--ls-text);
    white-space: nowrap;
  }

  .reason {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .end {
    display: flex;
    margin-left: auto;
  }
</style>
