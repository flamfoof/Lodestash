// The window's view preferences (UI-SPEC §19 "View preferences"; plan P7 Screens A, item 0): the
// Library's sort, card size and layout, the inspector's width, the page size, the Folders view's
// place and the search box's mode (ADR-0029) — kept by the engine
// (`get_ui_prefs` / `update_ui_prefs`), because the window's origin has a new port on every launch
// and browser storage is per origin.
//
// **Local state first.** A change is drawn the moment it is made; nothing on screen waits for, or
// is derived from, the stored copy. What goes to the engine is a debounced patch of the fields
// changed since the last write — a drag of the inspector's edge is one write, not sixty (each
// write moves the config generation, which re-reads every config-tagged resource).
//
// **Last write wins.** Writes go out one at a time, in the order they were made, each carrying
// only the fields it changes; an answer is never copied back over local state, so a slow answer
// cannot undo a newer choice. The stored values are adopted exactly once — when `get_ui_prefs`
// first answers — and only for the fields the person has not touched in the meantime.
//
// **A write that fails** keeps the local value (the person's choice stands for this visit), is
// retried with the next change, and is said once — not on every keystroke of a resize.

import type { UiPrefs, UiPrefsPatch } from "../api/generated";
import { clampInspectorWidth, INSPECTOR_WIDTH } from "../app/inspectorWidth";
import { DEFAULT_VIEW, type LibraryView } from "../features/library/view";
import { TOP, type FolderPlace } from "../features/library/folders";
import type { SearchMode } from "../app/shell";
import { clampPerPage, folderOf, folderPatch, patchOf, PER_PAGE, searchModeOf, viewOf, type KeptView } from "./prefs";

/** How long a change waits for the next one before it is written. */
export const PREFS_WRITE_DELAY_MS = 400;

export interface PrefsTransport {
  load(signal: AbortSignal): Promise<UiPrefs>;
  save(patch: UiPrefsPatch, signal: AbortSignal): Promise<unknown>;
}

export interface PrefsOptions {
  delayMs?: number;
  /** Told once when writes start failing, and not again until one succeeds. */
  failed?: (error: unknown) => void;
}

export class ViewPrefs {
  view = $state.raw<LibraryView>(DEFAULT_VIEW);
  inspectorWidth = $state<number>(INSPECTOR_WIDTH.default);
  perPage = $state<number>(PER_PAGE.default);
  /** Where the Folders view is: a library and a folder in it, or the top. */
  folder = $state.raw<FolderPlace>(TOP);
  /** The search box's mode, last used: the box opens in it. */
  searchMode = $state<SearchMode>("tags");
  /** The stored values have been read (or could not be): a screen may draw without a flash of defaults. */
  hydrated = $state(false);
  #hydrating: Promise<void> | null = null;

  readonly #transport: PrefsTransport;
  readonly #options: PrefsOptions;
  /** The fields the person changed here: the first read never overwrites them. */
  readonly #touched = new Set<keyof UiPrefsPatch>();
  /** What has changed since the last write went out. */
  #pending: UiPrefsPatch = {};
  #timer: ReturnType<typeof setTimeout> | null = null;
  #writing: Promise<void> | null = null;
  #failing = false;
  readonly #abort = new AbortController();

  constructor(transport: PrefsTransport, options: PrefsOptions = {}) {
    this.#transport = transport;
    this.#options = options;
  }

  /** Read what the engine has kept and adopt it, field by field, where the person has not chosen yet. */
  hydrate(): Promise<void> {
    this.#hydrating ??= this.#adopt().then((read) => {
      this.hydrated = true;
      // Not read: the defaults stand for now, and the next screen to mount asks again.
      if (!read) this.#hydrating = null;
    });
    return this.#hydrating;
  }

  async #adopt(): Promise<boolean> {
    let stored: UiPrefs;
    try {
      stored = await this.#transport.load(this.#abort.signal);
    } catch {
      return false; // a preference that cannot be read is not worth a failed screen
    }
    const kept = viewOf(stored);
    const view = { ...this.view };
    if (!this.#touched.has("sort")) view.sort = kept.sort;
    if (!this.#touched.has("grid_size")) view.size = kept.size;
    if (!this.#touched.has("layout")) view.layout = kept.layout;
    this.view = view;
    if (!this.#touched.has("inspector_width")) this.inspectorWidth = clampInspectorWidth(stored.inspector_width);
    if (!this.#touched.has("page_size") && stored.page_size !== undefined) this.perPage = clampPerPage(stored.page_size);
    if (!this.#touched.has("folder")) this.folder = folderOf(stored);
    if (!this.#touched.has("search_mode")) this.searchMode = searchModeOf(stored);
    return true;
  }

  /** Change the view. ★ (`favoritesOnly`) is a view switch: it is drawn and never written. */
  setView(change: Partial<LibraryView>): void {
    this.view = { ...this.view, ...change };
    const { favoritesOnly: _switch, ...kept } = change;
    this.#queue(patchOf(kept as Partial<KeptView>));
  }

  setInspectorWidth(width: number): void {
    this.inspectorWidth = clampInspectorWidth(width);
    this.#queue({ inspector_width: this.inspectorWidth });
  }

  /** Move the Folders view to `place`. */
  setFolder(place: FolderPlace): void {
    if (place.libraryId === this.folder.libraryId && place.path === this.folder.path) return;
    this.folder = place;
    this.#queue(folderPatch(place));
  }

  /** The search box was put in `mode` — by its toggle, an escalation to AI, or a search by name. */
  setSearchMode(mode: SearchMode): void {
    if (mode === this.searchMode) return;
    this.searchMode = mode;
    this.#queue({ search_mode: mode });
  }

  setPerPage(perPage: number): void {
    this.perPage = clampPerPage(perPage);
    this.#queue({ page_size: this.perPage });
  }

  /** Write what is pending now, and resolve when every write has settled (the page is closing; tests). */
  async flush(): Promise<void> {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    await this.#write();
  }

  /** Stop: nothing more is written (tests; the app's store lives as long as the window). */
  close(): void {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    this.#abort.abort();
  }

  #queue(patch: UiPrefsPatch): void {
    const fields = Object.keys(patch) as (keyof UiPrefsPatch)[];
    if (fields.length === 0) return;
    for (const field of fields) this.#touched.add(field);
    this.#pending = { ...this.#pending, ...patch };
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      this.#timer = null;
      void this.#write();
    }, this.#options.delayMs ?? PREFS_WRITE_DELAY_MS);
  }

  /** One write at a time: what changes while one is in flight goes out after it, in order. */
  #write(): Promise<void> {
    this.#writing ??= this.#drain().finally(() => {
      this.#writing = null;
    });
    return this.#writing;
  }

  async #drain(): Promise<void> {
    while (Object.keys(this.#pending).length > 0 && !this.#abort.signal.aborted) {
      const patch = this.#pending;
      this.#pending = {};
      try {
        await this.#transport.save(patch, this.#abort.signal);
        this.#failing = false;
      } catch (error) {
        if (this.#abort.signal.aborted) return;
        // Not lost: it goes again with the next change, under whatever was chosen since.
        this.#pending = { ...patch, ...this.#pending };
        if (!this.#failing) this.#options.failed?.(error);
        this.#failing = true;
        return;
      }
    }
  }
}
