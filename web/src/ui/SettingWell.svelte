<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * A setting whose control is wide, as the prototype's MCP card draws AGENT VOCABULARY and the
   * destination: the same recessed box as a `SettingRow`, its name and its control on one line
   * (`control` fills what the name leaves), and the line saying what it does under both, across
   * the box. `titleId` is the name's id, for the control's `labelledby`. `attrs` marks the box, the
   * name and the line for the contract gate. `lineTone="warning"` says the line is a refusal (the
   * agent producer typed is not one the engine takes).
   */
  let {
    title,
    line,
    titleId,
    control,
    lineTone = "dim",
    attrs = {},
  }: {
    title: string;
    line?: string;
    titleId?: string;
    control?: Snippet;
    lineTone?: "dim" | "warning";
    attrs?: Partial<Record<"well" | "title" | "line", string | undefined>>;
  } = $props();
</script>

<div class="well" data-anchor={attrs.well}>
  <div class="head">
    <span class="title" id={titleId} data-anchor={attrs.title}>{title}</span>
    {@render control?.()}
  </div>
  {#if line}<div class="line" class:warning={lineTone === "warning"}><span data-anchor={attrs.line}>{line}</span></div>{/if}
</div>

<style>
  .well {
    padding: var(--space-9) var(--space-12);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-7);
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-bottom: var(--space-6);
  }

  .title {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
    white-space: nowrap;
  }

  .line {
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .line.warning {
    color: var(--ls-warning);
  }
</style>
