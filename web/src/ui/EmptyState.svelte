<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * What a screen shows when it has nothing (DESIGN-GUIDELINES §7 Feedback): a 32 px mark, a title
   * that states the fact, one line that teaches the concept, and at most one action — only when
   * there is something to do here. Drawn as the prototype's library no-results block.
   *
   * `variant="pane"` is the plain one drawn as a pane's whole answer (the duplicate review's "No
   * duplicates left to review."): the mark stands in a 30 px text line, and the line is not cut short.
   * `variant="hero"` is the same anatomy as a screen's whole content (Favorites' "Nothing starred
   * yet", Identify's "Backlog clear"): the mark in a tilted frame, the title in the display face,
   * more room around it. `tone` colours the frame and its mark (`success` for a job done).
   * `wide` leaves the line uncut (a sentence that names an asset: Find similar's "Not encoded yet").
   * `titleAttrs`, `lineAttrs`, `markAttrs` reach the parts (the contract gate marks them).
   */
  let {
    icon,
    title,
    line,
    action,
    variant = "plain",
    wide = false,
    tone = "neutral",
    titleAttrs = {},
    lineAttrs = {},
    markAttrs = {},
    ...rest
  }: Record<`data-${string}`, string | undefined> & {
    icon: IconName;
    title: string;
    line?: string;
    action?: Snippet;
    variant?: "plain" | "hero" | "pane";
    wide?: boolean;
    tone?: "neutral" | "success";
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    lineAttrs?: Record<`data-${string}`, string | undefined>;
    markAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<div class="empty {variant} {tone}" class:wide {...rest}>
  {#if variant === "hero"}
    <div class="frame" {...markAttrs}><span class="upright"><Icon name={icon} size="18" /></span></div>
  {:else}
    <span class="glyph"><Icon name={icon} size="32" /></span>
  {/if}
  <div class="title" {...titleAttrs}>{title}</div>
  {#if line}<div class="line" {...lineAttrs}>{line}</div>{/if}
  {#if action}<div class="action">{@render action()}</div>{/if}
</div>

<style>
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-80) var(--space-20);
    color: var(--ls-text-dim);
    text-align: center;
  }

  .title {
    color: var(--ls-text-muted);
  }

  .line {
    max-width: 40ch;
    font-size: var(--fs-12);
  }

  .action {
    margin-top: var(--space-6);
  }

  .glyph {
    display: flex;
  }

  /* As tall as the prototype's 30 px ⧉ glyph's line. */
  .pane .glyph {
    align-items: center;
    height: calc(var(--fs-30) * var(--lh-body));
  }

  .pane .line,
  .wide .line {
    max-width: none;
  }

  .hero {
    gap: var(--space-12);
    padding: var(--space-90) var(--space-20);
  }

  .hero .title {
    font-family: var(--ff-display);
    font-size: var(--fs-16);
    color: var(--ls-text);
  }

  .hero .line {
    max-width: none;
    color: var(--ls-text-muted);
  }

  .frame {
    display: flex;
    align-items: center;
    justify-content: center;
    box-sizing: content-box;
    width: var(--empty-mark);
    height: var(--empty-mark);
    border: var(--bw-2) solid var(--ls-border-strong);
    border-radius: var(--r-9);
    transform: rotate(45deg);
  }

  .upright {
    display: flex;
    transform: rotate(-45deg);
  }

  .success .frame {
    border-color: var(--ls-success);
    color: var(--ls-success);
  }
</style>
