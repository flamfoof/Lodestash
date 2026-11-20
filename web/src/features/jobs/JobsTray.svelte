<script lang="ts">
  import type { JobRow } from "../../api/generated";
  import { Button, ProgressBar, Spinner, Text, TextLink, Tray } from "../../ui";
  import { aggregate, headline, isMeasured, jobTone, originLabel, stateLine } from "./jobs";

  /**
   * The jobs tray (UI-SPEC §18; DESIGN-GUIDELINES §7 "Jobs / progress"): long-running work —
   * identify, import, export, extraction — with its progress and a way to stop it. A dock at the
   * main pane's bottom-left corner, present only while there is something to report: a job that
   * has not finished, or one that just did.
   *
   * It holds nothing. `active` and `finished` are `list_jobs`' rows (the change feed's `jobs_gen`
   * re-reads them); **Stop** and **dismiss** are intents. A job whose amount of work is not known
   * draws a spinner, never an empty bar. Like the staging tray it is a dock, not an overlay: it
   * pushes no keymap scope, and Escape inside it hands focus back.
   */
  let {
    active,
    finished,
    stopping = [],
    onstop,
    ondismiss,
  }: {
    /** Jobs that have not finished, in the order they started. */
    active: readonly JobRow[];
    /** Jobs that ended since the tray was last dismissed, newest first. */
    finished: readonly JobRow[];
    /** Ids of jobs a Stop has been asked for and not yet answered. */
    stopping?: readonly string[];
    onstop?: (job: JobRow) => void;
    ondismiss?: () => void;
  } = $props();

  const total = $derived(aggregate(active));
</script>

{#if active.length > 0 || finished.length > 0}
  <Tray title="Jobs" placement="inline" tone="neutral" data-jobs>
    {#snippet meta()}
      <Text variant="count" aria-live="polite" data-jobs-count>{headline(active)}</Text>
    {/snippet}
    {#snippet action()}
      {#if active.length === 0}
        <TextLink tone="dim" hover="text" size="11" onclick={() => ondismiss?.()} data-jobs-dismiss>dismiss</TextLink>
      {/if}
    {/snippet}

    {#if total}
      <div class="all"><ProgressBar value={total.done} max={total.total} label="All running jobs" valueText="{total.done} / {total.total}" hideLabel /></div>
    {/if}
    <ul class="rows" aria-label="Jobs">
      {#each active as job (job.job_id)}
        <li class="job" data-job={job.job_id} data-state={job.state}>
          <div class="line">
            <span class="label" title={job.label}>{job.label}</span>
            <Text variant="note">{originLabel(job)}</Text>
            {#if job.cancellable}
              <Button size="xs" disabled={stopping.includes(job.job_id)} onclick={() => onstop?.(job)} aria-label="Stop {job.label}">Stop</Button>
            {/if}
          </div>
          <div class="progress">
            {#if job.state === "running" && isMeasured(job)}
              <div class="bar"><ProgressBar value={job.done} max={job.total} label={job.label} valueText={stateLine(job)} tone={jobTone(job)} hideLabel /></div>
            {:else}
              <Spinner label={job.label} size="12" />
            {/if}
            <Text variant="count">{stateLine(job)}</Text>
          </div>
        </li>
      {/each}
      {#each finished as job (job.job_id)}
        <li class="job" data-job={job.job_id} data-state={job.state}>
          <div class="line">
            <span class="label" title={job.label}>{job.label}</span>
          </div>
          <Text variant={job.state === "error" ? "warning" : "note"}>{stateLine(job)}</Text>
        </li>
      {/each}
    </ul>
  </Tray>
{/if}

<style>
  /* Layout only. */
  .all {
    margin-bottom: var(--space-10);
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-10);
    margin: 0;
    padding: 0;
    max-height: 40vh;
    overflow-y: auto;
    list-style: none;
  }

  .job {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    min-width: 0;
  }

  .line,
  .progress {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    min-width: 0;
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bar {
    flex: 1;
    min-width: 0;
  }
</style>
