<script lang="ts">
  import type { DiscoveredPackage, JobRow, PackageRow, PackEntry } from "../api/generated";
  import JobsTray from "../features/jobs/JobsTray.svelte";
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { APPROVAL_JOB } from "../fixtures/approval";
  import { LIBRARIES, UNITY_ROWS, shellData } from "../fixtures/library";
  import { FIXTURE_MESHES } from "../fixtures/mesh";
  import { cityDependencies, cityEntries, cityEntry, cityHierarchy, cityPreview, cityText, cityTree, cityWave } from "../fixtures/packArchive";
  import { hasHierarchy, readableText } from "../features/unity/unity";
  import UnityScreen from "../screens/UnityScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Unity Assets in the shell, on the prototype's two archives — what the gate measures against
   * the contract state `unity` (`gallery.html#unity`; `#unity-empty` has none). ＋ Add Unity
   * packages… opens the import dialog on a made-up discovery.
   *
   * `pack` opens the City Pack's browser on the prototype's sample archive (fixtures/packArchive),
   * in one of the six drawn states (plan 2026-11-25-v2-designs-2 §1): `open` as it opens; `model`
   * with two entries ticked and SM_Prop_Streetlight.fbx shown; `image` narrowed to Textures with an
   * extracted texture shown; `sound` and `nopreview` (the readme PDF, designs 9) on an entry each;
   * `prefab` and `script` with the prefab's hierarchy and CameraOrbit.cs's text listed (designs
   * 9); `synced` with ↻ Sync's toast up; `added` the prefab after ⇢ Add to project — its row not
   * importable (designs 8 §4).
   */
  let {
    empty = false,
    pack = null,
    jobs = null,
  }: {
    empty?: boolean;
    pack?: "open" | "model" | "image" | "sound" | "nopreview" | "prefab" | "script" | "added" | "synced" | null;
    /**
     * The jobs dock over the browser (designs 2 §13): two entries ticked and ▶ Extract selected
     * pressed — the job one of its two entries in (`running`), ended (`done`), stopped half-way;
     * or (`waiting`, R9) an agent's request waiting for the person, with Review….
     */
    jobs?: "running" | "done" | "stopped" | "waiting" | null;
  } = $props();

  const JOB: JobRow = { job_id: "x1", kind: "unpack", label: "Extract 2 entries · POLYGON - City Pack", origin: "user", state: "running", done: 1, total: 2, cancellable: true };
  // svelte-ignore state_referenced_locally
  const jobRows = jobs === "waiting" ? { active: [APPROVAL_JOB], finished: [] } : jobs === "running" ? { active: [JOB], finished: [] } : jobs === "done" ? { active: [], finished: [{ ...JOB, state: "done", done: 2, changed: 2 }] } : jobs === "stopped" ? { active: [], finished: [{ ...JOB, state: "cancelled", changed: 1 }] } : null;

  const shell: ShellData = { ...shellData(), route: "unity" };
  const caches = [{ id: 3, name: LIBRARIES[2].name, kind: "asset_store_cache", state: "available", root_path: "C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x", asset_count: 8, watch_enabled: true }];
  const found: DiscoveredPackage[] = [
    { abs_path: "D:/Packs/Stylized Trees.unitypackage", name: "Stylized Trees", publisher: "Lowpoly Co", version: "2.1", assets: 84, size_bytes: 52_428_800, group: "", category: "3D Models" },
    { abs_path: "D:/Packs/POLYGON City Pack.unitypackage", name: "POLYGON City Pack", publisher: "Synty Studios", version: "1.14", assets: 1240, size_bytes: 432_013_312, group: "", duplicate_of: "POLYGON - City Pack" },
  ];
  const START: Record<string, { folder?: string; ticked?: string[]; shown?: string }> = {
    open: {},
    synced: {},
    model: { ticked: ["amb_city_traffic_loop.wav", "sfx_car_horn_01.wav"], shown: "SM_Prop_Streetlight.fbx" },
    image: { folder: "Assets/PolygonCity/Textures", shown: "PolygonCity_Texture_01.png" },
    sound: { shown: "amb_city_traffic_loop.wav" },
    nopreview: { folder: "Assets/PolygonCity/Documentation", shown: "PolygonCity_Readme.pdf" },
    prefab: { folder: "Assets/PolygonCity/Prefabs", shown: "SM_Bld_Skyscraper_01.prefab" },
    script: { folder: "Assets/PolygonCity/Scripts", shown: "CameraOrbit.cs" },
    added: { folder: "Assets/PolygonCity/Prefabs", shown: "SM_Bld_Skyscraper_01.prefab" },
  };
  // svelte-ignore state_referenced_locally
  const start = pack ? START[pack] : null;
  const initial = start ? { ticked: (start.ticked ?? []).map((n) => cityEntry(n).guid), shown: start.shown ? cityEntry(start.shown) : null } : undefined;

  let discovered = $state<{ folder: string; found: DiscoveredPackage[] } | null>(null);
  // svelte-ignore state_referenced_locally
  let said = $state<{ message: string; tone: "gold" | "success" } | null>(pack === "synced" ? { message: "↻ Synced POLYGON - City Pack: 1,318 entries · nothing new", tone: "success" } : null);
  /** Open →: the pack browser on the sample archive; a folder narrows it and a page steps it as the engine would. */
  // svelte-ignore state_referenced_locally
  let open = $state<PackageRow | null>(pack ? UNITY_ROWS[0] : null);
  let folder = $state<string | null>(start?.folder ?? null);
  let offset = $state(0);
  let shown = $state<PackEntry | null>(initial?.shown ?? null);
  /** What ⇢ Add to project could not carry, as the engine's `not_importable_guids` would say it. */
  // svelte-ignore state_referenced_locally
  let notImportable = $state<string[]>(pack === "added" ? [cityEntry("SM_Bld_Skyscraper_01.prefab").guid] : []);
  const say = (message: string) => (said = { message, tone: "gold" });
