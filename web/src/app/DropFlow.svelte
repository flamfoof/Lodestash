<script lang="ts">
  import { ApiError } from "../api/client";
  import type { DroppedSet } from "../api/generated";
  import { opMutation } from "../data/mutations";
  import DropView from "../features/drops/DropView.svelte";
  import { addingLine } from "../features/drops/drops";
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
   * moved or written to — the dialog says so. What is drawn is `features/drops/DropView.svelte`.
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
</script>

<DropView over={drops.over} {shown} {busy} onreply={(add) => void reply(add)} />
