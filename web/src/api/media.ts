// Where an asset's bytes are: `/v1/assets/{id}/{thumb,preview,mesh,slottex/{slot},file}` (spec §6
// "Bytes"; plan P3 Task 3.4). These are URLs for `<img src>`, `<audio src>` and the 3D viewer, not
// calls: the browser fetches them with the session cookie, and the server's `ETag` keeps them fresh.
//
// An answered asset already carries the two a card needs — `preview_url` (its `/thumb`, or null
// when there is nothing to draw) and `file_url` — and those are used as given. The builders here
// are for what an answer does not carry: a model's mesh and slot textures, and the rendered
// preview. Each path is the operation catalog's (`OPERATIONS`), so a route that moves fails here.

import { OPERATIONS } from "./generated";

type ByteOp = { [N in keyof typeof OPERATIONS]: (typeof OPERATIONS)[N]["bytes"] extends true ? N : never }[keyof typeof OPERATIONS];

const natural = (what: string, n: number) => {
  if (!Number.isSafeInteger(n) || n < 0) throw new RangeError(`not ${what}: ${n}`);
  return String(n);
};

/** `op`'s path with its `{field}`s filled. */
function path(op: ByteOp, fields: Record<string, string>): string {
  return OPERATIONS[op].path.replace(/\{(\w+)\}/g, (_, name: string) => fields[name]);
}

const asset = (op: ByteOp) => (id: number) => path(op, { id: natural("an asset id", id) });

export const media = {
  /** The grid's thumbnail (`asset_thumb`) — what `preview_url` is, when an asset has one. */
  thumb: asset("asset_thumb"),
  /** A rendered preview image (`get_asset_preview`). */
  preview: asset("get_asset_preview"),
  /** The 3D viewer's mesh (`asset_mesh`). */
  mesh: asset("asset_mesh"),
  /** One material slot's texture, for the 3D viewer (`asset_slot_texture`, ADR-0019). */
  slotTexture: (id: number, slot: number) => path("asset_slot_texture", { id: natural("an asset id", id), slot: natural("a slot", slot) }),
  /** The source file's bytes (`asset_file`) — what `file_url` is. */
  file: asset("asset_file"),
  /**
   * A `.unitypackage` entry's picture before it is extracted (`package_entry_preview`): a 512 px
   * PNG of an image or texture entry; anything else is refused (404).
   */
  entryPreview: (packageId: number, guid: string) => path("package_entry_preview", { package_id: natural("a package id", packageId), guid: encodeURIComponent(guid) }),
  /**
   * A `.unitypackage` sound entry's own bytes before it is extracted (`package_entry_audio`) —
   * an `<audio src>`, with `Range`; anything that is not a sound is refused (404).
   */
  entryAudio: (packageId: number, guid: string) => path("package_entry_audio", { package_id: natural("a package id", packageId), guid: encodeURIComponent(guid) }),
} as const;
