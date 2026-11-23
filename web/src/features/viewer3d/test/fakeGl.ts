// A stand-in WebGL2 context for the viewer's tests: jsdom has no GPU. It answers the calls the
// renderer makes and keeps count of every object made and not yet deleted, so a test can say
// "nothing is left on the GPU" — the leak check a real context cannot answer.

export type GlKind = "buffer" | "vao" | "texture" | "shader" | "program";

export interface FakeGl {
  gl: WebGL2RenderingContext;
  /** Objects made and not deleted, by kind. */
  live: Record<GlKind, Set<object>>;
  calls: { draw: number; clear: number; texImage: number; loseContext: number };
  liveCount(): number;
  lost(): boolean;
}

export function fakeGl(options: { compiles?: boolean } = {}): FakeGl {
  const live: Record<GlKind, Set<object>> = { buffer: new Set(), vao: new Set(), texture: new Set(), shader: new Set(), program: new Set() };
  const calls = { draw: 0, clear: 0, texImage: 0, loseContext: 0 };
  let lost = false;
  let n = 0;
  const make = (kind: GlKind) => () => {
    const o = { kind, id: ++n };
    live[kind].add(o);
    return o;
  };
  const del = (kind: GlKind) => (o: object | null) => {
    if (o) live[kind].delete(o);
  };
  const nothing = () => undefined;
  const ATTRIBS: Record<string, number> = { a_pos: 0, a_normal: 1, a_uv: 2 };
  const gl = {
    VERTEX_SHADER: 0x8b31,
    FRAGMENT_SHADER: 0x8b30,
    COMPILE_STATUS: 0x8b81,
    LINK_STATUS: 0x8b82,
    ARRAY_BUFFER: 0x8892,
    ELEMENT_ARRAY_BUFFER: 0x8893,
    STATIC_DRAW: 0x88e4,
    FLOAT: 0x1406,
    TRIANGLES: 0x0004,
    UNSIGNED_INT: 0x1405,
    UNSIGNED_BYTE: 0x1401,
    DEPTH_TEST: 0x0b71,
    TEXTURE_2D: 0x0de1,
    TEXTURE0: 0x84c0,
    RGBA: 0x1908,
    TEXTURE_MIN_FILTER: 0x2801,
    TEXTURE_MAG_FILTER: 0x2800,
    TEXTURE_WRAP_S: 0x2802,
    TEXTURE_WRAP_T: 0x2803,
    NEAREST: 0x2600,
    REPEAT: 0x2901,
    COLOR_BUFFER_BIT: 0x4000,
    DEPTH_BUFFER_BIT: 0x0100,
    createShader: make("shader"),
    shaderSource: nothing,
    compileShader: nothing,
    getShaderParameter: () => options.compiles ?? true,
    getShaderInfoLog: () => "fake compile error",
    deleteShader: del("shader"),
    createProgram: make("program"),
    attachShader: nothing,
    linkProgram: nothing,
    getProgramParameter: () => true,
    getProgramInfoLog: () => "",
    deleteProgram: del("program"),
    getAttribLocation: (_p: unknown, name: string) => ATTRIBS[name] ?? -1,
    getUniformLocation: (_p: unknown, name: string) => ({ name }),
    enable: nothing,
    createVertexArray: make("vao"),
    bindVertexArray: nothing,
    deleteVertexArray: del("vao"),
    createBuffer: make("buffer"),
    bindBuffer: nothing,
    bufferData: nothing,
    enableVertexAttribArray: nothing,
    vertexAttribPointer: nothing,
    deleteBuffer: del("buffer"),
    createTexture: make("texture"),
    bindTexture: nothing,
    texImage2D: () => void calls.texImage++,
    texParameteri: nothing,
    deleteTexture: del("texture"),
    viewport: nothing,
    clearColor: nothing,
    clear: () => void calls.clear++,
    useProgram: nothing,
    uniformMatrix4fv: nothing,
    activeTexture: nothing,
    uniform1i: nothing,
    uniform4fv: nothing,
    drawElements: () => void calls.draw++,
    isContextLost: () => lost,
    getExtension: (name: string) =>
      name === "WEBGL_lose_context"
        ? {
            loseContext: () => {
              lost = true;
              calls.loseContext++;
            },
          }
        : null,
  };
  return {
    gl: gl as unknown as WebGL2RenderingContext,
    live,
    calls,
    liveCount: () => Object.values(live).reduce((s, set) => s + set.size, 0),
    lost: () => lost,
  };
}

/** Animation frames stepped by hand. */
export function manualClock() {
  const queue = new Map<number, () => void>();
  let next = 0;
  return {
    request: (cb: () => void) => {
      queue.set(++next, cb);
      return next;
    },
    cancel: (h: number) => void queue.delete(h),
    /** Frames asked for and not yet run. */
    get pending() {
      return queue.size;
    },
    /** Run the frames asked for so far. */
    tick() {
      const due = [...queue.values()];
      queue.clear();
      for (const cb of due) cb();
    },
  };
}
