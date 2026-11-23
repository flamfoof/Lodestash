<script lang="ts">
  import type { TagGraph as TagGraphAnswer } from "../api/generated";
  import type { AssetSummary } from "../features/asset/model";
  import type { Insight, Overview, PackRow } from "../features/stats/stats";
  import TagGraph from "../features/stats/TagGraph.svelte";
  import { graphLine } from "../features/stats/tagGraph";
  import { BarRow, Button, EmptyState, InsetRow, ScreenHead, SectionCard, SegmentedControl, SizeTier, Spinner, Stat, Text } from "../ui";

  type StatsView = "overview" | "graph";

  /**
   * Stats — the Overview (UI-SPEC §8.1): the shape of the library. Four tiles (how much, how
   * heavy, how many triangles, how much of it is identified), SIZE BY TYPE and DISK WEIGHT BY
   * PACK, the five HEAVIEST ASSETS, and INSIGHTS — observations that each lead somewhere.
   *
   * It computes nothing: `overview` is `features/stats/stats.ts`' view of `library_stats`, and
   * everything that can be pressed is an intent — a pack opens the Library on that pack, a
   * heaviest asset opens it there, an insight goes where it says.
   *
   * The head's toggle switches to the Tag Graph (§8.2, `features/stats/TagGraph`): `tag_graph`'s
   * tags and assets on a force-directed canvas, the head then saying `tags · links · assets`; a tag
   * pressed is `ontag`, an asset `onasset` (as a heaviest asset is).
   */
  let {
    overview,
    loading = false,
    failure = null,
    onpack,
    onasset,
    oninsight,
    onretry,
    view = "overview",
    graph = null,
    graphFailure = null,
    onview,
    ontag,
    onretrygraph,
  }: {
    /** Undefined while `library_stats` has not answered. */
    overview: Overview | undefined;
    loading?: boolean;
    failure?: string | null;
    /** A pack's line was pressed. */
    onpack?: (pack: PackRow) => void;
    /** A heaviest asset, or an asset in the Tag Graph, was pressed: the Library on it. */
    onasset?: (asset: Pick<AssetSummary, "id" | "name">) => void;
    oninsight?: (key: Insight["key"]) => void;
    onretry?: () => void;
    /** Which of the two views is shown. */
    view?: StatsView;
    /** `tag_graph`'s answer; null while it is being read (or the Overview is shown). */
    graph?: TagGraphAnswer | null;
    graphFailure?: string | null;
    onview?: (view: StatsView) => void;
    /** A tag in the graph was pressed: the Library filtered to it. */
    ontag?: (value: string) => void;
    onretrygraph?: () => void;
  } = $props();

  const VIEWS = [
    { value: "overview" as const, label: "▦ Overview" },
    { value: "graph" as const, label: "◉ Tag Graph" },
  ];

  const first = (i: number, name: string) => (i === 0 ? name : undefined);
</script>

