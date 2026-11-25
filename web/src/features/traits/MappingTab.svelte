<script lang="ts">
  import type { CategoryRow, RuleRow, TaxonomyDetail, TaxonomyRow } from "../../api/generated";
  import { Badge, Button, ConfirmDialog, EmptyState, FormCard, Input, SelectButton, Spinner, Text } from "../../ui";
  import { categoryTree, MATCH_TYPES, type RawTagRow } from "./traits";

  /**
   * The Mapping tab (UI-SPEC §9.2; drawn in designs 2 §14): the mapping library that sorts messy
   * tags into clean categories, without touching a tag. Its rows are laid straight into the
   * screen's body (the root is `display: contents`): the intro; the bar — the library switcher
   * (the name, `● active`, ▾ over a native select), `v<version>`, **Make active**, **Delete…**
   * (asks first) and, at its end, the new library's name with **+ New taxonomy**; the two cards,
   * 1 : 1.4 — RAW TAGS (each tag, its count, and where an exact-tag rule sends it, or `unmapped`)
   * and the CATEGORY TREE (the add row; a row per category, indented 16 px a level, its label a
   * pill that is gold-outlined while chosen, its rule count, **Rename**, ✕ that asks first; under
   * them the chosen category's RULES and the add-rule form); then the foot with **Apply**.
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
  /** The contract's rows: the first category, and the last child of the first top-level one. */
  const firstChild = $derived.by(() => {
    const root = tree[0];
    if (!root) return null;
    const under = tree.filter((n) => n.category.path.startsWith(`${root.category.path}/`) && n.depth === root.depth + 1);
    return under.at(-1)?.category.id ?? null;
  });
  const firstMapped = $derived(raw.findIndex((t) => t.mappedTo !== null));
  const firstUnmapped = $derived(raw.findIndex((t) => t.mappedTo === null));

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
    if ((await onaddrule?.({ category_id: category.id, match_type: rule.match_type, pattern: rule.pattern.trim(), priority: Number.isFinite(priority) ? priority : null })) === true) rule = { ...rule, pattern: "", priority: "" };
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
  <p class="intro" data-anchor="mapping.intro">Rules that sort messy tags into your clean categories — swap whole vocabularies without touching a single tag.</p>

  <form class="bar" onsubmit={createTaxonomy}>
    {#if taxonomies.length > 0 && shown}
      <SelectButton label="Mapping library" value={String(shown.id)} options={taxonomies.map((t) => ({ value: String(t.id), label: `${t.name}${t.is_active ? " ● active" : ""}` }))} onchange={(v) => onselect?.(Number(v))} faceAttrs={{ "data-anchor": "mapping.library" }}>
        {#snippet face()}<span>{shown.name}</span>{#if shown.is_active}<span class="active" data-anchor="mapping.library.active">● active</span>{/if}{/snippet}
      </SelectButton>
      <Text variant="count" data-anchor="mapping.version">v{shown.version}</Text>
      {#if !shown.is_active}<Button size="line" disabled={busy} onclick={() => onactivate?.(shown.id)}>Make active</Button>{/if}
      <Button size="row" variant="danger" disabled={busy} onclick={() => (asking = { kind: "taxonomy", taxonomy: shown })} data-anchor="mapping.delete">Delete…</Button>
    {/if}
    <span class="grow"></span>
    <Input label="New mapping library" hideLabel size="line" placeholder="new library name…" maxlength={80} bind:value={newTaxonomy} disabled={busy} aria-invalid={errors.taxonomy ? "true" : undefined} data-anchor="mapping.new" />
    <Button size="field" type="submit" disabled={busy || newTaxonomy.trim() === ""} data-anchor="mapping.create">+ New taxonomy</Button>
  </form>
  {#if errors.taxonomy}<span role="alert"><Text variant="refusal">{errors.taxonomy}</Text></span>{/if}

  {#if taxonomies.length === 0}
    <EmptyState icon="nav-mapping" title="No mapping library yet" line="Name one above: its categories and rules sort your tags; the tags themselves are never changed." />
  {:else if loading || !detail}
    <div class="waiting"><Spinner label="Loading the mapping library" size="24" /></div>
  {:else}
    <div class="panes">
      <FormCard heading="RAW TAGS" description="Your tags as they are, with the category an exact-tag rule sends each to." attrs={{ card: "mapping.raw", heading: "mapping.raw.heading" }}>
        <ul class="list raw" aria-label="Raw tags">
          {#each raw as tag, i (tag.name)}
            <li class="tag-row" data-raw-tag={tag.name} data-anchor={i === firstMapped ? "mapping.raw.row" : undefined}>
              <span class="tag-name" data-anchor={i === firstMapped ? "mapping.raw.name" : undefined}>{tag.name}</span>
              <span class="tag-count" data-anchor={i === firstMapped ? "mapping.raw.count" : undefined}>{tag.count}</span>
              <span class="grow"></span>
              {#if tag.mappedTo}<span class="to" data-anchor={i === firstMapped ? "mapping.raw.to" : undefined}>→ {tag.mappedTo}</span>{:else}<Badge tone="warning-line" data-anchor={i === firstUnmapped ? "mapping.raw.unmapped" : undefined}>unmapped</Badge>{/if}
            </li>
          {:else}
            <li><Text variant="note">No tags in use yet.</Text></li>
          {/each}
        </ul>
      </FormCard>

      <FormCard heading="CATEGORY TREE" description="Pick a category to see the rules that assign to it." attrs={{ card: "mapping.tree" }}>
        <form class="add" onsubmit={(e) => addCategory(e, null)}>
          <Input label="New category" hideLabel size="path" recessed fill placeholder={category ? `new category under ${category.label}…` : "new top-level category…"} maxlength={80} bind:value={newCategory} disabled={busy} />
          <Button size="field" type="submit" disabled={busy || newCategory.trim() === ""} data-anchor="mapping.tree.add">+ Top level</Button>
          {#if category}<Button size="field" disabled={busy || newCategory.trim() === ""} onclick={(e) => addCategory(e, category)} data-anchor="mapping.tree.under">+ Under {category.label}</Button>{/if}
        </form>
        {#if errors.category}<span role="alert"><Text variant="refusal">{errors.category}</Text></span>{/if}
        <ul class="list" aria-label="Categories">
          {#each tree as node, i (node.category.id)}
            {@const on = chosen === node.category.id}
            <li class="cat-row" style:--depth={node.depth} data-category={node.category.path} data-anchor={i === 0 ? "mapping.category" : node.category.id === firstChild ? "mapping.category.child" : undefined}>
              {#if renaming?.id === node.category.id}
                <form class="rename" onsubmit={commitRename}>
                  <!-- svelte-ignore a11y_autofocus -->
                  <Input label="Rename {node.category.label}" hideLabel size="path" recessed bind:value={renameDraft} autofocus onkeydown={(e) => e.key === "Escape" && (renaming = null)} />
                  <Button size="field" type="submit">Rename</Button>
                </form>
              {:else}
                <button type="button" class="cat" class:on aria-pressed={on} onclick={() => (chosen = on ? null : node.category.id)} data-anchor={on ? "mapping.category.on" : undefined}>{node.category.label}</button>
                <span class="cat-rules" data-anchor={node.category.id === firstChild ? "mapping.category.rules" : undefined}>{node.rules} {node.rules === 1 ? "rule" : "rules"}</span>
                <span class="grow"></span>
                <button type="button" class="quiet" aria-label="Rename {node.category.label}" title="Rename it in place" onclick={() => {
                  renaming = { id: node.category.id, label: node.category.label };
                  renameDraft = node.category.label;
                }}>Rename</button>
                <button type="button" class="quiet danger" aria-label="Delete {node.category.label}" title="Delete this category" onclick={() => (asking = { kind: "category", category: node.category })}>✕</button>
              {/if}
            </li>
          {:else}
            <li><Text variant="note">No categories yet.</Text></li>
          {/each}
        </ul>
        {#if category}
          <section class="rules" aria-label="Rules for {category.path}" data-anchor="mapping.rules">
            <div class="rules-heading" data-anchor="mapping.rules.heading">RULES <span class="path">· {category.path}</span></div>
            {#if rules.length === 0}<p class="none">No rule assigns to it yet.</p>{/if}
            <div class="wells">
              {#each rules as r, i (r.id)}
                <div class="rule" data-rule={r.id} data-anchor={i === 0 ? "mapping.rule" : undefined}>
                  <Badge tone="neutral" data-anchor={i === 0 ? "mapping.rule.type" : undefined}>{r.match_type}</Badge>
                  <span class="pattern" data-anchor={i === 0 ? "mapping.rule.pattern" : undefined}>{r.pattern}</span>
                  <span class="priority" data-anchor={i === 0 ? "mapping.rule.priority" : undefined}>priority {r.priority}</span>
                  <button type="button" class="quiet danger" aria-label="Delete the rule {r.pattern}" title="Delete this rule" onclick={() => ondeleterule?.(r)}>✕</button>
                </div>
              {/each}
            </div>
            <form class="add-rule" onsubmit={addRule}>
              <SelectButton label="Match type" size="mono" value={rule.match_type} options={MATCH_TYPES.map((m) => ({ value: m, label: m }))} onchange={(v) => (rule = { ...rule, match_type: v })} />
              <Input label="Pattern" hideLabel size="path" recessed mono fill placeholder="pattern — a tag, a glob, a regex…" bind:value={rule.pattern} disabled={busy} data-map-pattern data-anchor="mapping.rule.pattern.field" />
              <span class="priority-field"><Input label="Priority" hideLabel size="path" recessed mono fill placeholder="priority (100)" inputmode="numeric" bind:value={rule.priority} disabled={busy} /></span>
              <Button size="field" variant="quiet-gold" type="submit" disabled={busy || rule.pattern.trim() === ""} data-anchor="mapping.rule.add">+ Add rule</Button>
            </form>
            {#if errors.rule}<span role="alert"><Text variant="refusal">{errors.rule}</Text></span>{/if}
          </section>
        {/if}
      </FormCard>
    </div>
    <div class="apply">
      <p class="apply-note">Apply assigns a category to every asset a rule matches — lower priority runs first; a category you set by hand is never replaced.</p>
      {#if shown}<Button variant="primary" size="lg" disabled={busy} onclick={() => onapply?.(shown)} data-anchor="mapping.apply">Apply {shown.name}</Button>{/if}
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
  /* Its rows are the screen body's own (16 px padding, 14 px apart). */
  .mapping {
    display: contents;
  }

  .intro {
    margin: 0;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }

  .active {
    font-size: var(--fs-11);
    color: var(--ls-success);
  }

  .grow {
    flex: 1;
  }

  .panes {
    display: grid;
    grid-template-columns: 1fr var(--mapping-tree-fr);
    align-items: start;
    gap: var(--space-14);
  }

  .list {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* Every raw tag is listed; the card holds the 14 most used and scrolls for the rest. */
  .raw {
    max-height: var(--mapping-raw-h);
    overflow-y: auto;
  }

  .tag-row,
  .cat-row {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-10);
    border-bottom: 1px solid var(--ls-surface-raised);
    font-size: var(--fs-12);
  }

  .tag-row {
    box-sizing: content-box;
    height: var(--mapping-row-h);
  }

  .tag-name {
    color: var(--ls-text);
    white-space: nowrap;
  }

  .tag-count {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .to {
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
    white-space: nowrap;
  }

  .add {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    margin-bottom: var(--space-8);
  }

  .cat-row {
    box-sizing: content-box;
    height: var(--space-30);
    padding-left: calc(var(--depth) * var(--space-16));
  }

  /* A category's label is a pill: gold-outlined while chosen. */
  .cat {
    padding: var(--space-2) var(--space-10);
    border: 1px solid transparent;
    border-radius: var(--r-4);
    color: var(--ls-text);
  }

  .cat:hover {
    border-color: var(--ls-gold);
  }

  .cat.on {
    border-color: var(--ls-gold-a40);
    color: var(--ls-gold);
    font-weight: var(--fw-600);
  }

  .cat-rules {
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }

  .quiet {
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .quiet:hover {
    color: var(--ls-text);
  }

  .quiet.danger:hover {
    color: var(--ls-danger);
  }

  .rename {
    display: flex;
    align-items: center;
    gap: var(--space-6);
  }

  .rules {
    margin-top: var(--space-14);
  }

  .rules-heading {
    margin-bottom: var(--space-8);
    font-size: var(--fs-9);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }

  .rules-heading .path {
    font-weight: var(--fw-400);
  }

  .none {
    margin: 0 0 var(--space-9);
    font-size: var(--fs-11);
    font-style: italic;
    color: var(--ls-text-dim);
  }

  .wells {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin-bottom: var(--space-9);
  }

  /* A rule's well, on the recess. */
  .rule {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-6) var(--space-10);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .pattern {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .priority {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }

  .add-rule {
    display: flex;
    align-items: center;
    gap: var(--space-6);
  }

  .priority-field {
    display: flex;
    flex: none;
    width: var(--mapping-priority-w);
  }

  .apply {
    display: flex;
    align-items: center;
    gap: var(--space-14);
    padding-top: var(--space-14);
    border-top: 1px solid var(--ls-border);
  }

  .apply-note {
    flex: 1;
    margin: 0;
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }
</style>
