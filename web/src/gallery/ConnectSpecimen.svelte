<script lang="ts">
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { noCandidatesLine, type ProjectCandidate } from "../features/projects/connect";
  import ConnectWizard from "../features/projects/ConnectWizard.svelte";
  import { shellData } from "../fixtures/library";

  /*
   * The Connect wizard over the Library's shell, on the prototype's three folders — what the gate
   * measures against the contract states `connect` (`gallery.html#connect`) and `connect+confirm`
   * (`#connect-confirm`, SpaceMiner picked). `#connect-none` is step 1 as the app draws it on a
   * profile that does not look (`project_candidates` `searched: false`): none, and the step says why.
   */
  let { step = "pick", none = false, refused = false }: { step?: "pick" | "confirm"; none?: boolean; refused?: boolean } = $props();

  const shell: ShellData = shellData();
  const CANDIDATES: ProjectCandidate[] = [
    { name: "SpaceMiner", path: "G:/Projects/SpaceMiner", unity: true, unity_version: "6000.0.32f1", pipeline: "urp" },
    { name: "CozyFarm", path: "G:/Projects/CozyFarm", unity: true, unity_version: "2022.3.14f1", pipeline: "built_in" },
    { name: "Blender_Exports", path: "G:/Projects/Blender_Exports", unity: false },
  ];
  let open = $state(true);
  // svelte-ignore state_referenced_locally
  let picked = $state<ProjectCandidate | null>(step === "confirm" ? CANDIDATES[0] : null);
  // `refused` (contract state `connect+refused`): a destination that leaves Assets/.
  // svelte-ignore state_referenced_locally
  let dest = $state(refused ? "../Shared/Art" : "Assets/Imported");
</script>

<Shell data={shell}><div></div></Shell>
<ConnectWizard
  bind:open
  bind:dest
  candidates={none ? [] : CANDIDATES}
  noCandidates={noCandidatesLine(false)}
  {picked}
  anchored
  onpick={(c) => (picked = c)}
  onbrowse={() => (picked = { name: "Platformer3D", path: "G:/Projects/Platformer3D", unity: true })}
  onback={() => (picked = null)}
  onconnect={() => (open = false)}
/>
