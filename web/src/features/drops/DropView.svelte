<script lang="ts">
  import type { DroppedSet } from "../../api/generated";
  import { portal } from "../../app/overlay";
  import { Button, Dialog, Icon } from "../../ui";
  import { addable, addLabel, moreLine, verdictLine } from "./drops";

  /**
   * What drag-in draws (UI-SPEC §0.6), as the prototype draws it: while files are over the window,
   * a full-window overlay with a gold dashed border round a panel — the folder mark, *Drop folders
   * to add them to your library* and that files stay where they are; after a drop, the question
   * *Add to your library?* with a well per dropped path — `+` and a gold verdict for a new
   * library, `⊘` and a dim one for anything that is not added — and **Cancel** / **Add N folders**
   * (focused as it opens). With nothing addable it is **Close — nothing to add** alone, the gold
   * primary, focused (contract state `drop+none`).
   *
   * Only what is drawn: `app/DropFlow.svelte` reads the drop and answers it.
   */
  let {
    over = false,
    shown = null,
    busy = false,
    onreply,
  }: {
    /** A drag is over the window. */
    over?: boolean;
    /** The drop waiting for an answer, as `dropped_paths` listed it. */
    shown?: DroppedSet | null;
    busy?: boolean;
    /** Add (`true`) or forget (`false`) the drop. */
    onreply?: (add: boolean) => void;
  } = $props();

  const count = $derived(shown ? addable(shown) : 0);
  /** The wells the contract measures: the first path that becomes a library, and the first that does not. */
  const firstAdd = $derived(shown ? shown.items.findIndex((x) => x.verdict === "add") : -1);
  const firstRefused = $derived(shown ? shown.items.findIndex((x) => x.verdict !== "add") : -1);
</script>

{#if over}
  <div class="over" use:portal role="status" aria-live="polite" data-drop-overlay data-anchor="drop.overlay">
    <div class="panel" data-anchor="drop.panel">
      <div class="mark"><Icon name="folder-open" size="32" bleed /></div>
      <p class="title" data-anchor="drop.title">Drop folders to add them to your library</p>
      <p class="line">Files stay where they are — Lodestash only references them.</p>
    </div>
  </div>
{/if}

<Dialog
  open={shown !== null}
  title="Add to your library?"
  description="Each new folder becomes a library, indexed where it is. Nothing is copied, moved or changed."
  size="ask"
  onclose={() => onreply?.(false)}
  panelAttrs={{ "data-drop-dialog": "", "data-anchor": "drop.dialog" }}
  titleAttrs={{ "data-anchor": "drop.title" }}
>
  {#if shown}
    <ul class="items">
      {#each shown.items as item, i (`${i}:${item.path}`)}
        {@const add = item.verdict === "add"}
        <li class:add data-verdict={item.verdict} data-anchor={i === firstAdd ? "drop.item.add" : i === firstRefused ? "drop.item" : undefined}>
          <span class="glyph" aria-hidden="true">{add ? "+" : "⊘"}</span>
          <span class="text">
            <span class="path" data-anchor={add ? "drop.item.path" : undefined}>{item.path}</span>
            <span class="verdict" data-anchor={add || (count === 0 && i === firstRefused) ? "drop.item.verdict" : undefined}>{verdictLine(item)}</span>
          </span>
        </li>
      {/each}
    </ul>
    {#if shown.more > 0}<p class="more">{moreLine(shown.more)}</p>{/if}
  {/if}
  {#snippet footer()}
    {#if count === 0}
      <Button variant="primary" size="dialog" data-autofocus="" onclick={() => onreply?.(false)} data-anchor="drop.close">Close — nothing to add</Button>
    {:else}
      <Button variant="secondary" size="dialog" disabled={busy} onclick={() => onreply?.(false)} data-anchor="drop.cancel">Cancel</Button>
      <Button variant="primary" size="dialog" data-autofocus="" disabled={busy} onclick={() => onreply?.(true)} data-anchor="drop.add">{addLabel(count)}</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  /* The OS drag is the shell's, not the page's: the overlay only says what a drop does. */
  .over {
    position: fixed;
    inset: 0;
    z-index: var(--z-toast);
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--ls-backdrop-a60);
    border: var(--bw-3) dashed var(--ls-gold);
    pointer-events: none;
  }

  .panel {
    padding: var(--space-20) var(--space-24);
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-12);
    box-shadow: var(--shadow-8-32-a60);
    text-align: center;
  }

  .mark {
    margin-bottom: var(--space-6);
    font-size: var(--fs-30);
    color: var(--ls-gold);
  }

  .title {
    margin: 0 0 var(--space-6);
    font-family: var(--ff-display);
    font-size: var(--fs-17);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-0_5);
    color: var(--ls-text);
  }

  .line {
    margin: 0;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .items {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    max-height: 40vh;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .items li {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-8) var(--space-12);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-7);
  }

  .items li.add {
    border-color: var(--ls-gold-a45);
  }

  .glyph {
    flex-shrink: 0;
    font-size: var(--fs-14);
    color: var(--ls-text-dim);
  }

  .add .glyph {
    color: var(--ls-gold);
  }

  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .path {
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .verdict {
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .add .verdict {
    color: var(--ls-gold);
  }

  .more {
    margin: var(--space-8) 0 0;
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }
</style>
