// The orbit camera: where the eye is, as yaw / pitch / distance about a target, and the two
// matrices the renderer needs. Pure arithmetic — no GL — so the viewer's feel is tested without a
// GPU.
//
// The constants are v1's (`viewer3d.ts` on `main`, which mirrored the egui viewport): 0.01 rad per
// pixel dragged, pitch held inside ±1.54 rad so the view never flips over a pole, exponential
// zoom held to 0.05–40 × the model's radius. The home view is v1's three-quarter view, the angle
// the thumbnails are drawn from, so opening the viewer does not jump away from the pre-render.

import type { Bounds } from "./lsm1";

export const FOV_Y = Math.PI / 4;
export const DRAG_RAD_PER_PX = 0.01;
export const PITCH_LIMIT = 1.54;
/** Zoom per unit of wheel delta: one 100-unit notch is about 18 %. */
export const ZOOM_PER_DELTA = 0.002;
export const DIST_MIN_FACTOR = 0.05;
export const DIST_MAX_FACTOR = 40;
/** One arrow press: 7.5° of orbit. */
export const KEY_ORBIT_RAD = Math.PI / 24;
/** One Shift+arrow press pans this share of the view's height. */
export const KEY_PAN_SHARE = 0.05;
/** One + or − press: the wheel delta of one notch. */
export const KEY_ZOOM_DELTA = 120;

export const HOME_YAW = 0.9;
export const HOME_PITCH = 0.45;
/** Room left around the model's bounding sphere when fitting it. */
const FIT_MARGIN = 1.08;

export type Vec3 = [number, number, number];
export type Mat4 = Float32Array;

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** The distance at which a sphere of `radius` fills the narrower of the view's two angles. */
export function fitDistance(radius: number, aspect: number): number {
  const fovX = 2 * Math.atan(Math.tan(FOV_Y / 2) * aspect);
  const fov = Math.min(FOV_Y, fovX);
  return (radius / Math.sin(fov / 2)) * FIT_MARGIN;
}

export class OrbitCamera {
  yaw = HOME_YAW;
  pitch = HOME_PITCH;
  dist = 3;
  /** The target's offset from the model's centre (panning). */
  pan: Vec3 = [0, 0, 0];
  center: Vec3 = [0, 0, 0];
  radius = 1;

  /** Frame `b`: the home angle, no pan, the whole model in view at `aspect`. */
  frame(b: Bounds, aspect: number) {
    this.center = [...b.center];
    this.radius = b.radius;
    this.fit(aspect);
  }

  /** Back to the home view of whatever is framed. */
  fit(aspect: number) {
    this.yaw = HOME_YAW;
    this.pitch = HOME_PITCH;
    this.pan = [0, 0, 0];
    this.dist = clamp(fitDistance(this.radius, aspect > 0 ? aspect : 1), this.radius * DIST_MIN_FACTOR, this.radius * DIST_MAX_FACTOR);
  }

  /** Turn by angles, in radians; pitch stays inside the poles. */
  orbitBy(dYaw: number, dPitch: number) {
    this.yaw += dYaw;
    this.pitch = clamp(this.pitch + dPitch, -PITCH_LIMIT, PITCH_LIMIT);
  }

  /** A drag of `dx`, `dy` pixels. */
  orbit(dx: number, dy: number) {
    this.orbitBy(dx * DRAG_RAD_PER_PX, dy * DRAG_RAD_PER_PX);
  }

  /** A wheel delta: positive is toward the model. */
  zoom(delta: number) {
    this.dist = clamp(this.dist * Math.exp(-delta * ZOOM_PER_DELTA), this.radius * DIST_MIN_FACTOR, this.radius * DIST_MAX_FACTOR);
  }

  /**
   * Slide the view by `dx`, `dy` pixels of a view `heightPx` tall: the model follows the pointer,
   * at the depth of the target. Held within the zoom-out limit of the centre, so the model can
   * always be found again (and `fit` brings it back at once).
   */
  panBy(dx: number, dy: number, heightPx: number) {
    const perPx = (2 * this.dist * Math.tan(FOV_Y / 2)) / Math.max(1, heightPx);
    const { right, up } = this.basis();
    const next: Vec3 = [0, 1, 2].map((i) => this.pan[i] - right[i] * dx * perPx + up[i] * dy * perPx) as Vec3;
    const len = Math.hypot(...next);
    const max = this.radius * DIST_MAX_FACTOR;
    this.pan = len > max ? (next.map((v) => (v * max) / len) as Vec3) : next;
  }

  target(): Vec3 {
    return [this.center[0] + this.pan[0], this.center[1] + this.pan[1], this.center[2] + this.pan[2]];
  }

  eye(): Vec3 {
    const t = this.target();
    const cp = Math.cos(this.pitch);
    return [t[0] + this.dist * cp * Math.sin(this.yaw), t[1] + this.dist * Math.sin(this.pitch), t[2] + this.dist * cp * Math.cos(this.yaw)];
  }

  /** The camera's right and up directions in the world. */
  basis(): { right: Vec3; up: Vec3 } {
    const v = this.view();
    return { right: [v[0], v[4], v[8]], up: [v[1], v[5], v[9]] };
  }

  view(): Mat4 {
    return lookAt(this.eye(), this.target(), [0, 1, 0]);
  }

  projection(aspect: number): Mat4 {
    // Near and far follow the model's size: the zoom and pan limits keep every point of it inside.
    return perspective(FOV_Y, aspect > 0 ? aspect : 1, this.radius * 0.01, this.radius * 100);
  }

  /** Projection × view, for `aspect` (width over height). */
  matrix(aspect: number): Mat4 {
    return multiply(this.projection(aspect), this.view());
  }
}

// ---- column-major mat4, as GL takes it ----

export function perspective(fovY: number, aspect: number, near: number, far: number): Mat4 {
  const f = 1 / Math.tan(fovY / 2);
  const m = new Float32Array(16);
  m[0] = f / aspect;
  m[5] = f;
  m[10] = (far + near) / (near - far);
  m[11] = -1;
  m[14] = (2 * far * near) / (near - far);
  return m;
}

export function lookAt(eye: Vec3, target: Vec3, up: Vec3): Mat4 {
  const z = normalize(sub(eye, target));
  const x = normalize(cross(up, z));
  const y = cross(z, x);
  const m = new Float32Array(16);
  m[0] = x[0];
  m[4] = x[1];
  m[8] = x[2];
  m[1] = y[0];
  m[5] = y[1];
  m[9] = y[2];
  m[2] = z[0];
  m[6] = z[1];
  m[10] = z[2];
  m[12] = -dot(x, eye);
  m[13] = -dot(y, eye);
  m[14] = -dot(z, eye);
  m[15] = 1;
  return m;
}

export function multiply(a: Mat4, b: Mat4): Mat4 {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
    }
  }
  return o;
}

/** `m` × (x, y, z, 1), divided through by w: where a world point lands in clip space. */
export function project(m: Mat4, p: Vec3): Vec3 {
  const x = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
  const y = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
  const z = m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14];
  const w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15];
  return [x / w, y / w, z / w];
}

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const normalize = (v: Vec3): Vec3 => {
  const l = Math.hypot(v[0], v[1], v[2]) || 1;
  return [v[0] / l, v[1] / l, v[2] / l];
};
