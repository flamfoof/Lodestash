<script lang="ts">
  import type { TagGraph } from "../../api/generated";
  import { Button, EmptyState, GraphView, Spinner, type GraphViewNode } from "../../ui";
  import { clampZoom, layout, step, unidentifiedLine, zoomLabel, ZOOM, type GraphNode, type Layout } from "./tagGraph";

  /**
   * Stats' second view, the Tag Graph (UI-SPEC §8.2): `tag_graph`'s tags, sized by use, and the
   * pairs that share an asset, on a force-directed canvas (`ui/GraphView`). A tag pressed — or
   * walked to with the arrow keys and Enter — is `ontag`: the Library filtered to it. Unidentified
   * assets, which carry no tags, are the amber footnote. It keeps the layout (and the zoom) while
   * mounted; a re-read keeps every tag where it was.
   */
  let {
    graph,
    failure = null,
    onretry,
    ontag,
  }: {
    /** `tag_graph`'s answer; null while it is being read. */
    graph: TagGraph | null;
    failure?: string | null;
    onretry?: () => void;
    ontag?: (value: string) => void;
  } = $props();

  let zoom = $state(1);
  let laid: Layout = { nodes: [], edges: [], omitted: 0 };
  const view = $derived.by(() => {
    if (!graph) return null;
    laid = layout(graph, laid.nodes);
    return laid;
  });
  const footnote = $derived(graph ? unidentifiedLine(graph.unidentified) : null);
</script>

{#if failure}
  <EmptyState icon="nav-stats" title="The tag graph could not be read" line={failure}>
    {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
  </EmptyState>
{:else if !view}
  <div class="waiting"><Spinner label="Reading the tag graph" size="24" /></div>
{:else if view.nodes.length === 0}
  <EmptyState icon="nav-stats" title="No tags yet." line="Identified assets carry tags; each tag becomes a node here, linked to the tags it shares an asset with.{footnote ? ` ${footnote}.` : ''}" />
{:else}
  {@const nodes = view.nodes}
  <GraphView
    {nodes}
    edges={view.edges}
    tick={() => step(nodes, view.edges)}
    bind:zoom
    label={view.omitted > 0 ? `Tag graph: the ${nodes.length} most used of ${nodes.length + view.omitted} tags` : `Tag graph: ${nodes.length} tags`}
    {footnote}
    zoomLabel={zoomLabel}
    clamp={clampZoom}
    steps={ZOOM}
    onpick={(n: GraphViewNode) => ontag?.((n as GraphNode).label)}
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
