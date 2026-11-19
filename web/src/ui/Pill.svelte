<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import Icon, { type IconBox, type IconSize } from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * A rounded status chip in the top bar: the project chip (`neutral`, with its colour dot and a
   * caret — a `<button>` that opens the project switcher) and the local-inference chip (`arcane`).
   * `dot` is a CSS colour from data (the project's colour), glowing as the prototype draws it.
   * `open` marks the chip whose menu is showing (gold border, `aria-expanded`).
   */
  let {
    label,
    tone = "neutral",
    icon,
    iconSize = "16",
    iconBox,
    dot,
    caret = false,
    open,
    collapse,
    onclick,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    label: string;
    tone?: "neutral" | "arcane";
    icon?: IconName;
    iconSize?: IconSize;
    iconBox?: IconBox;
    dot?: string;
    caret?: boolean;
    open?: boolean;
    /** In the app bar, fold to the icon below this rung (AppBar). */
    collapse?: "xl" | "lg" | "md";
    onclick?: (event: MouseEvent) => void;
  } = $props();
</script>

<svelte:element
  this={onclick ? "button" : "span"}
  type={onclick ? "button" : undefined}
  class="pill {tone} {collapse ? `collapse-${collapse}` : ''}"
  class:open
  title={collapse ? label : undefined}
  aria-expanded={onclick && open !== undefined ? open : undefined}
  aria-haspopup={onclick && open !== undefined ? "menu" : undefined}
  {onclick}
  {...rest}
>
  {#if dot}<span class="dot" style:--pill-dot={dot}></span>{/if}
  <span class="label" style:--lead-pull={icon && iconBox ? `calc((var(--space-${iconBox}) - var(--fs-${iconSize})) / 2)` : undefined}>{#if icon}<Icon name={icon} size={iconSize} bleed />{/if}<span class="text">{icon ? " " : ""}{label}</span></span>
  {#if caret}<span class="caret"><Icon name="action-expand-closed" size="16" box="8" bleed /></span>{/if}
</svelte:element>

<style>
  .pill {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    flex-shrink: 0;
    padding: var(--space-4) var(--space-10);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-pill);
    font-size: var(--fs-11);
    white-space: nowrap;
    transition: border-color var(--dur-120) ease;
  }

  .neutral {
    color: var(--ls-text);
  }

  button.neutral:hover {
    border-color: var(--ls-text-dim);
  }

  .arcane {
    color: var(--ls-arcane);
    border-color: var(--ls-arcane-a40);
  }

  .open {
    border-color: var(--ls-gold);
  }

  .dot {
    --pill-glow: 0 0 var(--space-6) 0 var(--pill-dot);
    width: var(--space-7);
    height: var(--space-7);
    border-radius: var(--r-pill);
    background: var(--pill-dot);
    box-shadow: var(--pill-glow);
  }

  /* A ladder-rung icon is wider than the glyph slot the contract measured: the label gives the
     difference back evenly at both ends, so the control keeps its width and its content stays
     centred in it. Folded to the icon alone, the control is simply as wide as its icon. */
  .label {
    margin-inline: var(--lead-pull, 0);
  }

  @container appbar (width < 1400px) {
    .collapse-xl .label {
      margin-inline: 0;
    }

    .collapse-xl .text {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }

  .caret {
    display: flex;
    color: var(--ls-text-dim);
  }
</style>
