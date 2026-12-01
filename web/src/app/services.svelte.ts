// The app's one of each (spec §9.2 rules 1, 2, 5; plan P6 Task 6.8): the client, the resource
// cache, the mutations, the toast store, the engine's status — and the change feed already
// listening. `main.ts` makes them **before** it mounts anything, so no read can be made that the
// feed would not hear about.
//
// **One error sink.** The cache and the mutations report every failure a component does not show
// inline. A `toast` failure is a toast. A `blocking` one is the engine screen — but first the
// engine is asked what state it is in (`get_status`): a code like `unavailable` is also what one
// operation answers when the desktop cannot do a thing (reveal a file from a headless app), and
// that must not blank a working window. If the engine says it is ready, the failure was that
// operation's, and it is a toast.

import { ApiError, api, type Client } from "../api/client";
import { asStatus, type CatalogBackupOffer, type DropSignal, type StatusReport } from "../api/events";
import { connectLive, type LiveOptions } from "../data/live";
import { Mutations, opUndo } from "../data/mutations";
import { QueryCache } from "../data/query.svelte";
import { JobFollows } from "../state/jobFollows.svelte";
import { ViewPrefs } from "../state/prefs.svelte";
import { Toasts } from "../state/toasts.svelte";

/** What the window shows instead of a screen while the engine is not serving a library. */
export type EngineView =
  | { kind: "connecting" }
  | { kind: "ready" }
  | { kind: "starting" }
  | { kind: "migrating"; from: number; to: number }
  /** The engine started and cannot serve: its stable code and what to do. A damaged catalog
   * (`catalog_damaged`) carries the newest good backup, or `null` when there is none. */
  | { kind: "failed"; code: string; message: string; backup?: CatalogBackupOffer | null }
  /** No answer at all: the app is not running, or is restarting. */
  | { kind: "unreachable"; message: string }
  /** The session cookie is gone or was never set. */
  | { kind: "signed-out" }
  /** The app refuses this window (wrong address, wrong origin). */
  | { kind: "refused"; code: string; message: string };

export class EngineState {
  /** The engine's last word on itself (the feed's `status`, or `get_status`). */
  report = $state.raw<StatusReport | null>(null);
  /** The blocking failure in effect; cleared by the next status that says `ready`. */
  problem = $state.raw<ApiError | null>(null);

  status(report: StatusReport): void {
    this.report = report;
    this.problem = null;
  }

  blocked(error: ApiError): void {
    this.problem = error;
  }

  get view(): EngineView {
    const p = this.problem;
    if (p) {
      if (p.code === "unauthorized") return { kind: "signed-out" };
      if (p.kind === "network" || p.code === "network") return { kind: "unreachable", message: p.message };
      return { kind: "refused", code: p.code, message: p.message };
    }
    const r = this.report;
    if (!r) return { kind: "connecting" };
    if (r.state === "ready") return { kind: "ready" };
    if (r.state === "starting") return { kind: "starting" };
    if (r.state === "migrating") return { kind: "migrating", from: r.from, to: r.to };
    if (r.code === "catalog_damaged") return { kind: "failed", code: r.code, message: r.message, backup: r.catalog_damaged?.backup ?? null };
    return { kind: "failed", code: r.code, message: r.message };
  }
}

/**
 * The window's drag-in, as the feed last said it (UI-SPEC §0.6): a drag over the window, and the
 * drop waiting for an answer. Never a path — `DropFlow` reads those with `dropped_paths`.
 */
export class DropWatch {
  over = $state(false);
  id = $state<number | null>(null);

  heard(signal: DropSignal): void {
    this.over = signal.over;
    this.id = signal.id;
  }
}

