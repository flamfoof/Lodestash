// Quick Look's orbit viewport (UI-SPEC §14, TECH-STACK §5.3), on a context that is not a GPU:
// jsdom has no WebGL, so `getContext("webgl2")` answers a counting stand-in (`fakeGl`) and the
// animation frame is stepped by hand. The real renderer, camera and parser run; what a real GPU
// draws is the app gate's to check (web/e2e/lib/app.mjs, "quick look: the orbit viewport").
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError } from "../api/client";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import type { AssetSummary } from "../features/asset/model";
import { MAX_TRIANGLES } from "../features/viewer3d/lsm1";
import type { MeshSource } from "../features/viewer3d/source";
import { NO_WEBGL } from "../features/viewer3d/why";
import { fakeGl, manualClock, type FakeGl } from "../features/viewer3d/test/fakeGl";
import { DEFAULT_VIEW } from "../features/library/view";
import { ASSETS, MATERIAL, MATERIAL_ID, MATERIAL_MAPS, PROJECT, SIZE_THRESHOLDS, TRAITS } from "../fixtures/library";
import { encodeLsm1, fixtureBall, fixtureFigure } from "../fixtures/mesh";
import { Selection } from "../state/selection.svelte";
import LibraryScreen from "./LibraryScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let root: HTMLElement;
let contexts: FakeGl[];
let clock: ReturnType<typeof manualClock>;
let webgl = true;

beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
  root = document.createElement("div");
  root.id = "app";
  document.body.appendChild(root);
  setAppRoot(root);
  contexts = [];
  webgl = true;
  clock = manualClock();
  vi.stubGlobal("requestAnimationFrame", clock.request);
  vi.stubGlobal("cancelAnimationFrame", clock.cancel);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(((type: string) => {
    if (type !== "webgl2" || !webgl) return null;
    const fake = fakeGl();
    contexts.push(fake);
    return fake.gl;
  }) as unknown as HTMLCanvasElement["getContext"]);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach();
  setAppRoot(null);
  resetOverlays();
  document.body.innerHTML = "";
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** A mesh source whose answers the test releases, one per request, and whose requests it sees. */
function source(answer: (id: number) => Promise<ArrayBuffer> = async () => encodeLsm1(fixtureFigure())) {
  const asked: { id: number; signal: AbortSignal }[] = [];
  const slotsAsked: number[] = [];
  const meshes: MeshSource = {
    mesh: (id, signal) => {
      asked.push({ id, signal });
      return answer(id);
    },
    slotTexture: async (_id, slot) => {
      slotsAsked.push(slot);
      if (slot === 1) throw new ApiError("not_found", "Nothing to show for this asset.", 404, "envelope");
      return new Blob([new Uint8Array([1])], { type: "image/png" });
    },
  };
  return { meshes, asked, slotsAsked };
}

function render(meshes: MeshSource | null, assets: readonly AssetSummary[] = ASSETS) {
  const selection = new Selection();
  const props = $state({
    assets: assets as AssetSummary[],
    view: DEFAULT_VIEW,
    selection,
    project: PROJECT,
    traits: TRAITS,
    thresholds: SIZE_THRESHOLDS,
    quickLook: null as number | null,
    meshes,
    onquicklook: (id: number | null) => {
      props.quickLook = id;
    },
  });
  app = mount(LibraryScreen, { target: root, props });
  flushSync();
  return props;
}

const dialog = () => document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');
const stage = () => dialog()!.querySelector<HTMLElement>('[data-anchor="quicklook.preview"]')!;
const viewer = () => dialog()?.querySelector<HTMLElement>("[data-viewer]") ?? null;
const canvas = () => viewer()!.querySelector("canvas")!;
const caption = () => dialog()!.querySelector('[data-anchor="quicklook.caption"]')!.textContent;
const statusType = () => dialog()!.querySelector('[data-anchor="quicklook.status"]')!.textContent;

function press(key: string, init: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  (document.activeElement ?? document.body).dispatchEvent(event);
  flushSync();
  return event;
}

async function settle(state: string) {
  await vi.waitFor(() => {
    flushSync();
    expect(viewer()?.dataset.viewer).toBe(state);
  }, { interval: 1 });
}

/** The context the viewport drew on last. */
const live = () => contexts[contexts.length - 1];

