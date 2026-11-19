<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon, { type IconBox } from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * A dock, put away: a small gold-edged pill in the corner the dock opens in (the staging tray
   * with nothing staged — DESIGN-GUIDELINES §7). It sits where the `Tray` sits and on the same
   * layer, floating over the page: it takes no room from the grid.
   *
   * A `<button>` named by its label, `aria-expanded="false"` — pressing it opens the dock, which
   * then stands in its place.
   */
  let {
    label,
    icon,
    iconBox,
    ...rest
  }: HTMLButtonAttributes & {
    label: string;
    icon?: IconName;
    /** The width the icon takes: the advance of the glyph the prototype draws there. */
    iconBox?: IconBox;
  } = $props();
</script>

<button type="button" class="dock-tab" aria-expanded="false" {...rest}>
  <span class="label">{#if icon}<Icon name={icon} size="11" box={iconBox} />{" "}{/if}{label}</span>
</button>

<style>
  .dock-tab {
    position: fixed;
    right: var(--space-16);
    bottom: var(--space-16);
    z-index: var(--z-tray);
    display: flex;
    align-items: center;
    padding: var(--space-4) var(--space-12);
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-gold-a45);
    border-radius: var(--r-pill);
    box-shadow: var(--shadow-8-24-a45);
    font-size: var(--fs-11);
    font-weight: var(--fw-600);
    color: var(--ls-gold);
    white-space: nowrap;
    transition:
      border-color var(--dur-120) ease,
      box-shadow var(--dur-120) ease;
  }

  .dock-tab:hover {
    border-color: var(--ls-gold);
    box-shadow: var(--glow-gold-10-a25);
  }
</style>
