// Locate folder… — pointing every missing file under a folder that moved inside its library at
// the folder it is in now, in one step (UI-SPEC §11.1 "Missing files"; ENGINE-API
// `relink_folder_preview` / `relink_folder`; designs 12 §2).
//
// The folder dialog first (`pick_folder`); where the app has none (`503`) a typed path instead.
// The engine's verdict on all of them is shown before anything is written — how many hold the
// bytes they were catalogued with, and why the rest would stay missing — and only `ok` offers
// **Relink N files**: identity follows content (ADR-0025). The engine hashes the files as heavy
// work: a large folder may answer `busy` or `deadline_exceeded` while it is still being read, and
// what it finishes is kept, so **Check again** asks again. Nothing on disk moves.

import { ApiError, type Client } from "../../api/client";
import type { FolderRelinkVerdict, WriteAnswer } from "../../api/generated";
import type { MutationSpec, Mutations } from "../../data/mutations";

/** The folder being located: its library and its path inside it, as the missing files list it. */
export interface FolderTarget {
  source_id: number;
  /** Relative to the library's folder, `/`-separated (`FantasyUIKit/Frames`). */
  from: string;
}

export interface FolderLocatorDeps {
  client: Client;
  mutations: Mutations;
  /** `relink_folder`, invalidating what the caller shows. */
  relink: MutationSpec<{ source_id: number; from: string; path: string }, WriteAnswer>;
  toasts: { show(text: string, options?: { tone?: "success" }): unknown; error(error: ApiError): unknown };
  report(error: ApiError): void;
}

const STILL_READING = new Set(["busy", "deadline_exceeded"]);

/** The folder's own name, its last part (`Frames`). */
export const folderName = (from: string) => from.split("/").pop() ?? from;

export class FolderLocator {
  /** The verdict on the folder chosen, waiting for Relink. */
  judged = $state.raw<{ from: string; path: string; verdict: FolderRelinkVerdict } | null>(null);
  /** The folder whose new place is being typed (the app has no folder dialog). */
  typingFor = $state<string | null>(null);
  /** A verdict still being worked out — a large folder being read — with what was asked. */
  waiting = $state.raw<{ from: string; path: string; message: string } | null>(null);
  busy = $state(false);
  #deps: FolderLocatorDeps;

  constructor(deps: FolderLocatorDeps) {
    this.#deps = deps;
  }

  reset(): void {
    this.judged = null;
    this.typingFor = null;
    this.waiting = null;
  }

  /** **Locate folder…**: the folder dialog, then the verdict; an app with no dialog (503) asks for the path. */
  async locate(target: FolderTarget): Promise<void> {
    this.reset();
    let path: string | null | undefined;
    try {
      path = (await this.#deps.client.call("pick_folder", { title: `Where is ${folderName(target.from)} now?` }, { signal: signal() })).data.path;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.code === "unavailable" || e.status === 503) this.typingFor = target.from;
      else this.#deps.report(e);
      return;
    }
    if (path) await this.judge(target, path);
  }

  /** `relink_folder_preview`: what pointing the folder's missing files at `path` would do — nothing is written. */
  async judge(target: FolderTarget, path: string): Promise<void> {
    this.busy = true;
    this.waiting = null;
    try {
      const answer = await this.#deps.client.call("relink_folder_preview", { source_id: target.source_id, from: target.from, path }, { signal: signal() });
      this.judged = { from: target.from, path, verdict: answer.data };
      this.typingFor = null;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      this.judged = null;
      if (STILL_READING.has(e.code)) this.waiting = { from: target.from, path, message: e.message };
      else if (e.policy === "inline") this.#deps.toasts.error(e);
      else this.#deps.report(e);
    } finally {
      this.busy = false;
    }
  }

  /** **Relink N files** on an `ok` verdict: judged again by the engine as it writes. True when it relinked. */
  async relink(target: FolderTarget): Promise<boolean> {
    const judged = this.judged;
    if (!judged || judged.from !== target.from || !judged.verdict.ok) return false;
    this.busy = true;
    let changed: number;
    try {
      changed = (await this.#deps.mutations.run(this.#deps.relink, { source_id: target.source_id, from: target.from, path: judged.path })).data.changed;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") this.#deps.toasts.error(e);
      return false;
    } finally {
      this.busy = false;
    }
    this.reset();
    const n = changed;
    const to = judged.verdict.rel_path || judged.path;
    this.#deps.toasts.show(`✓ ${n} ${n === 1 ? "file" : "files"} relinked to ${to} — the same ${n === 1 ? "asset, with its" : "assets, with their"} tags and history`, { tone: "success" });
    return true;
  }
}

const signal = () => new AbortController().signal;
