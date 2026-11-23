// Locate… — pointing one asset whose file is missing at where it is now (UI-SPEC §11.1 "Missing
// files"; ENGINE-API `relink_asset_preview` / `relink_asset`). One flow for every place that
// offers it — Settings' missing files and Quick Look's "This file isn't reachable" panel.
//
// The file dialog first (`pick_file`); where the app has none (`503`) a typed path instead. The
// engine's verdict is shown before anything is written, and only `ok` offers Relink — identity
// follows content (ADR-0025). The engine hashes the chosen file as heavy work: a large one may
// answer `busy` or `deadline_exceeded` while it is still being read, and the hash it finishes is
// kept, so **Check again** asks again and gets the verdict. Nothing on disk moves.

import { ApiError, type Client } from "../../api/client";
import type { AssetRelinkVerdict, WriteAnswer } from "../../api/generated";
import type { MutationSpec, Mutations } from "../../data/mutations";

/** The asset being located: its id and its name, as the rows and the panel say it. */
export interface LocateTarget {
  asset_id: number;
  name: string;
}

export interface LocatorDeps {
  client: Client;
  mutations: Mutations;
  /** `relink_asset`, invalidating what the caller shows. */
  relink: MutationSpec<{ asset_id: number; path: string }, WriteAnswer>;
  /** Says a relink done, or a refusal with nowhere else to be said. */
  toasts: { show(text: string, options?: { tone?: "success" }): unknown; error(error: ApiError): unknown };
  /** The error sink for what is not this flow's to say. */
  report(error: ApiError): void;
}

/** The engine is still reading the file: asking again gets the verdict (the hash is kept). */
const STILL_READING = new Set(["busy", "deadline_exceeded"]);

export class Locator {
  /** The verdict on the file chosen for one asset, waiting for Relink. */
  judged = $state.raw<{ asset_id: number; verdict: AssetRelinkVerdict } | null>(null);
  /** The asset whose path is being typed (the app has no file dialog). */
  typingFor = $state<number | null>(null);
  /** A verdict still being worked out — a large file being read — with what was asked. */
  waiting = $state.raw<{ asset_id: number; path: string; message: string } | null>(null);
  /** A request is out: the controls wait. */
  busy = $state(false);
  #deps: LocatorDeps;

  constructor(deps: LocatorDeps) {
    this.#deps = deps;
  }

  /** Forget the flow (the row closed, Quick Look shows another asset). */
  reset(): void {
    this.judged = null;
    this.typingFor = null;
    this.waiting = null;
  }

  /** **Locate…**: the file dialog, then the verdict; an app with no dialog (503) asks for the path. */
  async locate(target: LocateTarget): Promise<void> {
    this.judged = null;
    this.waiting = null;
    let path: string | null | undefined;
    try {
      path = (await this.#deps.client.call("pick_file", { title: `Where is ${target.name} now?` }, { signal: signal() })).data.path;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.code === "unavailable" || e.status === 503) this.typingFor = target.asset_id;
      else this.#deps.report(e);
      return;
    }
    if (path) await this.judge(target, path);
  }

  /** `relink_asset_preview`: what pointing the asset at `path` would do — nothing is written. */
  async judge(target: LocateTarget, path: string): Promise<void> {
    this.busy = true;
    this.waiting = null;
    try {
      const answer = await this.#deps.client.call("relink_asset_preview", { asset_id: target.asset_id, path }, { signal: signal() });
      this.judged = { asset_id: target.asset_id, verdict: answer.data };
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      this.judged = null;
      if (STILL_READING.has(e.code)) this.waiting = { asset_id: target.asset_id, path, message: e.message };
      else if (e.policy === "inline") this.#deps.toasts.error(e);
      else this.#deps.report(e);
    } finally {
      this.busy = false;
    }
  }

  /** **Relink** on an `ok` verdict: judged again by the engine as it writes. True when it was relinked. */
  async relink(target: LocateTarget, verdict: AssetRelinkVerdict): Promise<boolean> {
    if (!verdict.ok || !verdict.path) return false;
    const path = verdict.path;
    this.busy = true;
    try {
      await this.#deps.mutations.run(this.#deps.relink, { asset_id: target.asset_id, path });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      // A refusal is said by the mutations' sink; an inline one here.
      if (e.policy === "inline") this.#deps.toasts.error(e);
      return false;
    } finally {
      this.busy = false;
    }
    this.reset();
    this.#deps.toasts.show(`✓ ${target.name} relinked to ${verdict.rel_path ?? path} — the same asset, with its tags and history`, { tone: "success" });
    return true;
  }
}

const signal = () => new AbortController().signal;
