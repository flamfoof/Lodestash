<script lang="ts">
  import type { DuplicateGroup } from "../api/generated";
  import type { AssetSummary } from "../features/asset/model";
  import { typeTone } from "../features/asset/present";
  import { duplicatesOf, groupId, memberMeta, reviewedLabel, tagsToMerge } from "../features/duplicates/duplicates";
  import { Button, EmptyState, MemberCard, ReviewCard, ScreenHead, Spinner, Text } from "../ui";
  import { typeIcon } from "../ui/typeIcon";

  /**
   * Duplicates (UI-SPEC §5): a review queue — **nothing is ever resolved for the person**. Each
   * group is a card: why these are a group, the members side by side with the one to keep marked
   * **★ keeper** (the engine's rule: highest status, then earliest indexed), and the three
   * decisions — **Keep both**, **Merge tags** (the duplicates' tags onto the keeper), **Remove
   * duplicate** (ADR-0027's Remove: the file is untouched, the Trash holds it, it can be restored).
   *
   * It holds nothing: the groups are `duplicate_groups`' (a decided group leaves when the catalog
   * says so), every decision is an intent, and one the engine cannot carry out is disabled with
   * its reason written under the buttons (`keepBoth.blocked`). Merge tags is always offered: when
   * the keeper already has every tag, the owner says so — an answer, not a dead button.
   */
  let {
    groups,
    reviewed = 0,
    loading = false,
    failure = null,
    busy = [],
    keepBoth = {},
    onkeep,
    onmerge,
    ontrash,
    onretry,
  }: {
    /** The open groups, in the engine's order, members narrowed and keeper first. */
    groups: readonly (Omit<DuplicateGroup, "assets"> & { assets: AssetSummary[] })[];
    /** Groups decided since the screen opened. */
    reviewed?: number;
    loading?: boolean;
    failure?: string | null;
    /** Ids (`groupId`) of groups a decision is under way for. */
    busy?: readonly string[];
    keepBoth?: { blocked?: string };
    onkeep?: (group: (typeof groups)[number]) => void;
    onmerge?: (group: (typeof groups)[number]) => void;
    ontrash?: (group: (typeof groups)[number]) => void;
    onretry?: () => void;
  } = $props();

  const first = (i: number, name: string) => (i === 0 ? name : undefined);
</script>

<!-- A disabled button's tooltip cannot be reached from the keyboard: the reason is written out. -->
{#snippet why()}
  <Text variant="note">{keepBoth.blocked}</Text>
{/snippet}

<section class="screen" data-screen="duplicates" aria-label="Duplicates" aria-busy={loading}>
  <ScreenHead
    title="Duplicate Review"
    subtitle="Near-duplicates found across packs. Nothing is ever auto-deleted — you decide."
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
  />
  <div class="body">
    {#if failure}
      <EmptyState icon="nav-duplicates" title="The duplicates could not be listed" line={failure}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    {:else if loading}
      <div class="waiting"><Spinner label="Looking for duplicates" size="24" /></div>
    {:else if groups.length === 0}
      <EmptyState icon="nav-duplicates" title="No duplicates left to review." line="Lodestash flags byte-identical and near-identical assets across packs. Nothing is ever deleted for you." />
    {:else}
      {#if reviewed > 0}<Text variant="count" aria-live="polite" data-duplicates-reviewed>{reviewedLabel(reviewed, groups.length)}</Text>{/if}
      {#each groups as group, i (groupId(group))}
        {@const waiting = busy.includes(groupId(group))}
        {@const merge = tagsToMerge(group).length}
        {@const extra = duplicatesOf(group).length}
        <ReviewCard
          title={group.kind === "exact" ? "Duplicate" : "Possible duplicate"}
          reason={group.reason}
          icon="nav-duplicates"
          aria-label="{group.assets[0]?.name ?? 'Group'} and {extra} {extra === 1 ? 'duplicate' : 'duplicates'}"
          data-group={groupId(group)}
          data-anchor={first(i, "duplicates.group")}
          headAttrs={{ "data-anchor": first(i, "duplicates.group.head") }}
          markAttrs={{ "data-anchor": first(i, "duplicates.group.mark") }}
          titleAttrs={{ "data-anchor": first(i, "duplicates.group.title") }}
          reasonAttrs={{ "data-anchor": first(i, "duplicates.group.reason") }}
          note={keepBoth.blocked ? why : undefined}
        >
          {#each group.assets as asset, m (asset.id)}
            {@const keeper = asset.id === group.keeper_id}
            <MemberCard
              name={asset.name}
              meta={memberMeta(asset)}
              src={asset.preview_url}
              fallback={typeIcon(typeTone(asset.media_type))}
              {keeper}
              data-member={asset.id}
              data-anchor={i === 0 ? (keeper ? "duplicates.member" : m === 1 ? "duplicates.member.other" : undefined) : undefined}
              ribbonAttrs={{ "data-anchor": first(i, "duplicates.keeper") }}
              thumbAttrs={{ "data-anchor": i === 0 && keeper ? "duplicates.member.thumb" : undefined }}
              nameAttrs={{ "data-anchor": i === 0 && keeper ? "duplicates.member.name" : undefined }}
              metaAttrs={{ "data-anchor": i === 0 && keeper ? "duplicates.member.meta" : undefined }}
            />
          {/each}
          {#snippet actions()}
            <Button size="action" disabled={waiting || keepBoth.blocked !== undefined} title={keepBoth.blocked} onclick={() => onkeep?.(group)} data-anchor={first(i, "duplicates.keep")}>Keep both</Button>
            <Button size="action" variant="outline-arcane" disabled={waiting} title={merge === 0 ? "The keeper already has every tag its duplicate has" : `Add ${merge} ${merge === 1 ? "tag" : "tags"} to the keeper`} onclick={() => onmerge?.(group)} data-anchor={first(i, "duplicates.merge")}>
              Merge tags
            </Button>
            <Button size="action" variant="danger" disabled={waiting} onclick={() => ontrash?.(group)} data-anchor={first(i, "duplicates.trash")}>Remove {extra === 1 ? "duplicate" : `${extra} duplicates`}</Button>
          {/snippet}
        </ReviewCard>
      {/each}
    {/if}
  </div>
</section>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-14);
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-16);
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }
</style>
