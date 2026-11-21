import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectInfo } from "../../api/generated";
import { keymap } from "../../app/keymap.svelte";
import { resetOverlays } from "../../app/overlay";
import ConfigNotice from "../engine/ConfigNotice.svelte";
import { editorLabel } from "./projects";
import ProjectSwitcher from "./ProjectSwitcher.svelte";

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let chip: HTMLButtonElement;

beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
  chip = document.createElement("button");
  chip.textContent = "MyRPG · Unity";
  document.body.appendChild(chip);
  chip.focus();
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach();
  resetOverlays();
  document.body.innerHTML = "";
});

const project = (over: Partial<ProjectInfo>): ProjectInfo => ({ id: 1, name: "MyRPG", project_path: "D:/Unity/MyRPG", is_active: true, unity_version: "6000.0.23f1", color: "#5BD897", ...over });
const PROJECTS = [project({}), project({ id: 2, name: "Platformer", project_path: "D:/Unity/Platformer", is_active: false, unity_version: null, color: null })];

function render(props: Record<string, unknown> = {}) {
  const onpick = vi.fn();
  const onretry = vi.fn();
  app = mount(ProjectSwitcher, { target: document.body, props: { open: true, anchor: chip, projects: PROJECTS, onpick, onretry, ...props } });
  flushSync();
  return { onpick, onretry };
}

const panel = () => document.querySelector<HTMLElement>("[data-project-switcher]");
const rows = () => [...document.querySelectorAll<HTMLButtonElement>("[data-project]")];

describe("ProjectSwitcher", () => {
  it("lists each project with its editor and path, and marks the active one — by more than its ✓", () => {
    render();
    const parts = (r: HTMLElement) => [".title", ".note", ".detail"].map((part) => r.querySelector(part)?.textContent);
    expect(rows().map(parts)).toEqual([
      ["MyRPG", "Unity 6", "D:/Unity/MyRPG"],
      ["Platformer", "Unity", "D:/Unity/Platformer"],
    ]);
    expect(rows().map((r) => r.getAttribute("aria-current"))).toEqual(["true", null]);
    expect(rows()[0].querySelector('[aria-label="Active"]')).not.toBeNull();
    expect(panel()!.textContent).toContain("staging trays are per-project");
  });

  it("a row counts what its tray holds (only when it holds anything) and what has been imported", () => {
    render({ projects: [project({ staged: 3, imported: 12 }), project({ id: 2, name: "Platformer", is_active: false, staged: 0, imported: 0 })] });
    expect(rows().map((r) => [r.querySelector("[data-staged]")?.textContent ?? null, r.querySelector("[data-imported]")?.textContent ?? null])).toEqual([
      ["3 staged", "12 imported"],
      [null, "0 imported"],
    ]);
  });

  it("choosing a row asks for that project", () => {
    const { onpick } = render();
    rows()[1].click();
    expect(onpick.mock.calls.map(([p]) => (p as ProjectInfo).id)).toEqual([2]);
  });

  it("opens with focus on its first control, and Escape closes it and hands focus back to the chip", () => {
    render();
    expect(document.activeElement).toBe(rows()[0]);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(chip);
  });

  it("says when it is loading, when the list could not be read (with a way to ask again), and when there is none", () => {
    render({ projects: [], loading: true });
    expect(panel()!.querySelector('[role="status"]')?.getAttribute("aria-label")).toBe("Loading projects");
    unmount(app!);
    const { onretry } = render({ projects: [], failure: "The app did not answer." });
    expect(panel()!.textContent).toContain("The app did not answer.");
    [...panel()!.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Try again")!.click();
    expect(onretry).toHaveBeenCalledTimes(1);
    unmount(app!);
    render({ projects: [] });
    expect(panel()!.textContent).toContain("No project is connected yet.");
  });

  it("Connect is disabled with its reason while the wizard does not exist — said in words, not only a tooltip", () => {
    render({ connectBlocked: "The Connect wizard is not rebuilt yet (v2 plan P7)" });
    const connect = [...panel()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes("Connect Unity project…"))!;
    expect([connect.disabled, connect.title]).toEqual([true, "The Connect wizard is not rebuilt yet (v2 plan P7)"]);
    expect(panel()!.textContent).toContain("The Connect wizard is not rebuilt yet");
  });

  it("an editor is named by its release; without a version it is the engine alone", () => {
    expect(editorLabel({ unity_version: "6000.2.1f1" })).toBe("Unity 6.2");
    expect([editorLabel({ unity_version: "6000.0.23f1" }), editorLabel({ unity_version: "2022.3.10f1" }), editorLabel({ unity_version: null }), editorLabel({ unity_version: " " })]).toEqual(["Unity 6", "Unity 2022", "Unity", "Unity"]);
  });
});

describe("ConfigNotice", () => {
  const notices = () => [...document.querySelectorAll<HTMLElement>("[data-config-notice]")];

  it("draws nothing when the engine reports neither", () => {
    app = mount(ConfigNotice, { target: document.body, props: {} });
    flushSync();
    expect(notices()).toEqual([]);
  });

  it("a config set aside says where, and can be dismissed", () => {
    const ondismiss = vi.fn();
    app = mount(ConfigNotice, { target: document.body, props: { recovered: "config.json.unreadable-1", ondismiss } });
    flushSync();
    expect(notices().map((n) => n.dataset.configNotice)).toEqual(["recovered"]);
    expect(notices()[0].textContent).toContain("config.json.unreadable-1");
    notices()[0].querySelector<HTMLButtonElement>('button[aria-label="Dismiss"]')!.click();
    expect(ondismiss).toHaveBeenCalledTimes(1);
  });

  it("a config that cannot be read is a standing line with its reason and no dismiss: it is a state", () => {
    app = mount(ConfigNotice, { target: document.body, props: { unreadable: "config.json: expected `,` at line 3" } });
    flushSync();
    expect(notices().map((n) => n.dataset.configNotice)).toEqual(["unreadable"]);
    expect(notices()[0].textContent).toContain("expected `,` at line 3");
    expect(notices()[0].querySelector("button")).toBeNull();
  });
});
