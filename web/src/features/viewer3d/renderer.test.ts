import { describe, expect, it } from "vitest";
import { encodeLsm1, fixtureFigure } from "../../fixtures/mesh";
import { HOME_YAW } from "./camera";
import { parseLsm1 } from "./lsm1";
import { Renderer, createRenderer } from "./renderer";
import { fakeGl, manualClock } from "./test/fakeGl";

const figure = () => parseLsm1(encodeLsm1(fixtureFigure(), [0, 1]));

function setup() {
  const fake = fakeGl();
  const clock = manualClock();
  const canvas = document.createElement("canvas");
  const r = new Renderer(canvas, fake.gl, { clock, pixelRatio: () => 1 });
  return { fake, clock, canvas, r };
}

describe("Renderer — on demand", () => {
  it("draws nothing until something changes, then once per frame however many changes came", () => {
    const { fake, clock, r } = setup();
    expect(clock.pending).toBe(0);
    r.load(figure());
    for (let i = 0; i < 20; i++) {
      r.camera.orbit(1, 0);
      r.invalidate();
    }
    expect(clock.pending).toBe(1);
    clock.tick();
    expect(r.frames).toBe(1);
    expect(fake.calls.draw).toBe(2); // one draw call per mesh
    // Still: no frame is asked for — there is no loop.
    expect(clock.pending).toBe(0);
  });

  it("each mesh is a batch; a slot's texture is uploaded nearest, and a new model frees the last", () => {
    const { fake, clock, r } = setup();
    r.load(figure());
    expect(r.slots()).toEqual([0, 1]);
    expect(fake.live.vao.size).toBe(2);
    expect(fake.live.buffer.size).toBe(8); // positions, normals, uvs, indices × 2
    r.setTexture(1, {} as TexImageSource);
    expect(fake.live.texture.size).toBe(1);
    clock.tick();
    r.load(figure());
    expect(fake.live.vao.size).toBe(2);
    expect(fake.live.buffer.size).toBe(8);
    expect(fake.live.texture.size).toBe(0); // the old model's textures went with it
  });

  it("loading frames the model at the home angle", () => {
    const { r } = setup();
    r.camera.orbit(500, 0);
    r.load(figure());
    expect(r.camera.yaw).toBe(HOME_YAW);
  });
});

describe("Renderer — disposal", () => {
  it("frees every object it made, cancels a frame it asked for, and gives the context back", () => {
    const { fake, clock, r } = setup();
    r.load(figure());
    r.setTexture(0, {} as TexImageSource);
    expect(fake.liveCount()).toBeGreaterThan(0);
    r.dispose();
    expect(fake.liveCount()).toBe(0);
    expect(clock.pending).toBe(0);
    expect(fake.lost()).toBe(true);
    // After: inert, not an error.
    r.invalidate();
    r.load(figure());
    r.dispose();
    expect([fake.liveCount(), clock.pending, fake.calls.loseContext]).toEqual([0, 0, 1]);
  });

  it("a hundred opens and closes leave nothing on any context", () => {
    const fakes = Array.from({ length: 100 }, () => fakeGl());
    for (const fake of fakes) {
      const r = new Renderer(document.createElement("canvas"), fake.gl, { clock: manualClock() });
      r.load(figure());
      r.setTexture(0, {} as TexImageSource);
      r.dispose();
    }
    expect(fakes.reduce((n, f) => n + f.liveCount(), 0)).toBe(0);
    expect(fakes.every((f) => f.lost())).toBe(true);
  });
});

describe("createRenderer", () => {
  it("is null with no WebGL2, and gives back a context whose shaders do not compile", () => {
    const none = document.createElement("canvas");
    none.getContext = (() => null) as typeof none.getContext;
    expect(createRenderer(none)).toBeNull();

    const broken = fakeGl({ compiles: false });
    const canvas = document.createElement("canvas");
    canvas.getContext = (() => broken.gl) as unknown as typeof canvas.getContext;
    expect(createRenderer(canvas)).toBeNull();
    expect(broken.lost()).toBe(true);
    expect(broken.liveCount()).toBe(0);
  });
});
