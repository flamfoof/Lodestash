<script lang="ts">
  import { libraryResources } from "../data/library";
  import { useResource, type ResourceSpec } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { asSummary, thresholdsOf, type AssetSummary, type PackageRef } from "../features/asset/model";
  import { overview, type Insight, type Stats } from "../features/stats/stats";
  import StatsScreen from "../screens/StatsScreen.svelte";
  import type { NavId } from "./shell";
  import type { Services } from "./services.svelte";

  /**
   * Stats on the engine (UI-SPEC §8.1, §19): `library_stats` for the figures, `library_counts` for
   * the libraries' names, the person's size tiers (`get_settings`) for a heaviest asset's tier,
   * and `list_traits` for how many traits teach the identifier. Everything on the screen is
   * derived from those answers each time they arrive — nothing is summed or kept here.
   */
  let {
    services,
    onnavigate,
    onpack,
    onasset,
    ontag,
  }: {
    services: Services;
    onnavigate: (id: NavId) => void;
    /** Open the Library on this pack. */
    onpack: (pack: PackageRef) => void;
    /** Open the Library on this asset (a heaviest asset, the model with the most triangles, or one
     * in the Tag Graph). */
    onasset: (asset: Pick<AssetSummary, "id" | "name">) => void;
    /** Open the Library filtered to this tag (a Tag Graph node). */
    ontag: (value: string) => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache } = services;
  const reads = libraryResources(client);

  const figures: ResourceSpec<Stats> = (() => {
    const spec = opResource(client, "library_stats", {}, ["catalog", "config"]);
    return {
      key: spec.key,
      tags: spec.tags,
      load: (signal) =>
        spec.load(signal).then((a) => {
          const leader = a.data.most_triangles;
          return { ...a, data: { ...a.data, heaviest: a.data.heaviest.map(asSummary), most_triangles: leader ? { ...leader, asset: asSummary(leader.asset) } : null } };
        }),
    };
  })();
  const stats = useResource(cache, () => figures);
  const counts = useResource(cache, () => reads.counts());
  const settings = useResource(cache, () => reads.settings());
  const traits = useResource(cache, () => reads.traits());

  const view = $derived.by(() => {
    if (!stats.data || !settings.data) return undefined;
    const mine = traits.data?.traits;
    return overview(stats.data, {
      libraries: Object.fromEntries((counts.data?.libraries ?? []).map((l) => [l.id, l.name])),
      thresholds: thresholdsOf(settings.data),
      // `teach` arrived with the traits operations; where an answer does not carry it, nothing is claimed.
      teaching: mine && mine.every((t) => typeof t.teach === "boolean") ? { teaching: mine.filter((t) => t.teach).length, total: mine.length } : null,
    });
  });

  function insight(key: Insight["key"]) {
    if (key === "unidentified") onnavigate("identify");
    else if (key === "duplicates") onnavigate("duplicates");
    else if (key === "traits") onnavigate("traits");
    else if (key === "triangles") {
      const leader = stats.data?.most_triangles;
      if (leader) onasset(leader.asset);
    } else {
      const heaviest = stats.data?.by_pack[0];
      if (heaviest?.package_id != null) onpack({ id: heaviest.package_id, name: heaviest.name });
    }
  }

  const failed = $derived(stats.data === undefined ? stats.error : settings.data === undefined ? settings.error : null);

  /** The Tag Graph (UI-SPEC §8.2): `tag_graph`, read only while that view is shown. */
  let shown = $state<"overview" | "graph">("overview");
  const graph = useResource(cache, () => (shown === "graph" ? opResource(client, "tag_graph", {}, ["catalog"]) : null));
</script>

<StatsScreen
  overview={view}
  loading={view === undefined && failed === null}
  failure={failed?.message ?? null}
  onpack={(pack) => pack.packageId !== null && onpack({ id: pack.packageId, name: pack.name })}
  {onasset}
  oninsight={insight}
  onretry={() => {
    void stats.refetch();
    void settings.refetch();
  }}
  view={shown}
  graph={graph.data ?? null}
  graphFailure={graph.data === undefined ? (graph.error?.message ?? null) : null}
  onview={(v) => (shown = v)}
  {ontag}
  onretrygraph={() => void graph.refetch()}
/>