</script>

<Shell data={shell}>
  {#snippet dock()}
    {#if jobRows}<JobsTray active={jobRows.active} finished={jobRows.finished} onstop={() => say("Stop")} onreview={() => say("Review…")} ondismiss={() => say("dismiss")} />{/if}
  {/snippet}
  <UnityScreen
    packages={empty ? [] : UNITY_ROWS}
    candidates={[{ path: "D:/UnityCache/Asset Store-5.x", packs: 2 }]}
    onusecache={(c) => say(`Use as a library · ${c.path}`)}
    {caches}
    {discovered}
    onadd={() => (discovered = { folder: "D:/Packs", found })}
    browsing={open
      ? {
          pack: open,
          tree: cityTree,
          entries: cityEntries(open.id, folder, offset),
          folder,
          offset,
          error: null,
          busy: false,
          project: "MyRPG",
          dependencies: shown ? { guid: shown.guid, data: cityDependencies(open.id, shown), error: null } : null,
          wave: shown?.media_type === "audio" ? { guid: shown.guid, data: cityWave(shown), error: null } : null,
          hierarchy: shown && hasHierarchy(shown) ? { guid: shown.guid, data: cityHierarchy(open.id, shown), error: null } : null,
          text: shown && readableText(shown) ? { guid: shown.guid, data: cityText(open.id, shown), error: null } : null,
          notImportable,
          initial,
        }
      : null}
    previewOf={cityPreview}
    meshes={FIXTURE_MESHES}
    onfolder={(f) => {
      folder = f;
      offset = 0;
    }}
    onpage={(o) => (offset = o)}
    onshowentry={(entry) => (shown = entry)}
    onaddtoproject={(_pack, entry) => {
      say(`Add to project · ${entry.pathname?.split("/").pop()}`);
      if (!entry.media_type) notImportable = [...notImportable, entry.guid];
    }}
    onopen={(p) => {
      open = p;
      folder = null;
      offset = 0;
    }}
    onclosepack={() => (open = null)}
    onsync={(p) => (said = { message: `↻ Synced ${p.name}: 1,318 entries · nothing new`, tone: "success" })}
    onlibrary={(p) => say(`Browse in Library · ${p.name}`)}
    onextract={(_pack, guids) => say(`Extract · ${guids.length} entries`)}
    onsynccache={() => say("Sync cache")}
    oncheck={() => say("Check again")}
    onimport={(_folder, packs) => {
      discovered = null;
      say(`Add · ${packs.map((p) => p.name).join(", ")}`);
    }}
    oncloseimport={() => (discovered = null)}
  />
</Shell>

{#if said}
  <div class="said">
    <Toast tone={said.tone} message={said.message} anchor="toast" ondismiss={() => (said = null)} />
  </div>
{/if}

<style>
  /* The specimen's own feedback (UI-SPEC §18), where the app's toasts stand. */
  .said {
    position: fixed;
    right: calc(var(--tray-w) + var(--space-32));
    bottom: var(--space-16);
    z-index: var(--z-toast);
  }
</style>
