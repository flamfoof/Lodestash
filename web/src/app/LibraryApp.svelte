<script lang="ts">
  import { ApiError } from "../api/client";
  import { firstPage, libraryMutations, libraryResources, nextPage, pageCount, pageFor, prevPage, queryArgs, type PageState } from "../data/library";
  import { useResource } from "../data/query.svelte";
  import { stableKey } from "../data/resources";
  import { untypedResources } from "../data/untyped";
  import type { AssetIntent } from "../features/asset/actions";
  import { thresholdsOf, type AssetSummary, type PackageRef } from "../features/asset/model";
  import { engineLabel } from "../features/asset/present";
  import type { Constraints, ShellAxis } from "../features/filters/active";
  import { NO_FILTERS, type LibraryFilters } from "../features/filters/filters";
  import Inspector from "../features/inspector/Inspector.svelte";
  import InspectorTab from "../features/inspector/InspectorTab.svelte";
  import type { LibraryView } from "../features/library/view";
  import StagingTray from "../features/staging/StagingTray.svelte";
  import LibraryScreen from "../screens/LibraryScreen.svelte";
  import { Player } from "../state/player.svelte";
  import { clampPerPage, loadPrefs, savePrefs } from "../state/prefs";
  import { Selection } from "../state/selection.svelte";
  import { ConfirmDialog, EmptyState, Spinner } from "../ui";
  import { keymap } from "./keymap.svelte";
  import type { Services } from "./services.svelte";
  import Shell from "./Shell.svelte";
  import { CATEGORIES, NAV, type Category, type NavId, type SearchMode, type ShellData, type StatusFacet } from "./shell";

  /*
   * The Library on the engine (plan P6 Task 6.8) — what `gallery/LibrarySpecimen.svelte` is on the
   * fixture. It owns the **view state** (the search box, the tabs and facets, ⚑, ★, the sort, the
   * page, what is selected and what Quick Look shows) and nothing else: every piece of server data
   * is a resource read through the cache, every change a mutation, and the change feed is what
   * brings a write — this window's, another window's, an agent's — back onto the screen. No copy
   * of an asset is kept here.
   *
   * What the API cannot do yet is not stood in for: those actions arrive already disabled, with
   * their reason, through `actions.ts` (`app/gaps.ts`).
   */
  let { services }: { services: Services } = $props();

  // The services are the app's one instance of each; they never change under a mounted screen.
  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = libraryResources(client);
  const untyped = untypedResources(client);
  const writes = libraryMutations(client);
  const prefs = loadPrefs();
  const selection = new Selection();
  const player = new Player({ failed: (_id, why) => toasts.show(`This sound could not be played: ${why}.`, { tone: "danger" }) });

  // ---- view state ----
  let route = $state<NavId>("library");
  let mode = $state<SearchMode>("tags");
  let query = $state("");
  let category = $state<Category>("all");
  let status = $state<StatusFacet>("all");
  let library = $state("all");
  let pack = $state<PackageRef | null>(null);
  let filters = $state<LibraryFilters>(NO_FILTERS);
  let view = $state<LibraryView>(prefs.view);
  let perPage = $state(prefs.perPage);
  let paging = $state.raw<PageState>(firstPage(""));
  let nudgeDismissed = $state(false);
  let quickLook = $state<number | null>(null);
  let trayOpen = $state(false);
  /** The assets a Remove is waiting on the person's answer for. */
  let removing = $state<readonly number[] | null>(null);

  // ---- server data: resources, nothing kept ----
  const counts = useResource(cache, () => reads.counts());
  const settings = useResource(cache, () => reads.settings());
  const traitLibrary = useResource(cache, () => reads.traits());
  const tray = useResource(cache, () => reads.tray());
  const collections = useResource(cache, () => untyped.collections());
  const tagCounts = useResource(cache, () => untyped.tagCounts());

  const base = $derived(queryArgs({ query, mode, category, status, library, packageId: pack?.id ?? null, filters, favoritesOnly: view.favoritesOnly, sort: view.sort }));
  /** Names the result being paged: a cursor belongs to one query at one page size. */
  const resultKey = $derived(stableKey({ ...base, limit: perPage }));
  const at = $derived(pageFor(paging, resultKey));
  const page = useResource(cache, () => reads.page({ ...base, limit: perPage, cursor: at.cursors[at.index] ?? undefined }));

  // While the next page (or the next query) is on its way the grid keeps showing the last answer
  // rather than blinking empty. It is only ever a stand-in for an answer not here yet: the moment
  // the resource has data, that is what is drawn.
  let previous = $state.raw<typeof page.data>(undefined);
  $effect(() => {
    if (page.data) previous = page.data;
  });
  // A result that failed has no stand-in: an older answer under a newer question would be a lie.
  const result = $derived(page.data ?? (page.error ? undefined : previous));
  const assets = $derived(result?.assets ?? []);
  const pages = $derived(pageCount(result?.total ?? 0, perPage));

  $effect(() => {
    // A cursor the engine no longer accepts, or a page emptied by a Remove: start again / step back.
    if (page.error?.code === "invalid_cursor") paging = firstPage(resultKey);
    else if (page.data && page.data.assets.length === 0 && at.index > 0) paging = prevPage(at);
  });

  const detail = useResource(cache, () => (selection.lead === null ? null : reads.detail(selection.lead)));
  /** The inspector describes the lead — and only once its own detail has answered. */
  const inspected = $derived(detail.data && detail.data.id === selection.lead ? detail.data : null);

  const peeked = $derived(quickLook === null ? null : (assets.find((a) => a.id === quickLook) ?? null));
  const wave = useResource(cache, () => (peeked?.media_type === "audio" ? reads.waveform(peeked.id, 30) : null));

  const project = $derived(tray.data?.project ?? null);
  const thresholds = $derived(settings.data ? thresholdsOf(settings.data) : null);

  // View state the frame's owner keeps: which asset the inspector last described — what its edge
  // tab reopens (UI-SPEC §13), while the page still shows it.
  let lastInspected = $state<number | null>(null);
  $effect(() => {
    if (selection.lead !== null) lastInspected = selection.lead;
  });
  const reopenable = $derived(assets.find((a) => a.id === lastInspected) ?? null);

  // ---- the shell ----
  const shell = $derived.by((): ShellData => {
    const c = counts.data;
    const total = c?.total ?? 0;
    return {
      route,
      badges: { identify: c?.unidentified ?? 0, duplicates: c?.duplicate_groups ?? 0, trash: c?.trashed ?? 0 },
      mode,
      query,
      category,
      health: { identified: (c?.identified ?? 0) + (c?.confirmed ?? 0), total },
      project: project ? { name: project.name, engine: engineLabel(project.engine), color: project.color ?? undefined } : null,
      // No operation answers the inference device yet (an API gap): the chip is not drawn.
      device: null,
      status: { value: status, counts: { all: total, unidentified: c?.unidentified ?? 0, identified: c?.identified ?? 0, confirmed: c?.confirmed ?? 0 } },
      libraries: {
        value: library,
        options: [{ id: "all", label: "All libraries", count: total }, ...(c?.libraries ?? []).map((l) => ({ id: String(l.id), label: l.name, count: l.count }))],
      },
    };
  });

  const libraryChoice = $derived(shell.libraries.options.find((o) => o.id === library && o.id !== "all"));
  const tab = $derived(CATEGORIES.find((c) => c.value === category && c.value !== "all"));
  const constraints = $derived<Constraints>({
    query,
    category: tab ? { id: tab.value as Exclude<Category, "all">, label: tab.label } : undefined,
    status: status === "all" ? undefined : status,
    library: libraryChoice ? { id: libraryChoice.id, name: libraryChoice.label } : undefined,
    pack: pack ? { id: pack.id, name: pack.name } : undefined,
  });

  function unconstrain(axis: ShellAxis) {
    if (axis === "query") query = "";
    else if (axis === "type") category = "all";
    else if (axis === "status") status = "all";
    else if (axis === "library") library = "all";
    else if (axis === "pack") pack = null;
  }

  /** The reset the sidebar's Library row performs (UI-SPEC §0.2). */
  function clearFilters() {
    query = "";
    category = "all";
    status = "all";
    library = "all";
    pack = null;
    filters = NO_FILTERS;
    view = { ...view, favoritesOnly: false };
  }

  function navigate(id: NavId) {
    if (id === "library" && route === "library") clearFilters();
    route = id;
  }

  function setView(patch: Partial<LibraryView>) {
    view = { ...view, ...patch };
    savePrefs({ view, perPage });
  }

  function setPerPage(next: number) {
    perPage = clampPerPage(next);
    savePrefs({ view, perPage });
  }

  function step(dir: 1 | -1) {
    paging = dir === 1 ? nextPage(at, page.data?.next_cursor) : prevPage(at);
  }

  /** Showing another asset, or none, stops what was playing: one sound at a time (UI-SPEC §13.2). */
  function showQuickLook(id: number | null) {
    if (id !== quickLook) player.stop();
    quickLook = id;
  }

  // ---- carrying intents out ----

  const plural = (n: number, one: string) => `${n} ${n === 1 ? one : `${one}s`}`;
  const named = (ids: readonly number[]) => (ids.length === 1 ? (assets.find((a) => a.id === ids[0])?.name ?? "1 asset") : plural(ids.length, "asset"));

  /**
   * Run a write and say how it went. The cache and the mutations already report what is a toast
   * or the engine's state; what reaches here unreported is a refusal with no form beside it to
   * show it in, so it is said as a toast too. Resolves to the write's answer, or null.
   */
  async function attempt<T>(work: () => Promise<T>): Promise<T | null> {
    try {
      return await work();
    } catch (e) {
      if (e instanceof ApiError) {
        if (e.policy === "inline") toasts.error(e);
        return null;
      }
      throw e;
    }
  }

  async function undo(opId?: number) {
    const done = await attempt(() => mutations.undo(opId));
    toasts.show(done ? "Undone" : "Nothing to undo", { tone: done ? "gold" : "muted" });
  }

  async function redo() {
    const done = await attempt(() => mutations.redo());
    toasts.show(done ? "Redone" : "Nothing to redo", { tone: done ? "gold" : "muted" });
  }

  const undoable = (opId: number | null) => (opId === null ? undefined : { label: "Undo", run: () => void undo(opId) });

  async function remove(ids: readonly number[]) {
    const what = named(ids);
    const done = await attempt(() => mutations.run(writes.remove, { asset_ids: [...ids] }));
    if (done) toasts.show(`Removed ${what} — in the Trash, files untouched`, { action: undoable(done.opId) });
  }

  async function tagWrite(ids: readonly number[], value: string, on: boolean) {
    const done = await attempt(() => mutations.run(on ? writes.tag : writes.untag, { asset_ids: [...ids], value }));
    if (done) toasts.show(`${on ? "Added" : "Removed"} "${value}" ${on ? "to" : "from"} ${named(ids)}`, { action: undoable(done.opId) });
  }

  /** A desktop action (reveal, open): asked of the app, which does it on the person's screen. */
  async function desktop(name: "reveal_asset" | "open_asset", id: number) {
    try {
      await client.call(name, { id }, { signal: new AbortController().signal });
    } catch (e) {
      services.report(e as ApiError);
    }
  }

  async function copy(text: string, what: string) {
    try {
      await navigator.clipboard.writeText(text);
      toasts.show(`Copied ${what}`);
    } catch {
      toasts.show("The clipboard is not available to this window", { tone: "warning" });
    }
  }

  async function copyPaths(ids: readonly number[]) {
    const paths: string[] = [];
    for (const id of ids) {
      const res = await cache.fetch(reads.detail(id));
      if (res.data?.abs_path) paths.push(res.data.abs_path);
    }
    if (paths.length === 0) toasts.show("No file of its own to point at: the asset is inside a pack, or its drive is away", { tone: "warning" });
    else await copy(paths.join("\n"), plural(paths.length, "path"));
  }

  async function carryOut(intent: AssetIntent) {
    const ids = intent.ids;
    const first = assets.find((a) => a.id === ids[0]) ?? tray.data?.assets.find((a) => a.id === ids[0]);
    switch (intent.action) {
      case "quick-look":
        return showQuickLook(ids[0]);
      case "play":
        return first && player.toggle(first.id, first.file_url);
      case "favorite": {
        const on = intent.on ?? true;
        const done = await attempt(() => mutations.run(writes.favorite, { asset_ids: [...ids], on }));
        if (done) toasts.show(on ? `★ Added ${named(ids)} to Favorites` : `Removed ${named(ids)} from Favorites`);
        return;
      }
      case "stage": {
        // `stage_asset` takes one asset; unstaging has no operation and never reaches here (gaps.ts).
        const what = named(ids);
        for (const asset_id of ids) if (!(await attempt(() => mutations.run(writes.stage, { asset_id })))) return;
        toasts.show(`⟡ Staged ${what}${project ? ` → ${project.name}` : ""}`);
        return;
      }
      case "trash":
        // Settings → "Ask before moving assets to Trash" (UI-SPEC §11).
        if (settings.data?.confirm_before_trash) removing = ids;
        else await remove(ids);
        return;
      case "restore": {
        const done = await attempt(() => mutations.run(writes.restore, { asset_ids: [...ids] }));
        if (done) toasts.show(`Restored ${named(ids)}`);
        return;
      }
      case "tag-add":
      case "tag-remove":
        return intent.tag ? tagWrite(ids, intent.tag, intent.action === "tag-add") : undefined;
      case "reveal":
        return desktop("reveal_asset", ids[0]);
      case "open-default":
        return desktop("open_asset", ids[0]);
      case "copy-name":
        return copy(ids.map((id) => assets.find((a) => a.id === id)?.name ?? "").join("\n"), plural(ids.length, "name"));
      case "copy-path":
        return copyPaths(ids);
      default:
        // Every other action is disabled with its reason before it can be asked for (gaps.ts).
        toasts.show(`${intent.action} is not available yet`, { tone: "muted" });
    }
  }

  async function setCollection(collection_id: number, on: boolean) {
    const lead = selection.lead;
    if (lead === null) return;
    const name = collections.data?.find((c) => c.id === collection_id)?.name ?? "the collection";
    const done = await attempt(() => mutations.run(on ? writes.collect : writes.uncollect, { collection_id, asset_ids: [lead] }));
    if (done) toasts.show(on ? `Added to ${name}` : `Removed from ${name}`);
  }

  async function setDestination(dest_subfolder: string) {
    if (!project || dest_subfolder === (project.dest_subfolder ?? "")) return;
    const done = await attempt(() => mutations.run(writes.project, { project_id: project.id, dest_subfolder }));
    if (done) toasts.show(`${project.name} imports into Assets/${done.data.dest_subfolder ?? "…"}/`);
  }

  function openAsset(id: number) {
    if (assets.some((a) => a.id === id)) selection.moveTo(id);
    else toasts.show("That asset is not on this page — clear a filter or page to it", { tone: "muted" });
  }

  function seek(seconds: number) {
    if (peeked) player.seek(peeked.id, peeked.file_url, seconds);
  }

  // Ctrl/Cmd-Z and Shift-Z (UI-SPEC §0.4): this person's own writes, by op id.
  $effect(() => {
    const off = [keymap.bind("Mod+z", () => void undo()), keymap.bind("Mod+Shift+z", () => void redo())];
    return () => off.forEach((unbind) => unbind());
  });

  const here = $derived(NAV.find((n) => n.id === route));
