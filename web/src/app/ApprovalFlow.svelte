<script lang="ts">
  import { ApiError } from "../api/client";
  import { frameMutations, frameResources } from "../data/frame";
  import { useResource } from "../data/query.svelte";
  import { nextUnseen, waitingOldestFirst } from "../features/jobs/approval";
  import ApprovalDialog from "../features/jobs/ApprovalDialog.svelte";
  import { approvals } from "./approvals.svelte";
  import type { Services } from "./services.svelte";

  /**
   * The agent approval prompt on the engine (UI-SPEC §11.6b; KANBAN R9), beside the screens so it
   * opens whichever screen is showing. **One prompt at a time, oldest first:** a request that
   * arrives opens it by itself — the oldest waiting one the person has not been shown — and after
   * an answer the next one opens. **Later** puts off every request waiting then; only a newer one
   * opens it by itself again. The jobs dock's and AGENT REQUESTS' **Review…** open it on the one
   * they name (`approvals.show`).
   *
   * What it shows is `approval_preview`, re-read when the catalog or the jobs move, so the diff is
   * against what is stored now. Approve and Deny are `approve_job` / `deny_job`, the same answers
   * AGENT REQUESTS gives; a request decided elsewhere, or no longer waiting, closes the prompt.
   */
  let { services }: { services: Services } = $props();

  // The services are the app's one instance of each; they never change under a mounted screen.
  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = frameResources(client);
  const writes = frameMutations(client);

  const jobs = useResource(cache, () => reads.jobs());
  const shown = $derived(approvals.current);
  const preview = useResource(cache, () => (shown ? reads.approvalPreview(shown) : null));
  /** Requests already shown, or put off with Later: each opens the prompt by itself once. */
  const seen = new Set<string>();
  let busy = $state(false);

  const waiting = $derived(jobs.data ? waitingOldestFirst(jobs.data.active) : null);

  // A request arriving opens the prompt on the oldest one not yet shown, unless one is open.
  $effect(() => {
    if (!jobs.data || shown !== null) return;
    const next = nextUnseen(jobs.data.active, seen);
    if (next) approvals.show(next);
  });
  $effect(() => {
    if (shown) seen.add(shown);
  });
  // Decided elsewhere, cancelled, or never waiting: nothing to answer.
  $effect(() => {
    if (shown && waiting && !waiting.some((j) => j.job_id === shown)) approvals.close();
  });
  $effect(() => {
    if (shown && preview.error?.code === "conflict") approvals.close();
  });

  function later() {
    for (const j of waiting ?? []) seen.add(j.job_id);
    approvals.close();
  }

  async function decide(yes: boolean) {
    const id = shown;
    if (!id || busy) return;
    const label = preview.data?.label ?? (waiting ?? []).find((j) => j.job_id === id)?.label ?? "the request";
    busy = true;
    try {
      await mutations.run(yes ? writes.approve : writes.deny, { job_id: id });
      toasts.show(yes ? `Approved: ${label}` : `Denied: ${label}`, { tone: yes ? "success" : "muted" });
      if (approvals.current === id) approvals.close();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      // Decided a moment ago elsewhere: there is nothing left to answer.
      if (e.code === "conflict" && approvals.current === id) approvals.close();
    } finally {
      busy = false;
    }
  }
</script>

{#if shown}
  {#key shown}
    <ApprovalDialog
      open={true}
      preview={preview.data?.job_id === shown ? preview.data : null}
      error={preview.error && preview.error.code !== "conflict" ? preview.error.message : null}
      {busy}
      onapprove={() => void decide(true)}
      ondeny={() => void decide(false)}
      onlater={later}
    />
  {/key}
{/if}
