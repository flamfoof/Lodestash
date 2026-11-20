// What the Identify screen says (UI-SPEC §3) — pure, so every sentence is tested without a browser.

import type { CloudEstimate, IdentifyProgress, LibraryBacklog } from "../../api/generated";

/** The pass's counters as the head's bar reads them; null while the amount of work is not known. */
export function passProgress(p: Pick<IdentifyProgress, "active" | "done" | "total">): { done: number; total: number } | null {
  return p.active && p.total > 0 ? { done: Math.min(p.done, p.total), total: p.total } : null;
}

/** "3 / 12 appraised", or what is known when the engine reports no total. */
export function progressLabel(p: Pick<IdentifyProgress, "active" | "done" | "total" | "failed">): string {
  const failed = p.failed > 0 ? ` · ${p.failed} could not be tagged` : "";
  if (p.total > 0) return `${Math.min(p.done, p.total)} / ${p.total} appraised${failed}`;
  return `${p.active ? "appraising…" : "idle"}${failed}`;
}

/** The libraries that still hold backlog, most first, each with its share of the largest. */
export function backlogLines(libraries: readonly LibraryBacklog[]): (LibraryBacklog & { share: number })[] {
  const holding = libraries.filter((l) => l.remaining > 0).sort((a, b) => b.remaining - a.remaining || a.name.localeCompare(b.name));
  const most = holding[0]?.remaining ?? 0;
  return holding.map((l) => ({ ...l, share: most > 0 ? l.remaining / most : 0 }));
}

/** The head's one action. */
export const identifyAllLabel = (remaining: number, active: boolean): string => (active ? "✦ Appraising…" : `✦ Identify all (${remaining})`);

/** What a run that would be billed asks first (AI-PIPELINE §5.1) — null when nothing needs asking. */
export function cloudQuestion(estimate: CloudEstimate): string | null {
  if (!estimate.confirm) return null;
  const where = estimate.endpoint ? ` to ${estimate.endpoint}` : " to the cloud endpoint";
  const model = estimate.model ? ` (${estimate.model})` : "";
  const capped = estimate.capped ? ` The per-run cap limits this run to ${estimate.calls} of the ${estimate.queued} waiting.` : "";
  return `This run would send ${estimate.calls} ${estimate.calls === 1 ? "asset" : "assets"}${where}${model} for tagging, which may be billed.${capped} Everything else stays on this machine.`;
}