describe("Quick Look — the orbit viewport", () => {
  it("an identified model is drawn live: the pre-render gives way, the caption says how to move it", async () => {
    const props = render(source().meshes);
    props.quickLook = 1;
    flushSync();
    expect(caption()).toBe("low-res pre-render · loading the 3D view");
    expect(stage().querySelector("img")).not.toBeNull();
    await settle("ready");
    expect(stage().querySelector("img")).toBeNull();
    expect(caption()).toBe("drag to orbit · right-drag pans · scroll zooms · F fits");
    expect(statusType()).toContain("Model — 3D view");
    expect(viewer()!.dataset.triangles).toBe(String(fixtureFigure().reduce((n, m) => n + m.indices.length / 3, 0)));
    clock.tick();
    expect(live().calls.draw).toBe(2);
  });

  it("nothing is drawn again until something moves — no loop — and a drag of many moves is one frame", async () => {
    const props = render(source().meshes);
    props.quickLook = 1;
    flushSync();
    await settle("ready");
    clock.tick();
    expect(clock.pending).toBe(0);
    const c = canvas();
    c.dispatchEvent(new PointerEvent("pointerdown", { button: 0, clientX: 100, clientY: 100, pointerId: 1, bubbles: true }));
    for (let x = 101; x < 120; x++) c.dispatchEvent(new PointerEvent("pointermove", { clientX: x, clientY: 100, pointerId: 1, bubbles: true }));
    c.dispatchEvent(new PointerEvent("pointerup", { pointerId: 1, bubbles: true }));
    expect(clock.pending).toBe(1);
    const before = live().calls.draw;
    clock.tick();
    expect(live().calls.draw - before).toBe(2);
    expect(clock.pending).toBe(0);
  });

  it("each material slot asks for its texture; one the engine has none for keeps its colour", async () => {
    const bitmap = { close: vi.fn() };
    vi.stubGlobal("createImageBitmap", vi.fn(async () => bitmap));
    const { meshes, slotsAsked } = source(async () => encodeLsm1(fixtureFigure(), [0, 1]));
    const props = render(meshes);
    props.quickLook = 1;
    flushSync();
    await settle("ready");
    await vi.waitFor(() => expect(viewer()!.dataset.painted).toBe("1"));
    expect(slotsAsked.sort()).toEqual([0, 1]);
    expect(live().calls.texImage).toBe(1);
    expect(bitmap.close).toHaveBeenCalledTimes(1);
  });

  it("the focused viewport keeps ← → (it orbits); elsewhere they still step; F fits from anywhere", async () => {
    const props = render(source().meshes);
    props.quickLook = 1;
    flushSync();
    await settle("ready");
    const c = canvas();
    c.focus();
    const event = press("ArrowRight");
    expect(event.defaultPrevented).toBe(true);
    expect(props.quickLook).toBe(1);
    // The camera moved: the next frame is asked for.
    expect(clock.pending).toBe(1);
    press("+");
    press("ArrowUp", { shiftKey: true });
    // F, from the close button: back to the home view.
    dialog()!.querySelector<HTMLElement>('[data-anchor="quicklook.close"]')!.focus();
    expect(press("f").defaultPrevented).toBe(true);
    press("ArrowRight");
    expect(props.quickLook).toBe(2);
  });

  it("F with no model in view is left alone", () => {
    const props = render(null);
    props.quickLook = 1;
    flushSync();
    expect(viewer()).toBeNull();
    expect(press("f").defaultPrevented).toBe(false);
  });

  it("stepping on cancels the last model's read, and its late answer is never drawn", async () => {
    let release!: (b: ArrayBuffer) => void;
    const first = new Promise<ArrayBuffer>((r) => (release = r));
    const { meshes, asked } = source((id) => (id === 1 ? first : Promise.resolve(encodeLsm1(fixtureFigure().slice(0, 1)))));
    const props = render(meshes);
    props.quickLook = 1;
    flushSync();
    await vi.waitFor(() => expect(asked.length).toBe(1));
    props.quickLook = 2;
    flushSync();
    await settle("ready");
    expect(asked[0].signal.aborted).toBe(true);
    expect(viewer()!.dataset.triangles).toBe(String(fixtureFigure()[0].indices.length / 3));
    release(encodeLsm1(fixtureFigure()));
    await Promise.resolve();
    flushSync();
    expect(viewer()!.dataset.triangles).toBe(String(fixtureFigure()[0].indices.length / 3));
    // One context for both: stepping reuses it.
    expect(contexts.length).toBe(1);
  });

  it("a model with no mesh keeps its pre-render, and the caption says why", async () => {
    const props = render(source(async () => Promise.reject(new ApiError("not_found", "Nothing to show for this asset.", 404, "envelope"))).meshes);
    props.quickLook = 1;
    flushSync();
    await settle("failed");
    expect(stage().querySelector("img")).not.toBeNull();
    expect(caption()).toBe("low-res pre-render · no 3D view: no mesh could be read from this file");
    expect(statusType()).toContain("Model — low-res pre-render");
  });

  it("a mesh over the engine's own ceiling is refused, not drawn", async () => {
    const big = Uint32Array.from({ length: (MAX_TRIANGLES + 1) * 3 }, () => 0);
    const props = render(source(async () => encodeLsm1([{ positions: Float32Array.from([0, 0, 0]), indices: big }])).meshes);
    props.quickLook = 1;
    flushSync();
    await settle("failed");
    expect(caption()).toBe("low-res pre-render · no 3D view: over 300,000 triangles");
  });

  it("with no WebGL2 the pre-render stays, the caption says so, and the engine is asked nothing", async () => {
    webgl = false;
    const { meshes, asked } = source();
    const props = render(meshes);
    props.quickLook = 1;
    flushSync();
    await settle("failed");
    expect(caption()).toBe(`low-res pre-render · no 3D view: ${NO_WEBGL}`);
    expect(stage().querySelector("img")).not.toBeNull();
    expect(asked).toEqual([]);
  });

  it("an unidentified model keeps the Unidentified picture: no viewport, as the prototype draws it", () => {
    const props = render(source().meshes);
    props.quickLook = 5;
    flushSync();
    expect(viewer()).toBeNull();
  });

  it("opened and closed fifty times, nothing is left on any GPU context and no frame is pending", async () => {
    const props = render(source().meshes);
    for (let i = 0; i < 50; i++) {
      props.quickLook = 1 + (i % 4);
      flushSync();
      await settle("ready");
      canvas().dispatchEvent(new PointerEvent("pointerdown", { button: 0, clientX: 0, clientY: 0, pointerId: 1, bubbles: true }));
      canvas().dispatchEvent(new PointerEvent("pointermove", { clientX: 9, clientY: 0, pointerId: 1, bubbles: true }));
      props.quickLook = null;
      flushSync();
      expect(viewer()).toBeNull();
    }
    expect(contexts.length).toBe(50);
    expect(contexts.reduce((n, c) => n + c.liveCount(), 0)).toBe(0);
    expect(contexts.every((c) => c.lost())).toBe(true);
    expect(clock.pending).toBe(0);
  });
});

