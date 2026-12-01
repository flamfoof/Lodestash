<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import { keymap } from "../app/keymap.svelte";
  import { bindAssetKeys, type AssetIntent } from "../features/asset/actions";
  import AssetContextMenu from "../features/asset/AssetContextMenu.svelte";
  import AssetGrid from "../features/asset/AssetGrid.svelte";
  import type { AssetSummary, PackageRef, ProjectRef, SizeThresholds, TraitDef } from "../features/asset/model";
  import { activeFilters, isShellAxis, type ActiveFilter, type Constraints, type ShellAxis } from "../features/filters/active";
  import ActiveFilterBar from "../features/filters/ActiveFilterBar.svelte";
  import FilterPanel from "../features/filters/FilterPanel.svelte";
  import { filterCount, NO_FILTERS, toggleFilter, type LibraryFilters, type TraitCount, type TriBucket } from "../features/filters/filters";
  import BulkBar from "../features/library/BulkBar.svelte";
  import { nodePlace, placeKey, samePlace, tileMeta, type Crumb, type FolderPlace, type TreeRow } from "../features/library/folders";
  import FolderTree from "../features/library/FolderTree.svelte";
  import type { FolderNode } from "../api/generated";
  import { rankedLabel, SORT_UNDER_AI, stillUnidentified, type SearchView } from "../features/library/search";
  import LibraryToolbar from "../features/library/LibraryToolbar.svelte";
  import Pager from "../features/library/Pager.svelte";
  import UnidentifiedBanner from "../features/library/UnidentifiedBanner.svelte";
  import UnavailableBanner, { type UnavailableLibrary } from "../features/library/UnavailableBanner.svelte";
  import type { LibraryView } from "../features/library/view";
  import QuickLook from "../features/quicklook/QuickLook.svelte";
  import type { Locator } from "../features/relink/locate.svelte";
  import { stepId } from "../features/quicklook/step";
  import type { MeshSource } from "../features/viewer3d/source";
  import type { Playback } from "../state/playback";
  import type { Selection } from "../state/selection.svelte";
  import { Breadcrumb, Button, EmptyState, FolderTile, Popover, RailHeading, Spinner, type Tier } from "../ui";

  /**
   * The Library: the Unidentified nudge, the toolbar, the active-filter bar, and one page of the
   * result as a grid of cards or a list of rows — the view toggle's first two stops (UI-SPEC §2).
   *
   * **The third stop, Folders** (`view.layout === "folders"`, with `folders`): the tree of the
   * libraries' folders (`FolderTree`) beside the folder the view is in — its breadcrumb, its
   * folders as tiles, then the page of its own assets as cards. At the top the tiles are the
   * libraries and there are no assets: every asset is in one. Backspace is up one level. A thin composition — it places features and wires them; every
   * look is a primitive's and nothing here fetches. Data comes in as props (the page, already
   * filtered and sorted by whoever owns the query); what the person asks for goes out as intents
   * and as changes to the view and the filters. The one state it shares is the `selection`, which
   * it also clears on Escape.
   *
   * **Filters.** The ⚑ set (`filters`) and the shell's constraints (`constraints`: the search box,
   * the type tabs, the sidebar facets) are handed in. The screen opens the ⚑ popover, and the
   * active-filter bar lists every constraint; removing one reports it to whoever owns that axis —
   * `onfilterschange` for ⚑, `onview` for ★, `onunconstrain` for the shell's.
   *
   * **Picks.** While anything is picked the bulk bar sits under the toolbar and acts on the pick
   * set; its intents go the way every intent goes.
   *
   * **Pages.** With `pager` the strip under the result steps through the pages and sets how many
   * assets one holds (UI-SPEC §2 "Pagination"); the owner holds the page, the screen reports the
   * step — an arrow key off the grid's edge steps it too, and the lead follows onto the page that
   * arrives. The strip is drawn only past one page (designs 2 §21), as Favorites' and the Trash's
   * are. Without `pager` the result is one page. `loading` is the first answer of
   * a result still on its way, and `failure` a result that could not be read: in neither case is
   * anything claimed about what matches.
   *
   * **Quick Look.** Which asset it shows is the owner's (`quickLook`) — the inspector opens it too.
   * The screen knows the page, so it resolves the asset, steps through the page in the order
   * shown, moves the lead along, and puts focus back on that asset's cell when it closes.
   *
   * Keys (UI-SPEC §0.4): Space, F and Delete are bound in the keymap's global scope for as long as
   * the screen is mounted, so they act on the selection from anywhere in the window and never behind
   * an open overlay. The grid's own keys are the grid's (AssetGrid).
   */
  let {
    assets,
    count = assets.length,
    countAtLeast = false,
    total = count,
    scope = "all libraries",
    unidentified = 0,
    nudgeDismissed = false,
    unavailableLibraries = [],
    onrelinklibrary,
    ondismissunavailable,
    onviewport,
    view,
    filters = NO_FILTERS,
    traitOptions = [],
    constraints = {},
    favoriteCount = 0,
    selection,
    project,
    traits = [],
    thresholds,
    quickLook = null,
    playback = null,
    peaks = null,
    meshes = null,
    unreachable = null,
    pager = null,
    head,
    nothing,
    screen = "library",
    label = "Library",
    stageable = true,
    loading = false,
    failure = null,
    search = { kind: "tags", text: "" },
    onaskai,
    onsettings,
    onretry,
    onpage,
    onperpage,
    onintent,
    onview,
    onfilterschange,
    onunconstrain,
    onclearfilters,
    onquicklook,
    onseek,
    onidentify,
    ondismissnudge,
    onpack,
    onsearchtag,
    folders = null,
    onfolder,
    ontogglefolder,
    onmorefolders,
    onup,
    compareOffer = null,
    oncompare,
    matches = null,
    ranked = null,
  }: {
    /** A ranking's score per asset id: the cards' match chips (Find similar, an AI result). */
    matches?: ReadonlyMap<number, number> | null;
    /**
     * The text an AI ranking answered for, when the page is one (ADR-0037): the head reads
     * `✦ N ranked matches for "text"` and `matches` are shares of the best result's, said so.
     */
    ranked?: string | null;
    /** The bulk bar's ⇔ Compare N: how many, while it is offered (UI-SPEC §13). */
    compareOffer?: number | null;
    oncompare?: () => void;
    /**
     * The Folders view's tree and place (`app/folders.svelte.ts`): drawn while the layout is
     * `folders`. `tiles` are the folders of the one the view is in (`tilesMore`: there are more).
     */
    folders?: {
      rows: readonly TreeRow[];
      here: FolderPlace;
      crumbs: readonly Crumb[];
      tiles: readonly FolderNode[];
      tilesMore: boolean;
      loading: boolean;
    } | null;
    /** Go to a folder (a tree item, a tile, a breadcrumb). */
    onfolder?: (place: FolderPlace) => void;
    ontogglefolder?: (key: string, open: boolean) => void;
    /** Read the next page of a level's folders, by the level's key. */
    onmorefolders?: (level: string) => void;
    /** Up one level (Backspace). */
    onup?: () => void;
    /** The current page of the result. */
    assets: readonly AssetSummary[];
    /** Assets in the whole result (the page may be a part of it). */
    count?: number;
    /** `count` is a lower bound — the engine stopped counting past it: drawn `N+`. */
    countAtLeast?: boolean;
    /** Assets with no constraint at all — the "N" of the bar's `n of N shown`. */
    total?: number;
    /** What the result is drawn from: "all libraries", or a library's name. */
    scope?: string;
    /** Libraries whose folder cannot be reached and whose band is not dismissed (UI-SPEC §11.1). */
    unavailableLibraries?: readonly UnavailableLibrary[];
    /** An unavailable library's Relink…: Settings → WATCHED SOURCES. */
    onrelinklibrary?: (id: number) => void;
    ondismissunavailable?: (id: number) => void;
    /** The grid's cards in view, as they change (`AssetGrid` `onviewport`): what appraisal reaches first (UI-SPEC §3). */
    onviewport?: (ids: number[] | null) => void;
    /** Unidentified assets in the library — the nudge. */
    unidentified?: number;
    nudgeDismissed?: boolean;
    view: LibraryView;
    /** The ⚑ content filter in effect. */
    filters?: LibraryFilters;
    /** The tags the ⚑ popover offers, in the order to offer them (most used first). */
    traitOptions?: readonly TraitCount[];
    /** What the shell constrains the result by — for the active-filter bar. */
    constraints?: Constraints;
    favoriteCount?: number;
    selection: Selection;
    project: ProjectRef | null;
    traits?: readonly TraitDef[];
    thresholds: SizeThresholds;
    /** The asset Quick Look is showing; null when it is closed. */
    quickLook?: number | null;
    /** What is playing, for Quick Look's transport. */
    playback?: Playback | null;
    /** The waveform of the sound Quick Look is showing. */
    peaks?: readonly number[] | null;
    /** Where Quick Look reads a model's mesh for the orbit viewport (null: the pre-render alone). */
    meshes?: MeshSource | null;
    /**
     * What Quick Look offers an asset whose file cannot be reached (UI-SPEC §11.1): the one-file
     * relink's flow (**Locate…**), **Relink library…** and **Copy path**. Null offers Copy path alone.
     */
    unreachable?: {
      locator: Locator | null;
      onrelinklibrary?: () => void;
      /** An asset whose pack's archive is gone: the pack's Retarget… (UI-SPEC §14, §15). */
      onretarget?: (pack: { id: number; name: string }) => void;
      /** The packs a retarget is under way for. */
      retargeting?: readonly number[];
      oncopypath?: (path: string) => void;
    } | null;
    /**
     * Where the result is paged: the page asked for (from 1), how many there are, and the page
     * size. `busy`: that page has not answered yet, and what is drawn is the answer before it —
     * the result says so (`aria-busy`) and the steps wait.
     */
    pager?: { page: number; pages: number; more?: boolean; perPage: number; busy?: boolean } | null;
    /**
     * A Library-family screen's own head (Favorites): drawn in place of the nudge, the toolbar
     * and the active-filter bar — such a screen has one fixed question, so nothing to filter by.
     */
    head?: Snippet;
    /** What such a screen says when it has nothing, in place of "Nothing matches". */
    nothing?: Snippet;
    /** The screen's id (`data-screen`) and its name, when it is not the Library itself. */
    screen?: string;
    label?: string;
    /** Whether cards offer their stage button (Identify's do not). */
    stageable?: boolean;
    /** The result has not answered yet (and there is no earlier page to keep showing). */
    loading?: boolean;
    /** Why the result could not be listed, in the app's words; null when it could. */
    failure?: string | null;
    /**
     * What the search box asked (`features/library/search.ts`): it decides what an empty result
     * says, and AI waiting for Enter or unable to run is said here instead of a result.
     */
    search?: SearchView;
    /** Ask AI for the text in the box — the escalation an empty Tags result offers (ADR-0029). */
    onaskai?: () => void;
    /** Open Settings, where the search models are installed. */
    onsettings?: () => void;
    onretry?: () => void;
    onpage?: (dir: 1 | -1) => void;
    onperpage?: (perPage: number) => void;
    onintent?: (intent: AssetIntent) => void;
    onview?: (patch: Partial<LibraryView>) => void;
    onfilterschange?: (next: LibraryFilters) => void;
    /** Remove one of the shell's constraints (a chip's ✕ in the active-filter bar). */
    onunconstrain?: (axis: ShellAxis) => void;
    /** Reset every constraint: the shell's, ⚑ and ★ (the bar's Clear all). */
    onclearfilters?: () => void;
    /** Quick Look stepped to another asset of the page, or closed (null). Opening is an intent. */
    onquicklook?: (id: number | null) => void;
    onseek?: (seconds: number) => void;
    onidentify?: () => void;
    ondismissnudge?: () => void;
    onpack?: (pack: PackageRef) => void;
    onsearchtag?: (value: string) => void;
  } = $props();

  const uid = $props.id();
  const filtersId = `${uid}-filters`;
  /** The empty block's parts, as the contract names them (`library+nomatch`, `library+ai+waiting`, `library+ai+nomodel`). */
  const EMPTY_PARTS = { markAttrs: { "data-anchor": "empty.mark" }, titleAttrs: { "data-anchor": "empty.title" }, lineAttrs: { "data-anchor": "empty.line" } } as const;

  // The context menu: which asset it was opened on (an id — never a copy of the asset) and where.
  let menuId = $state<number | null>(null);
  let menuAt = $state<{ event?: MouseEvent; anchor?: HTMLElement } | null>(null);
  // The ⚑ popover: open or not, and the button it hangs from.
  let filtersOpen = $state(false);
  let filtersAnchor = $state<HTMLElement>();

  const order = $derived(assets.map((a) => a.id));
  const resolve = (ids: readonly number[]) => assets.filter((a) => ids.includes(a.id));
  const menuTargets = $derived(menuId === null ? [] : resolve(selection.targets(menuId)));
  /** The pick set as assets, in the page's order: what the bulk bar acts on. */
  const picked = $derived(assets.filter((a) => selection.picks.has(a.id)));
  const active = $derived(activeFilters(constraints, filters, view.favoritesOnly, thresholds));
  /** The asset Quick Look shows — looked up on the page every time, never kept. */
  const peeked = $derived(quickLook === null ? null : (assets.find((a) => a.id === quickLook) ?? null));

  let grid = $state<{ focusCell(id: number): boolean; holds(node: Node | null): boolean }>();

  /**
   * "Open" is the selection's business; everything else is the owner's. Quick Look is both: the
   * asset looked at becomes the lead (UI-SPEC §14 "syncing selection"), and the owner — who also
   * hears the inspector ask for it — opens it.
   */
  function dispatch(intent: AssetIntent) {
    if (intent.action === "open") {
      selection.moveTo(intent.ids[0]);
      return;
    }
    if (intent.action === "quick-look") selection.moveTo(intent.ids[0]);
    onintent?.(intent);
  }

  /** ← → in Quick Look: the next asset of this page, in the order shown; the lead goes with it. */
  function stepQuickLook(dir: 1 | -1) {
    const next = stepId(order, quickLook, dir);
    if (next === null) return;
    selection.moveTo(next);
    onquicklook?.(next);
  }

  // Quick Look shows an asset of this page: if the page loses it, there is nothing to show.
  $effect(() => {
    if (quickLook !== null && !order.includes(quickLook)) untrack(() => onquicklook?.(null));
  });

  // When Quick Look closes the dialog hands focus back to what opened it. If that was in the grid
  // (or is gone), focus belongs on the cell of the asset last shown — stepping moved the lead
  // there, and focus follows the lead. Opened from elsewhere (the inspector), it stays there.
  let lastPeeked: number | null = null;
  $effect(() => {
    if (peeked) {
      lastPeeked = peeked.id;
      return;
    }
    if (lastPeeked === null) return;
    const last = lastPeeked;
    lastPeeked = null;
    const at = document.activeElement;
    if (at === null || at === document.body || grid?.holds(at)) grid?.focusCell(last);
  });

  /** A chip's ✕: each axis has one owner, and it is told. */
  /**
   * An arrow key stepped off the grid's page (UI-SPEC §2 *Pagination*): to the next or the
   * previous page, when the pager has one and is not already fetching — the owner steps it, the
   * grid moves the lead once it arrives.
   */
  /** The strip is drawn only past one page (designs 2 §21): a result one page holds has nothing to step. */
  const paged = $derived(!!pager && (pager.pages > 1 || !!pager.more || pager.page > 1));

  function crossPage(dir: 1 | -1): boolean {
    if (!pager || pager.busy || !onpage) return false;
    const there = dir === 1 ? pager.page < pager.pages || !!pager.more : pager.page > 1;
    if (there) onpage(dir);
    return there;
  }

  // ---- the Folders tree's fold (a narrow view: DESIGN-GUIDELINES §4 ladder; bug sweep 1, item 5) ----
  // Whether the tree is folded is the view's width, decided in CSS (a container query); whether
  // it is opened over the folder is this. Wide, the toggle is not drawn and this changes nothing.
  const treeId = `${uid}-tree`;
  let treeOpen = $state(false);
  let treePane = $state<HTMLElement>();
  let treeToggle = $state<HTMLElement>();

  async function toggleTree() {
    treeOpen = !treeOpen;
    if (!treeOpen) return;
    // Opened, the keyboard goes to the folder shown (else the tree's one tab stop).
    await tick();
    (treePane?.querySelector<HTMLElement>('[role="treeitem"][aria-selected="true"]') ?? treePane?.querySelector<HTMLElement>('[role="treeitem"][tabindex="0"]'))?.focus();
  }

  // Opened, it folds as a popover closes: Escape inside it (that Escape clears no selection), or a
  // press anywhere outside it and its toggle.
  $effect(() => {
    const pane = treePane;
    if (!treeOpen || !pane) return;
    const onkey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      treeOpen = false;
      treeToggle?.querySelector<HTMLElement>("button")?.focus();
    };
    const onpress = (event: PointerEvent) => {
      const at = event.target as Node;
      if (!pane.contains(at) && !treeToggle?.contains(at)) treeOpen = false;
    };
    pane.addEventListener("keydown", onkey);
    document.addEventListener("pointerdown", onpress, true);
    return () => {
      pane.removeEventListener("keydown", onkey);
      document.removeEventListener("pointerdown", onpress, true);
    };
  });

  function removeFilter(filter: ActiveFilter) {
    if (filter.axis === "trait") onfilterschange?.(toggleFilter(filters, "traits", filter.value!));
    else if (filter.axis === "tris") onfilterschange?.(toggleFilter(filters, "tris", filter.value as TriBucket));
    else if (filter.axis === "size") onfilterschange?.(toggleFilter(filters, "sizes", filter.value as Tier));
    else if (filter.axis === "failed") onfilterschange?.({ ...filters, failed: false });
    else if (filter.axis === "favorite") onview?.({ favoritesOnly: false });
    else if (isShellAxis(filter.axis)) onunconstrain?.(filter.axis);
  }

  // A selection follows the result: what is no longer shown is no longer selected.
  $effect(() => {
    const shown = order;
    untrack(() => selection.prune(shown));
  });

  $effect(() => {
    const unbindKeys = bindAssetKeys(
      keymap,
      {
        lead: () => assets.find((a) => a.id === selection.lead) ?? null,
        selection: () => resolve(selection.targets()),
        project: () => project,
      },
      dispatch,
    );
    const unbindEscape = keymap.bind("Escape", () => selection.clear());
    return () => {
      unbindKeys();
      unbindEscape();
    };
  });

  /** The Folders view is drawn: the third stop, with its tree. */
  const inFolders = $derived(view.layout === "folders" && folders !== null);
  /** At the top of the Folders view the tiles are the libraries, and no asset is listed. */
  const atTop = $derived(inFolders && folders?.here.libraryId === null);
  // Backspace is up one level in the Folders view (UI-SPEC §0.4); never in a text field.
  $effect(() => {
    if (!inFolders) return;
    return keymap.bind("Backspace", () => {
      onup?.();
      return true;
    });
  });
