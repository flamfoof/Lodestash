<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { Selection } from "../../state/selection.svelte";
  import { intentFor, type AssetActionId, type AssetIntent } from "./actions";
  import { RowFrame } from "../../ui";
  import AssetCard from "./AssetCard.svelte";
  import AssetRow from "./AssetRow.svelte";
  import { columnsFor, leavesPage, listWindow, moveIndex } from "./grid";
  import type { AssetSummary, PackageRef, ProjectRef, SizeThresholds, TraitDef } from "./model";
  import { userStatus } from "./present";

  /**
   * The asset grid (UI-SPEC §2.5, DESIGN-GUIDELINES §9): one page of cards in an ARIA grid —
   * `grid` → `row` → `gridcell` (the card).
   *
   * **The cards never change parent.** There is one `row` element in the DOM (`display: contents`)
   * and every card states its own place with `aria-rowindex` / `aria-colindex`, as a virtualised
   * grid does. A DOM row per drawn row would re-parent cards whenever the column count changes —
   * and it changes when the inspector opens, which a single arrow key does: the focused card would
   * be destroyed under the keyboard, and every card's state with it. The cost: assistive technology
   * that ignores a cell's own indices hears one long row.
   *
   * **One tab stop.** Exactly one card has `tabindex="0"` — the lead, else the card focus was last
   * on, else the first — and every control inside every card has `tabindex="-1"`. Tab enters the
   * grid at that card and leaves it again; it never walks the cards.
   *
   * **Keys, with focus on a card:** ← → ↑ ↓ Home End move the lead, and focus follows it (Shift
   * extends the pick set instead); Enter opens the card; Space quick-looks it; Ctrl/Cmd-A picks the
   * page; the Menu key or Shift+F10 opens the context menu at the card. F and Delete are global
   * keys (`bindAssetKeys`) and act on the selection.
   *
   * **A card's own buttons — the one pattern** (the APG grid's "cell that contains widgets"):
   * `F2` moves focus from the card to its first control; inside, ← → (and ↑ ↓) move among that
   * card's controls and Home/End jump to its ends; `Escape` or `F2` returns to the card. The
   * controls never become tab stops, so Tab from inside still leaves the grid. Every control's
   * action is also a key or a context-menu item, so F2 is a convenience, not the only road.
   *
   * **Columns** are counted once per resize, from the grid's width, the card's minimum width for
   * this `size` and the gap (`columnsFor`) — the arithmetic the browser's `auto-fill` does — and
   * the count is what the layout uses, so the keyboard's rows cannot differ from the drawn ones.
   * The two lengths are read from the grid's own style when the size changes, never per key press.
   * `columns` fixes the count (tests, where nothing is laid out).
   *
   * **Two layouts, one model.** `layout="list"` draws each asset as a row (`AssetRow`) in a single
   * column instead of a card. Nothing else changes: the same `grid` → `row` → `gridcell`, the same
   * selection, the one tab stop, every key above (← → then step by one, as ↑ ↓ do), F2 into a
   * row's buttons, and the focus hand-over — it is this code, not a copy of it.
   *
   * **The list is virtualised; the grid is not.** A grid draws one page of cards (UI-SPEC §2
   * pagination bounds it, and only that page decodes thumbnails). The list draws only the rows in
   * view of its scroller (`listWindow`, `OVERSCAN` rows either side), each at its own place
   * (`top = index × row height`) in a track as tall as every row — so the scrollbar is the whole
   * page's — plus the tab stop and the row focus is on, wherever they are, so the keyboard never
   * loses its place: an arrow moves the lead, the lead's row is drawn, and focus moving to it
   * scrolls it into view. Every row still states `aria-rowindex` and the grid `aria-rowcount`, so
   * assistive technology hears the page's real length. The row height is measured from the first
   * row drawn (the `--list-row-h` 38 px until then).
   */
  let {
    assets,
    selection,
    project,
    traits = [],
    thresholds,
    size = "cozy",
    layout = "grid",
    columns,
    label = "Assets",
    anchored = false,
    stageable = true,
    matches = null,
    matchesRelative = false,
    onintent,
    onmenu,
    onpack,
    ontag,
    onedge,
    onviewport,
  }: {
    assets: readonly AssetSummary[];
    selection: Selection;
    project: ProjectRef | null;
    traits?: readonly TraitDef[];
    thresholds: SizeThresholds;
    size?: "compact" | "cozy" | "large";
    /** Cards in a grid, or rows in one column. */
    layout?: "grid" | "list";
    columns?: number;
    label?: string;
    /** Mark the grid (or the list) and its first cells for the contract gate. */
    anchored?: boolean;
    /** Whether cards offer their stage button. */
    stageable?: boolean;
    /** A ranking's score per asset id (0–1): each card's match chip (Find similar, an AI result). */
    matches?: ReadonlyMap<number, number> | null;
    /** `matches` are an AI result's shares of its best (ADR-0037), said so on each chip. */
    matchesRelative?: boolean;
    onintent?: (intent: AssetIntent) => void;
    /** Open the context menu for `asset`: at the pointer (`event`) or at the card (`anchor`). */
    onmenu?: (asset: AssetSummary, at: { event?: MouseEvent; anchor?: HTMLElement }) => void;
    onpack?: (pack: PackageRef) => void;
    ontag?: (value: string) => void;
    /**
     * An arrow key left the page at its edge (`leavesPage`): show the next (`1`) or previous
     * (`-1`) page, answering whether there is one. When it answers true, the page's arrival takes
     * the lead and focus to its first card (`1`) or its last (`-1`); false, the key does what it
     * does inside the page.
     */
    onedge?: (dir: 1 | -1) => boolean;
    /**
     * The cells in view of the grid's scroller, in drawn order — told when the page changes, on
     * every scroll and resize (UI-SPEC §3: appraisal follows the screen). `null`: nothing is laid
     * out to measure (the caller then counts the whole page as on screen).
     */
    onviewport?: (ids: number[] | null) => void;
  } = $props();

  let grid = $state<HTMLElement>();
  let measured = $state<number | null>(null);
  /** The card focus was last on — the tab stop when nothing is selected. */
  let cursor = $state<number | null>(null);
  /** The card whose controls the keyboard is moving among (after F2). */
  let interacting = $state<number | null>(null);

  const order = $derived(assets.map((a) => a.id));
  const list = $derived(layout === "list");
  /** A list is one column; a grid's count is given, or measured. */
  const fixed = $derived(list ? 1 : columns);
  const cols = $derived(fixed ?? measured ?? undefined);
  /**
   * The first Unidentified asset after the first two rows: the gate marks one unknown name in the
   * list, and the first two rows carry marks of their own (`first`, `alt`) — a row has one.
   */
  /** The first asset whose file cannot be reached: its plate is the one the contract measures. */
  const firstUnreachable = $derived(assets.find((a) => a.unreachable)?.id);
  const firstUnknown = $derived(assets.slice(2).find((a) => userStatus(a.status) === "unidentified")?.id);
  /** Until the width is measured the grid is one row as far as it can tell. */
  const perRow = $derived(cols ?? Math.max(1, assets.length));
  const tabStop = $derived.by(() => {
    if (selection.lead !== null && order.includes(selection.lead)) return selection.lead;
    if (cursor !== null && order.includes(cursor)) return cursor;
    return order[0] ?? null;
  });

  $effect(() => {
    void size; // the minimum width depends on it: measure again when it changes
    if (fixed !== undefined || !grid || typeof ResizeObserver === "undefined") return;
    const el = grid;
    const style = getComputedStyle(el);
    const min = parseFloat(style.getPropertyValue("--grid-min"));
    const gap = parseFloat(style.columnGap) || 0;
    const observer = new ResizeObserver(([entry]) => {
      measured = columnsFor(entry.contentRect.width, min, gap);
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  // ---- the list's window (virtualisation) ----

  /** A list row's height in px: `--list-row-h` until a drawn row is measured. */
  let rowHeight = $state(38);
  /** The part of the track in view of the scroller: how far down it starts, and how tall it is. */
  let view = $state({ top: 0, height: 0 });
  const span = $derived(list ? listWindow(view.top, view.height, rowHeight, assets.length) : [0, assets.length]);
  /** The rows drawn: the window, and the tab stop and the row focus is on, wherever they are. */
  const drawn = $derived.by(() => {
    if (!list) return assets.map((asset, i) => ({ asset, i }));
    const [start, end] = span;
    const rows = assets.slice(start, end).map((asset, k) => ({ asset, i: start + k }));
    for (const id of new Set([tabStop, cursor])) {
      const i = id === null ? -1 : order.indexOf(id);
      if (i >= 0 && (i < start || i >= end)) rows.push({ asset: assets[i], i });
    }
    return rows.sort((a, b) => a.i - b.i);
  });

  /** The nearest ancestor that scrolls the list. */
  function scrollerOf(el: HTMLElement): HTMLElement | null {
    for (let at = el.parentElement; at; at = at.parentElement) {
      const y = getComputedStyle(at).overflowY;
      if (y === "auto" || y === "scroll") return at;
    }
    return null;
  }

  $effect(() => {
    if (!list || !grid) return;
    const el = grid;
    const scroller = scrollerOf(el);
    const measure = () => {
      const height = scroller ? scroller.clientHeight : window.innerHeight;
      const top = scroller ? scroller.scrollTop - (el.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop) : -el.getBoundingClientRect().top;
      if (top !== view.top || height !== view.height) view = { top, height };
      const row = el.querySelector<HTMLElement>('[role="gridcell"]');
      if (row && row.offsetHeight > 0 && row.offsetHeight !== rowHeight) rowHeight = row.offsetHeight;
    };
    untrack(measure);
    const target: HTMLElement | Window = scroller ?? window;
    target.addEventListener("scroll", measure, { passive: true });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    if (scroller) observer?.observe(scroller);
    return () => {
      target.removeEventListener("scroll", measure);
      observer?.disconnect();
    };
  });

  // ---- what is on screen (UI-SPEC §3) ----

  $effect(() => {
    void order; // a new page is a new screen
    if (!onviewport || !grid) return;
    const el = grid;
    const tell = onviewport;
    const scroller = scrollerOf(el);
    const measure = () => {
      const box = scroller ? scroller.getBoundingClientRect() : { top: 0, bottom: window.innerHeight };
      if (box.bottom - box.top <= 0) return tell(null);
      const ids: number[] = [];
      let laidOut = false;
      for (const cell of el.querySelectorAll<HTMLElement>('[role="gridcell"][data-id]')) {
        const r = cell.getBoundingClientRect();
        if (r.height <= 0) continue;
        laidOut = true;
        if (r.bottom > box.top && r.top < box.bottom) ids.push(Number(cell.dataset.id));
      }
      tell(laidOut ? ids : null);
    };
    untrack(measure);
    const target: HTMLElement | Window = scroller ?? window;
    target.addEventListener("scroll", measure, { passive: true });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    if (scroller) observer?.observe(scroller);
    return () => {
      target.removeEventListener("scroll", measure);
      observer?.disconnect();
    };
  });

  /** Focus `id`'s cell, drawing it first if the list's window does not hold it. */
  function focusId(id: number) {
    const cell = cellOf(id);
    if (cell) return cell.focus();
    cursor = id;
    void tick().then(() => cellOf(id)?.focus());
  }

  // A card that had focus can leave the page (trashed, filtered out, another page). Focus must not
  // fall to the document: it goes to the card now in that place, so the keyboard carries on there.
  let hadFocus = false;
  let lastOrder: readonly number[] = [];
  let lostAt = -1;
  /** An arrow key that left the page, waiting for the page it asked for (`onedge`). */
  let crossing: { dir: 1 | -1; from: readonly number[] } | null = null;
  const sameIds = (a: readonly number[], b: readonly number[]) => a.length === b.length && a.every((id, i) => id === b[i]);
  $effect.pre(() => {
    void order;
    hadFocus = !!grid && grid.contains(document.activeElement);
    // Read where focus was without depending on it: only the page changing re-runs this.
    const at = untrack(() => cursor);
    lostAt = hadFocus && at !== null ? lastOrder.indexOf(at) : -1;
  });
  $effect(() => {
    const shown = order;
    // An arrow key stepped off the page: the page that arrives — another set of ids, not the same
    // page drawn again — gives the lead and focus its first card (→ ↓) or its last (← ↑).
    if (crossing && shown.length > 0 && !sameIds(shown, crossing.from)) {
      const next = crossing.dir === 1 ? shown[0] : shown[shown.length - 1];
      crossing = null;
      untrack(() => selection.moveTo(next));
      focusId(next);
      hadFocus = false;
      lastOrder = shown;
      return;
    }
    if (hadFocus && grid && !grid.contains(document.activeElement) && shown.length > 0) {
      // Only the page changing is a reason to move focus: nothing else is read reactively here.
      const next = lostAt >= 0 ? shown[Math.min(lostAt, shown.length - 1)] : untrack(() => tabStop);
      if (next !== null) focusId(next);
    }
    hadFocus = false;
    lastOrder = shown;
  });

  const cellOf = (id: number) => grid?.querySelector<HTMLElement>(`[role="gridcell"][data-id="${id}"]`) ?? null;
  const controlsOf = (cell: HTMLElement) => [...cell.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled), a[href]")];

  /**
   * Put keyboard focus on `id`'s cell — for an overlay handing focus back to the asset it was
   * showing. False when that asset is not on the page.
   */
  export function focusCell(id: number): boolean {
    if (!order.includes(id)) return false;
    focusId(id);
    return true;
  }

  /** Is `node` this grid, or inside it? */
  export function holds(node: Node | null): boolean {
    return !!grid && !!node && grid.contains(node);
  }

  function emit(id: AssetActionId, asset: AssetSummary) {
    const intent = intentFor(id, { targets: [asset], project });
    if (intent) onintent?.(intent);
  }

  function open(asset: AssetSummary, event: MouseEvent) {
    crossing = null; // a click says where the lead goes, whatever page is on its way
    if (event.shiftKey) selection.extendTo(asset.id, order);
    else if (event.ctrlKey || event.metaKey) selection.toggle(asset.id);
    else selection.open(asset.id);
    // The click landed on the card's name; focus belongs on the card, where the arrows work.
    cellOf(asset.id)?.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement;
    const cell = target.closest<HTMLElement>('[role="gridcell"]');
    if (!cell || !grid?.contains(cell)) return;
    const id = Number(cell.dataset.id);
    const index = order.indexOf(id);
    if (index < 0) return;
    const inside = target !== cell;
    const done = () => {
      event.preventDefault();
      event.stopPropagation();
    };

    // Among a card's own controls (after F2).
    if (inside && interacting === id) {
      if (event.key === "Escape" || event.key === "F2") {
        interacting = null;
        cell.focus();
        done();
        return;
      }
      // The controls are a list: all four arrows step through it.
      const controls = controlsOf(cell);
      const to = moveIndex(controls.indexOf(target), event.key, 1, controls.length);
      if (to !== null) {
        controls[to].focus();
        done();
      }
      return;
    }

    if (event.key === "F2") {
      const first = controlsOf(cell)[0];
      if (first) {
        interacting = id;
        first.focus();
      }
      done();
      return;
    }

    // Past the page's edge the selection follows onto the next or previous page, when there is one
    // (UI-SPEC §2 *Pagination*); the page that arrives takes the lead and focus (the effect above).
    // Shift extends the pick set, which stays on its page.
    const edge = event.altKey || event.shiftKey ? null : leavesPage(index, event.key, cols ?? 1, order.length);
    if (edge !== null && onedge?.(edge)) {
      crossing = { dir: edge, from: order };
      done();
      return;
    }

    const to = event.altKey ? null : moveIndex(index, event.key, cols ?? 1, order.length);
    if (to !== null) {
      const next = order[to];
      if (event.shiftKey) selection.extendTo(next, order);
      else selection.moveTo(next);
      focusId(next);
      done();
      return;
    }

    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
      selection.pickAll(order);
      done();
      return;
    }

    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      onmenu?.(assets[index], { anchor: cell });
      done();
      return;
    }

    // Enter and Space belong to a focused button; on the card itself they open and quick-look it.
    if (inside) return;
    if (event.key === "Enter") {
      selection.moveTo(id);
      done();
    } else if (event.key === " ") {
      emit("quick-look", assets[index]);
      done();
    }
  }

  function onfocusin(event: FocusEvent) {
    const cell = (event.target as HTMLElement).closest<HTMLElement>('[role="gridcell"]');
    if (!cell) return;
    const id = Number(cell.dataset.id);
    cursor = id;
    if (interacting !== null && interacting !== id) interacting = null;
  }

  function onfocusout(event: FocusEvent) {
    const next = event.relatedTarget as Node | null;
    if (!next || !grid?.contains(next)) interacting = null;
  }
</script>

{#snippet cells()}
  {#each drawn as { asset, i } (asset.id)}
    {#if list}
      <!-- A row's place on the track is its own: the rows not drawn leave their space. -->
      <AssetRow
        {asset}
        top={i * rowHeight}
        row={i + 1}
        col={1}
        alt={i % 2 === 1}
        selected={selection.lead === asset.id}
        picked={selection.picks.has(asset.id)}
        picking={selection.picking}
        tabStop={tabStop === asset.id}
        {thresholds}
        match={matches?.get(asset.id)}
        matchRelative={matchesRelative}
        anchors={!anchored ? undefined : i === 0 ? "first" : i === 1 ? "alt" : asset.id === firstUnknown ? "unknown" : undefined}
        onopen={(event) => open(asset, event)}
        onpick={() => selection.toggle(asset.id)}
        onaction={(id) => emit(id, asset)}
        onmenu={(event) => onmenu?.(asset, { event })}
        {onpack}
      />
    {:else}
      <AssetCard
        {asset}
        row={Math.floor(i / perRow) + 1}
        col={(i % perRow) + 1}
        selected={selection.lead === asset.id}
        picked={selection.picks.has(asset.id)}
        picking={selection.picking}
        tabStop={tabStop === asset.id}
        {project}
        {traits}
        {thresholds}
        anchored={anchored && i === 0}
        anchorMissing={anchored && asset.id === firstUnreachable}
        {stageable}
        match={matches?.get(asset.id)}
        matchRelative={matchesRelative}
        onopen={(event) => open(asset, event)}
        onpick={() => selection.toggle(asset.id)}
        onaction={(id) => emit(id, asset)}
        onmenu={(event) => onmenu?.(asset, { event })}
        {onpack}
        {ontag}
      />
    {/if}
  {/each}
{/snippet}

<div
  class={list ? "list" : "grid"}
  role="grid"
  tabindex={-1}
  aria-label={label}
  aria-multiselectable="true"
  aria-rowcount={Math.ceil(assets.length / perRow)}
  aria-colcount={cols}
  data-layout={layout}
  data-size={list ? undefined : size}
  data-anchor={anchored && !list ? "library.grid" : undefined}
  style:--cols={list ? undefined : cols}
  bind:this={grid}
  {onkeydown}
  {onfocusin}
  {onfocusout}
>
  {#if list}
    <!-- The frame is the track: every row tall inside its hairline, each drawn row at its place. -->
    <RowFrame role="row" data-anchor={anchored ? "list" : undefined} style="position: relative; box-sizing: content-box; height: {assets.length * rowHeight}px" data-rows-drawn={drawn.length}>
      {@render cells()}
    </RowFrame>
  {:else}
    <div class="row" role="row">{@render cells()}</div>
  {/if}
</div>

<style>
  /* Layout only. Until the width is measured the browser's own auto-fill decides the columns. */
  .grid {
    display: grid;
    grid-template-columns: repeat(var(--cols, auto-fill), minmax(var(--grid-min), 1fr));
    gap: var(--space-12);
  }

  .grid[data-size="compact"] {
    --grid-min: var(--card-min-compact);
  }

  .grid[data-size="cozy"] {
    --grid-min: var(--card-min-cozy);
  }

  .grid[data-size="large"] {
    --grid-min: var(--card-min-large);
  }

  /* The row exists for assistive technology; its cards are the grid's items. */
  .row {
    display: contents;
  }
</style>
