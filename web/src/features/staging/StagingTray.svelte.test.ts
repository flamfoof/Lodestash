// Runes are allowed here (the file name carries .svelte): the test is the owner of the data, as the
// app's mutation layer will be — it carries out each intent and hands the tray what is staged.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keymap } from "../../app/keymap.svelte";
import { pushModal, resetOverlays, setAppRoot } from "../../app/overlay";
import { ASSETS, PROJECT } from "../../fixtures/library";
import { intentFor, whyNot, type AssetIntent } from "../asset/actions";
import type { AssetSummary, ProjectRef } from "../asset/model";
import StagingTray from "./StagingTray.svelte";
import { runLines, type ConflictChoice, type TrayRun } from "./staging";

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let root: HTMLElement;

beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
  root = document.createElement("div");
  root.id = "app";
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

/** Mount the tray under an owner that keeps the assets and carries out every intent. */
function render({ staged = [] as number[], project = PROJECT as ProjectRef | null, open = false, tab = true, run = null as TrayRun | null } = {}) {
  const intents: AssetIntent[] = [];
  const choices: ConflictChoice[] = [];
  const ondest = vi.fn();
  const owner = $state({
    assets: ASSETS.map((a) => ({ ...a, staged: staged.includes(a.id) })) as AssetSummary[],
  });
  const carryOut = (intent: AssetIntent) => {
    intents.push(intent);
    if (intent.action === "stage") {
      owner.assets = owner.assets.map((a) => (intent.ids.includes(a.id) ? { ...a, staged: intent.on ?? !a.staged } : a));
    }
  };
  const props = $state({
    get items() {
      return owner.assets.filter((a) => a.staged);
    },
    project,
    open,
    tab,
    run,
    onchoose: (choice: ConflictChoice) => {
      choices.push(choice);
    },
    onintent: carryOut,
    ondest,
    // The owner keeps whether the empty tray is open, as it keeps everything else.
    onopen: (next: boolean) => {
      props.open = next;
    },
  });
  app = mount(StagingTray, { target: root, props });
  flushSync();
  /** Ask for an asset's stage toggle the way a card, row or menu does: through actions.ts. */
  const stage = (id: number) => {
    const target = owner.assets.find((a) => a.id === id)!;
    carryOut(intentFor("stage", { targets: [target], project })!);
    flushSync();
  };
  return { intents, ondest, stage, owner, props, choices };
}

const dockTab = () => document.querySelector<HTMLButtonElement>('[data-anchor="staging.tab"]');
/** Let the tray's focus hand-over (it waits for the swap to be drawn) finish. */
async function settled() {
  await tick();
  flushSync();
}

const tray = () => document.querySelector<HTMLElement>('aside[aria-labelledby]');
const count = () => tray()!.querySelector('[data-anchor="staging.count"]')!.textContent;
const tiles = () => [...tray()!.querySelectorAll("li")].map((li) => li.getAttribute("title"));
const button = (text: string) => [...tray()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes(text))!;
const field = () => tray()!.querySelector<HTMLInputElement>("input");

function key(target: Element, k: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  flushSync();
}

