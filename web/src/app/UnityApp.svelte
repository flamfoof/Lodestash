<script lang="ts">
  import { ApiError } from "../api/client";
  import type { CacheCandidate, DiscoveredPackage, PackageRow } from "../api/generated";
  import { frameResources } from "../data/frame";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { plural } from "../features/packages/packages";
  import { cacheSources } from "../features/unity/unity";
  import UnityScreen from "../screens/UnityScreen.svelte";
  import type { Services } from "./services.svelte";

  /**
   * Unity Assets on the engine (UI-SPEC §19): the cards are `package_overview`'s pinned rows; the
   * caches are `unity_cache_candidates`, the cache libraries `list_sources`. **＋ Add Unity
   * packages…** asks the app for a folder (`pick_folder`), looks in it (`discover_packages`, a job
   * the tray follows), and once that job is done lists what it found (`discovered_packages`) for
   * the person to tick; **Add** is `import_packages`. **Use as a library** is `add_source` (a job),
   * **↻ Sync cache** `sync_unity_cache` (a job), **Check again** `refresh_source_health`.
   */
  let { services, onopen }: { services: Services; onopen: (pack: PackageRow) => void } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const catalog = ["catalog"] as const;
  const writes = {
    discover: opMutation(client, "discover_packages", ["jobs"]),
    importPacks: opMutation(client, "import_packages", catalog),
    addSource: opMutation(client, "add_source", ["jobs", "catalog"]),
    syncCache: opMutation(client, "sync_unity_cache", ["jobs", "catalog"]),
    refresh: opMutation(client, "refresh_source_health", catalog),
    syncPack: opMutation(client, "sync_package", ["jobs", "catalog"]),
  };

  const overview = useResource(cache, () => opResource(client, "package_overview", {}, catalog));
  const candidates = useResource(cache, () => opResource(client, "unity_cache_candidates", {}, ["catalog", "config"]));
  const sources = useResource(cache, () => opResource(client, "list_sources", {}, catalog));
  const jobs = useResource(cache, () => frameResources(client).jobs());

  let busy = $state({ adding: false, syncing: false, checking: false, importing: false });
  /** A discovery under way: the folder, and the job to wait for. */
  let looking = $state<{ folder: string; job: string } | null>(null);
  let discovered = $state<{ folder: string; found: DiscoveredPackage[] } | null>(null);

  const signal = () => new AbortController().signal;

  /** Run a write and say a refusal; the answer, or null. */
  async function attempt<T>(work: () => Promise<T>): Promise<T | null> {
    try {
      return await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      return null;
    }
  }

  async function add() {
    busy.adding = true;
    try {
      let folder: string | null | undefined;
      try {
        folder = (await client.call("pick_folder", { title: "Where are the .unitypackage files?" }, { signal: signal() })).data.path;
      } catch (e) {
        return services.report(e as ApiError);
      }
      if (!folder) return; // cancelled
      const path = folder;
      const job = await attempt(() => mutations.run(writes.discover, { path }));
      if (!job) return;
      looking = { folder: path, job: job.data.job_id };
      toasts.show(`Looking for packages in ${path} — the tray shows how far it got`);
    } finally {
      busy.adding = false;
    }
  }

  // The discovery's job, followed in `list_jobs`: when it is done, what it found is read and listed.
  $effect(() => {
    const wait = looking;
    if (!wait || !jobs.data) return;
    const row = [...jobs.data.active, ...jobs.data.recent].find((j) => j.job_id === wait.job);
    if (!row || !["done", "error", "cancelled"].includes(row.state)) return;
    looking = null;
    if (row.state === "error") toasts.show(row.error ?? "The search for packages failed", { tone: "danger" });
    if (row.state !== "done") return;
    void attempt(() => client.call("discovered_packages", { path: wait.folder }, { signal: signal() })).then((answer) => {
      if (answer) discovered = { folder: wait.folder, found: answer.data.packages };
    });
  });

  async function importPacks(folder: string, packs: DiscoveredPackage[]) {
    busy.importing = true;
    try {
      const done = await attempt(() => mutations.run(writes.importPacks, { path: folder, packs: packs.map((p) => ({ abs_path: p.abs_path })) }));
      if (!done) return;
      discovered = null;
      toasts.show(`Added ${plural(packs.length, "package")} — each is its own library`, { tone: "success" });
    } finally {
      busy.importing = false;
    }
  }

  async function useCache(candidate: CacheCandidate) {
    if (await attempt(() => mutations.run(writes.addSource, { path: candidate.path }))) toasts.show(`Adding ${candidate.path} as a library — the tray shows the scan`);
  }

  async function syncCache() {
    busy.syncing = true;
    try {
      if (await attempt(() => mutations.run(writes.syncCache, {}))) toasts.show("Re-reading the Asset Store cache — the tray shows the scan");
    } finally {
      busy.syncing = false;
    }
  }

  async function check() {
    busy.checking = true;
    try {
      if (await attempt(() => mutations.run(writes.refresh, {}))) toasts.show("Checked where each cache library is", { tone: "muted" });
    } finally {
      busy.checking = false;
    }
  }

  /** ↻ Sync on a card: `sync_package`, a job that re-reads that pack's archive; the tray follows it. */
  async function syncPack(pack: PackageRow) {
    const done = await attempt(() => mutations.run(writes.syncPack, { package_id: pack.id }));
    if (done) toasts.show(`Re-reading ${pack.name} — the tray shows how far it got`);
  }
</script>

<UnityScreen
  packages={overview.data?.packages ?? []}
  loading={overview.data === undefined && overview.error === null}
  failure={overview.data === undefined ? (overview.error?.message ?? null) : null}
  candidates={candidates.data?.candidates ?? (candidates.error ? [] : null)}
  caches={cacheSources(sources.data?.sources ?? [])}
  busy={{ ...busy, adding: busy.adding || looking !== null }}
  {discovered}
  onadd={() => void add()}
  onopen={(pack) => onopen(pack)}
  onsync={(pack) => void syncPack(pack)}
  onsynccache={() => void syncCache()}
  onusecache={(c) => void useCache(c)}
  oncheck={() => void check()}
  onimport={(folder, packs) => void importPacks(folder, packs)}
  oncloseimport={() => (discovered = null)}
  onretry={() => void overview.refetch()}
/>
