// What the duplicate review decides on (UI-SPEC §5) — pure. The queue's rows and cursor are
// `queue.ts`; the stat table is `features/asset/compare.ts`.

import type { DuplicateGroup } from "../../api/generated";
import type { AssetSummary } from "../asset/model";

/** The members that are not the keeper. */
export const duplicatesOf = <A extends { id: number }>(group: { keeper_id: number; assets: readonly A[] }): A[] => group.assets.filter((a) => a.id !== group.keeper_id);

/**
 * *Merge tags*: the tags the duplicates carry and the keeper does not — one write per tag
 * (`tag_assets` takes one tag). A tag is the same tag by namespace and value, whatever wrote it.
 * The review merges the member shown: it hands the keeper and that member.
 */
export function tagsToMerge(group: { keeper_id: number; assets: readonly AssetSummary[] }): { namespace: string; value: string }[] {
  const keeper = group.assets.find((a) => a.id === group.keeper_id);
  if (!keeper) return [];
  const key = (t: { namespace: string; value: string }) => `${t.namespace}\u0000${t.value}`;
  const has = new Set(keeper.tags.map(key));
  const out = new Map<string, { namespace: string; value: string }>();
  for (const dup of duplicatesOf(group)) for (const t of dup.tags) if (!has.has(key(t))) out.set(key(t), { namespace: t.namespace, value: t.value });
  return [...out.values()];
}

/** A group's identity across reads: its kind and the engine's key. */
export const groupId = (group: Pick<DuplicateGroup, "kind" | "key">): string => `${group.kind}:${group.key}`;
