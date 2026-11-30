// A model for the orbit viewport off the engine — the specimens' (`gallery/`) and the tests'.
//
// `encodeLsm1` writes `LSM1` the way `lodestash_ingest::mesh::encode_meshes` (+ `encode_slots`)
// lays it out, so a test of the parser reads bytes in the engine's layout, not the parser's own
// idea of it. `FIXTURE_MESHES` answers every model with one small faceted figure: no network, so
// the gallery page loads cleanly with the viewport drawn.

import type { Lsm1Mesh } from "../features/viewer3d/lsm1";
import type { MeshSource } from "../features/viewer3d/source";
import { MATERIAL_ID, MATERIAL_MAPS } from "./library";

export type MeshInput = Pick<Lsm1Mesh, "positions" | "indices"> & Partial<Pick<Lsm1Mesh, "name" | "normals" | "uvs" | "baseColor">>;

/** `meshes` as `LSM1`, with the slot trailer when `slots` is given. */
export function encodeLsm1(meshes: readonly MeshInput[], slots?: readonly number[]): ArrayBuffer {
  const parts: number[] = [];
  const bytes: Uint8Array[] = [];
  const flush = () => {
    if (parts.length) bytes.push(Uint8Array.from(parts.splice(0)));
  };
  const u32 = (v: number) => {
    flush();
    const b = new Uint8Array(4);
    new DataView(b.buffer).setUint32(0, v, true);
    bytes.push(b);
  };
  const f32s = (a: Float32Array) => {
    flush();
    const b = new Uint8Array(a.length * 4);
    const dv = new DataView(b.buffer);
    a.forEach((v, i) => dv.setFloat32(i * 4, v, true));
    bytes.push(b);
  };
  const tag = (t: string) => {
    flush();
    bytes.push(new TextEncoder().encode(t));
  };
  tag("LSM1");
  u32(meshes.length);
  for (const m of meshes) {
    const name = new TextEncoder().encode(m.name ?? "mesh");
    u32(name.length);
    flush();
    bytes.push(name);
    u32(m.positions.length / 3);
    f32s(m.positions);
    if (m.normals) {
      parts.push(1);
      u32(m.normals.length / 3);
      f32s(m.normals);
    } else parts.push(0);
    if (m.uvs) {
      parts.push(1);
      u32(m.uvs.length / 2);
      f32s(m.uvs);
    } else parts.push(0);
    u32(m.indices.length);
    flush();
    const idx = new Uint8Array(m.indices.length * 4);
    const dv = new DataView(idx.buffer);
    m.indices.forEach((v, i) => dv.setUint32(i * 4, v, true));
    bytes.push(idx);
    parts.push(...(m.baseColor ?? [200, 200, 200, 255]));
  }
  if (slots) {
    tag("SLT1");
    u32(slots.length);
    for (const s of slots) u32(s);
  }
  flush();
  const total = bytes.reduce((n, b) => n + b.length, 0);
  const out = new Uint8Array(total);
  let o = 0;
  for (const b of bytes) {
    out.set(b, o);
    o += b.length;
  }
  return out.buffer;
}

/**
 * A faceted ball on a block — a low-poly figure with a face normal per triangle (unshared vertices,
 * as a flat-shaded export arrives), in two materials.
 */
export function fixtureFigure(): MeshInput[] {
  const ball = facets((emit) => {
    const seg = 10;
    const rings = 7;
    const at = (r: number, s: number): [number, number, number] => {
      const t = (r / rings) * Math.PI;
      const p = (s / seg) * Math.PI * 2;
      return [Math.sin(t) * Math.cos(p) * 0.8, 1.6 + Math.cos(t) * 0.8, Math.sin(t) * Math.sin(p) * 0.8];
    };
    for (let r = 0; r < rings; r++) {
      for (let s = 0; s < seg; s++) {
        const a = at(r, s);
        const b = at(r + 1, s);
        const c = at(r + 1, s + 1);
        const d = at(r, s + 1);
        // At a pole two corners of the quad are one point: one triangle of the two is a sliver.
        if (r < rings - 1) emit(a, c, b);
        if (r > 0) emit(a, d, c);
      }
    }
  });
  const block = facets((emit) => {
    const v = (x: number, y: number, z: number): [number, number, number] => [x, y, z];
    const [x0, x1, y0, y1, z0, z1] = [-0.9, 0.9, 0, 0.8, -0.6, 0.6];
    const quad = (a: number[], b: number[], c: number[], d: number[]) => {
      emit(v(a[0], a[1], a[2]), v(b[0], b[1], b[2]), v(c[0], c[1], c[2]));
      emit(v(a[0], a[1], a[2]), v(c[0], c[1], c[2]), v(d[0], d[1], d[2]));
    };
    quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]);
    quad([x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]);
    quad([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]);
    quad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]);
    quad([x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]);
    quad([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]);
  });
  return [
    { name: "ball", ...ball, baseColor: [176, 124, 82, 255] },
    { name: "block", ...block, baseColor: [96, 104, 120, 255] },
  ];
}

