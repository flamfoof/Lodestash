// Toasts (UI-SPEC §18, spec §9.1 `state/toasts`): what an action says once it is done, and what a
// failure says when no form is there to say it (spec §9.2 rule 5 — the `toast` policy).
//
// A store, nothing visual: `app/ToastHost.svelte` draws `items` with the `Toast` primitive. A toast
// leaves by itself after ~3.2 s; one that reports a failure, or offers an action the person may
// still want (Undo), stays longer. Timers are the store's, so a test can drive them.

import type { ApiError } from "../api/client";

export type ToastTone = "success" | "warning" | "danger" | "arcane" | "info" | "gold" | "muted";

export interface ToastItem {
  id: number;
  message: string;
  tone: ToastTone;
  /** The one thing it offers ("Undo"). Running it dismisses the toast. */
  action?: { label: string; run: () => void };
}

export interface ToastOptions {
  tone?: ToastTone;
  action?: ToastItem["action"];
  /** How long it stays; 0 keeps it until dismissed. */
  ms?: number;
}

/** UI-SPEC §18: "~3.2s". */
export const TOAST_MS = 3200;
/** A failure, or a toast with an action, is read and decided on: it stays longer. */
export const TOAST_HELD_MS = 8000;
/** More than this many at once and the oldest leaves: a burst must not cover the grid. */
const MAX_SHOWN = 4;

export class Toasts {
  items = $state<ToastItem[]>([]);
  #next = 1;
  #timers = new Map<number, ReturnType<typeof setTimeout>>();

  show(message: string, options: ToastOptions = {}): number {
    const id = this.#next++;
    const item: ToastItem = { id, message, tone: options.tone ?? "gold", action: options.action };
    this.items = [...this.items, item];
    while (this.items.length > MAX_SHOWN) this.dismiss(this.items[0].id);
    const ms = options.ms ?? (options.action || item.tone === "danger" ? TOAST_HELD_MS : TOAST_MS);
    if (ms > 0) this.#timers.set(id, setTimeout(() => this.dismiss(id), ms));
    return id;
  }

  /** A failure, in the app's own words (`ApiError.message` is the envelope's sentence). */
  error(error: ApiError): number {
    return this.show(error.message, { tone: "danger" });
  }

  /** Run a toast's action, then take the toast away. */
  act(id: number): void {
    const item = this.items.find((t) => t.id === id);
    this.dismiss(id);
    item?.action?.run();
  }

  dismiss(id: number): void {
    const timer = this.#timers.get(id);
    if (timer) clearTimeout(timer);
    this.#timers.delete(id);
    this.items = this.items.filter((t) => t.id !== id);
  }

  clear(): void {
    for (const t of [...this.items]) this.dismiss(t.id);
  }
}
