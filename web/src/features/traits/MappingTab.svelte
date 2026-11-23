<script lang="ts">
  import type { CategoryRow, RuleRow, TaxonomyDetail, TaxonomyRow } from "../../api/generated";
  import { Badge, Button, ConfirmDialog, EmptyState, FormCard, Input, Select, Spinner, Text } from "../../ui";
  import { categoryTree, MATCH_TYPES, type RawTagRow } from "./traits";

  /**
   * The Mapping tab (UI-SPEC §9.2): the mapping library that sorts messy tags into clean
   * categories, without touching a tag. The taxonomy switcher (`● active`, `v<version>`, **+ New
   * taxonomy**, delete after asking); RAW TAGS with where an exact-tag rule sends each, or
   * `unmapped`; the CATEGORY TREE (add, add a child, rename in place, delete after asking); the
   * chosen category's RULES (add, delete); and **Apply**, which assigns categories to the library.
   *
   * It holds what is being typed and which category is chosen; the lists are the engine's and
   * every change is an intent. `errors` are the engine's refusals, said where they were typed.
   */
  let {
    taxonomies,
    detail = null,
    loading = false,
    raw = [],
    busy = false,
    errors = {},
    onselect,
    oncreate,
    onactivate,
    ondelete,
    onaddcategory,
    onrenamecategory,
    ondeletecategory,
    onaddrule,
    ondeleterule,
    onapply,
  }: {
    taxonomies: readonly TaxonomyRow[];
    /** The taxonomy shown, with its categories and rules; null while read. */
    detail?: TaxonomyDetail | null;
    loading?: boolean;
    raw?: readonly RawTagRow[];
    busy?: boolean;
    errors?: Partial<Record<"taxonomy" | "category" | "rule", string>>;
    onselect?: (id: number) => void;
    /** Resolves true when it was made: the field is then cleared. */
    oncreate?: (name: string) => Promise<boolean> | boolean | void;
    onactivate?: (id: number) => void;
    ondelete?: (taxonomy: TaxonomyRow) => void;
    onaddcategory?: (label: string, parent: CategoryRow | null) => Promise<boolean> | boolean | void;
    onrenamecategory?: (category: CategoryRow, label: string) => void;
    ondeletecategory?: (category: CategoryRow) => void;
    onaddrule?: (rule: { category_id: number; match_type: string; pattern: string; priority: number | null }) => Promise<boolean> | boolean | void;
    ondeleterule?: (rule: RuleRow) => void;
    onapply?: (taxonomy: TaxonomyRow) => void;
  } = $props();

  let newTaxonomy = $state("");
  let newCategory = $state("");
  let chosen = $state<number | null>(null);
  let renaming = $state<{ id: number; label: string } | null>(null);
  let renameDraft = $state("");
  let rule = $state({ match_type: "exact_tag", pattern: "", priority: "" });
  let asking = $state<{ kind: "taxonomy"; taxonomy: TaxonomyRow } | { kind: "category"; category: CategoryRow } | null>(null);

  const shown = $derived(detail?.taxonomy ?? null);
  const tree = $derived(detail ? categoryTree(detail.categories, detail.rules) : []);
  const category = $derived(detail?.categories.find((c) => c.id === chosen) ?? null);
  const rules = $derived(detail && chosen !== null ? detail.rules.filter((r) => r.category_id === chosen) : []);

  async function createTaxonomy(event: Event) {
    event.preventDefault();
    const name = newTaxonomy.trim();
    if (name && (await oncreate?.(name)) === true) newTaxonomy = "";
  }

  async function addCategory(event: Event, parent: CategoryRow | null) {
    event.preventDefault();
    const label = newCategory.trim();
    if (label && (await onaddcategory?.(label, parent)) === true) newCategory = "";
  }

  async function addRule(event: Event) {
    event.preventDefault();
    if (!category || !rule.pattern.trim()) return;
    const priority = rule.priority.trim() === "" ? null : Number(rule.priority);
    if ((await onaddrule?.({ category_id: category.id, match_type: rule.match_type, pattern: rule.pattern.trim(), priority: Number.isFinite(priority) ? priority : null })) === true) rule = { ...rule, pattern: "" };
  }

  function commitRename(event: Event) {
    event.preventDefault();
    const r = renaming;
    renaming = null;
    const label = renameDraft.trim();
    const target = detail?.categories.find((c) => c.id === r?.id);
    if (target && label && label !== target.label) onrenamecategory?.(target, label);
  }
