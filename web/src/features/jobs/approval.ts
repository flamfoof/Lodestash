// What the approval prompt says about a waiting request (UI-SPEC §11.6b; KANBAN R9) — pure, so
// every kind's wording is tested without a browser. The diff itself is the engine's
// (`approval_preview`): worked out from the parked request against what is stored now.

import type { ApprovalAsset, ApprovalPreview, ApprovalTag, ApprovalVocabularyChange, JobRow } from "../../api/generated";

/** The prompt's title: what kind of thing the agent is asking to write. */
export function approvalTitle(kind: string): string {
  switch (kind) {
    case "write_tags":
      return "An agent is asking to write tags";
    case "add_tag":
      return "An agent is asking to add a tag";
    case "review_tags":
      return "An agent is asking to review tags";
    case "propose_vocabulary_changes":
      return "An agent is asking to add words";
    case "export":
    case "import":
      return "An agent is asking to write files";
    default:
      return "An agent is asking to write";
  }
}

/** The reassurance under the summary: what approving can and cannot touch. */
export function approvalNote(kind: string): string {
  switch (kind) {
    case "write_tags":
    case "add_tag":
      return "Written as the agent's, beside the tags already there — yours are never touched. Approving never marks an asset as checked by you.";
    case "review_tags":
      return "A removal takes off only the one association it names; your own tags are never touched. Approving never marks an asset as checked by you.";
    case "propose_vocabulary_changes":
      return "Approving adds these words to your vocabulary. It tags no asset.";
    case "export":
      return "Originals are only copied — nothing in your library moves or changes.";
    case "import":
      return "Originals are only copied into the project — nothing in your library moves or changes.";
    default:
      return "Nothing happens until you approve.";
  }
}

/** A tag chip's text: `+ ns:value` added, `− ns:value` removed, `ns:value` kept. */
export function chipText(tag: Pick<ApprovalTag, "change" | "namespace" | "value">): string {
  const key = `${tag.namespace}:${tag.value}`;
  return tag.change === "add" ? `+ ${key}` : tag.change === "remove" ? `− ${key}` : key;
}

/** A chip's tooltip: what happens to it, from whom, and why (a review's reason). */
export function chipTitle(tag: ApprovalTag): string {
  const what = tag.change === "add" ? "Added" : tag.change === "remove" ? "Removed" : "Kept";
  return `${what} — ${tag.source}${tag.reason ? `: ${tag.reason}` : ""}`;
}

/** The mono line beside an asset's name: its type, and how a tag write treats the producer's tags. */
export function assetMeta(asset: Pick<ApprovalAsset, "media_type" | "mode" | "name">): string {
  if (asset.name === null || asset.name === undefined) return "no longer in the library — approving will be refused";
  const mode = asset.mode === "replace_producer" ? "replaces the agent's tags" : asset.mode === "append" ? "adds to the agent's tags" : "";
  return [asset.media_type ?? "", mode].filter(Boolean).join(" · ");
}

/** How many tags of other sources stay; null when there are none to mention. */
export function othersLine(n: number): string | null {
  if (n <= 0) return null;
  return n === 1 ? "1 tag from another source stays as it is" : `${n} tags from other sources stay as they are`;
}

/** Said above the list when any asset changed since the agent read it. */
export function staleLine(preview: Pick<ApprovalPreview, "assets">): string | null {
  const n = preview.assets.filter((a) => a.stale).length;
  if (n === 0) return null;
  return `${n === 1 ? "One asset" : `${n} assets`} changed since the agent read ${n === 1 ? "it" : "them"} — approving will be refused, and nothing written.`;
}

/** What the list leaves out of a request larger than it shows. */
export function moreLine(preview: Pick<ApprovalPreview, "assets" | "assets_total">): string | null {
  const more = preview.assets_total - preview.assets.length;
  return more > 0 ? `…and ${more} more ${more === 1 ? "asset" : "assets"}` : null;
}

/** A vocabulary change's line under its term. */
export function vocabularyMeta(change: ApprovalVocabularyChange): string {
  if (change.kind === "category") return ["category", change.parent ? `in ${change.parent}` : ""].filter(Boolean).join(" · ");
  return ["trait", change.scope ?? "every type", change.teach ? "taught to identification" : ""].filter(Boolean).join(" · ");
}

/** The waiting requests, oldest first — the order the prompt takes them in. */
export function waitingOldestFirst(active: readonly JobRow[]): JobRow[] {
  return active.filter((j) => j.state === "awaiting_approval").sort((a, b) => (a.started_at_ms ?? 0) - (b.started_at_ms ?? 0));
}

/**
 * Which waiting request opens on its own (UI-SPEC §11.6b: one prompt at a time, oldest first, as a
 * request arrives): the oldest the person has not been shown, or none. `seen` holds the requests
 * already shown in the prompt or put off with **Later**.
 */
export function nextUnseen(active: readonly JobRow[], seen: ReadonlySet<string>): string | null {
  return waitingOldestFirst(active).find((j) => !seen.has(j.job_id))?.job_id ?? null;
}
