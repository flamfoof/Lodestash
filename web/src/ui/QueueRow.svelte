<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import TypeMark, { type TypeTone } from "./TypeMark.svelte";

  /**
   * One row of a review queue's list (the duplicate review's groups, UI-SPEC §5): the type
   * diamond, a name over a mono line saying what kind of item it is, and at its end either a
   * quiet count (`×3`) while it is open or its outcome once decided (`✓ kept both`).
   *
   * `active` is the row the pane shows — the overlay fill with a 3 px gold left edge, the name
   * brighter; a `decided` row that is not active is drawn at 60 %, its outcome in the muted
   * colour. The row is an `option` of its list: the list owns the keys (one tab stop, ↑ ↓) and
   * gives the active row `tabindex="0"`; the keyboard focus ring is drawn inside the row, because
   * the list clips what is outside it.
   * `nameAttrs`, `kindAttrs`, `endAttrs` reach the parts (the contract gate marks them).
   */
  let {
    name,
    kind,
    end,
    tone,
    active = false,
    decided = false,
    nameAttrs = {},
    kindAttrs = {},
    endAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    name: string;
    kind: string;
    /** The count while open, the outcome once decided. */
    end: string;
    tone: TypeTone;
    active?: boolean;
    decided?: boolean;
    nameAttrs?: Record<`data-${string}`, string | undefined>;
    kindAttrs?: Record<`data-${string}`, string | undefined>;
    endAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<div class="row" class:active class:decided role="option" aria-selected={active} {...rest}>
  <TypeMark {tone} />
  <div class="text">
    <div class="name"><span {...nameAttrs}>{name}</span></div>
    <div class="kind"><span {...kindAttrs}>{kind}</span></div>
  </div>
  <span class="end" {...endAttrs}>{end}</span>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-9);
    padding: var(--space-7) var(--space-10);
    border-left: var(--bw-3) solid transparent;
    border-radius: var(--r-6);
    cursor: pointer;
    outline: none;
  }

  .row:hover {
    background: var(--ls-surface-raised);
  }

  .active {
    background: var(--ls-surface-raised);
    border-left-color: var(--ls-gold);
  }

  .decided:not(.active) {
    opacity: var(--op-60);
  }

  /* Inside the row: the list clips what is outside it (DESIGN-GUIDELINES §9). */
  .row:focus-visible {
    box-shadow: var(--ring-inset-focus) !important;
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .name,
  .kind {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text-muted);
  }

  .active .name {
    color: var(--ls-text);
  }

  .kind {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .end {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }

  .decided .end {
    color: var(--ls-text-muted);
  }
</style>
