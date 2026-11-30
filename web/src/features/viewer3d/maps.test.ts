import { describe, expect, it } from "vitest";
import { ApiError } from "../../api/client";
import type { MaterialMap } from "../../api/generated";
import { MAPS_SHOWN, mapLines } from "./maps";
import { BUSY_RETRIES, whenFree } from "./source";

const map = (over: Partial<MaterialMap>): MaterialMap => ({ property: "_BaseMap", texture: "T", texture_id: 1, state: "resolved", albedo: false, ...over });

describe("a material's maps over its ball (designs 11)", () => {
  it("names the worn one by its texture, any other as not drawn, an unresolved one as not found", () => {
    const lines = mapLines(
      [
        map({ property: "_BaseMap", texture: "Rock_A", albedo: true }),
        map({ property: "_BumpMap", texture: "Rock_N" }),
        map({ property: "_MaskMap", texture: "0f0f", texture_id: null, state: "missing" }),
        map({ property: "_DetailMap", texture: "Grit", state: "ignored" }),
        map({ property: null, texture: "Loose" }),
      ],
      null,
    );
    expect(lines.map((l) => l.line)).toEqual(["_BaseMap · Rock_A", "_BumpMap · Rock_N — not drawn", "_MaskMap — not found", "_DetailMap · Grit — ignored", "map · Loose — not drawn"]);
    expect(lines.map((l) => l.missing)).toEqual([false, false, true, false, false]);
  });

  it("says when the worn map could not be read once the ball settled, and nothing before", () => {
    const worn = [map({ albedo: true, texture: "Rock_A" })];
    expect(mapLines(worn, null)[0].line).toBe("_BaseMap · Rock_A");
    expect(mapLines(worn, true)[0].line).toBe("_BaseMap · Rock_A");
    expect(mapLines(worn, false)[0].line).toBe("_BaseMap · Rock_A — could not be read");
  });

  it("lists six and counts the rest", () => {
    const many = Array.from({ length: MAPS_SHOWN + 2 }, (_, i) => map({ property: `_Map${i}` }));
    const lines = mapLines(many, null);
    expect(lines).toHaveLength(MAPS_SHOWN + 1);
    expect(lines.at(-1)!.line).toBe("+ 2 more maps");
  });
});

describe("a read the engine answers busy (ENGINE-API §8.2)", () => {
  const busy = () => new ApiError("busy", "2 archive reads are already running", 503, "envelope");

  it("is asked again until a slot is free", async () => {
    let n = 0;
    const got = await whenFree(async () => (++n < 3 ? Promise.reject(busy()) : "mesh"), new AbortController().signal, 1);
    expect(got).toBe("mesh");
    expect(n).toBe(3);
  });

  it("gives up after its retries, and never retries another refusal", async () => {
    let n = 0;
    await expect(whenFree(async () => Promise.reject((n++, busy())), new AbortController().signal, 1)).rejects.toMatchObject({ code: "busy" });
    expect(n).toBe(BUSY_RETRIES + 1);
    n = 0;
    await expect(whenFree(async () => Promise.reject((n++, new ApiError("too_large", "past the bound", 413, "envelope"))), new AbortController().signal, 1)).rejects.toMatchObject({ code: "too_large" });
    expect(n).toBe(1);
  });

  it("stops waiting when the viewer moves on", async () => {
    const stop = new AbortController();
    // Busy once; the viewer moves on while it waits ten seconds for the next try.
    const waiting = whenFree(
      async () => {
        setTimeout(() => stop.abort(), 0);
        return Promise.reject(busy());
      },
      stop.signal,
      10_000,
    );
    await expect(waiting).rejects.toMatchObject({ code: "aborted" });
  });
});
