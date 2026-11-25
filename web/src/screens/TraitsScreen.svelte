<script lang="ts">
  import type { Snippet } from "svelte";
  import type { TraitDef } from "../api/generated";
  import { GLYPHS, normalizeName, PALETTE, promoteRows, SCOPES, scopeLabel, storedColor, taggedLabel, traitTint, type Scope } from "../features/traits/traits";
  import { Button, ConfirmDialog, EmptyState, FormCard, Input, PillButton, ScreenHead, SegmentedControl, Spinner, Text, TraitCard } from "../ui";

  export type TraitsTab = "traits" | "mapping";

  /**
   * Traits (UI-SPEC §9): one screen, two tabs — **❖ Traits**, the vocabulary the person tags with,
   * and **⇢ Mapping**, the rules that sort tags into categories (`mapping`, the owner's).
   *
   * The Traits tab, as the prototype draws it: NEW TRAIT (the name, normalised to lowercase with
   * dashes; *applies to*; **⚙ advanced** for the usage note the identifier is taught with; **+ Add
   * trait**), a card per trait (`TraitCard`: teach / pause, find tagged, ✎ style, ✕ — a demote,
   * after asking: the tags on assets are kept), and PROMOTE EXISTING TAGS — tags in use that are
   * not traits yet, one press each.
   *
   * It holds what is being typed, which card's style is open and which trait a removal is asking
   * about; every change is an intent, and a refused name is said under the field.
   */
  let {
    tab = "traits",
    traits,
    tags = [],
    loading = false,
    failure = null,
    creating = false,
    createError = null,
    busy = [],
    mapping,
    ontab,
    oncreate,
    onteach,
    onfind,
    onstyle,
    ondelete,
    onpromote,
    onretry,
  }: {
    tab?: TraitsTab;
    traits: readonly TraitDef[];
    /** Tags in use that are not traits (`list_traits.tags`). */
    tags?: readonly TraitDef[];
    loading?: boolean;
    failure?: string | null;
    creating?: boolean;
    createError?: string | null;
    /** Traits with a write under way: their controls wait. */
    busy?: readonly number[];
    mapping?: Snippet;
    ontab?: (tab: TraitsTab) => void;
    /** Resolves true when the trait was made: the form is then cleared. */
    oncreate?: (trait: { name: string; scope: Scope; usage: string }) => Promise<boolean> | boolean | void;
    onteach?: (trait: TraitDef, on: boolean) => void;
    onfind?: (trait: TraitDef) => void;
    onstyle?: (trait: TraitDef, style: { color?: string; icon?: string }) => void;
    ondelete?: (trait: TraitDef) => void;
    onpromote?: (tag: TraitDef) => void;
    onretry?: () => void;
  } = $props();

  let name = $state("");
  let scope = $state<Scope>("any");
  let usage = $state("");
  let advanced = $state(false);
  let styleOpen = $state<number | null>(null);
  let asking = $state<TraitDef | null>(null);

  const promotes = $derived(promoteRows(tags));
  const firstPaused = $derived(traits.find((t, i) => i > 0 && !t.teach)?.id ?? null);

  async function create(event: Event) {
    event.preventDefault();
    const normalized = normalizeName(name);
    if (!normalized || creating) return;
    if ((await oncreate?.({ name: normalized, scope, usage: usage.trim() })) === true) {
      name = "";
      usage = "";
      scope = "any";
    }
  }

  const TABS = [
    { value: "traits" as const, label: "Traits", icon: "nav-traits" as const, iconBox: "13" as const },
    { value: "mapping" as const, label: "Mapping", icon: "nav-mapping" as const, iconBox: "11" as const },
  ];
</script>

