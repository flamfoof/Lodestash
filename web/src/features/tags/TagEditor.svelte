<script lang="ts">
  import type { TagCount } from "../../api/generated";
  import { Button, Dialog, IconButton, Input, SectionHeading, TagKey, Text, WellRow } from "../../ui";
  import type { AssetSummary, TraitDef } from "../asset/model";
  import { traitFits } from "../asset/present";
  import { refusal, rowProvenance, suggestions, tagFor, tagKey, tagRows, type TagName, type TagRow, type Writable } from "./tags";

  /**
   * Edit tags… (UI-SPEC §2.4a), as the prototype draws it (contract states `tags`, `tags+set`,
   * `tags+refused`): the tags one asset — or every asset of a pick set — carries, each in a well
   * of its own, **as stored** (`subject:rock`) and drawn by who wrote it, with a field to add one
   * and the vocabulary offered under it as SUGGESTIONS (the person's traits that apply to every
   * target first, then the tags in use).
   *
   * **It holds nothing but the text being typed.** The rows are derived from `targets` every time
   * they are drawn, so a write shows when its owner hands back the changed assets; every control
   * reports what was asked and does nothing itself:
   * - `onadd(tag, ids)` — write `tag` as the person's on `ids` (the field and a suggestion: every
   *   target; a row's **+ all**: the targets that lack it; **✓ keep**: the targets where only a
   *   model or an importer wrote it — the person's copy is written beside theirs);
   * - `onremove(row)` — take it off every asset carrying it, from every source.
   *
   * A row offers one of **+ all** and **✓ keep**, as drawn: + all while some target lacks the tag,
   * ✓ keep once every target carries it and a model's or importer's copy is all some of them have.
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
  /** What a target carries already has its row (and, for a set, its + all): it is not offered again. */
  const carried = $derived(new Set(rows.map((r) => r.key)));
  const typed = $derived(tagFor(text, traits, namespaces));
  /** Why what is typed cannot be written (a namespace the person may not write in), or null. */
  const refused = $derived(typed ? refusal(typed, namespaces) : null);
  // What is typed narrows the offers — unless it is refused: nothing can be offered in a namespace
  // the person cannot write in, so the offers stay what they were, beside the reason.
  const offers = $derived(suggestions(refused ? "" : text, vocabulary, traits, carried, namespaces, 8, (trait) => targets.every((a) => traitFits(trait, a))));
  const who = $derived(many ? `${targets.length} assets` : (targets[0]?.name ?? ""));

  function add(tag: TagName | null) {
    if (!tag || busy || refusal(tag, namespaces) !== null) return;
    onadd?.(tag, ids);
    text = "";
  }

  /** Who wrote it — or, for a set, how many carry it (the chip's colour still says whose it is). */
  const sourceLine = (row: TagRow): string => {
    if (many) return `on ${row.on.length} of ${targets.length}`;
    const from = rowProvenance(row);
    if (from === "ai") return `AI${row.confidence !== undefined ? ` ${Math.round(row.confidence * 100)}%` : ""}`;
    if (from === "imported") return "imported";
    return row.sources.includes("ai") ? "yours · AI too" : "yours";
  };

  // The contract's anchors: the first row, and the first of each kind of chip and button.
  const firstOf = (test: (row: TagRow) => boolean) => rows.find(test)?.key ?? null;
  const canWrite = (row: TagRow) => refusal(row, namespaces) === null;
  const lacking = (row: TagRow) => ids.filter((id) => !row.on.includes(id));
  const theirs = (row: TagRow) => row.on.filter((id) => !row.mine.includes(id));
  const offersAll = (row: TagRow) => lacking(row).length > 0 && canWrite(row);
  const offersKeep = (row: TagRow) => !offersAll(row) && theirs(row).length > 0 && canWrite(row);
  const firstMine = $derived(firstOf((r) => rowProvenance(r) === "human"));
  const firstAi = $derived(firstOf((r) => rowProvenance(r) === "ai"));
  const firstKeep = $derived(firstOf(offersKeep));
  const firstAll = $derived(firstOf(offersAll));
</script>

<Dialog
  bind:open
  title="Edit tags"
  {who}
  description="As stored — namespace:value. What you add or keep is written as yours; ✕ takes a tag off for every source."
  size="ask"
  onclose={() => onclose?.()}
  panelAttrs={{ "data-tag-editor": "", "data-anchor": "tags.dialog" }}
  titleAttrs={{ "data-anchor": "tags.title" }}
