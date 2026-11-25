<script lang="ts" generics="T">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * Where a browse view is, as the path down to it (the Folders view's "All libraries / Asset
   * Store / RPG SFX"): each level above is a link in the muted text that turns gold under the
   * pointer, the level the view is in is bold and not a link (`aria-current="location"`), and a
   * dim `/` stands between them. `hint` is a quiet line at the row's far end (the key that goes
   * up a level). `anchors` marks the contract's anchors: the first crumb and the current one.
   */
  let {
    crumbs,
    current,
    hint,
    anchors,
    onpick,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    crumbs: readonly { label: string; value: T }[];
    /** The index of the level the view is in; the last when not given. */
    current?: number;
    hint?: string;
    anchors?: { first?: string; here?: string };
    onpick?: (value: T) => void;
  } = $props();

  const at = $derived(current ?? crumbs.length - 1);
</script>

<nav class="crumbs" {...rest}>
  {#each crumbs as crumb, i (i)}
    {#if i > 0}<span class="sep" aria-hidden="true">/</span>{/if}
    {#if i === at}
      <span class="here" aria-current="location" data-anchor={anchors?.here}>{crumb.label}</span>
    {:else}
      <button type="button" class="crumb" data-anchor={i === 0 ? anchors?.first : undefined} onclick={() => onpick?.(crumb.value)}>{crumb.label}</button>
    {/if}
  {/each}
  {#if hint}<span class="hint">{hint}</span>{/if}
</nav>

<style>
  .crumbs {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-6);
    min-width: 0;
    font-size: var(--fs-12);
  }

  .crumb {
    color: var(--ls-text-muted);
    transition: color var(--dur-120) ease;
  }

  .crumb:hover {
    color: var(--ls-gold);
  }

  .here {
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .sep {
    color: var(--ls-text-dim);
  }

  .hint {
    margin-left: auto;
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }
</style>
