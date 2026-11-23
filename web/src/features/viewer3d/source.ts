// What the orbit viewport reads and what it reports — the part of `features/viewer3d` that is in
// the Library's bundle. The viewport itself (`Viewer3D.svelte`, with the renderer, the camera and
// the `LSM1` parser) is one chunk, loaded the first time Quick Look shows a model.

import type { Client } from "../../api/client";

/**
 * Where a model's bytes come from: the engine's `asset_mesh` and `asset_slot_texture` (ENGINE-API
 * §2), or a fixture. Each read is cancelled through `signal` when the viewer moves on.
 */
export interface MeshSource {
  /** The model's geometry as `LSM1`. */
  mesh(id: number, signal: AbortSignal): Promise<ArrayBuffer>;
  /** The image one material slot is painted with. */
  slotTexture(id: number, slot: number, signal: AbortSignal): Promise<Blob>;
}

/** The engine's two byte routes, through the app's client. */
export function engineMeshes(client: Client): MeshSource {
  return {
    mesh: async (id, signal) => {
      const blob = (await client.call("asset_mesh", { id }, { signal })).data;
      return blob.arrayBuffer();
    },
    slotTexture: async (id, slot, signal) => (await client.call("asset_slot_texture", { id, slot }, { signal })).data,
  };
}

/** What the viewport is doing — Quick Look words its caption from it. */
export type ViewerStatus =
  | { state: "loading" }
  | { state: "ready"; triangles: number; slots: number; painted: number }
  | { state: "failed"; why: string };
