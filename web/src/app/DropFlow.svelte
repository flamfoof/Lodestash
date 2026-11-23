<script lang="ts">
  import { ApiError } from "../api/client";
  import type { DroppedSet } from "../api/generated";
  import { opMutation } from "../data/mutations";
  import { addable, addingLine, addLabel, moreLine, verdictLine } from "../features/drops/drops";
  import { Button, Dialog } from "../ui";
  import { portal } from "./overlay";
  import type { Services } from "./services.svelte";

  /**
   * Drag-in (UI-SPEC §0.6; DESIGN-GUIDELINES §7 "Drag & drop"): folders dropped on the window
   * become libraries, in place.
   *
   * The page never sees a dropped file — the window has no IPC and a DOM drop has no path. The
   * desktop shell hands the drop to the engine, and the feed says so (`services.drops`: a drag over
   * the window, the id of the drop waiting). While a drag is over the window a full-window overlay
   * with a gold dashed border says what a drop does. Once dropped, `dropped_paths` lists each path
   * with what adding it would do, and nothing happens until the person answers: **Add** is
   * `answer_drop` with `add`, which scans each new folder as `add_source` does (a job each, in the
   * tray, its failure said); **Cancel**, Escape or ✕ forget the drop. Originals are never copied,
   * moved or written to — the dialog says so.
   *
   * Nothing here asks the engine anything until the feed has announced a drop: a window with no
   * desktop (the gate's) never reaches the seam.
   */
  let { services }: { services: Services } = $props();

  // svelte-ignore state_referenced_locally
  const { client, mutations, toasts, follows, drops } = services;
  const answer = opMutation(client, "answer_drop", ["jobs", "catalog"]);

  /** The drop on screen, as `dropped_paths` listed it. */
  let shown = $state.raw<DroppedSet | null>(null);
  let busy = $state(false);
  /** The id last read, so one announcement is read once. */
  let read: number | null = null;

  $effect(() => {
    const id = drops.id;
    if (id === null) {
      // Answered (here, or by the engine replacing it): nothing waits any more.
      read = null;
      if (!busy) shown = null;
      return;
    }
    if (id === read) return;
    read = id;
    void load(id);
  });

  async function load(id: number) {
    try {
      const state = (await client.call("dropped_paths", {}, { signal: new AbortController().signal })).data;
      if (drops.id !== id) return; // a newer drop arrived meanwhile: its own read follows
      shown = state.drop ?? null;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      services.report(e);
    }
  }

  async function reply(add: boolean) {
    const set = shown;
    if (!set || busy) return;
    busy = true;
    try {
      const done = await mutations.run(answer, { id: set.id, add });
      shown = null;
      const jobs = done.data.jobs;
      if (!add) return;
      if (jobs.length > 0) toasts.show(addingLine(jobs.length));
      for (const job of jobs)
        follows.follow(job.job_id, (row) => {
          if (row.state === "error") toasts.show(`${row.label} did not add a library: ${row.error ?? "the app did not say why"}`, { tone: "warning" });
        });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      // A drop answered elsewhere or replaced (409): the newer one, if any, is read again.
      shown = null;
      toasts.error(e);
    } finally {
      busy = false;
    }
  }

  const count = $derived(shown ? addable(shown) : 0);
</script>

{#if drops.over}
  <div class="over" use:portal role="status" aria-live="polite" data-drop-overlay>
    <div class="panel">
      <p class="title">Drop folders to add them to your library</p>
      <p class="line">Files stay where they are — Lodestash only references them.</p>
    </div>
  </div>
{/if}

<Dialog
  open={shown !== null}
  title="Add to your library?"
  description="Each new folder becomes a library, indexed where it is. Nothing is copied, moved or changed."
  size="md"
  onclose={() => void reply(false)}
  panelAttrs={{ "data-drop-dialog": "" }}
>
  {#if shown}
    <ul class="items">
      {#each shown.items as item, i (`${i}:${item.path}`)}
        <li class:add={item.verdict === "add"} data-verdict={item.verdict}>
          <span class="path">{item.path}</span>
          <span class="verdict">{verdictLine(item)}</span>
        </li>
      {/each}
    </ul>
    {#if shown.more > 0}<p class="more">{moreLine(shown.more)}</p>{/if}
  {/if}
  {#snippet footer()}
    {#if count === 0}
      <Button variant="primary" data-autofocus="" onclick={() => void reply(false)}>Close — nothing to add</Button>
    {:else}
      <Button variant="secondary" disabled={busy} onclick={() => void reply(false)}>Cancel</Button>
      <Button variant="primary" data-autofocus="" disabled={busy} onclick={() => void reply(true)}>{addLabel(count)}</Button>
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
    text-align: center;
  }

  .title {
    margin: 0 0 var(--space-6);
    font-family: var(--ff-display);
    font-size: var(--fs-17);
    font-weight: var(--fw-700);
    color: var(--ls-gold);
  }

  .line {
    margin: 0;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .items {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    max-height: 40vh;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .items li {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-8) var(--space-10);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .items li.add {
    border-color: var(--ls-gold-a40);
  }

  .path {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text);
    overflow-wrap: anywhere;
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
