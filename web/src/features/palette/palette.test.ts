import { describe, expect, it, vi } from "vitest";
import { ASSETS } from "../../fixtures/library";
import { asSummary } from "../asset/model";
import { assetCommand, buildCommands, listFor, NOTHING_SELECTED, paletteTags, score, type PaletteHost } from "./palette";

function host(over: Partial<PaletteHost> = {}): PaletteHost {
  return {
    route: "library",
    targets: [],
    project: null,
    tags: [
      { namespace: "subject", value: "rock", count: 3 },
      { namespace: "material", value: "moss", count: 1 },
    ],
    layout: "grid",
    favoritesOnly: false,
    mode: "tags",
    navigate: vi.fn(),
    category: vi.fn(),
    view: vi.fn(),
    searchMode: vi.fn(),
    clearFilters: vi.fn(),
    filterTag: vi.fn(),
    intent: vi.fn(),
    settings: vi.fn(),
    addSource: vi.fn(),
    focusSearch: vi.fn(),
    undo: vi.fn(),
    redo: vi.fn(),
    ...over,
  };
}

const labels = (q: string, h = host()) => listFor(buildCommands(h), q).map((c) => c.label);
const rock = asSummary(ASSETS.find((a) => a.name === "Rock_Mossy_03")!);

describe("the command palette's model (UI-SPEC §0.6)", () => {
  it("opens on every screen and what can be done, never on a disabled command or the tag list", () => {
    const shown = listFor(buildCommands(host()), "");
    expect(shown.filter((c) => c.group === "go").map((c) => c.label)).toEqual(["Library", "Favorites", "Identify", "Collections", "Packages", "Unity Assets", "Traits", "Stats", "Duplicates", "Trash", "Settings"]);
    expect(shown.some((c) => c.group === "tags")).toBe(false);
    expect(shown.some((c) => c.group === "selection")).toBe(false); // nothing is selected
    expect(shown.every((c) => !c.disabled)).toBe(true);
  });

  it("finds by the start of the label first, then a word of it, then anywhere, then keywords", () => {
    expect(score({ label: "Trash" }, "tra")).toBe(0);
    expect(score({ label: "Show Models" }, "mod")).toBe(1);
    expect(score({ label: "Unity Assets" }, "ty as")).toBe(2);
    expect(score({ label: "Storage", keywords: "cache workspace" }, "cache")).toBe(3);
    expect(score({ label: "Trash" }, "zzz")).toBeNull();
    // Every word must be there, in any order.
    expect(score({ label: "Settings › Cloud tagging", keywords: "endpoint" }, "endpoint cloud")).not.toBeNull();
    expect(labels("dup")).toEqual(["Duplicates"]);
  });

  it("lists tags as stored — namespace:value — when typed for, and a tag chosen filters the Library by its value", () => {
    const h = host();
    const shown = listFor(buildCommands(h), "ro");
    const tag = shown.find((c) => c.id === "tag:subject:rock")!;
    expect(tag.label).toBe("subject:rock");
    expect(tag.hint).toBe("3 assets");
    tag.run();
    expect(h.filterTag).toHaveBeenCalledWith("rock");
  });

  it("typing a namespace and its colon lists that namespace's values, past the usual six", () => {
    const colors = ["red", "green", "blue", "amber", "teal", "violet", "black", "white"].map((value, i) => ({ namespace: "color", value, count: 20 - i }));
    const h = host({ tags: [...colors, { namespace: "subject", value: "red-panda", count: 30 }, { namespace: "material", value: "color-grade", count: 25 }] });
    const tags = (q: string) => listFor(buildCommands(h), q).filter((c) => c.group === "tags").map((c) => c.label);
    expect(tags("color:")).toEqual(colors.map((c) => `color:${c.value}`));
    expect(tags("color:re")).toEqual(["color:red"]);
    // A value alone still finds it in any namespace, at most six.
    expect(tags("red")).toEqual(["color:red", "subject:red-panda"]);
    expect(tags("color")).toHaveLength(6);
  });

  it("takes the palette's tags from the vocabulary: in use, most used first, each in its namespace", () => {
    const def = (namespace: string, name: string, count: number) => ({ namespace, name, count });
    expect(paletteTags({ traits: [def("subject", "rock", 3), def("style", "unused", 0)], tags: [def("color", "red", 5), def("free", "rock", 3)] })).toEqual([
      { namespace: "color", value: "red", count: 5 },
      { namespace: "free", value: "rock", count: 3 },
      { namespace: "subject", value: "rock", count: 3 },
    ]);
    expect(paletteTags(undefined)).toEqual([]);
  });

  it("offers the selection's actions through actions.ts — the intent it runs is that module's", () => {
    const h = host({ targets: [rock] });
    const shown = listFor(buildCommands(h), "");
    const fav = shown.find((c) => c.id === "action:favorite")!;
    expect(fav.label).toBe(rock.favorite ? "Remove from Favorites" : "Add to Favorites");
    expect(fav.hint).toBe("Rock_Mossy_03");
    fav.run();
    expect(h.intent).toHaveBeenCalledWith(expect.objectContaining({ action: "favorite", ids: [rock.id] }));
    // A model does not play: not listed until typed for, then listed with the reason.
    expect(shown.some((c) => c.id === "action:play")).toBe(false);
    const play = listFor(buildCommands(h), "play").find((c) => c.id === "action:play")!;
    expect(play.disabled).toBe("Only sounds play");
    // Import needs a project — the reason actions.ts gives.
    expect(listFor(buildCommands(h), "import").find((c) => c.id === "action:import")?.disabled).toContain("No project is connected");
  });

  it("leaves out what a screen does not offer at all (Identify has no Stage)", () => {
    const shown = buildCommands(host({ route: "identify", targets: [rock], without: ["stage"] }));
    expect(shown.some((c) => c.id === "action:stage")).toBe(false);
  });

  it("puts found assets first, and an asset chosen is revealed", () => {
    const reveal = vi.fn();
    const found = assetCommand(rock, reveal);
    const shown = listFor([...buildCommands(host()), found], "rock");
    expect(shown[0]).toBe(found);
    // What it is and its pack, as the drawing hints a found asset (UI-SPEC §0.6).
    expect(found.hint).toBe(`model 3d · ${rock.package?.name}`);
    found.run();
    expect(reveal).toHaveBeenCalledWith(rock);
  });

  it("with nothing selected, a selection's action is found when typed for — struck through, saying why", () => {
    expect(listFor(buildCommands(host()), "").some((c) => c.group === "selection")).toBe(false);
    const stage = listFor(buildCommands(host()), "stage");
    expect(stage.map((c) => [c.id, c.label, c.disabled])).toEqual([["action:stage", "Stage", NOTHING_SELECTED]]);
    stage[0].run();
  });

  it("jumps to a Settings card by its data-settings name, and words the mode switch by the mode", () => {
    const h = host({ mode: "ai" });
    listFor(buildCommands(h), "mcp").find((c) => c.id === "settings:mcp")!.run();
    expect(h.settings).toHaveBeenCalledWith("mcp");
    expect(labels("search by", h)).toContain("Search by name and tags");
    expect(labels("search by")).toContain("Search by meaning (AI)");
  });

  it("EXTRACTED PACKS — WORKSPACE has a jump of its own, found by its words; Storage still lands on PREVIEW CACHE", () => {
    const h = host();
    for (const typed of ["workspace", "reclaim", "extracted"]) expect(listFor(buildCommands(h), typed)[0]?.id, typed).toBe("settings:workspace");
    listFor(buildCommands(h), "extracted")[0].run();
    expect(h.settings).toHaveBeenCalledWith("workspace");
    expect(listFor(buildCommands(h), "storage")[0]?.id).toBe("settings:storage");
    expect(listFor(buildCommands(h), "storage").map((c) => c.label)).toContain("Settings › Extracted packs");
  });
});