describe("Quick Look — a material on its shader ball (designs 11)", () => {
  /** The ball for the material, its maps; what was asked is seen. */
  function ball(maps: MeshSource["maps"] = async () => MATERIAL_MAPS) {
    const asked: number[] = [];
    const meshes: MeshSource = {
      mesh: async (id) => {
        asked.push(id);
        return encodeLsm1([fixtureBall()], [0]);
      },
      slotTexture: async () => new Blob([new Uint8Array([1])], { type: "image/png" }),
      maps,
    };
    return { meshes, asked };
  }
  const maps = () => [...dialog()!.querySelectorAll('[data-anchor="quicklook.maps"] [role="listitem"]')].map((r) => r.textContent!.trim());

  it("an identified material is drawn live on its ball; its maps are named — the worn one, one not drawn, one not found", async () => {
    const { meshes, asked } = ball();
    const props = render(meshes, [...ASSETS, MATERIAL]);
    props.quickLook = MATERIAL_ID;
    flushSync();
    expect(caption()).toBe("shader-ball picture · loading the 3D view");
    await settle("ready");
    expect(asked).toEqual([MATERIAL_ID]);
    expect(caption()).toBe("drag to orbit · right-drag pans · scroll zooms · F fits");
    expect(statusType()).toContain("Material — 3D view");
    await vi.waitFor(() => {
      flushSync();
      expect(maps()).toEqual(["_BaseMap · T_Rock_Moss_Albedo", "_BumpMap · cliff_rock_normal — not drawn", "_OcclusionMap — not found"]);
    });
    expect(dialog()!.querySelector('[data-anchor="quicklook.map.missing"]')!.textContent).toBe("_OcclusionMap — not found");
    expect(dialog()!.querySelector('[data-anchor="quicklook.map"]')!.textContent).toBe("_BaseMap · T_Rock_Moss_Albedo");
  });

  it("a material whose maps cannot be read is still drawn; none are named", async () => {
    const { meshes } = ball(async () => {
      throw new ApiError("not_found", "No such material.", 404, "envelope");
    });
    const props = render(meshes, [...ASSETS, MATERIAL]);
    props.quickLook = MATERIAL_ID;
    flushSync();
    await settle("ready");
    expect(maps()).toEqual([]);
  });

  it("without WebGL2 the ball's picture stays and says why; the maps are named all the same", async () => {
    webgl = false;
    const { meshes, asked } = ball();
    const props = render(meshes, [...ASSETS, MATERIAL]);
    props.quickLook = MATERIAL_ID;
    flushSync();
    await settle("failed");
    expect(caption()).toBe(`shader-ball picture · no 3D view: ${NO_WEBGL}`);
    expect(asked).toEqual([]);
    await vi.waitFor(() => {
      flushSync();
      expect(maps()[0]).toBe("_BaseMap · T_Rock_Moss_Albedo");
    });
  });
});
