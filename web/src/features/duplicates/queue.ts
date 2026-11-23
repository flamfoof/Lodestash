// The duplicate review as a queue (UI-SPEC §5) — the list's rows across reads, and where the
// cursor goes. Pure: the screen's owner keeps the rows and hands them back with each answer.
//
// **Where a decision lives.** In the engine: Keep both is `dismiss_duplicate_group` (the member
// shown, `member_id` — a pair with the keeper, DATA-MODEL §5 "Keep one member"), Remove is
// `trash_assets`. Both change the catalog, so the next `duplicate_groups` — after a reload, in
// another window, through the change feed — lists the group without that member, or not at all.
// What this module adds is only the session's memory the drawing asks for: a decided group stays
// in the list, dimmed, with its outcome, and the list keeps its order and its place.

import type { DuplicateGroup } from "../../api/generated";
import { groupId } from "./duplicates";

type Group = Pick<DuplicateGroup, "kind" | "key" | "keeper_id"> & { assets: readonly { id: number }[] };

export interface QueueEntry<G extends Group = Group> {
  /** `groupId`: kind and key. */
  id: string;
  /** The group as last listed — while open, as the engine lists it now. */
  group: G;
  /** Members decided here this session. */
  kept: readonly number[];
  removed: readonly number[];
  /** Null while the group is open; once it has left the engine's list, what was decided. */
  outcome: string | null;
}

/** The members still to decide: every listed member but the keeper. */
export const pendingOf = <A extends { id: number }>(group: { keeper_id: number; assets: readonly A[] }): A[] => group.assets.filter((a) => a.id !== group.keeper_id);

/** What a decided group says in its row: `✓ removed N`, `✓ kept all`, `✓ kept both`. */
export function outcomeOf(entry: Pick<QueueEntry, "kept" | "removed">): string {
  if (entry.removed.length > 0) return `✓ removed ${entry.removed.length}`;
  return entry.kept.length > 1 ? "✓ kept all" : "✓ kept both";
}

/**
 * The rows after an answer: the rows already listed keep their places — an open one takes the
 * group as listed now; one that left the list after a decision here is decided, with its
 * outcome; one that left with none made here (another window, a scan) goes — then the groups
 * new to this session, in the engine's order.
 */
export function mergeQueue<G extends Group>(rows: readonly QueueEntry<G>[], open: readonly G[]): QueueEntry<G>[] {
  const now = new Map(open.map((g) => [groupId(g), g]));
  const out: QueueEntry<G>[] = [];
  for (const row of rows) {
    const group = now.get(row.id);
    if (group) out.push({ ...row, group, outcome: null });
    else if (row.outcome !== null) out.push(row);
    else if (row.kept.length + row.removed.length > 0) out.push({ ...row, outcome: outcomeOf(row) });
  }
  const seen = new Set(rows.map((r) => r.id));
  for (const g of open) if (!seen.has(groupId(g))) out.push({ id: groupId(g), group: g, kept: [], removed: [], outcome: null });
  return out;
}

/** A decision made here on `member` of the row `id`, remembered for its outcome. */
export function decided<G extends Group>(rows: readonly QueueEntry<G>[], id: string, member: number, how: "kept" | "removed"): QueueEntry<G>[] {
  return rows.map((r) => (r.id !== id ? r : how === "kept" ? { ...r, kept: [...r.kept, member] } : { ...r, removed: [...r.removed, member] }));
}

/** That decision undone. */
export function undecided<G extends Group>(rows: readonly QueueEntry<G>[], id: string, member: number): QueueEntry<G>[] {
  return rows.map((r) => (r.id !== id ? r : { ...r, kept: r.kept.filter((m) => m !== member), removed: r.removed.filter((m) => m !== member) }));
}

/** The next open row after `id`, wrapping — "the list keeps your place" — or null when none is open. */
export function nextOpen(rows: readonly QueueEntry[], id: string | null): string | null {
  const at = rows.findIndex((r) => r.id === id);
  const order = at < 0 ? rows : [...rows.slice(at + 1), ...rows.slice(0, at)];
  return order.find((r) => r.outcome === null)?.id ?? null;
}

/** ↑ ↓ (wrapping), Home, End: the row the cursor moves to. */
export function moveCursor(rows: readonly QueueEntry[], id: string | null, key: string): string | null {
  if (rows.length === 0) return null;
  const at = Math.max(0, rows.findIndex((r) => r.id === id));
  const n = rows.length;
  const to = key === "ArrowDown" ? (at + 1) % n : key === "ArrowUp" ? (at - 1 + n) % n : key === "Home" ? 0 : key === "End" ? n - 1 : at;
  return rows[to].id;
}
