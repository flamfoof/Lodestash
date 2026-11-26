<script lang="ts" module>
  /** A node as the canvas draws it: where it is (graph units, 0,0 the centre), how big, what it says. */
  export interface GraphViewNode {
    x: number;
    y: number;
    vx: number;
    vy: number;
    r: number;
    label: string;
    /** Its full name, for the tooltip and the live line. */
    name: string;
    count: number;
    pinned: boolean;
    /** A `tag` (the default) is gold, glowing and labelled; an `asset` a small dot in `tone`, labelled while hovered or walked to. */
    kind?: "tag" | "asset";
    /** An asset node's colour: a token's name (`--ls-type-model`). */
    tone?: string;
    /** What the hidden option says (default: `name · N assets`). */
    option?: string;
  }

  export interface GraphViewEdge {
    a: GraphViewNode;
    b: GraphViewNode;
    /** A dependency link: dashed, in arcane (the prototype's model → texture link). */
    dashed?: boolean;
  }

  /** One entry of the legend: a gold tag, a dot in a token's colour, a slate line or a dashed arcane one. */
  export interface GraphLegendItem {
    label: string;
    mark: "tag" | "dot" | "line" | "dashed";
    tone?: string;
  }

  const TAG_LEGEND: GraphLegendItem[] = [
    { label: "tag", mark: "tag" },
    { label: "tags on one asset", mark: "line" },
  ];
</script>

