import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ASSETS, nearestTo } from "../../fixtures/library";
import type { AssetSummary } from "../asset/model";
import Inspector from "../inspector/Inspector.svelte";
import BulkBar from "./BulkBar.svelte";
import Compare, { compareWidth } from "./Compare.svelte";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const byName = (name: string) => ASSETS.find((a) => a.name === name)!;
const side = (name: string) => ({ asset: byName(name) as AssetSummary, library: byName(name).library.name });
const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim();

function render(names: string[]) {
  const handlers = { onclose: vi.fn(), onunpick: vi.fn(), onkeep: vi.fn() };
  app = mount(Compare, { target: document.body, props: { picks: names.map(side), ...handlers } });
  flushSync();
  return handlers;
}

const panel = () => document.querySelector<HTMLElement>('aside[aria-label="Compare"]')!;
const buttons = (label: RegExp) => [...panel().querySelectorAll<HTMLButtonElement>("button")].filter((b) => label.test(b.getAttribute("aria-label") || b.textContent || ""));

describe("Compare", () => {
  it("puts two picks side by side: one table, gold where they differ, Keep left / Keep right", () => {
    render(["Rock_Mossy_03", "Rock_Mossy_L"]);
    expect(text(panel().querySelector("h2"))).toBe("COMPARE");
    expect(text(panel().querySelector(".count"))).toMatch(/^2 picked · \d+ rows differ$/);
    const rows = [...panel().querySelectorAll('[role="row"]')].map((r) => [text(r.querySelector('[role="rowheader"]')), r.classList.contains("differ")]);
    expect(rows).toContainEqual(["Format", true]);
    expect(rows).toContainEqual(["Materials", false]);
    expect(rows).toContainEqual(["Library", true]);
    expect(buttons(/^\s*Keep/).map(text)).toEqual(["Keep left", "Keep right"]);
    expect(text(panel())).toContain("Keep removes the other one from the library");
  });

  it("is a column per pick up to four, `—` where a pick has no such row, and Keep this", () => {
    render(["Beaver_LowPoly", "Rock_Mossy_03", "Rock_Mossy_L", "rock_pickup_01"]);
    const tris = [...panel().querySelectorAll('[role="row"]')].find((r) => text(r.querySelector('[role="rowheader"]')) === "Tris")!;
    expect([...tris.querySelectorAll('[role="cell"]')].map(text)).toEqual(["1,248", "640", "655", "—"]);
    expect(buttons(/^\s*Keep/).map(text)).toEqual(["Keep this", "Keep this", "Keep this", "Keep this"]);
    expect(text(panel())).toContain("Keep removes the other 3");
    expect([compareWidth(2), compareWidth(3), compareWidth(4)]).toEqual([460, 580, 700]);
  });

  it("asks: ✕ clears the picks, a pick's ✕ takes it out, Keep keeps that pick", () => {
    const { onclose, onunpick, onkeep } = render(["Rock_Mossy_03", "Rock_Mossy_L"]);
    buttons(/Clear the picks/)[0].click();
    buttons(/Take Rock_Mossy_L out/)[0].click();
    buttons(/Keep right/)[0].click();
    expect(onclose).toHaveBeenCalled();
    expect(onunpick).toHaveBeenCalledWith(byName("Rock_Mossy_L").id);
    expect(onkeep).toHaveBeenCalledWith(byName("Rock_Mossy_L").id);
  });
});

describe("the bulk bar's ⇔ Compare N", () => {
  it("is offered only when asked to be, and says how many", () => {
    const oncompare = vi.fn();
    const targets = ASSETS.slice(0, 3) as AssetSummary[];
    app = mount(BulkBar, { target: document.body, props: { targets, project: null, compare: 3, oncompare } });
    flushSync();
    const offer = document.querySelector<HTMLButtonElement>("[data-bulk-compare]")!;
    expect(text(offer)).toBe("⇔ Compare 3");
    offer.click();
    expect(oncompare).toHaveBeenCalled();
    unmount(app);
    app = mount(BulkBar, { target: document.body, props: { targets, project: null } });
    flushSync();
    expect(document.querySelector("[data-bulk-compare]")).toBeNull();
  });
});

describe("the inspector's SIMILAR IN YOUR HOARD", () => {
  it("ranks by look with each match %, opens a neighbour, and offers Find similar", () => {
    const onopenasset = vi.fn();
    const onfindsimilar = vi.fn();
    const beaver = byName("Beaver_LowPoly");
    app = mount(Inspector, { target: document.body, props: { asset: beaver, project: null, similar: nearestTo(beaver.id), onopenasset, onfindsimilar } });
    flushSync();
    const section = document.querySelector<HTMLElement>('section[aria-label="Similar in your hoard"]')!;
    expect(text(section)).toContain("by look");
    const rows = [...section.querySelectorAll<HTMLButtonElement>("[data-similar]")];
    expect(rows.map((r) => [text(r.querySelector(".name")), text(r.querySelector(".match"))])).toEqual([
      ["Cart_Wooden", "91%"],
      ["bark_oak_albedo", "81%"],
      ["ui_frame_gold", "78%"],
    ]);
    rows[0].click();
    expect(onopenasset).toHaveBeenCalledWith(byName("Cart_Wooden").id);
    [...section.querySelectorAll("button")].find((b) => text(b) === "⌕ Find similar →")!.click();
    expect(onfindsimilar).toHaveBeenCalled();
  });

  it("says an Unidentified asset is not encoded yet", () => {
    const unknown = byName("SM_Asset_0117");
    app = mount(Inspector, { target: document.body, props: { asset: unknown, project: null, similar: nearestTo(unknown.id) } });
    flushSync();
    const section = document.querySelector<HTMLElement>('section[aria-label="Similar in your hoard"]')!;
    expect(text(section)).toContain("Not encoded yet — similar assets appear once it is appraised.");
    expect(section.querySelectorAll("[data-similar]")).toHaveLength(0);
  });

  it("says an encoded asset with nothing near it has nothing close, and still offers Find similar", () => {
    const apart = byName("ambience_cave_loop");
    const onfindsimilar = vi.fn();
    app = mount(Inspector, { target: document.body, props: { asset: apart, project: null, similar: nearestTo(apart.id), onfindsimilar } });
    flushSync();
    const section = document.querySelector<HTMLElement>('section[aria-label="Similar in your hoard"]')!;
    expect(section.getAttribute("data-similar-section")).toBe("none");
    expect(text(section)).toContain("Nothing close in your hoard.");
    expect(text(section)).not.toContain("by look");
    [...section.querySelectorAll("button")].find((b) => text(b) === "⌕ Find similar →")!.click();
    expect(onfindsimilar).toHaveBeenCalled();
  });
});
