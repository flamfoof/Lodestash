// Why there is no 3D view — the caption's words for each way a load ends without a model drawn.

import { ApiError } from "../../api/client";
import { MeshRefused } from "./lsm1";

/** Why there is no 3D view, in the caption's words, from what the load threw. */
export function whyNoView(e: unknown): string {
  if (e instanceof ApiError) {
    if (e.code === "not_local") return "the file is not on this machine";
    if (e.code === "not_found") return "no mesh could be read from this file";
    // A model still inside its pack (ENGINE-API §8.2): read out of the archive within bounds.
    if (e.code === "too_large") return "it is too large to read out of its pack";
    if (e.code === "busy") return "the app is busy reading other archives — look again shortly";
    if (e.code === "deadline_exceeded") return "reading it out of its pack took too long — look again shortly";
    if (e.code === "archive_missing") return "its pack's archive is not where it was";
    if (e.code === "source_changed") return "its pack's archive changed since it was read — Sync the pack";
    if (e.code === "asset_too_large") return "it is too large to read out of its pack";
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
