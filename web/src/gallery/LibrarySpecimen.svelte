<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Shell from "../app/Shell.svelte";
  import { CATEGORIES, type Category, type ShellData } from "../app/shell";
  import type { AssetIntent } from "../features/asset/actions";
  import type { AssetDetail, MediaType } from "../features/asset/model";
  import { destPath, userStatus } from "../features/asset/present";
  import type { Status } from "../ui";
  import type { Constraints, ShellAxis } from "../features/filters/active";
  import { NO_FILTERS, passes, traitCounts, type LibraryFilters } from "../features/filters/filters";
  import ConfigNotice from "../features/engine/ConfigNotice.svelte";
  import Inspector from "../features/inspector/Inspector.svelte";
  import InspectorTab from "../features/inspector/InspectorTab.svelte";
  import Compare, { compareWidth } from "../features/library/Compare.svelte";
  import { intentFor } from "../features/asset/actions";
  import StagingTray from "../features/staging/StagingTray.svelte";
  import { runLines, type TrayRun } from "../features/staging/staging";
  import type { ExistingChoice } from "../api/generated";
  import { DEFAULT_VIEW, type LibraryView } from "../features/library/view";
  import { crumbsOf, levelFolders, lineage, parentOf, placeKey, ROOT_KEY, TOP, treeRows, type FolderPlace } from "../features/library/folders";
  import { ASSETS, COLLECTIONS, aiRanked, LIBRARIES, MATERIAL, PROJECT, SIZE_THRESHOLDS, TRAITS, folderLevels, nearestTo, shellData, similarTo, stagedFileCount, wavePeaks } from "../fixtures/library";
  import { ApiError } from "../api/client";
  import { Locator } from "../features/relink/locate.svelte";
  import { aiUnavailable, searchView } from "../features/library/search";
  import SimilarScreen from "../screens/SimilarScreen.svelte";
  import { FIXTURE_MESHES } from "../fixtures/mesh";
  import FavoritesScreen from "../screens/FavoritesScreen.svelte";
  import IdentifyScreen from "../screens/IdentifyScreen.svelte";
  import LibraryScreen from "../screens/LibraryScreen.svelte";
  import type { Playback } from "../state/playback";
  import { Selection } from "../state/selection.svelte";
  import { Toast } from "../ui";

  /*
   * The Library in the shell, on the prototype's data — what the gate measures against the
   * contract at 1440 × 900. Each `gallery.html#…` page is this component started in one contract
   * state (gallery/main.ts lists them): `#library`, `#library-inspector` (the first asset
   * selected), `#library-filters` (⚑ open with rock ∧ ≤ 1k ∧ M chosen), `#library-picks` (three
   * cards picked: the bulk bar), `#library-list` (the ☰ stop), `#quicklook`,
   * `#quicklook-sound` and `#quicklook-image` (Quick Look on a model, a sound, an image),
   * `#staging` (two models and a sound staged: the tray), `#staging-empty` (nothing staged and the
   * tray's tab pressed: the empty tray), `#library-compare` (two picked: Compare in the inspector's
   * column), `#library-compare-4` (four picked and ⇔ Compare 4 pressed), `#library-folders` and
   * `#library-folders-pack` (the view toggle's third stop, in the Asset Store library and in its
   * RPG SFX pack), `#similar` and `#similar-unencoded` (Find similar on Beaver_LowPoly and on an
   * Unidentified asset), `#library-missing` (the Humble library, where ui_frame_gold's file is
   * unreachable) and `#quicklook-unreachable` (its Quick Look), `#library-nomatch`,
   * `#library-ai-waiting` and `#library-ai-nomodel` (the empty states: a Tags query nothing matches;
   * AI mode with text not asked yet; AI mode with no search model), `#similar-nomodel` and
   * `#similar-none` (Find similar with no model to encode with, and with nothing near).
   * `#library-unavailable` (KANBAN R8): the Humble library's folder gone — the band over the
   * Library, the sidebar's ✕, every Humble card's plate.
   * `#library-ai-results` (designs 13): an AI result — the head's `✦ N ranked matches`, each
   * card's match a share of the best one's (ADR-0037).
   * `#library-paged`, `#library-paged-exact`, `#library-paged-last` (designs 2 §21): the sample's
   * audio bundle browsed in the Library — a virtual library of 12,480, a page at a time: its first
   * page under the lower-bound count, then narrowed to `music_loop`'s 138 (page 1 / 2, then 2 / 2).
   *
   * This is the only owner of data on the page: it stands in for what `app/LibraryApp.svelte`
   * does on the engine — the resource cache, the library query and the mutations. Intents change
   * its copy of the fixture, and the
   * shell's facets, the search box, ⚑ and ★ all narrow the page it hands the screen — so every
   * control can be tried by hand; an intent it has no stand-in for is shown as a toast.
   */
  let {
    select = null,
    filters: startFilters = NO_FILTERS,
    picks = [],
    layout = "grid",
    quickLook: startQuickLook = null,
    open = null,
    staged = [],
    trayOpen: startTrayOpen = false,
    importStep = null,
    inspectorWidth: startWidth = 300,
    oninspectorwidth,
    screen = "library",
    favorites = [],
    compare: startCompare = false,
    folder: startFolder = TOP,
    similar: startSimilar = null,
    library: startLibrary = "all",
    query: startQuery = "",
    mode: startMode = "tags",
    asked: startAsked = false,
    noModel = false,
    run = null,
    failed = false,
    paged = null,
    category: startCategory = "all",
    status: startStatus = "all",
    favoritesOnly = false,
    pack: startPack = null,
    config = null,
    archiveGone = null,
    libraryGone = null,
    material = false,
  }: {
    /**
     * A library whose folder cannot be reached (KANBAN R8; the prototype's `ls-unavailable`): its
     * assets are `library_unavailable`, the sidebar marks it, and the Library bands it.
     */
    libraryGone?: string | null;
    /**
     * A pack whose .unitypackage is gone (designs 10 §3; the prototype's `ls-archive`): its
     * assets, never extracted, are unreachable — `archive_missing`, the archive the path.
     */
    archiveGone?: string | null;
    /** The prototype's material (designs 11, its `ls-material`): Rock_Mossy_Mat added to the 19. */
    material?: boolean;
    /** What the engine reports about its config (designs 3 §7): a file set aside at start, or settings unreadable now. */
    config?: "recovered" | "unreadable" | null;
    /** The type tab, the status facet, ★ Favorites and a pack's Browse → in effect when the page loads (designs 3 §5). */
    category?: Category;
    status?: "all" | Status;
    favoritesOnly?: boolean;
    pack?: string | null;
    /**
     * The sample's GDC Game Audio Bundle, browsed in the Library (designs 2 §21): `first` its first
     * page of 100 under `10000+` (the engine stopped counting); `exact` and `last` narrowed by
     * `music_loop` to 138 — page 1 / 2 and 2 / 2.
     */
    paged?: "first" | "exact" | "last" | null;
    /**
     * An appraisal pass as the prototype draws it (designs 2 §15): `paused` after its first asset
     * (SM_Asset_0117 appraised, 1 / 5) — the run's row with ▶ Resume and Stop.
     */
    run?: "paused" | null;
    /**
     * The prototype's failed stage: untitled_scan_08 was appraised, and its Visual search stage
     * failed — Identify's band, its inspector's APPRAISAL PROBLEMS, ⚑'s ! stage failed.
     */
    failed?: boolean;
    /** What is typed in the search box when the page loads, and the mode it is in. */
    query?: string;
    mode?: "tags" | "ai";
    /** AI mode: the text in the box was asked for (Enter) — the result is shown, not the wait. */
    asked?: boolean;
    /** No search model is installed (the prototype after Settings → Remove models…). */
    noModel?: boolean;
    /** The asset Find similar ranks the Library against when the page loads. */
    similar?: number | null;
    /** The sidebar's library facet when the page loads (a library's id as text, or "all"). */
    library?: string;
    /** Where the Folders view is when the page loads (`layout: "folders"`). */
    folder?: FolderPlace;
    /** With three or four picked: ⇔ Compare N pressed when the page loads. */
    compare?: boolean;
    /** Which Library-family screen the page shows: the Library, or Favorites (`#favorites`). */
    screen?: "library" | "favorites" | "identify";
    /** Assets starred when the page loads. */
    favorites?: readonly number[];
    /** The inspector's width when the page loads (the app's is the engine's stored preference). */
    inspectorWidth?: number;
    /** Told when a resize settles — what the app writes to the engine. */
    oninspectorwidth?: (width: number) => void;
    /** With nothing staged: whether the empty tray is open when the page loads, not its tab. */
    trayOpen?: boolean;
    /** The asset Quick Look shows when the page loads (it is selected too, as its ⤢ would). */
    quickLook?: number | null;
    /** The view toggle's stop when the page loads. */
    layout?: LibraryView["layout"];
    /** The asset the inspector describes when the page loads. */
    select?: number | null;
    /** The ⚑ filter in effect when the page loads. */
    filters?: LibraryFilters;
    /** Assets picked for bulk actions when the page loads. */
    picks?: readonly number[];
    /** Assets in the staging tray when the page loads. */
    staged?: readonly number[];
    /**
     * How far the tray's **Import all** has gone when the page loads (UI-SPEC §16.2): pressed, and
     * asking what to do with the picks already in the project (`conflict`), or answered **Skip
     * existing** and copying (`running`).
     */
    importStep?: "conflict" | "running" | null;
    /** An overlay to open once the page is up, the way a person would. */
    open?: "filters" | "folders" | null;
  } = $props();

  const selection = new Selection();
  untrack(() => {
    const lead = select ?? startQuickLook;
    if (lead !== null) selection.moveTo(lead);
    for (const id of picks) selection.toggle(id);
  });

  // What the prototype's pass gives each of the five it appraises (its `aiTags`); untitled_scan_08's
  // Visual search stage fails on the way, and it is still Identified by the stages that ran.
  const APPRAISED: Record<string, [string, number][]> = {
    SM_Asset_0117: [["building", 92], ["tavern", 77], ["medieval", 71]],
    mesh_export_final2: [["well", 89], ["prop", 80], ["stone", 74]],
    audio_23_final: [["ui", 85], ["chime", 80], ["confirm", 66]],
    tex_0042: [["road", 87], ["asphalt", 78], ["tileable", 70]],
    untitled_scan_08: [["barrel", 91], ["prop", 85], ["wood", 79]],
  };
  /** Where the unavailable library was declared (`libraryGone`): the prototype's Humble folder. */
  const GONE_ROOT = "D:/Downloads/HumbleBundle";
  const WHY_FAILED = { stage: "visual_embed", kind: "failed", reason: "the mesh has no faces the model can draw", attempts: 1, failed_at: 0 };
  const appraise = (a: AssetDetail): AssetDetail => ({ ...a, status: "identified", tags: (APPRAISED[a.name] ?? []).map(([t, c]) => ({ namespace: "free", value: t, confidence: c / 100, source: "ai" })) });
  let assets = $state<AssetDetail[]>(
    untrack(() =>
      [...ASSETS, ...(material ? [MATERIAL] : [])].map((a) => ({ ...a, staged: staged.includes(a.id), favorite: favorites.includes(a.id) }))
        .map((a) =>
          archiveGone !== null && a.package?.name === archiveGone && !a.unreachable
            ? { ...a, preview_url: null, unreachable: { why: "archive_missing", path: `C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x/${archiveGone}.unitypackage`, library: a.library.name, since: null } }
            : a,
        )
        .map((a) =>
          libraryGone !== null && a.library.name === libraryGone && !a.unreachable
            ? { ...a, preview_url: null, unreachable: { why: "library_unavailable", path: `${GONE_ROOT}/${a.name}`, library: a.library.name, since: null } }
            : a,
        )
        .map((a) =>
        run === "paused" && a.name === "SM_Asset_0117"
          ? appraise(a)
          : failed && a.name === "untitled_scan_08"
            ? { ...appraise(a), failed_stages: ["visual_embed"], stage_failures: [WHY_FAILED] }
            : failed && a.name in APPRAISED
              ? appraise(a)
              : a,
      ),
    ),
  );
  // The active project, with the destination the tray edits (UI-SPEC §16.2: persisted per project).
  let project = $state({ ...PROJECT });
  let shell = $state<ShellData>(
    untrack(() => {
      const data = shellData();
      const options = data.libraries.options.map((o) => (o.label === libraryGone ? { ...o, unavailable: `${o.label} is unavailable — its folder cannot be reached; its assets are still listed` } : o));
      return { ...data, route: screen, category: startCategory, status: { ...data.status, value: startStatus }, libraries: { options, value: startLibrary }, query: paged === "exact" || paged === "last" ? "music_loop" : startQuery, mode: startMode };
    }),
  );
  // Find similar (UI-SPEC §2 item 8): the asset the Library is ranked against; ← Library leaves it.
  let similarOf = $state<number | null>(untrack(() => startSimilar));
  const ranked = $derived(similarOf === null ? null : similarTo(similarOf));
  // The search box's state (ADR-0029): AI answers only what it was asked for, and nothing with no model.
  let asked = $state<string | null>(untrack(() => (startAsked ? startQuery.trim() : null)));
  // svelte-ignore state_referenced_locally
  const why = noModel ? aiUnavailable({ device: "cpu", models_dir: null, models: [] }) : null;
  const search = $derived(searchView({ mode: shell.mode, query: shell.query, asked }, why));
  const rankedSource = $derived(assets.find((a) => a.id === similarOf) ?? null);
  // Quick Look's way back for an unreachable file: here the file dialog is not there (as under any
  // profile override), so ⌕ Locate… asks for the path; nothing is ever written.
  const refuse = async () => {
    throw new ApiError("unavailable", "The specimen has no engine to ask", 503, "unavailable" as ApiError["kind"]);
  };
  const locator = new Locator({
    client: { call: refuse } as never,
    mutations: { run: refuse } as never,
    relink: {} as never,
    toasts: { show: (text: string) => say(text), error: (e: ApiError) => say(e.message) },
    report: (e: ApiError) => say(e.message),
  });
  const unreachable = {
    locator,
    onrelinklibrary: () => say("Relink library… opens Settings → WATCHED SOURCES in the app"),
    onretarget: (pack: { id: number; name: string }) => say(`Retarget… asks where ${pack.name}'s archive is now, in the app`),
    oncopypath: (path: string) => say(`Copied ${path}`),
  };
  /** Favorites asks one fixed question: what is starred. The Library's filters are not its. */
  const starred = $derived(assets.filter((a) => a.favorite));
  /** Identify's set: what is still Unidentified, and where it is (the engine's `identify_progress`). */
  const backlog = $derived(assets.filter((a) => userStatus(a.status) === "unidentified"));
  const progress = $derived({
    active: false,
    paused: run === "paused",
    // The last pass's counts: one of five when paused; all five once it ran to its end.
    done: run === "paused" ? 1 : failed ? 5 : 0,
    total: run === "paused" || failed ? 5 : 0,
    failed: 0,
    failed_assets: failed ? 1 : 0,
    stage_failures: failed ? [{ stage: "visual_embed", kind: "failed", count: 1 }] : [],
    remaining: backlog.length,
    libraries: LIBRARIES.map((l) => ({ id: l.id, name: l.name, remaining: backlog.filter((a) => a.library.id === l.id).length })),
  });
  let view = $state<LibraryView>(untrack(() => ({ ...DEFAULT_VIEW, layout, favoritesOnly })));
  let packName = $state<string | null>(untrack(() => startPack));
  let configShown = $state(untrack(() => config));
  let filters = $state<LibraryFilters>(untrack(() => startFilters));
  let nudgeDismissed = $state(false);
  // The unavailable library's band (UI-SPEC §11.1), until its ✕.
  let goneDismissed = $state(false);
  const goneBands = $derived.by(() => {
    const lib = LIBRARIES.find((l) => l.name === libraryGone);
    return lib && !goneDismissed ? [{ id: lib.id, name: lib.name, count: assets.filter((a) => a.library.id === lib.id).length, path: GONE_ROOT }] : [];
  });
  let said = $state<string | null>(null);
  // Quick Look and playback: view state the page's owner keeps (plan P6b: `state/player`).
  let quickLook = $state<number | null>(untrack(() => startQuickLook));
  let playback = $state<Playback | null>(null);

  // The frame's view preference, kept by whoever owns the page (in the app: the engine).
  let inspectorWidth = $state(untrack(() => startWidth));

  const say = (message: string) => (said = message);

  onMount(() => {
    // Opened by pressing the real button, so the popover is anchored and focused as in use.
    if (open === "filters") document.querySelector<HTMLElement>('[data-anchor="library.filters"]')?.click();
    if (open === "folders") document.querySelector<HTMLElement>("[data-folder-tree-toggle]")?.click();
  });

  // The inspector describes the lead — looked up in the data every time, never kept.
  const inspected = $derived(assets.find((a) => a.id === selection.lead) ?? null);

  // Compare (UI-SPEC §13): two picks open it; three or four once ⇔ Compare N is pressed.
  let compareAsked = $state(untrack(() => startCompare));
  // On every Library-family screen (designs 10 §1): the Library, Favorites and Identify.
  const picked = $derived(shell.route === "library" || shell.route === "favorites" || shell.route === "identify" ? [...selection.picks].flatMap((id) => assets.filter((a) => a.id === id)) : []);
  const compareOffer = $derived(picked.length >= 3 && picked.length <= 4 && !compareAsked ? picked.length : null);
  const comparing = $derived(picked.length === 2 || (picked.length >= 3 && picked.length <= 4 && compareAsked));
  $effect(() => {
    if (picked.length < 3 || picked.length > 4) compareAsked = false;
  });

  // View state the frame's owner keeps: whether the empty tray is open, and which asset the
  // inspector last described — what its edge tab reopens (UI-SPEC §13), while the page shows it.
  let trayOpen = $state(untrack(() => startTrayOpen));
  let lastInspected = $state<number | null>(null);
  $effect(() => {
    if (selection.lead !== null) lastInspected = selection.lead;
  });
  const reopenable = $derived.by(() => page.find((a) => a.id === lastInspected) ?? null);

  function setCollection(id: number, on: boolean) {
    const lead = selection.lead;
    assets = assets.map((a) =>
      a.id === lead ? { ...a, collection_ids: on ? [...a.collection_ids, id] : a.collection_ids.filter((c) => c !== id) } : a,
    );
  }

  function addTag(tag: { namespace: string; value: string }) {
    const lead = selection.lead;
    assets = assets.map((a) => (a.id === lead ? { ...a, tags: [...a.tags, { ...tag, confidence: null, source: "manual" }] } : a));
  }

  function openAsset(id: number) {
    if (page.some((a) => a.id === id)) selection.moveTo(id);
    else say("That asset is hidden by the current filter");
  }

  // ---- the library query's stand-in: what the shell, ⚑ and ★ leave, in the chosen order ----

  const MEDIA: Record<Exclude<Category, "all">, MediaType[]> = {
    model: ["model_3d"],
    material: ["material"],
    sound: ["audio"],
    image: ["image", "texture", "sprite"],
  };

  function inScope(a: AssetDetail): boolean {
    if (shell.status.value !== "all" && userStatus(a.status) !== shell.status.value) return false;
    if (shell.libraries.value !== "all" && String(a.library.id) !== shell.libraries.value) return false;
    if (shell.category !== "all" && !MEDIA[shell.category].includes(a.media_type)) return false;
    if (packName !== null && a.package?.name !== packName) return false;
    // An AI result's text is the ranking's (`aiResult`), not a substring filter.
    const query = search.kind === "ai" ? "" : shell.query.trim().toLowerCase();
    if (!query) return true;
    return `${a.name} ${a.package?.name ?? ""} ${a.tags.map((t) => t.value).join(" ")}`.toLowerCase().includes(query);
  }

  // An AI result's stand-in (ADR-0037): the prototype's ranking, in its order, under the Library's
  // other filters — each kept asset's match its score's share of the best kept one's.
  const aiResult = $derived(search.kind === "ai" ? aiRanked(search.text, assets) : null);

  const tris = (a: AssetDetail) => a.stats.tris ?? 0;
  const page = $derived.by(() => {
    const keep = (a: AssetDetail) => inScope(a) && (view.layout !== "folders" || inPlace(a)) && (!view.favoritesOnly || a.favorite) && passes(a, filters, SIZE_THRESHOLDS);
    if (aiResult) return aiResult.flatMap((r) => assets.filter((a) => a.id === r.id && keep(a)));
    const list = assets.filter(keep);
    if (view.sort === "name") return [...list].sort((a, b) => a.name.localeCompare(b.name));
    if (view.sort === "size_desc") return [...list].sort((a, b) => b.size_bytes - a.size_bytes);
    if (view.sort === "size_asc") return [...list].sort((a, b) => a.size_bytes - b.size_bytes);
    if (view.sort === "tris") return [...list].sort((a, b) => tris(b) - tris(a));
    return list;
  });
  const aiMatchMap = $derived.by(() => {
    if (!aiResult) return null;
    const kept = new Set(page.map((a) => a.id));
    const scores = aiResult.filter((r) => kept.has(r.id));
    const best = scores[0]?.score ?? 0;
    return new Map(scores.map((r) => [r.id, best > 0 ? r.score / best : 0]));
  });

  // ---- a virtual library past one page (designs 2 §21): the GDC Game Audio Bundle's archive, a
  // page at a time — a count, and a page of rows made on demand, as the prototype's `packVirtual` ----
  const GDC = "GDC Game Audio Bundle";
  const PER_PAGE = 100;
  const sound = untrack(() => assets.find((a) => a.media_type === "audio")!);
  let virtualAt = $state(untrack(() => (paged === "last" ? 2 : 1)));
  const narrowed = $derived(paged === "exact" || paged === "last");
  /** The page's rows: `music_loop_NNN` for the search's 138, the archive's own order otherwise. */
  const virtual = $derived.by(() => {
    if (!paged) return [];
    const total = narrowed ? 138 : PER_PAGE;
    const from = (virtualAt - 1) * PER_PAGE;
    return Array.from({ length: Math.min(PER_PAGE, total - from) }, (_, i) => {
      const n = from + i + 1;
      const name = narrowed || n > 2 ? `music_loop_${String(n).padStart(3, "0")}` : ["battle_theme_loop", "ambient_forest"][n - 1];
      return { ...sound, id: 100_000 + n, name, favorite: false, package: sound.package ? { ...sound.package, name: GDC } : sound.package };
    });
  });
  const virtualPager = $derived(paged ? { page: virtualAt, pages: narrowed ? 2 : 100, more: !narrowed, perPage: PER_PAGE } : null);

  // ---- the Folders view's stand-in (`app/folders.svelte.ts` on `library_folders`) ----
  let place = $state<FolderPlace>(untrack(() => startFolder));
  let openFolders = $state<string[]>(untrack(() => [ROOT_KEY, ...lineage(startFolder).map(placeKey)]));
  const levels = $derived(folderLevels(assets));
  const libraryName = $derived(LIBRARIES.find((l) => l.id === place.libraryId)?.name);
  const folders = $derived({
    rows: treeRows(levels, new Set(openFolders), null, true),
    here: place,
    crumbs: crumbsOf(place, libraryName),
    tiles: levelFolders(levels.get(placeKey(place))).folders,
    tilesMore: false,
    loading: false,
  });
  function goTo(next: FolderPlace) {
    place = next;
    openFolders = [...new Set([...openFolders, ...lineage(next).map(placeKey)])];
  }
  /** The folder's own assets: a pack's (the fixture's deepest level); none above it. */
  const inPlace = (a: AssetDetail) => place.libraryId === a.library.id && place.path !== "" && a.package?.name === place.path;

  const library = $derived(shell.libraries.options.find((o) => o.id === shell.libraries.value && o.id !== "all"));
  const category = $derived(CATEGORIES.find((c) => c.value === shell.category && c.value !== "all"));

  /** What the shell constrains the result by, for the active-filter bar. */
  const constraints = $derived<Constraints>({
    query: shell.query,
    category: category ? { id: category.value as Exclude<Category, "all">, label: category.label } : undefined,
    status: shell.status.value === "all" ? undefined : shell.status.value,
    // Browse in Library on the pinned bundle selects its library (the prototype's sidebar row)
    library: paged ? { id: "gdc", name: GDC } : library ? { id: library.id, name: library.label } : undefined,
    pack: packName === null ? undefined : { id: assets.find((a) => a.package?.name === packName)?.package?.id ?? 0, name: packName },
  });

  function unconstrain(axis: ShellAxis) {
    if (axis === "query") shell.query = "";
    else if (axis === "type") shell.category = "all";
    else if (axis === "status") shell.status.value = "all";
    else if (axis === "library") shell.libraries.value = "all";
    else if (axis === "pack") packName = null;
  }

  /** The reset the sidebar's Library row performs (UI-SPEC §0.2), with a name and a place. */
  function clearFilters() {
    shell.query = "";
    shell.category = "all";
    shell.status.value = "all";
    shell.libraries.value = "all";
    filters = NO_FILTERS;
    view = { ...view, favoritesOnly: false };
  }

  /** Showing another asset, or none, stops what was playing: one sound at a time (UI-SPEC §13.2). */
  function showQuickLook(id: number | null) {
    quickLook = id;
    playback = null;
  }

  const peeked = $derived(assets.find((a) => a.id === quickLook) ?? null);

  // The tray's members and what an import of them would copy: the engine's answers (ENGINE-API
  // §6 `list_staged`, the dependency closure) — here, the fixture's.
  const stagedAssets = $derived(assets.filter((a) => a.staged));
  const closure = $derived(stagedFileCount(stagedAssets));

  // The tray's import run (UI-SPEC §16.2) as the engine would answer it (ENGINE-API §5.4): a pick
  // with a copy in the project is a conflict to ask about; skip leaves it, overwrite replaces it.
  // No plugin polls here, so the run copies (Level 1, UI-SPEC §16.3) and stays at its copying line.
  let trayRun = $state<TrayRun | null>(null);
  function importTray(existing: ExistingChoice) {
    const there = stagedAssets.filter((a) => a.imported_in.some((r) => r.project_id === project.id)).length;
    if (existing === "ask" && there > 0) {
      trayRun = { phase: "conflict", existing: there, picks: stagedAssets.length };
      return;
    }
    const skipped = existing === "overwrite" ? 0 : there;
    if (stagedAssets.length === skipped) {
      trayRun = null;
      say(`Already in ${project.name}: ${skipped} imported before — nothing copied`);
      return;
    }
    const overwriting = existing === "overwrite" ? there : 0;
    trayRun = { phase: "running", lines: runLines({ picks: stagedAssets.length - skipped, files: closure.files, skipped, overwriting, missing: closure.missing, dest: destPath(project), bridge: "copy" }) };
  }
  untrack(() => {
    if (importStep === null) return;
    importTray("ask");
    if (importStep === "running") importTray("skip");
  });

  function carryOut(intent: AssetIntent) {
    const hit = (a: AssetDetail) => intent.ids.includes(a.id);
    if (intent.action === "quick-look") {
      showQuickLook(intent.ids[0]);
    } else if (intent.action === "play") {
      // No audio here: the stand-in for the player only remembers what was asked.
      const id = intent.ids[0];
      playback = playback?.id === id ? { ...playback, playing: !playback.playing } : { id, playing: true, position: 0 };
    } else if (intent.action === "favorite") {
      assets = assets.map((a) => (hit(a) ? { ...a, favorite: intent.on ?? !a.favorite } : a));
      say(intent.on ? "★ Added to Favorites" : "Removed from Favorites");
    } else if (intent.action === "confirm") {
      // The person's Confirm (KANBAN R8); un-confirming here goes back to Identified, as an appraised asset's would.
      assets = assets.map((a) => (hit(a) ? { ...a, status: intent.on ? "confirmed" : "identified" } : a));
      say(intent.on ? "◆ Confirmed — you checked them" : "Unconfirmed");
    } else if (intent.action === "stage") {
      assets = assets.map((a) => (hit(a) ? { ...a, staged: intent.on ?? !a.staged } : a));
    } else if (intent.action === "import" && intent.ids.length === stagedAssets.length && stagedAssets.every(hit)) {
      importTray("ask");
    } else if (intent.action === "import") {
      const n = intent.ids.length;
      say(`Import ${n} ${n === 1 ? "asset" : "assets"} + linked files → ${project.name}/${destPath(project)}`);
    } else if (intent.action === "export") {
      say(`Export ${intent.ids.length} to a folder — the folder dialog opens in the app`);
    } else if (intent.action === "trash") {
      assets = assets.filter((a) => !hit(a));
      say(`Moved ${intent.ids.length} to Trash`);
    } else if (intent.action === "find-similar") {
      similarOf = intent.ids[0];
      selection.clear();
    } else if (intent.action === "tag-add" || intent.action === "tag-remove") {
      // The engine decides a tag's normal form; this stand-in lowercases, as the prototype does.
      const tag = (intent.tag ?? "").toLowerCase();
      const add = intent.action === "tag-add";
      assets = assets.map((a) => {
        if (!hit(a) || a.tags.some((t) => t.value === tag) === add) return a;
        const tags = add ? [...a.tags, { namespace: "free", value: tag, confidence: null, source: "manual" }] : a.tags.filter((t) => t.value !== tag);
        return { ...a, tags };
      });
      say(`${add ? "Added" : "Removed"} "${tag}" ${add ? "to" : "from"} ${intent.ids.length} ${intent.ids.length === 1 ? "asset" : "assets"}`);
    } else say(`${intent.action} · ${intent.ids.join(", ")}`);
  }
