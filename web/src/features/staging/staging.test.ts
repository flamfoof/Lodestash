import { describe, expect, it } from "vitest";
import { ASSETS, stagedFileCount } from "../../fixtures/library";
import { conflictLine, countLabel, dependencyLine, doneLine, importedLine, missedAny, missingLine, NO_MISSES, runLines } from "./staging";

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

  it("the conflict's sentence counts what is already in the project, in the person's grammar", () => {
    expect(conflictLine(2, 3, "MyRPG")).toBe("⚠ 2 of these already exist in MyRPG — importing again would replace those files.");
    expect(conflictLine(1, 3, "MyRPG")).toBe("⚠ 1 of these already exists in MyRPG — importing again would replace that file.");
    expect(conflictLine(3, 3, "MyRPG")).toBe("⚠ All 3 of these already exist in MyRPG — importing again would replace those files.");
    expect(conflictLine(1, 1, "MyRPG")).toBe("⚠ This already exists in MyRPG — importing again would replace that file.");
  });

  it("the run's lines: resolve, the choice, missing links, then copying — or, with a plugin polling, waiting for the editor", () => {
    const base = { picks: 3, files: 11, skipped: 0, overwriting: 0, missing: 0, dest: "Assets/Imported/", bridge: "copy" as const };
    expect(runLines(base)).toEqual(["⟡ resolving 3 picks + linked files → 11 files", "⟡ copying → Assets/Imported/"]);
    // Skipped picks are in the tray's file count, so it is not said.
    expect(runLines({ ...base, picks: 1, skipped: 2, missing: 1 })).toEqual([
      "⟡ resolving 1 pick + linked files",
      "⟡ skipping 2 already in project",
      "⚠ 1 missing link skipped — relink from inspector",
      "⟡ copying → Assets/Imported/",
    ]);
    expect(runLines({ ...base, overwriting: 2, bridge: "plugin" })).toEqual([
      "⟡ resolving 3 picks + linked files → 11 files",
      "⟡ overwriting 2 already in project",
      "⟡ waiting for the editor → Assets/Imported/",
    ]);
  });

  it("the done line and the toast: the drawing's for a copy, what was recorded for the plugin", () => {
    expect(doneLine("copy", 4, "Unity 6")).toBe("✓ imported — Unity 6 imports on next editor focus");
    expect(doneLine("plugin", 11, "Unity 6")).toBe("✓ imported — 11 files recorded");
    expect(importedLine("copy", 4, NO_MISSES, "MyRPG", "Assets/Imported/")).toBe("✓ 4 files → MyRPG / Assets/Imported/");
    expect(importedLine("copy", 1, { ...NO_MISSES, unreachable: 2 }, "MyRPG", "Assets/Imported/")).toBe("✓ 1 file → MyRPG / Assets/Imported/ · 2 picks could not be read");
    expect(importedLine("plugin", 3, NO_MISSES, "MyRPG", "Assets/Imported/")).toBe("✓ 3 files recorded → MyRPG / Assets/Imported/");
    expect(importedLine("copy", undefined, NO_MISSES, "MyRPG", "Assets/Imported/")).toBe("✓ Imported → MyRPG / Assets/Imported/");
    expect(missedAny(NO_MISSES)).toBe(false);
  });

  it("the toast says what the copy left as it was and the references it could not keep (S5, ADR-0040)", () => {
    expect(importedLine("copy", 3, { unreachable: 0, left: 1, unkept: 0 }, "MyRPG", "Assets/Imported/")).toBe("✓ 3 files → MyRPG / Assets/Imported/ · 1 copy left as it was");
    expect(importedLine("copy", 3, { unreachable: 0, left: 0, unkept: 1 }, "MyRPG", "Assets/Imported/")).toBe("✓ 3 files → MyRPG / Assets/Imported/ · 1 reference could not be kept — re-point in Unity");
    expect(importedLine("copy", 2, { unreachable: 1, left: 2, unkept: 3 }, "MyRPG", "Assets/Imported/")).toBe(
      "✓ 2 files → MyRPG / Assets/Imported/ · 1 pick could not be read · 2 copies left as they were · 3 references could not be kept — re-point in Unity",
    );
    expect(missedAny({ unreachable: 0, left: 0, unkept: 1 })).toBe(true);
  });
});
