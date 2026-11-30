<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * What a file says, listed where its picture would be (the pack browser's entry pane, UI-SPEC §4;
   * contract states `unity+pack+prefab`, `+script`, designs 9): a box the height of the pane's
   * listing on the pane fill inside a hairline, scrolling both ways; a caption in the rail
   * heading's letter-spaced capitals; then either a hierarchy — one 11 px mono row per node, its
   * lead (`├ `, `│ `) in the strong border's grey, its name bright, what is on it dim — or a text
   * with its line numbers in a gutter, read only; and, past a cap, a dim line saying what was left
   * out. Nothing in it is interactive: it is read, and copied from.
   * `anchors` names the parts the contract gate measures (the first row, the first lead).
   */
  let {
    head,
    rows = null,
    code = null,
    more = null,
    anchors = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    head: string;
    rows?: readonly { lead: string; name: string; parts: string }[] | null;
    code?: { gutter: string; text: string } | null;
    more?: string | null;
    anchors?: { head?: string; row?: string; lead?: string; name?: string; parts?: string; gutter?: string; text?: string };
  } = $props();

  /** The first row with a lead: the root has none. */
  const firstLead = $derived(rows ? rows.findIndex((r) => r.lead) : -1);
</script>

<div class="listing" {...rest}>
  <div class="head" data-anchor={anchors.head}>{head}</div>
  {#if rows}
    {#each rows as row, i (i)}
      <div class="row" data-anchor={i === 0 ? anchors.row : undefined}
        ><span class="lead" data-anchor={i === firstLead ? anchors.lead : undefined}>{row.lead}</span><span
          class="name"
          data-anchor={i === 0 ? anchors.name : undefined}>{row.name}</span
        ><span class="parts" data-anchor={i === 0 ? anchors.parts : undefined}>{row.parts}</span></div
      >
    {/each}
  {:else if code}
    <div class="code">
      <div class="gutter" aria-hidden="true" data-anchor={anchors.gutter}>{code.gutter}</div>
      <div class="text" data-anchor={anchors.text}>{code.text}</div>
    </div>
  {/if}
  {#if more}<div class="more">{more}</div>{/if}
</div>

<style>
  .listing {
    flex-shrink: 0;
    box-sizing: border-box;
    height: var(--pack-listing-h);
    padding: var(--space-10) var(--space-13);
    overflow: auto;
    background: var(--ls-pane);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
  }

  .head {
    margin-bottom: var(--space-6);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }

  .row,
  .code {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    line-height: var(--lh-listing);
  }

  .row {
    white-space: pre;
  }

  .lead {
    color: var(--ls-border-strong);
  }

  .name {
    color: var(--ls-text);
  }

  .parts {
    color: var(--ls-text-dim);
  }

  .code {
    display: flex;
    gap: var(--space-12);
  }

  .gutter {
    flex-shrink: 0;
    color: var(--ls-border-strong);
    text-align: right;
    white-space: pre;
    user-select: none;
  }

  .text {
    color: var(--ls-text-muted);
    white-space: pre;
  }

  .more {
    margin-top: var(--space-6);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }
</style>
