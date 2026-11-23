// The orbit viewport's renderer (TECH-STACK §5.3): hand-rolled WebGL2, no dependency. One Lambert
// program, the orbit camera, one albedo texture per material slot. Loaded lazily — this module and
// what it imports are their own chunk, fetched the first time Quick Look shows a model, so the
// Library's bundle does not carry a GPU path it may never use.
//
// **On demand, never a loop.** Nothing draws until something changes: `invalidate()` asks for one
// animation frame and any number of changes before it coalesce into that one draw. A still model
// costs the GPU nothing.
//
// **Everything it makes, it frees.** Each buffer, vertex array, texture, shader and the program is
// tracked and deleted on `dispose()`, which then gives the context back (`WEBGL_lose_context`) —
// browsers keep only a handful of live contexts, and a Quick Look opened a hundred times must not
// hold a hundred.
//
// Shading matches `lodestash_ingest::render3d`: Lambert over the flat material colour with a
// fill floor, the slot's albedo sampled nearest-neighbour where one paints it — so the viewer and
// the thumbnails agree about what a model looks like.

import { OrbitCamera } from "./camera";
import { bounds, type Lsm1Mesh } from "./lsm1";

export { parseLsm1, MeshRefused, triangleCount, MAX_TRIANGLES } from "./lsm1";

const VERT = `#version 300 es
in vec3 a_pos;
in vec3 a_normal;
in vec2 a_uv;
uniform mat4 u_mvp;
out vec3 v_normal;
out vec2 v_uv;
void main() {
  v_normal = a_normal;
  v_uv = a_uv;
  gl_Position = u_mvp * vec4(a_pos, 1.0);
}`;

const FRAG = `#version 300 es
precision mediump float;
in vec3 v_normal;
in vec2 v_uv;
uniform vec4 u_base;
uniform sampler2D u_tex;
uniform bool u_has_tex;
out vec4 outColor;
void main() {
  // render3d's light: a key over the shoulder and a fill floor, so the unlit side reads as form
  // rather than going black. Two-sided: an open mesh seen from inside still shades.
  vec3 n = normalize(gl_FrontFacing ? v_normal : -v_normal);
  float lambert = max(dot(n, normalize(vec3(0.4, 0.8, 0.6))), 0.0);
  float shade = 0.35 + 0.65 * lambert;
  vec4 base = u_has_tex ? texture(u_tex, v_uv) : u_base;
  outColor = vec4(base.rgb * shade, 1.0);
}`;

/** The animation-frame pair, injectable so a test can step frames by hand. */
export interface FrameClock {
  request(cb: () => void): number;
  cancel(handle: number): void;
}

const windowClock: FrameClock = {
  request: (cb) => requestAnimationFrame(cb),
  cancel: (h) => cancelAnimationFrame(h),
};

interface Batch {
  slot: number | null;
  vao: WebGLVertexArrayObject;
  buffers: WebGLBuffer[];
  count: number;
  base: [number, number, number, number];
}

export interface RendererOptions {
  clock?: FrameClock;
  /** The device-pixel ratio to draw at, capped at 2 (default: the window's). */
  pixelRatio?: () => number;
}

/**
 * Open a WebGL2 context on `canvas` and build the program. Null when the browser has no WebGL2
 * (or refuses a context): the caller falls back to the still picture.
 */
export function createRenderer(canvas: HTMLCanvasElement, options: RendererOptions = {}): Renderer | null {
  let gl: WebGL2RenderingContext | null = null;
  try {
    // `preserveDrawingBuffer` keeps the last frame readable — the app gate reads pixels back to
    // know something was drawn; the cost is one copy per drawn frame, and frames are drawn only on
    // change. Alpha: the stage's own colour shows behind the model (`--ls-viewer`), no literal here.
    gl = canvas.getContext("webgl2", { antialias: true, alpha: true, premultipliedAlpha: true, preserveDrawingBuffer: true, powerPreference: "low-power" });
  } catch {
    gl = null;
  }
  if (!gl) return null;
  try {
    return new Renderer(canvas, gl, options);
  } catch {
    // A context that cannot compile two small shaders is no context: give it back, fall back.
    gl.getExtension("WEBGL_lose_context")?.loseContext();
    return null;
  }
}

