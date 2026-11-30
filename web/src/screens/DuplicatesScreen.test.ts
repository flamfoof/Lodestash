import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AssetSummary } from "../features/asset/model";
import { groupId, tagsToMerge } from "../features/duplicates/duplicates";
import { decided, mergeQueue, moveCursor, nextOpen, outcomeOf, undecided } from "../features/duplicates/queue";
import { ASSETS, COPIES } from "../fixtures/library";
import DuplicatesScreen from "./DuplicatesScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const asset = (name: string) => [...ASSETS, ...COPIES].find((a) => a.name === name)! as AssetSummary;
const tag = (value: string, namespace = "free") => ({ namespace, value, source: "manual", confidence: null });
const keeper = { ...asset("Rock_Mossy_03"), tags: [tag("moss"), tag("rock")] };
const dupe = { ...asset("Rock_Mossy_L"), tags: [tag("rock"), tag("cliff"), tag("stone", "material")] };
const grass = asset("grass_tile_02");
const copies = [asset("Grass_Ground_D"), asset("grass_tile_02_old")];
const group = (assets: AssetSummary[], key: string, over: Record<string, unknown> = {}) => ({
  kind: "near",
  key,
  reason: "perceptual hash · 96% similar · different packs",
  similarity: 96,
  keeper_id: assets[0].id,
  cross_pack: true,
  size_bytes: assets[0].size_bytes,
  dismissed: false,
  assets,
  ...over,
});
const pair = group([keeper, dupe], "p1");
const three = group([grass, ...copies], "p3", { kind: "exact", reason: "byte-identical · 3 packs", similarity: null });

function render(props: Record<string, unknown> = {}) {
  const handlers = { onactive: vi.fn(), onside: vi.fn(), onkeep: vi.fn(), onmerge: vi.fn(), ontrash: vi.fn(), onretry: vi.fn() };
  const rows = mergeQueue([], [pair, three]);
  app = mount(DuplicatesScreen, { target: document.body, props: { rows, active: rows[0].id, libraries: { [keeper.id]: "Synty", [dupe.id]: "Humble" }, ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="duplicates"]')!;
const options = () => [...screen().querySelectorAll<HTMLElement>('[role="option"]')];
const button = (label: string) => [...screen().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)!;

describe("DuplicatesScreen", () => {
  it("is a queue: the head counts what is decided, a row per group, the pane on the cursor's", () => {
    render();
    expect(screen().querySelector("h1")?.textContent).toBe("Duplicate Review");
    expect(screen().querySelector('[role="progressbar"]')?.getAttribute("aria-label")).toBe("0 / 2 groups reviewed");
    expect(options().map((o) => [o.textContent?.replace(/\s+/g, " ").trim(), o.getAttribute("aria-selected"), o.tabIndex])).toEqual([
      ["Rock_Mossy_03 near-identical · 96% ×2", "true", 0],
      ["grass_tile_02 byte-identical ×3", "false", -1],
    ]);
    expect(screen().querySelector("[data-review]")?.getAttribute("data-review")).toBe(groupId(pair));
    expect(screen().textContent).toContain("Possible duplicate");
  });

  it("says how alike a near group is as the engine measured it — and no figure where it gave none", () => {
    render();
    expect(screen().querySelector('[data-anchor="duplicates.group.reason"]')?.textContent).toContain("perceptual hash · 96% similar");
    unmount(app!);
    const unmeasured = group([keeper, dupe], "p2", { similarity: null, reason: "perceptual hash · different packs" });
    const rows = mergeQueue([], [unmeasured]);
    render({ rows, active: rows[0].id });
    expect(options()[0].textContent?.replace(/\s+/g, " ").trim()).toBe("Rock_Mossy_03 near-identical ×2");
  });

  it("puts the keeper, marked in words, against one member, over a table gold where they differ", () => {
    render();
    const sides = [...screen().querySelectorAll<HTMLElement>("figure")];
    expect(sides.map((s) => [s.querySelector(".cut")?.textContent, s.querySelector(".ribbon")?.textContent ?? null, s.querySelector(".meta")?.textContent])).toEqual([
      ["Rock_Mossy_03", "★ keeper", "Synty · Forest Pack"],
      ["Rock_Mossy_L", null, "Humble · Mega Fantasy Pack"],
    ]);
    const rows = [...screen().querySelectorAll<HTMLElement>('[role="row"]')].map((r) => [r.querySelector('[role="rowheader"]')?.textContent, r.classList.contains("differ")]);
    expect(rows).toContainEqual(["Format", true]);
    expect(rows).toContainEqual(["Materials", false]);
    expect(rows.map((r) => r[0]).slice(-4)).toEqual(["Library", "Pack", "Status", "Tags"]);
    expect(screen().textContent).toMatch(/\d rows differ — gold\. Rows that agree stay dim\./);
  });

  it("steps a larger group's members one at a time against its keeper — ‹ 2 of 3 ›", () => {
    const rows = mergeQueue([], [pair, three]);
    const { onside } = render({ rows, active: rows[1].id });
    expect(screen().querySelector('[role="group"] .label')?.textContent).toBe("2 of 3");
    expect(screen().textContent).toContain("Duplicate");
    button("›").click();
    expect(onside).toHaveBeenCalledWith(copies[1].id);
  });

  it("each decision is about the member shown", () => {
    const { onkeep, onmerge, ontrash } = render();
    button("Keep both").click();
    button("Merge tags").click();
    button("Remove duplicate").click();
    for (const fn of [onkeep, onmerge, ontrash]) expect(fn).toHaveBeenCalledWith(expect.objectContaining({ key: "p1" }), expect.objectContaining({ id: dupe.id }));
  });

  it("is one tab stop: ↑ ↓ move the cursor, wrapping", () => {
    const { onactive } = render();
    const list = screen().querySelector<HTMLElement>('[role="listbox"]')!;
    list.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    expect(onactive).toHaveBeenLastCalledWith(groupId(three));
    list.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }));
    expect(onactive).toHaveBeenLastCalledWith(groupId(three));
  });

  it("keeps a decided row, dimmed with its outcome, and says when every group is decided", () => {
    let rows = decided(mergeQueue([], [pair, three]), groupId(pair), dupe.id, "kept");
    rows = mergeQueue(rows, [three]);
    render({ rows, active: rows[1].id });
    expect(options()[0].classList.contains("decided")).toBe(true);
    expect(options()[0].textContent).toContain("✓ kept both");
    expect(screen().querySelector('[role="progressbar"]')?.getAttribute("aria-label")).toBe("1 / 2 groups reviewed");
    unmount(app!);
    rows = mergeQueue(decided(decided(rows, groupId(three), copies[0].id, "kept"), groupId(three), copies[1].id, "removed"), []);
    app = mount(DuplicatesScreen, { target: document.body, props: { rows, active: rows[1].id } });
    flushSync();
    expect(options().map((o) => o.querySelector(".end")?.textContent)).toEqual(["✓ kept both", "✓ removed 1"]);
    expect(screen().textContent).toContain("No duplicates left to review.");
  });
});

