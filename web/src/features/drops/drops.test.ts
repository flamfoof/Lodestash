import { describe, expect, it } from "vitest";
import { addable, addingLine, addLabel, moreLine, verdictLine } from "./drops";

describe("drag-in words (UI-SPEC §0.6)", () => {
  it("says what each verdict means, naming the library it concerns", () => {
    expect(verdictLine({ verdict: "add", library: null })).toBe("becomes a new library");
    expect(verdictLine({ verdict: "inside", library: "Synty" })).toContain("inside the library Synty");
    expect(verdictLine({ verdict: "contains", library: "Synty" })).toContain("listed twice");
    expect(verdictLine({ verdict: "file", library: null })).toContain("drop the folder that holds it");
    expect(verdictLine({ verdict: "missing", library: null })).toContain("not found");
    expect(verdictLine({ verdict: "library", library: "Synty" })).toContain("already the library Synty");
  });

  it("counts only the folders Add would add, and words the button and toast by that count", () => {
    const set = { items: [{ path: "a", verdict: "add" as const, library: null }, { path: "b", verdict: "file" as const, library: null }, { path: "c", verdict: "add" as const, library: null }] };
    expect(addable(set)).toBe(2);
    expect(addLabel(2)).toBe("Add 2 folders");
    expect(addLabel(1)).toBe("Add 1 folder");
    expect(addingLine(1)).toContain("Adding 1 folder");
    expect(moreLine(6)).toBe("…and 6 more not listed — they are not added");
  });
});
