<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";
  import type { TypeTone } from "./TypeMark.svelte";

  /**
   * The head strip of one archive opened in a screen (the pack browser, UI-SPEC §4; contract state
   * `unity+pack`): `start` (the way back), the archive's mark in a recessed square, its name in the
   * display face beside a pill saying what it mostly holds — in that type's colour — over where
   * the archive is (mono, cut with an ellipsis; the whole path is its tooltip); then, at the far
   * end, its figures and `end` (its actions). A hairline under it. The name is the strip's heading.
   * `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    title,
    path,
    figures,
    icon,
    kind,
    start,
    end,
    attrs = {},
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    title: string;
    path: string;
    figures?: string;
    icon: IconName;
    kind?: { label: string; tone: TypeTone } | null;
    start?: Snippet;
    end?: Snippet;
    attrs?: Partial<Record<"mark" | "title" | "kind" | "path" | "figures", string | undefined>>;
  } = $props();
</script>

<header class="head" style:--kind={kind ? `var(--ls-type-${kind.tone})` : undefined} {...rest}>
  {@render start?.()}
  <span class="mark" data-anchor={attrs.mark}><Icon name={icon} size="18" /></span>
  <div class="who">
    <div class="line">
      <h2 class="title" data-anchor={attrs.title}>{title}</h2>
      {#if kind}<span class="kind" data-anchor={attrs.kind}>{kind.label}</span>{/if}
    </div>
    <div class="path" title={path}><span data-anchor={attrs.path}>{path}</span></div>
  </div>
  <div class="end">
    {#if figures}<span class="figures" data-anchor={attrs.figures}>{figures}</span>{/if}
    {@render end?.()}
  </div>
</header>

<style>
  .head {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: var(--space-12);
    padding: var(--space-12) var(--space-20);
    border-bottom: 1px solid var(--ls-border);
  }

  .mark {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--archive-mark);
    height: var(--archive-mark);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    color: var(--kind, var(--ls-success));
  }

  .who {
    min-width: 0;
  }

  .line {
    display: flex;
    align-items: center;
    gap: var(--space-9);
  }

  .title {
    margin: 0;
    font-family: var(--ff-display);
    font-size: var(--fs-17);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-0_4);
    color: var(--ls-text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind {
    flex: none;
    padding: var(--space-1) var(--space-9);
    font-size: var(--fs-10);
    color: var(--kind);
    border: 1px solid var(--kind);
    border-radius: var(--r-pill);
    white-space: nowrap;
  }

  .path {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .end {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: var(--space-8);
    margin-left: auto;
  }

  .figures {
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
    white-space: nowrap;
  }
</style>
