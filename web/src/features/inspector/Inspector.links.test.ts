// Links that leave the app (UI-SPEC §19 "A link that leaves the app"): the inspector never
// navigates the window — it reports the URL, and the app opens it through `open_external`.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ASSETS, PROJECT } from "../../fixtures/library";
import { engineLabel } from "../asset/present";
import Inspector from "./Inspector.svelte";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const beaver = ASSETS.find((a) => a.name === "Beaver_LowPoly")!;
const panel = () => document.querySelector<HTMLElement>('aside[aria-label="Inspector"]')!;
const licence = () => [...panel().querySelectorAll<HTMLElement>(".prov .line")].find((l) => l.textContent?.includes("License"))!;

describe("the inspector's licence", () => {
  it("is a link when the licence says where its terms are: pressing it reports the URL, and nothing navigates", () => {
    const onexternal = vi.fn();
    app = mount(Inspector, { target: document.body, props: { asset: { ...beaver, license: { name: "CC BY 4.0", url: "https://creativecommons.org/licenses/by/4.0/" } }, project: PROJECT, onexternal } });
    flushSync();
    const link = licence().querySelector<HTMLButtonElement>("button")!;
    expect(link.textContent).toBe("CC BY 4.0");
    expect(link.title).toContain("https://creativecommons.org/licenses/by/4.0/");
    expect(panel().querySelector("a")).toBeNull(); // no anchor the window could follow
    link.click();
    expect(onexternal.mock.calls).toEqual([["https://creativecommons.org/licenses/by/4.0/"]]);
  });

  it("is plain text when the licence has no URL", () => {
    app = mount(Inspector, { target: document.body, props: { asset: { ...beaver, license: { name: "Synty EULA" } }, project: PROJECT } });
    flushSync();
    expect(licence().textContent).toContain("Synty EULA");
    expect(licence().querySelector("button")).toBeNull();
  });
});

describe("a project's engine, as the top bar's chip names it", () => {
  it("is the release the editor's version belongs to — and the engine alone when no version was reported", () => {
    expect(engineLabel("unity", "6000.0.23f1")).toBe("Unity 6");
    expect(engineLabel("unity", "6000.2.1f1")).toBe("Unity 6.2");
    expect(engineLabel("unity", "2022.3.10f1")).toBe("Unity 2022");
    expect([engineLabel("unity"), engineLabel("unity", null), engineLabel("unity", ""), engineLabel("unity", "beta")]).toEqual(["Unity", "Unity", "Unity", "Unity"]);
    expect(engineLabel("godot", "4.3")).toBe("Godot 4");
  });
});
