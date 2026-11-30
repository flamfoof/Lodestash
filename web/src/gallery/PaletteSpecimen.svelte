<script lang="ts">
  import { onMount, tick } from "svelte";
  import { asSummary } from "../features/asset/model";
  import CommandPalette from "../features/palette/CommandPalette.svelte";
  import { assetCommand, buildCommands, type PaletteTag } from "../features/palette/palette";
  import { ASSETS, PROJECT, tagNamespace } from "../fixtures/library";
  import LibrarySpecimen from "./LibrarySpecimen.svelte";

  /*
   * The command palette over the Library, on the prototype's data — contract states `palette`
   * (opened), `palette+query` ("rock" typed), `palette+refused` ("stage" typed with nothing
   * selected, then Enter) and `palette+none` ("xyzzy"). The commands are the app's own
   * (`buildCommands`); the assets found by name stand in for the engine's name search, as the
   * Library specimen stands in for the library query. Typing and Enter go through the field, as a
   * person's would.
   */
  let { query = "", enter = false }: { query?: string; enter?: boolean } = $props();

  let open = $state(false);
  let text = $state("");
  const summaries = ASSETS.map(asSummary);
  // The sample's tags as stored (`subject:rock`), with how many of the 19 carry each — the vocabulary the app reads.
  const tags: PaletteTag[] = [...new Set(summaries.flatMap((a) => a.tags.map((t) => t.value)))]
    .map((value) => ({ namespace: tagNamespace(value), value, count: summaries.filter((a) => a.tags.some((t) => t.value === value)).length }))
    .sort((a, b) => b.count - a.count);
  const noop = () => {};
  const commands = buildCommands({
    route: "library",
    targets: [],
    project: PROJECT,
    tags,
    layout: "grid",
    favoritesOnly: false,
    mode: "tags",
    navigate: noop,
    category: noop,
    view: noop,
    searchMode: noop,
    clearFilters: noop,
    filterTag: noop,
    intent: noop,
    settings: noop,
    addSource: noop,
    focusSearch: noop,
    undo: noop,
    redo: noop,
  });
  const assets = $derived(text ? summaries.filter((a) => a.name.toLowerCase().includes(text.toLowerCase())).slice(0, 6).map((a) => assetCommand(a, noop)) : []);

  onMount(async () => {
    open = true;
    await tick();
    const field = document.querySelector<HTMLInputElement>("[data-palette] input");
    if (!field) return;
    if (query) {
      field.value = query;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      await tick();
    }
    if (enter) field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  });
</script>

<LibrarySpecimen />
<CommandPalette bind:open {commands} {assets} onquery={(t) => (text = t)} />
