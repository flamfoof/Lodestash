import { describe, expect, it } from "vitest";
import { modelLine } from "./models";

describe("modelLine — a local model's well (UI-SPEC §11.2; KANBAN R15)", () => {
  it("says installed or not downloaded, and the download's size", () => {
    expect(modelLine({ installed: true, size_mb: 412, reindexing: null })).toBe("installed · about 412 MB");
    expect(modelLine({ installed: false, size_mb: 163 })).toBe("not downloaded · about 163 MB");
  });

  it("says what is being re-done for an installed model while a re-index lasts", () => {
    expect(modelLine({ installed: true, size_mb: 412, reindexing: 12045 })).toBe("installed · re-indexing 12,045 assets for this model · about 412 MB");
    expect(modelLine({ installed: true, size_mb: 412, reindexing: 1 })).toBe("installed · re-indexing 1 asset for this model · about 412 MB");
  });

  it("says nothing of a re-index when none is owed, or the model is not installed", () => {
    expect(modelLine({ installed: true, size_mb: 412, reindexing: 0 })).toBe("installed · about 412 MB");
    expect(modelLine({ installed: false, size_mb: 412, reindexing: 30 })).toBe("not downloaded · about 412 MB");
  });
});
