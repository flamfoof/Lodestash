<script lang="ts">
  import { untrack } from "svelte";
  import { ApiError } from "../api/client";
  import type { ExistingChoice, ExportResult, PipelineAdvisory } from "../api/generated";
  import { frameMutations } from "../data/frame";
  import { exportLine } from "../features/jobs/jobs";
  import { firstPage, libraryMutations, libraryResources, nextPage, pageFor, pagesOf, prevPage, queryArgs, tagFacet, type PageState } from "../data/library";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { stableKey } from "../data/resources";
  import { intentFor, type AssetIntent } from "../features/asset/actions";
  import { thresholdsOf, type AssetSummary, type PackageRef } from "../features/asset/model";
  import { destPath, deviceLabel, engineLabel } from "../features/asset/present";
  import CollectionsApp from "./CollectionsApp.svelte";
  import ConfigNotice from "../features/engine/ConfigNotice.svelte";
  import type { Constraints, ShellAxis } from "../features/filters/active";
  import { NO_FILTERS, type LibraryFilters } from "../features/filters/filters";
  import { aiMatches, aiUnavailable, askAi, entered, NO_SEARCH, queryOf, searchFor, searchView, switched, typed, type SearchState } from "../features/library/search";
  import Inspector from "../features/inspector/Inspector.svelte";
  import Compare, { compareWidth } from "../features/library/Compare.svelte";
  import CommandPalette from "../features/palette/CommandPalette.svelte";
  import { assetCommand, buildCommands, paletteTags } from "../features/palette/palette";
  import { engineMeshes } from "../features/viewer3d/source";
  import { folderFacets } from "../features/library/folders";
  import { FocusReporter, focusOf } from "../features/library/focus";
  import { useFolders } from "./folders.svelte";
  import InspectorTab from "../features/inspector/InspectorTab.svelte";
  import type { LibraryView } from "../features/library/view";
  import StagingTray from "../features/staging/StagingTray.svelte";
  import { doneLine, importedLine, missedAny, NO_MISSES, runLines, type ConflictChoice, type ImportMisses, type RunFacts, type TrayRun } from "../features/staging/staging";
  import FavoritesScreen from "../screens/FavoritesScreen.svelte";
  import RetargetFlow from "./RetargetFlow.svelte";
  import IdentifyScreen from "../screens/IdentifyScreen.svelte";
  import LibraryScreen from "../screens/LibraryScreen.svelte";
  import { Player } from "../state/player.svelte";
  import { Locator } from "../features/relink/locate.svelte";
  import { Selection } from "../state/selection.svelte";
  import { ConfirmDialog, EmptyState, Spinner } from "../ui";
  import DeleteFlow from "./DeleteFlow.svelte";
  import CollectFlow from "./CollectFlow.svelte";
  import TagEditFlow from "./TagEditFlow.svelte";
  import { FREE, refusal as tagRefusal, tagFor, tagKey, type TagName } from "../features/tags/tags";
  import SimilarScreen from "../screens/SimilarScreen.svelte";
  import DropFlow from "./DropFlow.svelte";
  import OnboardingFlow from "./OnboardingFlow.svelte";
  import DuplicatesApp from "./DuplicatesApp.svelte";
  import { useIdentify } from "./identifyRun.svelte";
  import JobsDock from "./JobsDock.svelte";
  import PackagesApp from "./PackagesApp.svelte";
  import SettingsApp from "./SettingsApp.svelte";
  import TraitsApp from "./TraitsApp.svelte";
  import UnityApp from "./UnityApp.svelte";
  import { keymap } from "./keymap.svelte";
  import ProjectMenu from "./ProjectMenu.svelte";
  import type { Services } from "./services.svelte";
  import Shell from "./Shell.svelte";
  import StatsApp from "./StatsApp.svelte";
  import TrashApp from "./TrashApp.svelte";
  import { CATEGORIES, NAV, type Category, type NavId, type ShellData, type StatusFacet } from "./shell";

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
  const { client, cache, mutations, toasts, prefs } = services;
  const reads = libraryResources(client);
  /** Quick Look's orbit viewport reads a model's mesh and slot textures from the engine. */
  const meshes = engineMeshes(client);
  const writes = libraryMutations(client);
  const jobs = frameMutations(client);
  const addSourceWrite = opMutation(client, "add_source", ["jobs", "catalog"]);
  // The view preferences are the engine's to keep: read once, then local state leads.
  void prefs.hydrate();
  const selection = new Selection();
  const player = new Player({ failed: (_id, why) => toasts.show(`This sound could not be played: ${why}.`, { tone: "danger" }) });
  /**
   * Quick Look's way back for an asset whose file cannot be reached (UI-SPEC §11.1): **Locate…**
   * (the one-file relink, Settings' own flow), **Relink library…** (to Settings → WATCHED
   * SOURCES, the one place a library relink is committed), **Retarget…** for an asset whose pack's
   * archive is gone (Packages' own `RetargetFlow`, UI-SPEC §14–§15) and **Copy path**.
   */
  let retargeting = $state<ReturnType<typeof RetargetFlow>>();
  let retargetBusy = $state<number[]>([]);
  const unreachable = {
    locator: new Locator({ client, mutations, relink: opMutation(client, "relink_asset", ["catalog"]), toasts, report: (e) => services.report(e) }),
    onrelinklibrary: () => toSettings("sources"),
    onretarget: (pack: { id: number; name: string }) => void retargeting?.retarget(pack),
    get retargeting() {
      return retargetBusy;
    },
    oncopypath: (path: string) => void copy(path, "the path"),
  };

  // ---- view state ----
  let route = $state<NavId>("library");
  /** The search box: its mode, its text, and what AI was asked for (`features/library/search.ts`). */
  let search = $state.raw<SearchState>({ ...NO_SEARCH, mode: prefs.searchMode });
  // The mode is remembered (FEATURES §0.2, ADR-0029): the box opens in the one last used, however
  // it was set — the toggle, an escalation to AI, a search by name. The kept mode is adopted when
  // the engine's copy arrives; every change after is written back. Only the mode: the text and
  // what AI was asked are this visit's.
  $effect(() => {
    const kept = prefs.searchMode;
    untrack(() => {
      if (search.mode !== kept) search = switched(search, kept);
    });
  });
  $effect(() => {
    const mode = search.mode;
    untrack(() => prefs.setSearchMode(mode));
  });
  let category = $state<Category>("all");
  let status = $state<StatusFacet>("all");
  let library = $state("all");
  let pack = $state<PackageRef | null>(null);
  /** A pack whose Pack stats were asked for from a pack-name link (UI-SPEC §15): Packages opens them. */
  let packStats = $state<number | null>(null);
  function showPackStats(p: PackageRef) {
    packStats = p.id;
    navigate("packages");
  }
  /** The collection a card's Browse → narrowed the Library to (UI-SPEC §6). */
  let collection = $state<{ id: number; name: string } | null>(null);
  let filters = $state<LibraryFilters>(NO_FILTERS);
  const view = $derived(prefs.view);
  const perPage = $derived(prefs.perPage);
  let paging = $state.raw<PageState>(firstPage(""));
  let nudgeDismissed = $state(false);
  let quickLook = $state<number | null>(null);
  let trayOpen = $state(false);
  /** The assets a Remove is waiting on the person's answer for. */
  let removing = $state<readonly number[] | null>(null);
  /** Edit tags… and Add to collection… (UI-SPEC §2.4a–b): each its own dialog, whoever asks. */
  let tagEditor = $state<ReturnType<typeof TagEditFlow>>();
  let collector = $state<ReturnType<typeof CollectFlow>>();
  /** Delete's one path to the Recycle Bin (ADR-0027): the danger modal, whoever asks. */
  let deletion = $state<ReturnType<typeof DeleteFlow>>();
  /** The project switcher: whether it is open, and the chip it hangs from. */
  let switcher = $state<{ open: boolean; chip: HTMLElement | null }>({ open: false, chip: null });
  /** The project menu (its Connect wizard is what onboarding's + Connect opens), and whether that wizard is open. */
  let projectMenu = $state<ReturnType<typeof ProjectMenu>>();
  let connectWizard = $state(false);

  /** The command palette (UI-SPEC §0.6): open, and the text its asset search asks for. */
  let paletteOpen = $state(false);
  let paletteText = $state("");
  /** Which Settings card a palette command jumps to, and a count so the same jump is taken twice. */
  let settingsJump = $state<{ section: string; n: number } | null>(null);

  // ---- server data: resources, nothing kept ----
  const counts = useResource(cache, () => reads.counts());
  /**
   * The libraries whose folder cannot be reached (UI-SPEC §11.1, §0.2; KANBAN R8) — the engine's
   * own source check (`list_sources`' `state`): the sidebar marks each, the Library bands each
   * until it is dismissed for the session.
   */
  const sources = useResource(cache, () => reads.sources());
  const unavailable = $derived(new Map((sources.data?.sources ?? []).filter((s) => s.state === "unavailable").map((s) => [s.id, s])));
  let bandsDismissed = $state<readonly number[]>([]);
  const unavailableBands = $derived([...unavailable.values()].filter((s) => !bandsDismissed.includes(s.id)).map((s) => ({ id: s.id, name: s.name, count: s.asset_count, path: s.root_path })));
  const settings = useResource(cache, () => reads.settings());
  const traitLibrary = useResource(cache, () => reads.traits());
  /** The namespaces the person may write a tag in — the engine's one list (`get_vocabulary`). */
  const writable = useResource(cache, () => reads.writableNamespaces());
  const tray = useResource(cache, () => reads.tray());
  const collections = useResource(cache, () => reads.collections());
  const models = useResource(cache, () => reads.models());
  // The palette's asset search: the engine's own name search, six at most, asked a moment after
  // typing stops — never while the palette is closed.
  let paletteAsk = $state("");
  $effect(() => {
    const text = paletteText;
    const t = setTimeout(() => (paletteAsk = text), 120);
    return () => clearTimeout(t);
  });
  const paletteAssets = useResource(cache, () => (paletteOpen && paletteAsk !== "" ? reads.page({ text: paletteAsk, limit: 6 }) : null));
  const tagCounts = $derived(tagFacet(counts.data));
  /** What the search box shows: a substring result, an AI result, or why AI is not running. */
  const searching = $derived(searchView(search, aiUnavailable(models.data)));
  /** The text and mode the Library's query asks with; null while AI waits for Enter or cannot run. */
  const asking = $derived(queryOf(searching));

  /** The Library-family screens: the same cards, inspector, Quick Look and tray (UI-SPEC §16.2). */
  const family = $derived(route === "library" || route === "favorites" || route === "identify");
  // Favorites and Identify each ask one fixed question — what is starred, what is still
  // Unidentified — whatever the Library is filtered by.
  // The Library asks nothing while AI search waits for Enter or has no model to run on (ADR-0029).
  /** Find similar (UI-SPEC §2.8): the Library ranked by the asset's embedding neighbours. */
  let similarTo = $state.raw<AssetSummary | null>(null);
  const finding = $derived(route === "library" && similarTo !== null);
  const similar = useResource(cache, () => (finding && similarTo ? reads.similar(similarTo.id) : null));
  // An AI result is in ranked order (UI-SPEC §2 item 2): it is asked unsorted, and the kept sort
  // waits for the next result — the toolbar draws it inert meanwhile.
  const libraryState = $derived(asking === null ? null : { query: asking.query, mode: asking.mode, category, status, library, packageId: pack?.id ?? null, collectionId: collection?.id ?? null, filters, favoritesOnly: view.favoritesOnly, sort: asking.mode === "ai" ? ("default" as const) : view.sort });
  // The Folders view (the view toggle's third stop): its tree counts by the Library's facets, and
  // its folder narrows the page — at the top no asset is listed, every one being in a library.
  const inFolders = $derived(route === "library" && view.layout === "folders" && similarTo === null);
  const folders = useFolders(cache, reads, {
    active: () => inFolders,
    facets: () => (libraryState === null ? null : folderFacets(queryArgs(libraryState))),
    place: () => prefs.folder,
    only: () => (library === "all" ? null : Number(library)),
    move: (place) => prefs.setFolder(place),
  });
  const base = $derived(
    route === "favorites"
      ? { favorites: true }
      : route === "identify"
        ? { statuses: ["unidentified"] }
        : libraryState === null || finding
          ? null
          : !inFolders
            ? queryArgs(libraryState)
            : folders.here.libraryId === null
              ? null
              : queryArgs({ ...libraryState, folder: { libraryId: folders.here.libraryId, path: folders.here.path, subtree: libraryState.query.trim() !== "" } }),
  );
  /** Names the result being paged: a cursor belongs to one query at one page size. */
  const resultKey = $derived(base === null ? "" : stableKey({ ...base, limit: perPage }));
  const at = $derived(pageFor(paging, resultKey));
  // Nothing is asked until the stored preferences are in: the first question is the right one.
  const page = useResource(cache, () => (prefs.hydrated && base !== null ? reads.page({ ...base, limit: perPage, cursor: at.cursors[at.index] ?? undefined }) : null));

  // While the next page (or the next query) is on its way the grid keeps showing the last answer
  // rather than blinking empty. It is only ever a stand-in for an answer not here yet: the moment
  // the resource has data, that is what is drawn.
  let previous = $state.raw<typeof page.data>(undefined);
  $effect(() => {
    if (page.data) previous = page.data;
  });
  // A result that failed has no stand-in: an older answer under a newer question would be a lie.
  // While nothing is asked there is no result, and no stand-in for one either.
  const result = $derived(base === null ? undefined : (page.data ?? (page.error ? undefined : previous)));
  /** An AI search is on its way: the box says "✦ sieving…". */
  const sieving = $derived(route === "library" && searching.kind === "ai" && (page.data === undefined || page.fetching) && page.error === null);
  /** The substring result for the text in the box answered, and holds nothing: Enter escalates. */
  const tagsEmpty = $derived(route === "library" && searching.kind === "tags" && searching.text !== "" && page.data !== undefined && page.data.assets.length === 0);
  // svelte-ignore state_referenced_locally
  const identify = useIdentify(
    services,
    () => route === "identify",
    () => (page.data ? { assets: page.data.assets, index: at.index } : null),
  );
  // Identify's session set: what is still Unidentified, then what was identified since it opened.
  const assets = $derived.by(() => {
    // Find similar: the engine's neighbours, nearest first, in place of a page.
    if (finding) return similar.data?.assets ?? [];
    const listed = result?.assets ?? [];
    if (route !== "identify") return listed;
    const here = new Set(listed.map((a) => a.id));
    return [...listed, ...identify.flipped.filter((a) => !here.has(a.id))];
  });
  /**
   * Appraisal follows the screen (UI-SPEC §3; KANBAN R8): while the Library is shown, the cards in
   * view and then the rest of the page go to the engine as its appraisal focus — a moment after the
   * screen settles (`FocusReporter`), and only when it changed. A UI operation; nothing is written.
   */
  const focusReporter = new FocusReporter((focus) => client.call("set_appraise_focus", focus, { signal: new AbortController().signal }));
  /** The grid's cards in view (`AssetGrid` `onviewport`); null until measured — then the page is. */
  let onScreen = $state.raw<number[] | null>(null);
  $effect(() => {
    if (route !== "library") return;
    const focus = focusOf(
      assets.map((a) => a.id),
      onScreen,
    );
    untrack(() => focusReporter.update(focus));
  });
  $effect(() => () => focusReporter.dispose());
  /** An AI ranking's match per asset (ADR-0037): its cards' and rows' `✦ NN%`, and its head. */
  const ranked = $derived(route === "library" ? aiMatches(searching, result) : null);
  // A total past the engine's count is a lower bound: so is the page count then ("Page 3 / 100+").
  const paged = $derived(pagesOf(result, at, perPage));

  $effect(() => {
    // A cursor the engine no longer accepts, or a page emptied by a Remove: start again / step back.
    if (page.error?.code === "invalid_cursor") paging = firstPage(resultKey);
    else if (page.data && page.data.assets.length === 0 && at.index > 0) paging = prevPage(at);
  });

  /**
   * An asset another screen opened the Library on (Stats' heaviest asset, a Tag Graph asset, a
   * pack's heaviest): selected once the answer to the question that names it is here. Selected at
   * once, it would be pruned by the result still shown in the meantime — the answer to the last
   * question, which need not hold it (found by the app gate: a Tag Graph asset opened after a tag).
   */
  let leadWhenShown = $state<number | null>(null);
  $effect(() => {
    const id = leadWhenShown;
    if (id === null || !page.data) return;
    leadWhenShown = null;
    if (page.data.assets.some((a) => a.id === id)) selection.moveTo(id);
  });

  const detail = useResource(cache, () => (selection.lead === null ? null : reads.detail(selection.lead)));
  /** SIMILAR IN YOUR HOARD (UI-SPEC §13 item 8): the lead's three nearest, by its own embedding. */
  const nearest = useResource(cache, () => (selection.lead === null ? null : reads.nearest(selection.lead)));

  // ---- Compare (UI-SPEC §13): two picks open it; three or four when the bulk bar is asked — on
  // every Library-family screen (Library, Favorites, Identify), each over its own page ----
  /** ⇔ Compare N was pressed for the picks there are now. */
  let compareAsked = $state(false);
  // In the order they were picked: the columns stay where they were put.
  const picked = $derived(family ? [...selection.picks].flatMap((id) => assets.filter((a) => a.id === id)) : []);
  /** ⇔ Compare N in the bulk bar: three or four picked, not open yet. */
  const compareOffer = $derived(picked.length >= 3 && picked.length <= 4 && !compareAsked ? picked.length : null);
  const comparing = $derived(picked.length === 2 || (picked.length >= 3 && picked.length <= 4 && compareAsked));
  $effect(() => {
    // Asked for these three or four: fewer or more, and the next three ask again.
    if (picked.length < 3 || picked.length > 4) compareAsked = false;
  });
  // Each pick's library name (`asset_detail`: the summary names none) — up to four reads.
  const pickDetails = [0, 1, 2, 3].map((i) => useResource(cache, () => (comparing && picked[i] ? reads.detail(picked[i].id) : null)));
  const sides = $derived(
    comparing
      ? picked.map((asset, i) => {
          const d = pickDetails[i].data;
          return { asset, library: d && d.id === asset.id ? d.library.name : null };
        })
      : [],
  );

  /** Keep one pick: the others go the way every Remove goes — the `trash` intent, asked first, with Undo. */
  function keepPick(id: number) {
    const intent = intentFor("trash", { targets: picked.filter((a) => a.id !== id), project });
    if (!intent) return;
    selection.moveTo(id);
    void carryOut(intent);
  }
  /** The inspector describes the lead — and only once its own detail has answered. */
  const inspected = $derived(detail.data && detail.data.id === selection.lead ? detail.data : null);

  const peeked = $derived(quickLook === null ? null : (assets.find((a) => a.id === quickLook) ?? null));
  const wave = useResource(cache, () => (peeked?.media_type === "audio" && !peeked.unreachable ? reads.waveform(peeked.id, 30) : null));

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
      mode: search.mode,
      query: search.query,
      sieving,
      category,
      health: { identified: (c?.identified ?? 0) + (c?.confirmed ?? 0), total },
      project: project ? { name: project.name, engine: engineLabel(project.engine, project.engine_version), color: project.color ?? undefined } : null,
      // What inference runs on, as the engine names it ("cpu" → "CPU"); no chip until it answers.
      device: models.data ? deviceLabel(models.data.device) : null,
      status: { value: status, counts: { all: total, unidentified: c?.unidentified ?? 0, identified: c?.identified ?? 0, confirmed: c?.confirmed ?? 0 } },
      libraries: {
        value: library,
        options: [
          { id: "all", label: "All libraries", count: total },
          ...(c?.libraries ?? []).map((l) => ({
            id: String(l.id),
            label: l.name,
            count: l.count,
            ...(unavailable.has(l.id) ? { unavailable: `${l.name} is unavailable — its folder cannot be reached; its assets are still listed` } : {}),
          })),
        ],
      },
    };
  });

  const libraryChoice = $derived(shell.libraries.options.find((o) => o.id === library && o.id !== "all"));
  const tab = $derived(CATEGORIES.find((c) => c.value === category && c.value !== "all"));
  const constraints = $derived<Constraints>({
    query: search.query,
    category: tab ? { id: tab.value as Exclude<Category, "all">, label: tab.label } : undefined,
    status: status === "all" ? undefined : status,
    library: libraryChoice ? { id: libraryChoice.id, name: libraryChoice.label } : undefined,
    pack: pack ? { id: pack.id, name: pack.name } : undefined,
    collection: collection ?? undefined,
  });

  function unconstrain(axis: ShellAxis) {
    if (axis === "query") search = typed(search, "");
    else if (axis === "type") category = "all";
    else if (axis === "status") status = "all";
    else if (axis === "library") library = "all";
    else if (axis === "pack") pack = null;
    else if (axis === "collection") collection = null;
  }

  /** The reset the sidebar's Library row performs (UI-SPEC §0.2). */
  function clearFilters() {
    search = typed(search, "");
    category = "all";
    status = "all";
    library = "all";
    pack = null;
    collection = null;
    filters = NO_FILTERS;
    similarTo = null;
    prefs.setView({ favoritesOnly: false });
  }

  function navigate(id: NavId) {
    if (id === "library" && route === "library") clearFilters();
    if (id !== route) {
      similarTo = null;
      // Another screen lists other assets: what was selected, or being looked at, stays behind.
      selection.clear();
      showQuickLook(null);
    }
    route = id;
  }

  /** Enter in the box: AI mode asks; an empty Tags result escalates. Asking shows the Library. */
  function submit() {
    const next = entered(search, tagsEmpty);
    if (next === search) return;
    search = next;
    if (route !== "library") navigate("library");
  }

  /** Search for `text` by name (a tag chip, a trait's ⌕ find tagged, a Stats asset). */
  const findByName = (text: string) => ((similarTo = null), (search = searchFor(text)));

  const setView = (patch: Partial<LibraryView>) => prefs.setView(patch);
  const setPerPage = (next: number) => prefs.setPerPage(next);

  function step(dir: 1 | -1) {
    paging = dir === 1 ? nextPage(at, page.data?.next_cursor) : prevPage(at);
  }

  /** Showing another asset, or none, stops what was playing: one sound at a time (UI-SPEC §13.2). */
  function showQuickLook(id: number | null) {
    if (id !== quickLook) {
      player.stop();
      unreachable.locator.reset();
    }
    quickLook = id;
  }

  /** Settings, with one of its cards brought into view (`section` is its `data-settings`). */
  function toSettings(section: string) {
    navigate("settings");
    settingsJump = { section, n: (settingsJump?.n ?? 0) + 1 };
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

  /**
   * One tag on or off `ids`, as the person — in the tag's own namespace (a trait's, from its
   * `+ trait` chip or named in the bulk bar: `tagFor`). A namespace the person cannot write in is
   * said, and nothing is sent.
   */
  async function tagWrite(ids: readonly number[], tag: TagName, on: boolean) {
    const why = tagRefusal(tag, writable.data ?? null);
    if (why) return void toasts.show(why, { tone: "warning" });
    const done = await attempt(() => mutations.run(on ? writes.tag : writes.untag, { asset_ids: [...ids], namespace: tag.namespace, value: tag.value }));
    const said = tag.namespace === FREE ? tag.value : tagKey(tag);
    if (done) toasts.show(`${on ? "Added" : "Removed"} "${said}" ${on ? "to" : "from"} ${named(ids)}`, { action: undoable(done.opId) });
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
      case "confirm": {
        // The person's Confirm (KANBAN R8): its toast offers Undo by the op the engine logged.
        const on = intent.on ?? true;
        const what = named(ids);
        const done = await attempt(() => mutations.run(writes.confirm, { asset_ids: [...ids], on }));
        if (done) toasts.show(on ? `◆ Confirmed ${what} — you checked ${ids.length === 1 ? "it" : "them"}` : `Unconfirmed ${what}`, { tone: on ? "gold" : "muted", action: undoable(done.opId) });
        return;
      }
      case "stage": {
        const what = named(ids);
        if (intent.on === false) {
          // Everything in the tray is **clear**, its own operation; anything less names its assets.
          const staged = tray.data?.assets ?? [];
          const all = staged.length > 0 && staged.every((a) => ids.includes(a.id));
          const done = await attempt(() => (all ? mutations.run(writes.clearStage, {}) : mutations.run(writes.unstage, { asset_ids: [...ids] })));
          if (done) toasts.show(all ? "Staging cleared" : `Unstaged ${what}`, { tone: "muted" });
          return;
        }
        if (!(await attempt(() => mutations.run(writes.stage, { asset_ids: [...ids] })))) return;
        toasts.show(`⟡ Staged ${what}${project ? ` → ${project.name}` : ""}`);
        return;
      }
      case "identify": {
        // A job: the tray shows it, and the change feed brings what it found.
        const done = await attempt(() => mutations.run(jobs.identify, { asset_ids: [...ids] }));
        if (done) toasts.show(`✦ Identifying ${named(ids)} — it runs in the background`, { tone: "arcane" });
        return;
      }
      case "import":
        return importInto(ids);
      case "export":
        return exportTo(ids);
      case "trash":
        // Settings → "Ask before moving assets to Trash" (UI-SPEC §11).
        if (settings.data?.confirm_before_trash) removing = ids;
        else await remove(ids);
        return;
      case "delete":
        // The modal names what it would delete; an asset with no file of its own is told so there.
        return deletion?.ask(ids.flatMap((id) => assets.find((a) => a.id === id) ?? []));
      case "restore": {
        const done = await attempt(() => mutations.run(writes.restore, { asset_ids: [...ids] }));
        if (done) toasts.show(`Restored ${named(ids)}`);
        return;
      }
      case "tag-add":
      case "tag-remove": {
        // A trait named bare is written in the trait's namespace, as its `+ trait` chip writes it.
        const tag = intent.tag ? tagFor(intent.tag, traitLibrary.data?.traits ?? [], writable.data ?? null) : null;
        return tag ? tagWrite(ids, tag, intent.action === "tag-add") : undefined;
      }
      case "reveal":
        return desktop("reveal_asset", ids[0]);
      case "open-default":
        return desktop("open_asset", ids[0]);
      case "copy-name":
        return copy(ids.map((id) => assets.find((a) => a.id === id)?.name ?? "").join("\n"), plural(ids.length, "name"));
      case "copy-path":
        return copyPaths(ids);
      case "edit-tags":
        return tagEditor?.edit(ids);
      case "collect":
        return collector?.collect(ids);
      case "find-similar":
        // The Library, ranked by this asset's neighbours (UI-SPEC §2.8); its filters wait behind it.
        if (!first) return;
        selection.clear();
        showQuickLook(null);
        route = "library";
        similarTo = first;
        return;
      default:
        // Every other action is disabled with its reason before it can be asked for (gaps.ts).
        toasts.show(`${intent.action} is not available yet`, { tone: "muted" });
    }
  }

  /**
   * Import into the active project (UI-SPEC §16.2, ENGINE-API §5.4): the whole tray is
   * `import_staged`, anything else `import_to_project`. The answer says what happened — a job, or
   * nothing to do because every asset is already in the project — and carries the render-pipeline
   * advisory, which is said beside it, never as a refusal.
   *
   * The whole tray first **asks** (`existing: "ask"`): with picks already in the project the tray
   * shows the conflict panel and waits for the person's answer (`chooseExisting`); otherwise, and
   * once answered, it shows the run's log while the job runs, and says how it ended.
   */
  async function importInto(ids: readonly number[]) {
    const staged = tray.data?.assets ?? [];
    const wholeTray = staged.length > 0 && staged.length === ids.length && staged.every((a) => ids.includes(a.id));
    if (wholeTray) return importTray("ask");
    const done = await attempt(() => mutations.run(jobs.importTo, { asset_ids: [...ids] }));
    if (!done) return;
    const answer = done.data;
    if ("imported_existing" in answer) toasts.show(`Already in ${where()}: ${plural(answer.imported_existing.length, "asset")} imported before — nothing copied`, { tone: "muted" });
    else toasts.show(`Importing ${named(ids)} → ${where()} — it copies in the background`);
    advise(answer.pipeline_mismatch);
  }

  const where = () => project?.name ?? "the project";

  function advise(advisories: readonly PipelineAdvisory[] | undefined) {
    for (const advice of advisories ?? [])
      toasts.show(`${advice.package} is built for ${advice.package_pipeline}; ${where()} uses ${advice.project_pipeline} — check its materials after the import`, { tone: "warning" });
  }

  /** The tray's import run (UI-SPEC §16.2): the conflict question, or the log of the job it started. */
  let trayRun = $state<TrayRun | null>(null);
  /**
   * What the tray held when its run started. The engine takes what landed out of the tray when it
   * records it — at once, for a copy (Level 1) — but the drawing keeps the picks up until the run
   * gives way, a second after its done line.
   */
  let runTray = $state<{ items: AssetSummary[]; files?: number; missing: number } | null>(null);
  const running = $derived(trayRun?.phase === "running" ? runTray : null);

  /** The answer to the conflict panel: import again with it, or (✕) drop the question. */
  function chooseExisting(choice: ConflictChoice) {
    if (choice === null) trayRun = null;
    else void importTray(choice);
  }

  /** Which run the tray is showing: a run's late steps act only while it is still the one up. */
  let runToken = 0;

  async function importTray(existing: ExistingChoice) {
    const token = ++runToken;
    const counts = tray.data;
    const done = await attempt(() => mutations.run(jobs.importStaged, { existing }));
    if (!done) {
      trayRun = null;
      return;
    }
    const answer = done.data;
    // An advisory is said once: with the first answer (the question, or the run it started), not
    // again when the question is answered.
    if (existing === "ask") advise(answer.pipeline_mismatch);
    if ("existing" in answer) {
      trayRun = { phase: "conflict", existing: answer.existing.length, picks: answer.existing.length + answer.new.length };
      return;
    }
    if ("imported_existing" in answer) {
      trayRun = null;
      toasts.show(`Already in ${where()}: ${plural(answer.imported_existing.length, "asset")} imported before — nothing copied`, { tone: "muted" });
      return;
    }
    const skipped = answer.skipped_existing?.length ?? 0;
    const facts: RunFacts = {
      picks: (counts?.assets.length ?? 0) - skipped,
      files: counts?.closure.files,
      skipped,
      overwriting: answer.overwriting?.length ?? 0,
      missing: counts?.closure.missing ?? 0,
      dest: project ? destPath(project) : "Assets/",
      bridge: answer.bridge ?? "plugin",
    };
    const lines = runLines(facts);
    runTray = { items: [...(counts?.assets ?? [])], files: counts?.closure.files, missing: counts?.closure.missing ?? 0 };
    trayRun = { phase: "running", lines };
    const shownAt = Date.now();
    const into = where();
    const editor = project ? engineLabel(project.engine, project.engine_version) : "Unity";
    services.follows.follow(answer.job_id, (job) => void endRun(job.job_id, job.state, job.error, { token, facts, lines, shownAt, into, editor }));
  }

  /** The drawing's pace (UI-SPEC §16.2): a line is up this long before the next replaces it… */
  const RUN_STEP_MS = 600;
  /** …and the done line this long before the run gives way to the tray's picks. */
  const RUN_HOLD_MS = 1000;
  const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

  /**
   * The import job's result (ENGINE-API §5.3, §5.7): `{ recorded, replaced, already_imported, batch_id, bridge }`, and for a
   * copy `{ unreachable, left, guids_kept, guids_reassigned, outside }` — the last two are the references it could not keep.
   */
  async function importResult(job_id: string): Promise<{ recorded?: number; misses: ImportMisses }> {
    try {
      const result = (await client.call("get_job_status", { job_id }, { signal: new AbortController().signal })).data.result as Record<string, unknown> | null | undefined;
      const count = (v: unknown) => (typeof v === "number" ? v : undefined);
      const n = (key: string) => count(result?.[key]) ?? 0;
      return {
        recorded: count(result?.recorded),
        misses: { unreachable: n("unreachable"), left: n("left"), unkept: n("guids_reassigned") + n("outside") },
      };
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      return { misses: NO_MISSES };
    }
  }

  /**
   * The run's job ended. Done: the done line follows the copying (or waiting) line once that has
   * been up a step, a second later the run gives way to the tray — what landed has left it, the
   * engine took it out with the records — and the toast says what landed. Stopped or failed: the
   * run gives way at once, saying what was recorded before it stopped (a copy records what it wrote).
   */
  async function endRun(job_id: string, state: string, error: string | null | undefined, run: { token: number; facts: RunFacts; lines: readonly string[]; shownAt: number; into: string; editor: string }) {
    const result = await importResult(job_id);
    const stillOurs = () => runToken === run.token && trayRun?.phase === "running";
    const giveWay = () => {
      trayRun = null;
      runTray = null;
    };
    if (state !== "done") {
      if (!stillOurs()) return;
      giveWay();
      const kept = result.recorded ? `${plural(result.recorded, "file")} copied before it stopped ${result.recorded === 1 ? "is" : "are"} recorded` : "nothing was recorded";
      if (state === "error") toasts.show(`The import failed: ${error ?? "the app did not say why"}${result.recorded ? ` — ${kept}` : ""}`, { tone: "danger" });
      else toasts.show(`The import into ${run.into} was stopped — ${kept}`, { tone: "muted" });
      return;
    }
    const wait = run.shownAt + RUN_STEP_MS - Date.now();
    if (wait > 0) await pause(wait);
    if (!stillOurs()) return;
    const lines = [...run.lines, doneLine(run.facts.bridge, result.recorded ?? 0, run.editor)];
    trayRun = { phase: "running", lines };
    await pause(RUN_HOLD_MS);
    if (!stillOurs()) return;
    giveWay();
    toasts.show(importedLine(run.facts.bridge, result.recorded, result.misses, run.into, run.facts.dest), { tone: missedAny(result.misses) ? "warning" : "success" });
  }

  /**
   * Export to folder… (UI-SPEC §16.2): the native folder dialog is the confirmation, so nothing is
   * asked twice; the copy is a job. Where the app has no window to show a dialog on, it says so.
   * The job is followed by the app (`services.follows`); once it is done its result (`get_job_status`) is a second
   * toast — what was written, and the two kinds of skip apart (`exportLine`).
   */
  async function exportTo(ids: readonly number[]) {
    let dest: string | null | undefined;
    try {
      dest = (await client.call("pick_folder", { title: "Export to folder" }, { signal: new AbortController().signal })).data.path;
    } catch (e) {
      return services.report(e as ApiError);
    }
    if (!dest) return; // cancelled
    const dest_path = dest;
    const done = await attempt(() => mutations.run(jobs.exportTo, { asset_ids: [...ids], dest_path, with_dependencies: true }));
    if (!done) return;
    toasts.show(`Exporting ${named(ids)} to ${dest_path}`);
    // Followed by the app (`services.follows`), as every job whose result is said.
    services.follows.follow(done.data.job_id, (job) => {
      if (job.state === "error") toasts.show(`The export failed: ${job.error ?? "the app did not say why"}`, { tone: "danger" });
      else if (job.state === "done") void sayExported(job.job_id);
    });
  }

  async function sayExported(job_id: string) {
    try {
      const result = (await client.call("get_job_status", { job_id }, { signal: new AbortController().signal })).data.result as ExportResult | null | undefined;
      if (!result) return;
      const said = exportLine(result);
      toasts.show(said.line, { tone: said.skipped ? "warning" : "success" });
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      services.report(e);
    }
  }

  /** A link that leaves the app: opened by the app in the person's browser, never by this window. */
  async function openExternal(url: string) {
    try {
      await client.call("open_external", { url }, { signal: new AbortController().signal });
    } catch (e) {
      services.report(e as ApiError);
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

  // `/` (UI-SPEC §0.4): focus the search box, from anywhere — but not while typing in a field (the
  // keymap leaves a text field its own keys) nor behind an open dialog, menu or popover (its
  // blocking scope stops the key).
  $effect(() => keymap.bind("/", () => focusSearch()));

  // Ctrl/Cmd-K (UI-SPEC §0.4): anywhere — the search box too — but never behind an open overlay,
  // whose blocking scope stops it.
  $effect(() =>
    keymap.bind(
      "Mod+k",
      () => {
        paletteText = "";
        paletteOpen = true;
      },
      { inInputs: true },
    ),
  );

  /** The top bar's search box takes focus, its text selected so typing replaces it. False: no box is drawn. */
  function focusSearch(): boolean {
    const box = document.querySelector<HTMLInputElement>('[data-anchor="topbar.search"] input');
    if (!box) return false;
    box.focus();
    box.select();
    return true;
  }

  /** A folder becomes a library: the folder dialog, then `add_source` (a job the tray shows). */
  async function addSource() {
    let path: string | null | undefined;
    try {
      path = (await client.call("pick_folder", { title: "Add a folder of assets" }, { signal: new AbortController().signal })).data.path;
    } catch (e) {
      return services.report(e as ApiError);
    }
    if (!path) return; // cancelled
    const folder = path;
    if (await attempt(() => mutations.run(addSourceWrite, { path: folder }))) toasts.show(`Adding ${folder} — the tray shows the scan`);
  }

  /** The palette's targets: what an action acts on — the pick set, or with none, the lead. */
  const paletteTargets = $derived(family ? selection.targets().flatMap((id) => assets.find((a) => a.id === id) ?? []) : []);

  const paletteCommands = $derived(
    buildCommands({
      route,
      targets: paletteTargets,
      project,
      // As stored, `namespace:value` (UI-SPEC §0.6): the vocabulary the Traits screen reads, in use.
      tags: paletteTags(traitLibrary.data),
      layout: view.layout,
      favoritesOnly: view.favoritesOnly,
      mode: search.mode,
      without: route === "identify" ? ["stage"] : [],
      navigate,
      category: (c) => {
        category = c;
        if (route !== "library") navigate("library");
      },
      view: (patch) => {
        setView(patch);
        if (route !== "library") navigate("library");
      },
      searchMode: (m) => (search = switched(search, m)),
      clearFilters: () => {
        clearFilters();
        if (route !== "library") navigate("library");
      },
      filterTag: (value) => {
        // As a Tag Graph tag does: the Library on that tag, every other constraint cleared.
        clearFilters();
        filters = { ...NO_FILTERS, traits: [value] };
        if (route !== "library") navigate("library");
      },
      intent: (intent) => void carryOut(intent),
      settings: (section) => toSettings(section),
      addSource: () => void addSource(),
      focusSearch,
      undo: () => void undo(),
      redo: () => void redo(),
    }),
  );

  /** An asset the palette found: the Library searched to its name, it selected — as Stats' heaviest asset does. */
  function revealAsset(asset: { id: number; name: string }) {
    clearFilters();
    findByName(asset.name);
    // On the Library already, navigating there would clear what was just set.
    if (route !== "library") navigate("library");
    leadWhenShown = asset.id;
  }

  /** The palette's found assets, once the answer is for what is typed now. */
  const paletteFound = $derived(paletteOpen && paletteAsk !== "" && paletteAsk === paletteText ? (paletteAssets.data?.assets ?? []).map((a) => assetCommand(a, revealAsset)) : []);
  const paletteSearching = $derived(paletteOpen && paletteText !== "" && (paletteAsk !== paletteText || (paletteAssets.data === undefined && paletteAssets.error === null)));

  const here = $derived(NAV.find((n) => n.id === route));
</script>

{#snippet panel()}
  {#if comparing}
    <Compare picks={sides} onclose={() => selection.picks.clear()} onunpick={(id) => selection.picks.delete(id)} onkeep={keepPick} />
  {:else if inspected}
    <Inspector
      asset={inspected}
      collections={collections.data ?? []}
      traits={traitLibrary.data?.traits ?? []}
      namespaces={writable.data ?? null}
      {project}
      anchored
      onintent={carryOut}
      onclose={() => (selection.lead = null)}
      oncollection={setCollection}
      onaddtag={(tag) => selection.lead !== null && void tagWrite([selection.lead], tag, true)}
      onopenasset={openAsset}
      onsearchtag={findByName}
      onpack={(p) => (pack = p)}
      onexternal={openExternal}
      onretrystages={() => void identify.retry([inspected.id])}
      similar={nearest.data?.of === inspected.id ? nearest.data : null}
      onfindsimilar={() => {
        const intent = intentFor("find-similar", { targets: [inspected], project });
        if (intent) void carryOut(intent);
        else {
          // An Unidentified asset: Find similar says it is not encoded, with Identify now (UI-SPEC §2 item 8).
          // Kept before the selection is cleared: `inspected` is the lead, and goes with it.
          const source = inspected;
          selection.clear();
          showQuickLook(null);
          route = "library";
          similarTo = source;
        }
      }}
      retrying={identify.retrying}
    />
  {:else if selection.lead === null}
    <InspectorTab last={reopenable} anchored onreopen={() => reopenable && selection.moveTo(reopenable.id)} />
  {/if}
{/snippet}

{#snippet notice()}
  <ConfigNotice recovered={services.engine.report?.config_recovered} unreadable={services.engine.report?.config_unreadable} ondismiss={services.dismissRecovered} />
{/snippet}

{#snippet dock()}
  <JobsDock {services} />
{/snippet}

<Shell
  data={shell}
  gridSize={view.size}
  inspector={family ? panel : undefined}
  inspectorOpen={selection.lead !== null || comparing}
  inspectorMin={comparing ? compareWidth(picked.length) : 0}
  inspectorWidth={prefs.inspectorWidth}
  oninspectorwidth={(width) => prefs.setInspectorWidth(width)}
  {notice}
  {dock}
  projectOpen={switcher.open}
  onproject={(chip) => (switcher = { open: !switcher.open, chip })}
  onnavigate={navigate}
  onaddsource={() => void addSource()}
  onmode={(m) => (search = switched(search, m))}
  onquery={(q) => ((similarTo = null), (search = typed(search, q)))}
  onsubmit={submit}
  oncategory={(c) => ((similarTo = null), (category = c))}
  onstatus={(s) => {
    // A facet is a Library filter: choosing one on any screen goes there (UI-SPEC §0.2).
    similarTo = null;
    status = s;
    route = "library";
  }}
  onlibrary={(l) => {
    similarTo = null;
    library = l;
    route = "library";
  }}
>
  {#if route === "collections"}
    <CollectionsApp
      {services}
      onbrowse={(c) => {
        // The Library, showing exactly this collection: every other constraint is cleared.
        clearFilters();
        collection = { id: c.id, name: c.name };
        navigate("library");
      }}
    />
  {:else if route === "duplicates"}
    <DuplicatesApp {services} />
  {:else if route === "stats"}
    <StatsApp
      {services}
      onnavigate={navigate}
      onpack={showPackStats}
      ontag={(value) => {
        // The Tag Graph: "click a tag → Library filtered to that tag" (UI-SPEC §8.2).
        clearFilters();
        filters = { ...NO_FILTERS, traits: [value] };
        navigate("library");
      }}
      onasset={(asset) => {
        // The Library, searched to that asset's name, with it selected: "click selects in Library".
        clearFilters();
        findByName(asset.name);
        navigate("library");
        leadWhenShown = asset.id;
      }}
    />
  {:else if route === "packages"}
    <PackagesApp
      {services}
      statsOf={packStats}
      onstatsopened={() => (packStats = null)}
      onbrowse={(p) => {
        // The Library on that pack, every other constraint cleared — the pack's own Browse →.
        clearFilters();
        pack = { id: p.id, name: p.name };
        navigate("library");
      }}
      ontag={(p, tag) => {
        // TAGS IN THIS PACK: that tag, scoped to the pack (UI-SPEC §15).
        clearFilters();
        pack = { id: p.id, name: p.name };
        filters = { ...NO_FILTERS, traits: [tag] };
        navigate("library");
      }}
      onasset={(p, asset) => {
        // HEAVIEST IN PACK: "click → select in Library" — the pack, searched to the asset's name, it selected.
        clearFilters();
        pack = { id: p.id, name: p.name };
        findByName(asset.name);
        navigate("library");
        leadWhenShown = asset.id;
      }}
      onunity={() => navigate("unity")}
    />
  {:else if route === "traits"}
    <TraitsApp
      {services}
      onfind={(t) => {
        // ⌕ find tagged: the Library searched to the trait's name.
        clearFilters();
        findByName(t.name);
        navigate("library");
      }}
    />
  {:else if route === "settings"}
    <SettingsApp {services} jump={settingsJump} />
  {:else if route === "unity"}
    <UnityApp
      {services}
      {player}
      onopen={(p) => {
        clearFilters();
        pack = { id: p.id, name: p.name };
        navigate("library");
      }}
    />
  {:else if route === "trash"}
    <TrashApp {services} ondelete={(targets) => deletion?.ask(targets)} />
  {:else if !family}
    <EmptyState icon={here?.icon ?? "nav-library"} title="{here?.label ?? 'This screen'} is not rebuilt yet" line="The Library is the first screen on the new engine API; the others follow (v2 plan P7)." />
  {:else if !thresholds || !prefs.hydrated}
    <!-- The size tiers are the person's (Settings): no card is drawn until they are known. -->
    <div class="waiting"><Spinner label="Loading the library" size="24" /></div>
  {:else if route === "favorites"}
    <FavoritesScreen
      {assets}
      starred={counts.data?.favorites ?? 0}
      {selection}
      {project}
      traits={traitLibrary.data?.traits ?? []}
      {thresholds}
      {quickLook}
      playback={player.current}
      peaks={wave.data?.peaks ?? null}
      {meshes}
      {unreachable}
      pager={{ page: at.index + 1, pages: paged.pages, more: paged.more, perPage, busy: page.data === undefined }}
      loading={result === undefined && page.error === null}
      failure={result === undefined ? (page.error?.message ?? null) : null}
      onretry={() => void page.refetch()}
      onpage={step}
      onperpage={setPerPage}
      onintent={carryOut}
      onquicklook={showQuickLook}
      onseek={seek}
      onbrowse={() => navigate("library")}
      onpack={showPackStats}
      onsearchtag={(tag) => {
        findByName(tag);
        navigate("library");
      }}
      {compareOffer}
      oncompare={() => (compareAsked = true)}
    />
  {:else if route === "identify"}
    <IdentifyScreen
      {assets}
      progress={identify.progress}
      starting={identify.starting}
      paused={identify.paused}
      pause={identify.pause}
      resume={identify.resume}
      stop={identify.stop}
      {selection}
      {project}
      traits={traitLibrary.data?.traits ?? []}
      {thresholds}
      {quickLook}
      playback={player.current}
      peaks={wave.data?.peaks ?? null}
      {meshes}
      {unreachable}
      pager={{ page: at.index + 1, pages: paged.pages, more: paged.more, perPage, busy: page.data === undefined }}
      loading={result === undefined && page.error === null}
      failure={result === undefined ? (page.error?.message ?? null) : identify.failure}
      onretry={() => void page.refetch()}
      onpage={step}
      onperpage={setPerPage}
      onintent={carryOut}
      onquicklook={showQuickLook}
      onseek={seek}
      onidentifyall={() => void identify.start(null)}
      onappraise={(lib) => void identify.start(lib)}
      onpause={() => void identify.doPause()}
      onresume={() => void identify.doResume()}
      onstop={() => void identify.doStop()}
      onretryfailed={() => void identify.retry(null)}
      retrying={identify.retrying}
      onbrowse={() => navigate("library")}
      onpack={showPackStats}
      {compareOffer}
      oncompare={() => (compareAsked = true)}
    />
  {:else if finding && similarTo}
    {@const source = similarTo}
    <SimilarScreen
      {source}
      embedded={similar.data?.embedded}
      scores={similar.data?.scores ?? []}
      why={aiUnavailable(models.data)}
      {assets}
      {view}
      {selection}
      {project}
      traits={traitLibrary.data?.traits ?? []}
      {thresholds}
      {quickLook}
      playback={player.current}
      peaks={wave.data?.peaks ?? null}
      {meshes}
      loading={similar.data === undefined && similar.error === null}
      failure={similar.data === undefined ? (similar.error?.message ?? null) : null}
      onretry={() => void similar.refetch()}
      onintent={carryOut}
      onquicklook={showQuickLook}
      onseek={seek}
      onback={() => (similarTo = null)}
      onsettings={() => navigate("settings")}
      onidentify={() => {
        const intent = intentFor("identify", { targets: [source], project });
        if (intent) void carryOut(intent);
      }}
      onpack={showPackStats}
      onsearchtag={findByName}
    />
  {:else}
    <LibraryScreen
      {assets}
      count={inFolders && base === null ? folders.recursive : (result?.total ?? 0)}
      countAtLeast={result?.total_is_lower_bound ?? false}
      total={counts.data?.total ?? 0}
      scope={inFolders ? folders.label : (collection?.name ?? pack?.name ?? libraryChoice?.label ?? "all libraries")}
      folders={inFolders ? folders : null}
      onfolder={folders.choose}
      ontogglefolder={folders.toggle}
      onmorefolders={folders.more}
      onup={folders.up}
      unidentified={counts.data?.unidentified ?? 0}
      {nudgeDismissed}
      unavailableLibraries={unavailableBands}
      onrelinklibrary={() => toSettings("sources")}
      ondismissunavailable={(id) => (bandsDismissed = [...bandsDismissed, id])}
      onviewport={(ids) => (onScreen = ids)}
      {view}
      {filters}
      traitOptions={tagCounts}
      {constraints}
      favoriteCount={counts.data?.favorites ?? 0}
      {selection}
      {project}
      traits={traitLibrary.data?.traits ?? []}
      {thresholds}
      {quickLook}
      playback={player.current}
      peaks={wave.data?.peaks ?? null}
      {meshes}
      {unreachable}
      pager={{ page: at.index + 1, pages: paged.pages, more: paged.more, perPage, busy: base !== null && page.data === undefined }}
      loading={base !== null && result === undefined && page.error === null}
      failure={result === undefined ? (page.error?.message ?? null) : null}
      search={searching}
      matches={ranked}
      ranked={ranked === null ? null : searching.text}
      onaskai={() => (search = askAi(search))}
      onsettings={() => navigate("settings")}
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
      onpack={showPackStats}
      onsearchtag={findByName}
      {compareOffer}
      oncompare={() => (compareAsked = true)}
    />
  {/if}
</Shell>

{#if family}
  <StagingTray
    items={running?.items ?? tray.data?.assets ?? ([] as AssetSummary[])}
    fileCount={running ? running.files : tray.data?.closure.files}
    missing={running?.missing ?? tray.data?.closure.missing ?? 0}
    {project}
    open={trayOpen}
    run={trayRun}
    onintent={carryOut}
    ondest={setDestination}
    onopen={(next) => (trayOpen = next)}
    onchoose={chooseExisting}
  />
{/if}

<ProjectMenu bind:this={projectMenu} {services} bind:open={switcher.open} bind:wizard={connectWizard} anchor={switcher.chip} />
<DeleteFlow bind:this={deletion} {services} />
<RetargetFlow bind:this={retargeting} bind:busy={retargetBusy} {services} />
<TagEditFlow bind:this={tagEditor} {services} live={[...assets, ...(tray.data?.assets ?? [])]} />
<CollectFlow bind:this={collector} {services} live={[...assets, ...(tray.data?.assets ?? [])]} />
<DropFlow {services} />
<OnboardingFlow
  {services}
  settings={settings.data ?? null}
  counts={counts.data ?? null}
  models={models.data ?? null}
  parked={connectWizard}
  onconnect={() => projectMenu?.connectProject()}
  onidentify={() => navigate("identify")}
/>
<CommandPalette bind:open={paletteOpen} commands={paletteCommands} assets={paletteFound} searching={paletteSearching} onquery={(text) => (paletteText = text)} />

<ConfirmDialog
  open={identify.asking !== null}
  title="Send assets to the cloud tagger?"
  message={identify.asking?.question ?? ""}
  confirmLabel="Run it"
  onconfirm={() => identify.answer(true)}
  oncancel={() => identify.answer(false)}
/>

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
