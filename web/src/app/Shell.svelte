<script lang="ts">
  import type { Snippet } from "svelte";
  import Sidebar from "../features/sidebar/Sidebar.svelte";
  import TopBar from "../features/topbar/TopBar.svelte";
  import { ResizeHandle } from "../ui";
  import { clampInspectorWidth, INSPECTOR_WIDTH, maxInspectorWidth } from "./inspectorWidth";
  import type { ShellData, ShellEvents } from "./shell";

  /**
   * The application frame: one CSS grid — the top bar across, then rail | main | inspector
   * (spec §9.1; FEATURES §0.1). Grid placement only; the panes are size containers their contents
   * adapt to. Below a 1280 px window the inspector overlays the main pane instead of pushing it
   * (ADR-0009); below the 900 × 600 floor the frame stops shrinking and the page scrolls.
   * Data comes in as props (`ShellData`); intents go out as callbacks — nothing here fetches.
   *
   * **The inspector's column** (UI-SPEC §13) holds whatever `inspector` renders. Collapsed
   * (`inspectorOpen` false) that is its 26 px edge tab, and the column is as wide as the tab — at
   * every window width, so opening the panel below 1280 px covers the grid without moving it.
   * Open, the column is the panel's width: 300 px by default, dragged by its left edge between 260
   * and 520 px (never leaving the grid less than one card column of `gridSize`). The width the
   * person chose is a view preference: the owner hands it in (`inspectorWidth`) and is told when a
   * resize changes it (`oninspectorwidth`) — in the app the engine keeps it, because the window's
   * origin, and so its browser storage, is new on every launch (`state/prefs.svelte.ts`).
   * `inspectorMin` is a floor the column's content sets while it is shown — Compare's 460 px for two
   * picks, 120 px more per pick past two (UI-SPEC §13) — not a width the person chose: the
   * preference is drawn when it is wider, and is what returns when the floor goes.
   */
  let {
    data,
    density = "compact",
    gridSize = "compact",
    children,
    inspector,
    inspectorOpen = false,
    inspectorWidth = INSPECTOR_WIDTH.default,
    inspectorMin = 0,
    oninspectorwidth,
    notice,
    dock,
    projectOpen = false,
    ...events
  }: ShellEvents & {
    data: ShellData;
    density?: "compact" | "cozy" | "large";
    /** The card size the main pane's grid is drawn at: what "one card column" means when resizing. */
    gridSize?: "compact" | "cozy" | "large";
    children: Snippet;
    /** The inspector's column: the open panel, or its edge tab. Absent on screens without one. */
    inspector?: Snippet;
    /** Whether `inspector` is the open panel (resizable) rather than the collapsed tab. */
    inspectorOpen?: boolean;
    /** The width the person last chose for the open panel (260–520 px). */
    inspectorWidth?: number;
    /** The least the open column is drawn at while its content needs it (Compare). */
    inspectorMin?: number;
    /** A resize settled on a new width. */
    oninspectorwidth?: (width: number) => void;
    /** A standing line across the top of the main pane (the engine's config notices). */
    notice?: Snippet;
    /** What floats over the main pane's bottom-left corner (the jobs tray). */
    dock?: Snippet;
    /** Whether the project switcher is showing (the chip says so). */
    projectOpen?: boolean;
  } = $props();

  let frame = $state<HTMLElement>();
  let side = $state<HTMLElement>();
  /** A resize made here, until the owner's own value catches up with it. */
  let resizedTo = $state<number | null>(null);
  /** The width the person chose; what is drawn is this, clamped to the room there is now. */
  const wanted = $derived(resizedTo ?? inspectorWidth);
  /** Bumped when the window resizes, so the clamp is taken again. */
  let resized = $state(0);

  /** [the room the grid and the panel share, the least the grid keeps] — from layout and tokens. */
  function room(): [number, number] {
    if (!frame || !side) return [Infinity, 0];
    const px = (name: string) => parseFloat(getComputedStyle(frame!).getPropertyValue(name)) || 0;
    const shared = frame.clientWidth - side.offsetWidth;
    // Where nothing is laid out (jsdom) no room is known, and none limits the width.
    return [shared > 0 ? shared : Infinity, px(`--card-min-${gridSize}`) + 2 * px("--space-16")];
  }

  const limits = $derived.by(() => {
    void resized;
    return room();
  });
  const width = $derived(Math.max(inspectorMin, clampInspectorWidth(wanted, ...limits)));

  function resize(next: number) {
    resizedTo = clampInspectorWidth(next, ...room());
    oninspectorwidth?.(resizedTo);
  }

  $effect(() => {
    const onResize = () => resized++;
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  });
</script>

