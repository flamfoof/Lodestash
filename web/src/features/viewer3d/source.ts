// What the orbit viewport reads and what it reports — the part of `features/viewer3d` that is in
// the Library's bundle. The renderer itself (`renderer.ts`, with the camera and the `LSM1` parser)
// is loaded on first use.

import { ApiError, type Client } from "../../api/client";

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

/** Why there is no 3D view, in the caption's words, from what the load threw. */
export function whyNoView(e: unknown): string {
  if (e instanceof ApiError) {
    if (e.code === "not_local") return "the file is not on this machine";
    if (e.code === "not_found") return "no mesh could be read from this file";
    if (e.kind === "network") return "the app did not answer";
    return "the mesh could not be loaded";
  }
  // `MeshRefused` lives in the lazily loaded chunk; it is recognised by name, not by class.
  if (e instanceof Error && e.name === "MeshRefused") {
    const reason = (e as Error & { reason?: string }).reason;
    if (reason === "too_large") return e.message;
    if (reason === "empty") return "the mesh has no triangles";
    return "the mesh answer was malformed";
  }
  return "the mesh could not be loaded";
}

// The viewport's keys. Here rather than beside the camera so the Library's bundle carries three
// numbers, not the camera.
/** One arrow press: 7.5° of orbit. */
export const KEY_ORBIT_RAD = Math.PI / 24;
/** One Shift+arrow press pans this share of the view's height. */
export const KEY_PAN_SHARE = 0.05;
/** One + or − press: the wheel delta of one notch. */
export const KEY_ZOOM_DELTA = 120;

export const NO_WEBGL = "WebGL2 is unavailable here";
export const CONTEXT_LOST = "the GPU dropped the 3D view";