</script>

<div class="mapping" data-mapping>
  <p class="intro"><Text variant="label">Rules that sort messy tags into your clean categories — swap whole vocabularies without touching a single tag.</Text></p>

  <form class="bar" onsubmit={createTaxonomy}>
    {#if taxonomies.length > 0 && shown}
      <Select label="Mapping library" value={String(shown.id)} options={taxonomies.map((t) => ({ value: String(t.id), label: `${t.name}${t.is_active ? " ● active" : ""}` }))} onchange={(v) => onselect?.(Number(v))} />
      <Text variant="count">v{shown.version}</Text>
      {#if !shown.is_active}<Button size="sm" disabled={busy} onclick={() => onactivate?.(shown.id)}>Make active</Button>{/if}
      <Button size="sm" variant="quiet-danger" disabled={busy} onclick={() => (asking = { kind: "taxonomy", taxonomy: shown })}>Delete…</Button>
    {/if}
    <span class="grow"></span>
    <Input label="New mapping library" hideLabel size="dense" placeholder="new library name…" maxlength={80} bind:value={newTaxonomy} disabled={busy} aria-invalid={errors.taxonomy ? "true" : undefined} />
    <Button size="sm" type="submit" disabled={busy || newTaxonomy.trim() === ""}>+ New taxonomy</Button>
  </form>
  {#if errors.taxonomy}<span role="alert"><Text variant="warning">{errors.taxonomy}</Text></span>{/if}

  {#if taxonomies.length === 0}
    <EmptyState icon="nav-mapping" title="No mapping library yet" line="Name one above: its categories and rules sort your tags; the tags themselves are never changed." />
  {:else if loading || !detail}
    <div class="waiting"><Spinner label="Loading the mapping library" size="24" /></div>
  {:else}
    <div class="panes">
      <FormCard heading="RAW TAGS" description="Your tags as they are, with the category an exact-tag rule sends each to.">
        <ul class="list" aria-label="Raw tags">
          {#each raw as tag (tag.name)}
            <li class="tag-row" data-raw-tag={tag.name}>
              <span class="tag-name">{tag.name}</span>
              <Text variant="count">{tag.count}</Text>
              {#if tag.mappedTo}<Text variant="note">→ {tag.mappedTo}</Text>{:else}<Badge tone="warning-line">unmapped</Badge>{/if}
            </li>
          {:else}
            <li><Text variant="note">No tags in use yet.</Text></li>
          {/each}
        </ul>
      </FormCard>

      <FormCard heading="CATEGORY TREE" description="Pick a category to see the rules that assign to it.">
        <form class="add" onsubmit={(e) => addCategory(e, null)}>
          <Input label="New category" hideLabel size="dense" placeholder={category ? `new category under ${category.label}…` : "new top-level category…"} maxlength={80} bind:value={newCategory} disabled={busy} />
          <Button size="sm" type="submit" disabled={busy || newCategory.trim() === ""}>+ Top level</Button>
          {#if category}<Button size="sm" disabled={busy || newCategory.trim() === ""} onclick={(e) => addCategory(e, category)}>+ Under {category.label}</Button>{/if}
        </form>
        {#if errors.category}<span role="alert"><Text variant="warning">{errors.category}</Text></span>{/if}
        <ul class="list" aria-label="Categories">
          {#each tree as node (node.category.id)}
            <li class="cat-row" style:--depth={node.depth} data-category={node.category.path}>
              {#if renaming?.id === node.category.id}
                <form class="rename" onsubmit={commitRename}>
                  <!-- svelte-ignore a11y_autofocus -->
                  <Input label="Rename {node.category.label}" hideLabel size="dense" bind:value={renameDraft} autofocus onkeydown={(e) => e.key === "Escape" && (renaming = null)} />
                  <Button size="sm" type="submit">Rename</Button>
                </form>
              {:else}
                <Button size="sm" variant={chosen === node.category.id ? "outline-gold" : "ghost"} aria-pressed={chosen === node.category.id} onclick={() => (chosen = chosen === node.category.id ? null : node.category.id)}>{node.category.label}</Button>
                <Text variant="note">{node.rules} {node.rules === 1 ? "rule" : "rules"}</Text>
                <span class="grow"></span>
                <Button size="sm" variant="ghost" aria-label="Rename {node.category.label}" onclick={() => {
                  renaming = { id: node.category.id, label: node.category.label };
                  renameDraft = node.category.label;
                }}>Rename</Button>
                <Button size="sm" variant="quiet-danger" aria-label="Delete {node.category.label}" onclick={() => (asking = { kind: "category", category: node.category })}>✕</Button>
              {/if}
            </li>
          {:else}
            <li><Text variant="note">No categories yet.</Text></li>
          {/each}
        </ul>
        {#if category}
          <section class="rules" aria-label="Rules for {category.path}">
            <Text variant="label">RULES · {category.path}</Text>
            {#each rules as r (r.id)}
              <div class="rule-row" data-rule={r.id}>
                <Badge tone="neutral">{r.match_type}</Badge>
                <span class="pattern">{r.pattern}</span>
                <Text variant="count">priority {r.priority}</Text>
                <span class="grow"></span>
                <Button size="sm" variant="quiet-danger" aria-label="Delete the rule {r.pattern}" onclick={() => ondeleterule?.(r)}>✕</Button>
              </div>
            {:else}
              <Text variant="note">No rule assigns to it yet.</Text>
            {/each}
            <form class="add" onsubmit={addRule}>
              <Select label="Match type" value={rule.match_type} options={MATCH_TYPES.map((m) => ({ value: m, label: m }))} onchange={(v) => (rule = { ...rule, match_type: v })} />
              <Input label="Pattern" hideLabel size="dense" placeholder="pattern — a tag, a glob, a regex…" bind:value={rule.pattern} disabled={busy} />
              <Input label="Priority" hideLabel size="dense" placeholder="priority (100)" inputmode="numeric" bind:value={rule.priority} disabled={busy} />
              <Button size="sm" type="submit" disabled={busy || rule.pattern.trim() === ""}>+ Add rule</Button>
            </form>
            {#if errors.rule}<span role="alert"><Text variant="warning">{errors.rule}</Text></span>{/if}
          </section>
        {/if}
      </FormCard>
    </div>
    <div class="apply">
      <Text variant="note">Apply assigns a category to every asset a rule matches — lower priority runs first; a category you set by hand is never replaced.</Text>
      {#if shown}<Button variant="primary" disabled={busy} onclick={() => onapply?.(shown)}>Apply {shown.name}</Button>{/if}
    </div>
  {/if}
</div>

<ConfirmDialog
  open={asking !== null}
  title={asking?.kind === "taxonomy" ? "Delete this mapping library?" : "Delete this category?"}
  message={asking?.kind === "taxonomy" ? `"${asking.taxonomy.name}", its categories and its rules will be deleted. Your tags are untouched.` : asking ? `"${asking.category.path}", what is under it and the rules that assign to it will be deleted. Your tags are untouched.` : ""}
  confirmLabel="Delete"
  destructive
  onconfirm={() => {
    const a = asking;
    asking = null;
    if (a?.kind === "taxonomy") ondelete?.(a.taxonomy);
    else if (a?.kind === "category") {
      if (chosen === a.category.id) chosen = null;
      ondeletecategory?.(a.category);
    }
  }}
  oncancel={() => (asking = null)}
/>

<style>
  /* Layout only. */
  .mapping {
    display: flex;
    flex-direction: column;
    gap: var(--space-12);
  }

  .intro {
    margin: 0;
  }

  .bar,
  .add,
  .rename,
  .tag-row,
  .cat-row,
  .rule-row,
  .apply {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .add {
    flex-wrap: wrap;
    margin-bottom: var(--space-8);
  }

  .grow {
    flex: 1;
  }

  .panes {
    display: grid;
    grid-template-columns: var(--mapping-pane-w) 1fr;
    align-items: start;
    gap: var(--space-14);
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .tag-name {
    flex: 1;
    min-width: 0;
  }

  .cat-row {
    padding-left: calc(var(--depth) * var(--space-16));
  }

  .rules {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin-top: var(--space-12);
  }

  .pattern {
    font-family: var(--ff-mono);
  }

  .apply {
    justify-content: flex-end;
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }
</style>
