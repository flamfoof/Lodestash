// Why there is no 3D view — the caption's words for each way a load ends without a model drawn.

import { ApiError } from "../../api/client";
import { MeshRefused } from "./lsm1";

/** Why there is no 3D view, in the caption's words, from what the load threw. */
export function whyNoView(e: unknown): string {
  if (e instanceof ApiError) {
    if (e.code === "not_local") return "the file is not on this machine";
    if (e.code === "not_found") return "no mesh could be read from this file";
    if (e.kind === "network") return "the app did not answer";
    return "the mesh could not be loaded";
  }
  if (e instanceof MeshRefused) {
    if (e.reason === "too_large") return e.message;
    if (e.reason === "empty") return "the mesh has no triangles";
    return "the mesh answer was malformed";
  }
  return "the mesh could not be loaded";
}

export const NO_WEBGL = "WebGL2 is unavailable here";
export const CONTEXT_LOST = "the GPU dropped the 3D view";
