// Identify on the engine (UI-SPEC §3, §19; plan P7 Screens A, item 4): what the screen's owner
// needs beyond the Library's own query — the backlog's progress, the pass's controls, the cloud
// question, and the session set's other half (what was Unidentified when the screen showed it
// and no longer is).
//
// Called once, while `LibraryApp` initialises (it uses the cache's resources).
//
// **Controls the engine does not have yet** — pause and resume — are asked of the generated
// catalog (`gaps.ts` `pendingReason`): each is disabled with its reason until its operation is in
// `generated.ts`, and is then called by that name, with no flag here to flip.

import { ApiError, type Answer } from "../api/client";
import type { IdentifyProgress, LibraryBacklog } from "../api/generated";
import { frameMutations, frameResources } from "../data/frame";
import { opMutation } from "../data/mutations";
import { useResource, type ResourceSpec } from "../data/query.svelte";
import { opResource } from "../data/resources";
import { asDetail, type AssetSummary } from "../features/asset/model";
import { userStatus } from "../features/asset/present";
import { cloudQuestion } from "../features/identify/identify";
import { PENDING, pendingReason } from "./gaps";
import type { Services } from "./services.svelte";

/** A paused pass, where the engine says so. The field arrives with pause/resume; absent means "not paused". */
const isPaused = (p: IdentifyProgress | undefined): boolean => (p as { paused?: unknown } | undefined)?.paused === true;

export function useIdentify(services: Services, shown: () => boolean, page: () => { assets: readonly AssetSummary[]; index: number } | null) {
  const { client, cache, mutations, toasts } = services;
  const jobs = frameMutations(client);
  const backlog = opMutation(client, "identify_backlog", ["jobs"]);
  /** Clears the failures named so the stages try again: the catalog changes, and the lane picks them up. */
  const retryStages = opMutation(client, "retry_failed_stages", ["catalog", "jobs"]);
  let retrying = $state(false);

  /** Retry failed stages: every asset's (`null`), or these assets'. Never both, never neither. */
  async function retry(assetIds: readonly number[] | null) {
    if (retrying) return;
    retrying = true;
    try {
      const done = await attempt(() => mutations.run(retryStages, assetIds === null ? { all: true } : { asset_ids: [...assetIds] }));
      if (done) toasts.show(done.data.changed > 0 ? `Retrying ${done.data.changed} failed ${done.data.changed === 1 ? "stage" : "stages"} — it runs in the background` : "Nothing was waiting to be retried", { tone: done.data.changed > 0 ? "arcane" : "muted" });
    } finally {
      retrying = false;
    }
  }

  const progress = useResource(cache, () => (shown() ? opResource(client, "identify_progress", {}, ["catalog", "jobs"]) : null));
  const tray = useResource(cache, () => (shown() ? frameResources(client).jobs() : null));

  // ---- the session set's other half ----
  /** Where each Unidentified asset was last seen (its page), since the screen opened. Not state: a note. */
  const seen = new Map<number, number>();
  let gone = $state<number[]>([]);
  $effect(() => {
    const at = shown() ? page() : null;
    if (!at) return;
    const here = new Set(at.assets.map((a) => a.id));
    const left = [...seen].filter(([id, index]) => index === at.index && !here.has(id)).map(([id]) => id);
    for (const a of at.assets) seen.set(a.id, at.index);
    if (left.length) {
      for (const id of left) seen.delete(id);
      gone = [...new Set([...gone, ...left])];
    }
  });

  /** Those that left the backlog because they were identified — read back, never remembered. */
  const details = (ids: readonly number[]): ResourceSpec<AssetSummary[]> => ({
    key: `identify_session ${ids.join(",")}`,
    tags: ["catalog"],
    load: async (signal) => {
      const answers = await Promise.all(
        ids.map((id) =>
          client.call("asset_detail", { id }, { signal }).then(
            (a) => a,
            (e: unknown) => {
              // Removed or deleted since: simply not in the session set any more.
              if (e instanceof ApiError && e.status === 404) return null;
              throw e;
            },
          ),
        ),
      );
      const found = answers.filter((a): a is NonNullable<typeof a> => a !== null);
      const data = found.map((a) => asDetail(a.data)).filter((a) => !a.trashed && userStatus(a.status) !== "unidentified");
      return { data, gen: found.reduce<number | null>((g, a) => (a.gen === null ? g : Math.max(g ?? 0, a.gen)), null), status: 200 } satisfies Answer<AssetSummary[]>;
    },
  });
  const flipped = useResource(cache, () => (shown() && gone.length > 0 ? details(gone) : null));

  // ---- starting a pass ----
  let starting = $state(false);
  /** A run that would be billed, waiting on the person's answer. */
  let asking = $state.raw<{ question: string; library: LibraryBacklog | null } | null>(null);

  async function attempt<T>(work: () => Promise<T>): Promise<T | null> {
    try {
      return await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      else if (e.policy !== "toast") services.report(e);
      return null;
    }
  }

  async function run(library: LibraryBacklog | null) {
    starting = true;
    try {
      const done = await attempt(() => mutations.run(backlog, library ? { library_id: library.id } : {}));
      if (done) toasts.show(library ? `✦ Appraising ${library.name} — it runs in the background` : "✦ Appraising the backlog — it runs in the background", { tone: "arcane" });
    } finally {
      starting = false;
    }
  }

  /** Ask first when the run would be billed (`cloud_run_estimate`); otherwise start. */
  async function start(library: LibraryBacklog | null) {
    if (starting) return;
    starting = true;
    let question: string | null = null;
    try {
      const estimate = await attempt(() => client.call("cloud_run_estimate", {}, { signal: new AbortController().signal }));
      if (estimate === null) return; // what the run would send is not known: it is not started blind
      question = cloudQuestion(estimate.data);
    } finally {
      starting = false;
    }
    if (question) asking = { question, library };
    else await run(library);
  }

  // ---- the running pass ----
  const job = $derived(tray.data?.active.find((j) => j.kind === "identify" || j.kind === "appraise") ?? null);

  async function byName(key: "identifyPause" | "identifyResume") {
    await attempt(() => client.callByName(PENDING[key].op, {}, { signal: new AbortController().signal }));
    await cache.invalidate(["jobs"]);
  }

  return {
    get progress() {
      return progress.data;
    },
    get failure() {
      return progress.data === undefined ? (progress.error?.message ?? null) : null;
    },
    /** Assets identified since the screen opened: shown after the backlog, so results do not vanish. */
    get flipped(): readonly AssetSummary[] {
      return flipped.data ?? [];
    },
    get starting() {
      return starting;
    },
    get paused() {
      return isPaused(progress.data);
    },
    get asking() {
      return asking;
    },
    get pause() {
      return { blocked: pendingReason("identifyPause") };
    },
    get resume() {
      return { blocked: pendingReason("identifyResume") };
    },
    get stop() {
      return { blocked: job?.cancellable ? undefined : "This pass cannot be stopped from here: the app does not offer to cancel it. It is bounded, and ends by itself" };
    },
    get retrying() {
      return retrying;
    },
    retry,
    start,
    answer(yes: boolean) {
      const pending = asking;
      asking = null;
      if (yes && pending) void run(pending.library);
    },
    doPause: () => byName("identifyPause"),
    doResume: () => byName("identifyResume"),
    async doStop() {
      if (job?.cancellable) await attempt(() => mutations.run(jobs.cancel, { job_id: job.job_id }));
    },
  };
}
