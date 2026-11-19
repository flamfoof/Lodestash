<script lang="ts">
  import { tick } from "svelte";
  import { Button, DockTab, DotLabel, Input, Text, TextLink, Thumb, Tray, TypeMark } from "../../ui";
  import { ACTIONS, intentFor, whyNot, type AssetActionId, type AssetIntent } from "../asset/actions";
  import type { AssetSummary, ProjectRef } from "../asset/model";
  import { destPath, destSubfolder, typeLabel, typeTone } from "../asset/present";
  import { countLabel, dependencyLine, missingLine } from "./staging";

  /**
   * The staging tray (UI-SPEC §16.2, FEATURES §7.6): the shortlist built while browsing, docked
   * bottom-right, and the way it leaves — **Import all** into the open project, or **Export to
   * folder…**, which needs no project at all.
   *
   * **One tray** (ADR-0010, `docs/decisions/ADR-0010-one-staging-tray.md`). It shows
   * the staged assets it is handed and does not care whose they are: with a project, they are that
   * project's; before any project is connected they are the catalog's one project-less tray, which
   * the first connected project adopts. So with `project` null the tray is still here and still
   * useful — it names no project, has no destination row, Import all says why it cannot run, and
   * Export to folder… works.
   *
   * It holds nothing: the tiles are `items`, the counts are props (the dependency closure is the
   * engine's to compute), and every button asks `actions.ts` for its intent — `clear` is the one
   * stage toggle on a fully staged set, so it unstages them all. The destination field shows
   * `Assets/<subfolder>/` and, when an edit is committed (Enter or leaving the field), reports the
   * subfolder; whoever owns the project persists it.
   *
   * **With nothing staged** (DESIGN-GUIDELINES §7) the tray is not hidden, and does not sit over
   * the grid either: it is put away as its **tab** in the same corner, and pressing the tab opens
   * the empty tray — the head, and the line that says what the tray is for. `hide` (or Escape
   * inside it) puts the tab back. Open or put away is the owner's view state (`open`, `onopen`)
   * and only matters while the tray is empty: a tray with picks in it is always open. Focus
   * follows the swap — into the tray when it opens, back to the tab when it is hidden. `tab`
   * false is for a screen nothing is staged from: there an empty tray draws nothing.
   */
  let {
    items,
    fileCount,
    missing = 0,
    project,
    open = false,
    tab = true,
    onintent,
    ondest,
    onopen,
  }: {
    /** The staged assets, in the tray's order. */
    items: readonly AssetSummary[];
    /** Files an import would copy: the picks and what they link to. Undefined while not known. */
    fileCount?: number;
    /** Linked files that cannot be found, and will be skipped. */
    missing?: number;
    /** The active import target; null before any project is connected. */
    project: ProjectRef | null;
    onintent?: (intent: AssetIntent) => void;
    /** With nothing staged: whether the empty tray is open, rather than put away as its tab. */
    open?: boolean;
    /** With nothing staged and not open: whether the tab is offered. */
    tab?: boolean;
    /** The destination was edited and committed: the subfolder under `Assets/` to store. */
    ondest?: (dest: string) => void;
    /** The tab was pressed (true), or the empty tray hidden (false). */
    onopen?: (open: boolean) => void;
  } = $props();

  // The two controls that stand in for each other, so focus can follow the swap.
  const at: { tab: HTMLElement | null; hide: HTMLElement | null } = { tab: null, hide: null };
  const mark = (which: "tab" | "hide") => (el: HTMLElement) => {
    at[which] = el;
    return () => {
      if (at[which] === el) at[which] = null;
    };
  };

  async function setOpen(next: boolean) {
    onopen?.(next);
    await tick();
    (next ? at.hide : at.tab)?.focus();
  }

  function hideOnEscape(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.preventDefault(); // the tray's Escape, not the page's
    void setOpen(false);
  }

  const ctx = $derived({ targets: items, project });
  const blocked = $derived(whyNot("import", ctx));
  const skipped = $derived(missingLine(missing));
  const importLabel = $derived(project ? `Import all → ${project.name}` : "Import all");

  function run(id: AssetActionId) {
    const intent = intentFor(id, ctx);
    if (intent) onintent?.(intent);
  }
</script>

