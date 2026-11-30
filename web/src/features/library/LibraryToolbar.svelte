<script lang="ts">
  import { Badge, Button, Icon, Menu, SegmentedControl, Select, Text, ToggleButton, Toolbar, type MenuEntry } from "../../ui";
  import { SORT_OPTIONS, type GridSize, type Layout, type LibraryView, type SortKey } from "./view";

  /**
   * The strip above the grid (FEATURES §1.3, DESIGN-GUIDELINES §7 "View / sort toolbar"): the
   * result label, a keyboard hint, sort, ★ Favorites, ⚑ Filters, grid size and view.
   *
   * The responsive ladder (ADR-0009) applies here: below a 1400 px window the hint hides; below
   * 960 px sort and grid size fold into one ⋯ menu. ★, ⚑ and the view toggle never fold. The
   * same steps follow the view's own width too (under 720 / 640 px), whatever the window.
   * Layout only — and it changes nothing itself: every control reports the change (`onview`).
   */
  let {
    label,
    view,
    favoriteCount = 0,
    filterCount = 0,
    filtersOpen = false,
    filtersId,
    sortUnavailable,
    onview,
    onfilters,
  }: {
    /** "19 assets · all libraries". */
    label: string;
    view: LibraryView;
    favoriteCount?: number;
    /** Active ⚑ filters. */
    filterCount?: number;
    filtersOpen?: boolean;
    /** The id of the popover the ⚑ button opens (`aria-controls`). */
    filtersId?: string;
    /**
     * Why sort cannot be changed now — an AI ranking has its own order (UI-SPEC §2 item 2): the
     * select is drawn inert with this as its tooltip, and the ⋯ menu's sort rows likewise.
     */
    sortUnavailable?: string;
    onview?: (patch: Partial<LibraryView>) => void;
    /** The ⚑ button was pressed: open the Filters popover at this element, or close it. */
    onfilters?: (anchor: HTMLElement) => void;
  } = $props();

  const SIZES: { value: GridSize; title: string }[] = [
    { value: "compact", title: "Compact" },
    { value: "cozy", title: "Cozy" },
    { value: "large", title: "Large" },
  ];

  let filtersAnchor = $state<HTMLElement>();
  let moreAnchor = $state<HTMLElement>();
  let moreOpen = $state(false);

  // The ⋯ menu repeats sort and grid size; the current choice of each is checked.
  const check = (on: boolean, text: string) => (on ? `✓ ${text}` : text);
  const more = $derived<MenuEntry[]>([
    ...SORT_OPTIONS.map((o) => ({ id: `sort:${o.value}`, label: check(o.value === view.sort, o.label), disabled: sortUnavailable !== undefined, hint: sortUnavailable })),
    ...(view.layout !== "list"
      ? [{ separator: true as const }, ...SIZES.map((s) => ({ id: `size:${s.value}`, label: check(s.value === view.size, `grid · ${s.title.toLowerCase()}`) }))]
      : []),
  ]);

  function pickMore(id: string) {
    const [kind, value] = id.split(":");
    if (kind === "sort") onview?.({ sort: value as SortKey });
    else onview?.({ size: value as GridSize });
  }
</script>

