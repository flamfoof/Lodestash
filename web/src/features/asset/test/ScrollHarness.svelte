<script lang="ts">
  // Test fixture: the list inside a scroller, as the Library's body holds it (`overflow-y: auto`).
  import { PROJECT, SIZE_THRESHOLDS, TRAITS } from "../../../fixtures/library";
  import type { Selection } from "../../../state/selection.svelte";
  import AssetGrid from "../AssetGrid.svelte";
  import type { AssetSummary } from "../model";

  let { assets, selection }: { assets: AssetSummary[]; selection: Selection } = $props();
</script>

<div data-scroller style="overflow-y: auto">
  <AssetGrid {assets} {selection} project={PROJECT} traits={TRAITS} thresholds={SIZE_THRESHOLDS} layout="list" />
</div>