export class Renderer {
  readonly camera = new OrbitCamera();
  #gl: WebGL2RenderingContext;
  #canvas: HTMLCanvasElement;
  #clock: FrameClock;
  #pixelRatio: () => number;
  #program: WebGLProgram;
  #shaders: WebGLShader[];
  #loc: { pos: number; normal: number; uv: number; mvp: WebGLUniformLocation | null; base: WebGLUniformLocation | null; tex: WebGLUniformLocation | null; hasTex: WebGLUniformLocation | null };
  #batches: Batch[] = [];
  #textures = new Map<number, WebGLTexture>();
  #frame: number | null = null;
  #disposed = false;
  /** Frames drawn — what a test reads to know a change drew once, not once per change. */
  frames = 0;

  constructor(canvas: HTMLCanvasElement, gl: WebGL2RenderingContext, options: RendererOptions = {}) {
    this.#canvas = canvas;
    this.#gl = gl;
    this.#clock = options.clock ?? windowClock;
    this.#pixelRatio = options.pixelRatio ?? (() => (typeof devicePixelRatio === "number" ? devicePixelRatio : 1));
    const vs = compile(gl, gl.VERTEX_SHADER, VERT);
    const fs = compile(gl, gl.FRAGMENT_SHADER, FRAG);
    const p = gl.createProgram();
    if (!p) throw new Error("no program");
    gl.attachShader(p, vs);
    gl.attachShader(p, fs);
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      const why = gl.getProgramInfoLog(p);
      gl.deleteProgram(p);
      gl.deleteShader(vs);
      gl.deleteShader(fs);
      throw new Error(`link: ${why}`);
    }
    this.#program = p;
    this.#shaders = [vs, fs];
    this.#loc = {
      pos: gl.getAttribLocation(p, "a_pos"),
      normal: gl.getAttribLocation(p, "a_normal"),
      uv: gl.getAttribLocation(p, "a_uv"),
      mvp: gl.getUniformLocation(p, "u_mvp"),
      base: gl.getUniformLocation(p, "u_base"),
      tex: gl.getUniformLocation(p, "u_tex"),
      hasTex: gl.getUniformLocation(p, "u_has_tex"),
    };
    gl.enable(gl.DEPTH_TEST);
  }

  get disposed(): boolean {
    return this.#disposed;
  }

  /** Width over height of what is drawn. */
  aspect(): number {
    const w = this.#canvas.clientWidth || this.#canvas.width;
    const h = this.#canvas.clientHeight || this.#canvas.height;
    return w > 0 && h > 0 ? w / h : 1;
  }

  /** Put `meshes` on the GPU in place of whatever was there, and frame them. */
  load(meshes: readonly Lsm1Mesh[]) {
    if (this.#disposed) return;
    this.#clear();
    for (const m of meshes) this.#batches.push(this.#upload(m));
    this.camera.frame(bounds(meshes), this.aspect());
    this.invalidate();
  }

  /** The material slots the loaded model is split into, in first-seen order. */
  slots(): number[] {
    const seen: number[] = [];
    for (const b of this.#batches) if (b.slot !== null && !seen.includes(b.slot)) seen.push(b.slot);
    return seen;
  }

  /**
   * Paint one slot with `image` (an `ImageBitmap` decoded with `imageOrientation: "flipY"` — Unity
   * and FBX UVs have V up, GL samples from the bottom). A slot no texture paints keeps its colour.
   */
  setTexture(slot: number, image: TexImageSource) {
    if (this.#disposed) return;
    const gl = this.#gl;
    let tex = this.#textures.get(slot);
    if (!tex) {
      const made = gl.createTexture();
      if (!made) return;
      tex = made;
      this.#textures.set(slot, tex);
    }
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
    // **Nearest, no mipmaps** — render3d's lookup. These are mostly palette atlases, small grids
    // of flat colour every triangle samples one cell of; filtering blends across cells and the
    // model comes out speckled with colours in neither.
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
    this.invalidate();
  }

  /** Ask for one draw on the next frame; changes before it share it. */
  invalidate() {
    if (this.#disposed || this.#frame !== null) return;
    this.#frame = this.#clock.request(() => {
      this.#frame = null;
      this.draw();
    });
  }

  /** Draw now. Normally reached through `invalidate`. */
  draw() {
    if (this.#disposed) return;
    const gl = this.#gl;
    if (gl.isContextLost()) return;
    const ratio = Math.min(Math.max(this.#pixelRatio() || 1, 1), 2);
    const w = Math.max(1, Math.round((this.#canvas.clientWidth || this.#canvas.width) * ratio));
    const h = Math.max(1, Math.round((this.#canvas.clientHeight || this.#canvas.height) * ratio));
    if (this.#canvas.width !== w) this.#canvas.width = w;
    if (this.#canvas.height !== h) this.#canvas.height = h;
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    this.frames++;
    if (this.#batches.length === 0) return;

    gl.useProgram(this.#program);
    gl.uniformMatrix4fv(this.#loc.mvp, false, this.camera.matrix(w / h));
    gl.activeTexture(gl.TEXTURE0);
    gl.uniform1i(this.#loc.tex, 0);
    for (const b of this.#batches) {
      const tex = b.slot !== null ? this.#textures.get(b.slot) : undefined;
      gl.uniform1i(this.#loc.hasTex, tex ? 1 : 0);
      gl.bindTexture(gl.TEXTURE_2D, tex ?? null);
      gl.uniform4fv(this.#loc.base, b.base);
      gl.bindVertexArray(b.vao);
      gl.drawElements(gl.TRIANGLES, b.count, gl.UNSIGNED_INT, 0);
    }
    gl.bindVertexArray(null);
  }

  /** Free everything on the GPU and give the context back. Safe to call twice. */
  dispose() {
    if (this.#disposed) return;
    if (this.#frame !== null) this.#clock.cancel(this.#frame);
    this.#frame = null;
    this.#clear();
    const gl = this.#gl;
    gl.deleteProgram(this.#program);
    for (const s of this.#shaders) gl.deleteShader(s);
    this.#disposed = true;
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }

  #upload(m: Lsm1Mesh): Batch {
    const gl = this.#gl;
    const vao = gl.createVertexArray();
    if (!vao) throw new Error("no vertex array");
    gl.bindVertexArray(vao);
    const buffers: WebGLBuffer[] = [];
    const vertices = m.positions.length / 3;
    const attrib = (loc: number, data: Float32Array, size: number) => {
      if (loc < 0) return;
      const b = gl.createBuffer();
      if (!b) return;
      buffers.push(b);
      gl.bindBuffer(gl.ARRAY_BUFFER, b);
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, size, gl.FLOAT, false, 0, 0);
    };
    attrib(this.#loc.pos, m.positions, 3);
    // No normals: flat face normals would need unshared vertices; an up-facing normal shades the
    // mesh evenly instead of leaving the attribute undefined, which draws black.
    attrib(this.#loc.normal, m.normals ?? upNormals(vertices), 3);
    attrib(this.#loc.uv, m.uvs ?? new Float32Array(vertices * 2), 2);
    const ib = gl.createBuffer();
    if (ib) {
      buffers.push(ib);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, m.indices, gl.STATIC_DRAW);
    }
    gl.bindVertexArray(null);
    return { slot: m.slot, vao, buffers, count: m.indices.length, base: [m.baseColor[0] / 255, m.baseColor[1] / 255, m.baseColor[2] / 255, 1] };
  }

  /** Drop the loaded model and its textures (the program stays). */
  #clear() {
    const gl = this.#gl;
    for (const b of this.#batches) {
      gl.deleteVertexArray(b.vao);
      for (const buf of b.buffers) gl.deleteBuffer(buf);
    }
    this.#batches = [];
    for (const t of this.#textures.values()) gl.deleteTexture(t);
    this.#textures.clear();
  }
}

function compile(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader {
  const sh = gl.createShader(type);
  if (!sh) throw new Error("no shader");
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    const why = gl.getShaderInfoLog(sh);
    gl.deleteShader(sh);
    throw new Error(`shader: ${why}`);
  }
  return sh;
}

function upNormals(vertices: number): Float32Array {
  const n = new Float32Array(vertices * 3);
  for (let i = 0; i < vertices; i++) n[i * 3 + 1] = 1;
  return n;
}
