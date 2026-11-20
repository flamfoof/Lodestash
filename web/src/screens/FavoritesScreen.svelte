<script lang="ts">
  import type { ComponentProps } from "svelte";
  import { Button, EmptyState, ScreenHead } from "../ui";
  import LibraryScreen from "./LibraryScreen.svelte";

  /**
   * Favorites (UI-SPEC §0.3; FEATURES §1.3): the assets the person starred, under a head that
   * counts them. It is a Library-family screen — the same cards, with everything a card does in
   * the Library: selection and the inspector, Quick Look, staging, the context menu, the keys —
   * so it *is* the Library's screen with another head and no toolbar: `assets` is the starred
   * page, and unstarring a card here takes it off the screen when the catalog says so.
   *
   * With nothing starred it teaches where the ☆ is and offers the way back to the Library.
   */
  let {
    starred,
    onbrowse,
    ...library
  }: Omit<ComponentProps<typeof LibraryScreen>, "head" | "nothing" | "screen" | "label" | "view"> & {
    /** How many assets are starred in all (the page may be a part of them). */
    starred: number;
    /** The empty state's "Browse Library →". */
    onbrowse?: () => void;
  } = $props();
</script>

{#snippet head()}
  <ScreenHead
    title="Favorites"
    subtitle="Assets you've starred — your go-to loot, one click away. Star anything from the ☆ on its card in any view."
    icon="nav-favorites"
    figure={{ value: starred, unit: "starred" }}
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
    markAttrs={{ "data-anchor": "favorites.mark" }}
    figureAttrs={{ "data-anchor": "favorites.count" }}
    unitAttrs={{ "data-anchor": "favorites.count.unit" }}
  />
{/snippet}

{#snippet nothing()}
  <EmptyState
    variant="hero"
    icon="nav-favorites"
    title="Nothing starred yet"
    line="Hover any asset and tap the ☆ to keep it here."
    data-anchor="favorites.empty"
    markAttrs={{ "data-anchor": "favorites.empty.mark" }}
    titleAttrs={{ "data-anchor": "favorites.empty.title" }}
    lineAttrs={{ "data-anchor": "favorites.empty.line" }}
  >
    {#snippet action()}
      <Button variant="primary" size="xl" onclick={() => onbrowse?.()} data-anchor="favorites.empty.action">Browse Library →</Button>
    {/snippet}
  </EmptyState>
{/snippet}

<LibraryScreen {...library} view={{ sort: "default", size: "cozy", layout: "grid", favoritesOnly: true }} {head} {nothing} screen="favorites" label="Favorites" />
