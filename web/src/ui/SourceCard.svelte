<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";
  import type { TypeTone } from "./TypeMark.svelte";

  /**
   * One archive that is its own library (Unity Assets, UI-SPEC §0.2): a hairline card with its
   * mark in a recessed square, the name in bold over a dim line (who made it), a pill saying what
   * kind of content it mostly is — in that type's colour — then where the archive is (mono, cut
   * with an ellipsis; the full path is its tooltip), and a foot with its figures and the card's
   * own buttons (`actions`, at the end). An `<article>` named by its title.
   *
   * The mark is the ladder's 20 rung; the pill's mark the 16 rung in the glyph's slot
   * (DESIGN-GUIDELINES §5). `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    title,
    sub,
    path,
    figures,
    icon,
    kind,
    attrs = {},
    actions,
    ...rest
  }: Record<`data-${string}`, string | number | undefined> & {
    title: string;
    sub: string;
    path: string;
    figures: string;
    icon: IconName;
    kind?: { label: string; tone: TypeTone; icon: IconName } | null;
    attrs?: Partial<Record<"card" | "mark" | "title" | "sub" | "kind" | "path" | "figures", string | undefined>>;
    actions?: Snippet;
  } = $props();
</script>

<article class="card" aria-label={title} data-anchor={attrs.card} {...rest}>
  <div class="top">
    <span class="mark" data-anchor={attrs.mark}><Icon name={icon} size="20" /></span>
    <div class="text">
      <div class="title"><span data-anchor={attrs.title}>{title}</span></div>
      <div class="sub"><span data-anchor={attrs.sub}>{sub}</span></div>
    </div>
    {#if kind}
      <span class="kind" style:--kind="var(--ls-type-{kind.tone})" data-anchor={attrs.kind}><Icon name={kind.icon} size="16" box="10" bleed /><span class="kind-label">{kind.label}</span></span>
    {/if}
  </div>
  <div class="path" title={path}><span data-anchor={attrs.path}>{path}</span></div>
  <div class="foot">
    <span class="figures" data-anchor={attrs.figures}>{figures}</span>
    <span class="actions">{@render actions?.()}</span>
  </div>
</article>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-11);
    min-width: 0;
    padding: var(--space-14);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-10);
    transition: border-color var(--dur-120) ease;
  }

  .card:hover {
    border-color: var(--ls-border-strong);
  }

  .top {
    display: flex;
    align-items: flex-start;
    gap: var(--space-11);
  }

  .mark {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--source-mark);
    height: var(--source-mark);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    color: var(--ls-text);
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .title,
  .sub,
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    font-size: var(--fs-13);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .sub {
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }

  .kind {
    display: inline-flex;
    flex: none;
    align-items: center;
    padding: var(--space-1) var(--space-9);
    font-size: var(--fs-10);
    color: var(--kind);
    border: 1px solid var(--kind);
    border-radius: var(--r-pill);
    white-space: nowrap;
  }

  /* The prototype spaces its glyph from the word with a space, not a gap. */
  .kind-label {
    padding-left: var(--space-3);
  }

  .path {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .foot {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .figures {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
    white-space: nowrap;
  }

  .actions {
    display: flex;
    gap: var(--space-8);
    margin-left: auto;
  }
</style>
