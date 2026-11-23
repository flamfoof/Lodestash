// The player (spec §9.1 `state/player`; UI-SPEC §13.2): one sound at a time. It owns the one
// `<audio>` element and keeps `current` — what is playing, and where — for the components that
// show a transport (`state/playback.ts` is the shape they read).
//
// The sound is the asset's own file (`file_url`, a `/v1` byte route the browser fetches with the
// session cookie — an element's `src`, not a call), or a pack entry's bytes read out of its archive
// (`package_entry_audio`, keyed by `entryKey`). Playing a second sound stops the first; a
// sound that ends rewinds; one the browser cannot play is reported, never silently idle.

import type { Playback, SoundId } from "./playback";

/** The player's key for a pack entry's sound, played from its archive before extraction. */
export const entryKey = (packageId: number, guid: string): string => `entry:${packageId}:${guid}`;

export interface PlayerOptions {
  /** Make the element (tests hand a fake; the default is the browser's). */
  audio?: () => HTMLAudioElement;
  /** A sound could not be played. */
  failed?(id: SoundId, why: string): void;
}

export class Player {
  current = $state.raw<Playback | null>(null);
  #el: HTMLAudioElement | null = null;
  #make: () => HTMLAudioElement;
  #failed: (id: SoundId, why: string) => void;

  constructor(options: PlayerOptions = {}) {
    this.#make = options.audio ?? (() => new Audio());
    this.#failed = (id, why) => options.failed?.(id, why);
  }

  /** Play `id` from `url`, or pause it if it is what is playing. */
  toggle(id: SoundId, url: string): void {
    const el = this.#load(id, url);
    if (this.current?.playing) {
      el.pause();
      this.#set({ playing: false });
      return;
    }
    this.#set({ playing: true });
    void Promise.resolve(el.play()).catch((e: unknown) => {
      if (this.current?.id !== id) return; // superseded: the pause that interrupts it is not a failure
      this.#set({ playing: false });
      this.#failed(id, e instanceof Error ? e.message : String(e));
    });
  }

  /** Move `id`'s position to `seconds`, loading it (paused) if it is not the current sound. */
  seek(id: SoundId, url: string, seconds: number): void {
    const el = this.#load(id, url);
    el.currentTime = Math.max(0, seconds);
    this.#set({ position: Math.max(0, seconds) });
  }

  /** Stop and forget (Quick Look closed, or shows another asset). */
  stop(): void {
    this.#el?.pause();
    this.#el?.removeAttribute("src");
    this.current = null;
  }

  #set(patch: Partial<Playback>): void {
    if (this.current) this.current = { ...this.current, ...patch };
  }

  #load(id: SoundId, url: string): HTMLAudioElement {
    if (!this.#el) {
      const el = this.#make();
      el.preload = "auto";
      el.addEventListener("timeupdate", () => this.#set({ position: el.currentTime }));
      el.addEventListener("ended", () => {
        el.currentTime = 0;
        this.#set({ playing: false, position: 0 });
      });
      el.addEventListener("error", () => {
        const at = this.current;
        if (!at) return;
        this.#set({ playing: false });
        this.#failed(at.id, "the file could not be decoded");
      });
      this.#el = el;
    }
    if (this.current?.id !== id) {
      this.#el.pause();
      this.#el.src = url;
      this.current = { id, playing: false, position: 0 };
    }
    return this.#el;
  }
}
