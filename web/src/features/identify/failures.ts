// What a failed appraisal stage says (DATA-MODEL §8.1; ADR-0028: a failed stage is recorded, not
// finished) — pure. The engine names stages and kinds by code; the person reads words.

import type { StageFailureCount, StageFailureInfo } from "../../api/generated";

const STAGE: Record<string, string> = {
  metrics: "Metrics",
  dependencies: "Linked files",
  preview: "Preview",
  audio_embed: "Sound search",
  audio_tags: "Sound tags",
  visual_embed: "Visual search",
  tags: "Tags",
};

const KIND: Record<string, string> = {
  unreachable: "the file could not be reached",
  unreadable: "the file could not be read",
  failed: "the stage produced nothing",
};

/** A stage's name in words; a stage this build does not know is shown as the engine names it. */
export const stageLabel = (stage: string): string => STAGE[stage] ?? stage;

/** What kind of failure, in words. */
export const kindLabel = (kind: string): string => KIND[kind] ?? kind;

/** One line per failed stage of an asset: "Preview — the file could not be read: <reason>". */
export function failureLine(f: Pick<StageFailureInfo, "stage" | "kind" | "reason" | "attempts">): string {
  return `${stageLabel(f.stage)} — ${failureWhy(f)}`;
}

/** What went wrong in a stage, after its name: "the file could not be read: <reason> (tried 2 times)". */
export function failureWhy(f: Pick<StageFailureInfo, "kind" | "reason" | "attempts">): string {
  const tries = f.attempts > 1 ? ` (tried ${f.attempts} times)` : "";
  const reason = f.reason.trim();
  return `${kindLabel(f.kind)}${reason ? `: ${reason}` : ""}${tries}`;
}

/** "Preview 2 · Tags 1" — the backlog's failures by stage, most first; kinds of one stage are summed. */
export function failureBreakdown(counts: readonly StageFailureCount[]): string {
  const by = new Map<string, number>();
  for (const c of counts) by.set(c.stage, (by.get(c.stage) ?? 0) + c.count);
  return [...by]
    .sort((a, b) => b[1] - a[1] || stageLabel(a[0]).localeCompare(stageLabel(b[0])))
    .map(([stage, n]) => `${stageLabel(stage)} ${n}`)
    .join(" · ");
}

/** The Identify screen's line about what appraisal gave up on (the drawn band's words). */
export function failedSummary(failed: number, counts: readonly StageFailureCount[]): string {
  const where = failureBreakdown(counts);
  return `${failed} ${failed === 1 ? "asset" : "assets"} could not be fully appraised and will not be tried again until the file changes or you retry${where ? ` — ${where}` : ""}`;
}
