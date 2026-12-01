<script lang="ts">
  import type { JobRow } from "../../api/generated";
  import { Button, ProgressBar, Spinner, Text, TextLink, Tray } from "../../ui";
  import { aggregate, headline, isActive, isMeasured, jobMark, rowLine, stateLine } from "./jobs";

  /**
   * The jobs tray (UI-SPEC §18; DESIGN-GUIDELINES §7 "Jobs / progress"; drawn in designs 2 §13):
   * long-running work — identify, import, export, extraction — with its progress and a way to stop
   * it. A dock at the main pane's bottom-left corner, present only while there is something to
   * report: a job that has not finished, or one that just did.
   *
   * The head: **Jobs**, how many run, and — once nothing runs — **dismiss**; under it, while
   * anything measured runs, the gold meter over all of it. Then a well per job: its mark (◌ while
   * it waits or runs, ✓ done, ◼ stopped, ✕ failed), its label, a mono line (who asked and how far;
   * then what it did), its own arcane bar and **Stop** while it runs. Gold is the aggregate, arcane
   * the job. A job whose amount of work is not known draws a spinner, never an empty bar. A job
   * waiting for the person's approval has **Review…** in Stop's place (R9): it opens the approval
   * prompt, where Deny is — stopping a request is denying it. Nothing runs while it waits, so it
   * has no bar and no spinner.
   *
   * It holds nothing. `active` and `finished` are `list_jobs`' rows (the change feed's `jobs_gen`
   * re-reads them); **Stop** and **dismiss** are intents. Like the staging tray it is a dock, not
   * an overlay: it pushes no keymap scope, and Escape inside it hands focus back.
   */
  let {
    active,
    finished,
    stopping = [],
    onstop,
    onreview,
    ondismiss,
  }: {
    /** Jobs that have not finished, in the order they started. */
    active: readonly JobRow[];
    /** Jobs that ended since the tray was last dismissed, newest first. */
    finished: readonly JobRow[];
    /** Ids of jobs a Stop has been asked for and not yet answered. */
    stopping?: readonly string[];
    onstop?: (job: JobRow) => void;
    /** Open the approval prompt on a job waiting for the person (UI-SPEC §11.6b). */
    onreview?: (job: JobRow) => void;
    ondismiss?: () => void;
  } = $props();

  const total = $derived(aggregate(active));
  const rows = $derived([...active, ...finished]);
  /** The contract measures the first row's parts. */
  const at = (i: number, name: string) => (i === 0 ? name : undefined);
</script>

{#if rows.length > 0}
  <Tray title="Jobs" placement="inline" tone="neutral" titleAttrs={{ "data-anchor": "jobs.title" }} data-jobs data-anchor="jobs">
    {#snippet meta()}
      <Text variant="count" aria-live="polite" data-jobs-count data-anchor="jobs.count">{headline(active)}</Text>
    {/snippet}
    {#snippet action()}
      {#if active.length === 0}
        <TextLink tone="dim" hover="text" size="11" onclick={() => ondismiss?.()} data-jobs-dismiss data-anchor="jobs.dismiss">dismiss</TextLink>
      {/if}
    {/snippet}

    {#if total}
      <div class="all">
        <ProgressBar value={total.done} max={total.total} label="All running jobs" valueText="{total.done} / {total.total}" hideLabel trackAttrs={{ "data-anchor": "jobs.meter" }} fillAttrs={{ "data-anchor": "jobs.meter.fill" }} />
      </div>
    {/if}
    <ul class="rows" aria-label="Jobs">
      {#each rows as job, i (job.job_id)}
        {@const running = isActive(job)}
        {@const mark = jobMark(job)}
        <li class="job" class:ended={!running} data-job={job.job_id} data-state={job.state} data-anchor={at(i, "jobs.row")}>
          <span class="mark {mark.tone}" aria-hidden="true" data-anchor={at(i, "jobs.row.mark")}>{mark.glyph}</span>
          <div class="body">
            <div class="label" title={job.label} data-anchor={at(i, "jobs.row.label")}>{job.label}</div>
            <div class="line" class:failed={job.state === "error"} data-anchor={at(i, "jobs.row.line")}>{rowLine(job)}</div>
            {#if running && job.state !== "awaiting_approval"}
              <div class="bar">
                {#if job.state === "running" && isMeasured(job)}
                  <ProgressBar value={job.done} max={job.total} label={job.label} valueText={stateLine(job)} tone="arcane" size="thin" hideLabel trackAttrs={{ "data-anchor": at(i, "jobs.row.bar") }} />
                {:else}
                  <Spinner label={job.label} size="12" />
                {/if}
              </div>
            {/if}
          </div>
          {#if job.state === "awaiting_approval" && onreview}
            <Button size="line" onclick={() => onreview(job)} aria-label="Review {job.label}" data-jobs-review data-anchor={at(i, "jobs.review")}>Review…</Button>
          {:else if running && job.cancellable}
            <Button size="line" disabled={stopping.includes(job.job_id)} onclick={() => onstop?.(job)} aria-label="Stop {job.label}" data-anchor={at(i, "jobs.stop")}>Stop</Button>
          {/if}
        </li>
      {/each}
    </ul>
  </Tray>
{/if}

<style>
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

  /* A job's well: the tray's rows are the staging tray's tiles without their gold. */
  .job {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    min-width: 0;
    padding: var(--space-8) var(--space-10);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .mark {
    flex: none;
    font-size: var(--fs-12);
  }

  .arcane {
    color: var(--ls-arcane);
  }

  .success {
    color: var(--ls-success);
  }

  .warning {
    color: var(--ls-warning);
  }

  .danger {
    color: var(--ls-danger);
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .label {
    overflow: hidden;
    font-size: var(--fs-12);
    color: var(--ls-text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Ended, the well is quieter: what it did is the news, not its name. */
  .ended .label {
    color: var(--ls-text-muted);
  }

  .line {
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .line.failed {
    color: var(--ls-danger);
  }

  .bar {
    display: flex;
    margin-top: var(--space-6);
  }

  .bar > :global(*) {
    flex: 1;
  }
</style>
