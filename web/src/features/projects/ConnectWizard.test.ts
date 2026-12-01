import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ImportBatch, ProjectInfo } from "../../api/generated";
import { keymap } from "../../app/keymap.svelte";
import { resetOverlays } from "../../app/overlay";
import { alreadyConnected, candidateBadge, destSubfolder, detailRows, folderName, nextDot, noCandidatesLine, REPORTED_LATER, type ProjectCandidate } from "./connect";
import ConnectWizard from "./ConnectWizard.svelte";
import { historyLabel, projectHistory, undoneLine, undoQuestion } from "./projects";

const SPACE: ProjectCandidate = { name: "SpaceMiner", path: "G:/Projects/SpaceMiner", unity: true, unity_version: "6000.0.32f1", pipeline: "urp" };
const BLENDER: ProjectCandidate = { name: "Blender_Exports", path: "G:/Projects/Blender_Exports", unity: false };

describe("connect.ts — the wizard's words and rules", () => {
  it("a folder is named by its last part, whatever the slashes", () => {
    expect([folderName("G:/Projects/SpaceMiner"), folderName("D:\\Unity\\CozyFarm\\"), folderName("Solo")]).toEqual(["SpaceMiner", "CozyFarm", "Solo"]);
  });

  it("a candidate says what it is: a Unity project with its editor and pipeline, or not one", () => {
    expect(candidateBadge(SPACE)).toEqual({ badge: "✓ Unity project", meta: "Unity 6000.0.32f1 · URP" });
    expect(candidateBadge(BLENDER)).toEqual({ badge: "✕ not a project", meta: "no ProjectSettings found" });
  });

  it("step 2 says what was read, and that what was not is reported later — and that imports land on editor focus, no plugin", () => {
    expect(detailRows(SPACE)).toEqual([
      ["Editor", "Unity 6000.0.32f1 — ProjectVersion.txt"],
      ["Render pipeline", "URP"],
      ["Bridge", "imports on editor focus — no plugin"],
    ]);
    expect(detailRows({ unity_version: null, pipeline: null }).slice(0, 2).map(([, v]) => v)).toEqual([REPORTED_LATER, REPORTED_LATER]);
  });

  it("the destination is a plain path under Assets/: the prefix is dropped, and a path off it is refused with why", () => {
    expect(destSubfolder("Assets/Imported")).toEqual({ ok: true, value: "Imported" });
    expect(destSubfolder(" assets\\Art\\External/ ")).toEqual({ ok: true, value: "Art/External" });
    expect(destSubfolder("ThirdParty")).toEqual({ ok: true, value: "ThirdParty" });
    for (const bad of ["", "Assets/", "Assets/../Secrets", "C:/Elsewhere", "/abs"]) expect(destSubfolder(bad).ok, bad).toBe(false);
  });

  it("a new project's dot is the next of the palette; a folder already connected is found whatever its slashes", () => {
    expect([nextDot([]), nextDot([1]), nextDot([1, 2, 3, 4])]).toEqual(["var(--ls-warning)", "var(--ls-danger)", "var(--ls-warning)"]);
    const projects = [{ id: 2, name: "MyRPG", project_path: "D:\\Unity\\MyRPG", is_active: true }] as ProjectInfo[];
    expect(alreadyConnected(projects, "d:/unity/myrpg/")?.id).toBe(2);
    expect(alreadyConnected(projects, "D:/Unity/Other")).toBeUndefined();
  });

  it("RECENT EXPORTS is the active project's last four runs, said as files → where", () => {
    const run = (id: number, project_id: number, dest = "Assets/Imported"): ImportBatch => ({ batch_id: `b${id}`, project_id, project_name: project_id === 1 ? "MyRPG" : "Other", dest, file_count: id, imported_at: 0 });
    const batches = [run(1, 1), run(2, 2), run(3, 1), run(4, 1), run(5, 1), run(6, 1)];
    expect(projectHistory(batches, 1).map((b) => b.batch_id)).toEqual(["b1", "b3", "b4", "b5"]);
    expect(projectHistory(batches, null)).toEqual([]);
    expect([historyLabel(run(1, 1)), historyLabel(run(3, 1, ""))]).toEqual(["1 file → Assets/Imported", "3 files → MyRPG"]);
    expect(undoQuestion(run(3, 1)).message).toContain("The 3 files it copied into MyRPG (Assets/Imported) go to the Recycle Bin");
    expect(undoQuestion(run(3, 1)).message).toContain("Any you changed since stay where they are");
    expect(undoneLine({ changed: 2, refused: 1, failed: 0 }, "MyRPG")).toBe("↩ 2 files from MyRPG removed to the Recycle Bin · 1 left alone (gone already, or outside the run's folder)");
    // V2-S1: an original inside a library root is kept, and the toast says so.
    expect(undoneLine({ changed: 1, refused: 0, failed: 0, kept: 1 }, "MyRPG")).toBe("↩ 1 file from MyRPG removed to the Recycle Bin · 1 kept (an original in a library, never removed)");
    // R20 (ADR-0046): what changed since, what predates the fingerprint, and a drive with no bin, each said apart.
    expect(undoneLine({ changed: 3, refused: 0, failed: 0, kept_changed: 2 }, "MyRPG")).toBe("↩ 3 files from MyRPG removed to the Recycle Bin · 2 kept because they changed");
    expect(undoneLine({ changed: 0, refused: 0, failed: 0, kept_changed: 1, kept_unverified: 1, kept_no_bin: 2 }, "MyRPG")).toBe(
      "↩ 0 files from MyRPG removed to the Recycle Bin · 1 kept because it changed · 1 kept — written before this version, so Lodestash can't tell whether you changed it · 2 kept — no Recycle Bin on that drive",
    );
    expect(undoneLine({ changed: 0, refused: 0, failed: 0, kept: 2 }, "MyRPG")).toContain("· 2 kept (originals in a library, never removed)");
  });
});

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach();
  resetOverlays();
  document.body.innerHTML = "";
});

