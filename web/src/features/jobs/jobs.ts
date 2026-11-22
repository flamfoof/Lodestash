// What the jobs tray says about a job (UI-SPEC §18; DESIGN-GUIDELINES §7 "Jobs / progress") —
// pure, so every state's wording is tested without a browser.

import type { ExportResult, JobRow, Jobs } from "../../api/generated";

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
 *
 * The engine dates an end in **whole** seconds (`finished_at`), the window its own moments in
 * fractions: a job that ends in the same second the window opened is dated before that moment.
 * So the comparison is to the whole second, and what a dismiss put away is left out by id
 * (`dismissed`) — not by a time that cannot tell two jobs of one second apart. (Found when the
 * gate's Identify pass started ending within its first second: the tray dropped it.)
 */
export function unseen(jobs: Pick<Jobs, "recent">, sinceSeconds: number, dismissed: ReadonlySet<string> = new Set()): JobRow[] {
  const since = Math.floor(sinceSeconds);
  return jobs.recent.filter((j) => typeof j.finished_at === "number" && j.finished_at >= since && !dismissed.has(j.job_id));
}

/**
 * What an export did, as its toast says it (UI-SPEC §16.2): the files written, then — apart,
 * because their fixes differ (ENGINE-API §2 `export_asset`) — the picks still inside a
 * `.unitypackage` (extract the pack first) and those whose file could not be reached (bring the
 * drive back). `skipped` when anything was.
 */
export function exportLine(result: Pick<ExportResult, "written" | "in_pack" | "unreachable" | "dest_path" | "dependencies_added">): { line: string; skipped: boolean } {
  const files = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;
  const deps = result.dependencies_added ? ` (${result.dependencies_added} pulled in as dependencies)` : "";
  const skips = [
    result.in_pack ? `${result.in_pack} still inside a pack — extract it first` : "",
    result.unreachable ? `${result.unreachable} could not be reached — is its drive connected?` : "",
  ].filter(Boolean);
  const head = `Exported ${files(result.written)}${deps} to ${result.dest_path}`;
  return { line: skips.length ? `${head} · skipped ${skips.join(" · ")}` : head, skipped: skips.length > 0 };
}
