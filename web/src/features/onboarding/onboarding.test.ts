import { describe, expect, it } from "vitest";
import { alreadyListed, appraisalLines, folderName, offered, scanLabel, scanLine, scanSummary, sourceLines } from "./onboarding";

const source = { id: 1, name: "Synty", kind: "folder", root_path: "D:\\Assets\\Synty", state: "available", watch_enabled: true, asset_count: 12, last_seen_at: null, last_scanned_at: null, excludes: 0, missing: 0 };

describe("onboarding (UI-SPEC §1)", () => {
  it("opens only when the engine says it is not skipped and the catalog has no library", () => {
    expect(offered(null, { libraries: [] })).toBeNull();
    expect(offered({ skip_onboarding: false }, undefined)).toBeNull();
    expect(offered({ skip_onboarding: false }, { libraries: [] })).toBe(true);
    expect(offered({ skip_onboarding: true }, { libraries: [] })).toBe(false);
    expect(offered({ skip_onboarding: false }, { libraries: [{ id: 1, name: "Synty", kind: "folder", state: "available", count: 3 }] })).toBe(false);
    // An answer that does not say is not "false".
    expect(offered({} as { skip_onboarding: boolean }, { libraries: [] })).toBe(false);
  });

  it("lists the Unity cache first, then the libraries, then the folders chosen here", () => {
    const rows = sourceLines([source], [{ path: "C:\\Unity\\Asset Store-5.x", packs: 1 }], ["D:\\New\\Forest"]);
    expect(rows.map((r) => [r.name, r.count, r.tag, r.pending])).toEqual([
      ["Unity Asset Store cache", "1 pack", "auto-detected", false],
      ["Synty", "12 assets", "folder", false],
      ["Forest", "not scanned yet", "folder", true],
    ]);
  });

  it("names, counts and refuses a folder listed twice as the engine compares paths", () => {
    expect(folderName("D:\\New\\Forest\\")).toBe("Forest");
    expect(alreadyListed("d:/assets/synty/", [source], [])).toBe(true);
    expect(alreadyListed("D:\\Other", [source], ["D:\\Other"])).toBe(true);
    expect(alreadyListed("D:\\Other", [source], [])).toBe(false);
    expect(scanLabel(0, 0)).toBe("⌕ Scan");
    expect(scanLabel(1, 1)).toBe("⌕ Scan 2 new sources");
  });

  it("says the cloud is off unless it is on, and what the local models are", () => {
    const models = { device: "cpu", models_dir: "C:\\m", models: [{ id: "siglip", label: "SigLIP", installed: false, size_mb: 1 }] } as never;
    expect(appraisalLines({ auto_identify: true, api_tagging_enabled: false }, models)).toEqual({
      models: "1 local model not downloaded yet — Settings → Identify profile gets them; until then names and tags are searched.",
      cloud: "Cloud tagging is off — nothing leaves this machine unless you turn it on in Settings, per kind of file.",
    });
    expect(appraisalLines({ auto_identify: true, api_tagging_enabled: true }, null).cloud).toContain("Cloud tagging is on");
  });

  it("a scan's line says how it ended; the summary says whether appraisal runs", () => {
    expect(scanLine({ label: "Scan Forest", state: "running", error: null, changed: null })).toBe("⟡ Scan Forest…");
    expect(scanLine({ label: "Scan Forest", state: "error", error: "the folder is gone", changed: null })).toBe("✕ Scan Forest — the folder is gone");
    expect(scanSummary(19, 2, true)).toMatchObject({ line: "✓ index up to date — 19 content assets across 2 libraries", appraising: true });
    expect(scanSummary(19, 2, false).callout).toContain("Appraisal on this machine is off");
    expect(scanSummary(0, 1, true).appraising).toBe(false);
  });
});