</script>

{#snippet panel()}
  {#if comparing}
    <Compare
      picks={picked.map((asset) => ({ asset, library: asset.library.name }))}
      onclose={() => selection.picks.clear()}
      onunpick={(id) => selection.picks.delete(id)}
      onkeep={(id) => {
        const intent = intentFor("trash", { targets: picked.filter((a) => a.id !== id), project });
        selection.moveTo(id);
        if (intent) carryOut(intent);
      }}
    />
  {:else if inspected}
    <Inspector
      asset={inspected}
      collections={COLLECTIONS}
      traits={TRAITS}
      {project}
      anchored
      onintent={carryOut}
      onclose={() => (selection.lead = null)}
      oncollection={setCollection}
      onaddtag={addTag}
      onopenasset={openAsset}
      onsearchtag={(tag) => (shell.query = tag)}
      onpack={(pack) => say(`Pack stats · ${pack.name}`)}
      onretrystages={() => say(`Retry · ${inspected.name}`)}
      similar={nearestTo(inspected.id)}
      onfindsimilar={() => {
        similarOf = inspected.id;
        selection.clear();
      }}
    />
  {:else}
    <InspectorTab last={reopenable} anchored onreopen={() => reopenable && selection.moveTo(reopenable.id)} />
  {/if}
{/snippet}

{#snippet notice()}
  <ConfigNotice recovered={configShown === "recovered" ? "config.json.corrupt-1795658400" : null} unreadable={configShown === "unreadable" ? "config.json: expected value at line 1 column 1" : null} ondismiss={() => (configShown = null)} />
{/snippet}

<Shell
  data={shell}
  {notice}
  gridSize={view.size}
  inspector={panel}
  inspectorOpen={inspected !== null || comparing}
  inspectorMin={comparing ? compareWidth(picked.length) : 0}
  {inspectorWidth}
  oninspectorwidth={(width) => {
    inspectorWidth = width;
    oninspectorwidth?.(width);
  }}
  onnavigate={(id) => (shell.route = id)}
  onmode={(m) => (shell.mode = m)}
  onquery={(q) => (shell.query = q)}
  oncategory={(c) => (shell.category = c)}
  onstatus={(s) => (shell.status.value = s)}
  onlibrary={(l) => (shell.libraries.value = l)}
>
  {#if shell.route === "favorites"}
    <FavoritesScreen
      assets={starred}
      starred={starred.length}
      {selection}
      {project}
      traits={TRAITS}
      thresholds={SIZE_THRESHOLDS}
      {quickLook}
      {playback}
      peaks={peeked?.media_type === "audio" ? wavePeaks(peeked.id) : null}
      meshes={FIXTURE_MESHES}
      onintent={carryOut}
      onquicklook={showQuickLook}
      onseek={(position) => quickLook !== null && (playback = { id: quickLook, playing: playback?.playing ?? false, position })}
      onbrowse={() => (shell.route = "library")}
      onpack={(pack) => say(`Pack stats · ${pack.name}`)}
      onsearchtag={(tag) => {
        shell.query = tag;
        shell.route = "library";
      }}
      {compareOffer}
      oncompare={() => (compareAsked = true)}
    />
  {:else if shell.route === "identify"}
    <IdentifyScreen
      assets={backlog}
      {progress}
      paused={run === "paused"}
      pause={run ? {} : { blocked: "Pausing a pass is not available in the specimen" }}
      onresume={() => say("▶ Resume")}
      onstop={() => say("Stop")}
      onretryfailed={() => say("Retry failed")}
      {selection}
      {project}
      traits={TRAITS}
      thresholds={SIZE_THRESHOLDS}
      {quickLook}
      {playback}
      peaks={peeked?.media_type === "audio" ? wavePeaks(peeked.id) : null}
      meshes={FIXTURE_MESHES}
      onintent={carryOut}
      onquicklook={showQuickLook}
      onidentifyall={() => say(`✦ Appraising ${backlog.length} — it runs in the background in the app`)}
      onappraise={(library) => say(`✦ Appraising ${library.name}`)}
      onbrowse={() => (shell.route = "library")}
      onpack={(pack) => say(`Pack stats · ${pack.name}`)}
      {compareOffer}
      oncompare={() => (compareAsked = true)}
    />
  {:else if ranked && rankedSource}
    <SimilarScreen
      source={rankedSource}
      embedded={ranked.embedded}
      {why}
      onsettings={() => say("Settings → Identify profile, in the app")}
      scores={ranked.scores}
      assets={ranked.assets.flatMap((a) => assets.filter((x) => x.id === a.id))}
      {view}
      {selection}
      {project}
      traits={TRAITS}
      thresholds={SIZE_THRESHOLDS}
      {quickLook}
      {playback}
      peaks={peeked?.media_type === "audio" ? wavePeaks(peeked.id) : null}
      meshes={FIXTURE_MESHES}
      {unreachable}
      onintent={carryOut}
      onquicklook={showQuickLook}
      onback={() => (similarOf = null)}
      onidentify={() => say(`✦ Identifying ${rankedSource.name} — it runs in the background in the app`)}
      onpack={(pack) => say(`Pack stats · ${pack.name}`)}
      onsearchtag={(tag) => ((similarOf = null), (shell.query = tag))}
    />
  {:else}
  <LibraryScreen
    assets={paged ? virtual : page}
    {search}
    matches={aiMatchMap}
    ranked={aiResult ? search.text : null}
    onaskai={() => {
      asked = shell.query.trim();
      shell.mode = "ai";
    }}
    onsettings={() => say("Settings → Identify profile, in the app")}
    {unreachable}
    count={paged ? (narrowed ? 138 : 10_000) : page.length}
    countAtLeast={paged === "first"}
    total={paged ? 12_499 : assets.length}
    scope={paged ? GDC : (library?.label ?? "all libraries")}
    pager={virtualPager}
    onpage={(dir) => (virtualAt = Math.max(1, Math.min(narrowed ? 2 : 125, virtualAt + dir)))}
    unidentified={shell.badges.identify ?? 0}
    {nudgeDismissed}
    unavailableLibraries={goneBands}
    onrelinklibrary={() => say("Settings → WATCHED SOURCES → Relink…, in the app")}
    ondismissunavailable={() => (goneDismissed = true)}
    {view}
    {filters}
    traitOptions={traitCounts(assets)}
    {constraints}
    favoriteCount={assets.filter((a) => a.favorite).length}
    {selection}
    {project}
    traits={TRAITS}
    thresholds={SIZE_THRESHOLDS}
    {quickLook}
    {playback}
    peaks={peeked?.media_type === "audio" ? wavePeaks(peeked.id) : null}
    meshes={FIXTURE_MESHES}
    onintent={carryOut}
    onquicklook={showQuickLook}
    onseek={(position) => quickLook !== null && (playback = { id: quickLook, playing: playback?.playing ?? false, position })}
    onview={(patch) => (view = { ...view, ...patch })}
    onfilterschange={(next) => (filters = next)}
    onunconstrain={unconstrain}
    onclearfilters={clearFilters}
    onidentify={() => (shell.route = "identify")}
    ondismissnudge={() => (nudgeDismissed = true)}
    onpack={(pack) => say(`Pack stats · ${pack.name}`)}
    onsearchtag={(tag) => (shell.query = tag)}
    {compareOffer}
    oncompare={() => (compareAsked = true)}
    folders={view.layout === "folders" ? folders : null}
    onfolder={goTo}
    ontogglefolder={(key, on) => (openFolders = on ? [...openFolders, key] : openFolders.filter((k) => k !== key))}
    onup={() => {
      const up = parentOf(place);
      if (up) goTo(up);
    }}
  />
  {/if}
</Shell>

<StagingTray
  items={stagedAssets}
  fileCount={closure.files}
  missing={closure.missing}
  {project}
  open={trayOpen}
  onintent={carryOut}
  ondest={(dest_subfolder) => (project = { ...project, dest_subfolder })}
  onopen={(next) => (trayOpen = next)}
  run={trayRun}
  onchoose={(choice) => (choice === null ? (trayRun = null) : importTray(choice))}
/>

{#if said}
  <div class="said">
    <Toast tone="gold" message={said} ondismiss={() => (said = null)} />
  </div>
{/if}

<style>
  /* The specimen's own feedback, left of the tray's corner (UI-SPEC §18). */
  .said {
    position: fixed;
    right: calc(var(--tray-w) + var(--space-32));
    bottom: var(--space-16);
    z-index: var(--z-toast);
  }
</style>
