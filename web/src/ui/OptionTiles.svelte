<script lang="ts" generics="T extends string">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A choice among a few, each a tile that says what it costs (Settings' ON-SCREEN QUALITY,
   * UI-SPEC §11.3, as the prototype draws it): the option's name in bold, a ✓ at its end when it
   * is the one chosen, and a mono line under it. The chosen tile is on a faint gold fill inside a
   * gold edge, its name bright — and says so (`role="radio"`, `aria-checked`): the tiles are one
   * radio group, one tab stop, ← → ↑ ↓ moving the choice as a native group would.
   */
  let {
    label,
    options,
    value,
    disabled = false,
    onchange,
    ...rest
  }: Omit<HTMLAttributes<HTMLDivElement>, "onchange"> & {
    /** The group's accessible name. */
    label: string;
    options: readonly { value: T; label: string; detail: string }[];
    value: T;
    disabled?: boolean;
    onchange?: (value: T) => void;
  } = $props();

  let group = $state<HTMLDivElement | null>(null);

  function step(event: KeyboardEvent, index: number) {
    const by = event.key === "ArrowRight" || event.key === "ArrowDown" ? 1 : event.key === "ArrowLeft" || event.key === "ArrowUp" ? -1 : 0;
    if (!by || disabled) return;
    event.preventDefault();
    const next = (index + by + options.length) % options.length;
    onchange?.(options[next].value);
    group?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[next]?.focus();
  }
</script>

<div class="tiles" role="radiogroup" aria-label={label} bind:this={group} {...rest}>
  {#each options as option, i (option.value)}
    {@const on = option.value === value}
    <button type="button" class="tile" class:on role="radio" aria-checked={on} tabindex={on ? 0 : -1} {disabled} onclick={() => !on && onchange?.(option.value)} onkeydown={(e) => step(e, i)} data-option={option.value}>
      <span class="head">
        <span class="name">{option.label}</span>
        {#if on}<span class="check" aria-hidden="true">✓</span>{/if}
      </span>
      <span class="detail">{option.detail}</span>
    </button>
  {/each}
</div>

<style>
  .tiles {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-8);
  }

  .tile {
    display: block;
    flex: 1;
    min-width: var(--option-tile-min);
    padding: var(--space-10) var(--space-13);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    text-align: left;
    transition: border-color var(--dur-120) ease;
  }

  .tile:hover:not(:disabled) {
    border-color: var(--ls-gold);
  }

  .tile:disabled {
    opacity: var(--op-35);
  }

  .on {
    background: var(--ls-gold-a8);
    border-color: var(--ls-gold);
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-7);
  }

  .name {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .on .name {
    color: var(--ls-gold-bright);
  }

  .check {
    margin-left: auto;
    font-size: var(--fs-12);
    color: var(--ls-gold);
  }

  .detail {
    display: block;
    margin-top: var(--space-4);
    font-family: var(--ff-mono);
    font-size: var(--fs-9);
    color: var(--ls-text-dim);
  }
</style>
