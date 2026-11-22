<script lang="ts">
  import { ApiError } from "../api/client";
  import type { CategoryRow, RuleRow, TaxonomyRow, TraitDef } from "../api/generated";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import MappingTab from "../features/traits/MappingTab.svelte";
  import { appliedLine, rawTags, rulePattern, type Scope } from "../features/traits/traits";
  import TraitsScreen, { type TraitsTab } from "../screens/TraitsScreen.svelte";
  import type { Services } from "./services.svelte";

  /**
   * Traits on the engine (UI-SPEC §9, §19): the Traits tab is `list_traits` (traits, and the tags
   * that are not traits yet) with `upsert_trait` (add, promote), `update_trait` (teach, colour,
   * icon) and `demote_trait`; the Mapping tab is `list_taxonomies` / `get_taxonomy` with the
   * taxonomy, category and rule writes and `apply_mapping`. A refused name — blank, taken, too long
   * — is the engine's words, said where it was typed; nothing here decides what a valid name is.
   */
  let { services, onfind }: { services: Services; onfind: (trait: TraitDef) => void } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const catalog = ["catalog"] as const;
  const writes = {
    upsert: opMutation(client, "upsert_trait", catalog),
    update: opMutation(client, "update_trait", catalog),
    demote: opMutation(client, "demote_trait", catalog),
    createTaxonomy: opMutation(client, "create_taxonomy", catalog),
    activate: opMutation(client, "set_active_taxonomy", catalog),
    deleteTaxonomy: opMutation(client, "delete_taxonomy", catalog),
    addCategory: opMutation(client, "add_category", catalog),
    renameCategory: opMutation(client, "rename_category", catalog),
    deleteCategory: opMutation(client, "delete_category", catalog),
    addRule: opMutation(client, "add_rule", catalog),
    deleteRule: opMutation(client, "delete_rule", catalog),
    apply: opMutation(client, "apply_mapping", catalog),
  };

  let tab = $state<TraitsTab>("traits");
  const library = useResource(cache, () => opResource(client, "list_traits", {}, catalog));
  const taxonomies = useResource(cache, () => (tab === "mapping" ? opResource(client, "list_taxonomies", {}, catalog) : null));
  let chosen = $state<number | null>(null);
  const shownId = $derived(chosen ?? taxonomies.data?.taxonomies.find((t) => t.is_active)?.id ?? taxonomies.data?.taxonomies[0]?.id ?? null);
  const detail = useResource(cache, () => (tab === "mapping" && shownId !== null ? opResource(client, "get_taxonomy", { taxonomy_id: shownId }, catalog) : null));

  let creating = $state(false);
  let createError = $state<string | null>(null);
  let busy = $state<number[]>([]);
  let mappingBusy = $state(false);
  let mappingErrors = $state<Partial<Record<"taxonomy" | "category" | "rule", string>>>({});

  /** A taken name is a `conflict`, a toast by policy: here it has a field to be said under, once. */
  const NAMED = { inline: ["conflict"] } as const;
  const refusal = (e: unknown): string | null => (e instanceof ApiError && (e.policy === "inline" || e.code === "conflict") ? e.message : null);

  /** Run a write; a refusal with nowhere else to be said is a toast. The answer, or null. */
  async function attempt<T>(work: () => Promise<T>): Promise<T | null> {
    try {
      return await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      return null;
    }
  }

  async function forTrait<T>(trait: TraitDef, work: () => Promise<T>): Promise<T | null> {
    busy = [...busy, trait.id];
    try {
      return await attempt(work);
    } finally {
      busy = busy.filter((id) => id !== trait.id);
    }
  }

  async function create(trait: { name: string; scope: Scope; usage: string }): Promise<boolean> {
    // UI-SPEC §9.1: dup-guarded. `upsert_trait` would take a trait's own name as an update.
    if ((library.data?.traits ?? []).some((t) => t.name === trait.name)) {
      createError = `"${trait.name}" is already a trait — style or teach it on its card`;
      return false;
    }
    creating = true;
    try {
      await mutations.run(writes.upsert, { value: trait.name, scope: trait.scope, usage: trait.usage || null, teach: false }, NAMED);
      createError = null;
      toasts.show(`❖ Added the trait "${trait.name}"`);
      return true;
    } catch (e) {
      const why = refusal(e);
      if (why === null && !(e instanceof ApiError)) throw e;
      createError = why;
      return false;
    } finally {
      creating = false;
    }
  }

  async function teach(trait: TraitDef, on: boolean) {
    if (await forTrait(trait, () => mutations.run(writes.update, { trait_id: trait.id, teach: on })))
      toasts.show(on ? `✦ "${trait.name}" is taught to the identifier — the next scan can tag with it` : `⏸ "${trait.name}" is paused — the identifier stops using it; its tags stay`, { tone: on ? "arcane" : "muted" });
  }

  async function style(trait: TraitDef, change: { color?: string; icon?: string }) {
    await forTrait(trait, () => mutations.run(writes.update, { trait_id: trait.id, ...change }));
  }

  async function demote(trait: TraitDef) {
    if (await forTrait(trait, () => mutations.run(writes.demote, { trait_id: trait.id }))) toasts.show(`"${trait.name}" is no longer a trait — the tags on assets are kept`, { tone: "muted" });
  }

  async function promote(tag: TraitDef) {
    if (await attempt(() => mutations.run(writes.upsert, { value: tag.name, namespace: tag.namespace }))) toasts.show(`✦ Promoted "${tag.name}" to a trait — ${tag.count} tagged`, { tone: "arcane" });
  }

  // ---- the mapping library ----

  /** A mapping write: its refusal said under the field it came from (`where`), or as a toast. */
  async function mappingWrite<T>(where: "taxonomy" | "category" | "rule" | null, work: () => Promise<T>): Promise<T | null> {
    mappingBusy = true;
    try {
      const done = await work();
      if (where) mappingErrors = { ...mappingErrors, [where]: undefined };
      return done;
    } catch (e) {
      const why = refusal(e);
      if (why === null && !(e instanceof ApiError)) throw e;
      if (where && why !== null) mappingErrors = { ...mappingErrors, [where]: why };
      else if (e instanceof ApiError && e.policy === "inline") toasts.error(e);
      return null;
    } finally {
      mappingBusy = false;
    }
  }

  async function createTaxonomy(name: string): Promise<boolean> {
    const done = await mappingWrite("taxonomy", () => mutations.run(writes.createTaxonomy, { name, activate: (taxonomies.data?.taxonomies.length ?? 0) === 0 }, NAMED));
    if (!done) return false;
    chosen = null;
    toasts.show(`Created the mapping library "${name}"`);
    return true;
  }

  async function addCategory(label: string, parent: CategoryRow | null): Promise<boolean> {
    if (shownId === null) return false;
    const done = await mappingWrite("category", () => mutations.run(writes.addCategory, { taxonomy_id: shownId, label, parent_id: parent?.id ?? null }, NAMED));
    return done !== null;
  }

  async function addRule(rule: { category_id: number; match_type: string; pattern: string; priority: number | null }): Promise<boolean> {
    if (shownId === null) return false;
    const known = [...(library.data?.traits ?? []), ...(library.data?.tags ?? [])];
    const pattern = rulePattern(rule.match_type, rule.pattern, known);
    const done = await mappingWrite("rule", () => mutations.run(writes.addRule, { taxonomy_id: shownId, ...rule, pattern }, NAMED));
    return done !== null;
  }

  async function apply(taxonomy: TaxonomyRow) {
    const done = await mappingWrite(null, () => mutations.run(writes.apply, { taxonomy_id: taxonomy.id }));
    if (!done) return;
    const said = appliedLine(taxonomy.name, done.data);
    toasts.show(said.line, { tone: said.skipped ? "warning" : "success" });
  }
