<script lang="ts">
  import { untrack } from "svelte";
  import { ApiError, type Answer } from "../api/client";
  import type { DuplicateGroup } from "../api/generated";
  import { libraryMutations, libraryResources } from "../data/library";
  import { useResource, type ResourceSpec } from "../data/query.svelte";
  import { intentFor } from "../features/asset/actions";
  import { asSummary, type AssetSummary } from "../features/asset/model";
  import { tagsToMerge } from "../features/duplicates/duplicates";
  import { decided, mergeQueue, nextOpen, undecided, type QueueEntry } from "../features/duplicates/queue";
  import DuplicatesScreen from "../screens/DuplicatesScreen.svelte";
  import { ConfirmDialog } from "../ui";
  import { opMutation } from "../data/mutations";
  import type { Services } from "./services.svelte";

  /**
   * Duplicates on the engine (UI-SPEC §5, §19): `duplicate_groups`, byte-identical groups first
   * and then near-identical ones, as one queue. Every decision is about the member shown against
   * the keeper, and is the engine's to keep — so it survives a reload and reaches another window
   * through the change feed:
   * - *Keep both* is `dismiss_duplicate_group` with that member (`member_id`): the pair is kept,
   *   the group is listed without it, and once no member is left the group is reviewed;
   * - *Remove duplicate* is the `trash` intent (`actions.ts`) on that member, through "ask before
   *   removing", with Undo;
   * - *Merge tags* is `tag_assets` once per tag the keeper lacks.
   * What is kept here is only the session's queue (`features/duplicates/queue.ts`): the rows in
   * their order, a decided one with its outcome, and where the cursor is.
   */
  let { services }: { services: Services } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = libraryResources(client);
  const writes = libraryMutations(client);

  type Group = Omit<DuplicateGroup, "assets"> & { assets: AssetSummary[] };

  /** Both kinds as one list: exact groups, then near ones that are not the same members again. */
  const queue: ResourceSpec<Group[]> = {
    key: "duplicate_groups exact+near",
    tags: ["catalog"],
    load: async (signal) => {
      const [exact, near] = await Promise.all([client.call("duplicate_groups", { kind: "exact" }, { signal }), client.call("duplicate_groups", { kind: "near" }, { signal })]);
      const narrow = (g: DuplicateGroup): Group => ({ ...g, assets: g.assets.map(asSummary) });
      const members = (g: DuplicateGroup) => g.assets.map((a) => a.id).sort((a, b) => a - b).join();
      const seen = new Set(exact.data.groups.map(members));
      const data = [...exact.data.groups, ...near.data.groups.filter((g) => !seen.has(members(g)))].map(narrow);
      const gens = [exact.gen, near.gen].filter((g): g is number => g !== null);
      return { data, gen: gens.length ? Math.min(...gens) : null, status: 200 } satisfies Answer<Group[]>;
    },
  };
  const groups = useResource(cache, () => queue);
  const settings = useResource(cache, () => reads.settings());

  let rows = $state.raw<QueueEntry<Group>[]>([]);
  let active = $state<string | null>(null);
  let side = $state<number | null>(null);
  let busy = $state(false);
  let removing = $state.raw<{ group: Group; member: AssetSummary } | null>(null);

  // Each answer: the rows keep their places, a group that left after a decision here stays with
  // its outcome; the cursor stays where it is, or — the group it was on just decided — moves to
  // the next open one, wrapping ("the list keeps your place").
  $effect(() => {
    const open = groups.data;
    if (!open) return;
    untrack(() => {
      const was = rows.find((r) => r.id === active);
      const next = mergeQueue(rows, open);
      rows = next;
      const now = next.find((r) => r.id === active);
      if (!now) active = nextOpen(next, null) ?? next[0]?.id ?? null;
      else if (was?.outcome === null && now.outcome !== null) active = nextOpen(next, active) ?? active;
    });
  });

  const shown = $derived(rows.find((r) => r.id === active && r.outcome === null) ?? null);
  const keeperId = $derived(shown?.group.keeper_id ?? null);
  const memberId = $derived.by(() => {
    const pending = shown?.group.assets.filter((a) => a.id !== shown.group.keeper_id) ?? [];
    return (pending.find((a) => a.id === side) ?? pending[0])?.id ?? null;
  });
  // The pane's Library row: each side's `asset_detail` (the summary names no library).
  const keeperDetail = useResource(cache, () => (keeperId === null ? null : reads.detail(keeperId)));
  const memberDetail = useResource(cache, () => (memberId === null ? null : reads.detail(memberId)));
  const libraries = $derived(
    Object.fromEntries([keeperDetail.data, memberDetail.data].filter((d) => d !== undefined).map((d) => [d.id, d.library.name])) as Record<number, string>,
  );

  async function decide(work: () => Promise<void>) {
    busy = true;
    try {
      await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
    } finally {
      busy = false;
    }
  }

  const nameOf = (group: Group, id: number) => group.assets.find((a) => a.id === id)?.name ?? "the keeper";

  const undoing = (opId: number | null, id: string, member: number) =>
    opId === null
      ? undefined
      : {
          label: "Undo",
          run: () =>
            void mutations.undo(opId).then(
              () => (rows = undecided(rows, id, member)),
              (e: unknown) => {
                if (!(e instanceof ApiError)) throw e;
              },
            ),
        };

  const merge = (group: Group, member: AssetSummary) =>
    decide(async () => {
      const keeper = nameOf(group, group.keeper_id);
      const tags = tagsToMerge({ keeper_id: group.keeper_id, assets: group.assets.filter((a) => a.id === group.keeper_id || a.id === member.id) });
      if (tags.length === 0) return void toasts.show(`Nothing to merge — ${keeper} already has every tag ${member.name} has`, { tone: "muted" });
      // `tag_assets` takes one tag: one write each, in order; a refusal stops the rest and is said.
      for (const tag of tags) await mutations.run(writes.tag, { asset_ids: [group.keeper_id], value: tag.value, namespace: tag.namespace });
      toasts.show(`Merged ${tags.length} ${tags.length === 1 ? "tag" : "tags"} onto ${keeper}`, { tone: "arcane" });
    });

  /** Remove duplicate: the `trash` intent on the member shown — Remove, catalog-only (ADR-0027). */
  const trash = (group: Group, member: AssetSummary) =>
    decide(async () => {
      const intent = intentFor("trash", { targets: [member], project: null });
      if (!intent) return;
      const id = `${group.kind}:${group.key}`;
      // Remembered before it is sent: the answer that lists the group without the member may
      // arrive before the write's own answer does.
      rows = decided(rows, id, member.id, "removed");
      const done = await mutations.run(writes.remove, { asset_ids: [...intent.ids] }).catch((e: unknown) => {
        rows = undecided(rows, id, member.id);
        throw e;
      });
      toasts.show(`Removed ${member.name} — in the Trash, files untouched`, { action: undoing(done.opId, id, member.id) });
    });

  const dismiss = opMutation(client, "dismiss_duplicate_group", ["catalog"]);

  /**
   * Keep both: the engine remembers this member is no duplicate of the keeper
   * (`dismiss_duplicate_group` with `member_id`), named by the members drawn — a group that
   * changed since is a `409`, said, and the group stays. Undoable.
   */
  const keep = (group: Group, member: AssetSummary) =>
    decide(async () => {
      const id = `${group.kind}:${group.key}`;
      rows = decided(rows, id, member.id, "kept");
      const done = await mutations
        .run(dismiss, { kind: group.kind, key: group.key, asset_ids: group.assets.map((a) => a.id), member_id: member.id })
        .catch((e: unknown) => {
          rows = undecided(rows, id, member.id);
          throw e;
        });
      const keeper = nameOf(group, group.keeper_id);
      toasts.show(group.assets.length > 2 ? `Kept ${member.name} beside ${keeper} — next member` : `Kept both — ${keeper} and ${member.name} stay`, {
        tone: "muted",
        action: undoing(done.opId, id, member.id),
      });
    });
</script>

<DuplicatesScreen
  {rows}
  {active}
  {side}
  {libraries}
  {busy}
  loading={groups.data === undefined && groups.error === null}
  failure={groups.data === undefined ? (groups.error?.message ?? null) : null}
  onactive={(id) => {
    active = id;
    side = null;
  }}
  onside={(id) => (side = id)}
  onkeep={(g, m) => void keep(g, m)}
  onmerge={(g, m) => void merge(g, m)}
  ontrash={(g, m) => {
    // Settings → "Ask before moving assets to Trash" (UI-SPEC §11).
    if (settings.data?.confirm_before_trash) removing = { group: g, member: m };
    else void trash(g, m);
  }}
  onretry={() => void groups.refetch()}
/>

<ConfirmDialog
  open={removing !== null}
  title="Remove the duplicate from the library?"
  message={removing ? `${removing.member.name} will leave the library and wait in the Trash. ${nameOf(removing.group, removing.group.keeper_id)} stays. No file is touched, and Undo brings it back.` : ""}
  confirmLabel="Remove"
  destructive
  onconfirm={() => {
    const asked = removing;
    removing = null;
    if (asked) void trash(asked.group, asked.member);
  }}
  oncancel={() => (removing = null)}
/>
