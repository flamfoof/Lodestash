import { describe, expect, it } from "vitest";
import { PACKAGE_ROWS, UNITY_ROWS } from "../../fixtures/library";
import { cacheSources, entryGroups, entryKind, foundRows, kindOf, packLine, pageLine, previewable, previousOffset, stateLine, syncLine, unityCards } from "./unity";

describe("the Unity Assets view model", () => {
  it("a card per pinned pack, in the engine's order, with its figures", () => {
    expect(unityCards([...PACKAGE_ROWS, ...UNITY_ROWS]).map((c) => [c.title, c.sub, c.figures])).toEqual([
      ["POLYGON - City Pack", "Synty Studios · v1.14", "1240 assets · 412.0 MB"],
      ["GDC Game Audio Bundle", "Sonniss · v2024", "2100 assets · 640.0 MB"],
    ]);
  });

  it("the card's line is publisher · version, the publisher alone when the pack states none", () => {
    expect(packLine({ publisher: "Synty", version: "1.3.0" })).toBe("Synty · v1.3.0");
    expect(packLine({ publisher: "Synty", version: "v2" })).toBe("Synty · v2");
    expect(packLine({ publisher: "Synty", version: null })).toBe("Synty");
    expect(packLine({ publisher: "Synty" })).toBe("Synty");
  });

  it("a sync's result is said with what is gone apart", () => {
    expect(syncLine("Forest Pack", { entries: 3, added: 0, gone: 0 })).toEqual({ line: "Synced Forest Pack: 3 entries · nothing new", changed: false });
    expect(syncLine("F", { entries: 1204, added: 2, gone: 1 })).toEqual({ line: "Synced F: 1,204 entries · 2 new · 1 no longer in the archive — kept, nothing removed", changed: true });
  });

  it("the pack browser lists entries under their folders, in the engine's order", () => {
    const groups = entryGroups([
      { guid: "a", pathname: "Assets/Forest/Trees/Oak.fbx", size_bytes: 2048, extracted: true },
      { guid: "b", pathname: "Assets/Forest/Trees/Pine.fbx", size_bytes: null, extracted: false },
      { guid: "c", pathname: "Assets/Readme.txt", size_bytes: 10, extracted: false },
      { guid: "d", pathname: null, extracted: false },
    ]);
    expect(groups.map((g) => [g.folder, g.items.map((i) => [i.name, i.size])])).toEqual([
      ["Assets/Forest/Trees", [["Oak.fbx", "2 KB"], ["Pine.fbx", ""]]],
      ["Assets", [["Readme.txt", "0 KB"]]],
      ["(unnamed)", [["d", ""]]],
    ]);
  });

  it("an entry is marked by its media type, and only image and texture entries are drawn before extraction", () => {
    expect(entryKind({ media_type: "model_3d" })).toEqual({ tone: "model", label: "Model" });
    expect(entryKind({ media_type: "audio" })).toEqual({ tone: "sound", label: "Sound" });
    expect([entryKind({ media_type: null }), entryKind({}), entryKind({ media_type: "prefab" })]).toEqual([null, null, null]);
    expect(["image", "texture", "model_3d", "audio", null].map((m) => previewable({ media_type: m }))).toEqual([true, true, false, false, false]);
    expect(entryGroups([{ guid: "t", pathname: "Assets/T.png", extracted: false, media_type: "texture" }])[0].items[0].kind).toEqual({ tone: "texture", label: "Texture" });
  });

  it("a page says where it is, and Prev never steps before the first", () => {
    expect(pageLine(0, 3, 3)).toBe("3 entries");
    expect(pageLine(0, 1, 1)).toBe("1 entry");
    expect(pageLine(0, 500, 1204)).toBe("1–500 of 1,204");
    expect(pageLine(1000, 204, 1204)).toBe("1,001–1,204 of 1,204");
    expect([previousOffset(1000), previousOffset(300), previousOffset(3, 3)]).toEqual([500, 0, 0]);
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
