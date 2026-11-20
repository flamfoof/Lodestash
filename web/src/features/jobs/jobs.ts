// What the jobs tray says about a job (UI-SPEC §18; DESIGN-GUIDELINES §7 "Jobs / progress") —
// pure, so every state's wording is tested without a browser.

import type { JobRow, Jobs } from "../../api/generated";

/** AI work is arcane; ingest, I/O and import are gold (DESIGN-GUIDELINES §7). */
export const jobTone = (job: Pick<JobRow, "kind">): "arcane" | "gold" => (["identify", "appraise", "write_tags", "embed"].includes(job.kind) ? "arcane" : "gold");

export const isActive = (job: Pick<JobRow, "state">): boolean => ["awaiting_approval", "queued", "running"].includes(job.state);

/** Whether the job's amount of work is known: `total: 0` is "not yet" — a spinner, never an empty bar. */
export const isMeasured = (job: Pick<JobRow, "total">): boolean => job.total > 0;

const ORIGIN: Record<string, string> = { user: "you", agent: "an agent", background: "background" };

/** Who asked, as the row's note. An origin this build does not know is shown as sent. */
export const originLabel = (job: Pick<JobRow, "origin">): string => ORIGIN[job.origin] ?? job.origin;

/** One line saying where the job is, after its label. */
export function stateLine(job: JobRow): string {
  switch (job.state) {
    case "awaiting_approval":
      return "waiting for your approval";
    case "queued":
      return "queued";
    case "running":
      return isMeasured(job) ? `${job.done} / ${job.total}` : "working…";
    case "done":
      return job.changed === null || job.changed === undefined ? "done" : `done · ${job.changed} changed`;
    case "cancelled":
      return "stopped";
    case "error":
      return job.error?.trim() || "failed";
    default:
      return job.state;
  }
}

/** The head's meter over every measured running job: [done, total]; null when none is measured. */
export function aggregate(active: readonly JobRow[]): { done: number; total: number } | null {
  const measured = active.filter((j) => j.state === "running" && isMeasured(j));
  if (measured.length === 0) return null;
  return { done: measured.reduce((n, j) => n + Math.min(j.done, j.total), 0), total: measured.reduce((n, j) => n + j.total, 0) };
}

/** "2 running", "1 waiting", "all done" — the head's count. */
export function headline(active: readonly JobRow[]): string {
  if (active.length === 0) return "all done";
  const waiting = active.filter((j) => j.state !== "running").length;
  const running = active.length - waiting;
  return [running ? `${running} running` : "", waiting ? `${waiting} waiting` : ""].filter(Boolean).join(" · ");
}

/**
 * The finished jobs the tray still shows: those that ended after the window opened (or after the
 * last **dismiss**), newest first — a job from an earlier session is history, not news. Jobs with
 * no end time are left out: an ended job the engine cannot date cannot be called new.
 */
export function unseen(jobs: Pick<Jobs, "recent">, sinceSeconds: number): JobRow[] {
  return jobs.recent.filter((j) => typeof j.finished_at === "number" && j.finished_at >= sinceSeconds);
}
