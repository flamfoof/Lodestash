import { describe, expect, it } from "vitest";
import { PACKAGE_ROWS, UNITY_ROWS } from "../../fixtures/library";
import { cacheSources, foundRows, kindOf, stateLine, unityCards } from "./unity";

describe("the Unity Assets view model", () => {
  it("a card per pinned pack, in the engine's order, with its figures", () => {
    expect(unityCards([...PACKAGE_ROWS, ...UNITY_ROWS]).map((c) => [c.title, c.sub, c.figures])).toEqual([
      ["POLYGON - City Pack", "Synty Studios", "1240 assets · 412.0 MB"],
      ["GDC Game Audio Bundle", "Sonniss", "2100 assets · 640.0 MB"],
    ]);
  });

  it("a pack is what most of it is; the discovery's category names it when there is one", () => {
    expect(kindOf(UNITY_ROWS[0])).toEqual({ label: "3D Models", tone: "model", icon: "type-model" });
    expect(kindOf({ ...UNITY_ROWS[1], category: "SFX" })).toEqual({ label: "SFX", tone: "sound", icon: "type-sound" });
    expect(kindOf({ by_type: [], category: null })).toBeNull();
  });

  it("reports the health of cache libraries only, in words", () => {
    const rows = [
      { id: 1, name: "Synty", kind: "folder", state: "available", root_path: "D:/Synty", asset_count: 3, watch_enabled: true },
      { id: 3, name: "Asset Store", kind: "asset_store_cache", state: "unavailable", root_path: "C:/Cache", asset_count: 8, watch_enabled: true, last_seen_at: 1_000_000 },
    ];
    expect(cacheSources(rows).map((s) => s.name)).toEqual(["Asset Store"]);
    expect(stateLine(rows[1], 1_000_000 + 3 * 86400)).toBe("unavailable — last seen 3 days ago");
    expect(stateLine({ state: "available" })).toBe("available");
    expect(stateLine({ state: "unavailable", last_seen_at: null })).toBe("unavailable — never seen");
  });

  it("a found pack already in the catalog is listed unticked, saying so", () => {
    const rows = foundRows([
      { abs_path: "a", name: "A", publisher: "P", version: "1.0", assets: 2, size_bytes: 1024, group: "" },
      { abs_path: "b", name: "B", publisher: "", assets: 1, size_bytes: 2048, group: "", duplicate_of: "B (old)" },
    ]);
    expect(rows.map((r) => [r.line, r.ticked, r.warning])).toEqual([
      ["P · v1.0 · 2 assets · 1 KB", true, null],
      ["1 asset · 2 KB", false, 'Already in the library as "B (old)"'],
    ]);
  });
});
