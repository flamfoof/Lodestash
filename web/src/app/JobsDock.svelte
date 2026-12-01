<script lang="ts">
  import { ApiError } from "../api/client";
  import type { JobRow } from "../api/generated";
  import { frameMutations, frameResources } from "../data/frame";
  import { useResource } from "../data/query.svelte";
  import { unseen } from "../features/jobs/jobs";
  import JobsTray from "../features/jobs/JobsTray.svelte";
  import { approvals } from "./approvals.svelte";
  import type { Services } from "./services.svelte";

  /**
   * The jobs tray on the engine (plan P7 Screens A, item 0): `list_jobs`, re-read whenever the
   * change feed's `jobs_gen` moves, and **Stop** as `cancel_job`. The only view state is what the
   * person has already been told: finished jobs are shown from the moment this window opened, and
   * **dismiss** moves that moment to now.
   */
  let { services }: { services: Services } = $props();

  // The services are the app's one instance of each; they never change under a mounted screen.
  // svelte-ignore state_referenced_locally
  const { client, cache, mutations } = services;
  const reads = frameResources(client);
  const writes = frameMutations(client);

  const jobs = useResource(cache, () => reads.jobs());
  /** The window's moment, Unix milliseconds — what `finished_at_ms` is compared to (`unseen`). */
  let since = $state(Date.now());
  let stopping = $state<string[]>([]);

  const active = $derived(jobs.data?.active ?? []);
  const finished = $derived(jobs.data ? unseen(jobs.data, since) : []);

  function dismiss() {
    since = Date.now();
  }

  async function stop(job: JobRow) {
    stopping = [...stopping, job.job_id];
    try {
      await mutations.run(writes.cancel, { job_id: job.job_id });
    } catch (e) {
      // Reported by the mutations' sink unless it is the kind a form would show; there is no form.
      if (e instanceof ApiError && e.policy === "inline") services.toasts.error(e);
      else if (!(e instanceof ApiError)) throw e;
    } finally {
      stopping = stopping.filter((id) => id !== job.job_id);
    }
  }
</script>

<JobsTray {active} {finished} {stopping} onstop={stop} onreview={(job) => approvals.show(job.job_id)} ondismiss={dismiss} />
