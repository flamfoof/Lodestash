<script lang="ts">
  import { Button, Chip, IconButton, MiniWave, PanelTitle, Provenance, SectionHeading, SidePanel, SimilarRow, StatList, StatusLine, Text, TextLink, Thumb, TraitChip, TypeMark, type ProvenanceLine } from "../../ui";
  import { intentFor, whyNot, type AssetActionId, type AssetIntent } from "../asset/actions";
  import type { AssetDetail, AssetSummary, Collection, PackageRef, ProjectRef, TraitDef } from "../asset/model";
  import { chipOf, importedState, quickAddTraits, statRows, typeLabel, typeTone, userStatus } from "../asset/present";
  import { failureLine, failureWhy, stageLabel } from "../identify/failures";
  import { traitTag, type TagName, type Writable } from "../tags/tags";
  import CollectionsPicker from "./CollectionsPicker.svelte";
  import LinkedFiles from "./LinkedFiles.svelte";

  /**
   * The Inspector (UI-SPEC §13): the selected asset's "stat block" — preview, identity, stats,
   * traits, linked files, collections, provenance and actions, top to bottom.
   *
   * **It holds nothing.** Every value on it is derived from `asset` at the moment it is drawn:
   * there is no copy of the tags, the collections or the staged flag to go stale after a write
   * (the review's U3). A control reports what was asked — an intent from `actions.ts`, or a
   * callback — and the panel changes when its owner hands it the changed asset.
   *
   * Composition and layout only; every look is a primitive's.
   */
  let {
    asset,
    collections = [],
    traits = [],
    namespaces = null,
    project,
    anchored = false,
    onintent,
    onclose,
    oncollection,
    onaddtag,
    onopenasset,
    onsearchtag,
    onpack,
    onexternal,
    onretrystages,
    retrying = false,
    similar = null,
    onfindsimilar,
  }: {
    /**
     * SIMILAR IN YOUR HOARD (§13 item 8): the nearest few by the asset's own embedding
     * (`similar_assets`), each with its score; `embedded: false` — not encoded yet; encoded with
     * none near — *Nothing close in your hoard.* Null: not answered yet, and the section is not drawn.
     */
    similar?: { assets: readonly AssetSummary[]; scores: readonly number[]; embedded: boolean } | null;
    /** ⌕ Find similar →: the Library ranked against this asset (§2 item 8). */
    onfindsimilar?: () => void;
    asset: AssetDetail;
    /** Every collection, to offer membership in. */
    collections?: readonly Collection[];
    /** The user's trait library: a manual chip's colour, and the quick-add offers. */
    traits?: readonly TraitDef[];
    /** The namespaces the person may write in (`get_vocabulary`'s `writable_namespaces.person`); null until read. */
    namespaces?: Writable;
    project: ProjectRef | null;
    /** Mark the parts the contract gate measures. */
    anchored?: boolean;
    onintent?: (intent: AssetIntent) => void;
    onclose?: () => void;
    oncollection?: (id: number, on: boolean) => void;
    /** Apply a trait from the library to this asset — as its tag, in the trait's own namespace. */
    onaddtag?: (tag: TagName) => void;
    onopenasset?: (id: number) => void;
    onsearchtag?: (value: string) => void;
    onpack?: (pack: PackageRef) => void;
    /** A link that leaves the app was pressed: its `http(s)` URL. */
    onexternal?: (url: string) => void;
    /** Retry this asset's failed appraisal stages. */
    onretrystages?: () => void;
    /** That retry has been asked for and not yet answered. */
    retrying?: boolean;
  } = $props();

  /** The appraisal stages that failed for this asset and wait on a change or a retry (ADR-0028). */
  const failures = $derived(asset.stage_failures ?? []);

  const status = $derived(userStatus(asset.status));
  const unidentified = $derived(status === "unidentified");
  const ctx = $derived({ targets: [asset], project });
  const imported = $derived(importedState(asset, project));
  const offers = $derived(unidentified ? [] : quickAddTraits(asset, traits, namespaces));
  /** LINKED FILES lists what this asset uses; the edges that point *at* it are not its files. */
  const links = $derived(asset.links.filter((l) => l.outbound));
  const anchor = (name?: string) => (anchored ? name : undefined);

  const provenance = $derived.by(() => {
    const pack = asset.package;
    const lines: ProvenanceLine[] = [
      pack
        ? { label: "Source", value: `${asset.library.name} · ${pack.name}`, onclick: () => onpack?.(pack), title: "Open pack stats" }
        : { label: "Source", value: asset.library.name },
    ];
    // A licence nobody stated has no row: "unknown" is not provenance (UI-SPEC §13.9).
    // Its terms, when the licence names where they are: a link that leaves the app, through the
    // app (`open_external`) — the window itself never navigates.
    const terms = asset.license?.url;
    if (asset.license) lines.push({ label: "License", value: asset.license.name, ...(terms ? { onclick: () => onexternal?.(terms), title: `Open ${terms} in your browser` } : {}) });
    if (imported?.line) lines.push({ value: imported.line, tone: "success" });
    return lines;
  });

  function run(id: AssetActionId) {
    const intent = intentFor(id, ctx);
    if (intent) onintent?.(intent);
  }