<div class="shell" class:has-inspector={!!inspector} data-density={density} bind:this={frame}>
  <div class="top">
    <TopBar
      mode={data.mode}
      query={data.query}
      sieving={data.sieving}
      category={data.category}
      health={data.health}
      project={data.project}
      device={data.device}
      {projectOpen}
      onmode={events.onmode}
      onquery={events.onquery}
      onsubmit={events.onsubmit}
      oncategory={events.oncategory}
      onproject={events.onproject}
    />
  </div>
  <div class="side" bind:this={side}>
    <Sidebar
      route={data.route}
      badges={data.badges}
      status={data.status}
      libraries={data.libraries}
      onnavigate={events.onnavigate}
      onstatus={events.onstatus}
      onlibrary={events.onlibrary}
      onaddsource={events.onaddsource}
    />
  </div>
  <main class="main" id="main">
    {#if notice}{@render notice()}{/if}
    {@render children()}
    {#if dock}<div class="dock">{@render dock()}</div>{/if}
  </main>
  {#if inspector}
    <div class="inspector" class:open={inspectorOpen} style:--inspector-open-w={inspectorOpen ? `${width}px` : undefined}>
      {#if inspectorOpen}
        <ResizeHandle
          label="Inspector width"
          value={width}
          min={Math.max(INSPECTOR_WIDTH.min, inspectorMin)}
          max={Math.max(inspectorMin, maxInspectorWidth(...limits))}
          step={INSPECTOR_WIDTH.step}
          onresize={resize}
          onreset={() => resize(INSPECTOR_WIDTH.default)}
        />
      {/if}
      {@render inspector()}
    </div>
  {/if}
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    grid-template-rows: auto minmax(0, 1fr);
    grid-template-areas:
      "top top top"
      "side main inspector";
    height: 100vh;
    min-width: var(--window-min-w);
    min-height: var(--window-min-h);
  }

  .top {
    grid-area: top;
    min-width: 0;
  }

  .side {
    grid-area: side;
    display: flex;
    min-height: 0;
  }

  .main {
    grid-area: main;
    position: relative;
    container: main / size;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  /* Over the main pane's bottom-left corner, clear of the staging tray in the window's other. */
  .dock {
    position: absolute;
    left: var(--space-16);
    bottom: var(--space-16);
    z-index: var(--z-tray);
  }

  /* Collapsed, the column is as wide as the edge tab in it. */
  .inspector {
    grid-area: inspector;
    position: relative;
    min-height: 0;
  }

  .inspector.open {
    container: inspector / size;
    /* The panel's width (300 px unless resized) plus its hairline: the prototype's box is 301 px. */
    width: calc(var(--inspector-open-w, var(--inspector-w)) + 1px);
  }

  /* ADR-0009: below 1280 px the inspector overlays the grid rather than pushing it. The column
     keeps the edge tab's width whether the panel is open or not, so opening it moves nothing. */
  @media (max-width: 1279.98px) {
    .has-inspector {
      grid-template-columns: auto minmax(0, 1fr) var(--inspector-tab-w);
    }

    .inspector.open {
      grid-column: 2 / -1;
      justify-self: end;
      z-index: var(--z-raised);
    }
  }
</style>
