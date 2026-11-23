// `LSM1` — the mesh the engine serves the viewer (`asset_mesh`, ENGINE-API §2), read here. The
// TypeScript half of `lodestash_ingest::mesh::encode_meshes` (+ `encode_slots`): one encoder writes
// the on-disk mesh cache and the wire, so this file and `decode_meshes` must stay in lockstep —
// drift shows up as garbled geometry, not an error, which is why the tests build their bytes the
// way the encoder lays them out and the app gate parses what the engine answers.
//
// Layout, little-endian:
//
//     "LSM1"  u32 mesh_count
//     per mesh:
//       u32 name_len, name (utf-8)
//       u32 n, n×3 f32               positions
//       u8 has_normals [u32 n, n×3 f32]
//       u8 has_uvs     [u32 n, n×2 f32]
//       u32 idx_count, idx_count u32 indices
//       4 u8                         base colour RGBA
//     optionally the slot trailer (TECH-STACK §5.3, v1 plan S08):
//     "SLT1"  u32 n, n u32           each mesh's material slot, in order
//
// The bytes are the engine's, but they are still checked before anything is allocated or drawn:
// every count is held against what is left of the buffer, an index must name a vertex the mesh
// has, and the whole is held to the triangle ceiling the engine itself serves under.

export interface Lsm1Mesh {
  name: string;
  positions: Float32Array;
  normals: Float32Array | null;
  uvs: Float32Array | null;
  indices: Uint32Array;
  /** RGBA 0–255: the flat material colour where no texture paints the slot. */
  baseColor: [number, number, number, number];
  /** The material slot this mesh wears, or null when the answer carried no slot trailer. */
  slot: number | null;
}

/**
 * The most triangles the viewer takes. The engine decimates anything above this before it serves
 * it (`MESH_DECIMATE_ABOVE`, crates/lodestash-engine/src/media.rs:28), so more is a broken
 * answer, not a big model — refused rather than handed to the GPU.
 */
export const MAX_TRIANGLES = 300_000;

/** A mesh this viewer will not draw, and why — said in Quick Look's caption. */
export class MeshRefused extends Error {
  constructor(
    message: string,
    readonly reason: "malformed" | "too_large" | "empty",
  ) {
    super(message);
    this.name = "MeshRefused";
  }
}

const MAGIC = 0x314d534c; // "LSM1" read as a little-endian u32
const SLOT_MAGIC = 0x31544c53; // "SLT1"