function render(props: Record<string, unknown> = {}) {
  const calls = { onpick: vi.fn(), onbrowse: vi.fn(), onback: vi.fn(), onconnect: vi.fn(), onclose: vi.fn() };
  app = mount(ConnectWizard, { target: document.body, props: { open: true, ...calls, ...props } });
  flushSync();
  return calls;
}
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]');
const button = (text: string) => [...dialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(text))!;

describe("ConnectWizard", () => {
  it("step 1 lists the folders: a Unity project is picked, one that is not is disabled and says why; Browse asks the app", () => {
    const { onpick, onbrowse } = render({ candidates: [SPACE, BLENDER] });
    expect(dialog()!.getAttribute("aria-labelledby")).toBeTruthy();
    expect(document.getElementById(dialog()!.getAttribute("aria-labelledby")!)?.textContent).toBe("Connect a Unity project");
    expect(dialog()!.textContent).toContain("step 1 / 2 · pick folder");
    const rows = [...dialog()!.querySelectorAll<HTMLButtonElement>('ul[aria-label="Folders found"] button')];
    expect(rows.map((r) => [r.disabled, r.querySelector(".badge")?.textContent])).toEqual([
      [false, "✓ Unity project"],
      [true, "✕ not a project"],
    ]);
    expect(document.activeElement).toBe(rows[0]); // focus starts on the first folder
    rows[0].click();
    expect(onpick).toHaveBeenCalledWith(SPACE);
    button("⌕ Browse elsewhere").click();
    expect(onbrowse).toHaveBeenCalledTimes(1);
  });

  it("with no candidates step 1 says why, and Browse is the way in", () => {
    expect(noCandidatesLine(true)).toContain("No Unity project was found");
    render({ candidates: [], noCandidates: noCandidatesLine(false) });
    expect(dialog()!.querySelector("[data-connect-none]")?.textContent).toContain("does not look for Unity projects on this profile");
    expect(document.activeElement).toBe(button("⌕ Browse elsewhere"));
  });

  it("step 2 says the folder back, offers the presets and the field, and connects with the subfolder under Assets/", () => {
    const { onconnect, onback } = render({ picked: SPACE });
    expect(dialog()!.textContent).toContain("step 2 / 2 · confirm");
    expect(dialog()!.textContent).toContain("Unity 6000.0.32f1 — ProjectVersion.txt");
    const presets = [...dialog()!.querySelectorAll<HTMLButtonElement>('[aria-label="Destination presets"] button')];
    expect(presets.map((p) => [p.textContent?.trim(), p.getAttribute("aria-pressed")])).toEqual([
      ["Assets/Imported", "true"],
      ["Assets/ThirdParty", "false"],
      ["Assets/Art/External", "false"],
    ]);
    presets[2].click();
    flushSync();
    const field = dialog()!.querySelector<HTMLInputElement>("input")!;
    expect(field.value).toBe("Assets/Art/External");
    button("Connect project").click();
    expect(onconnect).toHaveBeenCalledWith("Art/External");
    button("← Back").click();
    expect(onback).toHaveBeenCalledTimes(1);
  });

  it("a destination off Assets/ is refused under the field, and Connect waits for a good one", () => {
    const { onconnect } = render({ picked: SPACE });
    const field = dialog()!.querySelector<HTMLInputElement>("input")!;
    field.value = "../Elsewhere";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(dialog()!.querySelector('[role="alert"]')?.textContent).toContain("inside Assets/");
    expect(button("Connect project").disabled).toBe(true);
    button("Connect project").click();
    expect(onconnect).not.toHaveBeenCalled();
  });

  it("a folder already connected says so; a folder only browsed to says its editor is reported later", () => {
    render({ picked: { name: "MyRPG", path: "D:/Unity/MyRPG", unity: true }, existing: { id: 1, name: "MyRPG", project_path: "D:/Unity/MyRPG", is_active: false } });
    expect(dialog()!.querySelector("[data-connect-existing]")?.textContent).toContain("Already connected as MyRPG — connecting makes it the active project again");
    expect(dialog()!.textContent).toContain("Folder chosen — confirm where exports land.");
    expect(dialog()!.textContent).toContain(REPORTED_LATER);
  });

  it("Escape closes it", () => {
    const { onclose } = render({ candidates: [SPACE] });
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();
    expect(dialog()).toBeNull();
    expect(onclose).toHaveBeenCalledTimes(1);
  });
});
