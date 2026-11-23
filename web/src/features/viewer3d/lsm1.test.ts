import { describe, expect, it } from "vitest";
import { encodeLsm1, fixtureFigure } from "../../fixtures/mesh";
import { MAX_TRIANGLES, MeshRefused, bounds, parseLsm1, triangleCount } from "./lsm1";

const tri = {
  name: "tri",
  positions: Float32Array.from([0, 0, 0, 1, 0, 0, 0, 2, 0]),
  normals: Float32Array.from([0, 0, 1, 0, 0, 1, 0, 0, 1]),
  uvs: Float32Array.from([0, 0, 1, 0, 0, 1]),
  indices: Uint32Array.from([0, 1, 2]),
  baseColor: [10, 20, 30, 255] as [number, number, number, number],
};

const refusal = (fn: () => unknown) => {
  try {
    fn();
  } catch (e) {
    return e as MeshRefused;
  }
  throw new Error("parsed");
};

describe("parseLsm1 — the engine's layout", () => {
  it("reads what the encoder wrote: names, attributes, indices, colour", () => {
    const [m] = parseLsm1(encodeLsm1([tri]));
    expect(m.name).toBe("tri");
    expect([...m.positions]).toEqual([...tri.positions]);
    expect([...m.normals!]).toEqual([...tri.normals]);
    expect([...m.uvs!]).toEqual([...tri.uvs]);
    expect([...m.indices]).toEqual([0, 1, 2]);
    expect(m.baseColor).toEqual([10, 20, 30, 255]);
    expect(m.slot).toBeNull();
  });

  it("absent normals and uvs read as null", () => {
    const [m] = parseLsm1(encodeLsm1([{ positions: tri.positions, indices: tri.indices }]));
    expect(m.normals).toBeNull();
    expect(m.uvs).toBeNull();
  });

  it("the slot trailer names each mesh's material slot; one that does not match the count is ignored", () => {
    const figure = fixtureFigure();
    expect(parseLsm1(encodeLsm1(figure, [3, 7])).map((m) => m.slot)).toEqual([3, 7]);
    expect(parseLsm1(encodeLsm1(figure, [3])).map((m) => m.slot)).toEqual([null, null]);
  });

  it("counts the triangles", () => {
    expect(triangleCount(parseLsm1(encodeLsm1(fixtureFigure())))).toBe(fixtureFigure().reduce((n, m) => n + m.indices.length / 3, 0));
  });
});

describe("parseLsm1 — refuses before it allocates or draws", () => {
  it("a buffer that is not LSM1", () => {
    expect(refusal(() => parseLsm1(new TextEncoder().encode("PNG!....").buffer)).reason).toBe("malformed");
  });

  it("a truncated buffer, at any cut", () => {
    const whole = encodeLsm1([tri]);
    for (const cut of [4, 9, 20, 40, whole.byteLength - 1]) {
      const e = refusal(() => parseLsm1(whole.slice(0, cut)));
      expect(e).toBeInstanceOf(MeshRefused);
      expect(e.reason).toBe("malformed");
    }
  });

  it("a mesh count the buffer cannot hold", () => {
    const bytes = new Uint8Array(encodeLsm1([tri]));
    new DataView(bytes.buffer).setUint32(4, 0xffffffff, true);
    expect(refusal(() => parseLsm1(bytes.buffer)).message).toMatch(/meshes in/);
  });

  it("an index past the vertices", () => {
    expect(refusal(() => parseLsm1(encodeLsm1([{ ...tri, indices: Uint32Array.from([0, 1, 3]) }]))).message).toMatch(/index 3 past 3 vertices/);
  });

  it("indices that are not whole triangles", () => {
    expect(refusal(() => parseLsm1(encodeLsm1([{ ...tri, indices: Uint32Array.from([0, 1]) }]))).message).toMatch(/whole triangles/);
  });

  it("normals that do not match the vertices", () => {
    expect(refusal(() => parseLsm1(encodeLsm1([{ ...tri, normals: Float32Array.from([0, 0, 1]) }]))).reason).toBe("malformed");
  });

  it("no triangles at all", () => {
    expect(refusal(() => parseLsm1(encodeLsm1([{ positions: tri.positions, indices: new Uint32Array() }]))).reason).toBe("empty");
  });

  it(`more than the engine ever serves (${MAX_TRIANGLES.toLocaleString("en")} triangles), across meshes`, () => {
    const half = Uint32Array.from({ length: (MAX_TRIANGLES / 2 + 1) * 3 }, () => 0);
    const e = refusal(() => parseLsm1(encodeLsm1([{ ...tri, indices: half }, { ...tri, indices: half }])));
    expect(e.reason).toBe("too_large");
    expect(e.message).toBe("over 300,000 triangles");
  });
});

describe("bounds", () => {
  it("the box's centre and the sphere through its corners", () => {
    const b = bounds(parseLsm1(encodeLsm1([tri])));
    expect(b.center).toEqual([0.5, 1, 0]);
    expect(b.radius).toBeCloseTo(Math.hypot(1, 2, 0) / 2);
  });

  it("a NaN vertex does not poison the frame; nothing at all frames a unit sphere", () => {
    const b = bounds(parseLsm1(encodeLsm1([{ ...tri, positions: Float32Array.from([0, 0, 0, 2, 0, 0, NaN, 0, 0]) }])));
    expect(b.center).toEqual([1, 0, 0]);
    expect(bounds([])).toEqual({ center: [0, 0, 0], radius: 1 });
  });
});
