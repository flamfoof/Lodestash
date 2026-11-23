<script lang="ts">
  import { ApiError } from "../api/client";
  import type { JobRow, LibraryCounts, ModelsStatus, Settings } from "../api/generated";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { alreadyListed, appraisalLines, cacheCaption, folderName, offered, scanLabel, scanLine, scanSummary, sourceLines } from "../features/onboarding/onboarding";
  import Onboarding from "../features/onboarding/Onboarding.svelte";
  import { settingsWrite } from "../features/settings/settings";
  import type { Services } from "./services.svelte";

  /**
   * First-run onboarding on the engine (UI-SPEC §1).
   *
   * **When.** Decided once, when Settings and the Library's counts are both read: the engine says
   * `skip_onboarding` is false and the catalog has no library. Dismissing it — **Open library →**,
   * **Watch progress**, **Skip setup**, Escape — writes `skip_onboarding: true` (the engine's
   * Settings, not this browser's storage), so it never opens again; nor does it once a library
   * exists. Settings → "Show the first-run setup screen" turns it back on for the next launch
   * with an empty catalog.
   *
   * **Step 1.** The rows are `unity_cache_candidates` (the Asset Store cache on disk, read-only
   * detection — no crawl), `list_sources`, and the folders chosen here. **+ Add another folder…**
   * asks the app for a folder (`pick_folder`); an app with no folder dialog (`503 unavailable` —
   * any process under a `LODESTASH_*` override, the gate's) is answered with a field for the path.
   * Nothing is written until **⌕ Scan**: then each folder is `add_source` (a job: its own scan,
   * nothing copied) and the cache, when found, `sync_unity_cache`. The appraisal switch is
   * Settings' `auto_identify` (local only); the cloud is said to be off and is not offered here —
   * it is strictly opt-in, in Settings, per kind of file. **+ Connect a Unity project…** is the
   * Connect wizard (`onconnect`); the panel steps aside while it is open (`parked`).
   *
   * **Step 2.** Each job followed to its end (`services.follows`); the bar is jobs ended over jobs
   * started, a mono line per job, and the summary from the counts the feed brings.
   */
  let {
    services,
    settings,
    counts,
    models,
    parked = false,
    onconnect,
    onidentify,
  }: {
    services: Services;
    settings: Settings | null;
    counts: LibraryCounts | null;
    models: ModelsStatus | null;
    /** The Connect wizard is open over it: the panel steps aside. */
    parked?: boolean;
    onconnect?: () => void;
    onidentify?: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts, follows } = services;
  const writes = {
    addSource: opMutation(client, "add_source", ["jobs", "catalog"]),
    syncCache: opMutation(client, "sync_unity_cache", ["jobs", "catalog"]),
    settings: opMutation(client, "update_settings", ["config"]),
  };

  /** Whether it opens this session: null until both reads have answered. */
  let decided = $state<boolean | null>(null);
  $effect(() => {
    if (decided !== null) return;
    const answer = offered(settings, counts);
    if (answer !== null) decided = answer;
  });
  let dismissed = $state(false);
  const showing = $derived(decided === true && !dismissed);

  const sources = useResource(cache, () => (showing ? opResource(client, "list_sources", {}, ["catalog"]) : null));
  const candidates = useResource(cache, () => (showing ? opResource(client, "unity_cache_candidates", {}, ["catalog", "config"]) : null));
  const sourceRows = $derived(sources.data?.sources ?? []);
  const cacheRows = $derived(candidates.data?.candidates ?? null);

  let pending = $state<string[]>([]);
  let typing = $state(false);
  let busy = $state(false);
  let step = $state<1 | 2>(1);
  /** Step 2: each job started, by id, with its line; `ended` once its end was heard. */
  let started = $state<{ id: string; label: string; row: JobRow | null }[]>([]);

  const rows = $derived(sourceLines(sourceRows, cacheRows ?? [], pending));
  const lines = $derived(appraisalLines(settings, models));

  async function write(patch: Partial<Settings>): Promise<boolean> {
    if (!settings) return false;
    try {
      await mutations.run(writes.settings, settingsWrite(settings, patch));
      return true;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      toasts.error(e);
      return false;
    }
  }

  /** For good: the engine keeps that it was dismissed. */
  function dismiss() {
    if (dismissed) return;
    dismissed = true;
    void write({ skip_onboarding: true });
  }

  function addPath(path: string) {
    if (alreadyListed(path, sourceRows, pending)) {
      toasts.show(`${folderName(path)} is listed already`, { tone: "muted" });
      return;
    }
    pending = [...pending, path];
  }

  async function addFolder() {
    let path: string | null | undefined;
    try {
      path = (await client.call("pick_folder", { title: "Add a folder of assets" }, { signal: new AbortController().signal })).data.path;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      // No folder dialog here (a window-less app, a profile override): the path is typed.
      if (e.code === "unavailable" || e.status === 503) typing = true;
      else services.report(e);
      return;
    }
    if (path) addPath(path);
  }

  async function scan() {
    if (busy) return;
    busy = true;
    const asks: { label: string; run: () => Promise<{ data: { job_id: string } }> }[] = [
      ...pending.map((path) => ({ label: `Scan ${folderName(path)}`, run: () => mutations.run(writes.addSource, { path }) })),
      ...((cacheRows?.length ?? 0) > 0 ? [{ label: "Sync the Unity Asset Store cache", run: () => mutations.run(writes.syncCache, {}) }] : []),
    ];
    const jobs: { id: string; label: string; row: JobRow | null }[] = [];
    for (const ask of asks) {
      try {
        const answer = await ask.run();
        jobs.push({ id: answer.data.job_id, label: ask.label, row: null });
      } catch (e) {
        if (!(e instanceof ApiError)) throw e;
        jobs.push({ id: `refused:${jobs.length}`, label: ask.label, row: { job_id: "", kind: "scan", label: ask.label, origin: "user", state: "error", done: 0, total: 0, cancellable: false, error: e.message, changed: null, finished_at: null } });
      }
    }
    pending = [];
    started = jobs;
    step = 2;
    busy = false;
    for (const job of jobs) {
      if (job.row) continue;
      follows.follow(job.id, (row) => {
        started = started.map((s) => (s.id === job.id ? { ...s, row } : s));
      });
    }
  }

  const ended = $derived(started.filter((s) => s.row !== null).length);
  /** What the scans indexed, by their own count — the counts the feed brings may lag a moment. */
  const indexed = $derived(started.reduce((n, s) => n + (s.row?.state === "done" ? (s.row.changed ?? 0) : 0), 0));
  const libraries = $derived(started.filter((s) => s.row?.state === "done").length);
  const allEnded = $derived(step === 2 && ended === started.length);
  const scanView = $derived(
    step === 2
      ? {
          title: allEnded ? "Scan complete." : "Scanning your libraries…",
          progress: started.length === 0 ? 1 : ended / started.length,
          lines: started.map((s) => scanLine(s.row ?? { label: s.label, state: "running", error: null, changed: null })),
          summary: allEnded ? scanSummary(Math.max(counts?.total ?? 0, indexed), Math.max(counts?.libraries.length ?? 0, libraries), settings?.auto_identify ?? false) : null,
        }
      : null,
  );
</script>

<Onboarding
  open={showing && !parked}
  {step}
  {rows}
  caption={cacheCaption(cacheRows)}
  scanLabel={scanLabel(pending.length, cacheRows?.length ?? 0)}
  canScan={pending.length + (cacheRows?.length ?? 0) > 0}
  {typing}
  appraise={settings ? { on: settings.auto_identify, ...lines } : null}
  scan={scanView}
  {busy}
  anchored
  onopen={dismiss}
  onskip={dismiss}
  onwatch={() => {
    dismiss();
    onidentify?.();
  }}
  onscan={() => void scan()}
  onadd={() => void addFolder()}
  onaddpath={addPath}
  onremove={(path) => (pending = pending.filter((p) => p !== path))}
  onconnect={() => onconnect?.()}
  onappraise={(on) => void write({ auto_identify: on })}
/>
