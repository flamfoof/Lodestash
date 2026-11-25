import { describe, expect, it } from "vitest";
import { kbAt, moveBoundary, normalized, percentOf, segments, sizeLabel } from "./sizeTrack";

const DEFAULTS = { m: 1024, l: 4096, xl: 8192, cap: 10240 };

describe("FILE-SIZE LABELS' track (UI-SPEC §11.4)", () => {
  it("keeps the engine's invariant on 128 KB steps: ascending, 128 KB apart, within 10 MB", () => {
    expect(normalized(DEFAULTS)).toEqual(DEFAULTS);
    expect(normalized({ m: 1000, l: 1001, xl: 1002, cap: 1003 })).toEqual({ m: 1024, l: 1152, xl: 1280, cap: 1408 });
    expect(normalized({ m: 0, l: 0, xl: 0, cap: 0 })).toEqual({ m: 128, l: 256, xl: 384, cap: 512 });
    expect(normalized({ m: 20_000, l: 20_000, xl: 20_000, cap: 20_000 })).toEqual({ m: 9856, l: 9984, xl: 10112, cap: 10240 });
  });

  it("a boundary moved up pushes those above it; moved down it stops 128 KB over the one under it", () => {
    expect(moveBoundary(DEFAULTS, "m", 4096)).toEqual({ m: 4096, l: 4224, xl: 8192, cap: 10240 });
    expect(moveBoundary(DEFAULTS, "xl", 1000)).toEqual({ m: 1024, l: 4096, xl: 4224, cap: 10240 });
    expect(moveBoundary(DEFAULTS, "xl", 10_240)).toEqual({ m: 1024, l: 4096, xl: 10112, cap: 10240 });
  });

  it("places sizes on the track and reads a position back on the step", () => {
    expect(percentOf(5120, 10240)).toBe(50);
    expect(percentOf(20_000, 10240)).toBe(100);
    expect(kbAt(0.5, 10240)).toBe(5120);
    expect(kbAt(0.501, 10240)).toBe(5120);
    expect(kbAt(2, 10240)).toBe(10240);
  });

  it("says the tiers' ranges as the legend does — XL has no upper end", () => {
    expect(segments(DEFAULTS).map((s) => `${s.tier} ${s.range}`)).toEqual(["S 0–1 MB", "M 1 MB–4 MB", "L 4 MB–8 MB", "XL 8 MB+"]);
    expect([sizeLabel(640), sizeLabel(1536), sizeLabel(1152)]).toEqual(["640 KB", "1.5 MB", "1.13 MB"]);
  });
});
