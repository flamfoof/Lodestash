<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * One setting, as the prototype's Settings draws it ("Auto-identify new files"): a recessed box
   * on a hairline, its name in bold over a dim line saying what it does, and its control at the
   * end — a `Switch` named by this row's title (`titleId` is the title's id, for `labelledby`).
   * `lead` sits before the text (a source's state dot); `extra` between the text and the control.
   * `code` is a title that is a name in code — an MCP tool in ALLOWED ACTIONS: mono, 11 px.
   * `path` is a title that is a path — an export's destination in RECENT IMPORTS AND EXPORTS: mono
   * at the title's own size, one line, cut with an ellipsis.
   * `term` follows the title in dim mono, the setting's own name (FILE BYTES TO AGENTS'
   * `visual_bytes`); `lineTone="muted"` is a line that says why the control is locked, `"warning"` one
   * that says what is missing (a model *not downloaded*, in amber). `single` is
   * the row as one box — the recess, its padding and the gap in one element, as the prototype draws
   * a row with nothing under it (the `row` anchor then measures all three).
   */
  let {
    title,
    line,
    titleId,
    dot,
    mono = false,
    code = false,
    path = false,
    term,
    lineTone = "dim",
    single = false,
    lead,
    extra,
    control,
    below,
    attrs = {},
  }: {
    title: string;
    line?: string;
    titleId?: string;
    /** A state dot before the text, in a CSS colour (a source: available, paused, unavailable). */
    dot?: string;
    /** The line is a path: mono. */
    mono?: boolean;
    /** The title is a name in code (a tool): mono. */
    code?: boolean;
    /** The title is a path: mono, one line. */
    path?: boolean;
    /** The setting's name in code, after the title. */
    term?: string;
    lineTone?: "dim" | "muted" | "warning";
    single?: boolean;
    lead?: Snippet;
    extra?: Snippet;
    control?: Snippet;
    /** Under the row, inside its box (an expanded panel). */
    below?: Snippet;
    attrs?: Partial<Record<"row" | "main" | "dot" | "title" | "term" | "line", string | undefined>>;
  } = $props();
</script>

<div class="setting" class:single data-anchor={attrs.row}>
  <div class="main" data-anchor={attrs.main}>
    {#if dot}<span class="dot" style:--dot={dot} data-anchor={attrs.dot}></span>{/if}
    {@render lead?.()}
    <div class="text">
      <div class="title" class:code class:path id={titleId}><span data-anchor={attrs.title}>{title}</span>{#if term}{" "}<span class="term" data-anchor={attrs.term}>{term}</span>{/if}</div>
      {#if line}<div class="line {lineTone}" class:mono><span data-anchor={attrs.line}>{line}</span></div>{/if}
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

  .single {
    display: flex;
    align-items: center;
    gap: var(--space-11);
    padding: var(--space-9) var(--space-12);
  }

  .single > .main {
    display: contents;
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

  .title.code {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
  }

  .title.path {
    overflow: hidden;
    font-family: var(--ff-mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .term {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    font-weight: var(--fw-400);
    color: var(--ls-text-dim);
  }

  .line {
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .line.muted {
    color: var(--ls-text-muted);
  }

  .line.warning {
    color: var(--ls-warning);
  }

  .mono {
    font-family: var(--ff-mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dot {
    flex: none;
    width: var(--state-dot);
    height: var(--state-dot);
    background: var(--dot);
    border-radius: var(--r-pill);
  }
</style>
