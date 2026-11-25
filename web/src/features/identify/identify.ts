// What the Identify screen says (UI-SPEC §3) — pure, so every sentence is tested without a browser.

import type { CloudEstimate, IdentifyProgress, LibraryBacklog } from "../../api/generated";

/**
 * The pass's counters as the head's bar reads them — while it runs, is paused, or has ended (the
 * engine keeps the last pass's counts until the next starts); null while the amount of work is not known.
 */
export function passProgress(p: Pick<IdentifyProgress, "done" | "total">): { done: number; total: number } | null {
  return p.total > 0 ? { done: Math.min(p.done, p.total), total: p.total } : null;
}

/**
 * "3 / 12 appraised · 14/min · about 2 min left", or what is known when the engine reports no
 * total. The rate and the time left are the engine's (`throughput_per_min`, `eta_seconds`); while
 * it has no basis for them they are said to be unknown — nothing is guessed.
 */
export function progressLabel(p: Pick<IdentifyProgress, "active" | "done" | "total" | "failed"> & Partial<Pick<IdentifyProgress, "throughput_per_min" | "eta_seconds">>): string {
  const failed = p.failed > 0 ? ` · ${p.failed} could not be tagged` : "";
  const counted = p.total > 0 ? `${Math.min(p.done, p.total)} / ${p.total} appraised` : p.active ? "appraising…" : "idle";
  if (!p.active || !("throughput_per_min" in p)) return `${counted}${failed}`;
  const rate = p.throughput_per_min == null ? "rate unknown" : `${Math.round(p.throughput_per_min)}/min`;
  const left = p.eta_seconds == null ? "time left unknown" : `about ${timeLeft(p.eta_seconds)} left`;
  return `${counted} · ${rate} · ${left}${failed}`;
}

/** "40 s", "3 min", "1 h 5 min". */
export function timeLeft(seconds: number): string {
  if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s`;
  const min = Math.round(seconds / 60);
  return min < 60 ? `${min} min` : `${Math.floor(min / 60)} h ${min % 60} min`;
}
/** The libraries that still hold backlog, most first, each with its share of the largest. */
export function backlogLines(libraries: readonly LibraryBacklog[]): (LibraryBacklog & { share: number })[] {
  const holding = libraries.filter((l) => l.remaining > 0).sort((a, b) => b.remaining - a.remaining || a.name.localeCompare(b.name));
  const most = holding[0]?.remaining ?? 0;
  return holding.map((l) => ({ ...l, share: most > 0 ? l.remaining / most : 0 }));
}

/** The head's one action: what the pass is doing, or how many it would appraise. */
export const identifyAllLabel = (remaining: number, active: boolean, paused = false): string => (paused ? "✦ Paused" : active ? "✦ Appraising…" : `✦ Identify all (${remaining})`);

/** The run's row under the head (designs 2 §15): what a running, or a paused, pass means. */
export const runLine = (paused: boolean): string =>
  paused ? "Paused — what is appraised stays appraised; resume when you like." : "Running in the background — you can browse, stage and import while it works.";

/** What a run that would be billed asks first (AI-PIPELINE §5.1) — null when nothing needs asking. */
export function cloudQuestion(estimate: CloudEstimate): string | null {
  if (!estimate.confirm) return null;
  const where = estimate.endpoint ? ` to ${estimate.endpoint}` : " to the cloud endpoint";
  const model = estimate.model ? ` (${estimate.model})` : "";
  const capped = estimate.capped ? ` The per-run cap limits this run to ${estimate.calls} of the ${estimate.queued} waiting.` : "";
  return `This run would send ${estimate.calls} ${estimate.calls === 1 ? "asset" : "assets"}${where}${model} for tagging, which may be billed.${capped} Everything else stays on this machine.`;
}