type P = [number, number, number];

function facets(build: (emit: (a: P, b: P, c: P) => void) => void): { positions: Float32Array; normals: Float32Array; indices: Uint32Array } {
  const pos: number[] = [];
  const nor: number[] = [];
  build((a, b, c) => {
    const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    const w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    const n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
    const l = Math.hypot(n[0], n[1], n[2]) || 1;
    for (const p of [a, b, c]) {
      pos.push(...p);
      nor.push(n[0] / l, n[1] / l, n[2] / l);
    }
  });
  return { positions: Float32Array.from(pos), normals: Float32Array.from(nor), indices: Uint32Array.from({ length: pos.length / 3 }, (_, i) => i) };
}

/** A smooth ball — the material's shader ball, as `material::uv_sphere` makes it — wearing slot 0. */
export function fixtureBall(seg = 24, rings = 16): MeshInput {
  const pos: number[] = [];
  const uv: number[] = [];
  for (let r = 0; r <= rings; r++) {
    for (let s = 0; s <= seg; s++) {
      const t = (r / rings) * Math.PI;
      const p = (s / seg) * Math.PI * 2;
      pos.push(Math.sin(t) * Math.cos(p), Math.cos(t), Math.sin(t) * Math.sin(p));
      uv.push(s / seg, 1 - r / rings);
    }
  }
  const idx: number[] = [];
  for (let r = 0; r < rings; r++) {
    for (let s = 0; s < seg; s++) {
      const a = r * (seg + 1) + s;
      const b = a + seg + 1;
      idx.push(a, b, a + 1, a + 1, b, b + 1);
    }
  }
  const positions = Float32Array.from(pos);
  return { name: "material_sphere", positions, normals: Float32Array.from(pos), uvs: Float32Array.from(uv), indices: Uint32Array.from(idx), baseColor: [200, 200, 200, 255] };
}

/** An 8×8 swatch in the material's green, as a PNG — what the engine paints the ball's slot 0 with. */
async function swatch(): Promise<Blob> {
  if (typeof OffscreenCanvas === "undefined") throw new Error("no canvas to paint the fixture's swatch");
  const c = new OffscreenCanvas(8, 8);
  const x = c.getContext("2d");
  if (!x) throw new Error("no 2D context for the fixture's swatch");
  x.fillStyle = "#5f7a3c";
  x.fillRect(0, 0, 8, 8);
  x.fillStyle = "#4a6230";
  for (let i = 0; i < 8; i += 2) x.fillRect(i, (i * 3) % 8, 1, 1);
  return c.convertToBlob({ type: "image/png" });
}

/**
 * Every model is the fixture figure, no slot painted; the material (`MATERIAL_ID`) is the ball,
 * its slot 0 the swatch, and its maps `MATERIAL_MAPS`.
 */
export const FIXTURE_MESHES: MeshSource = {
  mesh: async (id) => (id === MATERIAL_ID ? encodeLsm1([fixtureBall()], [0]) : encodeLsm1(fixtureFigure())),
  slotTexture: async (id) => {
    if (id !== MATERIAL_ID) throw new Error("the fixture paints no slot");
    return swatch();
  },
  maps: async (id) => {
    if (id !== MATERIAL_ID) throw new Error("only the fixture's material has maps");
    return MATERIAL_MAPS;
  },
};