<section class="screen" data-screen="traits" aria-label="Traits" aria-busy={loading}>
  <ScreenHead
    title="Trait Library"
    subtitle="Your own tagging vocabulary. Traits marked ✦ teaching are fed to the identifier — future scans tag with your words, not just its own."
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
  >
    {#snippet end()}
      <SegmentedControl label="Traits or mapping" size="tab" options={TABS} value={tab} onchange={(v) => ontab?.(v)} anchors={{ on: "traits.tab.on", off: "traits.tab" }} data-traits-tabs data-anchor="traits.tabs" />
    {/snippet}
  </ScreenHead>
  <div class="body" data-anchor={tab === "mapping" ? "mapping" : "traits.body"}>
    {#if tab === "mapping"}
      {@render mapping?.()}
    {:else if failure}
      <EmptyState icon="nav-traits" title="The traits could not be listed" line={failure}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    {:else if loading}
      <div class="waiting"><Spinner label="Loading traits" size="24" /></div>
    {:else}
      <FormCard heading="NEW TRAIT" stack attrs={{ card: "traits.new", heading: "traits.new.heading" }}>
        <form class="new" onsubmit={create}>
          <div class="name">
            <Input label="Trait name" hideLabel size="head" fill placeholder="trait name — e.g. hero-prop" maxlength={80} bind:value={name} disabled={creating} aria-invalid={createError ? "true" : undefined} aria-describedby={createError ? "trait-create-error" : undefined} recessed data-anchor="traits.name" />
          </div>
          <div class="scopes" role="group" aria-label="Applies to">
            <Text variant="note" data-anchor="traits.scope.label">applies to</Text>
            {#each SCOPES as s (s)}
              <PillButton tone={scope === s ? "on" : "off"} pressed={scope === s} onclick={() => (scope = s)} data-anchor={s === "any" ? (scope === "any" ? "traits.scope.on" : undefined) : s === "model" && scope !== "model" ? "traits.scope" : undefined}>{s}</PillButton>
            {/each}
          </div>
          <Button size="slim" aria-expanded={advanced} onclick={() => (advanced = !advanced)} data-anchor="traits.advanced">⚙ advanced {advanced ? "▾" : "▸"}</Button>
          <Button variant="primary" size="form" type="submit" disabled={creating || normalizeName(name) === ""} data-anchor="traits.add">+ Add trait</Button>
        </form>
        {#if advanced}
          <div class="usage">
            <Text variant="label">USAGE — when should this trait apply? The identifier reads this during scans.</Text>
            <Input label="Usage" hideLabel size="head" fill placeholder="e.g. set-dressing props important enough for close-ups — higher poly budget is fine" bind:value={usage} disabled={creating} />
          </div>
        {/if}
        {#if createError}<span id="trait-create-error" role="alert"><Text variant="warning">{createError}</Text></span>{/if}
      </FormCard>

      {#if traits.length === 0}
        <Text variant="empty">No traits yet — add one above, or promote a tag you already use.</Text>
      {:else}
        <div class="grid" data-anchor="traits.grid">
          {#each traits as trait, i (trait.id)}
            <TraitCard
              name={trait.name}
              glyph={trait.icon}
              tint={traitTint(trait)}
              scope={scopeLabel(trait.scope)}
              count={taggedLabel(trait.count)}
              usage={trait.usage}
              teach={trait.teach ?? false}
              styleOpen={styleOpen === trait.id}
              palette={PALETTE}
              glyphs={GLYPHS}
              current={{ color: storedColor(trait.color), glyph: trait.icon ?? null }}
              busy={busy.includes(trait.id)}
              data-trait={trait.id}
              attrs={i === 0
                ? { card: "trait", chip: "trait.chip", scope: "trait.scope", count: "trait.count", usage: "trait.usage", teach: trait.teach ? "trait.teach" : undefined, find: "trait.find", style: "trait.style", delete: "trait.delete" }
                : { card: i === 1 ? "trait.second" : undefined, teach: trait.id === firstPaused ? "trait.paused" : undefined }}
              onteach={() => onteach?.(trait, !(trait.teach ?? false))}
              onfind={() => onfind?.(trait)}
              onstyle={() => (styleOpen = styleOpen === trait.id ? null : trait.id)}
              oncolor={(color) => onstyle?.(trait, { color })}
              onglyph={(icon) => onstyle?.(trait, { icon })}
              ondelete={() => (asking = trait)}
            />
          {/each}
        </div>
      {/if}

      {#if promotes.length > 0}
        <FormCard
          heading="✦ PROMOTE EXISTING TAGS"
          description="Tags already on your assets — your manual ones and the identifier's frequent picks. Promote one to make it a first-class trait with a color, icon, and usage note."
          tone="arcane"
          attrs={{ card: "traits.promote", heading: "traits.promote.heading", line: "traits.promote.line" }}
        >
          <div class="promotes">
            {#each promotes as row, i (row.tag.namespace + row.tag.name)}
              <PillButton size="lg" tone="arcane" aria-label="Promote {row.tag.name} to a trait" onclick={() => onpromote?.(row.tag)} data-anchor={i === 0 ? "traits.promote.tag" : undefined}>{row.label}</PillButton>
            {/each}
          </div>
        </FormCard>
      {/if}
    {/if}
  </div>
</section>

<ConfirmDialog
  open={asking !== null}
  title={asking ? `Remove the trait »${asking.name}«?` : ""}
  message="It leaves your trait library and is no longer taught to the identifier. The tags on assets are kept."
  confirmLabel="Remove trait"
  destructive
  onconfirm={() => {
    const trait = asking;
    asking = null;
    if (trait) ondelete?.(trait);
  }}
  oncancel={() => (asking = null)}
/>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-14);
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-16);
  }

  .new {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }

  .name {
    display: flex;
    width: var(--trait-name-w);
  }

  .scopes {
    display: inline-flex;
    align-items: center;
    gap: var(--space-5);
  }

  .usage {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--trait-card-min), 1fr));
    gap: var(--space-12);
  }

  .promotes {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-6);
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }
</style>
