<script lang="ts" module>
  /** A library whose folder the engine's source check could not reach (`list_sources`' `unavailable`). */
  export interface UnavailableLibrary {
    id: number;
    name: string;
    /** Its live assets — still listed, their files not reachable. */
    count: number;
    /** The folder it was declared at. */
    path: string;
  }
</script>

<script lang="ts">
  import { Banner } from "../../ui";

  /**
   * An unavailable library (UI-SPEC §11.1; KANBAN R8): a band across the top of the Library, over
   * the Unidentified nudge, per library whose folder cannot be reached — `✕ <name> is unavailable —
   * N assets are still listed, but their files cannot be reached.`, the declared path in mono, and
   * **Relink…** (Settings → WATCHED SOURCES, the one place a library relink is committed). Each can
   * be dismissed for the session; whoever owns the session remembers that (`ondismiss`). The
   * catalog stays browsable: nothing here hides an asset.
   */
  let {
    libraries,
    onrelink,
    ondismiss,
  }: {
    libraries: readonly UnavailableLibrary[];
    onrelink?: (id: number) => void;
    ondismiss?: (id: number) => void;
  } = $props();

  const still = (n: number) => `${n} ${n === 1 ? "asset is" : "assets are"} still listed, but their files cannot be reached.`;
</script>

{#each libraries as lib, i (lib.id)}
  {@const anchor = (name: string) => (i === 0 ? name : undefined)}
  <Banner
    tone="danger"
    mark="✕"
    action={{ label: "Relink…", onclick: () => onrelink?.(lib.id) }}
    actionAttrs={{ title: "Point the library at where its folder is now", "data-anchor": anchor("library.unavailable.relink") }}
    markAttrs={{ "data-anchor": anchor("library.unavailable.mark") }}
    msgAttrs={{ "data-anchor": anchor("library.unavailable.line") }}
    dismissAttrs={{ "data-anchor": anchor("library.unavailable.dismiss") }}
    ondismiss={() => ondismiss?.(lib.id)}
    data-unavailable-library={lib.id}
    data-anchor={anchor("library.unavailable")}
  >
    <b>{lib.name}</b> is unavailable — {still(lib.count)}
    <span class="path" data-anchor={anchor("library.unavailable.path")}>{lib.path}</span>
  </Banner>
{/each}

<style>
  /* The declared path: mono and quieter than the sentence it ends. */
  .path {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
  }
</style>
