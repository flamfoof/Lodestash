<script lang="ts">
  import type { TagGraph } from "../../api/generated";
  import { Button, EmptyState, GraphView, Spinner, type GraphLegendItem, type GraphViewNode } from "../../ui";
  import { clampZoom, drawnLine, graphLabel, layout, step, unidentifiedLine, zoomLabel, ZOOM, type GraphNode, type Layout } from "./tagGraph";

  /**
   * Stats' second view, the Tag Graph (UI-SPEC §8.2): `tag_graph`'s tags, sized by use, and its
   * assets — each a small node in its type's colour, joined to the tags it carries — with the
   * dependency links between them dashed, on a force-directed canvas (`ui/GraphView`). A tag
   * pressed — or walked to with the arrow keys and Enter — is `ontag`: the Library filtered to it;
   * an asset is `onasset`: the Library on that asset, selected. Unidentified assets, which carry no
   * tags, are the amber footnote. It keeps the layout (and the zoom) while mounted; a re-read keeps
   * every node where it was.
   */
  let {
    graph,
    failure = null,
    onretry,
    ontag,
    onasset,
  }: {
    /** `tag_graph`'s answer; null while it is being read. */
    graph: TagGraph | null;
    failure?: string | null;
    onretry?: () => void;
    ontag?: (value: string) => void;
    onasset?: (asset: { id: number; name: string }) => void;
  } = $props();

  /** The prototype's legend: tag, its three asset colours, the dashed link. */
  const LEGEND: GraphLegendItem[] = [
    { label: "tag", mark: "tag" },
    { label: "model", mark: "dot", tone: "--ls-type-model" },
    { label: "sound", mark: "dot", tone: "--ls-type-sound" },
    { label: "image", mark: "dot", tone: "--ls-type-image" },
    { label: "dependency link", mark: "dashed" },
  ];
  const PAIRS_LEGEND: GraphLegendItem[] = [
    { label: "tag", mark: "tag" },
    { label: "tags on one asset", mark: "line" },
  ];

  let zoom = $state(1);
  let laid: Layout = { nodes: [], edges: [], tags: 0, omitted: 0, omittedAssets: 0 };
  const view = $derived.by(() => {
    if (!graph) return null;
    laid = layout(graph, laid.nodes);
    return laid;
  });
  const footnote = $derived(graph ? unidentifiedLine(graph.unidentified) : null);

  function pick(node: GraphViewNode) {
    const n = node as GraphNode;
    if (n.kind === "asset") onasset?.({ id: n.id, name: n.name });
    else ontag?.(n.label);
  }
</script>

{#if failure}
  <EmptyState icon="nav-stats" title="The tag graph could not be read" line={failure}>
    {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
  </EmptyState>
{:else if !view || !graph}
  <div class="waiting"><Spinner label="Reading the tag graph" size="24" /></div>
{:else if view.nodes.length === 0}
  <EmptyState icon="nav-stats" title="No tags yet." line="Identified assets carry tags; each tag becomes a node here, joined to the assets that carry it.{footnote ? ` ${footnote}.` : ''}" />
{:else}
  {@const nodes = view.nodes}
  <GraphView
    {nodes}
    edges={view.edges}
    tick={() => step(nodes, view.edges)}
    bind:zoom
    label={graphLabel(view, graph.assets ? graph.asset_count : null)}
    drawn={drawnLine(view, graph.assets ? graph.asset_count : null)}
    {footnote}
    legend={graph.assets ? LEGEND : PAIRS_LEGEND}
    hint="scroll to zoom · drag to untangle · click a tag to search"
    zoomLabel={zoomLabel}
    clamp={clampZoom}
    steps={ZOOM}
    onpick={pick}
  />
{/if}

<style>
  /* Layout only. */
  .waiting {
    display: flex;
    flex: 1;
    justify-content: center;
    padding: var(--space-32);
  }
</style>
