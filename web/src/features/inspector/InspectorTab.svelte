<script lang="ts">
  import { EdgeTab } from "../../ui";

  /**
   * The Inspector with nothing selected (UI-SPEC §13): its 26 px edge tab. Selecting anything
   * opens the panel; the tab reopens it by hand on the asset it last described, so a panel closed
   * with ✕ or Escape is one press away. With nothing to go back to it still marks where the panel
   * is, and says how to open it.
   *
   * It holds nothing: `last` is the asset the owner would reopen, and pressing reports the wish.
   */
  let {
    last = null,
    anchored = false,
    onreopen,
  }: {
    /** What the panel last described, if that asset can still be shown. */
    last?: { name: string } | null;
    /** Mark the parts the contract gate measures. */
    anchored?: boolean;
    onreopen?: () => void;
  } = $props();
</script>

<EdgeTab
  label="INSPECTOR"
  title={last ? `Reopen the inspector — ${last.name}` : "Inspector — select an asset to open it"}
  disabled={!last}
  onclick={() => onreopen?.()}
  data-anchor={anchored ? "inspector.tab" : undefined}
  labelAttrs={{ "data-anchor": anchored ? "inspector.tab.label" : undefined }}
/>
