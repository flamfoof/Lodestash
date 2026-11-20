<script lang="ts">
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import type { AssetSummary } from "../features/asset/model";
  import { duplicatesOf, tagsToMerge } from "../features/duplicates/duplicates";
  import { ASSETS, shellData } from "../fixtures/library";
  import DuplicatesScreen from "../screens/DuplicatesScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Duplicates in the shell, on the prototype's data — what the gate measures against the contract
   * state `duplicates` (`gallery.html#duplicates`): one group, Rock_Mossy_03 (the keeper) and
   * Rock_Mossy_L, "perceptual hash · 96% similar · different packs".
   *
   * The only owner of data on the page, standing in for the engine: a decision changes its copy.
   * Keep both works here — the specimen stands in for every operation, as the Library's does.
   */
  const asset = (id: number) => ASSETS.find((a) => a.id === id)! as AssetSummary;

  let groups = $state([{ kind: "near", key: "g1", reason: "perceptual hash · 96% similar · different packs", keeper_id: 2, cross_pack: true, size_bytes: asset(2).size_bytes, assets: [asset(2), asset(19)] }]);
  let reviewed = $state(0);
  let said = $state<string | null>(null);

  const shell: ShellData = { ...shellData(), route: "duplicates" };
  type Group = (typeof groups)[number];
  const resolve = (group: Group, message: string) => {
    groups = groups.filter((g) => g.key !== group.key);
    reviewed++;
    said = message;
  };
</script>

<Shell data={shell}>
  <DuplicatesScreen
    {groups}
    {reviewed}
    onkeep={(group) => resolve(group, "Kept both")}
    onmerge={(group) => {
      const tags = tagsToMerge(group);
      groups = groups.map((g) => (g.key === group.key ? { ...g, assets: g.assets.map((a) => (a.id === g.keeper_id ? { ...a, tags: [...a.tags, ...tags.map((t) => ({ ...t, source: "manual", confidence: null }))] } : a)) } : g));
      said = tags.length === 0 ? "Nothing to merge — the keeper already has every tag" : `Merged ${tags.length} ${tags.length === 1 ? "tag" : "tags"} onto the keeper`;
    }}
    ontrash={(group) => resolve(group, `Moved ${duplicatesOf(group)[0].name} to Trash`)}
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
