import { describe, expect, it } from "vitest";
import type { PackDirNode } from "../../api/generated";
import { PACKAGE_ROWS } from "../../fixtures/library";
import { byPublisher, contents, matchLine, packOffers, packTiles, visibleFolders } from "./packages";

describe("the Packages view model", () => {
  it("groups by publisher where each first appears, summing what the group holds", () => {
    const groups = byPublisher(PACKAGE_ROWS);
    expect(groups.map((g) => [g.publisher, g.count, g.packs.map((p) => p.name)])).toEqual([
      ["Synty", 3, ["Forest Pack"]],
      ["Human3", 2, ["Medieval Props"]],
      ["Asset Store", 8, ["POLYGON City", "RPG SFX", "Nature Textures"]],
      ["Humble", 6, ["Mega Fantasy Pack", "Ambience Bundle", "Fantasy UI Kit"]],
    ]);
  });

  it("offers Retarget when the archive is gone and Extract when it was never unpacked — never both", () => {
    expect(packOffers({ archive_present: true, extracted: true })).toEqual({ retarget: false, extract: false });
    expect(packOffers({ archive_present: true, extracted: false })).toEqual({ retarget: false, extract: true });
    expect(packOffers({ archive_present: false, extracted: false })).toEqual({ retarget: true, extract: false });
  });

  it("says unknown triangles as — and warns while anything is Unidentified", () => {
    const sounds = PACKAGE_ROWS.find((p) => p.name === "Ambience Bundle")!;
    expect(packTiles(sounds).map((t) => [t.label, t.value, t.tone])).toEqual([
      ["assets", "2", "text"],
      ["on disk", expect.any(String), "gold"],
      ["triangles", "—", "model"],
      ["unidentified", "1", "warning"],
    ]);
    const forest = PACKAGE_ROWS.find((p) => p.name === "Forest Pack")!;
    expect(packTiles(forest)[2].value).toMatch(/^\d[\d,]*$/);
    expect(packTiles(forest)[3]).toMatchObject({ value: "0", tone: "success" });
  });

  it("writes a line per type with its own figure", () => {
    const rows = contents([
      { media_type: "model_3d", count: 2, bytes: 2048, triangles: 1500, duration_ms: 0 },
      { media_type: "audio", count: 1, bytes: 1024, triangles: 0, duration_ms: 61_500 },
      { media_type: "image", count: 0, bytes: 0, triangles: 0, duration_ms: 0 },
    ]);
    expect(rows.map((r) => [r.label, r.line])).toEqual([
      ["Models", "2 · 2 KB · 1,500 tris"],
      ["Sounds", "1 · 1 KB · 1:01.5"],
    ]);
  });

  it("hides the folders under a collapsed one, and only those", () => {
    const tree: PackDirNode[] = [
      { path: "A", name: "A", depth: 1, direct: 0, recursive: 2, has_children: true },
      { path: "A/B", name: "B", depth: 2, direct: 2, recursive: 2, has_children: false },
      { path: "AB", name: "AB", depth: 1, direct: 1, recursive: 1, has_children: false },
    ];
    expect(visibleFolders(tree, new Set(["A"])).map((f) => f.path)).toEqual(["A", "AB"]);
    expect(visibleFolders(tree, new Set()).map((f) => f.path)).toEqual(["A", "A/B", "AB"]);
  });

  it("says a retarget's count as evidence, with what would not resolve", () => {
    expect(matchLine(42, 42)).toBe("◆ 42 of 42 entries matched by GUID");
    expect(matchLine(4198, 4206)).toBe("◆ 4,198 of 4,206 entries matched by GUID — 8 would not resolve");
    expect(matchLine(1, 1)).toBe("◆ 1 of 1 entry matched by GUID");
  });
});