describe("StagingTray", () => {
  it("with nothing staged the tray is not open: only its tab is there", () => {
    render();
    expect(tray()).toBeNull();
    expect(dockTab()!.textContent).toContain("Staging");
    expect(dockTab()!.getAttribute("aria-expanded")).toBe("false");
  });

  it("the tab opens the empty tray, which says what the tray is for; hide puts the tab back", async () => {
    render();
    dockTab()!.click();
    await settled();
    expect(dockTab()).toBeNull();
    expect(count()).toBe("0 assets");
    expect(tray()!.textContent).toContain("MyRPG");
    expect(tray()!.querySelector('[data-anchor="staging.empty"]')!.textContent).toBe(
      "Stage candidates as you browse, then import the keepers together.",
    );
    // Nothing to act on: no clear, no import, no export.
    expect([...tray()!.querySelectorAll("button")].map((b) => b.textContent?.trim())).toEqual(["hide"]);
    expect(document.activeElement).toBe(button("hide"));
    button("hide").click();
    await settled();
    expect(tray()).toBeNull();
    expect(document.activeElement).toBe(dockTab());
  });

  it("Escape in the empty tray hides it and does not reach the page's Escape", async () => {
    const escape = vi.fn();
    keymap.bind("Escape", () => escape());
    render({ open: true });
    button("hide").focus();
    key(button("hide"), "Escape");
    await settled();
    expect(tray()).toBeNull();
    expect(document.activeElement).toBe(dockTab());
    expect(escape).not.toHaveBeenCalled();
  });

  it("a tray with picks is open whatever `open` says, and emptied it goes back to the tab", () => {
    const { stage } = render({ staged: [1] });
    expect(count()).toBe("1 asset");
    expect(dockTab()).toBeNull();
    stage(1);
    expect(tray()).toBeNull();
    expect(dockTab()).not.toBeNull();
  });

  it("emptied while it was opened by hand, it stays open on the empty line", () => {
    const { stage } = render({ open: true });
    stage(1);
    expect(tiles()).toEqual(["Beaver_LowPoly"]);
    stage(1);
    expect(count()).toBe("0 assets");
  });

  it("draws nothing when empty on a screen that offers no tab", () => {
    render({ tab: false });
    expect(tray()).toBeNull();
    expect(dockTab()).toBeNull();
  });

  it("names the project and counts what is staged; the deps line comes from fileCount", () => {
    render({ staged: [1, 2, 8] });
    expect(tray()!.getAttribute("aria-labelledby")).toBeTruthy();
    expect(tray()!.textContent).toContain("Staging");
    expect(tray()!.textContent).toContain("MyRPG");
    expect(count()).toBe("3 assets");
    expect(tiles()).toEqual(["Beaver_LowPoly", "Rock_Mossy_03", "rock_pickup_01"]);
  });

  it("staging and unstaging through actions.ts adds and removes a tile and moves the count", () => {
    const { stage } = render({ staged: [1] });
    expect(count()).toBe("1 asset");
    stage(8);
    expect(count()).toBe("2 assets");
    expect(tiles()).toEqual(["Beaver_LowPoly", "rock_pickup_01"]);
    stage(1);
    expect(count()).toBe("1 asset");
    expect(tiles()).toEqual(["rock_pickup_01"]);
    stage(8);
    expect(tray()).toBeNull();
  });

  it("clear emits one unstage intent for every item, and the tray goes", () => {
    const { intents, owner } = render({ staged: [1, 2, 8] });
    const before = owner.assets.filter((a) => a.staged);
    button("clear").click();
    flushSync();
    expect(intents).toEqual([intentFor("stage", { targets: before, project: PROJECT })]);
    expect([intents[0].action, intents[0].ids, intents[0].on]).toEqual(["stage", [1, 2, 8], false]);
    expect(tray()).toBeNull();
  });

  it("Import all names the project and emits the import intent; Export to folder emits export", () => {
    const { intents, owner } = render({ staged: [1, 8] });
    const ctx = { targets: owner.assets.filter((a) => a.staged), project: PROJECT };
    expect(button("Import all").textContent).toContain("Import all → MyRPG");
    button("Import all").click();
    button("Export to folder").click();
    expect(intents).toEqual([intentFor("import", ctx), intentFor("export", ctx)]);
  });

  it("without a project: no name, no destination, Import all disabled with the reason — Export works", () => {
    const { intents, owner } = render({ staged: [1, 8], project: null });
    expect(tray()!.textContent).not.toContain("MyRPG");
    expect(field()).toBeNull();
    const imp = button("Import all");
    expect(imp.disabled).toBe(true);
    const reason = whyNot("import", { targets: owner.assets.filter((a) => a.staged), project: null });
    expect(reason).toBeTruthy();
    expect(imp.title).toBe(reason);
    const exp = button("Export to folder");
    expect(exp.disabled).toBe(false);
    exp.click();
    expect(intents.map((i) => i.action)).toEqual(["export"]);
  });

  it("the destination field shows Assets/<subfolder>/ and reports the subfolder once the edit is committed", () => {
    const { ondest } = render({ staged: [1] });
    expect(field()!.value).toBe("Assets/Imported/");
    field()!.value = "Assets/Props/Rocks/";
    field()!.dispatchEvent(new Event("input", { bubbles: true }));
    expect(ondest).not.toHaveBeenCalled(); // typing is not a write
    field()!.dispatchEvent(new Event("change", { bubbles: true }));
    expect(ondest).toHaveBeenCalledWith("Props/Rocks");
  });
});

