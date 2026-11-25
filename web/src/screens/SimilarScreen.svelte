<script lang="ts">
  import type { ComponentProps } from "svelte";
  import type { AssetSummary } from "../features/asset/model";
  import { Button, EmptyState, ScreenHead } from "../ui";
  import LibraryScreen from "./LibraryScreen.svelte";

  /**
   * Find similar (UI-SPEC §2.8), as the prototype draws it (contract states `similar`,
   * `similar+unencoded`): the Library ranked by one asset's embedding neighbours, nearest first
   * (`similar_assets`; and `similar+nomodel`, `similar+none` for two of its empty states), under a head that names the asset, counts what was found — the figure over
   * `SIMILAR` — and leads back to the Library. Each card carries how close it sits (`scores`: its
   * `✦ N%` chip). It is the Library's screen with another head — the same cards, selection,
   * inspector, Quick Look, context menu and keys — and no toolbar: a ranking has no sort, page or
   * filter of its own.
   *
   * When nothing is listed it says why, and the three reasons differ: the asset has no embedding
   * and no model is installed to make one (`why`, as AI search says it — ADR-0029); it has none
   * yet though a model is there (**✦ Identify now** encodes it); or it has one and nothing sits
   * near it.
   */
  let {
    source,
    embedded,
    scores = [],
    why = null,
    onback,
    onsettings,
    onidentify,
    ...library
  }: Omit<ComponentProps<typeof LibraryScreen>, "head" | "nothing" | "screen" | "label" | "pager" | "folders" | "matches"> & {
    /** The asset the neighbours are of. */
    source: AssetSummary;
    /** Whether it has an embedding; undefined until the engine answers. */
    embedded: boolean | undefined;
    /** Each neighbour's cosine, in `assets`' order (`similar_assets` `scores`). */
    scores?: readonly number[];
    /** Why no model can encode it (`aiUnavailable`), or null when one can. */
    why?: string | null;
    /** Back to the Library as it was filtered. */
    onback?: () => void;
    onsettings?: () => void;
    /** Identify the source asset (which encodes it). */
    onidentify?: () => void;
  } = $props();

  const matches = $derived(new Map(library.assets.flatMap((a, i): [number, number][] => (scores[i] === undefined ? [] : [[a.id, scores[i]]]))));
</script>

{#snippet head()}
  <ScreenHead
    title="Similar to {source.name}"
    subtitle="Nearest first, by how the asset looks or sounds — its own embedding, compared with every other asset's."
    figure={{ value: library.assets.length, unit: "SIMILAR", over: true }}
    data-similar-head=""
    data-anchor="similar.head"
    titleAttrs={{ "data-anchor": "similar.title" }}
    subtitleAttrs={{ "data-anchor": "similar.line" }}
    figureAttrs={{ "data-anchor": "similar.count", "data-similar-count": "" }}
    unitAttrs={{ "data-anchor": "similar.unit" }}
  >
    {#snippet end()}<Button variant="quiet-gold" size="dialog" onclick={() => onback?.()} data-anchor="similar.back">← Library</Button>{/snippet}
  </ScreenHead>
{/snippet}

{#snippet nothing()}
  {#if embedded === false && why}
    <EmptyState icon="similar" title="Find similar needs a model" line={why} data-similar="no-model" titleAttrs={{ "data-anchor": "similar.empty.title" }} lineAttrs={{ "data-anchor": "similar.empty.line" }}>
      {#snippet action()}<Button size="state" onclick={() => onsettings?.()} data-anchor="similar.empty.action">Open Settings</Button>{/snippet}
    </EmptyState>
  {:else if embedded === false}
    <EmptyState
      icon="search"
      wide
      title="Not encoded yet"
      line="{source.name} has no embedding yet. Identifying it encodes it; its neighbours can be found after."
      data-similar="not-embedded"
      titleAttrs={{ "data-anchor": "similar.empty.title" }}
    >
      {#snippet action()}<Button variant="arcane" size="dialog" onclick={() => onidentify?.()} data-anchor="similar.empty.action">✦ Identify now</Button>{/snippet}
    </EmptyState>
  {:else}
    <EmptyState
      icon="similar"
      title="Nothing close in your hoard"
      line="No other asset sits near {source.name} in its embedding space."
      data-similar="none"
      titleAttrs={{ "data-anchor": "similar.empty.title" }}
      lineAttrs={{ "data-anchor": "similar.empty.line" }}
    />
  {/if}
{/snippet}

<LibraryScreen {...library} {matches} {head} {nothing} screen="similar" label="Similar to {source.name}" />
