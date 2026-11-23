import { describe, expect, it } from "vitest";
import { DIST_MAX_FACTOR, DIST_MIN_FACTOR, HOME_PITCH, HOME_YAW, OrbitCamera, PITCH_LIMIT, project, type Vec3 } from "./camera";

const framed = (aspect = 440 / 420) => {
  const c = new OrbitCamera();
  c.frame({ center: [10, 5, -3], radius: 2 }, aspect);
  return c;
};

/** Points on the bounding sphere, every 30° — what "the whole model is in view" is held against. */
function sphere(center: Vec3, r: number): Vec3[] {
  const out: Vec3[] = [];
  for (let t = 0; t <= 180; t += 30) {
    for (let p = 0; p < 360; p += 30) {
      const a = (t * Math.PI) / 180;
      const b = (p * Math.PI) / 180;
      out.push([center[0] + r * Math.sin(a) * Math.cos(b), center[1] + r * Math.cos(a), center[2] + r * Math.sin(a) * Math.sin(b)]);
    }
  }
  return out;
}

const inView = (c: OrbitCamera, aspect: number, points: Vec3[]) => points.every((p) => project(c.matrix(aspect), p).every((v) => Math.abs(v) <= 1));

describe("OrbitCamera", () => {
  it("fit frames the whole bounding sphere, at the home angle, in a wide and a tall view", () => {
    for (const aspect of [440 / 420, 2.5, 0.4]) {
      const c = framed(aspect);
      expect([c.yaw, c.pitch]).toEqual([HOME_YAW, HOME_PITCH]);
      expect(inView(c, aspect, sphere([10, 5, -3], 2))).toBe(true);
    }
  });

  it("orbits about the model's centre, not the world's origin", () => {
    const c = framed();
    const d0 = Math.hypot(...c.eye().map((v, i) => v - c.center[i]));
    c.orbit(120, -40);
    const d1 = Math.hypot(...c.eye().map((v, i) => v - c.center[i]));
    expect(d1).toBeCloseTo(d0);
    expect(c.yaw).toBeCloseTo(HOME_YAW + 1.2);
  });

  it("pitch stops short of the poles", () => {
    const c = framed();
    c.orbit(0, 10_000);
    expect(c.pitch).toBe(PITCH_LIMIT);
    c.orbit(0, -20_000);
    expect(c.pitch).toBe(-PITCH_LIMIT);
  });

  it("zoom is held between 0.05 and 40 × the radius", () => {
    const c = framed();
    c.zoom(1e6);
    expect(c.dist).toBeCloseTo(2 * DIST_MIN_FACTOR);
    c.zoom(-1e6);
    expect(c.dist).toBeCloseTo(2 * DIST_MAX_FACTOR);
  });

  it("a pan moves the model with the pointer, and fit brings it back", () => {
    const c = framed();
    const before = project(c.matrix(1), c.center);
    c.panBy(50, 0, 420);
    const after = project(c.matrix(1), c.center);
    expect(after[0]).toBeGreaterThan(before[0]); // dragged right: the model went right
    expect(Math.abs(after[1] - before[1])).toBeLessThan(1e-6);
    c.fit(1);
    expect(c.pan).toEqual([0, 0, 0]);
  });

  it("a pan cannot lose the model past the zoom-out limit", () => {
    const c = framed();
    for (let i = 0; i < 100; i++) c.panBy(10_000, 10_000, 100);
    expect(Math.hypot(...c.pan)).toBeLessThanOrEqual(2 * DIST_MAX_FACTOR + 1e-9);
  });
});
