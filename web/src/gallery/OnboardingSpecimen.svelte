<script lang="ts">
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { appraisalLines, cacheCaption, sourceLines } from "../features/onboarding/onboarding";
  import Onboarding from "../features/onboarding/Onboarding.svelte";
  import { shellData } from "../fixtures/library";

  /*
   * The first-run panel over the Library's shell, on the prototype's two sources — what the gate
   * measures against the contract state `onboarding` (`gallery.html#onboarding`): the Unity cache
   * auto-detected and a folder, as `sourceLines` draws them from `unity_cache_candidates` and
   * `list_sources`. The prototype's "Existing index found" line is not drawn (DEVIATIONS.md).
   */
  const shell: ShellData = shellData();
  const rows = sourceLines(
    [{ id: 2, name: "Asset library folder", kind: "folder", root_path: "G:/GameDev/AssetLibrary", state: "available", watch_enabled: true, asset_count: 4, last_seen_at: null, last_scanned_at: null, excludes: 0, missing: 0 }],
    [{ path: "C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x", packs: 3 }],
    [],
  );
  const lines = appraisalLines({ auto_identify: true, api_tagging_enabled: false }, null);
</script>

<Shell data={shell}><div></div></Shell>
<Onboarding
  open
  {rows}
  caption={cacheCaption([{ path: "C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x", packs: 3 }])}
  scanLabel="⌕ Scan 1 new source"
  canScan
  appraise={{ on: true, ...lines }}
  anchored
/>
