<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * One finished run in a short history (the project switcher's RECENT EXPORTS, UI-SPEC §16.1): a
   * verdant ✓, what it did in mono ("3 files → Assets/Imported", cut with an ellipsis — the full
   * text is its tooltip), when, and a small **↩ undo** that warms to the danger colour on hover.
   * The undo is a real button; `undoLabel` is its accessible name, because "↩ undo" alone does not
   * say which run.
   */
  let {
    label,
    when,
    undoLabel,
    undoTitle,
    disabled = false,
    onundo,
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    label: string;
    when: string;
    undoLabel: string;
    /** The undo's tooltip: what it will do. */
    undoTitle?: string;
    disabled?: boolean;
    onundo?: () => void;
  } = $props();
</script>

<div class="row" {...rest}>
  <span class="mark" aria-hidden="true">✓</span>
  <span class="label" title={label}>{label}</span>
  <span class="when">{when}</span>
  <button type="button" class="undo" aria-label={undoLabel} title={undoTitle} {disabled} onclick={() => onundo?.()}>↩ undo</button>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-5) var(--space-8);
    border-radius: var(--r-6);
    font-size: var(--fs-11);
    transition: background var(--dur-120) ease;
  }

  .row:hover {
    background: var(--ls-overlay);
  }

  .mark {
    flex: none;
    color: var(--ls-success);
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .when {
    flex: none;
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }

  .undo {
    flex: none;
    padding: 0 var(--space-7);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-4);
    font-size: var(--fs-10);
    color: var(--ls-text-muted);
    white-space: nowrap;
    transition:
      color var(--dur-120) ease,
      border-color var(--dur-120) ease;
  }

  .undo:hover:not(:disabled) {
    color: var(--ls-danger);
    border-color: var(--ls-danger-a50);
  }

  .undo:disabled {
    opacity: var(--op-60);
    cursor: default;
  }
</style>
