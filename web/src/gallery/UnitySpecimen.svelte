<script lang="ts">
  import type { DiscoveredPackage, PackageRow, PackDirNode, PackEntry } from "../api/generated";
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { LIBRARIES, UNITY_ROWS, shellData } from "../fixtures/library";
  import UnityScreen from "../screens/UnityScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Unity Assets in the shell, on the prototype's two archives — what the gate measures against
   * the contract state `unity` (`gallery.html#unity`; `#unity-empty` has none). ＋ Add Unity
   * packages… opens the import dialog on a made-up discovery.
   */
  let { empty = false }: { empty?: boolean } = $props();

  const shell: ShellData = { ...shellData(), route: "unity" };
  const caches = [{ id: 3, name: LIBRARIES[2].name, kind: "asset_store_cache", state: "available", root_path: "C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x", asset_count: 8, watch_enabled: true }];
  const found: DiscoveredPackage[] = [
    { abs_path: "D:/Packs/Stylized Trees.unitypackage", name: "Stylized Trees", publisher: "Lowpoly Co", version: "2.1", assets: 84, size_bytes: 52_428_800, group: "", category: "3D Models" },
    { abs_path: "D:/Packs/POLYGON City Pack.unitypackage", name: "POLYGON City Pack", publisher: "Synty Studios", version: "1.14", assets: 1240, size_bytes: 432_013_312, group: "", duplicate_of: "POLYGON - City Pack" },
  ];
  let discovered = $state<{ folder: string; found: DiscoveredPackage[] } | null>(null);
  let said = $state<string | null>(null);
  /** Open →: the pack browser over a made-up archive listing; a folder narrows it as the engine would. */
  let open = $state<PackageRow | null>(null);
  let folder = $state<string | null>(null);
  const entries: PackEntry[] = [
    { guid: "0a1b", pathname: "Assets/PolygonCity/Models/Buildings/SM_Bld_Tavern_01.fbx", size_bytes: 2_411_724, extracted: true, asset_id: 5, media_type: "model_3d" },
    { guid: "0a1c", pathname: "Assets/PolygonCity/Models/Buildings/SM_Bld_Shop_02.fbx", size_bytes: 1_843_200, extracted: false, media_type: "model_3d" },
    { guid: "0a1e", pathname: "Assets/PolygonCity/Scripts/DoorOpener.cs", size_bytes: 2_048, extracted: false, media_type: null },
    { guid: "0a1d", pathname: "Assets/PolygonCity/Textures/PolygonCity_Texture_01.png", size_bytes: 4_194_304, extracted: false, media_type: "texture", width_px: 2048, height_px: 2048 },
  ];
  const folders: PackDirNode[] = [
    { path: "Assets", name: "Assets", depth: 1, direct: 0, recursive: 4, has_children: true },
    { path: "Assets/PolygonCity", name: "PolygonCity", depth: 2, direct: 0, recursive: 4, has_children: true },
    { path: "Assets/PolygonCity/Models", name: "Models", depth: 3, direct: 0, recursive: 2, has_children: true },
    { path: "Assets/PolygonCity/Models/Buildings", name: "Buildings", depth: 4, direct: 2, recursive: 2, has_children: false },
    { path: "Assets/PolygonCity/Scripts", name: "Scripts", depth: 3, direct: 1, recursive: 1, has_children: false },
    { path: "Assets/PolygonCity/Textures", name: "Textures", depth: 3, direct: 1, recursive: 1, has_children: false },
  ];
  /** The entry shown in the preview pane: a model reaches the pack's texture, and one reference leaves the pack. */
  let shown = $state<PackEntry | null>(null);
  const dependencies = $derived(
    shown ? { guid: shown.guid, data: { package_id: 0, guid: shown.guid, entries: shown.media_type === "model_3d" ? [entries[3]] : [], outside: shown.media_type === "model_3d" ? 1 : 0, complete: true }, error: null } : null,
  );
  const listed = $derived(folder === null ? entries : entries.filter((e) => e.pathname?.startsWith(`${folder}/`)));
</script>

<Shell data={shell}>
  <UnityScreen
    packages={empty ? [] : UNITY_ROWS}
    candidates={[]}
    {caches}
    {discovered}
    onadd={() => (discovered = { folder: "D:/Packs", found })}
    browsing={open
      ? { pack: open, tree: { total: entries.length, folders }, entries: { package_id: open.id, total: listed.length, entries: listed, next_offset: null }, folder, offset: 0, error: null, busy: false, project: "MyRPG", dependencies }
      : null}
    previewOf={() => null}
    onfolder={(f) => (folder = f)}
    onshowentry={(entry) => (shown = entry)}
    onaddtoproject={(_pack, entry) => (said = `Add to project · ${entry.pathname?.split("/").pop()}`)}
    onopen={(pack) => {
      open = pack;
      folder = null;
    }}
    onclosepack={() => (open = null)}
    onlibrary={(pack) => (said = `Browse in Library · ${pack.name}`)}
    onextract={(_pack, guids) => (said = `Extract · ${guids.length} entries`)}
    onsynccache={() => (said = "Sync cache")}
    oncheck={() => (said = "Check again")}
    onimport={(_folder, packs) => {
      discovered = null;
      said = `Add · ${packs.map((p) => p.name).join(", ")}`;
    }}
    oncloseimport={() => (discovered = null)}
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
