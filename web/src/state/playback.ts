// What is playing: one sound at a time (UI-SPEC §13.2).
//
// The shape only. `state/player.svelte.ts` owns the `<audio>` element and advances `position`;
// whoever owns the page hands its `current` to the components that show a transport, and they
// report what was asked (a `play` intent, a seek). The specimens hand a stand-in.

export interface Playback {
  /** The asset whose sound this is. */
  id: number;
  playing: boolean;
  /** Seconds from the start. */
  position: number;
}