</script>

<section class="screen" aria-label={label} data-screen={screen}>
  {#if head}
    {@render head()}
  {:else}
  <UnavailableBanner libraries={unavailableLibraries} onrelink={onrelinklibrary} ondismiss={ondismissunavailable} />
  {#if !nudgeDismissed}
    <UnidentifiedBanner count={unidentified} {onidentify} ondismiss={ondismissnudge} />
  {/if}
  <LibraryToolbar
    label={ranked !== null ? rankedLabel(count, ranked) : `${count}${countAtLeast ? "+" : ""} ${count === 1 && !countAtLeast ? "asset" : "assets"} · ${scope}`}
    {view}
    {favoriteCount}
    filterCount={filterCount(filters)}
    {filtersOpen}
    {filtersId}
    sortUnavailable={search.kind === "ai" ? SORT_UNDER_AI : undefined}
    {onview}
    onfilters={(anchor) => {
      filtersAnchor = anchor;
      filtersOpen = !filtersOpen;
    }}
  />
  <ActiveFilterBar filters={active} shown={count} shownAtLeast={countAtLeast} {total} onremove={removeFilter} onclear={() => onclearfilters?.()} />
  {/if}
  <BulkBar targets={picked} {project} {stageable} onintent={dispatch} onclear={() => selection.picks.clear()} compare={compareOffer} {oncompare} />
  {#if inFolders && folders}
    {@const here = folders.here}
    <!-- What the folder holds is shown unless its folders say it all: no asset of its own, and nothing still on its way. -->
    {@const showResult = atTop ? folders.tiles.length === 0 && !folders.loading : folders.tiles.length === 0 || assets.length > 0 || loading || !!failure}
    <div class="folders" data-folders-view>
      <!-- In a narrow view the tree folds behind the toggle and opens over the folder (DESIGN-GUIDELINES §4 ladder). -->
      <nav class="tree-pane" class:open={treeOpen} id={treeId} aria-label="Library folders" bind:this={treePane} data-folder-tree-pane data-open={treeOpen} data-anchor={treeOpen ? "folders.overlay" : "folders.tree"}>
        <RailHeading text="FOLDERS" inset="tree" data-anchor={treeOpen ? "folders.overlay.heading" : "folders.tree.heading"} />
        <FolderTree
          anchored={treeOpen ? "overlay" : true}
          rows={folders.rows}
          current={placeKey(here)}
          onchoose={(place) => {
            treeOpen = false;
            onfolder?.(place);
          }}
          ontoggle={ontogglefolder}
          onmore={onmorefolders}
        />
      </nav>
      <div class="pane">
        <div class="body" aria-busy={pager?.busy ?? loading}>
          <div class="where" data-anchor="folders.crumbs">
            <span class="tree-toggle" bind:this={treeToggle}>
              <Button size="crumb" active={treeOpen} icon={treeOpen ? "folder-open" : "folder"} iconBox="10" aria-expanded={treeOpen} aria-controls={treeId} title="Show the folder tree" onclick={toggleTree} data-folder-tree-toggle data-anchor="folders.toggle">Folders</Button>
            </span>
            <div class="crumbs">
              <Breadcrumb
                aria-label="Folder path"
                data-folder-crumbs
                crumbs={folders.crumbs.map((c) => ({ label: c.label, value: c.place }))}
                current={folders.crumbs.findIndex((c) => samePlace(c.place, here))}
                hint={atTop ? undefined : "Backspace goes up a level"}
                anchors={{ first: "folders.crumb", here: "folders.crumb.here" }}
                onpick={(place) => onfolder?.(place)}
              />
            </div>
          </div>
          {#if folders.tiles.length > 0}
            <div class="tiles" role="group" aria-label={atTop ? "Libraries" : "Folders here"} data-folder-tiles>
              {#each folders.tiles as tile, i (placeKey(nodePlace(tile)))}
                <FolderTile
                  name={tile.name}
                  meta={tileMeta(tile)}
                  anchors={i === 0 ? { name: "folders.tile.name", meta: "folders.tile.meta" } : undefined}
                  onclick={() => onfolder?.(nodePlace(tile))}
                  data-folder-tile={tile.path || tile.name}
                  data-anchor={i === 0 ? "folders.tile" : undefined}
                />
              {/each}
              {#if folders.tilesMore}<Button onclick={() => onmorefolders?.(placeKey(here))}>More folders…</Button>{/if}
            </div>
          {/if}
          {#if showResult}{@render result()}{/if}
        </div>
        {#if pager && paged && !atTop}
          <Pager page={pager.page} pages={pager.pages} more={pager.more} perPage={pager.perPage} busy={pager.busy} onstep={onpage} {onperpage} />
        {/if}
      </div>
    </div>
  {:else}
    <div class="body" class:list={view.layout === "list" && assets.length > 0} aria-busy={pager?.busy ?? loading}>
      {@render result()}
    </div>
    {#if pager && paged}
      <Pager page={pager.page} pages={pager.pages} more={pager.more} perPage={pager.perPage} busy={pager.busy} onstep={onpage} {onperpage} />
    {/if}
  {/if}
</section>

{#snippet result()}
    {#if assets.length === 0 && failure}
      <!-- Not "nothing matches": nothing is known about what matches. -->
      <EmptyState icon="search" title="The library could not be listed" line={failure}>
        {#snippet action()}<Button onclick={() => onretry?.()}>Try again</Button>{/snippet}
      </EmptyState>
    {:else if search.kind === "ai-unavailable"}
      <!-- Not "nothing matches": with no model the engine would answer a name search as AI. -->
      <EmptyState icon="search-ai" title="AI search needs a model" line={search.why} data-search="ai-unavailable" data-anchor="empty" {...EMPTY_PARTS}>
        {#snippet action()}<Button size="state" onclick={() => onsettings?.()} data-anchor="empty.action">Open Settings</Button>{/snippet}
      </EmptyState>
    {:else if search.kind === "ai-waiting"}
      <!-- AI never runs on a keystroke: it waits to be asked. -->
      <EmptyState icon="search-ai" title="Press Enter to ask AI" line="AI search reads meaning, not names." data-search="ai-waiting" data-anchor="empty" {...EMPTY_PARTS}>
        {#snippet action()}<Button variant="arcane" size="state" onclick={() => onaskai?.()} data-anchor="empty.action">✦ Ask AI for »{search.text}«</Button>{/snippet}
      </EmptyState>
    {:else if assets.length === 0 && loading}
      <div class="waiting"><Spinner label="Loading the library" size="24" /></div>
    {:else if assets.length === 0 && nothing}
      {@render nothing()}
    {:else if assets.length === 0}
      <!-- One action, as drawn — the first that applies; what else can be done is on the row under it.
           A description is not a name: the engine that can answer it is offered first (ADR-0029). -->
      {@const offers = [search.kind === "tags" && search.text ? "ask" : null, active.length > 0 ? "clear" : null, unidentified > 0 ? "identify" : null].filter((o) => o !== null)}
      {#snippet offer(which: string, first: boolean)}
        {#if which === "ask"}
          <Button variant="arcane" size="state" onclick={() => onaskai?.()} data-anchor={first ? "empty.action" : undefined}>✦ Ask AI for »{search.text}«</Button>
        {:else if which === "clear"}
          <Button size="state" onclick={() => onclearfilters?.()} data-anchor={first ? "empty.action" : undefined}>Clear all filters</Button>
        {:else}
          <Button size="state" onclick={() => onidentify?.()} data-anchor={first ? "empty.action" : undefined}>Open Identify mode</Button>
        {/if}
      {/snippet}
      {#snippet firstOffer()}{@render offer(offers[0], true)}{/snippet}
      {#snippet otherOffers()}{#each offers.slice(1) as which (which)}{@render offer(which, false)}{/each}{/snippet}
      <EmptyState
        icon={search.kind === "ai" ? "search-ai" : "search"}
        title={search.kind === "ai" ? "Nothing close in your hoard" : "Nothing matches"}
        line={stillUnidentified(unidentified) ?? "Try a broader term or clear a filter."}
        action={offers.length > 0 ? firstOffer : undefined}
        more={offers.length > 1 ? otherOffers : undefined}
        data-search={search.kind}
        data-anchor="empty"
        {...EMPTY_PARTS}
      />
    {:else}
      <AssetGrid
        bind:this={grid}
        {assets}
        {selection}
        {project}
        {traits}
        {thresholds}
        size={view.size}
        layout={view.layout === "list" ? "list" : "grid"}
        {stageable}
        {matches}
        matchesRelative={ranked !== null}
        anchored
        onintent={dispatch}
        onmenu={(asset: AssetSummary, at) => {
          menuId = asset.id;
          menuAt = at;
        }}
        {onpack}
        ontag={onsearchtag}
        onedge={crossPage}
        {onviewport}
      />
    {/if}
{/snippet}

<AssetContextMenu bind:at={menuAt} targets={menuTargets} {project} without={stageable ? [] : ["stage"]} onintent={dispatch} />

<QuickLook
  asset={peeked}
  {project}
  {traits}
  {playback}
  {peaks}
  {meshes}
  locator={unreachable?.locator ?? null}
  onrelinklibrary={unreachable?.onrelinklibrary}
  onretarget={unreachable?.onretarget}
  retargeting={unreachable?.retargeting ?? []}
  oncopypath={unreachable?.oncopypath}
  onintent={dispatch} onstep={stepQuickLook} {onseek} onclose={() => onquicklook?.(null)} />

<Popover bind:open={filtersOpen} anchor={filtersAnchor} id={filtersId} label="Filter library" data-anchor="filters">
  <FilterPanel {filters} traits={traitOptions} {thresholds} anchored onchange={(next) => onfilterschange?.(next)} />
</Popover>

<style>
  /* Placement only. */
  .screen {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-16);
  }

  /* The Folders view: the tree, then the folder it is in (the pager under that, not the tree). */
  .folders {
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
    container: folders / inline-size;
  }

  .tree-pane {
    flex: none;
    width: var(--folder-tree-w);
    overflow-y: auto;
    padding: var(--space-10) var(--space-8);
    border-right: 1px solid var(--ls-border);
  }

  .where {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    margin-bottom: var(--space-12);
  }

  /* Wide, the tree is always there and the toggle is not drawn. */
  .tree-toggle {
    display: none;
  }

  /* Narrow (DESIGN-GUIDELINES §4 ladder: the view under 900 px of its own width), the tree folds
     behind the toggle — the folder keeps the width — and opens over the folder's left edge. */
  @container folders (width < 900px) {
    .tree-toggle {
      display: contents;
    }

    .tree-pane {
      display: none;
    }

    .tree-pane.open {
      display: block;
      position: absolute;
      top: 0;
      bottom: 0;
      left: 0;
      z-index: var(--z-popover);
      background: var(--ls-surface-raised);
      border-right-color: var(--ls-border-strong);
      box-shadow: var(--shadow-8-24-a45);
    }

    /* On the raised fill the folder shown takes the overlay's; the keyboard is on it as it opens
       (the inset ring: the pane scrolls, and clips what is outside a row). */
    .tree-pane.open :global(.tree-row.current) {
      background: var(--ls-overlay);
    }

    .tree-pane.open :global([role="treeitem"]:focus) {
      box-shadow: var(--ring-inset-focus) !important;
    }
  }

  .pane {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .crumbs {
    flex: 1;
    min-width: 0;
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--folder-tile-min), 1fr));
    gap: var(--space-12);
    margin-bottom: var(--space-16);
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }

  /* The list sits a little closer to the toolbar than the grid does. */
  .list {
    padding: var(--space-12) var(--space-16);
  }
</style>
