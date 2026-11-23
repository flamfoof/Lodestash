// What is playing: one sound at a time (UI-SPEC §13.2).
//
// The shape only. `state/player.svelte.ts` owns the `<audio>` element and advances `position`;
// whoever owns the page hands its `current` to the components that show a transport, and they
// report what was asked (a `play` intent, a seek). The specimens hand a stand-in.

/** An asset's id, or a pack entry's key. */
export type SoundId = number | string;

export interface Playback {
  /**
   * Whose sound this is: an asset's id, or — for a pack entry played before it is extracted —
   * the key `entryKey` makes (`state/player.svelte.ts`).
   */
  id: SoundId;
  playing: boolean;
  /** Seconds from the start. */
  position: number;
}
