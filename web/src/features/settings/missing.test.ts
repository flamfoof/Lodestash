import { describe, expect, it } from "vitest";
import { folderOf, missingGroups } from "./missing";

const row = (id: number, rel: string) => ({ asset_id: id, name: rel.split("/").pop()!, rel_path: rel, media_type: "image" });

describe("missingGroups (designs 12 §2)", () => {
  it("keeps a folder's files together, folders in the order their first file is listed", () => {
    const groups = missingGroups([row(1, "A/x.png"), row(2, "B/y.png"), row(3, "A/z.png"), row(4, "A/deep/w.png")]);
    expect(groups.map((g) => [g.folder?.from ?? null, g.rows.map((r) => r.asset_id)])).toEqual([
      ["A", [1, 3]],
      [null, [2]],
      [null, [4]],
    ]);
    expect(groups[0].folder).toEqual({ from: "A", name: "A", count: 2 });
  });

  it("heads only a folder of two or more, never the library's own folder", () => {
    expect(missingGroups([row(1, "x.png"), row(2, "y.png")]).map((g) => g.folder)).toEqual([null]);
    expect(missingGroups([row(1, "Kit/Frames/a.png"), row(2, "Kit/Frames/b.png")])[0].folder).toEqual({ from: "Kit/Frames", name: "Frames", count: 2 });
    expect(missingGroups([])).toEqual([]);
  });

  it("names a file's folder relative to the library", () => {
    expect([folderOf("a.png"), folderOf("A/a.png"), folderOf("A/B/a.png")]).toEqual(["", "A", "A/B"]);
  });
});
