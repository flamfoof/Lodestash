<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * One setting, as the prototype's Settings draws it ("Auto-identify new files"): a recessed box
   * on a hairline, its name in bold over a dim line saying what it does, and its control at the
   * end — a `Switch` named by this row's title (`titleId` is the title's id, for `labelledby`).
   * `lead` sits before the text (a source's state dot); `extra` between the text and the control.
   */
  let {
    title,
    line,
    titleId,
    lead,
    extra,
    control,
    below,
    attrs = {},
  }: {
    title: string;
    line?: string;
    titleId?: string;
    lead?: Snippet;
    extra?: Snippet;
    control?: Snippet;
    /** Under the row, inside its box (an expanded panel). */
    below?: Snippet;
    attrs?: Partial<Record<"row" | "title" | "line", string | undefined>>;
  } = $props();
</script>

<div class="setting" data-anchor={attrs.row}>
  <div class="main">
    {@render lead?.()}
    <div class="text">
      <div class="title" id={titleId} data-anchor={attrs.title}>{title}</div>
      {#if line}<div class="line" data-anchor={attrs.line}>{line}</div>{/if}
    </div>
    {@render extra?.()}
    {@render control?.()}
  </div>
  {@render below?.()}
</div>

<style>
  .setting {
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-7);
  }

  .main {
    display: flex;
    align-items: center;
    gap: var(--space-11);
    padding: var(--space-9) var(--space-12);
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .title {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .line {
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }
</style>
