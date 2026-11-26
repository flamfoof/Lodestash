<script lang="ts">
  import type { PackageDetails, PackageRow, PackDirNode } from "../api/generated";
  import type { AssetSummary, SizeThresholds } from "../features/asset/model";
  import { formatBytes } from "../features/asset/present";
  import PackStats from "../features/packages/PackStats.svelte";
  import { byPublisher, packOffers, plural } from "../features/packages/packages";
  import { Badge, Button, EmptyState, GroupCard, GroupLine, ScreenHead, Spinner, Text } from "../ui";

  /**
   * Packages (UI-SPEC §4): everything indexed, by publisher → pack. A card per publisher, a line
   * per pack — its name, the amber `N unid` when any of it is Unidentified, how many assets and
   * how many bytes, then **◉ Stats** (the Pack stats modal, §15) and **Browse →** (the Library on
   * that pack). A pack whose archive is gone says so on its line and offers **Retarget…**; one
   * never unpacked whose archive is there offers **Extract**.
   *
   * It holds nothing: the rows are `package_overview`'s, the modal's pack and folders are the
   * owner's, and every press is an intent.
   */
  let {
    packages,
    loading = false,
    failure = null,
    stats = null,
    folders = null,
    foldersError = null,
    details = null,
    detailsError = null,
    thresholds = null,
    busy = [],
    onstats,
    onclosestats,
    onbrowse,
    ontag,
    onasset,
    onpin,
    onkeep,
    onextract,
    onretarget,
    onunity,
    onretry,
  }: {
    packages: readonly PackageRow[];
    loading?: boolean;
    /** Why the packs could not be listed. */
    failure?: string | null;
    /** The pack whose stats are open. */
    stats?: PackageRow | null;
    folders?: readonly PackDirNode[] | null;
    foldersError?: string | null;
    /** The open pack's `package_details`; null while being read. */
    details?: PackageDetails | null;
    detailsError?: string | null;
    /** The person's size tiers, for HEAVIEST IN PACK. */
    thresholds?: SizeThresholds | null;
    /** Packs with a write under way: their controls wait. */
    busy?: readonly number[];
    onstats?: (pack: PackageRow) => void;
    onclosestats?: () => void;
    onbrowse?: (pack: PackageRow) => void;
    ontag?: (pack: PackageRow, tag: string) => void;
    onasset?: (pack: PackageRow, asset: AssetSummary) => void;
    onpin?: (pack: PackageRow, on: boolean) => void;
    onkeep?: (pack: PackageRow, on: boolean) => void;
    onextract?: (pack: PackageRow) => void;
    onretarget?: (pack: PackageRow) => void;
    /** The empty state's way on: Unity Assets, where packs are added. */
    onunity?: () => void;
    onretry?: () => void;
  } = $props();

  const groups = $derived(byPublisher(packages));
  /** The first pack drawn with an `N unid`, for the contract's pill. */
  const firstUnid = $derived(packages.find((p) => p.unidentified > 0)?.id ?? null);
  /** The first line offering Retarget… and the first offering Extract, as drawn: the contract gate marks them. */
  const firstRetarget = $derived(groups.flatMap((g) => g.packs).find((p) => packOffers(p).retarget)?.id ?? null);
  const firstExtract = $derived(groups.flatMap((g) => g.packs).find((p) => packOffers(p).extract)?.id ?? null);
</script>

<section class="screen" data-screen="packages" aria-label="Packages" aria-busy={loading}>
  <ScreenHead
    title="Packages"
    subtitle="Everything you own, by publisher → pack. Browse a pack to see just its contents."
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
  />
  {#if failure}
    <div class="state">
      <EmptyState icon="nav-packages" title="The packs could not be listed" line={failure}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    </div>
  {:else if loading}
    <div class="state waiting"><Spinner label="Loading packs" size="24" /></div>
  {:else if packages.length === 0}
    <div class="state">
      <EmptyState icon="nav-packages" title="No packs yet" line="Packs appear here once a library holds .unitypackage contents — add some from Unity Assets.">
        {#snippet action()}{#if onunity}<Button onclick={onunity}>Unity Assets →</Button>{/if}{/snippet}
      </EmptyState>
    </div>
  {:else}
    <div class="list" data-anchor="packages.list">
      {#each groups as group, g (group.publisher)}
        <GroupCard
          title={group.publisher}
          count={plural(group.count, "asset")}
          icon="nav-packages"
          attrs={g === 0
            ? { card: "packages.group", head: "packages.group.head", mark: "packages.group.mark", title: "packages.group.name", count: "packages.group.count" }
            : g === 1
              ? { card: "packages.group.second" }
              : {}}
        >
          {#each group.packs as pack, i (pack.id)}
            {@const first = g === 0 && i === 0}
            {@const offers = packOffers(pack)}
            {@const waiting = busy.includes(pack.id)}
            <GroupLine name={pack.name} count={String(pack.count)} size={formatBytes(pack.bytes)} attrs={first ? { line: "packages.pack", name: "packages.pack.name", count: "packages.pack.count", size: "packages.pack.size" } : {}} data-pack={pack.id}>
              {#snippet extra()}
                {#if pack.unidentified > 0}
                  <Badge tone="warning-line" label="{pack.unidentified} unidentified" data-anchor={pack.id === firstUnid ? "packages.unid" : undefined}>{pack.unidentified} unid</Badge>
                {/if}
                {#if offers.retarget}
                  <span title="Its .unitypackage is not at {pack.package_path}"><Text variant="warning" data-anchor={pack.id === firstRetarget ? "packages.pack.missing" : undefined}>archive missing</Text></span>
                  <Button size="line" disabled={waiting} aria-label="Retarget {pack.name}" onclick={() => onretarget?.(pack)} data-anchor={pack.id === firstRetarget ? "packages.pack.retarget" : undefined}>Retarget…</Button>
                {:else if offers.extract}
                  <Button size="line" disabled={waiting} aria-label="Extract {pack.name}" onclick={() => onextract?.(pack)} data-anchor={pack.id === firstExtract ? "packages.pack.extract" : undefined}>Extract</Button>
                {/if}
              {/snippet}
              <Button size="line" aria-label="Stats of {pack.name}" onclick={() => onstats?.(pack)} data-anchor={first ? "packages.pack.stats" : undefined}>◉ Stats</Button>
              <Button size="line" variant="quiet-gold" aria-label="Browse {pack.name}" onclick={() => onbrowse?.(pack)} data-anchor={first ? "packages.pack.browse" : undefined}>Browse →</Button>
            </GroupLine>
          {/each}
        </GroupCard>
      {/each}
    </div>
  {/if}
</section>

<PackStats
  pack={stats}
  {folders}
  {foldersError}
  {details}
  {detailsError}
  {thresholds}
  busy={stats !== null && busy.includes(stats.id)}
  {onpin}
  {onkeep}
  {ontag}
  {onasset}
  onbrowse={(pack) => onbrowse?.(pack)}
  onclose={() => onclosestats?.()}
/>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .list {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-14);
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-16);
  }

  .state {
    flex: 1;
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
