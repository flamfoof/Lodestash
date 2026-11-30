<script lang="ts">
  // Test fixture: the grid between two buttons, so a test can see what Tab would and would not reach.
  import { PROJECT, SIZE_THRESHOLDS, TRAITS } from "../../../fixtures/library";
  import type { Selection } from "../../../state/selection.svelte";
  import type { AssetIntent } from "../actions";
  import AssetGrid from "../AssetGrid.svelte";
  import type { AssetSummary, PackageRef } from "../model";

  let {
    assets,
    selection,
    columns = 5,
    layout = "grid",
    matches = null,
    matchesRelative = false,
    onintent = () => {},
    onmenu = () => {},
    onpack = () => {},
    ontag = () => {},
    onedge,
  }: {
    assets: AssetSummary[];
    selection: Selection;
    columns?: number;
    layout?: "grid" | "list";
    matches?: ReadonlyMap<number, number> | null;
    matchesRelative?: boolean;
    onintent?: (intent: AssetIntent) => void;
    onmenu?: (asset: AssetSummary, at: { event?: MouseEvent; anchor?: HTMLElement }) => void;
    onpack?: (pack: PackageRef) => void;
    ontag?: (value: string) => void;
    onedge?: (dir: 1 | -1) => boolean;
  } = $props();
</script>

<button id="before">before</button>
<AssetGrid {assets} {selection} project={PROJECT} traits={TRAITS} thresholds={SIZE_THRESHOLDS} {columns} {layout} {matches} {matchesRelative} {onintent} {onmenu} {onpack} {ontag} {onedge} />
<button id="after">after</button>
