<script lang="ts">
  import type { ComponentProps } from "svelte";
  import type { AssetSummary } from "../features/asset/model";
  import { Button, EmptyState, ScreenHead } from "../ui";
  import LibraryScreen from "./LibraryScreen.svelte";

  /**
   * Find similar (UI-SPEC §2.8): the Library ranked by one asset's embedding neighbours, nearest
   * first (`similar_assets`), under a head that names the asset and leads back to the Library.
   * It is the Library's screen with another head — the same cards, selection, inspector, Quick
   * Look, context menu and keys — and no toolbar: a ranking has no sort, page or filter of its own.
   *
   * When nothing is listed it says why, and the three reasons differ: the asset has no embedding
   * and no model is installed to make one (`why`, as AI search says it — ADR-0029); it has none
   * yet though a model is there (Identify encodes it); or it has one and nothing sits near it.
   */
  let {
    source,
    embedded,
    why = null,
    onback,
    onsettings,
    onidentify,
    ...library
  }: Omit<ComponentProps<typeof LibraryScreen>, "head" | "nothing" | "screen" | "label" | "pager" | "folders"> & {
    /** The asset the neighbours are of. */
    source: AssetSummary;
    /** Whether it has an embedding; undefined until the engine answers. */
    embedded: boolean | undefined;
    /** Why no model can encode it (`aiUnavailable`), or null when one can. */
    why?: string | null;
    /** Back to the Library as it was filtered. */
    onback?: () => void;
    onsettings?: () => void;
    /** Identify the source asset (which encodes it). */
    onidentify?: () => void;
  } = $props();
</script>

{#snippet head()}
  <ScreenHead title="Similar to {source.name}" subtitle="Nearest first, by how the asset looks or sounds — its own embedding, compared with every other asset's." icon="similar" figure={{ value: library.assets.length, unit: "similar" }} data-similar-head="">
    {#snippet end()}<Button onclick={() => onback?.()}>← Library</Button>{/snippet}
  </ScreenHead>
{/snippet}

{#snippet nothing()}
  {#if embedded === false && why}
    <EmptyState icon="similar" title="Find similar needs a model" line={why} data-similar="no-model">
      {#snippet action()}<Button onclick={() => onsettings?.()}>Open Settings</Button>{/snippet}
    </EmptyState>
  {:else if embedded === false}
    <EmptyState icon="similar" title="Not encoded yet" line="{source.name} has no embedding yet. Identifying it encodes it; its neighbours can be found after." data-similar="not-embedded">
      {#snippet action()}<Button variant="arcane" onclick={() => onidentify?.()}>✦ Identify it</Button>{/snippet}
    </EmptyState>
  {:else}
    <EmptyState icon="similar" title="Nothing close in your hoard" line="No other asset sits near {source.name} in its embedding space." data-similar="none" />
  {/if}
{/snippet}

<LibraryScreen {...library} {head} {nothing} screen="similar" label="Similar to {source.name}" />
