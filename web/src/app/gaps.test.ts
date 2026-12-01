import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { blockActions, intentFor, menuFor, whyNot } from "../features/asset/actions";
import type { AssetSummary } from "../features/asset/model";
import Pager from "../features/library/Pager.svelte";
import { ASSETS, PROJECT } from "../fixtures/library";
import EngineScreen from "./EngineScreen.svelte";
import { ACTION_GAPS } from "./gaps";
import type { EngineView } from "./services.svelte";

let app: ReturnType<typeof mount> | null = null;

afterEach(() => {
  blockActions({});
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const [beaver, rock] = ASSETS as AssetSummary[];
const ctx = (targets: AssetSummary[]) => ({ targets, project: PROJECT });

describe("what the app cannot carry out yet (app/gaps.ts)", () => {
  it("nothing is blocked until the app says so — the specimens stand in for every action", () => {
    expect(whyNot("import", ctx([beaver]))).toBeUndefined();
    expect(intentFor("import", ctx([beaver]))).not.toBeNull();
  });

  it("a blocked action is unavailable, with its reason, wherever actions.ts is asked", () => {
    blockActions({ collect: () => "Not built in this test" });
    const why = whyNot("collect", ctx([beaver]));
    expect(why).toBe("Not built in this test");
    expect(intentFor("collect", ctx([beaver]))).toBeNull();
    const entry = menuFor(ctx([beaver])).find((e) => "id" in e && e.id === "collect") as { disabled?: boolean; hint?: string };
    expect([entry.disabled, entry.hint]).toEqual([true, why]);
  });

  it("nothing is blocked in the app any more: the collection picker, the tag editor and Find similar are built", () => {
    expect(ACTION_GAPS).toEqual({});
    blockActions(ACTION_GAPS);
    expect(intentFor("collect", ctx([beaver, rock]))).toMatchObject({ action: "collect", ids: [beaver.id, rock.id] });
    expect(intentFor("edit-tags", ctx([beaver]))).toMatchObject({ action: "edit-tags", ids: [beaver.id] });
    expect(intentFor("find-similar", ctx([beaver]))).toMatchObject({ action: "find-similar", ids: [beaver.id] });
    // Import is offered: its answer is typed (ImportAnswer), so the window can say what it did.
    expect(whyNot("import", ctx([beaver]))).toBeUndefined();
  });

  it("staging works both ways: a staged set is offered Unstage, a mixed one stages the rest", () => {
    blockActions(ACTION_GAPS);
    const staged = { ...beaver, staged: true };
    expect(intentFor("stage", ctx([beaver, rock]))).toMatchObject({ action: "stage", on: true });
    expect(intentFor("stage", ctx([staged, rock]))).toMatchObject({ action: "stage", on: true });
    expect(whyNot("stage", ctx([staged]))).toBeUndefined();
    expect(intentFor("stage", ctx([staged]))).toMatchObject({ action: "stage", on: false, ids: [staged.id] });
  });

  it("what runs as a job is offered now that the jobs tray shows it: identify and export", () => {
    blockActions(ACTION_GAPS);
    expect(intentFor("identify", ctx([beaver]))).toMatchObject({ action: "identify", ids: [beaver.id] });
    expect(intentFor("export", ctx([beaver, rock]))).toMatchObject({ action: "export", ids: [beaver.id, rock.id] });
  });

  it("what the engine can do stays offered", () => {
    blockActions(ACTION_GAPS);
    for (const id of ["favorite", "trash", "quick-look", "reveal", "open-default", "copy-name", "copy-path"] as const) {
      expect(whyNot(id, ctx([beaver])), id).toBeUndefined();
    }
    expect(intentFor("tag-add", ctx([beaver]), { tag: "hero-prop" })).toMatchObject({ action: "tag-add", tag: "hero-prop" });
  });
});

describe("Pager", () => {
  function render(props: { page: number; pages: number; perPage: number; busy?: boolean }) {
    const onstep = vi.fn();
    const onperpage = vi.fn();
    app = mount(Pager, { target: document.body, props: { ...props, onstep, onperpage } });
    flushSync();
    return { onstep, onperpage };
  }
  const el = <T extends HTMLElement>(mark: string) => document.querySelector<T>(`[data-pager-${mark}]`)!;

  it("says where it is, steps both ways, and stops at the ends", () => {
    const { onstep } = render({ page: 2, pages: 3, perPage: 8 });
    expect(el("page").textContent?.trim()).toBe("Page 2 / 3");
    el("prev").click();
    el("next").click();
    expect(onstep.mock.calls).toEqual([[-1], [1]]);
    unmount(app!);
    render({ page: 1, pages: 1, perPage: 50 });
    expect([el<HTMLButtonElement>("prev").disabled, el<HTMLButtonElement>("next").disabled]).toEqual([true, true]);
  });

  it("waits for the page it asked for: both steps are disabled while it is on its way", () => {
    render({ page: 2, pages: 3, perPage: 8, busy: true });
    expect([el<HTMLButtonElement>("prev").disabled, el<HTMLButtonElement>("next").disabled]).toEqual([true, true]);
  });

  it("offers 50 / 75 / 100 and Custom…, and shows a custom size in effect as a choice", () => {
    const { onperpage } = render({ page: 1, pages: 3, perPage: 8 });
    const select = el<HTMLSelectElement>("size");
    expect([...select.options].map((o) => o.textContent)).toEqual(["50 per page", "75 per page", "100 per page", "8 per page", "Custom…"]);
    expect(select.value).toBe("8");
    select.value = "75";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    expect(onperpage).toHaveBeenLastCalledWith(75);
  });

  it("Custom… opens a field; a number is clamped to what the engine pages by, and nonsense changes nothing", () => {
    const { onperpage } = render({ page: 1, pages: 1, perPage: 50 });
    const choose = (value: string) => {
      const select = el<HTMLSelectElement>("size");
      select.value = value;
      select.dispatchEvent(new Event("change", { bubbles: true }));
      flushSync();
    };
    const commit = (typed: string) => {
      const field = el<HTMLInputElement>("custom");
      field.value = typed;
      field.dispatchEvent(new Event("change", { bubbles: true }));
      flushSync();
    };
    choose("custom");
    commit("8");
    expect(onperpage).toHaveBeenLastCalledWith(8);
    expect(el("custom")).toBeNull();
    choose("custom");
    commit("100000");
    expect(onperpage).toHaveBeenLastCalledWith(500);
    choose("custom");
    commit("");
    expect(onperpage).toHaveBeenCalledTimes(2);
  });
});

describe("EngineScreen", () => {
  function render(view: Exclude<EngineView, { kind: "ready" }>) {
    const onretry = vi.fn();
    app = mount(EngineScreen, { target: document.body, props: { view, onretry } });
    flushSync();
    return onretry;
  }
  const screen = () => document.querySelector<HTMLElement>("[data-engine]")!;

  it("a wait says what is happening and offers nothing to press", () => {
    render({ kind: "migrating", from: 31, to: 33 });
    expect(screen().dataset.engine).toBe("migrating");
    expect(screen().getAttribute("aria-busy")).toBe("true");
    expect(screen().textContent).toContain("from version 31 to 33");
    expect(screen().querySelector("button")).toBeNull();
    expect(screen().querySelector('[role="status"]')).not.toBeNull();
  });

  it("a failure carries the engine's code and sentence, and Try again", () => {
    const onretry = render({ kind: "failed", code: "catalog_locked", message: "Another Lodestash has this library open." });
    expect(screen().textContent).toContain("Another Lodestash has this library open. (catalog_locked)");
    screen().querySelector("button")!.click();
    expect(onretry).toHaveBeenCalledTimes(1);
  });

  it("a damaged catalog offers its newest good backup, and restores it only once confirmed (ADR-0041)", async () => {
    const onrestore = vi.fn(async () => null);
    const backup = { file: "catalog.db.daily-20261201-093000.bak", kind: "daily", taken_at: new Date(2026, 11, 1, 9, 30).getTime() / 1000 };
    app = mount(EngineScreen, { target: document.body, props: { view: { kind: "failed", code: "catalog_damaged", message: "", backup }, onrestore } });
    flushSync();
    expect(screen().textContent).toContain("Your library’s catalog is damaged");
    expect(screen().textContent).toContain("from 1 Dec 2026, 09:30 — catalog.db.daily-20261201-093000.bak");
    expect(screen().textContent).not.toContain("Try again");
    document.querySelector<HTMLElement>('[data-anchor="engine.restore"]')!.click();
    flushSync();
    expect(onrestore).not.toHaveBeenCalled();
    expect(document.querySelector('[data-anchor="confirm.title"]')!.textContent).toContain("Restore the backup from 1 Dec 2026?");
    document.querySelector<HTMLElement>('[data-anchor="confirm.yes"]')!.click();
    flushSync();
    await Promise.resolve();
    expect(onrestore).toHaveBeenCalledWith("catalog.db.daily-20261201-093000.bak");
  });

  it("a damaged catalog with no good backup says so and offers nothing", () => {
    render({ kind: "failed", code: "catalog_damaged", message: "", backup: null });
    expect(screen().textContent).toContain("there is no good backup beside it");
    expect(screen().querySelector("button")).toBeNull();
  });

  it("unreachable and signed-out are told apart", () => {
    render({ kind: "unreachable", message: "The app did not answer." });
    expect(screen().textContent).toContain("not answering");
    unmount(app!);
    render({ kind: "signed-out" });
    expect(screen().dataset.engine).toBe("signed-out");
    expect(screen().textContent).toContain("signed out");
  });
});
