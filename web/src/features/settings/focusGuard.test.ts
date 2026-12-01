import { describe, expect, it } from "vitest";
import { FOCUS_GRACE_MS, focusGuard } from "./focusGuard";

describe("focus guard (Approve's clickjacking guard)", () => {
  function setup() {
    let clock = 10_000;
    const win = new EventTarget() as unknown as Window;
    const doc = Object.assign(new EventTarget(), { visibilityState: "visible" as DocumentVisibilityState }) as unknown as Document & { visibilityState: DocumentVisibilityState };
    const guard = focusGuard(win, doc, () => clock);
    return { guard, win, doc, tick: (ms: number) => (clock += ms) };
  }

  it("counts an activation until the window gains focus, then not for about a second", () => {
    const { guard, win, tick } = setup();
    expect(guard.ready()).toBe(true);
    win.dispatchEvent(new Event("focus"));
    expect(guard.ready()).toBe(false);
    tick(FOCUS_GRACE_MS - 1);
    expect(guard.ready()).toBe(false);
    tick(1);
    expect(guard.ready()).toBe(true);
    expect(FOCUS_GRACE_MS).toBeGreaterThanOrEqual(1000);
  });

  it("becoming visible starts the wait too; becoming hidden does not", () => {
    const { guard, doc, tick } = setup();
    doc.visibilityState = "hidden";
    doc.dispatchEvent(new Event("visibilitychange"));
    expect(guard.ready()).toBe(true);
    doc.visibilityState = "visible";
    doc.dispatchEvent(new Event("visibilitychange"));
    expect(guard.ready()).toBe(false);
    tick(FOCUS_GRACE_MS);
    expect(guard.ready()).toBe(true);
  });

  it("arming it by hand starts the same wait — the approval prompt opening by itself (R9)", () => {
    const { guard, tick } = setup();
    expect(guard.ready()).toBe(true);
    guard.arm();
    expect(guard.ready()).toBe(false);
    tick(FOCUS_GRACE_MS - 1);
    expect(guard.ready()).toBe(false);
    tick(1);
    expect(guard.ready()).toBe(true);
  });

  it("once disposed, it hears nothing", () => {
    const { guard, win } = setup();
    guard.dispose();
    win.dispatchEvent(new Event("focus"));
    expect(guard.ready()).toBe(true);
  });
});
