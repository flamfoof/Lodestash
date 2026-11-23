import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TraitDef } from "../api/generated";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import { TRAITS } from "../fixtures/library";
import TraitsScreen from "./TraitsScreen.svelte";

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

const TAGS: TraitDef[] = [{ id: 9, name: "rock", namespace: "free", scope: "any", usage: "", count: 3, manual_count: 1, ai_count: 2 }];

function render(props: Record<string, unknown> = {}) {
  const handlers = { oncreate: vi.fn(() => true), onteach: vi.fn(), onfind: vi.fn(), onstyle: vi.fn(), ondelete: vi.fn(), onpromote: vi.fn(), ontab: vi.fn(), onretry: vi.fn() };
  app = mount(TraitsScreen, { target: root, props: { traits: TRAITS, tags: TAGS, ...handlers, ...props } });
  flushSync();
  return handlers;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="traits"]')!;
const card = (name: string) => screen().querySelector<HTMLElement>(`article[aria-label="${name}"]`)!;
const press = (el: ParentNode, label: string) => [...el.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.getAttribute("aria-label") === label || b.textContent?.trim() === label)!.click();
const settle = async () => {
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
};

describe("Traits", () => {
  it("adds a trait with its name normalised, the chosen scope and its usage note; the form clears", async () => {
    const h = render();
    const field = screen().querySelector<HTMLInputElement>('[data-anchor="traits.name"]')!;
    field.value = "  Big Rock ";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    press(screen(), "model");
    press(screen(), "⚙ advanced ▸");
    flushSync();
    const usage = screen().querySelector<HTMLInputElement>('input[aria-label="Usage"], input[placeholder^="e.g. set-dressing"]')!;
    usage.value = "boulders";
    usage.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    screen().querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await settle();
    expect(h.oncreate).toHaveBeenCalledWith({ name: "big-rock", scope: "model", usage: "boulders" });
    expect(field.value).toBe("");
  });

  it("a refused name is said under the field", () => {
    render({ createError: '"hero-prop" is already a trait' });
    const field = screen().querySelector('[data-anchor="traits.name"]')!;
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(screen().querySelector("#trait-create-error")!.textContent).toContain("already a trait");
  });

  it("a card: chip, scope, count, usage; teach is a toggle that says its state; its controls are tab stops in order", () => {
    const h = render();
    const hero = card("hero-prop");
    expect(hero.textContent).toContain("models only");
    expect(hero.textContent).toContain("0 tagged");
    expect([...hero.querySelectorAll<HTMLButtonElement>("button")].map((b) => [b.textContent?.trim(), b.tabIndex])).toEqual([
      ["✦ teaching identifier", 0],
      ["⌕ find tagged", 0],
      ["✎ style ▸", 0],
      ["✕", 0],
    ]);
    press(hero, "Teach the identifier hero-prop");
    expect(h.onteach).toHaveBeenCalledWith(expect.objectContaining({ name: "hero-prop" }), false);
    expect(card("trim-sheet").querySelector('[aria-pressed="false"]')!.textContent).toContain("paused");
  });

  it("✎ style offers six colours and eight glyphs, the current ones marked", () => {
    const h = render();
    press(card("hero-prop"), "Style of hero-prop");
    flushSync();
    const style = card("hero-prop").querySelector('[role="group"]')!;
    expect(style.querySelectorAll('button[aria-label^="Colour"]')).toHaveLength(6);
    expect(style.querySelectorAll('button[aria-label^="Icon"]')).toHaveLength(8);
    expect(style.querySelector('button[aria-label="Colour gold"]')!.getAttribute("aria-pressed")).toBe("true");
    press(style, "Colour green");
    press(style, "Icon ⚑");
    expect(h.onstyle.mock.calls.map(([, s]) => s)).toEqual([{ color: "#5bd897" }, { icon: "⚑" }]);
  });

  it("✕ asks first; only a confirmed removal is sent", async () => {
    const h = render();
    press(card("loopable"), "Remove the trait loopable");
    flushSync();
    const dialog = document.querySelector<HTMLElement>('[role="dialog"], [role="alertdialog"]')!;
    expect(dialog.textContent).toContain("The tags on assets are kept");
    press(dialog, "Cancel");
    flushSync();
    expect(h.ondelete).not.toHaveBeenCalled();
    press(card("loopable"), "Remove the trait loopable");
    flushSync();
    press(document.querySelector<HTMLElement>('[role="dialog"], [role="alertdialog"]')!, "Remove trait");
    expect(h.ondelete).toHaveBeenCalledWith(expect.objectContaining({ name: "loopable" }));
  });

  it("promotes a tag in one press; the Mapping tab draws what the owner hands it", () => {
    const h = render();
    press(screen(), "Promote rock to a trait");
    expect(h.onpromote).toHaveBeenCalledWith(TAGS[0]);
    if (app) unmount(app);
    render({ tab: "mapping", mapping: undefined });
    expect(screen().querySelector('[data-anchor="traits.new"]')).toBeNull();
  });

  it("loading and failure are their own states", () => {
    render({ traits: [], loading: true });
    expect(screen().getAttribute("aria-busy")).toBe("true");
    if (app) unmount(app);
    const h = render({ traits: [], failure: "The catalog could not be read." });
    press(screen(), "Try again");
    expect(h.onretry).toHaveBeenCalled();
  });
});
