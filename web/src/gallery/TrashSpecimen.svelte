<script lang="ts">
  import { untrack } from "svelte";
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import type { AssetDetail } from "../features/asset/model";
  import DeleteDialog from "../features/trash/DeleteDialog.svelte";
  import { deletedToast } from "../features/trash/trash";
  import { ASSETS, COPIES, LIBRARIES, shellData } from "../fixtures/library";
  import TrashScreen from "../screens/TrashScreen.svelte";
  import { Toast } from "../ui";

  /*
   * The Trash in the shell, on the prototype's data — what the gate measures against the contract
   * states `trash` (`gallery.html#trash`: Rock_Mossy_L removed, as the prototype's duplicate
   * review leaves it) and `trash+empty` (`#trash-empty`).
   *
   * Like the Library's specimen it is the only owner of data on the page, standing in for what
   * the app does on the engine: Restore and Delete change its copy, and the danger modal is the
   * real one, fed stand-in paths.
   */
  let { removed = [], packed = false }: { /** The assets in the Trash when the page loads. */ removed?: readonly number[]; /** They are inside a package: no file of their own to delete (contract state `trash+packed`). */ packed?: boolean } = $props();

  let trashed = $state<AssetDetail[]>(untrack(() => [...ASSETS, ...COPIES].filter((a) => removed.includes(a.id)).map((a) => ({ ...a, trashed: true, delete_blocked: packed ? "This asset is inside a package and has no file of its own to delete." : a.delete_blocked }))));
  let deleting = $state<AssetDetail | null>(null);
  let said = $state<string | null>(null);

  const shell = $derived<ShellData>({ ...shellData(), route: "trash", badges: { identify: 5, duplicates: 0, trash: trashed.length } });
  const libraries = Object.fromEntries(LIBRARIES.map((l) => [l.id, l.name]));
  const drop = (id: number) => (trashed = trashed.filter((a) => a.id !== id));
</script>

<Shell data={shell}>
  <TrashScreen
    assets={trashed}
    {libraries}
    anchored
    onrestore={(asset) => {
      drop(asset.id);
      said = `Restored ${asset.name}`;
    }}
    ondelete={(asset) => (deleting = trashed.find((a) => a.id === asset.id) ?? null)}
  />
</Shell>

<DeleteDialog
  open={deleting !== null}
  names={deleting ? [deleting.name] : []}
  paths={deleting ? [`D:\\Libraries\\${deleting.library.name}\\${deleting.name}.${deleting.format}`] : undefined}
  onconfirm={() => {
    if (!deleting) return;
    said = deletedToast(1, deleting.name);
    drop(deleting.id);
    deleting = null;
  }}
  oncancel={() => (deleting = null)}
/>

{#if said}
  <div class="said">
    <Toast tone="gold" message={said} ondismiss={() => (said = null)} />
  </div>
{/if}

<style>
  /* The specimen's own feedback (UI-SPEC §18). */
  .said {
    position: fixed;
    right: var(--space-16);
    bottom: var(--space-16);
    z-index: var(--z-toast);
  }
</style>
