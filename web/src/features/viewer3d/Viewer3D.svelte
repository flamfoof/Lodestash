<script lang="ts">
  import { untrack } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import type { Renderer } from "./renderer";
  import { CONTEXT_LOST, KEY_ORBIT_RAD, KEY_PAN_SHARE, KEY_ZOOM_DELTA, NO_WEBGL, whyNoView, type MeshSource, type ViewerStatus } from "./source";

  /**
   * The orbit viewport (UI-SPEC §14, TECH-STACK §5.3): one model, drawn live, turned with the
   * mouse or the keys. It fills its parent — Quick Look's stage — and is invisible until the model
   * is drawn, so the still pre-render behind it shows while the mesh loads and stays when it
   * cannot load. What it is doing is reported (`onstatus`); the owner words the caption.
   *
   * **Mouse:** drag orbits; right-, middle- or Shift-drag pans; the wheel zooms; a double-click
   * fits the model back in view. **Keys**, while it has focus — the keymap's rule for a control's
   * own keys: ← → ↑ ↓ orbit, Shift with them pans, + and − zoom. Fitting is `fit()`, which the
   * owner binds (Quick Look's `F`).
   *
   * **Lifetime:** one WebGL2 context per mounted viewport — stepping to the next model reuses it —
   * and every GPU object it made is freed, and the context given back, when it unmounts. A read
   * still in flight when the asset changes is cancelled, and its answer is never drawn.
   */
  let {
    assetId,
    source,
    label,
    onstatus,
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    /** The model shown. Changing it loads the next one into the same context. */
    assetId: number;
    source: MeshSource;
    /** The model's name, for its accessible name. */
    label: string;
    onstatus?: (status: ViewerStatus) => void;
  } = $props();

  let status = $state<ViewerStatus>({ state: "loading" });
  /** The renderer, once the chunk is loaded and the context made (null: no WebGL2). */
  let renderer = $state<Promise<Renderer | null> | null>(null);
  /** The same, once settled — what the pointer and the keys act on. */
  let live: Renderer | null = null;
  let drag: { pointer: number; x: number; y: number; pan: boolean } | null = null;
  let dragging = $state(false);
  /** The renderer chunk's own exports, for parsing. */
  let chunk: typeof import("./renderer") | null = null;

  const ready = $derived(status.state === "ready");

  function report(next: ViewerStatus) {
    status = next;
    untrack(() => onstatus?.(next));
  }

  /** Back to the whole model at the home angle. False when there is no model in view. */
  export function fit(): boolean {
    if (!live || status.state !== "ready") return false;
    live.camera.fit(live.aspect());
    live.invalidate();
    return true;
  }

  // The canvas's lifetime is the renderer's: made when it is attached, freed when it goes.
  function viewport(canvas: HTMLCanvasElement) {
    let made: Renderer | null = null;
    let gone = false;
    renderer = import("./renderer").then(
      (mod) => {
        chunk = mod;
        if (gone) return null;
        made = mod.createRenderer(canvas);
        live = made;
        return made;
      },
      () => null, // the chunk did not load: the same as no WebGL — the still picture stays
    );
    const resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => made?.invalidate());
    resize?.observe(canvas);
    const lost = () => {
      if (made && !made.disposed) report({ state: "failed", why: CONTEXT_LOST });
    };
    // Not passive: the wheel zooms the model, never the page behind the dialog.
    const wheel = (e: WheelEvent) => {
      if (!made || status.state !== "ready") return;
      e.preventDefault();
      const scale = e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? 400 : 1;
      made.camera.zoom(-e.deltaY * scale);
      made.invalidate();
    };
    canvas.addEventListener("webglcontextlost", lost);
    canvas.addEventListener("wheel", wheel, { passive: false });
    return () => {
      gone = true;
      resize?.disconnect();
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("wheel", wheel);
      made?.dispose();
      if (live === made) live = null;
      renderer = null;
    };
  }

  // Load the model whenever it changes; cancel what the last one still had in flight.
  $effect(() => {
    const id = assetId;
    const from = source;
    const pending = renderer;
    if (!pending) return;
    const stop = new AbortController();
    const { signal } = stop;
    untrack(() => report({ state: "loading" }));

    (async () => {
      // The mesh is asked for while the context is being made; with no context it is dropped.
      const mesh = from.mesh(id, signal);
      mesh.catch(() => undefined);
      const r = await pending;
      if (signal.aborted) return;
      if (!r || !chunk) {
        stop.abort();
        report({ state: "failed", why: NO_WEBGL });
        return;
      }
      let slots: number[];
      try {
        const meshes = chunk.parseLsm1(await mesh);
        if (signal.aborted) return;
        r.load(meshes);
        slots = r.slots();
        report({ state: "ready", triangles: chunk.triangleCount(meshes), slots: slots.length, painted: 0 });
      } catch (e) {
        if (signal.aborted) return;
        r.load([]); // the last model must not stand in for this one
        report({ state: "failed", why: whyNoView(e) });
        return;
      }
      // Textures are a second, optional step: the geometry is drawn at once, each slot's albedo
      // lands when it arrives, and a slot nothing paints (the engine's 404) keeps its colour.
      if (typeof createImageBitmap !== "function") return;
      let painted = 0;
      await Promise.all(
        slots.map(async (slot) => {
          try {
            const blob = await from.slotTexture(id, slot, signal);
            if (signal.aborted) return;
            const image = await createImageBitmap(blob, { imageOrientation: "flipY" });
            if (signal.aborted || r.disposed) return image.close();
            r.setTexture(slot, image);
            image.close();
            painted += 1;
            if (status.state === "ready") report({ ...status, painted });
          } catch {
            /* unpainted, or not a picture: the slot keeps its flat colour */
          }
        }),
      );
    })();

    return () => stop.abort();
  });

  function onpointerdown(e: PointerEvent) {
    if (!live || !ready) return;
    const pan = e.button === 1 || e.button === 2 || (e.button === 0 && e.shiftKey);
    if (e.button !== 0 && !pan) return;
    drag = { pointer: e.pointerId, x: e.clientX, y: e.clientY, pan };
    dragging = true;
    (e.currentTarget as HTMLCanvasElement).setPointerCapture?.(e.pointerId);
  }

  function onpointermove(e: PointerEvent) {
    if (!drag || !live || e.pointerId !== drag.pointer) return;
    const dx = e.clientX - drag.x;
    const dy = e.clientY - drag.y;
    drag.x = e.clientX;
    drag.y = e.clientY;
    if (drag.pan) live.camera.panBy(dx, dy, (e.currentTarget as HTMLCanvasElement).clientHeight);
    else live.camera.orbit(dx, dy);
    live.invalidate();
  }

  function onpointerup(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.pointer) return;
    drag = null;
    dragging = false;
    (e.currentTarget as HTMLCanvasElement).releasePointerCapture?.(e.pointerId);
  }

  const ARROWS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

  function onkeydown(e: KeyboardEvent) {
    if (!live || !ready || e.ctrlKey || e.metaKey || e.altKey) return;
    const arrow = ARROWS[e.key];
    if (arrow && e.shiftKey) {
      const h = (e.currentTarget as HTMLCanvasElement).clientHeight;
      live.camera.panBy(arrow[0] * h * KEY_PAN_SHARE, arrow[1] * h * KEY_PAN_SHARE, h);
    } else if (arrow) live.camera.orbitBy(arrow[0] * KEY_ORBIT_RAD, arrow[1] * KEY_ORBIT_RAD);
    else if (e.key === "+" || e.key === "=") live.camera.zoom(KEY_ZOOM_DELTA);
    else if (e.key === "-" || e.key === "_") live.camera.zoom(-KEY_ZOOM_DELTA);
    else return;
    // Handled here: the keymap leaves a prevented key alone, so ← → orbit instead of stepping.
    e.preventDefault();
    live.invalidate();
  }
</script>

<div class="viewer" class:ready data-viewer={status.state} data-triangles={status.state === "ready" ? status.triangles : undefined} data-painted={status.state === "ready" ? status.painted : undefined} {...rest}>
  <canvas
    {@attach viewport}
    class:dragging
    tabindex={ready ? 0 : -1}
    aria-label="3D view of {label} — drag or the arrow keys orbit, Shift pans, + and − zoom, F fits"
    aria-hidden={ready ? undefined : "true"}
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={onpointerup}
    ondblclick={() => fit()}
    oncontextmenu={(e) => e.preventDefault()}
    {onkeydown}
  ></canvas>
</div>

<style>
  .viewer {
    position: absolute;
    inset: 0;
    visibility: hidden;
  }

  .ready {
    visibility: visible;
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    cursor: grab;
    touch-action: none;
  }

  canvas:focus-visible {
    outline: none;
    box-shadow: var(--ring-inset-focus) !important;
  }

  .dragging {
    cursor: grabbing;
  }
</style>