describe("the queue", () => {
  it("keeps its rows in place, takes each group as listed now, and drops one that left undecided", () => {
    const rows = mergeQueue([], [pair, three]);
    const smaller = { ...three, assets: [grass, copies[1]] };
    expect(mergeQueue(rows, [smaller]).map((r) => [r.id, r.group.assets.length, r.outcome])).toEqual([[groupId(three), 2, null]]);
    const kept = decided(rows, groupId(pair), dupe.id, "kept");
    expect(mergeQueue(kept, [three]).map((r) => r.outcome)).toEqual(["✓ kept both", null]);
    // Undone: the group is listed again, and open.
    expect(mergeQueue(undecided(mergeQueue(kept, [three]), groupId(pair), dupe.id), [pair, three]).map((r) => r.outcome)).toEqual([null, null]);
  });

  it("names an outcome by what was decided", () => {
    expect(outcomeOf({ kept: [1], removed: [] })).toBe("✓ kept both");
    expect(outcomeOf({ kept: [1, 2], removed: [] })).toBe("✓ kept all");
    expect(outcomeOf({ kept: [1], removed: [2] })).toBe("✓ removed 1");
  });

  it("moves the cursor to the next open group, wrapping; Home and End to the ends", () => {
    const rows = mergeQueue(decided(mergeQueue([], [pair, three]), groupId(three), copies[0].id, "kept"), [pair]);
    expect(nextOpen(rows, groupId(three))).toBe(groupId(pair));
    expect(nextOpen(mergeQueue(rows, []), groupId(pair))).toBe(null);
    expect(moveCursor(rows, groupId(pair), "End")).toBe(groupId(three));
    expect(moveCursor(rows, groupId(three), "Home")).toBe(groupId(pair));
  });

  it("merges the shown member's tags the keeper lacks", () => {
    expect(tagsToMerge({ keeper_id: keeper.id, assets: [keeper, dupe] })).toEqual([
      { namespace: "free", value: "cliff" },
      { namespace: "material", value: "stone" },
    ]);
  });
});
