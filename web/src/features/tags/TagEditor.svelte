<script lang="ts">
  import type { TagCount } from "../../api/generated";
  import { Button, Chip, Dialog, IconButton, Input, SectionHeading, Text, TraitChip } from "../../ui";
  import type { AssetSummary, TraitDef } from "../asset/model";
  import { refusal, rowProvenance, suggestions, tagFor, tagKey, tagRows, type TagName, type TagRow, type Writable } from "./tags";

  /**
   * Edit tags… (UI-SPEC §2.4a): the tags one asset — or every asset of a pick set — carries, each
   * as stored (`free:rock`) and drawn by who wrote it, with a field to add one and the vocabulary
   * offered under it (the person's traits first, then the tags in use).
   *
   * **It holds nothing but the text being typed.** The rows are derived from `targets` every time
   * they are drawn, so a write shows when its owner hands back the changed assets; every control
   * reports what was asked and does nothing itself:
   * - `onadd(tag, ids)` — write `tag` as the person's on `ids` (the field and a suggestion: every
   *   target; a row's **+ all**: the targets that lack it; **✓ keep**: the targets where only a
   *   model or an importer wrote it — the person's copy is written beside theirs);
   * - `onremove(row)` — take it off every asset carrying it, from every source.
   */
  let {
    open = $bindable(false),
    targets,
    vocabulary = [],
    traits = [],
    namespaces = null,
    busy = false,
    onadd,
    onremove,
    onclose,
  }: {
    open?: boolean;
    /** The assets being edited — never empty while open. */
    targets: readonly AssetSummary[];
    /** The tags in use with their counts (`list_tags`). */
    vocabulary?: readonly TagCount[];
    /** The person's traits (`list_traits`): offered first. */
    traits?: readonly TraitDef[];
    /** The namespaces the person may write in (`get_vocabulary`'s `writable_namespaces.person`); null until read. */
    namespaces?: Writable;
    /** A write is on its way: nothing can be pressed twice. */
    busy?: boolean;
    onadd?: (tag: TagName, ids: number[]) => void;
    onremove?: (row: TagRow) => void;
    onclose?: () => void;
  } = $props();

  let text = $state("");
  $effect(() => {
    if (!open) text = "";
  });

  const many = $derived(targets.length > 1);
  const ids = $derived(targets.map((a) => a.id));
  const rows = $derived(tagRows(targets));
  /** What every target carries already is not offered again. */
  const carried = $derived(new Set(rows.filter((r) => r.on.length === targets.length).map((r) => r.key)));
  const offers = $derived(suggestions(text, vocabulary, traits, carried, namespaces));
  const typed = $derived(tagFor(text, traits, namespaces));
  /** Why what is typed cannot be written (a namespace the person may not write in), or null. */
  const refused = $derived(typed ? refusal(typed, namespaces) : null);
  const title = $derived(many ? `Edit tags — ${targets.length} assets` : `Edit tags — ${targets[0]?.name ?? ""}`);

  function add(tag: TagName | null) {
    if (!tag || busy || refusal(tag, namespaces) !== null) return;
    onadd?.(tag, ids);
    text = "";
  }

  const sourceLine = (row: TagRow): string => {
    const who = rowProvenance(row);
    const parts = [who === "human" ? "yours" : who === "ai" ? `AI${row.confidence !== undefined ? ` ${Math.round(row.confidence * 100)}%` : ""}` : "imported"];
    if (who === "human" && row.sources.includes("ai")) parts.push("AI too");
    if (many) parts.push(`on ${row.on.length} of ${targets.length}`);
    return parts.join(" · ");
  };
</script>

<Dialog bind:open {title} description="As stored — namespace:value. What you add or keep is written as yours; ✕ takes a tag off for every source." size="md" onclose={() => onclose?.()} panelAttrs={{ "data-tag-editor": "" }}>
  <section aria-label="Tags" class="block">
    <SectionHeading text={many ? "ON THESE ASSETS" : "ON THIS ASSET"} />
    {#if rows.length === 0}
      <Text variant="empty">No tags yet.</Text>
    {:else}
      <ul class="rows">
        {#each rows as row (row.key)}
          {@const who = rowProvenance(row)}
          {@const lacking = ids.filter((id) => !row.on.includes(id))}
          {@const theirs = row.on.filter((id) => !row.mine.includes(id))}
          <li class="row" data-tag={row.key}>
            <span class="chip"><TraitChip name={row.key} source={who} confidence={row.confidence} size="md" /></span>
            <span class="note"><Text variant="note">{sourceLine(row)}</Text></span>
            {#if theirs.length > 0 && refusal(row, namespaces) === null}
              <Button size="xs" variant="outline-gold" disabled={busy} title="Keep it as yours — written beside what {who === 'ai' ? 'the model' : 'the importer'} wrote" onclick={() => onadd?.(row, theirs)}>✓ keep</Button>
            {/if}
            {#if lacking.length > 0 && refusal(row, namespaces) === null}
              <Button size="xs" disabled={busy} title="Add it to the {lacking.length} that lack it" onclick={() => onadd?.(row, lacking)}>+ all</Button>
            {/if}
            <IconButton icon="action-clear" label="Remove {row.key}" disabled={busy} onclick={() => onremove?.(row)} />
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <form
    class="add"
    onsubmit={(e) => {
      e.preventDefault();
      add(typed);
    }}
  >
    <span class="field">
      <Input label="Add a tag" hideLabel size="form" fill bind:value={text} placeholder="a name, or namespace:value" autocomplete="off" aria-invalid={refused ? "true" : undefined} aria-describedby={refused ? "tag-editor-refused" : undefined} data-autofocus="" data-tag-field="" />
    </span>
    <Button type="submit" size="form" variant="primary" icon="tag-add" disabled={busy || typed === null || refused !== null} title={refused ?? (typed ? `Add ${tagKey(typed)}${many ? ` to all ${targets.length}` : ""}` : "Type a tag name first")}>Add</Button>
  </form>
  {#if refused}<div id="tag-editor-refused" class="refused"><Text variant="warning">{refused}</Text></div>{/if}

  {#if offers.length > 0}
    <section aria-label="Suggestions" class="block">
      <SectionHeading text="FROM YOUR VOCABULARY" />
      <div class="offers">
        {#each offers as offer (offer.key)}
          <Chip tone="add" size="md" label="+ {offer.key}" title={offer.trait ? "One of your traits" : `On ${offer.count} asset${offer.count === 1 ? "" : "s"}`} aria-label="Add {offer.key}" aria-disabled={busy} onclick={() => add(offer)} />
        {/each}
      </div>
    </section>
  {/if}

  {#snippet footer()}
    <Button variant="secondary" onclick={() => ((open = false), onclose?.())}>Done</Button>
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .block {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin: 0;
    padding: 0;
    max-height: 40vh;
    overflow-y: auto;
    list-style: none;
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .chip {
    flex-shrink: 0;
  }

  .note {
    flex: 1;
    min-width: 0;
  }

  .add {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin: var(--space-14) 0 var(--space-12);
  }

  .field {
    flex: 1;
    min-width: 0;
  }

  .refused {
    margin: calc(-1 * var(--space-8)) 0 var(--space-12);
  }

  .offers {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }
</style>
