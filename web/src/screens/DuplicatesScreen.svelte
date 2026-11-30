<script lang="ts">
  import { tick } from "svelte";
  import type { DuplicateGroup } from "../api/generated";
  import { compareRows, whereLine, type Side } from "../features/asset/compare";
  import type { AssetSummary } from "../features/asset/model";
  import { typeTone, userStatus } from "../features/asset/present";
  import { moveCursor, pendingOf, type QueueEntry } from "../features/duplicates/queue";
  import { Button, CompareTable, differs, EmptyState, MemberCard, QueueProgress, QueueRow, ReviewHead, ScreenHead, SectionHeading, Spinner, Stepper, Text } from "../ui";

  type Group = Omit<DuplicateGroup, "assets"> & { assets: AssetSummary[] };

  /**
   * Duplicates (UI-SPEC §5): a review queue — **nothing is ever resolved for the person**. The
   * head says how many groups are decided; the 280 px list holds a row per group (one tab stop,
   * `↑ ↓` moving the cursor, a decided row dimmed with its outcome), and the pane beside it shows
   * the group under the cursor: the keeper against **one** member — `‹ 2 of 3 ›` steps through a
   * larger group's — over one stat table, gold where the two differ. The decisions act on the
   * member shown: **Keep both**, **Merge tags** (its tags onto the keeper), **Remove duplicate**
   * (ADR-0027's Remove: the file is untouched, the Trash holds it, it can be restored).
   *
   * It holds nothing: the rows, the cursor and the member shown are its owner's (the session's
   * memory of the queue, `features/duplicates/queue.ts`); each sends what was asked for.
   */
  let {
    rows,
    active,
    side = null,
    libraries = {},
    loading = false,
    failure = null,
    busy = false,
    onactive,
    onside,
    onkeep,
    onmerge,
    ontrash,
    onretry,
  }: {
    /** The queue's rows, in order: open and decided. */
    rows: readonly QueueEntry<Group>[];
    /** The row under the cursor (`QueueEntry.id`). */
    active: string | null;
    /** The member shown against the keeper; null: the first still to decide. */
    side?: number | null;
    /** Each shown asset's library name, by id (`asset_detail`): the pane's Library row. */
    libraries?: Readonly<Record<number, string>>;
    loading?: boolean;
    failure?: string | null;
    /** A decision on the group shown is under way. */
    busy?: boolean;
    onactive?: (id: string) => void;
    onside?: (member: number) => void;
    onkeep?: (group: Group, member: AssetSummary) => void;
    onmerge?: (group: Group, member: AssetSummary) => void;
    ontrash?: (group: Group, member: AssetSummary) => void;
    onretry?: () => void;
  } = $props();

  const uid = $props.id();
  const decidedCount = $derived(rows.filter((r) => r.outcome !== null).length);
  const allDone = $derived(rows.length > 0 && decidedCount === rows.length);
  const entry = $derived(rows.find((r) => r.id === active) ?? null);
  const open = $derived(entry !== null && entry.outcome === null ? entry : null);
  const pending = $derived(open ? pendingOf(open.group) : []);
  const member = $derived(pending.find((a) => a.id === side) ?? pending[0] ?? null);
  const keeper = $derived(open?.group.assets.find((a) => a.id === open.group.keeper_id) ?? null);
  const sides = $derived(keeper && member ? ([keeper, member].map((asset) => ({ asset, library: libraries[asset.id] ?? null })) as Side[]) : []);
  const table = $derived(compareRows(sides));
  const differing = $derived(table.filter(differs).length);
  /** The first open row that is not the cursor's, and the first decided one: what the gate measures. */
  const plainRow = $derived(rows.find((r) => r.id !== active && r.outcome === null)?.id);
  const decidedRow = $derived(rows.find((r) => r.outcome !== null)?.id);

  /** The row's mono line: `byte-identical`, or `near-identical · 96%` — how alike the engine measured the group (IDENTIFICATION-AND-SEARCH §8). */
  const kindLine = (g: Group) => (g.kind === "exact" ? "byte-identical" : g.similarity != null ? `near-identical · ${g.similarity}%` : "near-identical");
  const rowId = (id: string) => `${uid}-${id.replace(/[^\w-]/g, "_")}`;

  let list = $state<HTMLElement>();

  async function key(event: KeyboardEvent) {
    if (!["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const to = moveCursor(rows, active, event.key);
    if (to === null) return;
    onactive?.(to);
    await tick();
    list?.querySelector<HTMLElement>(`#${rowId(to)}`)?.focus();
  }

  /** `‹ ›`: the next member still to decide, wrapping. */
  function step(dir: 1 | -1) {
    if (!member || pending.length < 2) return;
    const at = pending.findIndex((a) => a.id === member.id);
    onside?.(pending[(at + dir + pending.length) % pending.length].id);
  }
</script>

{#snippet progress()}
  <QueueProgress
    value={decidedCount}
    max={rows.length}
    label="{decidedCount} / {rows.length} groups reviewed"
    title="Groups decided so far"
    labelAttrs={{ "data-anchor": "duplicates.progress.label" }}
    trackAttrs={{ "data-anchor": "duplicates.progress" }}
  />
{/snippet}

{#snippet cycle()}
  {#if open && member && open.group.assets.length > 2}
    <Stepper
      label="{open.group.assets.findIndex((a) => a.id === member.id) + 1} of {open.group.assets.length}"
      prevLabel="The previous member against the keeper"
      nextLabel="The next member against the keeper"
      onprev={() => step(-1)}
      onnext={() => step(1)}
      data-anchor="duplicates.cycle"
      labelAttrs={{ "data-anchor": "duplicates.cycle.label" }}
    />
  {/if}
{/snippet}

<section class="screen" data-screen="duplicates" aria-label="Duplicates" aria-busy={loading}>
  <ScreenHead
    title="Duplicate Review"
    subtitle="Near-duplicates found across packs. Nothing is ever auto-deleted — you decide."
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
    end={rows.length > 0 ? progress : undefined}
  />
  {#if failure}
    <EmptyState icon="nav-duplicates" title="The duplicates could not be listed" line={failure}>
      {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
    </EmptyState>
  {:else if loading}
    <div class="waiting"><Spinner label="Looking for duplicates" size="24" /></div>
  {:else if rows.length === 0}
    <EmptyState variant="pane" icon="nav-duplicates" title="No duplicates left to review." line="Lodestash flags byte-identical and near-identical assets across packs. Nothing is ever deleted for you." />
  {:else}
    <div class="queue">
      <div class="list" data-anchor="duplicates.list">
        <div class="list-head">
          <SectionHeading text="GROUPS" flush textAttrs={{ "data-anchor": "duplicates.list.heading" }} />
          <span class="hint"><Text variant="note">↑ ↓ to move</Text></span>
        </div>
        <!-- One tab stop: the row under the cursor; ↑ ↓ Home End move it (DESIGN-GUIDELINES §9). -->
        <div class="rows" role="listbox" aria-label="Duplicate groups" tabindex="-1" bind:this={list} onkeydown={key}>
          {#each rows as row (row.id)}
            {@const g = row.group}
            {@const lead = g.assets.find((a) => a.id === g.keeper_id) ?? g.assets[0]}
            {@const on = row.id === active}
            <QueueRow
              id={rowId(row.id)}
              name={lead?.name ?? "Group"}
              kind={kindLine(g)}
              end={row.outcome ?? `×${g.assets.length}`}
              tone={typeTone(lead?.media_type ?? "model_3d")}
              active={on}
              decided={row.outcome !== null}
              tabindex={on || (active === null && row === rows[0]) ? 0 : -1}
              data-group={row.id}
              data-anchor={on ? "duplicates.row.on" : row.id === plainRow ? "duplicates.row" : undefined}
              nameAttrs={{ "data-anchor": row.id === plainRow ? "duplicates.row.name" : undefined }}
              kindAttrs={{ "data-anchor": row.id === plainRow ? "duplicates.row.kind" : undefined }}
              endAttrs={{ "data-anchor": row.id === plainRow ? "duplicates.row.count" : row.id === decidedRow ? "duplicates.row.outcome" : undefined }}
              onclick={() => onactive?.(row.id)}
            />
          {/each}
        </div>
      </div>
      <div class="pane" aria-busy={busy}>
        {#if allDone}
          <EmptyState
            variant="pane"
            icon="nav-duplicates"
            title="No duplicates left to review."
            line="Lodestash flags byte-identical and near-identical assets across packs. Nothing is ever deleted for you."
            titleAttrs={{ "data-anchor": "duplicates.empty.title" }}
            lineAttrs={{ "data-anchor": "duplicates.empty.line" }}
          />
        {:else if entry && entry.outcome !== null}
          <EmptyState variant="pane" icon="nav-duplicates" title="This group is reviewed — {entry.outcome.replace('✓ ', '')}." line="↑ ↓ to the groups still open." />
        {:else if open && keeper && member}
          {@const g = open.group}
          <div data-review={open.id} data-member={member.id}>
            <ReviewHead
              icon="nav-duplicates"
              title={g.kind === "exact" ? "Duplicate" : "Possible duplicate"}
              reason={g.reason}
              end={g.assets.length > 2 ? cycle : undefined}
              titleAttrs={{ "data-anchor": "duplicates.group.title" }}
              reasonAttrs={{ "data-anchor": "duplicates.group.reason" }}
            />
            <div class="pair">
              <div class="legend">
                <Text variant="accent">◆ keeper</Text>
                <Text variant="note">highest status, then first indexed</Text>
              </div>
              {#each sides as s, i (s.asset.id)}
                {@const a = s.asset}
                {@const unknown = userStatus(a.status) === "unidentified"}
                <MemberCard
                  name={a.name}
                  meta={whereLine(s)}
                  src={a.preview_url}
                  tone={typeTone(a.media_type)}
                  sound={a.media_type === "audio"}
                  {unknown}
                  keeper={i === 0}
                  data-side={a.id}
                  data-anchor={i === 0 ? "duplicates.member" : "duplicates.member.other"}
                  ribbonAttrs={{ "data-anchor": "duplicates.keeper" }}
                  thumbAttrs={{ "data-anchor": i === 0 ? "duplicates.member.thumb" : undefined }}
                  nameAttrs={{ "data-anchor": i === 0 ? "duplicates.member.name" : undefined }}
                />
              {/each}
            </div>
            <CompareTable rows={table} variant="review" data-anchor="duplicates.stats" anchors={{ row: "duplicates.stat", key: "duplicates.stat.key", differ: "duplicates.stat.differ", same: "duplicates.stat.same" }} />
            <div class="diff">
              <Text variant="note">{differing ? `${differing} ${differing === 1 ? "row differs" : "rows differ"} — gold. Rows that agree stay dim.` : "Every row agrees."}</Text>
            </div>
            <div class="footer">
              <Button size="action" disabled={busy} title="{member.name} is not a duplicate of {keeper.name}: both stay" onclick={() => onkeep?.(g, member)} data-anchor="duplicates.keep">Keep both</Button>
              <Button size="action" variant="outline-arcane" disabled={busy} title="Add {member.name}'s tags to {keeper.name}" onclick={() => onmerge?.(g, member)} data-anchor="duplicates.merge">Merge tags</Button>
              <Button size="action" variant="danger" disabled={busy} title="Remove {member.name} from the library — to the Trash" onclick={() => ontrash?.(g, member)} data-anchor="duplicates.trash">Remove duplicate</Button>
              <span class="line"><Text variant="hint">Remove is catalog-only — the file stays on disk, the asset waits in the Trash.</Text></span>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</section>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }

  .queue {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .list {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    box-sizing: content-box;
    width: var(--queue-w);
    min-height: 0;
    border-right: 1px solid var(--ls-border);
  }

  .list-head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-12) var(--space-14) var(--space-8);
  }

  .hint {
    display: flex;
    margin-left: auto;
  }

  .rows {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
    padding: 0 var(--space-8) var(--space-12);
    overflow-y: auto;
    outline: none;
  }

  .pane {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: var(--space-16) var(--space-20);
  }

  .pair {
    display: grid;
    grid-template-columns: var(--legend-w) minmax(0, 1fr) minmax(0, 1fr);
    gap: var(--space-12);
    margin-bottom: var(--space-12);
  }

  .legend {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    gap: var(--space-2);
    padding-bottom: var(--space-8);
  }

  /* A flex box, so the line's own 10 px sets its height (not the pane's 13 px strut). */
  .diff {
    display: flex;
    margin: var(--space-6) 0 var(--space-14);
  }

  .footer {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding-top: var(--space-14);
    border-top: 1px solid var(--ls-border);
  }

  .line {
    display: flex;
    margin-left: auto;
  }
</style>