</script>

{#snippet panel()}
  {#if inspected}
    <Inspector
      asset={inspected}
      collections={collections.data ?? []}
      traits={traitLibrary.data?.traits ?? []}
      {project}
      anchored
      onintent={carryOut}
      onclose={() => (selection.lead = null)}
      oncollection={setCollection}
      onaddtag={(name) => selection.lead !== null && void tagWrite([selection.lead], name, true)}
      onopenasset={openAsset}
      onsearchtag={(tag) => (query = tag)}
      onpack={(p) => (pack = p)}
    />
  {:else if selection.lead === null}
    <InspectorTab last={reopenable} anchored onreopen={() => reopenable && selection.moveTo(reopenable.id)} />
  {/if}
{/snippet}

<Shell
  data={shell}
  gridSize={view.size}
  inspector={route === "library" ? panel : undefined}
  inspectorOpen={selection.lead !== null}
  onnavigate={navigate}
  onmode={(m) => (mode = m)}
  onquery={(q) => (query = q)}
  oncategory={(c) => (category = c)}
  onstatus={(s) => (status = s)}
  onlibrary={(l) => (library = l)}
>
  {#if route !== "library"}
    <EmptyState icon={here?.icon ?? "nav-library"} title="{here?.label ?? 'This screen'} is not rebuilt yet" line="The Library is the first screen on the new engine API; the others follow (v2 plan P7)." />
  {:else if !thresholds}
    <!-- The size tiers are the person's (Settings): no card is drawn until they are known. -->
    <div class="waiting"><Spinner label="Loading the library" size="24" /></div>
  {:else}
    <LibraryScreen
      {assets}
      count={result?.total ?? 0}
      total={counts.data?.total ?? 0}
      scope={pack?.name ?? libraryChoice?.label ?? "all libraries"}
      unidentified={counts.data?.unidentified ?? 0}
      {nudgeDismissed}
      {view}
      {filters}
      traitOptions={tagCounts.data ?? []}
      {constraints}
      favoriteCount={counts.data?.favorites ?? 0}
      {selection}
      {project}
      traits={traitLibrary.data?.traits ?? []}
      {thresholds}
      {quickLook}
      playback={player.current}
      peaks={wave.data?.peaks ?? null}
      pager={{ page: at.index + 1, pages, perPage, busy: page.data === undefined }}
      loading={result === undefined && page.error === null}
      failure={result === undefined ? (page.error?.message ?? null) : null}
      onretry={() => void page.refetch()}
      onpage={step}
      onperpage={setPerPage}
      onintent={carryOut}
      onquicklook={showQuickLook}
      onseek={seek}
      onview={setView}
      onfilterschange={(next) => (filters = next)}
      onunconstrain={unconstrain}
      onclearfilters={clearFilters}
      onidentify={() => navigate("identify")}
      ondismissnudge={() => (nudgeDismissed = true)}
      onpack={(p: PackageRef) => (pack = p)}
      onsearchtag={(tag) => (query = tag)}
    />
  {/if}
</Shell>

{#if route === "library"}
  <StagingTray
    items={tray.data?.assets ?? ([] as AssetSummary[])}
    fileCount={tray.data?.closure.files}
    missing={tray.data?.closure.missing ?? 0}
    {project}
    open={trayOpen}
    onintent={carryOut}
    ondest={setDestination}
    onopen={(next) => (trayOpen = next)}
  />
{/if}

<ConfirmDialog
  open={removing !== null}
  title="Remove from the library?"
  message={removing ? `${named(removing)} will leave the library and wait in the Trash. The file${removing.length === 1 ? " is" : "s are"} not touched, and Undo brings ${removing.length === 1 ? "it" : "them"} back.` : ""}
  confirmLabel="Remove"
  destructive
  onconfirm={() => {
    const ids = removing;
    removing = null;
    if (ids) void remove(ids);
  }}
  oncancel={() => (removing = null)}
/>

<style>
  /* Placement only. */
  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }
</style>
