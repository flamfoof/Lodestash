// What the jobs tray says about a job (UI-SPEC §18; DESIGN-GUIDELINES §7 "Jobs / progress") —
// pure, so every state's wording is tested without a browser.

import type { ExportResult, JobRow, Jobs } from "../../api/generated";

/**
 * AI work is arcane; ingest, I/O and import are gold (DESIGN-GUIDELINES §7). The tray's own bars
 * do not use it: the head's meter is the gold aggregate and each row's bar is arcane — two
 * measures, two colours (designs 2 §13).
 */
export const jobTone = (job: Pick<JobRow, "kind">): "arcane" | "gold" => (["identify", "appraise", "write_tags", "add_tag", "embed"].includes(job.kind) ? "arcane" : "gold");

export const isActive = (job: Pick<JobRow, "state">): boolean => ["awaiting_approval", "queued", "running"].includes(job.state);

/** Whether the job's amount of work is known: `total: 0` is "not yet" — a spinner, never an empty bar. */
export const isMeasured = (job: Pick<JobRow, "total">): boolean => job.total > 0;

const ORIGIN: Record<string, string> = { user: "you", agent: "an agent", background: "background" };

/** Who asked, as the row's note. An origin this build does not know is shown as sent. */
export const originLabel = (job: Pick<JobRow, "origin">): string => ORIGIN[job.origin] ?? job.origin;

/** An extraction from a pack (`unpack`: the whole pack, or the entries ticked in its browser). */
const isExtraction = (job: Pick<JobRow, "kind">) => job.kind === "unpack";

/** One line saying where the job is, after its label. */
export function stateLine(job: JobRow): string {
  const changed = job.changed === null || job.changed === undefined ? null : job.changed;
  switch (job.state) {
    case "awaiting_approval":
      return "waiting for your approval";
    case "queued":
      return "queued";
    case "running":
      return isMeasured(job) ? `${job.done} / ${job.total}` : "working…";
    case "done":
      // What it changed — for an extraction, that the archive was only read (UI-SPEC §18).
      // (An extraction measures bytes, and `changed` counts the assets that came of it — how many
      // entries is its label's to say.)
      if (isExtraction(job)) return "in the workspace — the archive was only read";
      return changed === null ? "done" : `done · ${changed} changed`;
    case "cancelled":
      // A stop keeps what was done: nothing is undone.
      if (isExtraction(job)) return "stopped — what was extracted stays; nothing is undone";
      if (!isMeasured(job)) return "stopped — nothing is undone";
      return `stopped — ${Math.min(job.done, job.total)} of ${job.total} done; nothing is undone`;
    case "error":
      return job.error?.trim() || "failed";
    default:
      return job.state;
  }
}

/** A row's mono line: who asked and where it is while it runs (`you · 1 / 2`); then what it did. */
export const rowLine = (job: JobRow): string => (isActive(job) ? `${originLabel(job)} · ${stateLine(job)}` : stateLine(job));

/** A row's mark: ◌ while it waits or runs, ✓ done, ◼ stopped, ✕ failed. */
export function jobMark(job: Pick<JobRow, "state">): { glyph: string; tone: "arcane" | "success" | "warning" | "danger" } {
  if (job.state === "done") return { glyph: "✓", tone: "success" };
  if (job.state === "cancelled") return { glyph: "◼", tone: "warning" };
  if (job.state === "error") return { glyph: "✕", tone: "danger" };
  return { glyph: "◌", tone: "arcane" };
}

/** The head's meter over every measured running job: [done, total]; null when none is measured. */
export function aggregate(active: readonly JobRow[]): { done: number; total: number } | null {
  const measured = active.filter((j) => j.state === "running" && isMeasured(j));
  if (measured.length === 0) return null;
  return { done: measured.reduce((n, j) => n + Math.min(j.done, j.total), 0), total: measured.reduce((n, j) => n + j.total, 0) };
}

/** "2 running", "1 waiting", "none running" — the head's count. */
export function headline(active: readonly JobRow[]): string {
  if (active.length === 0) return "none running";
  const waiting = active.filter((j) => j.state !== "running").length;
  const running = active.length - waiting;
  return [running ? `${running} running` : "", waiting ? `${waiting} waiting` : ""].filter(Boolean).join(" · ");
}

/**
 * The finished jobs the tray still shows: those that ended after the window opened (or after the
 * last **dismiss**), newest first — a job from an earlier session is history, not news. Jobs with
 * no end time are left out: an ended job the engine cannot date cannot be called new.
 *
 * Compared to the millisecond (`finished_at_ms`, P7 API gaps 4): the window's moments and the
 * engine's dates are both Unix milliseconds on one machine, so a job that ends in the same second
 * the window opened — or was dismissed — is placed on the right side of it. (The whole-second
 * `finished_at` could not: the tray once dropped an Identify pass that ended in its first second.)
 */
export function unseen(jobs: Pick<Jobs, "recent">, sinceMs: number): JobRow[] {
  return jobs.recent.filter((j) => typeof j.finished_at_ms === "number" && j.finished_at_ms > sinceMs);
}

/**
 * What an export did, as its toast says it (UI-SPEC §16.2): the files written, then — apart,
 * because their fixes differ (ENGINE-API §2 `export_asset`) — the picks still inside a
 * `.unitypackage` (extract the pack first) and those whose file could not be reached (bring the
 * drive back). `skipped` when anything was. Files saved under another name because theirs was
 * taken (`renamed`, R22 — an export never writes over anything) are said after the head; that is
 * not a skip, so it does not turn the toast amber.
 */
export function exportLine(result: Pick<ExportResult, "written" | "renamed" | "in_pack" | "unreachable" | "dest_path" | "dependencies_added">): { line: string; skipped: boolean } {
  const files = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;
  const deps = result.dependencies_added ? ` (${result.dependencies_added} pulled in as dependencies)` : "";
  const renamed = result.renamed ?? 0;
  const renames = renamed === 1 ? " · 1 saved under a new name — its name was taken" : renamed > 1 ? ` · ${renamed} saved under new names — their names were taken` : "";
  const skips = [
    result.in_pack ? `${result.in_pack} still inside a pack — extract it first` : "",
    result.unreachable ? `${result.unreachable} could not be reached — is its drive connected?` : "",
  ].filter(Boolean);
  const head = `Exported ${files(result.written)}${deps} to ${result.dest_path}${renames}`;
  return { line: skips.length ? `${head} · skipped ${skips.join(" · ")}` : head, skipped: skips.length > 0 };
}