export interface Services {
  client: Client;
  cache: QueryCache;
  mutations: Mutations;
  toasts: Toasts;
  /** Jobs whose end a screen asked to have said — kept here so it is said after that screen is gone. */
  follows: JobFollows;
  engine: EngineState;
  /** The window's drag-in, from the feed. */
  drops: DropWatch;
  /** The window's view preferences, kept by the engine (`state/prefs.svelte.ts`). */
  prefs: ViewPrefs;
  /** Ask the engine its state now (the engine screen's Retry). Resolves true when it answered. */
  probe(): Promise<boolean>;
  /** The error sink, for a failure caught outside the cache and the mutations. */
  report(error: ApiError): void;
  /** The person has read that their config was set aside: stop reporting it. */
  dismissRecovered(): void;
  /** The person confirmed restoring the damaged catalog from `file` (ADR-0041). Resolves to the
   * refusal's sentence when the engine said no, `null` once it answered with its new status. */
  restoreBackup(file: string): Promise<string | null>;
  /** Stop listening (tests; the app never does). */
  close(): void;
}

export interface ServiceOptions {
  client?: Client;
  /** The feed's options (a test's fake `EventSource`). */
  live?: LiveOptions;
}

const asApiError = (e: unknown): ApiError => (e instanceof ApiError ? e : new ApiError("internal", e instanceof Error ? e.message : String(e), 0, "client"));

export function createServices(options: ServiceOptions = {}): Services {
  const client = options.client ?? api;
  const toasts = new Toasts();
  const engine = new EngineState();
  const drops = new DropWatch();
  let probing: Promise<boolean> | null = null;

  function probe(): Promise<boolean> {
    // One at a time: a burst of failing reads asks once.
    probing ??= client
      .call("get_status", {}, { signal: new AbortController().signal })
      .then(
        (answer) => {
          const report = asStatus(answer.data);
          if (report) engine.status(report);
          else engine.blocked(new ApiError("internal", "The app's status answer was not understood.", answer.status, "decode"));
          return report !== null;
        },
        (e: unknown) => {
          engine.blocked(asApiError(e));
          return false;
        },
      )
      .finally(() => {
        probing = null;
      });
    return probing;
  }

  function report(error: ApiError): void {
    if (error.policy === "toast") toasts.error(error);
    else if (error.policy === "blocking") {
      // The engine's state, or one operation's refusal? Its own answer decides.
      void probe().then((answered) => {
        if (answered && engine.view.kind === "ready") toasts.error(error);
      });
    }
  }

  const cache = new QueryCache({ report });
  const mutations = new Mutations(cache, opUndo(client), { report });
  const feed = connectLive(cache, {
    ...options.live,
    status: (r) => engine.status(r),
    drop: (signal) => drops.heard(signal),
    // The feed cannot say why it is down (an `EventSource` error carries nothing): ask.
    down: () => void probe(),
  });

  const prefs = new ViewPrefs(
    {
      load: (signal) => client.call("get_ui_prefs", {}, { signal }).then((a) => a.data),
      save: (patch, signal) => client.call("update_ui_prefs", patch, { signal }),
    },
    // Said once, not per keystroke of a resize; the choice itself stands for this visit.
    { failed: () => toasts.show("Your view preferences could not be saved — they will last until the app closes.", { tone: "warning" }) },
  );

  /** `dismiss_config_recovered` answers the engine's status: that answer is the new report. */
  function dismissRecovered(): void {
    client.call("dismiss_config_recovered", {}, { signal: new AbortController().signal }).then(
      (answer) => {
        const next = asStatus(answer.data);
        if (next) engine.status(next);
      },
      (e: unknown) => report(asApiError(e)),
    );
  }

  /** `restore_catalog_backup` answers the engine's status once the restored catalog opened. */
  function restoreBackup(file: string): Promise<string | null> {
    return client.call("restore_catalog_backup", { file }, { signal: new AbortController().signal }).then(
      (answer) => {
        const next = asStatus(answer.data);
        if (next) engine.status(next);
        else void probe();
        return null;
      },
      (e: unknown) => {
        const error = asApiError(e);
        const why = typeof error.detail === "string" ? error.detail : null;
        return why ? `${error.message} ${why}` : error.message;
      },
    );
  }

  return {
    client,
    cache,
    mutations,
    toasts,
    follows: new JobFollows(),
    engine,
    drops,
    prefs,
    probe,
    report,
    dismissRecovered,
    restoreBackup,
    close: () => {
      feed.close();
      prefs.close();
    },
  };
}