<script lang="ts">
  /**
   * A full-bleed force-directed canvas (UI-SPEC §8.2; the prototype's Tag Graph): gold tag nodes,
   * glowing and labelled under, sized by `r`; small asset nodes in their `tone`, labelled above while
   * hovered or walked to; slate edges, and dashed arcane ones for a dependency (`dashed`). Scroll zooms (`zoom`,
   * 0.4×–3×; the widget top-right: − · % · + · ⟲); a node dragged is held where it is put while
   * the simulation (`tick`) settles the rest; a node clicked without moving is `onpick`. The
   * legend sits bottom-left, `footnote` (amber) bottom-right.
   *
   * Keyboard: the canvas is one tab stop; ← → (and ↑ ↓) walk the nodes in the order given, Enter
   * picks the one walked to (a tag searches, an asset opens — the caller's `onpick`), + − 0 zoom. The node walked to is ringed; the stage is a listbox whose
   * (visually hidden) options name every node, the one walked to its active descendant.
   *
   * Colours are the tokens', read from the canvas's own computed style: nothing is drawn in a
   * literal colour. `tick` answers the motion left; the loop stops when it is negligible and
   * starts again when a node is moved or the nodes change. Edges are stroked in one path per style,
   * so a graph of hundreds of assets and thousands of edges is a handful of canvas calls a frame.
   */
  let {
    nodes,
    edges,
    tick,
    zoom = $bindable(1),
    label,
    footnote = null,
    drawn = null,
    keys = "arrow keys walk the tags, then the assets · Enter opens · + − 0 zoom",
    legend = TAG_LEGEND,
    hint = "scroll to zoom · drag to untangle · click a tag to search",
    zoomLabel,
    clamp,
    steps,
    onpick,
  }: {
    nodes: readonly GraphViewNode[];
    edges: readonly GraphViewEdge[];
    tick: () => number;
    zoom?: number;
    /** What the canvas is, for assistive technology. */
    label: string;
    footnote?: string | null;
    /** What is drawn of how much (`32 of 32 tags · 14 of 14 assets drawn`): the label at the top left, with `keys`. */
    drawn?: string | null;
    /** The keyboard's way in, said beside `drawn`. */
    keys?: string;
    legend?: readonly GraphLegendItem[];
    hint?: string;
    zoomLabel: (z: number) => string;
    clamp: (z: number) => number;
    steps: { in: number; out: number; wheelIn: number; wheelOut: number };
    onpick?: (node: GraphViewNode) => void;
  } = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let hover = $state<GraphViewNode | null>(null);
  let focused = $state(-1);
  let drag: { node: GraphViewNode; moved: number } | null = null;
  const uid = `graph-${Math.random().toString(36).slice(2, 8)}`;
  let frame = 0;
  let left = 0;

  const walked = $derived(focused >= 0 && focused < nodes.length ? nodes[focused] : null);
  const plain = $derived(edges.filter((e) => !e.dashed));
  const dashed = $derived(edges.filter((e) => e.dashed));

  function colours(el: HTMLElement) {
    const css = getComputedStyle(el);
    const v = (name: string) => css.getPropertyValue(name).trim();
    const tones = new Map<string, string>();
    return {
      gold: v("--ls-gold"),
      bright: v("--ls-gold-bright"),
      muted: v("--ls-text-muted"),
      edge: v("--ls-border-strong"),
      dep: v("--ls-arcane-a60"),
      text: v("--ls-text"),
      ui: v("--ff-ui"),
      mono: v("--ff-mono"),
      /** A node's own colour, read once a draw. */
      tone: (name: string) => {
        if (!tones.has(name)) tones.set(name, v(name));
        return tones.get(name)!;
      },
    };
  }

  function stroke(ctx: CanvasRenderingContext2D, list: readonly GraphViewEdge[]) {
    if (list.length === 0) return;
    ctx.beginPath();
    for (const { a, b } of list) {
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
    }
    ctx.stroke();
  }

  function draw() {
    const el = canvas;
    const ctx = el?.getContext?.("2d");
    if (!el || !ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const w = el.clientWidth;
    const h = el.clientHeight;
    if (!w || !h) return;
    if (el.width !== Math.round(w * dpr) || el.height !== Math.round(h * dpr)) {
      el.width = Math.round(w * dpr);
      el.height = Math.round(h * dpr);
    }
    const c = colours(el);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.save();
    ctx.translate(w / 2, h / 2);
    ctx.scale(zoom, zoom);
    ctx.lineWidth = 1 / zoom;
    ctx.strokeStyle = c.edge;
    ctx.globalAlpha = 0.55;
    stroke(ctx, plain);
    ctx.globalAlpha = 1;
    ctx.strokeStyle = c.dep;
    ctx.setLineDash([3, 3]);
    stroke(ctx, dashed);
    ctx.setLineDash([]);
    // The assets under the tags, as the prototype draws them: a dot in the type's colour.
    ctx.globalAlpha = 0.9;
    for (const n of nodes) {
      if (n.kind !== "asset") continue;
      ctx.beginPath();
      ctx.arc(n.x, n.y, n.r, 0, Math.PI * 2);
      ctx.fillStyle = n.tone ? c.tone(n.tone) : c.muted;
      ctx.fill();
    }
    ctx.globalAlpha = 1;
    ctx.font = `10px ${c.ui}`;
    ctx.textAlign = "center";
    for (const n of nodes) {
      if (n.kind === "asset") continue;
      const lit = n === hover || n === walked;
      ctx.shadowColor = c.gold;
      ctx.shadowBlur = 8;
      ctx.beginPath();
      ctx.arc(n.x, n.y, n.r, 0, Math.PI * 2);
      ctx.fillStyle = lit ? c.bright : c.gold;
      ctx.fill();
      ctx.shadowBlur = 0;
      if (n === walked) {
        ctx.strokeStyle = c.bright;
        ctx.lineWidth = 2 / zoom;
        ctx.beginPath();
        ctx.arc(n.x, n.y, n.r + 3 / zoom, 0, Math.PI * 2);
        ctx.stroke();
        ctx.lineWidth = 1 / zoom;
      }
      ctx.fillStyle = lit ? c.bright : c.muted;
      ctx.fillText(n.label, n.x, n.y + n.r + 12);
    }
    // An asset hovered or walked to: ringed, and its name above it in mono.
    ctx.font = `10px ${c.mono}`;
    for (const n of [hover, walked]) {
      if (!n || n.kind !== "asset") continue;
      if (n === walked) {
        ctx.strokeStyle = c.bright;
        ctx.lineWidth = 2 / zoom;
        ctx.beginPath();
        ctx.arc(n.x, n.y, n.r + 3 / zoom, 0, Math.PI * 2);
        ctx.stroke();
        ctx.lineWidth = 1 / zoom;
      }
      ctx.fillStyle = c.text;
      ctx.fillText(n.label, n.x, n.y - 9);
    }
    ctx.restore();
  }

  function loop() {
    frame = 0;
    const motion = tick();
    draw();
    left--;
    if (drag || (motion > 0.05 && left > 0)) frame = requestAnimationFrame(loop);
  }

  /** (Re)start the simulation for at most `frames` frames. */
  function wake(frames = 900) {
    left = frames;
    if (!frame) frame = requestAnimationFrame(loop);
  }

  $effect(() => {
    void nodes;
    void edges;
    wake();
    return () => {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
    };
  });

  $effect(() => {
    void zoom;
    void hover;
    void walked;
    draw();
  });

  function at(e: PointerEvent | MouseEvent): { x: number; y: number; node: GraphViewNode | null } {
    const rect = canvas!.getBoundingClientRect();
    const x = (e.clientX - rect.left - canvas!.clientWidth / 2) / zoom;
    const y = (e.clientY - rect.top - canvas!.clientHeight / 2) / zoom;
    let best: GraphViewNode | null = null;
    let bd = 14 / zoom;
    for (const n of nodes) {
      const d = Math.hypot(n.x - x, n.y - y);
      if (d < bd) {
        bd = d;
        best = n;
      }
    }
    return { x, y, node: best };
  }

  function onwheel(e: WheelEvent) {
    e.preventDefault();
    zoom = clamp(zoom * (e.deltaY < 0 ? steps.wheelIn : steps.wheelOut));
  }

  function onpointerdown(e: PointerEvent) {
    const { node } = at(e);
    if (!node) return;
    drag = { node, moved: 0 };
    node.pinned = true;
    canvas?.setPointerCapture?.(e.pointerId);
    wake();
  }

  function onpointermove(e: PointerEvent) {
    const p = at(e);
    if (drag) {
      drag.moved += Math.abs(p.x - drag.node.x) + Math.abs(p.y - drag.node.y);
      drag.node.x = p.x;
      drag.node.y = p.y;
      drag.node.vx = 0;
      drag.node.vy = 0;
    } else hover = p.node;
  }

  function onpointerup() {
    const d = drag;
    drag = null;
    if (!d) return;
    d.node.pinned = false;
    wake();
    if (d.moved < 4) onpick?.(d.node);
  }

  function onkeydown(e: KeyboardEvent) {
    if (nodes.length === 0) return;
    if (["ArrowRight", "ArrowDown"].includes(e.key)) focused = (focused + 1) % nodes.length;
    else if (["ArrowLeft", "ArrowUp"].includes(e.key)) focused = focused <= 0 ? nodes.length - 1 : focused - 1;
    else if (e.key === "Home") focused = 0;
    else if (e.key === "End") focused = nodes.length - 1;
    else if (e.key === "Enter" && walked) onpick?.(walked);
    else if (e.key === "+" || e.key === "=") zoom = clamp(zoom * steps.in);
    else if (e.key === "-") zoom = clamp(zoom * steps.out);
    else if (e.key === "0") zoom = 1;
    else return;
    e.preventDefault();
  }
</script>

<div class="graph">
  <div
    class="stage"
    tabindex="0"
    role="listbox"
    aria-roledescription="graph"
    aria-label="{label} — arrow keys walk the nodes, Enter searches a tag or opens an asset walked to, + and − zoom"
    aria-activedescendant={walked ? `${uid}-${focused}` : undefined}
    {onkeydown}
    data-graph-stage
  >
    <!-- The nodes, for assistive technology: the canvas draws them, this names them. -->
    <div class="visually-hidden">
      {#each nodes as n, i (i)}
        <div role="option" id="{uid}-{i}" aria-selected={i === focused}>{n.option ?? `${n.name} · ${n.count} ${n.count === 1 ? "asset" : "assets"}`}</div>
      {/each}
    </div>
    <canvas
      bind:this={canvas}
      class:pointing={hover !== null}
      aria-hidden="true"
      title={hover?.name}
      {onwheel}
      {onpointerdown}
      {onpointermove}
      {onpointerup}
      onpointerleave={() => (hover = null)}
      data-graph-canvas
      data-anchor="graph.canvas"
    ></canvas>
  </div>
  {#if drawn}
    <!-- What is drawn of how much, and the keyboard's way in (designs 2 §19). -->
    <div class="label" data-graph-label data-anchor="graph.label">
      <span class="drawn">{drawn}</span>
      <span class="hint" data-anchor="graph.label.keys">{keys}</span>
    </div>
  {/if}
  <div class="zoom" role="group" aria-label="Zoom" data-anchor="graph.zoom">
    <button type="button" title="Zoom out" aria-label="Zoom out" onclick={() => (zoom = clamp(zoom * steps.out))}>−</button>
    <span class="level" data-graph-zoom>{zoomLabel(zoom)}</span>
    <button type="button" title="Zoom in" aria-label="Zoom in" onclick={() => (zoom = clamp(zoom * steps.in))}>+</button>
    <button type="button" class="reset" title="Reset zoom" aria-label="Reset zoom" onclick={() => (zoom = 1)}>⟲</button>
  </div>
  <div class="legend" aria-hidden="true" data-anchor="graph.legend">
    {#each legend as item (item.label)}
      <span class="item" data-anchor={item.mark === "dashed" ? "graph.legend.link" : undefined}><span class={item.mark} style:--legend-tone={item.tone ? `var(${item.tone})` : undefined}></span>{item.label}</span>
    {/each}
    <span class="hint">{hint}</span>
  </div>
  {#if footnote}<div class="footnote" data-graph-footnote>{footnote}</div>{/if}
</div>

<style>
  .graph {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .stage {
    position: absolute;
    inset: 0;
  }

  .stage:focus-visible {
    outline: none;
    box-shadow: var(--ring-inset-focus);
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    cursor: grab;
  }

  canvas.pointing {
    cursor: pointer;
  }

  .zoom {
    position: absolute;
    top: var(--space-12);
    right: var(--space-14);
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3);
    background: var(--ls-bg-a78);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .zoom button {
    display: flex;
    align-items: center;
    justify-content: center;
    width: var(--space-24);
    height: var(--space-24);
    border-radius: var(--r-4);
    font-size: var(--fs-14);
    color: var(--ls-text-muted);
  }

  .zoom .reset {
    font-size: var(--fs-11);
  }

  .zoom button:hover {
    background: var(--ls-overlay);
    color: var(--ls-text);
  }

  .level {
    width: var(--graph-zoom-w);
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-muted);
    text-align: center;
  }

  .legend,
  .label {
    position: absolute;
    left: var(--space-14);
    display: flex;
    align-items: center;
    gap: var(--space-14);
    padding: var(--space-5) var(--space-12);
    background: var(--ls-bg-a70);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
    font-size: var(--fs-10);
    color: var(--ls-text-muted);
    pointer-events: none;
  }

  .legend {
    bottom: var(--space-12);
  }

  .label {
    top: var(--space-12);
  }

  .drawn {
    font-family: var(--ff-mono);
  }

  .item {
    display: flex;
    align-items: center;
    gap: var(--space-5);
  }

  .tag {
    width: var(--space-9);
    height: var(--space-9);
    border-radius: var(--r-pill);
    background: var(--ls-gold);
    box-shadow: var(--glow-gold-6-a60);
  }

  .line {
    width: var(--space-14);
    border-top: 1px solid var(--ls-border-strong);
  }

  .dot {
    width: var(--space-7);
    height: var(--space-7);
    border-radius: var(--r-pill);
    background: var(--legend-tone);
  }

  .dashed {
    width: var(--space-14);
    border-top: 1px dashed var(--ls-arcane);
  }

  .hint {
    color: var(--ls-text-dim);
  }

  .footnote {
    position: absolute;
    right: var(--space-14);
    bottom: var(--space-12);
    padding: var(--space-5) var(--space-12);
    background: var(--ls-bg-a70);
    border: 1px solid var(--ls-warning-a35);
    border-radius: var(--r-6);
    font-size: var(--fs-10);
    color: var(--ls-warning);
    pointer-events: none;
  }
</style>
