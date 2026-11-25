<script lang="ts">
  import { onMount } from "svelte";
  import type { TraitDef } from "../api/generated";
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import MappingTab from "../features/traits/MappingTab.svelte";
  import { rawTags } from "../features/traits/traits";
  import { ASSETS, TRAITS, shellData } from "../fixtures/library";
  import TraitsScreen, { type TraitsTab } from "../screens/TraitsScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Traits in the shell, on the prototype's vocabulary — what the gate measures against the
   * contract state `traits` (`gallery.html#traits`). The tags to promote are the fixture's asset
   * tags that are not traits, most used first, as `list_traits.tags` answers them; the Mapping tab
   * is drawn over a small made-up mapping library.
   */
  /** `ask`: hero-prop's ✕ pressed as the page loads — the destructive confirm (contract state `traits+ask`). */
  let { tab = "traits", ask = false }: { tab?: TraitsTab; ask?: boolean } = $props();
  onMount(() => {
    if (ask) document.querySelector<HTMLButtonElement>('button[aria-label="Remove the trait hero-prop"]')?.click();
  });

  const shell: ShellData = { ...shellData(), route: "traits" };
  // svelte-ignore state_referenced_locally
  let current = $state<TraitsTab>(tab);
  let traits = $state<TraitDef[]>(TRAITS.map((t) => ({ ...t })));
  const names = new Set(TRAITS.map((t) => t.name));
  const counts = new Map<string, { manual: number; ai: number }>();
  for (const a of ASSETS)
    for (const t of a.tags) {
      if (names.has(t.value)) continue;
      const c = counts.get(t.value) ?? { manual: 0, ai: 0 };
      if (t.source === "ai") c.ai++;
      else c.manual++;
      counts.set(t.value, c);
    }
  const tags: TraitDef[] = [...counts]
    .map(([name, c], i) => ({ id: 100 + i, name, namespace: "free", scope: "any", usage: "", count: c.manual + c.ai, manual_count: c.manual, ai_count: c.ai }))
    .sort((a, b) => b.count - a.count);
  const detail = {
    taxonomy: { id: 1, name: "Studio", is_active: true, version: 3 },
    categories: [
      { id: 1, label: "Environment", path: "Environment" },
      { id: 2, label: "Foliage", path: "Environment/Foliage" },
      { id: 3, label: "Props", path: "Props" },
    ],
    rules: [{ id: 1, category_id: 2, category_path: "Environment/Foliage", enabled: true, match_type: "exact_tag", pattern: "free:moss", priority: 100 }],
  };
  let said = $state<string | null>(null);
  const set = (id: number, patch: Partial<TraitDef>) => (traits = traits.map((t) => (t.id === id ? { ...t, ...patch } : t)));
</script>

{#snippet mapping()}
  <MappingTab taxonomies={[detail.taxonomy]} {detail} raw={rawTags(traits, tags, detail.rules)} onapply={(t: { name: string }) => (said = `Apply · ${t.name}`)} />
{/snippet}

<Shell data={shell}>
  <TraitsScreen
    tab={current}
    {traits}
    {tags}
    {mapping}
    ontab={(t) => (current = t)}
    oncreate={({ name }) => {
      said = `Add · ${name}`;
      return true;
    }}
    onteach={(t, on) => set(t.id, { teach: on })}
    onfind={(t) => (said = `Find · ${t.name}`)}
    onstyle={(t, style) => set(t.id, style)}
    ondelete={(t) => (traits = traits.filter((x) => x.id !== t.id))}
    onpromote={(t) => (said = `Promote · ${t.name}`)}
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
