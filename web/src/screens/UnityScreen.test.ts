import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import { UNITY_ROWS } from "../fixtures/library";
import { cityEntries, cityEntry, cityHierarchy, cityText, cityTree } from "../fixtures/packArchive";
import type { PackEntry } from "../api/generated";
import type { MeshSource } from "../features/viewer3d/source";
import { fakeGl, manualClock, type FakeGl } from "../features/viewer3d/test/fakeGl";
import { encodeLsm1, fixtureFigure } from "../fixtures/mesh";
import UnityScreen from "./UnityScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let root: HTMLElement;

beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
  root = document.createElement("div");
  document.body.appendChild(root);
  setAppRoot(root);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach();
  setAppRoot(null);
  resetOverlays();
  document.body.innerHTML = "";
});

function render(props: Record<string, unknown> = {}) {
  const handlers = { onadd: vi.fn(), onopen: vi.fn(), onsync: vi.fn(), onsynccache: vi.fn(), oncheck: vi.fn(), onusecache: vi.fn(), onretry: vi.fn() };
  app = mount(UnityScreen, { target: root, props: { packages: UNITY_ROWS, candidates: [], ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="unity"]')!;
const buttons = () => [...screen().querySelectorAll<HTMLButtonElement>("button")];

describe("Unity Assets", () => {
  it("a card per pack, its controls tab stops in reading order; a waiting ↻ Sync says why in words", () => {
    render({ syncBlocked: "no operation re-reads one pack yet" });
    expect([...screen().querySelectorAll("article")].map((a) => a.getAttribute("aria-label"))).toEqual(["POLYGON - City Pack", "GDC Game Audio Bundle"]);
    const first = screen().querySelector("article")!;
    expect([...first.querySelectorAll<HTMLButtonElement>("button")].map((b) => [b.textContent?.trim(), b.disabled])).toEqual([
      ["↻ Sync", true],
      ["Open →", false],
    ]);
    expect(screen().querySelector("[data-sync-blocked]")!.textContent).toContain("no operation re-reads one pack yet");
    expect(first.textContent).toContain("3D Models");
  });

  it("Open → and Add name what they act on", () => {
    const h = render();
    screen().querySelector<HTMLButtonElement>('[aria-label="Open POLYGON - City Pack"]')!.click();
    expect(h.onopen).toHaveBeenCalledWith(expect.objectContaining({ id: 101 }));
    buttons().find((b) => b.textContent?.includes("Add Unity packages"))!.click();
    expect(h.onadd).toHaveBeenCalled();
  });

  it("a cache not yet a library is offered as one; none found is said", () => {
    const h = render({ candidates: [{ path: "C:/Cache", packs: 4 }] });
    expect(screen().textContent).toContain("A cache that is not a library yet C:/Cache 4 packs found");
    buttons().find((b) => b.textContent?.trim() === "Use as a library")!.click();
    expect(h.onusecache).toHaveBeenCalledWith({ path: "C:/Cache", packs: 4 });
    if (app) unmount(app);
    render({ candidates: [] });
    expect(screen().textContent).toContain("No Asset Store cache was found");
  });

  it("empty: says so and offers the way to add; loading and failure are their own states", () => {
    const h = render({ packages: [] });
    expect(screen().textContent).toContain("No Unity packages imported yet.");
    buttons().filter((b) => b.textContent?.includes("Add Unity packages"))[1].click();
    expect(h.onadd).toHaveBeenCalled();
    if (app) unmount(app);
    render({ packages: [], loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    if (app) unmount(app);
    const f = render({ packages: [], failure: "The catalog could not be read." });
    buttons().find((b) => b.textContent?.includes("Try again"))!.click();
    expect(f.onretry).toHaveBeenCalled();
  });

  /** The City Pack's browser with `shown` in the pane and what it says read as `read`. */
  function browse(shown: string, read: { hierarchy?: unknown; text?: unknown }) {
    const entry = cityEntry(shown);
    render({
      browsing: { pack: UNITY_ROWS[0], tree: cityTree, entries: cityEntries(101, null, 0), folder: null, offset: 0, error: null, busy: false, project: "MyRPG", initial: { shown: entry }, ...read },
    });
    return document.querySelector<HTMLElement>(`[data-entry-preview="${entry.guid}"]`)!;
  }

  it("a prefab's hierarchy and a script's text are listed in the stage's place; a refusal is a plain line on the stage (designs 9)", () => {
    const prefab = cityEntry("SM_Bld_Skyscraper_01.prefab");
    let pane = browse("SM_Bld_Skyscraper_01.prefab", { hierarchy: { guid: prefab.guid, data: cityHierarchy(101, prefab), error: null } });
    const tree = pane.querySelector<HTMLElement>('[data-entry-listing="hierarchy"]')!;
    expect(tree.querySelector('[data-anchor="pack.pane.listing.head"]')!.textContent).toBe("HIERARCHY · 12 OBJECTS");
    const rows = [...tree.querySelectorAll(".row")].map((r) => r.textContent);
    expect(rows.slice(0, 2)).toEqual(["SM_Bld_Skyscraper_01  MeshFilter · MeshRenderer · MeshCollider", "├ LOD0  MeshRenderer"]);
    expect(rows).toContain("│ └ SM_Prop_Streetlight  prefab");
    expect(rows.at(-1)).toBe("  └ Door_Trigger  BoxCollider · LODSwitcher");
    expect(pane.querySelector('[data-anchor="pack.pane.stage"]')).toBeNull();

    // The engine refuses a binary prefab: the stage says so, in its words, not an error page.
    if (app) unmount(app);
    const refusal = "This prefab is saved in Unity's binary form — only a text (YAML) prefab's hierarchy is read from the archive.";
    pane = browse("SM_Bld_Skyscraper_01.prefab", { hierarchy: { guid: prefab.guid, data: null, error: refusal } });
    expect(pane.querySelector("[data-entry-listing]")).toBeNull();
    expect(pane.querySelector('[data-anchor="pack.pane.reason"]')!.textContent).toBe(refusal);

    if (app) unmount(app);
    const script = cityEntry("CameraOrbit.cs");
    pane = browse("CameraOrbit.cs", { text: { guid: script.guid, data: { ...cityText(101, script), truncated: true }, error: null } });
    const code = pane.querySelector<HTMLElement>('[data-entry-listing="text"]')!;
    expect(code.querySelector('[data-anchor="pack.pane.listing.head"]')!.textContent).toBe("C# · 18 LINES");
    expect(code.querySelector('[data-anchor="pack.pane.code.gutter"]')!.textContent!.split("\n")).toHaveLength(18);
    expect(code.querySelector('[data-anchor="pack.pane.code.text"]')!.textContent).toContain("public class CameraOrbit : MonoBehaviour");
    expect(code.textContent).toContain("Truncated at 256 KiB");
    // Read only: nothing in it is a control.
    expect(code.querySelectorAll("button, input, a, [contenteditable]")).toHaveLength(0);
  });

  describe("a model still in the archive is orbitable (designs 11)", () => {
    let contexts: FakeGl[];
    beforeEach(() => {
      contexts = [];
      const clock = manualClock();
      vi.stubGlobal("requestAnimationFrame", clock.request);
      vi.stubGlobal("cancelAnimationFrame", clock.cancel);
      vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(((type: string) => {
        if (type !== "webgl2") return null;
        const fake = fakeGl();
        contexts.push(fake);
        return fake.gl;
      }) as unknown as HTMLCanvasElement["getContext"]);
    });
    afterEach(() => {
      vi.restoreAllMocks();
      vi.unstubAllGlobals();
    });

    function show(entry: PackEntry, meshes: MeshSource | null) {
      const page = cityEntries(101, null, 0);
      const entries = { ...page, entries: page.entries.map((e) => (e.guid === entry.guid ? entry : e)) };
      render({
        browsing: { pack: UNITY_ROWS[0], tree: cityTree, entries, folder: null, offset: 0, error: null, busy: false, project: "MyRPG", initial: { shown: entry } },
        previewOf: () => "data:image/png;base64,AA==",
        meshes,
      });
      return document.querySelector<HTMLElement>(`[data-entry-preview="${entry.guid}"]`)!;
    }
    const asked: number[] = [];
    const meshes: MeshSource = {
      mesh: async (id) => {
        asked.push(id);
        return encodeLsm1(fixtureFigure());
      },
      slotTexture: async () => {
        throw new Error("unpainted");
      },
    };

    it("its asset's mesh is drawn over the still, by the asset — never extracted — and the caption says how to move it", async () => {
      asked.length = 0;
      const model = cityEntry("SM_Prop_Streetlight.fbx");
      expect(model.asset_id).not.toBeNull();
      const pane = show(model, meshes);
      const caption = () => pane.querySelector('[data-anchor="pack.pane.caption"]')!.textContent;
      expect(caption()).toBe("still · loading the 3D view");
      await vi.waitFor(() => {
        flushSync();
        expect(pane.querySelector("[data-viewer]")?.getAttribute("data-viewer")).toBe("ready");
      });
      expect(asked).toEqual([model.asset_id]);
      expect(caption()).toBe("drag to orbit · scroll zooms · double-click fits");
      expect(pane.querySelector('[data-anchor="pack.pane.stage"] img')).toBeNull();
      expect(contexts).toHaveLength(1);
    });

    it("a sealed pack's entry, no asset, is read as the entry (package_entry_mesh, designs 14) — orbited untextured, nothing asked by asset", async () => {
      asked.length = 0;
      const entryAsked: [number, string][] = [];
      const textures: number[] = [];
      const withEntries: MeshSource = {
        ...meshes,
        slotTexture: async (id) => {
          textures.push(id);
          throw new Error("unpainted");
        },
        entryMesh: async (packageId, guid) => {
          entryAsked.push([packageId, guid]);
          return encodeLsm1(fixtureFigure());
        },
      };
      const sealed = { ...cityEntry("SM_Prop_Streetlight.fbx"), asset_id: null };
      const pane = show(sealed, withEntries);
      await vi.waitFor(() => {
        flushSync();
        expect(pane.querySelector("[data-viewer]")?.getAttribute("data-viewer")).toBe("ready");
      });
      expect(entryAsked).toEqual([[UNITY_ROWS[0].id, sealed.guid]]);
      expect(asked).toEqual([]);
      expect(textures).toEqual([]);
      expect(pane.querySelector("[data-viewer]")?.getAttribute("data-painted")).toBe("0");
      expect(pane.querySelector('[data-anchor="pack.pane.caption"]')!.textContent).toBe("drag to orbit · scroll zooms · double-click fits");
    });

    it("an entry with no asset and a source that serves no entry, or no mesh source, keeps its still: no viewport, no caption", () => {
      asked.length = 0;
      const bare = { ...cityEntry("SM_Prop_Streetlight.fbx"), asset_id: null };
      let pane = show(bare, meshes);
      expect(pane.querySelector('[data-anchor="pack.pane.caption"]')).toBeNull();
      expect(pane.querySelector("[data-viewer]")).toBeNull();
      if (app) unmount(app);
      app = null;
      pane = show(cityEntry("SM_Prop_Streetlight.fbx"), null);
      expect(pane.querySelector('[data-anchor="pack.pane.caption"]')).toBeNull();
      expect(pane.querySelector('[data-anchor="pack.pane.stage"] img')).not.toBeNull();
      expect(asked).toEqual([]);
    });
  });
});
