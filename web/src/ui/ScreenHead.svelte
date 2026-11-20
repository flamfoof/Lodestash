<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * The head every screen after the Library opens with (UI-SPEC §3–§8): a Cinzel title over one
   * muted line that says what the screen is for, on a hairline. `end` sits at the far end, on the
   * title's baseline side — a count ("3 starred"), an inline create, the screen's one action — and
   * wraps under the text when the pane is narrow. The title is the page's `<h1>`.
   * `titleAttrs` / `subtitleAttrs` reach the two lines (the contract gate marks them).
   */
  let {
    title,
    subtitle,
    titleAttrs = {},
    subtitleAttrs = {},
    end,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    title: string;
    subtitle?: string;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    subtitleAttrs?: Record<`data-${string}`, string | undefined>;
    end?: Snippet;
  } = $props();
</script>

<header class="head" class:split={!!end} {...rest}>
  <div class="text">
    <h1 class="title" {...titleAttrs}>{title}</h1>
    {#if subtitle}<p class="subtitle" {...subtitleAttrs}>{subtitle}</p>{/if}
  </div>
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

  .subtitle {
    margin: var(--space-2) 0 0;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .end {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }
</style>
