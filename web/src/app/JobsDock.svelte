<script lang="ts">
  import { ApiError } from "../api/client";
  import type { JobRow } from "../api/generated";
  import { frameMutations, frameResources } from "../data/frame";
  import { useResource } from "../data/query.svelte";
  import { unseen } from "../features/jobs/jobs";
  import JobsTray from "../features/jobs/JobsTray.svelte";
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
  let since = $state(Date.now() / 1000);
  /** What the last dismiss put away, by id: the engine's whole-second dates cannot tell (`unseen`). */
  let dismissed = $state<ReadonlySet<string>>(new Set());
  let stopping = $state<string[]>([]);

  const active = $derived(jobs.data?.active ?? []);
  const finished = $derived(jobs.data ? unseen(jobs.data, since, dismissed) : []);

  function dismiss() {
    dismissed = new Set(finished.map((j) => j.job_id));
    since = Date.now() / 1000;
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

<JobsTray {active} {finished} {stopping} onstop={stop} ondismiss={dismiss} />