<Toolbar label="Library view" data-anchor="library.toolbar">
  <Text data-anchor="library.toolbar.count">{label}</Text>
  <span class="grow"></span>
  <span class="hint">
    <Text variant="hint" wrap data-anchor="library.hint">
      Space quick-looks · <Icon name="action-fullsize" size="11" box="10" /> full size · <Icon name="action-stage" size="11" box="10" /> stage
    </Text>
  </span>
  <span class="fold">
    <Select
      label="Sort"
      value={view.sort}
      options={[...SORT_OPTIONS]}
      unavailable={sortUnavailable}
      onchange={(sort) => onview?.({ sort })}
      data-anchor="library.sort"
    />
  </span>
  <ToggleButton
    pressed={view.favoritesOnly}
    onchange={(favoritesOnly) => onview?.({ favoritesOnly })}
    icon={view.favoritesOnly ? "favorite-on" : "nav-favorites"}
    iconBox="13"
    title="Show only favorites"
    data-anchor="library.favorites"
  >
    Favorites
    {#snippet trailing()}
      {#if favoriteCount > 0}<Badge tone="gold" label="{favoriteCount} favorites">{favoriteCount}</Badge>{/if}
    {/snippet}
  </ToggleButton>
  <span class="anchor" bind:this={filtersAnchor}>
    <Button
      icon="action-filters"
      iconBox="9"
      active={filterCount > 0 || filtersOpen}
      title="Filter by trait, triangles, or file size"
      aria-expanded={filtersOpen}
      aria-haspopup="dialog"
      aria-controls={filtersOpen ? filtersId : undefined}
      onclick={() => filtersAnchor && onfilters?.(filtersAnchor)}
      data-anchor="library.filters"
    >
      Filters
      {#snippet trailing()}
        {#if filterCount > 0}<Badge tone="gold" label="{filterCount} active filters" data-anchor="library.filters.count">{filterCount}</Badge>{/if}
      {/snippet}
    </Button>
  </span>
  {#if view.layout !== "list"}
    <span class="fold">
      <SegmentedControl
        label="Grid size"
        size="sm"
        value={view.size}
        onchange={(size) => onview?.({ size })}
        data-anchor="library.density"
        anchors={{ on: "library.density.on" }}
        options={[
          { value: "compact", title: "Compact", icon: "grid-compact", iconSize: "10", iconBox: "7" },
          { value: "cozy", title: "Cozy", icon: "grid-cozy", iconSize: "10", iconBox: "10" },
          { value: "large", title: "Large", icon: "grid-large", iconSize: "10", iconBox: "10" },
        ]}
      />
    </span>
  {/if}
  <span class="more" bind:this={moreAnchor}>
    <Button aria-label="Sort and grid size" title="Sort and grid size" aria-haspopup="menu" aria-expanded={moreOpen} onclick={() => (moreOpen = true)}>⋯</Button>
  </span>
  <SegmentedControl
    label="View"
    size="sm-wide"
    value={view.layout}
    onchange={(layout: Layout) => onview?.({ layout })}
    data-anchor="library.view"
    anchors={{ on: "library.view.on" }}
    options={[
      { value: "grid", title: "Grid view", icon: "view-grid", iconBox: "12" },
      { value: "list", title: "List view", icon: "view-list", iconBox: "11" },
      { value: "folders", title: "Folders view", icon: "folder", iconBox: "12" },
    ]}
  />
</Toolbar>
<Menu bind:open={moreOpen} anchor={moreAnchor} align="end" label="Sort and grid size" items={more} onselect={pickMore} />

<style>
  /* Layout only: what grows, and what the responsive ladder folds (ADR-0009). */
  .grow {
    flex: 1;
  }

  .fold,
  .anchor,
  .more {
    display: flex;
    flex-shrink: 0;
  }

  /* The hint gives up its width as the count does — both wrap — when the pane is narrowed by a
     wide inspector column (Compare for two, UI-SPEC §13), as the prototype draws it; narrower
     still, it goes (below). */
  .hint {
    display: flex;
    min-width: 0;
  }

  .more {
    display: none;
  }

  @media (max-width: 1399.98px) {
    .hint {
      display: none;
    }
  }

  @media (max-width: 959.98px) {
    .fold {
      display: none;
    }

    .more {
      display: flex;
    }
  }

  /* The same two steps by the view's own width (ADR-0009, amendment 2026-11-30): a wide inspector
     column — Compare's 700 px for four (UI-SPEC §13) — narrows the view at any window width, and
     there the fixed controls alone are wider than the pane. `main` is the shell's size container. */
  @container main (width < 720px) {
    .hint {
      display: none;
    }
  }

  @container main (width < 640px) {
    .fold {
      display: none;
    }

    .more {
      display: flex;
    }
  }
</style>
