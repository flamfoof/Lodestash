import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import { bindAssetKeys, type AssetIntent } from "../features/asset/actions";
import type { AssetSummary } from "../features/asset/model";
import DeleteDialog from "../features/trash/DeleteDialog.svelte";
import { deletedToast, deleteMessage, deleteReport, deleteTitle, NO_PATH, trashMeta } from "../features/trash/trash";
import { ASSETS, LIBRARIES, PROJECT } from "../fixtures/library";
import TrashScreen from "./TrashScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let root: HTMLElement;

beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
  root = document.createElement("div");
  document.body.appendChild(root);
  setAppRoot(root);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach();
  setAppRoot(null);
  resetOverlays();
  document.body.innerHTML = "";
});

const byName = (name: string) => ASSETS.find((a) => a.name === name)! as AssetSummary;
const rock = { ...byName("Rock_Mossy_L"), trashed: true };
const beaver = { ...byName("Beaver_LowPoly"), trashed: true, delete_blocked: "this asset lives inside a package and has no file of its own — Remove it instead" };
const libraries = Object.fromEntries(LIBRARIES.map((l) => [l.id, l.name]));

function render(props: Record<string, unknown> = {}) {
  const handlers = { onrestore: vi.fn(), ondelete: vi.fn(), onretry: vi.fn(), onpage: vi.fn(), onperpage: vi.fn() };
  app = mount(TrashScreen, { target: root, props: { assets: [rock, beaver], libraries, ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="trash"]')!;
const rows = () => [...screen().querySelectorAll<HTMLElement>("li[data-id]")];
const buttons = (row: HTMLElement) => [...row.querySelectorAll<HTMLButtonElement>("button")];

describe("TrashScreen", () => {
  it("says what the Trash is: removed, files kept, and where a deleted file goes (ADR-0027)", () => {
    render();
    expect(screen().querySelector("h1")?.textContent).toBe("Trash");
    expect(screen().querySelector(".subtitle")?.textContent).toBe("Removed from the library — files stay on disk. Restore any time, or delete the file to the Recycle Bin.");
  });

  it("a row is the type, the name, and library · pack · stats", () => {
    render();
    const [first] = rows();
    expect(first.querySelector('[role="img"]')?.getAttribute("aria-label")).toBe("Model");
    expect(first.querySelector(".name")?.textContent).toBe("Rock_Mossy_L");
    expect(first.querySelector(".meta")?.textContent).toBe("Humble · Mega Fantasy Pack · 655 tris · 1.9 MB");
    // Each part only when it is known.
    expect(trashMeta({ ...rock, package: null }, undefined)).toBe("655 tris · 1.9 MB");
  });

  it("Restore and Delete file… name their asset and ask for it — in that order, each a tab stop", () => {
    const { onrestore, ondelete } = render();
    const [restore, del] = buttons(rows()[0]);
    expect([restore.getAttribute("aria-label"), del.getAttribute("aria-label")]).toEqual(["Restore Rock_Mossy_L", "Delete file… Rock_Mossy_L"]);
    expect([restore.tabIndex, del.tabIndex]).toEqual([0, 0]);
    restore.click();
    del.click();
    expect(onrestore.mock.calls.map(([a]) => (a as AssetSummary).id)).toEqual([rock.id]);
    expect(ondelete.mock.calls.map(([a]) => (a as AssetSummary).id)).toEqual([rock.id]);
  });

  it("an asset with no file of its own has no Delete button: the row says why, in words, with the engine's sentence as its tooltip", () => {
    render();
    const blocked = rows()[1];
    expect(buttons(blocked).map((b) => b.textContent?.trim())).toEqual(["↩ Restore"]);
    const note = blocked.querySelector<HTMLElement>("[data-delete-blocked]")!;
    expect(note.textContent).toContain("no file of its own");
    expect(note.title).toBe(beaver.delete_blocked);
  });

  it("buttons wait while their asset's Restore or Delete is under way", () => {
    render({ busy: [rock.id] });
    expect(buttons(rows()[0]).map((b) => b.disabled)).toEqual([true, true]);
    expect(buttons(rows()[1]).map((b) => b.disabled)).toEqual([false]);
  });

  it("empty, loading and failure are states of the same pane, under the same head", () => {
    render({ assets: [] });
    expect(screen().textContent).toContain("Trash is empty.");
    expect(rows()).toEqual([]);
    unmount(app!);
    render({ assets: [], loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    expect(screen().querySelector('[role="status"]')?.getAttribute("aria-label")).toBe("Loading the Trash");
    expect(screen().textContent).not.toContain("Trash is empty.");
    unmount(app!);
    const { onretry } = render({ assets: [], failure: "The library file is busy." });
    expect(screen().textContent).toContain("The Trash could not be listed");
    expect(screen().textContent).toContain("The library file is busy.");
    expect(screen().textContent).not.toContain("Trash is empty.");
    buttons(screen()).find((b) => b.textContent?.trim() === "Try again")!.click();
    expect(onretry).toHaveBeenCalledTimes(1);
    expect(screen().querySelector("h1")?.textContent).toBe("Trash");
  });

  it("pages only when there is more than one page", () => {
    render({ pager: { page: 1, pages: 1, perPage: 50, busy: false } });
    expect(screen().querySelector("[data-pager-page]")).toBeNull();
    unmount(app!);
    const { onpage } = render({ pager: { page: 1, pages: 3, perPage: 1, busy: false } });
    expect(screen().querySelector("[data-pager-page]")?.textContent?.trim()).toBe("Page 1 / 3");
    screen().querySelector<HTMLButtonElement>("[data-pager-next]")!.click();
    expect(onpage).toHaveBeenLastCalledWith(1);
  });
});

describe("the danger modal (DeleteDialog)", () => {
  function open(props: Record<string, unknown> = {}) {
    const onconfirm = vi.fn();
    const oncancel = vi.fn();
    app = mount(DeleteDialog, { target: root, props: { open: true, names: ["Rock_Mossy_L"], paths: ["D:\\Libraries\\Humble\\Rock_Mossy_L.obj"], onconfirm, oncancel, ...props } });
    flushSync();
    return { onconfirm, oncancel };
  }
  const dialog = () => document.querySelector<HTMLElement>("[data-delete-dialog]");
  const btn = (label: string) => [...dialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)!;

  it("names the count, says the file goes to the Recycle Bin and how it comes back — and Cancel has focus", () => {
    open();
    expect(dialog()!.textContent).toContain("Delete 1 file?");
    expect(dialog()!.textContent).toContain("Rock_Mossy_L's file goes to the Recycle Bin");
    expect(dialog()!.textContent).toContain("restore it from the Recycle Bin");
    expect(document.activeElement).toBe(btn("Cancel"));
    expect([deleteTitle(3), deleteMessage(["a", "b", "c"]).startsWith("3 files go to the Recycle Bin")]).toEqual(["Delete 3 files?", true]);
  });

  it("shows the paths on demand — the ones it will confirm", () => {
    open();
    expect(dialog()!.querySelector("[data-delete-paths]")).toBeNull();
    btn("Show paths").click();
    flushSync();
    expect(dialog()!.querySelector("[data-delete-paths]")?.textContent).toContain("D:\\Libraries\\Humble\\Rock_Mossy_L.obj");
    expect(btn("Hide paths").getAttribute("aria-expanded")).toBe("true");
  });

  it("Delete is not offered until the paths are in, nor when they could not be read", () => {
    open({ paths: undefined });
    expect(btn("Delete file").disabled).toBe(true);
    expect(dialog()!.querySelector('[role="status"]')).not.toBeNull();
    unmount(app!);
    open({ paths: undefined, failure: "The app did not answer." });
    expect(btn("Delete file").disabled).toBe(true);
    expect(dialog()!.textContent).toContain("nothing can be deleted: The app did not answer.");
  });

  it("confirming asks once; while it runs nothing can be pressed twice", () => {
    const { onconfirm } = open();
    btn("Delete file").click();
    expect(onconfirm).toHaveBeenCalledTimes(1);
    unmount(app!);
    open({ busy: true });
    expect([btn("Deleting…").disabled, btn("Cancel").disabled]).toEqual([true, true]);
  });

  it("Cancel and Escape close it without deleting", () => {
    const { onconfirm, oncancel } = open();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();
    expect(dialog()).toBeNull();
    expect([onconfirm.mock.calls.length, oncancel.mock.calls.length]).toEqual([0, 1]);
  });

  it("files that did not go are listed with their reasons until it is closed", () => {
    open({ result: ["Rock_Mossy_L — not deleted: this volume has no recycle bin"] });
    expect(dialog()!.textContent).toContain("Some files were not deleted");
    expect(dialog()!.querySelector("[data-delete-kept]")?.textContent).toContain("this volume has no recycle bin");
    expect(btn("Close")).toBeDefined();
    expect([...dialog()!.querySelectorAll("button")].some((b) => /^Delete/.test(b.textContent?.trim() ?? ""))).toBe(false);
  });
});

describe("what a Delete reports (trash.ts)", () => {
  const nameOf = (id: number) => ({ 1: "a.png", 2: "b.fbx", 3: "c.wav", 4: "d.obj" })[id] ?? `asset ${id}`;

  it("each outcome is said: deleted is counted, refused and failed carry the engine's reason", () => {
    const report = deleteReport(
      [
        { asset_id: 1, result: "deleted" },
        { asset_id: 2, result: "refused", reason: "this volume has no recycle bin" },
        { asset_id: 3, result: "failed", reason: "the file is in use" },
      ],
      nameOf,
      [{ id: 4, reason: NO_PATH }],
    );
    expect(report.deleted).toBe(1);
    expect(report.kept).toEqual([
      "b.fbx — not deleted: this volume has no recycle bin",
      "c.wav — could not be deleted: the file is in use",
      `d.obj — not deleted: ${NO_PATH}`,
    ]);
  });

  it("a result with no reason says so rather than nothing; the toast names one file or counts several", () => {
    expect(deleteReport([{ asset_id: 2, result: "refused", reason: null }], nameOf).kept).toEqual(["b.fbx — not deleted: no reason was given"]);
    expect([deletedToast(1, "a.png"), deletedToast(3)]).toEqual(["a.png's file is in the Recycle Bin", "3 files moved to the Recycle Bin"]);
  });
});

describe("the keys (UI-SPEC §0.4, ADR-0027)", () => {
  it("Delete is Remove, on the lead alone; Shift+Delete is Delete file…, on the selection", () => {
    const seen: AssetIntent[] = [];
    const lead = byName("Rock_Mossy_L");
    const picks = [byName("Beaver_LowPoly"), byName("Cart_Wooden")];
    const off = bindAssetKeys(keymap, { lead: () => lead, selection: () => picks, project: () => PROJECT }, (i) => seen.push(i));
    const press = (init: KeyboardEventInit) => window.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
    press({ key: "Delete" });
    press({ key: "Delete", shiftKey: true });
    expect(seen.map((i) => [i.action, i.ids])).toEqual([
      ["trash", [lead.id]],
      ["delete", picks.map((a) => a.id)],
    ]);
    // An open overlay's blocking scope stops both.
    const scope = keymap.push("dialog");
    press({ key: "Delete", shiftKey: true });
    expect(seen).toHaveLength(2);
    scope.pop();
    off();
  });
});
