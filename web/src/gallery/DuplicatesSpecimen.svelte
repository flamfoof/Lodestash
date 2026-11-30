<script lang="ts">
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import type { AssetSummary } from "../features/asset/model";
  import { tagsToMerge } from "../features/duplicates/duplicates";
  import { decided, mergeQueue, nextOpen, pendingOf, type QueueEntry } from "../features/duplicates/queue";
  import type { DuplicateGroup } from "../api/generated";
  import { ASSETS, COPIES, DUPLICATE_GROUPS, shellData } from "../fixtures/library";
  import DuplicatesScreen from "../screens/DuplicatesScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Duplicates in the shell, on the prototype's data — the review queue as the gate measures it
   * against the contract (`gallery.html#duplicates`, `#duplicates-three`, `#duplicates-done`): the
   * prototype's four groups, Rock_Mossy_03 / Rock_Mossy_L first.
   *
   * The only owner of data on the page, standing in for the engine: a decision changes its copy,
   * and the queue's rows follow as they follow the engine's answers in the app.
   */
  let { state: start = "open" }: { state?: "open" | "three" | "done" } = $props();

  const all = [...ASSETS, ...COPIES];
  const asset = (id: number) => all.find((a) => a.id === id)! as AssetSummary;
  type Group = Omit<DuplicateGroup, "assets"> & { assets: AssetSummary[] };

  let open = $state.raw<Group[]>(
    DUPLICATE_GROUPS.map((g) => ({ kind: g.kind, key: g.key, reason: g.reason, similarity: g.similarity, keeper_id: g.members[0], cross_pack: true, size_bytes: asset(g.members[0]).size_bytes, dismissed: false, assets: g.members.map(asset) })),
  );
  let rows = $state.raw<QueueEntry<Group>[]>([]);
  let active = $state<string | null>(null);
  let side = $state<number | null>(null);
  let said = $state<string | null>(null);

  const libraries = Object.fromEntries(all.map((a) => [a.id, (a as (typeof ASSETS)[number]).library.name]));

  /** A member decided: it leaves its group as the engine lists it; the cursor moves on when the group closes. */
  function decide(group: Group, member: AssetSummary, how: "kept" | "removed") {
    const id = `${group.kind}:${group.key}`;
    open = open.flatMap((g) => {
      if (g.key !== group.key) return [g];
      const left = g.assets.filter((a) => a.id !== member.id);
      return left.length < 2 ? [] : [{ ...g, assets: left }];
    });
    const was = rows.find((r) => r.id === id);
    rows = mergeQueue(decided(rows, id, member.id, how), open);
    if (was?.outcome === null && rows.find((r) => r.id === id)?.outcome !== null) active = nextOpen(rows, id) ?? id;
    side = null;
  }

  /** The state the page opens in: as opened; one decided and ↓ to the larger group; all decided. */
  function begin(state: typeof start) {
    rows = mergeQueue([], open);
    active = rows[0].id;
    if (state === "open") return;
    const keepAll = (key: string) => {
      const g = open.find((x) => x.key === key)!;
      for (const m of pendingOf(g)) decide(open.find((x) => x.key === key)!, m, "kept");
    };
    keepAll("g1");
    if (state === "three") active = rows[2].id;
    else for (const key of ["g2", "g3", "g4"]) keepAll(key);
  }
  // svelte-ignore state_referenced_locally
  begin(start);

  const shell: ShellData = $derived({ ...shellData(), route: "duplicates", badges: { ...shellData().badges, duplicates: rows.filter((r) => r.outcome === null).length } });

  $effect(() => {
    // `#duplicates-three` is reached by ↓ in the prototype: the row has the keyboard's focus.
    if (start === "three") document.querySelector<HTMLElement>('[data-group="near:g3"]')?.focus();
  });
</script>

<Shell data={shell}>
  <DuplicatesScreen
    {rows}
    {active}
    {side}
    {libraries}
    onactive={(id) => {
      active = id;
      side = null;
    }}
    onside={(id) => (side = id)}
    onkeep={(g, m) => {
      decide(g, m, "kept");
      said = "Kept both";
    }}
    onmerge={(g, m) => {
      const tags = tagsToMerge({ keeper_id: g.keeper_id, assets: g.assets.filter((a) => a.id === g.keeper_id || a.id === m.id) });
      said = tags.length === 0 ? "Nothing to merge — the keeper already has every tag" : `Merged ${tags.length} ${tags.length === 1 ? "tag" : "tags"} onto the keeper`;
    }}
    ontrash={(g, m) => {
      decide(g, m, "removed");
      said = `Removed ${m.name}`;
    }}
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
