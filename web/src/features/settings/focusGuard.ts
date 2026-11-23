/**
 * A yes that cannot be stolen (HANDOFF §6, 2026-11-23): **Approve** on an agent's request ignores
 * activation for {@link FOCUS_GRACE_MS} after the window gains focus or becomes visible. A click
 * or a key that lands as the window appears was aimed at whatever was in front of it a moment
 * before — another app raising this window under the pointer is the clickjack it guards against.
 *
 * `ready()` says whether an activation now counts. The clock and the event targets are injectable
 * for tests; `dispose()` removes the listeners.
 */
export const FOCUS_GRACE_MS = 1000;

export interface FocusGuard {
  ready(): boolean;
  dispose(): void;
}

export function focusGuard(
  win: Pick<Window, "addEventListener" | "removeEventListener"> = window,
  doc: Pick<Document, "addEventListener" | "removeEventListener" | "visibilityState"> = document,
  now: () => number = () => Date.now(),
  grace = FOCUS_GRACE_MS,
): FocusGuard {
  let shown = Number.NEGATIVE_INFINITY;
  const arm = () => {
    shown = now();
  };
  const visible = () => {
    if (doc.visibilityState === "visible") arm();
  };
  win.addEventListener("focus", arm);
  doc.addEventListener("visibilitychange", visible);
  return {
    ready: () => now() - shown >= grace,
    dispose: () => {
      win.removeEventListener("focus", arm);
      doc.removeEventListener("visibilitychange", visible);
    },
  };
}
