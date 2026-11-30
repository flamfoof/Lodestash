// What the orbit viewport reads and what it reports — the part of `features/viewer3d` that is in
// the Library's bundle. The viewport itself (`Viewer3D.svelte`, with the renderer, the camera and
// the `LSM1` parser) is one chunk, loaded the first time Quick Look shows a model.

import { ApiError, type Client } from "../../api/client";
import type { MaterialMaps } from "../../api/generated";

/**
 * Where a model's bytes come from: the engine's `asset_mesh` and `asset_slot_texture` (ENGINE-API
 * §2), or a fixture. Each read is cancelled through `signal` when the viewer moves on. A material's
 * mesh is its shader ball, slot 0 its albedo; `maps` names every map it declares.
 */
export interface MeshSource {
  /** The model's geometry as `LSM1`. */
  mesh(id: number, signal: AbortSignal): Promise<ArrayBuffer>;
  /** The image one material slot is painted with. */
  slotTexture(id: number, slot: number, signal: AbortSignal): Promise<Blob>;
  /** A material's texture maps (`asset_material_maps`); absent where nothing names them. */
  maps?(id: number, signal: AbortSignal): Promise<MaterialMaps>;
  /**
   * A model entry of a pack, never extracted, as `LSM1` (`package_entry_mesh`, designs 14 §3) —
   * the pack browser's orbit view of an entry that is no asset. Absent where nothing serves one.
   */
  entryMesh?(packageId: number, guid: string, signal: AbortSignal): Promise<ArrayBuffer>;
}

/** Why an entry's slots stay their flat colour: a slot is painted from the catalog's graph. */
export const ENTRY_UNTEXTURED = "A pack entry not yet extracted is drawn untextured — its textures are found once it is an asset.";

/**
 * The viewport's source for one model entry of a sealed pack (designs 14 §3): its mesh read out
 * of the archive by `package_entry_mesh`, and no texture — a slot is painted from the catalog's
 * graph, which only an asset has, so every slot keeps its flat colour. Null when `meshes` serves
 * no entry.
 */
export function entrySource(meshes: MeshSource, packageId: number, guid: string): MeshSource | null {
  const read = meshes.entryMesh;
  if (!read) return null;
  return {
    mesh: (_id, signal) => read(packageId, guid, signal),
    slotTexture: () => Promise.reject(new ApiError("not_found", ENTRY_UNTEXTURED, 404, "client")),
  };
}

/**
 * How often a read the engine answered `busy` is asked again, and the first wait (each wait is
 * longer by as much): a model still inside its pack is pulled under the engine's two heavy-work
 * slots (ENGINE-API §8.2), and a model with more slots than that asks for more at once — the rest
 * wait their turn rather than go unpainted.
 */
export const BUSY_RETRIES = 6;
export const BUSY_WAIT_MS = 250;

/** `read()`, asked again while the engine answers `busy`; any other answer is final. */
export async function whenFree<T>(read: () => Promise<T>, signal: AbortSignal, wait = BUSY_WAIT_MS): Promise<T> {
  for (let attempt = 0; ; attempt++) {
    try {
      return await read();
    } catch (e) {
      if (!(e instanceof ApiError) || e.code !== "busy" || attempt >= BUSY_RETRIES || signal.aborted) throw e;
    }
    await new Promise<void>((resolve) => {
      const done = () => {
        clearTimeout(timer);
        resolve();
      };
      const timer = setTimeout(() => {
        signal.removeEventListener("abort", done);
        resolve();
      }, wait * (attempt + 1));
      signal.addEventListener("abort", done, { once: true });
    });
    if (signal.aborted) throw new ApiError("aborted", "The request was cancelled.", 0, "aborted");
  }
}

/** The engine's byte routes and a material's maps, through the app's client. */
export function engineMeshes(client: Client): MeshSource {
  return {
    mesh: (id, signal) => whenFree(async () => (await client.call("asset_mesh", { id }, { signal })).data.arrayBuffer(), signal),
    slotTexture: (id, slot, signal) => whenFree(async () => (await client.call("asset_slot_texture", { id, slot }, { signal })).data, signal),
    maps: async (id, signal) => (await client.call("asset_material_maps", { id }, { signal })).data,
    entryMesh: (packageId, guid, signal) =>
      whenFree(async () => (await client.call("package_entry_mesh", { package_id: packageId, guid }, { signal })).data.arrayBuffer(), signal),
  };
}

/** What the viewport is doing — Quick Look words its caption from it. */
export type ViewerStatus =
  | { state: "loading" }
  /** `settled`: every slot's texture has landed or been given up on — `painted` is final. */
  | { state: "ready"; triangles: number; slots: number; painted: number; settled: boolean }
  | { state: "failed"; why: string };
