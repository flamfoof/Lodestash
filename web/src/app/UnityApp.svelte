<script lang="ts">
  import { ApiError } from "../api/client";
  import type { CacheCandidate, DiscoveredPackage, PackageRow, PackEntry } from "../api/generated";
  import { media } from "../api/media";
  import { frameResources, jobResult } from "../data/frame";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { plural } from "../features/packages/packages";
  import { addedLine, audible, cacheSources, entryPlace, ENTRY_PAGE, hasHierarchy, readableText, syncLine } from "../features/unity/unity";
  import { engineMeshes } from "../features/viewer3d/source";
  import UnityScreen from "../screens/UnityScreen.svelte";
  import { entryKey, type Player } from "../state/player.svelte";
  import type { Services } from "./services.svelte";

  /**
   * What a finished ↻ Sync found, as its second toast. It is run by the
   * app's follow (`services.follows`), possibly after this screen has unmounted, so it closes over
   * nothing of the component — only the app's services.
   */
  async function saySynced(services: Services, job_id: string, name: string) {
    try {
      const result = await jobResult(services.client, "sync_package", job_id, new AbortController().signal);
      if (!result) return;
      const said = syncLine(name, result);
      services.toasts.show(said.line, { tone: said.changed ? "gold" : "success" });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      services.report(e);
    }
  }

  /**
   * What a finished ⇢ Add to project did (`EntriesImported`, its typed result), as a toast; and,
   * when it handed assets to the import, that import's own end (`import_job_id`, done once its
   * files are copied in, or the Unity plugin acks — UI-SPEC §16.3) — followed by the app too, so
   * neither is lost by leaving the screen.
   */
  async function sayAdded(services: Services, job_id: string, name: string, project: string, skipped: (guids: readonly string[]) => void) {
    try {
      const result = await jobResult(services.client, "import_package_entries", job_id, new AbortController().signal);
      if (!result) return;
      skipped(result.not_importable_guids ?? []);
      const said = addedLine(name, project, result);
      services.toasts.show(said.line, { tone: said.tone });
      const imported = result.import_job_id;
      if (!imported) return;
      services.follows.follow(imported, (job) => {
        if (job.state === "error") services.toasts.show(`The import into ${project} failed: ${job.error ?? "the app did not say why"}`, { tone: "danger" });
        else if (job.state === "done") services.toasts.show(`${project} took what ${name} brought — the import is recorded`, { tone: "success" });
      });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      services.report(e);
    }
  }

  /**
   * Unity Assets on the engine (UI-SPEC §19): the cards are `package_overview`'s pinned rows; the
   * caches are `unity_cache_candidates`, the cache libraries `list_sources`. **＋ Add Unity
   * packages…** asks the app for a folder (`pick_folder`), looks in it (`discover_packages`, a job
   * the tray follows), and once that job is done lists what it found (`discovered_packages`) for
   * the person to tick; **Add** is `import_packages`. **Use as a library** is `add_source` (a job),
   * **↻ Sync cache** `sync_unity_cache` (a job), **Check again** `refresh_source_health`.
   * **Open →** opens the pack's browser here: `package_entries`, and **Extract selected** is
   * `extract_package_entries` (a job); its **Browse in Library →** is `onopen`. The entry shown
   * in its preview pane reads `package_entry_dependencies` (⇢ Add to project's count) and, for a
   * sound, `package_entry_waveform` — for a prefab `package_entry_hierarchy`, for a script or a text
   * file `package_entry_text` (designs 9); **⇢ Add to project** is `import_package_entries` into the
   * active project (`list_projects`), a job the app follows to its typed result. A shown sound's
   * ▶ plays it out of the archive (`package_entry_audio`) on the app's one `player` — one sound at
   * a time, the Library's included; closing the pane or the pack stops it.
   */
  let {
    services,
    player = null,
    onopen,
  }: {
    services: Services;
    /** The app's one player (UI-SPEC §13.2); none: the pane's ▶ is not drawn as playing. */
    player?: Player | null;
    onopen: (pack: PackageRow) => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts, follows } = services;
  /** Where an orbitable model entry is read from (designs 11): the engine's byte routes, by its asset. */
  const meshes = engineMeshes(client);
  const catalog = ["catalog"] as const;
  const writes = {
    discover: opMutation(client, "discover_packages", ["jobs"]),
    importPacks: opMutation(client, "import_packages", catalog),
    addSource: opMutation(client, "add_source", ["jobs", "catalog"]),
    syncCache: opMutation(client, "sync_unity_cache", ["jobs", "catalog"]),
    refresh: opMutation(client, "refresh_source_health", catalog),
    syncPack: opMutation(client, "sync_package", ["jobs", "catalog"]),
    extractEntries: opMutation(client, "extract_package_entries", ["jobs", "catalog"]),
    addEntries: opMutation(client, "import_package_entries", ["jobs", "catalog"]),
  };

  /**
   * The pack open in the browser (**Open →**): the folder its list is narrowed to and the page
   * shown. Its rail is the whole archive's folders — `package_entries`' first page with no folder
   * (`limit: 1`: only its `folders` and `total` are used); its list is that folder's page
   * (`offset`, `next_offset`). Both are re-read on a catalog change: a sync or an extraction
   * records what changed.
   */
  let openId = $state<number | null>(null);
  let folder = $state<string | null>(null);
  let offset = $state(0);
  const tree = useResource(cache, () => (openId === null ? null : opResource(client, "package_entries", { package_id: openId, limit: 1 }, catalog)));
  const entries = useResource(cache, () =>
    openId === null ? null : opResource(client, "package_entries", { package_id: openId, folder, offset, limit: ENTRY_PAGE }, catalog),
  );
  let extracting = $state(false);
  /** A sound entry's waveform in the 300 px preview pane: the bars that fit it (8 px and a 3 px gap each). */
  const WAVE_BARS = 24;
  let adding = $state(false);
  /** The entry the browser's preview pane shows: what it needs from the archive, and a sound's waveform, are read for it. */
  let shown = $state<PackEntry | null>(null);
  const deps = useResource(cache, () =>
    openId === null || shown === null ? null : opResource(client, "package_entry_dependencies", { package_id: openId, guid: shown.guid }, catalog),
  );
  const wave = useResource(cache, () =>
    openId === null || shown === null || !audible(shown) ? null : opResource(client, "package_entry_waveform", { package_id: openId, guid: shown.guid, bars: WAVE_BARS }, catalog),
  );
  /** What a shown prefab or text file says, read from the archive (designs 9). */
  const hierarchy = useResource(cache, () =>
    openId === null || shown === null || !hasHierarchy(shown) ? null : opResource(client, "package_entry_hierarchy", { package_id: openId, guid: shown.guid }, catalog),
  );
  const text = useResource(cache, () =>
    openId === null || shown === null || !readableText(shown) ? null : opResource(client, "package_entry_text", { package_id: openId, guid: shown.guid }, catalog),
  );
  /** ⇢ Add to project's destination: the active project (`list_projects`). */
  const projects = useResource(cache, () => frameResources(client).projects());
  const activeProject = $derived(projects.data?.projects.find((p) => p.is_active) ?? null);

  function browse(pack: PackageRow | null) {
    openId = pack?.id ?? null;
    folder = null;
    offset = 0;
    show(null);
  }

  /** The pane shows `entry` (null: closed): a pack entry's sound playing for another stops. */
  function show(entry: PackEntry | null) {
    const playing = player?.current?.id;
    if (typeof playing === "string" && playing.startsWith("entry:") && (openId === null || entry === null || playing !== entryKey(openId, entry.guid))) player?.stop();
    shown = entry;
  }

  const overview = useResource(cache, () => opResource(client, "package_overview", {}, catalog));
  const browsingPack = $derived(openId === null ? null : (overview.data?.packages.find((p) => p.id === openId) ?? null));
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

  /**
   * ↻ Sync on a card: `sync_package`, a job that re-reads that pack's archive; the tray follows it.
   * Once it is done its typed result (`PackSynced`, `{entries, added, gone}`) is a second toast.
   * The follow is the app's (`services.follows`), not this screen's: leaving Unity Assets before
   * the job ends does not lose the toast. Asking again while it runs answers the same job, followed once.
   */
  async function syncPack(pack: PackageRow) {
    const done = await attempt(() => mutations.run(writes.syncPack, { package_id: pack.id }));
    if (!done) return;
    toasts.show(`Re-reading ${pack.name} — the tray shows how far it got`);
    const name = pack.name;
    follows.follow(done.data.job_id, (job) => {
      if (job.state === "error") toasts.show(`Syncing ${name} failed: ${job.error ?? "the app did not say why"}`, { tone: "danger" });
      else if (job.state === "done") void saySynced(services, job.job_id, name);
    });
  }

  /**
   * ⇢ Add to project: `import_package_entries` — the entry with what it needs from the archive,
   * extracted where it is not yet and handed to the import of the active project. A job the tray
   * follows; its result is said by the app's follow (`sayAdded`), even after this screen is left.
   */
  /**
   * Entries an ⇢ Add to project could not carry, by pack — their rows in the browser say so for the
   * rest of this visit (`EntriesImported.not_importable_guids`; designs 8 §4).
   */
  let notImportable = $state<Record<number, readonly string[]>>({});
  function markNotImportable(packId: number, guids: readonly string[]) {
    if (guids.length === 0) return;
    notImportable = { ...notImportable, [packId]: [...new Set([...(notImportable[packId] ?? []), ...guids])] };
  }

  async function addToProject(pack: PackageRow, entry: PackEntry) {
    const project = activeProject;
    if (!project) return; // the button is disabled, saying why
    adding = true;
    try {
      const done = await attempt(() => mutations.run(writes.addEntries, { package_id: pack.id, guids: [entry.guid], project_id: project.id }));
      if (!done) return;
      const name = entryPlace(entry).name;
      toasts.show(`Adding ${name} to ${project.name} — what it needs is extracted from the archive first; the tray follows it`);
      follows.follow(done.data.job_id, (job) => {
        if (job.state === "error") toasts.show(`Adding ${name} to ${project.name} failed: ${job.error ?? "the app did not say why"}`, { tone: "danger" });
        else if (job.state === "cancelled") toasts.show(`Adding ${name} to ${project.name} was stopped`, { tone: "muted" });
        else if (job.state === "done") void sayAdded(services, job.job_id, name, project.name, (guids) => markNotImportable(pack.id, guids));
      });
    } finally {
      adding = false;
    }
  }

  /**
   * Extract selected: only those entries into the workspace — a job in the same queue as a
   * whole-pack unpack. Long work is a row, not a toast (designs 2 §13): the jobs dock shows it.
   */
  async function extractEntries(pack: PackageRow, guids: string[]) {
    if (guids.length === 0) return;
    extracting = true;
    try {
      await attempt(() => mutations.run(writes.extractEntries, { package_id: pack.id, guids }));
    } finally {
      extracting = false;
    }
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
  browsing={browsingPack
    ? {
        pack: browsingPack,
        tree: tree.data ? { total: tree.data.total, folders: tree.data.folders ?? [] } : null,
        entries: entries.data ?? null,
        folder,
        offset,
        error: entries.data === undefined ? (entries.error?.message ?? null) : null,
        busy: extracting,
        project: activeProject?.name ?? null,
        dependencies: shown ? { guid: shown.guid, data: deps.data ?? null, error: deps.data === undefined ? (deps.error?.message ?? null) : null } : null,
        wave: shown ? { guid: shown.guid, data: wave.data ?? null, error: wave.data === undefined ? (wave.error?.message ?? null) : null } : null,
        hierarchy: shown ? { guid: shown.guid, data: hierarchy.data ?? null, error: hierarchy.data === undefined ? (hierarchy.error?.message ?? null) : null } : null,
        text: shown ? { guid: shown.guid, data: text.data ?? null, error: text.data === undefined ? (text.error?.message ?? null) : null } : null,
        adding,
        notImportable: notImportable[browsingPack.id] ?? [],
        playback: player?.current ?? null,
      }
    : null}
  previewOf={(entry) => (browsingPack ? media.entryPreview(browsingPack.id, entry.guid) : null)}
  {meshes}
  onshowentry={(entry) => show(entry)}
  onplayentry={(entry) => browsingPack && player?.toggle(entryKey(browsingPack.id, entry.guid), media.entryAudio(browsingPack.id, entry.guid))}
  onseekentry={(entry, seconds) => browsingPack && player?.seek(entryKey(browsingPack.id, entry.guid), media.entryAudio(browsingPack.id, entry.guid), seconds)}
  onaddtoproject={(pack, entry) => void addToProject(pack, entry)}
  onopen={(pack) => browse(pack)}
  onclosepack={() => browse(null)}
  onlibrary={(pack) => onopen(pack)}
  onextract={(pack, guids) => void extractEntries(pack, guids)}
  onretryentries={() => {
    void tree.refetch();
    void entries.refetch();
  }}
  onfolder={(f) => {
    folder = f;
    offset = 0;
  }}
  onpage={(o) => (offset = o)}
  onsync={(pack) => void syncPack(pack)}
  onsynccache={() => void syncCache()}
  onusecache={(c) => void useCache(c)}
  oncheck={() => void check()}
  onimport={(folder, packs) => void importPacks(folder, packs)}
  oncloseimport={() => (discovered = null)}
  onretry={() => void overview.refetch()}
/>
