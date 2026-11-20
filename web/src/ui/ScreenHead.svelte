<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * The head every screen after the Library opens with (UI-SPEC §3–§8): a Cinzel title over one
   * muted line that says what the screen is for, on a hairline. The title is the page's `<h1>`.
   *
   * At its far end, on the text's bottom edge and wrapping under it when the pane is narrow:
   * `figure` — the screen's one number, large and mono, with its unit small beside it ("3
   * starred", "5 unidentified"; gold, or slate for something still to do) — and `end`, the
   * screen's own controls (an inline create, its one action).
   * `icon` is a gold mark before the title (★ Favorites).
   * `titleAttrs`, `subtitleAttrs`, `markAttrs`, `figureAttrs`, `unitAttrs` reach the parts (the
   * contract gate marks them).
   */
  let {
    title,
    subtitle,
    icon,
    figure,
    titleAttrs = {},
    subtitleAttrs = {},
    markAttrs = {},
    figureAttrs = {},
    unitAttrs = {},
    end,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    title: string;
    subtitle?: string;
    icon?: IconName;
    figure?: { value: string | number; unit: string; tone?: "gold" | "slate" };
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    subtitleAttrs?: Record<`data-${string}`, string | undefined>;
    markAttrs?: Record<`data-${string}`, string | undefined>;
    figureAttrs?: Record<`data-${string}`, string | undefined>;
    unitAttrs?: Record<`data-${string}`, string | undefined>;
    end?: Snippet;
  } = $props();
</script>

<header class="head" class:split={!!end || !!figure} {...rest}>
  <div class="text">
    <h1 class="title" class:marked={!!icon} {...titleAttrs}>
      {#if icon}<span class="mark" {...markAttrs}><Icon name={icon} size="16" /></span>{/if}{title}
    </h1>
    {#if subtitle}<p class="subtitle" {...subtitleAttrs}>{subtitle}</p>{/if}
  </div>
  {#if figure}
    <div class="figure {figure.tone ?? 'gold'}" aria-live="polite" {...figureAttrs}>{figure.value}<span class="unit" {...unitAttrs}>{" "}{figure.unit}</span></div>
  {/if}
  {#if end}<div class="end">{@render end()}</div>{/if}
</header>

<style>
  .head {
    flex-shrink: 0;
    padding: var(--space-18) var(--space-20);
    border-bottom: 1px solid var(--ls-border);
  }

  /* With something at its end the head is a row that wraps; alone, the text is a plain block. */
  .split {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-16);
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .title {
    margin: 0;
    font-family: var(--ff-display);
    font-size: var(--fs-20);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-0_5);
    color: var(--ls-text);
  }

  .marked {
    display: flex;
    align-items: center;
    gap: var(--space-9);
  }

  /* As tall as the title's line, so the mark sits where a glyph in that line would. */
  .mark {
    display: flex;
    align-items: center;
    align-self: stretch;
    color: var(--ls-gold);
  }

  .subtitle {
    margin: var(--space-2) 0 0;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .figure {
    font-family: var(--ff-mono);
    font-size: var(--fs-24);
    white-space: nowrap;
  }

  .gold {
    color: var(--ls-gold);
  }

  .slate {
    color: var(--ls-status-unidentified);
  }

  .unit {
    font-size: var(--fs-12);
    color: var(--ls-text-dim);
  }

  .end {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }
</style>