/** Parse `LSM1` bytes. Throws `MeshRefused` on anything short, inconsistent or over the ceiling. */
export function parseLsm1(buf: ArrayBuffer): Lsm1Mesh[] {
  const dv = new DataView(buf);
  let o = 0;
  const bad = (why: string) => new MeshRefused(`LSM1: ${why}`, "malformed");
  const need = (n: number) => {
    if (n < 0 || o + n > buf.byteLength) throw bad(`wanted ${n} bytes at ${o} of ${buf.byteLength}`);
  };
  const u32 = () => {
    need(4);
    const v = dv.getUint32(o, true);
    o += 4;
    return v;
  };
  const u8 = () => {
    need(1);
    return dv.getUint8(o++);
  };
  // A copy, which also aligns it: the source offset is rarely a multiple of four. `slice` is a
  // memcpy, so a 300k-triangle answer parses in milliseconds rather than a float at a time.
  const floats = (count: number, stride: number) => {
    const bytes = count * stride * 4;
    need(bytes);
    const out = new Float32Array(buf.slice(o, o + bytes));
    o += bytes;
    return out;
  };

  need(8);
  if (dv.getUint32(0, true) !== MAGIC) throw bad("not an LSM1 mesh");
  o = 4;
  const meshCount = u32();
  // Each mesh is at least 18 bytes; a count the buffer cannot hold is refused before the loop.
  if (meshCount * 18 > buf.byteLength - o) throw bad(`${meshCount} meshes in ${buf.byteLength} bytes`);

  const meshes: Lsm1Mesh[] = [];
  let triangles = 0;
  for (let m = 0; m < meshCount; m++) {
    const nameLen = u32();
    need(nameLen);
    const name = new TextDecoder().decode(new Uint8Array(buf, o, nameLen));
    o += nameLen;

    const vertices = u32();
    const positions = floats(vertices, 3);
    const normals = u8() === 1 ? floats(u32(), 3) : null;
    const uvs = u8() === 1 ? floats(u32(), 2) : null;
    if (normals && normals.length !== positions.length) throw bad(`mesh ${m}: ${normals.length / 3} normals for ${vertices} vertices`);
    if (uvs && uvs.length / 2 !== vertices) throw bad(`mesh ${m}: ${uvs.length / 2} uvs for ${vertices} vertices`);

    const idxCount = u32();
    if (idxCount % 3 !== 0) throw bad(`mesh ${m}: ${idxCount} indices is not whole triangles`);
    triangles += idxCount / 3;
    if (triangles > MAX_TRIANGLES) throw new MeshRefused(`over ${MAX_TRIANGLES.toLocaleString("en")} triangles`, "too_large");
    need(idxCount * 4);
    const indices = new Uint32Array(buf.slice(o, o + idxCount * 4));
    o += idxCount * 4;
    for (let i = 0; i < indices.length; i++) {
      if (indices[i] >= vertices) throw bad(`mesh ${m}: index ${indices[i]} past ${vertices} vertices`);
    }

    need(4);
    const baseColor: [number, number, number, number] = [dv.getUint8(o), dv.getUint8(o + 1), dv.getUint8(o + 2), dv.getUint8(o + 3)];
    o += 4;
    meshes.push({ name, positions, normals, uvs, indices, baseColor, slot: null });
  }
  if (triangles === 0) throw new MeshRefused("the mesh has no triangles", "empty");

  // The trailer, when the route appended one. A cache file never carries it, which is why it is a
  // trailer and not a field: bytes without it parse exactly as before.
  if (o + 8 <= buf.byteLength && dv.getUint32(o, true) === SLOT_MAGIC) {
    o += 4;
    const n = u32();
    if (n === meshes.length && o + n * 4 <= buf.byteLength) {
      for (let i = 0; i < n; i++) meshes[i].slot = dv.getUint32(o + i * 4, true);
    }
  }
  return meshes;
}

export interface Bounds {
  center: [number, number, number];
  /** The bounding sphere's radius about `center` (half the box's diagonal); never 0. */
  radius: number;
}

/** The axis-aligned box over every mesh, as a centre and the sphere that holds it — what fit frames. */
export function bounds(meshes: readonly Lsm1Mesh[]): Bounds {
  let minX = Infinity,
    minY = Infinity,
    minZ = Infinity,
    maxX = -Infinity,
    maxY = -Infinity,
    maxZ = -Infinity;
  for (const m of meshes) {
    const p = m.positions;
    for (let i = 0; i < p.length; i += 3) {
      const x = p[i],
        y = p[i + 1],
        z = p[i + 2];
      // A NaN vertex (a broken export) must not poison the frame: it is skipped here, and drawn
      // wherever the GPU puts it.
      if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z)) continue;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
      if (z < minZ) minZ = z;
      if (z > maxZ) maxZ = z;
    }
  }
  if (!Number.isFinite(minX)) return { center: [0, 0, 0], radius: 1 };
  const center: [number, number, number] = [(minX + maxX) / 2, (minY + maxY) / 2, (minZ + maxZ) / 2];
  const radius = Math.hypot(maxX - minX, maxY - minY, maxZ - minZ) / 2;
  return { center, radius: radius > 0 ? radius : 1 };
}

/** How many triangles the meshes hold. */
export const triangleCount = (meshes: readonly Lsm1Mesh[]) => meshes.reduce((n, m) => n + m.indices.length / 3, 0);
