// Appraisal follows the screen (UI-SPEC §3; KANBAN R8): the Library tells the engine what the person
// is looking at, so the background appraisal reaches it first — `set_appraise_focus`, a UI
// operation held in the engine's memory, never an agent's and never a write.
//
// Two tiers, as the engine orders its queues: the cards on screen (`visible`), then the rest of the
// page (`filtered`) — the part of the current filter the window holds. Browsing changes it on every
// scroll, so it is sent a moment after the screen settles, and only when it changed.

import type { AppraiseFocusArgs } from "../../api/generated";

/** What `set_appraise_focus` is sent: both tiers, always (the wire type has them optional). */
export type Focus = Required<AppraiseFocusArgs>;

/** How long the screen must stay put before the focus is sent. */
export const FOCUS_DEBOUNCE_MS = 400;

/** The most ids a tier carries — the engine keeps no more (`FOCUS_CAP`). */
export const FOCUS_CAP = 500;

/**
 * The focus for this moment: the cards on screen in drawn order, then the rest of the page in its
 * own order. `onScreen` null — nothing measured yet (no layout, or before the first scroll event) —
 * counts the whole page as on screen.
 */
export function focusOf(page: readonly number[], onScreen: readonly number[] | null): Focus {
  const here = new Set(page);
  const visible = onScreen === null ? [...page] : onScreen.filter((id) => here.has(id));
  const seen = new Set(visible);
  return { visible: visible.slice(0, FOCUS_CAP), filtered: page.filter((id) => !seen.has(id)).slice(0, FOCUS_CAP) };
}

const same = (a: Focus, b: Focus) =>
  a.visible.length === b.visible.length && a.filtered.length === b.filtered.length && a.visible.every((id, i) => id === b.visible[i]) && a.filtered.every((id, i) => id === b.filtered[i]);

/**
 * Sends the focus, debounced: each `update` restarts the wait, and what is sent at its end is the
 * latest focus — unless it is the one sent last. A failed send is forgotten (the next change sends
 * again); the focus is a hint, and nothing waits on it.
 */
export class FocusReporter {
  #send: (focus: Focus) => Promise<unknown>;
  #delay: number;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #last: Focus | null = null;

  constructor(send: (focus: Focus) => Promise<unknown>, delay = FOCUS_DEBOUNCE_MS) {
    this.#send = send;
    this.#delay = delay;
  }

  update(focus: Focus): void {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      this.#timer = null;
      if (this.#last !== null && same(this.#last, focus)) return;
      this.#last = focus;
      this.#send(focus).catch(() => {
        this.#last = null;
      });
    }, this.#delay);
  }

  /** Stop: a pending send is dropped. */
  dispose(): void {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
  }
}
