<script lang="ts">
  import type { DroppedSet } from "../api/generated";
  import DropView from "../features/drops/DropView.svelte";
  import LibrarySpecimen from "./LibrarySpecimen.svelte";

  /*
   * Drag-in over the Library — contract states `drop+over` (files over the window: the overlay)
   * and `drop+ask` (the question after a drop of the prototype's three paths: a new folder, a
   * folder already inside a library, a file). The drop is the desktop's, which a page never sees
   * (`app/DropFlow.svelte`): here it is handed in as `dropped_paths` would list it.
   */
  let { step }: { step: "over" | "ask" } = $props();

  const DROP: DroppedSet = {
    id: 1,
    items: [
      { path: "D:/Downloads/KenneyNature", verdict: "add", library: null },
      { path: "G:/GameDev/AssetLibrary/Synty", verdict: "inside", library: "Asset library folder" },
      { path: "D:/Downloads/rock_diffuse.png", verdict: "file", library: null },
    ],
    more: 0,
  };
  // svelte-ignore state_referenced_locally
  let shown = $state<DroppedSet | null>(step === "ask" ? DROP : null);
</script>

<LibrarySpecimen />
<DropView over={step === "over"} {shown} onreply={() => (shown = null)} />
