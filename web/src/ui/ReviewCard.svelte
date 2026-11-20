<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * One thing waiting for the person's decision (a duplicate group, UI-SPEC §5): an amber mark,
   * what it is, one mono line saying why it is here, the evidence (`children`), and the decisions
   * (`actions`) under it — with `note` for a line that explains a decision that cannot be taken.
   * `headAttrs`, `markAttrs`, `titleAttrs`, `reasonAttrs` reach the parts (the contract gate).
   */
  let {
    title,
    reason,
    icon,
    headAttrs = {},
    markAttrs = {},
    titleAttrs = {},
    reasonAttrs = {},
    children,
    actions,
    note,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    title: string;
    reason: string;
    icon: IconName;
    headAttrs?: Record<`data-${string}`, string | undefined>;
    markAttrs?: Record<`data-${string}`, string | undefined>;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    reasonAttrs?: Record<`data-${string}`, string | undefined>;
    children: Snippet;
    actions?: Snippet;
    note?: Snippet;
  } = $props();
</script>

<article class="review" {...rest}>
  <header class="head" {...headAttrs}>
    <span class="mark" {...markAttrs}><Icon name={icon} size="12" /></span>
    <h2 class="title" {...titleAttrs}>{title}</h2>
    <span class="reason" {...reasonAttrs}>{reason}</span>
  </header>
  <div class="evidence">{@render children()}</div>
  {#if actions}<footer class="actions">{@render actions()}</footer>{/if}
  {#if note}<div class="note">{@render note()}</div>{/if}
</article>

<style>
  .review {
    padding: var(--space-14);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-10);
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-bottom: var(--space-12);
    font-size: var(--fs-12);
  }

  .mark {
    display: flex;
    align-items: center;
    align-self: stretch;
    color: var(--ls-warning);
  }

  .title {
    margin: 0;
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .reason {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .evidence {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-12);
    margin-bottom: var(--space-12);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-8);
  }

  .note {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-6);
  }
</style>
