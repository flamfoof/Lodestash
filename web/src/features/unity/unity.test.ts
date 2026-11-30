import { describe, expect, it } from "vitest";
import { PACKAGE_ROWS, UNITY_ROWS } from "../../fixtures/library";
import { addedLine, audible, barLine, cacheSources, dependencyCount, entryClock, hasHierarchy, headFigures, hierarchyListing, listingWait, measuredFolder, drawnModel, entryColorSpace, entryGroups, entryKind, entryThird, foundRows, kindOf, noPreviewReason, packLine, pageLine, previewable, previousOffset, readableText, stateLine, syncLine, textListing, treeLeads, unityCards } from "./unity";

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
    expect(syncLine("Forest Pack", { entries: 3, added: 0, gone: 0 })).toEqual({ line: "↻ Synced Forest Pack: 3 entries · nothing new", changed: false });
    expect(syncLine("F", { entries: 1204, added: 2, gone: 1 })).toEqual({ line: "↻ Synced F: 1,204 entries · 2 new · 1 no longer in the archive — kept, nothing removed", changed: true });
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

  it("an entry is marked by its media type; pictures and FBX / OBJ / GLB models are drawn before extraction", () => {
    expect(entryKind({ media_type: "model_3d" })).toEqual({ tone: "model", label: "Model" });
    expect(entryKind({ media_type: "audio" })).toEqual({ tone: "sound", label: "Sound" });
    expect([entryKind({ media_type: null }), entryKind({}), entryKind({ media_type: "prefab" })]).toEqual([null, null, null]);
    const drawn = (media_type: string | null, pathname: string) => previewable({ media_type, pathname });
    expect([drawn("image", "a/A.png"), drawn("texture", "a/T.tga"), drawn("texture", "a/L.psd"), drawn("audio", "a/H.wav"), drawn(null, "a/R.cs")]).toEqual([true, true, false, false, false]);
    expect([drawn("model_3d", "a/M.FBX"), drawn("model_3d", "a/M.obj"), drawn("model_3d", "a/M.glb"), drawn("model_3d", "a/M.gltf"), drawn("model_3d", "a/M.blend")]).toEqual([true, true, true, false, false]);
    expect(drawnModel({ media_type: "model_3d", pathname: "Assets/Rock.fbx" })).toBe(true);
    expect(drawnModel({ media_type: "texture", pathname: "Assets/Rock.fbx" })).toBe(false);
    expect(entryGroups([{ guid: "t", pathname: "Assets/T.png", extracted: false, media_type: "texture" }])[0].items[0].kind).toEqual({ tone: "texture", label: "Texture" });
  });

  it("an entry with no picture says why; a picture's colour space is said in the stat block's words", () => {
    const why = (media_type: string | null, pathname: string) => noPreviewReason({ media_type, pathname });
    // A prefab and a script have their hierarchy or their text listed instead (designs 9).
    expect([why(null, "Assets/Barrel.prefab"), why(null, "Assets/Spawner.cs"), why(null, "Assets/notes.txt")]).toEqual([null, null, null]);
    expect(why(null, "Assets/Plugins/Native.dll")).toMatch(/script or shader is code/);
    expect(why("model_3d", "Assets/Rock.blend")).toMatch(/\.blend model — FBX, OBJ and GLB/);
    expect(why(null, "Assets/readme.pdf")).toMatch(/No preview before extraction/);
    expect([why("model_3d", "Assets/Rock.fbx"), why("texture", "Assets/T.png"), why("audio", "Assets/H.wav")]).toEqual([null, null, null]);
    expect([entryColorSpace({ color_space: "srgb" }), entryColorSpace({ color_space: "linear" }), entryColorSpace({ color_space: null }), entryColorSpace({})]).toEqual(["sRGB", "linear", null, null]);
  });

  it("a prefab lists its hierarchy and a script its text, read only; the caps are said (designs 9)", () => {
    expect([hasHierarchy({ pathname: "a/B.PREFAB" }), hasHierarchy({ pathname: "a/B.fbx" }), hasHierarchy({ pathname: null })]).toEqual([true, false, false]);
    expect(["a/S.cs", "a/W.shader", "a/p.json", "a/r.txt", "a/x.uss", "a/N.dll", "a/R.pdf", "a/B.prefab"].map((pathname) => readableText({ pathname }))).toEqual([true, true, true, true, true, false, false, false]);
    // The leads the prototype draws: a later sibling keeps its ancestor's bar open.
    expect(treeLeads([0, 1, 1, 2, 2, 1, 2, 3])).toEqual(["", "├ ", "├ ", "│ ├ ", "│ └ ", "└ ", "  └ ", "    └ "]);
    expect(treeLeads([0, 0, 1])).toEqual(["", "", "└ "]);
    const node = (depth: number, name: string, components: string[] = [], extra = {}) => ({ depth, name, components, more_components: 0, instance: false, source_guid: null, ...extra });
    const tree = hierarchyListing({
      nodes: [node(0, "Tower", ["MeshFilter", "MeshRenderer"]), node(1, "Lamp", [], { instance: true }), node(1, "", ["BoxCollider"], { more_components: 3 })],
      total: 3,
    });
    expect(tree.head).toBe("HIERARCHY · 3 OBJECTS");
    expect(tree.rows).toEqual([
      { lead: "", name: "Tower", parts: "  MeshFilter · MeshRenderer" },
      { lead: "├ ", name: "Lamp", parts: "  prefab" },
      { lead: "└ ", name: "(unnamed)", parts: "  BoxCollider · +3" },
    ]);
    expect(tree.more).toBeNull();
    expect(hierarchyListing({ nodes: [node(0, "Root")], total: 1501 }).more).toBe("+ 1,500 more objects — the list stops at 1");
    expect(hierarchyListing({ nodes: [node(0, "Root")], total: 1 }).head).toBe("HIERARCHY · 1 OBJECT");
    const code = textListing({ language: "C#", text: "using UnityEngine;\n\nclass A {}\n", lines: 3, truncated: false });
    expect(code.head).toBe("C# · 3 LINES");
    expect(code.code).toEqual({ gutter: "1\n2\n3", text: "using UnityEngine;\n\nclass A {}" });
    expect(code.more).toBeNull();
    expect(textListing({ language: "text", text: "a\n", lines: 1, truncated: true }).more).toMatch(/^Truncated at 256 KiB/);
    // While it is read, and when the engine refuses it, the stage says so in a plain line.
    expect(listingWait({ pathname: "a/B.prefab" }, null)).toMatch(/hierarchy/);
    expect(listingWait({ pathname: "a/S.cs" }, null)).toMatch(/text/);
    expect(listingWait({ pathname: "a/B.prefab" }, "This prefab is saved in Unity's binary form.")).toBe("This prefab is saved in Unity's binary form.");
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

  it("the third column is a sound's length or a picture's size, as PACK-DIRECTORY-NAV writes them; empty where unknown", () => {
    expect(entryThird({ duration_ms: 161_000 })).toBe("2:41");
    expect(entryThird({ duration_ms: 3_600_400 })).toBe("60:00");
    expect(entryThird({ duration_ms: 240 })).toBe("0:01");
    expect(entryThird({ width_px: 2048, height_px: 2048 })).toBe("2048²");
    expect(entryThird({ width_px: 2048, height_px: 1024 })).toBe("2048×1024");
    expect(entryThird({ width_px: 2048, height_px: null })).toBe("");
    expect(entryThird({ duration_ms: null, width_px: null, height_px: null })).toBe("");
    expect(entryGroups([{ guid: "s", pathname: "Assets/Sfx/Hit.wav", size_bytes: 10, extracted: false, duration_ms: 1500 }])[0].items[0].third).toBe("0:02");
    expect([audible({ media_type: "audio" }), audible({ media_type: "texture" }), audible({ media_type: null })]).toEqual([true, false, false]);
  });

  it("⇢ Add to project's count: the entries reached, 'at least' when the walk stopped, and what leaves the pack apart", () => {
    const entry = { guid: "x", extracted: false };
    expect(dependencyCount({ entries: [], outside: 0, complete: true })).toEqual({ count: "0 dependencies", none: true, notes: [] });
    expect(dependencyCount({ entries: [entry], outside: 1, complete: true })).toEqual({ count: "1 dependency", none: false, notes: ["1 reference points outside this pack (a shader, a script, another pack's asset) — not brought."] });
    const partial = dependencyCount({ entries: [entry, entry, entry], outside: 2, complete: false });
    expect(partial.count).toBe("at least 3 dependencies");
    expect(partial.notes).toHaveLength(2);
    expect(partial.notes[0]).toContain("there may be more");
    expect(partial.notes[1]).toBe("2 references point outside this pack (a shader, a script, another pack's asset) — not brought.");
  });

  it("⇢ Add to project's result: what was queued and already there, then — as a warning — what the import cannot carry", () => {
    const r = { project_id: 1, entries: 4, extracted: 3, queued: 3, already_imported: 1, import_job_id: "i9", not_importable: [], outside: 0, complete: true };
    expect(addedLine("Crate.prefab", "MyRPG", r)).toEqual({ line: "Added Crate.prefab to MyRPG: 3 assets queued for the Unity plugin · 1 already there · 3 extracted from the archive", tone: "success" });
    expect(addedLine("Crate.prefab", "MyRPG", { ...r, queued: 0, extracted: 0, already_imported: 4, import_job_id: null })).toEqual({ line: "Nothing new for MyRPG from Crate.prefab · 4 already there", tone: "muted" });
    const said = addedLine("Crate.prefab", "MyRPG", { ...r, not_importable: ["Assets/Props/Crate.prefab", "Assets/Props/Crate.cs", "Assets/A.controller", "Assets/B.anim"], outside: 2, complete: false });
    expect(said.tone).toBe("warning");
    expect(said.line).toBe(
      "Added Crate.prefab to MyRPG: 3 assets queued for the Unity plugin · 1 already there · 3 extracted from the archive — not importable: Crate.prefab, Crate.cs, A.controller and 1 more · 2 references outside the pack not brought · its references were read only up to the app's bounds",
    );
  });

  it("the browser's head and bar say what is drawn: the pack's figures, and the archive against what is listed, in capitals", () => {
    expect(headFigures({ count: 1240, bytes: 412 * 1024 * 1024 })).toBe("1240 assets · 412.0 MB · indexed in place");
    expect(barLine(1318, { listed: 500, extracted: 1, whole: false })).toBe("1,318 ENTRIES IN THE ARCHIVE · 1 OF THE 500 LISTED SURGICALLY EXTRACTED");
    expect(barLine(4, { listed: 4, extracted: 2, whole: true })).toBe("4 ENTRIES IN THE ARCHIVE · 2 SURGICALLY EXTRACTED");
    expect(barLine(1, { listed: 0, extracted: 0, whole: true })).toBe("1 ENTRY IN THE ARCHIVE");
    expect(barLine(null, null)).toBe("");
  });

  it("the pane's transport counts whole seconds, as the third column does", () => {
    expect([0, 0.9, 21, 134.5, -3].map(entryClock)).toEqual(["0:00", "0:00", "0:21", "2:14", "0:00"]);
  });

  it("the rail's measured folder is the largest leaf that is not the one shown", () => {
    const folders = [
      { path: "Assets", recursive: 9, has_children: true },
      { path: "Assets/Models", recursive: 6, has_children: false },
      { path: "Assets/Textures", recursive: 3, has_children: false },
    ];
    expect(measuredFolder(folders, null)).toBe("Assets/Models");
    expect(measuredFolder(folders, "Assets/Models")).toBe("Assets/Textures");
    expect(measuredFolder([folders[0]], null)).toBeNull();
  });
});
