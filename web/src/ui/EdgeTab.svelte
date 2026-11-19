<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";

  /**
   * A side panel, collapsed: a 26 px tab down the frame's right edge that carries the panel's name
   * written vertically and a chevron pointing the way it opens (UI-SPEC §13 — the Inspector never
   * holds its column open to print an instruction). The surface and hairline are the panel's own,
   * so it reads as the panel's edge left in view.
   *
   * A `<button>` named by its label; `title` says what pressing it will show. Disabled when there
   * is nothing to reopen — it still marks where the panel is. `labelAttrs` reaches the label (the
   * contract measures it).
   */
  let {
    label,
    labelAttrs = {},
    ...rest
  }: HTMLButtonAttributes & {
    /** The panel's name, as written on the tab: capitals, as the prototype writes headings. */
    label: string;
    labelAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<button type="button" class="edge-tab" aria-expanded="false" {...rest}>
  <span class="label" {...labelAttrs}>{label}</span>
  <span class="caret"><Icon name="action-expand-closed" size="11" /></span>
</button>

<style>
  .edge-tab {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-8);
    width: var(--inspector-tab-w);
    height: 100%;
    padding: var(--space-14) 0;
    background: var(--ls-surface);
    border-left: 1px solid var(--ls-border);
    color: var(--ls-text-dim);
    user-select: none;
    transition: color var(--dur-120) ease;
  }

  .edge-tab:hover:not(:disabled) {
    color: var(--ls-text);
  }

  .label {
    writing-mode: vertical-rl;
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1_2);
  }

  /* The set's chevron points down; a quarter turn points it at the pane it opens over. */
  .caret {
    display: flex;
    transform: rotate(90deg);
  }
</style>
