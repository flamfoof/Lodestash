<script lang="ts">
  import type { PackageRow, PackDirNode } from "../api/generated";
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { PACKAGE_ROWS, SIZE_THRESHOLDS, packageDetails, shellData } from "../fixtures/library";
  import PackagesScreen from "../screens/PackagesScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Packages in the shell, on the prototype's data — what the gate measures against the contract
   * state `packages` (`gallery.html#packages`; `#packages-empty` has none). ◉ Stats opens the
   * modal over a made-up folder tree; the switches change the specimen's own copy.
   */
  let { empty = false }: { empty?: boolean } = $props();

  // svelte-ignore state_referenced_locally
  let rows = $state<PackageRow[]>(empty ? [] : PACKAGE_ROWS.map((r) => ({ ...r })));
  let open = $state<number | null>(null);
  const stats = $derived(rows.find((r) => r.id === open) ?? null);
  const folders: PackDirNode[] = [
    { path: "Models", name: "Models", depth: 1, direct: 1, recursive: 2, has_children: true },
    { path: "Models/Props", name: "Props", depth: 2, direct: 1, recursive: 1, has_children: false },
    { path: "Textures", name: "Textures", depth: 1, direct: 1, recursive: 1, has_children: false },
  ];
  const shell: ShellData = { ...shellData(), route: "packages" };
  let said = $state<string | null>(null);
  const set = (id: number, patch: Partial<PackageRow>) => (rows = rows.map((r) => (r.id === id ? { ...r, ...patch } : r)));
</script>

<Shell data={shell}>
  <PackagesScreen
    packages={rows}
    {stats}
    {folders}
    details={open === null ? null : packageDetails(open)}
    thresholds={SIZE_THRESHOLDS}
    ontag={(pack, tag) => (said = `Tag · ${tag} in ${pack.name}`)}
    onasset={(_pack, asset) => (said = `Select · ${asset.name}`)}
    onstats={(pack) => (open = pack.id)}
    onclosestats={() => (open = null)}
    onbrowse={(pack) => (said = `Browse · ${pack.name}`)}
    onpin={(pack, pinned) => set(pack.id, { pinned })}
    onkeep={(pack, keep_cached) => set(pack.id, { keep_cached })}
    onretarget={(pack) => (said = `Retarget · ${pack.name}`)}
    onextract={(pack) => (said = `Extract · ${pack.name}`)}
  />
</Shell>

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
