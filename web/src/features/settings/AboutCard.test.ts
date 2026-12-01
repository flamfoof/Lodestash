import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppInfo } from "../../api/generated";
import AboutCard from "./AboutCard.svelte";
import { aboutFolders, LOG_DAYS, versionLine } from "./about";

let app: ReturnType<typeof mount> | null = null;
let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.appendChild(root);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const INFO: AppInfo = {
  version: "1.0.0",
  build: "436a024",
  api: "v1",
  schema: 43,
  license: "MIT",
  notices: true,
  user_guide_url: "https://github.com/flamfoof/Lodestash/blob/main/docs/USER-GUIDE.md",
  release_notes_url: "https://github.com/flamfoof/Lodestash/releases",
  folders: [
    { place: "catalog", path: "C:\\Users\\you\\AppData\\Roaming\\Lodestash", exists: true },
    { place: "config", path: "C:\\Users\\you\\AppData\\Roaming\\Lodestash", exists: true },
    { place: "models", path: "C:\\Users\\you\\AppData\\Roaming\\Lodestash\\models", exists: false },
    { place: "logs", path: null, exists: false },
  ],
};

function render(props: Record<string, unknown> = {}) {
  const h = { onopen: vi.fn(), onlink: vi.fn() };
  app = mount(AboutCard, { target: root, props: { info: INFO, ...h, ...props } });
  flushSync();
  return h;
}

const card = () => root.querySelector<HTMLElement>('[data-settings="about"]')!;
const button = (label: string) => [...card().querySelectorAll<HTMLButtonElement>("button")].filter((b) => b.textContent?.trim() === label);

describe("ABOUT (UI-SPEC §11.8)", () => {
  it("says the version, the build, the API and the schema — and leaves out what it does not know", () => {
    expect(versionLine(INFO)).toBe("build 436a024 · API v1 · catalog schema 43");
    expect(versionLine({ ...INFO, build: null, schema: null })).toBe("API v1");
    render();
    expect(card().textContent).toContain("Lodestash 1.0.0");
    expect(card().textContent).toContain("MIT licence");
  });

  it("lists the four folders with their paths, or why there is none", () => {
    const rows = aboutFolders(INFO);
    expect(rows.map((r) => r.title)).toEqual(["Catalog", "Config", "Models", `Logs · the last ${LOG_DAYS} days`]);
    expect(rows[0]).toMatchObject({ line: "C:\\Users\\you\\AppData\\Roaming\\Lodestash", mono: true, unavailable: undefined });
    expect(rows[2].unavailable).toMatch(/not created yet/i);
    expect(rows[3]).toMatchObject({ mono: false, line: expect.stringMatching(/no log file/) });
  });

  it("opens a place by its name, and only one that is there", () => {
    const h = render();
    const open = button("Open folder");
    expect(open).toHaveLength(4);
    open[0].click();
    expect(h.onopen).toHaveBeenCalledWith("catalog");
    // Models not on disk yet, no log file: inert, the reason its tooltip, nothing asked.
    for (const b of [open[2], open[3]]) {
      expect(b.getAttribute("aria-disabled")).toBe("true");
      expect(b.title).not.toBe("");
      b.click();
    }
    expect(h.onopen).toHaveBeenCalledTimes(1);
    button("View third-party notices")[0].click();
    expect(h.onopen).toHaveBeenLastCalledWith("notices");
  });

  it("has no notices to show on a build that has none beside it", () => {
    const h = render({ info: { ...INFO, notices: false } });
    const notices = button("View third-party notices")[0];
    expect(notices.getAttribute("aria-disabled")).toBe("true");
    expect(notices.title).toMatch(/installed release/);
    notices.click();
    expect(h.onopen).not.toHaveBeenCalled();
  });

  it("opens the user guide and the release notes in the browser, as links the engine gave", () => {
    const h = render();
    button("User guide ↗")[0].click();
    button("Release notes ↗")[0].click();
    expect(h.onlink.mock.calls).toEqual([[INFO.user_guide_url], [INFO.release_notes_url]]);
  });

  it("waits for the answer, and says why there is none", () => {
    render({ info: null });
    expect(card().querySelector("button")).toBeNull();
    unmount(app!);
    app = null;
    render({ info: null, failure: "the engine is not ready" });
    expect(card().textContent).toContain("the engine is not ready");
  });
});