// The import run (UI-SPEC §16.2): the owner asks the engine, and hands the tray the question or
// the log; the tray draws it in place of its actions and reports the person's answer.
describe("StagingTray — the import run", () => {
  it("asks: the amber sentence with the counts, Overwrite / Skip existing / ✕, and no actions", () => {
    render({ staged: [1, 2, 8], run: { phase: "conflict", existing: 2, picks: 3 } });
    const panel = tray()!.querySelector('[data-anchor="staging.conflict"]')!;
    expect(panel.getAttribute("role")).toBe("group");
    expect(panel.textContent).toContain("⚠ 2 of these already exist in MyRPG — importing again would replace those files.");
    expect(["Overwrite", "Skip existing", "✕"].map((t) => !!button(t))).toEqual([true, true, true]);
    expect(button("✕").getAttribute("aria-label")).toBe("Cancel");
    expect(button("Import all")).toBeUndefined();
    expect(button("Export to folder")).toBeUndefined();
    expect(tray()!.querySelector('[data-anchor="staging.caption"]')).toBeNull();
  });

  it("each answer is reported, and the safe one has focus when the question is asked", async () => {
    const { choices } = render({ staged: [1, 2, 8], run: { phase: "conflict", existing: 2, picks: 3 } });
    await settled();
    expect(document.activeElement).toBe(button("Skip existing"));
    button("Overwrite").click();
    button("Skip existing").click();
    button("✕").click();
    expect(choices).toEqual(["overwrite", "skip", null]);
  });

  it("Escape while it asks is ✕, and does not reach the page's Escape", () => {
    const page = vi.fn();
    keymap.bind("Escape", () => page());
    const { choices } = render({ staged: [1, 2, 8], run: { phase: "conflict", existing: 2, picks: 3 } });
    key(button("Skip existing"), "Escape");
    expect(choices).toEqual([null]);
    expect(page).not.toHaveBeenCalled();
  });

  it("runs: the log's lines in place of the actions, as a polite live region", () => {
    const lines = runLines({ picks: 1, skipped: 2, overwriting: 0, missing: 0, files: 11, dest: "Assets/Imported/", bridge: "copy" });
    render({ staged: [1, 2, 8], run: { phase: "running", lines } });
    const log = tray()!.querySelector('[data-anchor="staging.log"]')!;
    expect(log.getAttribute("aria-live")).toBe("polite");
    expect([...log.children].map((l) => l.textContent)).toEqual([
      "⟡ resolving 1 pick + linked files",
      "⟡ skipping 2 already in project",
      "⟡ copying → Assets/Imported/",
    ]);
    expect(button("Import all")).toBeUndefined();
    expect(button("Overwrite")).toBeUndefined();
  });

  it("with no run, the actions are back", () => {
    const { props } = render({ staged: [1, 2, 8], run: { phase: "conflict", existing: 2, picks: 3 } });
    props.run = null;
    flushSync();
    expect(button("Import all")).toBeTruthy();
    expect(tray()!.querySelector('[data-anchor="staging.conflict"]')).toBeNull();
  });
});

// Overlay and keymap rules: the tray is a dock, not an overlay. It pushes no scope; the page's
// keys keep their rules (none fire while typing in its field); a modal makes it inert; and focus
// leaving it — by Escape, or because it went away — goes back where it came from.
describe("StagingTray — keys and focus", () => {
  function withPage() {
    const opener = document.createElement("button");
    opener.textContent = "a card";
    root.prepend(opener);
    const favorite = vi.fn();
    const escape = vi.fn();
    keymap.bind("f", () => favorite());
    keymap.bind("Escape", () => escape());
    return { opener, favorite, escape };
  }

  it("pushes no keymap scope", () => {
    render({ staged: [1] });
    expect(keymap.scopes).toEqual(["global"]);
  });

  it("a page shortcut does not fire while typing in the destination field", () => {
    const { favorite } = withPage();
    render({ staged: [1] });
    field()!.focus();
    key(field()!, "f");
    expect(favorite).not.toHaveBeenCalled();
  });

  it("Escape inside hands focus back to where it came from and does not reach the page's Escape", () => {
    const { opener, escape } = withPage();
    render({ staged: [1] });
    opener.focus();
    button("Export to folder").focus();
    key(document.activeElement!, "Escape");
    expect(document.activeElement).toBe(opener);
    expect(escape).not.toHaveBeenCalled();
  });

  it("when the tray goes away with focus inside, focus goes back instead of to the document", () => {
    const { opener } = withPage();
    render({ staged: [1, 2] });
    opener.focus();
    button("clear").focus();
    button("clear").click();
    flushSync();
    expect(tray()).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("when it goes away with focus elsewhere, focus stays put", () => {
    const { opener } = withPage();
    const { stage } = render({ staged: [1] });
    button("clear").focus();
    opener.focus();
    stage(1);
    expect(tray()).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("is inert, with the page, while a modal is open", () => {
    render({ staged: [1] });
    const layer = document.createElement("div");
    document.body.appendChild(layer);
    const pop = pushModal(layer);
    expect(tray()!.closest("[inert]")).not.toBeNull();
    pop();
    expect(tray()!.closest("[inert]")).toBeNull();
  });
});
