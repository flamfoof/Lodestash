import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { IdentifyProgress, StageFailureInfo } from "../../api/generated";
import { ASSETS, PROJECT, SIZE_THRESHOLDS, TRAITS } from "../../fixtures/library";
import IdentifyScreen from "../../screens/IdentifyScreen.svelte";
import { Selection } from "../../state/selection.svelte";
import { menuFor } from "../asset/actions";
import type { AssetSummary } from "../asset/model";
import Inspector from "../inspector/Inspector.svelte";
import { failedSummary, failureBreakdown, failureLine, kindLabel, stageLabel } from "./failures";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const failure = (over: Partial<StageFailureInfo> = {}): StageFailureInfo => ({ stage: "visual_embed", kind: "unreadable", reason: "the model could not be loaded: Not an FBX file", attempts: 1, failed_at: 100, ...over });

describe("what a failed stage says (failures.ts)", () => {
  it("a stage and a kind are words; one this build does not know is shown as the engine names it", () => {
    expect(["metrics", "dependencies", "preview", "audio_embed", "audio_tags", "visual_embed", "tags", "new_stage"].map(stageLabel)).toEqual(["Metrics", "Linked files", "Preview", "Sound search", "Sound tags", "Visual search", "Tags", "new_stage"]);
    expect(["unreachable", "unreadable", "failed", "odd"].map(kindLabel)).toEqual(["the file could not be reached", "the file could not be read", "the stage produced nothing", "odd"]);
  });

  it("an asset's line is the stage, what kind of failure, the engine's reason, and how often it was tried", () => {
    expect(failureLine(failure())).toBe("Visual search — the file could not be read: the model could not be loaded: Not an FBX file");
    expect(failureLine(failure({ stage: "tags", kind: "failed", reason: " ", attempts: 3 }))).toBe("Tags — the stage produced nothing (tried 3 times)");
  });

  it("the backlog's failures are summed per stage, most first", () => {
    const counts = [
      { stage: "tags", kind: "failed", count: 1 },
      { stage: "preview", kind: "unreadable", count: 2 },
      { stage: "preview", kind: "unreachable", count: 1 },
    ];
    expect(failureBreakdown(counts)).toBe("Preview 3 · Tags 1");
    expect(failedSummary(3, counts)).toBe("3 assets could not be fully appraised and will not be tried again until the file changes or you retry — Preview 3 · Tags 1");
    expect(failedSummary(1, [])).toBe("1 asset could not be fully appraised and will not be tried again until the file changes or you retry");
  });
});

describe("Identify says what appraisal gave up on", () => {
  const backlog = (ASSETS as AssetSummary[]).slice(0, 2);
  const progress = (over: Partial<IdentifyProgress> = {}): IdentifyProgress => ({ active: false, done: 0, total: 0, failed: 0, remaining: 5, libraries: [], ...over });
  function render(p: IdentifyProgress, props: Record<string, unknown> = {}) {
    const onretryfailed = vi.fn();
    app = mount(IdentifyScreen, { target: document.body, props: { assets: backlog, progress: p, selection: new Selection(), project: PROJECT, traits: TRAITS, thresholds: SIZE_THRESHOLDS, onretryfailed, ...props } });
    flushSync();
    return onretryfailed;
  }
  const notice = () => document.querySelector<HTMLElement>("[data-identify-failed]");

  it("nothing is drawn while nothing has failed — or where the engine does not say", () => {
    render(progress());
    expect(notice()).toBeNull();
    unmount(app!);
    render(progress({ failed_assets: 0, stage_failures: [] }));
    expect(notice()).toBeNull();
  });

  it("counts the assets, names the stages, and Retry failed asks once for all of them", () => {
    const onretryfailed = render(progress({ failed_assets: 3, stage_failures: [{ stage: "visual_embed", kind: "unreadable", count: 3 }] }));
    expect(notice()!.textContent?.replace(/\s+/g, " ").trim()).toContain("3 assets could not be fully appraised");
    expect(notice()!.textContent).toContain("Visual search 3");
    notice()!.querySelector<HTMLButtonElement>("[data-identify-retry]")!.click();
    expect(onretryfailed).toHaveBeenCalledTimes(1);
  });

  it("while the retry is on its way it says so and cannot be asked for twice", () => {
    render(progress({ failed_assets: 1, stage_failures: [] }), { retrying: true });
    expect(notice()!.textContent).toContain("retrying…");
    expect(notice()!.querySelector("[data-identify-retry]")).toBeNull();
  });
});

describe("the inspector lists an asset's failed stages", () => {
  const beaver = ASSETS.find((a) => a.name === "Beaver_LowPoly")!;
  const section = () => document.querySelector<HTMLElement>("[data-stage-failures]");

  it("no section for an asset with none", () => {
    app = mount(Inspector, { target: document.body, props: { asset: beaver, project: PROJECT } });
    flushSync();
    expect(section()).toBeNull();
  });

  it("a line per failed stage with its reason, and Retry asks for this asset's", () => {
    const onretrystages = vi.fn();
    app = mount(Inspector, { target: document.body, props: { asset: { ...beaver, stage_failures: [failure(), failure({ stage: "preview", kind: "unreachable", reason: "the library folder is not there" })] }, project: PROJECT, onretrystages } });
    flushSync();
    expect(section()!.getAttribute("aria-label")).toBe("Appraisal problems");
    expect([...section()!.querySelectorAll("li .why")].map((why) => why.textContent?.trim())).toEqual([
      "Visual search — the file could not be read: the model could not be loaded: Not an FBX file",
      "Preview — the file could not be reached: the library folder is not there",
    ]);
    const retry = section()!.querySelector<HTMLButtonElement>("button")!;
    expect(retry.textContent?.trim()).toBe("Retry");
    retry.click();
    expect(onretrystages).toHaveBeenCalledTimes(1);
  });

  it("Retry waits while one is on its way", () => {
    app = mount(Inspector, { target: document.body, props: { asset: { ...beaver, stage_failures: [failure()] }, project: PROJECT, onretrystages: vi.fn(), retrying: true } });
    flushSync();
    const retry = section()!.querySelector<HTMLButtonElement>("button")!;
    expect([retry.disabled, retry.textContent?.trim()]).toEqual([true, "Retrying…"]);
  });
});

describe("a screen that does not offer an action leaves it out of the context menu", () => {
  it("Identify's menu has no Stage — left out, not disabled; the Library's is unchanged", () => {
    const ctx = { targets: [ASSETS[0] as AssetSummary], project: PROJECT };
    const ids = (entries: ReturnType<typeof menuFor>) => entries.flatMap((e) => ("id" in e && e.id ? [e.id] : []));
    expect(ids(menuFor(ctx))).toContain("stage");
    const without = ids(menuFor(ctx, ["stage"]));
    expect(without).not.toContain("stage");
    expect(without).toEqual(ids(menuFor(ctx)).filter((id) => id !== "stage"));
  });
});
