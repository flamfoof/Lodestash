<script lang="ts">
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { appraisalLines, cacheCaption, scanLabel, scanSummary, sourceLines } from "../features/onboarding/onboarding";
  import Onboarding from "../features/onboarding/Onboarding.svelte";
  import { shellData } from "../fixtures/library";

  /*
   * The first-run panel over the Library's shell, as the prototype's first run is (plan
   * 2026-11-25-v2-designs-2 §2): the Unity cache found on disk and a folder chosen here, not
   * scanned yet, as `sourceLines` draws them from `unity_cache_candidates` and the pending paths.
   * What the gate measures, by `step`:
   * - `open` — contract state `onboarding` (`gallery.html#onboarding`): step 1 as it opens;
   * - `typed` — `onboarding+typed`: + Add another folder… where there is no folder dialog — the
   *   path field, focused;
   * - `scan` — `onboarding+scan`: step 2 with one of the two sources finished;
   * - `done`, `done-off` — `onboarding+done`, `onboarding+done+off`: every source ended — the
   *   arcane callout, or the amber one with appraisal on this machine switched off.
   */
  let { step = "open" }: { step?: "open" | "typed" | "scan" | "done" | "done-off" } = $props();

  const shell: ShellData = shellData();
  const cache = [{ path: "C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x", packs: 3 }];
  const pending = ["G:/GameDev/AssetLibrary"];
  const rows = sourceLines([], cache, pending);
  // svelte-ignore state_referenced_locally
  const appraising = step !== "done-off";
  // The prototype's first run has its models: the installed line (a profile's own answer needs `models_status`).
  const lines = { models: "The local models are installed — search by meaning runs on this machine.", cloud: appraisalLines({ auto_identify: appraising, api_tagging_enabled: false }, null).cloud };
  // svelte-ignore state_referenced_locally
  const scan =
    step === "scan"
      ? { title: "Scanning your libraries…", progress: 0.5, lines: ["✓ Scan Unity Asset Store cache — 11 assets indexed", "⟡ Scan AssetLibrary…"], summary: null }
      : step === "done" || step === "done-off"
        ? { title: "Scan complete.", progress: 1, lines: ["✓ Scan Unity Asset Store cache — 11 assets indexed", "✓ Scan AssetLibrary — 8 assets indexed"], summary: scanSummary(19, 2, appraising) }
        : null;
</script>

<Shell data={shell}><div></div></Shell>
<Onboarding
  open
  step={scan ? 2 : 1}
  {rows}
  caption={cacheCaption(cache)}
  scanLabel={scanLabel(pending.length, cache.length)}
  canScan
  typing={step === "typed"}
  appraise={{ on: appraising, ...lines }}
  {scan}
  anchored
/>
