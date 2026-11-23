<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";

  /**
   * One choice in a floating list, with room to say what it is: the project switcher's row
   * (UI-SPEC §16.1) — a dot in the thing's own colour, its name with a dim note beside it
   * ("Unity 6000.0"), a mono line under it (where it is on disk), and a ✓ on the one in effect.
   * A `<button>`; the chosen one is `aria-current`, and the ✓ is not its only sign — its name is
   * what a screen reader hears with "current".
   */
  let {
    title,
    note,
    detail,
    dot,
    current = false,
    trailing,
    ...rest
  }: HTMLButtonAttributes & {
    title: string;
    note?: string;
    /** A second line, in mono, cut with an ellipsis (the full text is its tooltip). */
    detail?: string;
    /** A CSS colour from data; without one the dot is the dim neutral. */
    dot?: string;
    current?: boolean;
    trailing?: Snippet;
  } = $props();
</script>

<button type="button" class="option" class:current aria-current={current ? "true" : undefined} {...rest}>
  <i class="dot" style:--dot={dot} aria-hidden="true"></i>
  <span class="text">
    <span class="line"><span class="title">{title}</span>{#if note}<span class="note">{note}</span>{/if}</span>
    {#if detail}<span class="detail" title={detail}>{detail}</span>{/if}
  </span>
  {#if trailing}<span class="trailing">{@render trailing()}</span>{/if}
  <span class="mark">{#if current}<Icon name="status-identified" size="11" label="Active" />{/if}</span>
</button>

<style>
  .option {
    display: flex;
    align-items: center;
    gap: var(--space-9);
    width: 100%;
    padding: var(--space-7) var(--space-10);
    border: 1px solid transparent;
    border-radius: var(--r-7);
    text-align: left;
    transition: background var(--dur-120) ease;
  }

  .option:hover:not(:disabled) {
    background: var(--ls-overlay);
  }

  .current {
    border-color: var(--ls-gold-a40);
  }

  .dot {
    width: var(--space-8);
    height: var(--space-8);
    flex: none;
    border-radius: var(--r-pill);
    background: var(--dot, var(--ls-text-dim));
  }

  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .line {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .title,
  .detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .note {
    flex: none;
    font-size: var(--fs-10);
    font-weight: var(--fw-400);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }

  .detail {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .trailing {
    display: flex;
    flex: none;
  }

  .mark {
    display: flex;
    flex: none;
    justify-content: center;
    width: var(--space-12);
    color: var(--ls-gold);
  }
</style>