<section class="screen" data-screen="stats" aria-label="Stats" aria-busy={loading}>
  <ScreenHead
    title="Stats"
    subtitle={view === "graph" ? "Every tag in your hoard — node size = usage, links = tags on the same asset." : "The shape of your hoard — where the disk weight and poly budget live."}
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
  >
    {#snippet end()}
      {#if view === "graph" && graph}<Text variant="count" data-graph-line>{graphLine(graph)}</Text>{/if}
      <SegmentedControl label="Stats view" options={VIEWS} value={view} onchange={(v) => onview?.(v)} data-stats-view />
    {/snippet}
  </ScreenHead>
  {#if view === "graph"}
    <div class="graph" data-stats-graph>
      <TagGraph {graph} failure={graphFailure} onretry={onretrygraph} {ontag} {onasset} />
    </div>
  {:else}
  <div class="body" data-anchor="stats.body">
    {#if failure}
      <EmptyState icon="nav-stats" title="The stats could not be read" line={failure}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    {:else if !overview}
      <div class="waiting"><Spinner label="Reading the library's stats" size="24" /></div>
    {:else}
      <div class="tiles" data-anchor="stats.tiles">
        {#each overview.tiles as tile, i (tile.label)}
          <Stat
            value={tile.value}
            label={tile.label}
            sub={tile.sub}
            tone={tile.tone}
            attrs={i === 0
              ? { tile: "stats.tile", value: "stats.tile.value", label: "stats.tile.label", sub: "stats.tile.sub" }
              : i === overview.tiles.length - 1
                ? { tile: "stats.tile.last" }
                : {}}
          />
        {/each}
      </div>

      <div class="pair">
        <SectionCard heading="SIZE BY TYPE" roomy data-anchor="stats.types" headingAttrs={{ "data-anchor": "stats.heading" }}>
          <div class="rows types">
            {#each overview.types as row, i (row.key)}
              <BarRow
                variant="type"
                label={row.label}
                size={row.size}
                share={row.share}
                tone={row.tone}
                meta={row.meta}
                attrs={i === 0 ? { row: "stats.type", mark: "stats.type.mark", label: "stats.type.label", size: "stats.type.size", bar: "stats.type.bar", meta: "stats.type.meta" } : {}}
              />
            {:else}
              <Text variant="empty">Nothing is indexed yet.</Text>
            {/each}
          </div>
        </SectionCard>
        <SectionCard heading="DISK WEIGHT BY PACK" roomy data-anchor="stats.packs">
          <div class="rows packs">
            {#each overview.packs as row, i (row.name)}
              <BarRow
                variant="pack"
                label={row.name}
                count={row.count}
                size={row.size}
                share={row.share}
                title={row.packageId === null ? undefined : `Browse ${row.name} in the Library`}
                onclick={row.packageId === null ? undefined : () => onpack?.(row)}
                attrs={i === 0 ? { row: "stats.pack", label: "stats.pack.name", count: "stats.pack.count", size: "stats.pack.size", bar: "stats.pack.bar" } : {}}
              />
            {:else}
              <Text variant="empty">No asset here came out of a pack.</Text>
            {/each}
          </div>
        </SectionCard>
      </div>

      <div class="pair">
        <SectionCard heading="HEAVIEST ASSETS" roomy data-anchor="stats.heaviest">
          <div class="rows heavy">
            {#each overview.heaviest as row, i (row.asset.id)}
              <InsetRow
                variant="pick"
                title={row.asset.name}
                detail={row.desc}
                value={row.stats}
                onclick={() => onasset?.(row.asset)}
                attrs={i === 0 ? { row: "stats.heavy", title: "stats.heavy.name", detail: "stats.heavy.desc", value: "stats.heavy.stats" } : {}}
              >
                {#snippet lead()}
                  <SizeTier tier={row.tier} size={row.size} variant="tag" compact data-anchor={first(i, "stats.heavy.tier")} />
                {/snippet}
              </InsetRow>
            {:else}
              <Text variant="empty">Nothing is indexed yet.</Text>
            {/each}
          </div>
        </SectionCard>
        <SectionCard heading="INSIGHTS" roomy data-anchor="stats.insights">
          <div class="rows insights">
            {#each overview.insights as row, i (row.key)}
              <InsetRow
                variant="note"
                icon={row.icon}
                tone={row.tone}
                action={{ label: row.action, onclick: () => oninsight?.(row.key) }}
                attrs={i === 0 ? { row: "stats.insight", mark: "stats.insight.mark", text: "stats.insight.text", action: "stats.insight.action" } : {}}
              >
                {row.text}
              </InsetRow>
            {:else}
              <Text variant="empty">Nothing to point out.</Text>
            {/each}
          </div>
        </SectionCard>
      </div>
    {/if}
  </div>
  {/if}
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

  .graph {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(var(--stat-tile-min), 1fr));
    gap: var(--space-12);
  }

  /* Two sections side by side, as the prototype shares the row: by `fr`, so a section with a long
     unbroken line takes a little more of it. */
  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-14);
  }

  .rows {
    display: flex;
    flex-direction: column;
  }

  .types {
    gap: var(--space-12);
  }

  .packs {
    gap: var(--space-9);
  }

  .heavy {
    gap: var(--space-6);
  }

  .insights {
    gap: var(--space-8);
  }
</style>
