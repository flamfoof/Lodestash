import { describe, expect, it } from "vitest";
import { ASSETS, stagedFileCount } from "../../fixtures/library";
import { countLabel, dependencyLine, missingLine } from "./staging";

describe("staging lines", () => {
  it("counts the tray in assets", () => {
    expect(countLabel(1)).toBe("1 asset");
    expect(countLabel(3)).toBe("3 assets");
  });

  it("says what an import would copy, and only claims dependencies when there are some", () => {
    expect(dependencyLine(3, 11)).toBe("3 picks → 11 files incl. materials & textures");
    expect(dependencyLine(1, 1)).toBe("1 pick → 1 file");
    expect(dependencyLine(2)).toBe("2 picks");
  });

  it("warns about missing links only when there are some", () => {
    expect(missingLine(0)).toBeNull();
    expect(missingLine(1)).toBe("1 missing link will be skipped");
    expect(missingLine(2)).toBe("2 missing links will be skipped");
  });

  it("the fixture's closure is the prototype's sum: picks plus the links that resolve", () => {
    const of = (...ids: number[]) => stagedFileCount(ASSETS.filter((a) => ids.includes(a.id)));
    // Beaver (5 links) + Rock_Mossy_03 (3) + rock_pickup_01 (none): the prototype's "11 files".
    expect(of(1, 2, 8)).toEqual({ files: 11, missing: 0 });
    // Sword_Iron_02 has one missing texture of three links.
    expect(of(3)).toEqual({ files: 3, missing: 1 });
  });
});
