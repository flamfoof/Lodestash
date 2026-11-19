// Where an asset's bytes are: `/v1/assets/{id}/{thumb,preview,mesh,slottex/{slot},file}` (spec §6
// "Bytes"; plan P3 Task 3.4). These are URLs for `<img src>`, `<audio src>` and the 3D viewer, not
// calls: the browser fetches them with the session cookie, and the server's `ETag` keeps them fresh.
// Building them here keeps the paths in one place, encoded the way `wire.ts` encodes a segment.

import { percentEncode } from "./wire";

export type PreviewKind = "auto" | "thumbnail" | "model_views" | "text";

const asset = (id: number) => {
  if (!Number.isSafeInteger(id) || id < 0) throw new RangeError(`not an asset id: ${id}`);
  return `/v1/assets/${id}`;
};

export const media = {
  /** The grid's thumbnail. */
  thumb: (id: number) => `${asset(id)}/thumb`,
  /** A rendered preview (ENGINE-API §8.2 `kind`; the server's default is `auto`). */
  preview: (id: number, kind?: PreviewKind) => `${asset(id)}/preview${kind ? `?kind=${percentEncode(kind)}` : ""}`,
  /** The 3D viewer's mesh. */
  mesh: (id: number) => `${asset(id)}/mesh`,
  /** One material slot's texture, for the 3D viewer (ADR-0019). */
  slotTexture: (id: number, slot: string | number) => {
    const s = String(slot);
    if (s === "" || s === "." || s === "..") throw new RangeError(`not a slot: ${JSON.stringify(s)}`);
    return `${asset(id)}/slottex/${percentEncode(s)}`;
  },
  /** The source file's bytes. */
  file: (id: number) => `${asset(id)}/file`,
} as const;
