<script lang="ts">
  import type { Toasts } from "../state/toasts.svelte";
  import { Toast } from "../ui";

  /**
   * Where toasts are drawn (UI-SPEC §18): a column in the bottom-right corner, left of the staging
   * tray, newest at the bottom. Placement only — the look is `Toast`'s, the list is the store's.
   */
  let { toasts }: { toasts: Toasts } = $props();
</script>

<div class="toasts" data-toasts>
  {#each toasts.items as item, i (item.id)}
    <Toast
      anchor={i === 0 ? "toast" : undefined}
      message={item.message}
      tone={item.tone}
      action={item.action ? { label: item.action.label, onclick: () => toasts.act(item.id) } : undefined}
      ondismiss={() => toasts.dismiss(item.id)}
    />
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: calc(var(--tray-w) + var(--space-32));
    bottom: var(--space-16);
    z-index: var(--z-toast);
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: var(--space-8);
    /* The column is not a surface: clicks between toasts reach the page. */
    pointer-events: none;
  }
</style>