</script>

<SidePanel label="Inspector" data-anchor={anchor("inspector")}>
  <Thumb size="preview" src={asset.preview_url} unknown={unidentified && asset.media_type !== "audio"} data-anchor={anchor("inspector.preview")}>
    {#if asset.media_type === "audio"}<MiniWave size="lg" unknown={unidentified} />{/if}
    <span class="full">
      <Button size="pill" onMedia accent="arcane" icon="action-fullsize" iconSize="11" iconBox="8" onclick={() => run("quick-look")} data-anchor={anchor("inspector.fullsize")}>
        full size
      </Button>
    </span>
    <span class="close">
      <IconButton variant="media" icon="action-clear" label="Close inspector" onclick={() => onclose?.()} data-anchor={anchor("inspector.close")} />
    </span>
  </Thumb>

  <div class="body" data-anchor={anchor("inspector.body")}>
    <header>
      <div class="name">
        <TypeMark tone={typeTone(asset.media_type)} size="md" />
        <PanelTitle text={asset.name} unknown={unidentified} data-anchor={anchor("inspector.name")} />
      </div>
      <StatusLine {status} suffix={typeLabel(asset.media_type)} rule data-anchor={anchor("inspector.status")} ruleAttrs={{ "data-anchor": anchor("inspector.rule") }}>
        {#snippet trailing()}
          <!-- The person's Confirm (DATA-MODEL §8; KANBAN R8) — never an agent's. -->
          {#if status === "confirmed"}
            <TextLink tone="dim" hover="text" title="Back to the status its appraisal earned" onclick={() => run("confirm")} data-confirm="off" data-anchor={anchor("inspector.confirm")}>Unconfirm</TextLink>
          {:else}
            <TextLink tone="gold" hover="text" title="Mark it Confirmed — you have checked its tags" onclick={() => run("confirm")} data-confirm="on" data-anchor={anchor("inspector.confirm")}>◆ Confirm</TextLink>
          {/if}
        {/snippet}
      </StatusLine>
    </header>

    <StatList rows={statRows(asset)} anchors={anchored ? { row: "inspector.stat", key: "inspector.stat.key", value: "inspector.stat.value" } : {}} />

    {#if failures.length > 0}
      <!-- A band per failed stage (designs 2 §15): the stage, why, and Retry — the asset's failed stages tried again. -->
      <section aria-label="Appraisal problems" data-stage-failures data-anchor={anchor("inspector.problems")}>
        <h3 class="problems-heading" data-anchor={anchor("inspector.problems.heading")}>APPRAISAL PROBLEMS</h3>
        <ul class="failures">
          {#each failures as failure, i (failure.stage)}
            <li class="problem" data-stage={failure.stage} title={failureLine(failure)} data-anchor={anchor(i === 0 ? "inspector.problem" : undefined)}>
              <span class="mark" aria-hidden="true">!</span>
              <span class="why"><b data-anchor={anchor(i === 0 ? "inspector.problem.stage" : undefined)}>{stageLabel(failure.stage)}</b> — {failureWhy(failure)}</span>
              <button type="button" class="retry" disabled={retrying || !onretrystages} onclick={() => onretrystages?.()} data-anchor={anchor(i === 0 ? "inspector.problem.retry" : undefined)}>{retrying ? "Retrying…" : "Retry"}</button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    <section aria-label="Traits">
      <div class="heading">
        <SectionHeading text="TRAITS" flush textAttrs={{ "data-anchor": anchor("inspector.heading") }} />
        {#if !unidentified}
          <TextLink tone="muted" size="10" title="Every tag as stored, with who wrote it" onclick={() => run("edit-tags")} data-inspector-edit-tags>✎ Edit tags…</TextLink>
        {/if}
      </div>
      {#if asset.tags.length === 0}
        <Text variant="empty">No traits yet — run Identify.</Text>
      {:else}
        <div class="chips">
          {#each asset.tags as tag, i (tag.source + tag.value)}
            {@const chip = chipOf(tag, traits)}
            <TraitChip
              name={chip.name}
              source={chip.source}
              confidence={chip.confidence}
              color={chip.color}
              icon={chip.icon}
              size="md"
              title="Search for {chip.name}"
              onclick={() => onsearchtag?.(chip.name)}
              data-anchor={anchor(i === 0 ? "inspector.chip.lead" : i === 1 ? "inspector.chip" : undefined)}
            />
          {/each}
        </div>
      {/if}
      {#if offers.length > 0}
        <div class="chips offers">
          {#each offers as trait, i (trait.id)}
            <Chip
              tone="add"
              size="md"
              label="+ {trait.name}"
              title={trait.usage || "From your trait library"}
              aria-label="Add trait {trait.name}"
              onclick={() => onaddtag?.(traitTag(trait))}
              data-anchor={i === 0 ? anchor("inspector.trait.add") : undefined}
            />
          {/each}
        </div>
        <div class="note"><Text variant="note">quick-tag from your trait library</Text></div>
      {/if}
    </section>

    {#if links.length > 0}
      <LinkedFiles {links} {anchored} {onopenasset} />
    {/if}

    {#if !unidentified && collections.length > 0}
      <CollectionsPicker {collections} memberOf={asset.collection_ids} {anchored} ontoggle={oncollection} onmore={() => run("collect")} />
    {/if}

    {#if similar}
      {@const near = similar.embedded && similar.assets.length > 0}
      <section aria-label="Similar in your hoard" data-similar-section={near ? "ranked" : similar.embedded ? "none" : "unencoded"}>
        <div class="similar-head">
          <SectionHeading text="SIMILAR IN YOUR HOARD" flush />
          {#if near}<span class="by" title="Ranked by the asset's own embedding — how it looks or sounds, not its tags"><Text variant="note">by look</Text></span>{/if}
        </div>
        {#if near}
          <div class="similar">
            {#each similar.assets as other, i (other.id)}
              <SimilarRow
                name={other.name}
                pack={other.package?.name ?? ""}
                match="{Math.round(Math.max(0, Math.min(1, similar.scores[i] ?? 0)) * 100)}%"
                src={other.preview_url}
                sound={other.media_type === "audio"}
                title="Open {other.name}"
                onclick={() => onopenasset?.(other.id)}
                data-similar={other.id}
              />
            {/each}
          </div>
        {:else if similar.embedded}
          <!-- Encoded, and nothing sits near it: said, so the section is not just missing (UI-SPEC §13). -->
          <div class="unencoded"><Text variant="hint">Nothing close in your hoard.</Text></div>
        {:else}
          <div class="unencoded"><Text variant="hint">Not encoded yet — similar assets appear once it is appraised.</Text></div>
        {/if}
        <div class="find"><TextLink tone="arcane" hover="bright" size="11" onclick={() => onfindsimilar?.()}>⌕ Find similar →</TextLink></div>
      </section>
    {/if}

    <Provenance lines={provenance} data-anchor={anchor("inspector.provenance")} />

    <div class="actions">
      {#if unidentified}
        <Button variant="arcane" size="block" icon="action-ai-sieve" iconSize="13" iconBox="11" disabled={whyNot("identify", ctx) !== undefined} title={whyNot("identify", ctx)} onclick={() => run("identify")}>Identify now</Button>
      {:else}
        <div class="pair">
          <Button
            variant="outline-gold"
            size="block"
            icon={asset.staged ? "status-identified" : "action-stage"}
            iconSize="13"
            iconBox="11"
            aria-pressed={asset.staged}
            disabled={whyNot("stage", ctx) !== undefined}
            title={whyNot("stage", ctx)}
            onclick={() => run("stage")}
            data-anchor={anchor("inspector.stage")}
          >
            {asset.staged ? "Staged" : "Stage"}
          </Button>
          <Button
            variant="primary"
            size="block"
            icon={imported?.tone === "active" ? "status-identified" : "import"}
            iconSize="13"
            iconBox="11"
            disabled={whyNot("import", ctx) !== undefined}
            title={whyNot("import", ctx) ?? (imported?.tone === "active" ? "Already in this project — importing again asks first" : undefined)}
            onclick={() => run("import")}
            data-anchor={anchor("inspector.import")}
          >
            {imported?.tone === "active" ? "Imported" : "Import"}
          </Button>
        </div>
        <Button variant="outline-arcane" size="block-sm" icon="action-ai-sieve" iconBox="10" disabled={whyNot("identify", ctx) !== undefined} title={whyNot("identify", ctx)} onclick={() => run("identify")} data-anchor={anchor("inspector.reidentify")}>
          Re-identify
        </Button>
      {/if}
    </div>
  </div>
</SidePanel>

<style>
  /* Layout only: where the preview's two controls sit, and the column's rhythm. */
  .full,
  .close {
    position: absolute;
    display: flex;
  }

  .full {
    left: var(--space-12);
    bottom: var(--space-10);
  }

  .close {
    top: var(--space-8);
    right: var(--space-8);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-12);
    padding: var(--space-14) var(--space-16);
  }

  .name {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  /* A section's heading, and the link at its row's end ("✎ Edit tags…"). */
  .heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-8);
    margin-bottom: var(--space-6);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }

  .offers {
    margin-top: var(--space-7);
  }

  .note {
    margin-top: var(--space-5);
  }

  .actions {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    margin-top: var(--space-2);
  }

  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-8);
  }

  .similar-head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-bottom: var(--space-6);
  }

  .by {
    display: flex;
    margin-left: auto;
  }

  .similar {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }

  .unencoded {
    display: flex;
  }

  .find {
    display: flex;
    margin-top: var(--space-6);
  }

  .problems-heading {
    margin: 0 0 var(--space-6);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1_2);
    color: var(--ls-warning);
  }

  .failures {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* A failed stage's band: the Identify screen's, at the inspector's 11 px. */
  .problem {
    display: flex;
    align-items: flex-start;
    gap: var(--space-8);
    padding: var(--space-7) var(--space-10);
    background: var(--ls-warning-a7);
    border: 1px solid var(--ls-warning-a30);
    border-radius: var(--r-6);
    font-size: var(--fs-11);
  }

  .problem .mark,
  .problem .retry {
    color: var(--ls-warning);
    font-weight: var(--fw-600);
  }

  .why {
    flex: 1;
    min-width: 0;
    color: var(--ls-text-muted);
    overflow-wrap: anywhere;
  }

  .why b {
    color: var(--ls-text);
    font-weight: var(--fw-600);
  }

  .problem .retry {
    white-space: nowrap;
  }

  .problem .retry:hover:not(:disabled) {
    color: var(--ls-gold-bright);
  }
</style>
