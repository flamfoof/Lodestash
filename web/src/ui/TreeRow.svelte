<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * A row in a hierarchy (packages by publisher, a pack's folders, a library's folders): indented
   * by `level`, with a disclosure chevron when it has children (`expanded` defined →
   * `aria-expanded`), an icon, the label, and a dim count. The chevron toggles (`ontoggle`); the
   * row selects (`onclick`).
   *
   * Two forms, one look. By default the row is a **button**, and → / ← on it toggle. As a
   * `treeitem` it is one item of an ARIA tree (the owner is the `role="tree"` and handles every
   * key — the APG tree pattern, `FolderTree.svelte`): a focusable `div` with that role, whose
   * `aria-level`, `aria-setsize`, `aria-posinset`, `aria-selected` and `tabindex` the owner gives.
   */
  let {
    label,
    level = 0,
    expanded,
    icon,
    count,
    current = false,
    treeitem = false,
    ontoggle,
    trailing,
    ...rest
  }: HTMLButtonAttributes & {
    label: string;
    level?: number;
    expanded?: boolean;
    icon?: IconName;
    count?: number | string;
    current?: boolean;
    /** One item of an ARIA tree whose owner handles the keys. */
    treeitem?: boolean;
    ontoggle?: () => void;
    trailing?: Snippet;
  } = $props();

  function onkeydown(event: KeyboardEvent) {
    if (treeitem || expanded === undefined || !ontoggle) return;
    if ((event.key === "ArrowRight" && !expanded) || (event.key === "ArrowLeft" && expanded)) {
      event.preventDefault();
      ontoggle();
    }
  }
</script>

{#snippet body()}
  <!-- The chevron is the pointer's toggle; → and ← on the row are the keyboard's. -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <span
    class="chevron"
    aria-hidden="true"
    onclick={(e) => {
      if (expanded === undefined) return;
      e.stopPropagation();
      ontoggle?.();
    }}
  >
    {#if expanded !== undefined}<Icon name={expanded ? "action-expand-open" : "action-expand-closed"} size="12" />{/if}
  </span>
  {#if icon}<Icon name={icon} size="16" />{/if}
  <span class="label">{label}</span>
  {#if count !== undefined}<span class="count">{count}</span>{/if}
  {@render trailing?.()}
{/snippet}

{#if treeitem}
  <!-- The tree that owns the item handles its keys (APG tree pattern); a click chooses it. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="tree-row" class:current style:--level={level} role="treeitem" aria-expanded={expanded} {...rest as Record<string, unknown>}>
    {@render body()}
  </div>
{:else}
  <button
    type="button"
    class="tree-row"
    class:current
    style:--level={level}
    aria-expanded={expanded}
    aria-current={current ? "true" : undefined}
    {onkeydown}
    {...rest}
  >
    {@render body()}
  </button>
{/if}

<style>
  .tree-row {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    width: 100%;
    padding: var(--space-5) var(--space-14) var(--space-5) calc(var(--space-14) + var(--level) * var(--space-14));
    border-left: var(--bw-2) solid transparent;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
    text-align: left;
  }

  /* A button already says it can be pressed; a tree item has to. */
  div.tree-row {
    cursor: pointer;
  }

  .tree-row:hover {
    color: var(--ls-text);
    background: var(--ls-surface-raised);
  }

  .current {
    color: var(--ls-text);
    border-left-color: var(--ls-gold);
    background: var(--ls-surface-raised);
  }

  .chevron {
    display: flex;
    width: var(--space-12);
    flex: none;
    color: var(--ls-text-dim);
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }
</style>