</script>

{#snippet mapping()}
  <MappingTab
    taxonomies={taxonomies.data?.taxonomies ?? []}
    detail={detail.data ?? null}
    loading={taxonomies.data === undefined || (shownId !== null && detail.data === undefined)}
    raw={rawTags(library.data?.traits ?? [], library.data?.tags ?? [], detail.data?.rules ?? [])}
    busy={mappingBusy}
    errors={mappingErrors}
    onselect={(id) => (chosen = id)}
    oncreate={createTaxonomy}
    onactivate={(id) => void mappingWrite(null, () => mutations.run(writes.activate, { taxonomy_id: id }))}
    ondelete={(t) => {
      chosen = null;
      void mappingWrite(null, () => mutations.run(writes.deleteTaxonomy, { taxonomy_id: t.id }));
    }}
    onaddcategory={addCategory}
    onrenamecategory={(c, label) => void mappingWrite("category", () => mutations.run(writes.renameCategory, { category_id: c.id, label }, NAMED))}
    ondeletecategory={(c) => void mappingWrite(null, () => mutations.run(writes.deleteCategory, { category_id: c.id }))}
    onaddrule={addRule}
    ondeleterule={(r: RuleRow) => void mappingWrite(null, () => mutations.run(writes.deleteRule, { rule_id: r.id }))}
    onapply={(t) => void apply(t)}
  />
{/snippet}

<TraitsScreen
  {tab}
  traits={library.data?.traits ?? []}
  tags={library.data?.tags ?? []}
  loading={library.data === undefined && library.error === null}
  failure={library.data === undefined ? (library.error?.message ?? null) : null}
  {creating}
  {createError}
  {busy}
  {mapping}
  ontab={(t) => (tab = t)}
  oncreate={create}
  onteach={(t, on) => void teach(t, on)}
  onfind={onfind}
  onstyle={(t, s) => void style(t, s)}
  ondelete={(t) => void demote(t)}
  onpromote={(t) => void promote(t)}
  onretry={() => void library.refetch()}
/>
