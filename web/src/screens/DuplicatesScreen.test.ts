import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AssetSummary } from "../features/asset/model";
import { duplicatesOf, groupId, memberMeta, reviewedLabel, tagsToMerge } from "../features/duplicates/duplicates";
import { ASSETS } from "../fixtures/library";
import DuplicatesScreen from "./DuplicatesScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const asset = (name: string) => ASSETS.find((a) => a.name === name)! as AssetSummary;
const tag = (value: string, namespace = "free") => ({ namespace, value, source: "manual", confidence: null });
const keeper = { ...asset("Rock_Mossy_03"), tags: [tag("moss"), tag("rock")] };
const dupe = { ...asset("Rock_Mossy_L"), tags: [tag("rock"), tag("cliff"), tag("stone", "material")] };
const third = { ...asset("Fern_Cluster_01"), tags: [tag("cliff"), tag("moss")] };
const group = (assets: AssetSummary[] = [keeper, dupe], over: Record<string, unknown> = {}) => ({ kind: "near", key: "p1", reason: "perceptual hash · 96% similar · different packs", keeper_id: keeper.id, cross_pack: true, size_bytes: keeper.size_bytes, assets, ...over });

function render(props: Record<string, unknown> = {}) {
  const handlers = { onkeep: vi.fn(), onmerge: vi.fn(), ontrash: vi.fn(), onretry: vi.fn() };
  app = mount(DuplicatesScreen, { target: document.body, props: { groups: [group()], ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="duplicates"]')!;
const cards = () => [...screen().querySelectorAll<HTMLElement>("article[data-group]")];
const button = (card: HTMLElement, label: string) => [...card.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)!;

describe("DuplicatesScreen", () => {
  it("says nothing is ever decided for the person, and why each group is one", () => {
    render();
    expect(screen().querySelector("h1")?.textContent).toBe("Duplicate Review");
    expect(screen().querySelector(".subtitle")?.textContent).toBe("Near-duplicates found across packs. Nothing is ever auto-deleted — you decide.");
    expect(cards()[0].querySelector(".reason")?.textContent).toBe("perceptual hash · 96% similar · different packs");
    expect(cards()[0].querySelector("h2")?.textContent).toBe("Possible duplicate");
  });

  it("draws the members side by side, the keeper marked in words — and only the keeper", () => {
    render();
    const members = [...cards()[0].querySelectorAll<HTMLElement>("figure")];
    expect(members.map((m) => [m.querySelector(".name")?.textContent, m.querySelector(".ribbon")?.textContent ?? null])).toEqual([
      ["Rock_Mossy_03", "★ keeper"],
      ["Rock_Mossy_L", null],
    ]);
    expect(members[0].querySelector(".meta")?.textContent).toBe(memberMeta(keeper));
    expect(memberMeta(keeper)).toContain("Forest Pack");
  });

  it("a byte-identical group is a Duplicate, not a possible one", () => {
    render({ groups: [group(undefined, { kind: "exact", reason: "byte-identical · different packs" })] });
    expect(cards()[0].querySelector("h2")?.textContent).toBe("Duplicate");
  });

  it("each decision asks for its group, in reading order, each a tab stop", () => {
    const { onkeep, onmerge, ontrash } = render();
    const labels = [...cards()[0].querySelectorAll<HTMLButtonElement>("footer button")].map((b) => [b.textContent?.trim(), b.tabIndex, b.disabled]);
    expect(labels).toEqual([
      ["Keep both", 0, false],
      ["Merge tags", 0, false],
      ["Move duplicate to Trash", 0, false],
    ]);
    button(cards()[0], "Keep both").click();
    button(cards()[0], "Merge tags").click();
    button(cards()[0], "Move duplicate to Trash").click();
    expect([onkeep, onmerge, ontrash].map((f) => f.mock.calls.map(([g]) => (g as { key: string }).key))).toEqual([["p1"], ["p1"], ["p1"]]);
  });

  it("a decision the engine cannot carry out is disabled, with its reason as its tooltip and written under the buttons", () => {
    const { onkeep } = render({ keepBoth: { blocked: "Keep both is not available yet: the app has nowhere to record it." } });
    const keep = button(cards()[0], "Keep both");
    expect([keep.disabled, keep.title]).toEqual([true, "Keep both is not available yet: the app has nowhere to record it."]);
    expect(cards()[0].querySelector(".note")?.textContent).toContain("nowhere to record it");
    keep.click();
    expect(onkeep).not.toHaveBeenCalled();
    // The other two decisions are untouched by it.
    expect([button(cards()[0], "Merge tags").disabled, button(cards()[0], "Move duplicate to Trash").disabled]).toEqual([false, false]);
  });

  it("with nothing blocked no reason line is drawn at all", () => {
    render();
    expect(cards()[0].querySelector(".note")).toBeNull();
  });

  it("a group of three counts its duplicates, and every decision waits while one is under way", () => {
    const three = group([keeper, dupe, third]);
    render({ groups: [three], busy: [groupId(three)] });
    expect(button(cards()[0], "Move 2 duplicates to Trash").disabled).toBe(true);
    expect([button(cards()[0], "Keep both").disabled, button(cards()[0], "Merge tags").disabled]).toEqual([true, true]);
    expect(cards()[0].getAttribute("aria-label")).toBe("Rock_Mossy_03 and 2 duplicates");
  });

  it("says how far the review is once something was decided", () => {
    render({ reviewed: 1 });
    expect(screen().querySelector("[data-duplicates-reviewed]")?.textContent).toBe("1 / 2 groups reviewed");
    unmount(app!);
    render();
    expect(screen().querySelector("[data-duplicates-reviewed]")).toBeNull();
  });

  it("empty, loading and failure are said under the same head", () => {
    render({ groups: [] });
    expect(screen().textContent).toContain("No duplicates left to review.");
    expect(screen().textContent).toContain("Nothing is ever deleted for you.");
    unmount(app!);
    render({ groups: [], loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    expect(screen().textContent).not.toContain("No duplicates left");
    unmount(app!);
    const { onretry } = render({ groups: [], failure: "The library file is busy." });
    expect(screen().textContent).toContain("The duplicates could not be listed");
    expect(screen().textContent).not.toContain("No duplicates left");
    [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Try again")!.click();
    expect(onretry).toHaveBeenCalledTimes(1);
  });
});

describe("what a decision acts on (duplicates.ts)", () => {
  it("Move duplicate to Trash removes every member but the keeper", () => {
    expect(duplicatesOf(group([keeper, dupe, third])).map((a) => a.name)).toEqual(["Rock_Mossy_L", "Fern_Cluster_01"]);
  });

  it("Merge tags is the tags the duplicates have and the keeper lacks — each once, by namespace and value", () => {
    expect(tagsToMerge(group([keeper, dupe, third]))).toEqual([
      { namespace: "free", value: "cliff" },
      { namespace: "material", value: "stone" },
    ]);
    expect(tagsToMerge(group([keeper, { ...dupe, tags: [tag("rock")] }]))).toEqual([]);
    // The same word in another namespace is another tag.
    expect(tagsToMerge(group([keeper, { ...dupe, tags: [tag("moss", "material")] }]))).toEqual([{ namespace: "material", value: "moss" }]);
    expect(tagsToMerge(group([dupe], { keeper_id: 999 }))).toEqual([]);
  });

  it("a group is the same group across reads by its kind and key", () => {
    expect([groupId({ kind: "exact", key: "abc" }), groupId({ kind: "near", key: "abc" })]).toEqual(["exact:abc", "near:abc"]);
    expect([reviewedLabel(0, 1), reviewedLabel(2, 1)]).toEqual(["0 / 1 group reviewed", "2 / 3 groups reviewed"]);
  });
});
