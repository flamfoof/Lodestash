<script lang="ts">
  import { ApiError, type Answer } from "../api/client";
  import type { DuplicateGroup } from "../api/generated";
  import { libraryMutations, libraryResources } from "../data/library";
  import { useResource, type ResourceSpec } from "../data/query.svelte";
  import { asSummary, type AssetSummary } from "../features/asset/model";
  import { duplicatesOf, groupId, tagsToMerge } from "../features/duplicates/duplicates";
  import DuplicatesScreen from "../screens/DuplicatesScreen.svelte";
  import { ConfirmDialog } from "../ui";
  import { opMutation } from "../data/mutations";
  import { pendingReason } from "./gaps";
  import type { Services } from "./services.svelte";

  /**
   * Duplicates on the engine (UI-SPEC §5, §19): `duplicate_groups`, byte-identical groups first
   * and then near-identical ones, as one queue. *Remove duplicate* is `trash_assets` on the
   * members that are not the keeper (through "ask before removing", with Undo); *Merge tags* is
   * `tag_assets` once per tag the keeper lacks. *Keep both* waits for the engine: it is disabled
   * with its reason until `dismiss_duplicate_group` is in the generated catalog (`gaps.ts`), and
   * is then called by that name with the group's kind and key.
   */
  let { services }: { services: Services } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = libraryResources(client);
  const writes = libraryMutations(client);

  type Group = Omit<DuplicateGroup, "assets"> & { assets: AssetSummary[] };

  /** Both kinds as one list: exact groups, then near ones that are not the same pair again. */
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

  let busy = $state<string[]>([]);
  let reviewed = $state(0);
  let removing = $state.raw<Group | null>(null);

  async function decide(group: Group, work: () => Promise<void>) {
    const id = groupId(group);
    busy = [...busy, id];
    try {
      await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
    } finally {
      busy = busy.filter((b) => b !== id);
    }
  }

  const keeperName = (group: Group) => group.assets.find((a) => a.id === group.keeper_id)?.name ?? "the keeper";

  const merge = (group: Group) =>
    decide(group, async () => {
      const tags = tagsToMerge(group);
      if (tags.length === 0) return void toasts.show(`Nothing to merge — ${keeperName(group)} already has every tag its duplicate has`, { tone: "muted" });
      // `tag_assets` takes one tag: one write each, in order; a refusal stops the rest and is said.
      for (const tag of tags) await mutations.run(writes.tag, { asset_ids: [group.keeper_id], value: tag.value, namespace: tag.namespace });
      toasts.show(`Merged ${tags.length} ${tags.length === 1 ? "tag" : "tags"} onto ${keeperName(group)}`, { tone: "arcane" });
    });

  const trash = (group: Group) =>
    decide(group, async () => {
      const gone = duplicatesOf(group);
      const done = await mutations.run(writes.remove, { asset_ids: gone.map((a) => a.id) });
      reviewed++;
      const opId = done.opId;
      toasts.show(`Removed ${gone.length === 1 ? gone[0].name : `${gone.length} duplicates`} — in the Trash, files untouched`, {
        action:
          opId === null
            ? undefined
            : {
                label: "Undo",
                run: () =>
                  void mutations.undo(opId).then(
                    () => {
                      reviewed = Math.max(0, reviewed - 1);
                    },
                    (e: unknown) => {
                      if (!(e instanceof ApiError)) throw e;
                    },
                  ),
              },
      });
    });

  const dismiss = opMutation(client, "dismiss_duplicate_group", ["catalog"]);

  /**
   * Keep both: the engine remembers the group was reviewed (`dismiss_duplicate_group`), named by
   * the members drawn — a copy that joined since is a `409`, said, and the group stays. Undoable.
   */
  const keep = (group: Group) =>
    decide(group, async () => {
      const done = await mutations.run(dismiss, { kind: group.kind, key: group.key, asset_ids: group.assets.map((a) => a.id) });
      reviewed++;
      const opId = done.opId;
      toasts.show(`Kept both — ${keeperName(group)} and its duplicate stay`, {
        tone: "muted",
        action: opId === null ? undefined : { label: "Undo", run: () => void mutations.undo(opId).then(() => (reviewed = Math.max(0, reviewed - 1)), (e: unknown) => { if (!(e instanceof ApiError)) throw e; }) },
      });
    });</script>

<DuplicatesScreen
  groups={groups.data ?? []}
  {reviewed}
  loading={groups.data === undefined && groups.error === null}
  failure={groups.data === undefined ? (groups.error?.message ?? null) : null}
  {busy}
  keepBoth={{ blocked: pendingReason("duplicateKeepBoth") }}
  onkeep={(g) => void keep(g)}
  onmerge={(g) => void merge(g)}
  ontrash={(g) => {
    // Settings → "Ask before moving assets to Trash" (UI-SPEC §11).
    if (settings.data?.confirm_before_trash) removing = g;
    else void trash(g);
  }}
  onretry={() => void groups.refetch()}
/>

<ConfirmDialog
  open={removing !== null}
  title="Remove the duplicate from the library?"
  message={removing ? `${duplicatesOf(removing).map((a) => a.name).join(", ")} will leave the library and wait in the Trash. ${keeperName(removing)} stays. No file is touched, and Undo brings it back.` : ""}
  confirmLabel="Remove"
  destructive
  onconfirm={() => {
    const group = removing;
    removing = null;
    if (group) void trash(group);
  }}
  oncancel={() => (removing = null)}
/>
