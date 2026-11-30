<script lang="ts">
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import type { AssetSummary } from "../features/asset/model";
  import { userStatus } from "../features/asset/present";
  import { overview, type Stats } from "../features/stats/stats";
  import { ASSETS, DESCRIPTIONS, LIBRARIES, SIZE_THRESHOLDS, TRAITS, shellData } from "../fixtures/library";
  import type { TagGraph } from "../api/generated";
  import StatsScreen from "../screens/StatsScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Stats in the shell, on the prototype's data — what the gate measures against the contract
   * state `stats` (`gallery.html#stats`). The fixture's assets are summed the way the engine's
   * `library_stats` sums a library, and that answer goes through the same `overview` the app
   * uses: the specimen cannot say what the app would not.
   */
  const assets = ASSETS as AssetSummary[];
  const sum = (list: readonly AssetSummary[], of: (a: AssetSummary) => number) => list.reduce((n, a) => n + of(a), 0);
  const packs = [...new Map(assets.flatMap((a) => (a.package ? [[a.package.id, a.package] as const] : []))).values()];

  const heaviest = [...assets].sort((a, b) => b.size_bytes - a.size_bytes).slice(0, 5);
  const triangles = sum(assets, (a) => a.stats.tris ?? 0);
  // The model with the most triangles (the lower id on a tie), as `library_stats` picks it.
  const leader = assets
    .filter((a) => a.media_type === "model_3d" && (a.stats.tris ?? 0) > 0)
    .reduce<AssetSummary | null>((best, a) => (best === null || (a.stats.tris ?? 0) > (best.stats.tris ?? 0) ? a : best), null);
  const stats: Stats = {
    total_assets: assets.length,
    bytes_total: sum(assets, (a) => a.size_bytes),
    triangles_total: triangles,
    duration_ms_total: sum(assets, (a) => (a.stats.duration_s ?? 0) * 1000),
    identified: assets.filter((a) => userStatus(a.status) !== "unidentified").length,
    unidentified: assets.filter((a) => userStatus(a.status) === "unidentified").length,
    libraries: LIBRARIES.length,
    packs: packs.length,
    models: assets.filter((a) => a.media_type === "model_3d").length,
    duplicate_groups: 1,
    by_type: [...new Set(assets.map((a) => a.media_type))].map((media_type) => {
      const of = assets.filter((a) => a.media_type === media_type);
      return { media_type, count: of.length, bytes: sum(of, (a) => a.size_bytes), triangles: sum(of, (a) => a.stats.tris ?? 0), duration_ms: sum(of, (a) => (a.stats.duration_s ?? 0) * 1000) };
    }),
    by_pack: packs
      .map((p) => {
        const of = assets.filter((a) => a.package?.id === p.id);
        return { name: p.name, package_id: p.id, count: of.length, bytes: sum(of, (a) => a.size_bytes) };
      })
      .sort((a, b) => b.bytes - a.bytes),
    heaviest,
    heaviest_descriptions: heaviest.map((a) => DESCRIPTIONS[a.name] ?? null),
    most_triangles: leader && { asset: leader, triangles: leader.stats.tris ?? 0, percent: Math.round(((leader.stats.tris ?? 0) / triangles) * 100) },
  };

  const view = overview(stats, {
    libraries: Object.fromEntries(LIBRARIES.map((l) => [l.id, l.name])),
    thresholds: SIZE_THRESHOLDS,
    teaching: { teaching: TRAITS.filter((t) => t.teach).length, total: TRAITS.length },
  });

  /** `graph`: the head's ◉ Tag Graph pressed — the canvas, its zoom, legend and label (`stats+graph`). */
  let { graph: showGraph = false }: { graph?: boolean } = $props();

  // `tag_graph` as the engine would answer it on the fixture: every tag on an asset, and each
  // tagged asset with its tags (no dependency between two of them).
  const tagged = assets.filter((a) => a.tags.length > 0);
  const values = [...new Set(tagged.flatMap((a) => a.tags.map((t) => t.value)))];
  const tagGraph: TagGraph = {
    tags: values.map((value, i) => ({ id: i + 1, namespace: "free", value, count: tagged.filter((a) => a.tags.some((t) => t.value === value)).length })),
    assets: tagged.map((a) => ({ id: a.id, name: a.name, media_type: a.media_type, tags: [...new Set(a.tags.map((t) => values.indexOf(t.value) + 1))] })),
    asset_count: tagged.length,
    links: [],
    link_count: 0,
    dependency_edges: [],
    unidentified: assets.length - tagged.length,
  };

  const shell: ShellData = { ...shellData(), route: "stats" };
  let said = $state<string | null>(null);
</script>

<Shell data={shell}>
  <StatsScreen overview={view} view={showGraph ? "graph" : "overview"} graph={showGraph ? tagGraph : null} onpack={(pack) => (said = `Browse · ${pack.name}`)} onasset={(asset) => (said = `Open · ${asset.name}`)} oninsight={(key) => (said = `Insight · ${key}`)} />
</Shell>

{#if said}
  <div class="said">
    <Toast tone="gold" message={said} ondismiss={() => (said = null)} />
  </div>
{/if}

<style>
  /* The specimen's own feedback (UI-SPEC §18). */
  .said {
    position: fixed;
    right: var(--space-16);
    bottom: var(--space-16);
    z-index: var(--z-toast);
  }
</style>