{#if items.length > 0}
  <Tray title="Staging" icon="action-stage" iconBox="8" titleAttrs={{ "data-anchor": "staging.title" }} data-anchor="staging">
    {#snippet meta()}
      {#if project}
        <DotLabel label={project.name} dot={project.color ?? undefined} data-anchor="staging.project" dotAttrs={{ "data-anchor": "staging.project.dot" }} />
      {/if}
      <Text variant="count" aria-live="polite" data-anchor="staging.count">{countLabel(items.length)}</Text>
    {/snippet}
    {#snippet action()}
      <TextLink tone="dim" hover="danger" size="11" disabled={whyNot("stage", ctx) !== undefined} title={whyNot("stage", ctx) ?? "Unstage everything"} onclick={() => run("stage")} data-anchor="staging.clear">clear</TextLink>
    {/snippet}

    <ul class="tiles" aria-label="Staged assets" data-anchor="staging.tiles">
      {#each items as item, i (item.id)}
        {@const picture = item.media_type === "audio" ? null : item.preview_url}
        <li class="tile" title={item.name} aria-label="{item.name}, {typeLabel(item.media_type)}">
          <Thumb
            size="tile"
            tone={typeTone(item.media_type)}
            src={picture}
            data-anchor={i === 0 ? "staging.tile" : item.media_type === "audio" ? "staging.tile.sound" : undefined}
          >
            {#if !picture}<TypeMark tone={typeTone(item.media_type)} size="lg" data-anchor={item.media_type === "audio" ? "staging.tile.mark" : undefined} />{/if}
          </Thumb>
        </li>
      {/each}
    </ul>

    <div class="deps">
      <Text variant="note" data-anchor="staging.deps">{dependencyLine(items.length, fileCount)}</Text>
      {#if skipped}<Text variant="warning">{skipped}</Text>{/if}
    </div>

    {#if project}
      <div class="dest">
        <Text variant="prefix" title="{project.name} /" data-anchor="staging.dest.label">→ {project.name} /</Text>
        <Input
          label="Destination folder in {project.name}"
          hideLabel
          size="dense"
          mono
          fill
          value={destPath(project)}
          spellcheck={false}
          onchange={(event) => ondest?.(destSubfolder(event.currentTarget.value))}
          data-anchor="staging.dest"
        />
      </div>
    {/if}

    <div class="go">
      <span class="primary">
        <Button variant="primary" size="block" disabled={blocked !== undefined} title={blocked ?? importLabel} onclick={() => run("import")} data-anchor="staging.import">
          {importLabel}
        </Button>
      </span>
      <Button icon={ACTIONS.export.icon} iconBox="10" disabled={whyNot("export", ctx) !== undefined} title={whyNot("export", ctx) ?? "Copy these files to a folder you choose — no project needed"} onclick={() => run("export")}>
        Export to folder…
      </Button>
    </div>
    <div class="caption"><Text variant="note" center data-anchor="staging.caption">picks + linked files only — never the whole pack</Text></div>
  </Tray>
{:else if open}
  <Tray title="Staging" icon="action-stage" iconBox="8" titleAttrs={{ "data-anchor": "staging.title" }} data-anchor="staging" onkeydown={hideOnEscape}>
    {#snippet meta()}
      {#if project}
        <DotLabel label={project.name} dot={project.color ?? undefined} data-anchor="staging.project" dotAttrs={{ "data-anchor": "staging.project.dot" }} />
      {/if}
      <Text variant="count" data-anchor="staging.count">{countLabel(0)}</Text>
    {/snippet}
    {#snippet action()}
      <TextLink tone="dim" hover="text" size="11" title="Put the tray away" onclick={() => setOpen(false)} data-anchor="staging.hide" {@attach mark("hide")}>hide</TextLink>
    {/snippet}
    <Text variant="empty" data-anchor="staging.empty">Stage candidates as you browse, then import the keepers together.</Text>
  </Tray>
{:else if tab}
  <DockTab
    label="Staging"
    icon="action-stage"
    iconBox="7"
    title="Open the staging tray — nothing is staged yet"
    onclick={() => setOpen(true)}
    data-anchor="staging.tab"
    {@attach mark("tab")}
  />
{/if}

<style>
  /* Layout only: the tray's rows and the space between them. */
  .tiles {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-6);
    margin: 0 0 var(--space-10);
    padding: 0;
    list-style: none;
  }

  .tile {
    display: flex;
  }

  .deps {
    margin-bottom: var(--space-8);
  }

  .dest {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-bottom: var(--space-10);
  }

  .go {
    display: flex;
    gap: var(--space-8);
  }

  .primary {
    display: flex;
    flex: 1;
    min-width: 0;
  }

  .caption {
    margin-top: var(--space-6);
  }
</style>