>
  {#if rows.length === 0}
    <div class="rows"><Text variant="empty">No tags yet — add one below.</Text></div>
  {:else}
    <ul class="rows" aria-label="Tags">
      {#each rows as row, i (row.key)}
        {@const from = rowProvenance(row)}
        <li data-tag={row.key}>
          <WellRow data-anchor={i === 0 ? "tags.row" : undefined}>
            <TagKey
              label={row.key}
              tone={from === "human" ? "mine" : from === "ai" ? "ai" : "imported"}
              data-anchor={row.key === firstMine ? "tags.chip.mine" : row.key === firstAi ? "tags.chip.ai" : undefined}
            />
            <span class="who"><Text variant="state" data-anchor={i === 0 ? "tags.who" : undefined}>{sourceLine(row)}</Text></span>
            {#if offersKeep(row)}
              <Button
                size="mini"
                variant="outline-gold"
                disabled={busy}
                title="Keep it as yours — written beside what {from === 'ai' ? 'the model' : 'the importer'} wrote"
                onclick={() => onadd?.(row, theirs(row))}
                data-anchor={row.key === firstKeep ? "tags.keep" : undefined}>✓ keep</Button
              >
            {/if}
            {#if offersAll(row)}
              <Button size="mini" disabled={busy} title="Add it to the {lacking(row).length} that lack it" onclick={() => onadd?.(row, lacking(row))} data-anchor={row.key === firstAll ? "tags.all" : undefined}
                >+ all</Button
              >
            {/if}
            <IconButton variant="bare" icon="action-clear" iconSize="11" label="Remove {row.key}{many ? ` from all ${row.on.length}` : ''}" disabled={busy} onclick={() => onremove?.(row)} />
          </WellRow>
        </li>
      {/each}
    </ul>
  {/if}

  <form
    class="add"
    onsubmit={(e) => {
      e.preventDefault();
      add(typed);
    }}
  >
    <span class="field">
      <Input
        label="Add a tag"
        hideLabel
        size="dialog"
        fill
        bind:value={text}
        placeholder="a name, or namespace:value"
        autocomplete="off"
        aria-invalid={refused ? "true" : undefined}
        aria-describedby={refused ? "tag-editor-refused" : undefined}
        data-autofocus=""
        data-tag-field=""
        data-anchor="tags.field"
      />
    </span>
    <Button
      type="submit"
      size="action"
      variant="primary"
      disabled={busy || refused !== null}
      title={refused ?? (typed ? `Add ${tagKey(typed)}${many ? ` to all ${targets.length}` : ""}` : "Type a tag first — a name, or namespace:value")}
      data-anchor="tags.add">Add</Button
    >
  </form>
  {#if refused}<div id="tag-editor-refused" class="refused"><Text variant="refusal" data-anchor="tags.refusal">{refused}</Text></div>{/if}

  {#if offers.length > 0}
    <section aria-label="Suggestions" class="suggestions">
      <SectionHeading text="SUGGESTIONS" flush textAttrs={{ "data-anchor": "tags.heading" }} />
      <div class="offers">
        {#each offers as offer, i (offer.key)}
          <TagKey
            tone="offer"
            label="+ {offer.key}"
            title={offer.trait ? "One of your traits" : `On ${offer.count} asset${offer.count === 1 ? "" : "s"}`}
            aria-label="Add {offer.key}"
            aria-disabled={busy}
            onclick={() => add(offer)}
            data-anchor={i === 0 ? "tags.offer" : undefined}
          />
        {/each}
      </div>
    </section>
  {/if}

  {#snippet footer()}
    <Button variant="secondary" size="dialog" onclick={() => ((open = false), onclose?.())} data-anchor="tags.done">Done</Button>
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    max-height: 40vh;
    margin: 0 0 var(--space-14);
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .who {
    display: flex;
    flex: 1;
    min-width: 0;
  }

  .add {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .field {
    display: flex;
    flex: 1;
    min-width: 0;
  }

  .refused {
    margin-top: var(--space-6);
  }

  .suggestions {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin-top: var(--space-10);
  }

  .offers {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }
</style>
