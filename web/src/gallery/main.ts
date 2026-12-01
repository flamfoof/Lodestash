import "../styles/app.css";
import { mount, type ComponentProps } from "svelte";
import ApprovalSpecimen from "./ApprovalSpecimen.svelte";
import CollectionsSpecimen from "./CollectionsSpecimen.svelte";
import ConnectSpecimen from "./ConnectSpecimen.svelte";
import DialogSpecimen from "./DialogSpecimen.svelte";
import DropSpecimen from "./DropSpecimen.svelte";
import DuplicatesSpecimen from "./DuplicatesSpecimen.svelte";
import EngineScreen from "../app/EngineScreen.svelte";
import Gallery from "./Gallery.svelte";
import LibrarySpecimen from "./LibrarySpecimen.svelte";
import OnboardingSpecimen from "./OnboardingSpecimen.svelte";
import PackagesSpecimen from "./PackagesSpecimen.svelte";
import PaletteSpecimen from "./PaletteSpecimen.svelte";
import SettingsSpecimen from "./SettingsSpecimen.svelte";
import ShellSpecimen from "./ShellSpecimen.svelte";
import StatsSpecimen from "./StatsSpecimen.svelte";
import TraitsSpecimen from "./TraitsSpecimen.svelte";
import TrashSpecimen from "./TrashSpecimen.svelte";
import UnitySpecimen from "./UnitySpecimen.svelte";
import { keymap } from "../app/keymap.svelte";
import { setAppRoot } from "../app/overlay";

const target = document.getElementById("gallery");
if (!target) throw new Error("#gallery missing from gallery.html");

keymap.attach(window);
setAppRoot(target);

type LibraryProps = ComponentProps<typeof LibrarySpecimen>;

/**
 * The Library specimen pages, by hash: each starts the screen in one state of the design contract
 * (docs/design/contract.json), which the gate measures full-window with positions.
 */
const LIBRARY: Record<string, LibraryProps> = {
  // contract state `library`
  "#library": {},
  // `library+inspector`: the first asset selected
  "#library-inspector": { select: 1 },
  // `library+filters`: ⚑ open with one value chosen in each group
  "#library-filters": { filters: { traits: ["rock"], tris: ["le1k"], sizes: ["M"] }, open: "filters" },
  // `library+picks`: the first three cards picked — the bulk bar
  "#library-picks": { picks: [1, 2, 3] },
  // `library+compare`: two picked — Rock_Mossy_03 and Rock_Mossy_L — open Compare (UI-SPEC §13)
  "#library-compare": { picks: [2, 19] },
  // `library+compare+4`: four picked, and the bulk bar's ⇔ Compare 4 pressed
  "#library-compare-4": { picks: [1, 2, 19, 8], compare: true },
  // `favorites+compare`, `identify+compare` (designs 10 §1): the same pane on Favorites — Beaver_LowPoly
  // and Rock_Mossy_03 of the three starred — and on Identify, three of the backlog and ⇔ Compare 3
  "#favorites-compare": { screen: "favorites", favorites: [1, 2, 3], picks: [1, 2] },
  "#identify-compare": { screen: "identify", picks: [5, 6, 16], compare: true },
  // `library+folders`, `library+folders+pack`: the third stop — the Asset Store library (its packs
  // as tiles), then its RPG SFX pack (the pack's assets as cards)
  "#library-folders": { layout: "folders", folder: { libraryId: 3, path: "" } },
  "#library-folders-pack": { layout: "folders", folder: { libraryId: 3, path: "RPG SFX" } },
  // `library+folders+narrow`, `+open`: in RPG SFX with its first two picked — Compare's 460 px leave
  // the view under 900 px, so the tree folds behind ▤ Folders; and the toggle pressed
  "#library-folders-narrow": { layout: "folders", folder: { libraryId: 3, path: "RPG SFX" }, picks: [8, 9] },
  "#library-folders-narrow-open": { layout: "folders", folder: { libraryId: 3, path: "RPG SFX" }, picks: [8, 9], open: "folders" },
  // `similar`, `similar+unencoded`: Find similar on Beaver_LowPoly (nine neighbours, nearest first)
  // and on SM_Asset_0117, which is Unidentified and so not encoded
  "#similar": { similar: 1 },
  "#similar-unencoded": { similar: 5 },
  // `similar+list`: the same ranking in the ☰ list — each row's match chip before its status
  "#similar-list": { similar: 1, layout: "list" },
  // `similar+nomodel`, `similar+none`: the same Unidentified asset while no model is installed to
  // encode it; and ambience_cave_loop, which is encoded and has nothing near it
  "#similar-nomodel": { similar: 5, noModel: true },
  "#similar-none": { similar: 10 },
  // `library+nomatch`, `library+ai+waiting`, `library+ai+nomodel`: the Library's empty states (ADR-0029) —
  // a Tags query nothing matches (✦ Ask AI is offered); AI with text not asked yet; AI with no search model
  "#library-nomatch": { query: "mossy boulder" },
  // `library+paged`, `+exact`, `+last` (designs 2 §21): the audio bundle browsed in the Library — a
  // virtual library past one page: its first page under `10000+`; narrowed to 138, page 1 and page 2
  "#library-paged": { paged: "first" },
  "#library-paged-exact": { paged: "exact" },
  "#library-paged-last": { paged: "last" },
  "#library-ai-waiting": { mode: "ai", query: "pickup sound for rocks" },
  "#library-ai-nomodel": { mode: "ai", query: "pickup sound for rocks", noModel: true },
  // `library+ai+results` (designs 13): "mossy rock" asked — the head's `✦ 4 ranked matches`, each
  // card's match a share of the best one's (ADR-0037)
  "#library-ai-results": { mode: "ai", query: "mossy rock", asked: true },
  // `library+missing`: the Humble library, where ui_frame_gold's file cannot be reached — the plate;
  // `quicklook+unreachable`: its Quick Look — the panel over the hatched stage
  "#library-missing": { library: "4" },
  // `library+unavailable` (KANBAN R8): the Humble library's folder gone — the band, the sidebar's ✕, the plates
  "#library-unavailable": { libraryGone: "Humble" },
  "#quicklook-unreachable": { quickLook: 15 },
  // `quicklook+archive` (designs 10 §3): RPG SFX's archive gone — rock_pickup_01's Quick Look, Retarget…
  "#quicklook-archive": { archiveGone: "RPG SFX", quickLook: 8 },
  // `library+list`: the view toggle's second stop
  "#library-list": { layout: "list" },
  // `library+list+picks` (designs 3 §1): the first row picked by its box — the bulk bar, every row's box
  "#library-list-picks": { layout: "list", picks: [1] },
  // `library+constrained`, `library+pack` (designs 3 §5): the active-filter bar's other chips — ♪ Sounds,
  // Identified and ★ Favorites over footstep_grass_03 starred; Packages' Browse → on Forest Pack
  "#library-constrained": { category: "sound", status: "identified", favorites: [9], favoritesOnly: true },
  "#library-pack": { pack: "Forest Pack" },
  // `library+config`, `+unreadable` (designs 3 §7): the engine's config notices over the Library
  "#library-config": { config: "recovered" },
  "#library-config-unreadable": { config: "unreadable" },
  // `quicklook`, `quicklook+sound`, `quicklook+image`: Quick Look per media type
  "#quicklook": { quickLook: 1 },
  "#quicklook-sound": { quickLook: 8 },
  "#quicklook-image": { quickLook: 13 },
  // `quicklook+material` (designs 11): Rock_Mossy_Mat (the prototype's `ls-material`) on its shader ball, its maps named
  "#quicklook-material": { material: true, quickLook: 22 },
  // `staging`: two models and a sound staged — the tray
  "#staging": { staged: [1, 2, 8] },
  // `staging+conflict`, `staging+running` (UI-SPEC §16.2): the same picks, Import all pressed —
  // Beaver_LowPoly and rock_pickup_01 are in MyRPG already; then Skip existing, copying
  "#staging-conflict": { staged: [1, 2, 8], importStep: "conflict" },
  "#staging-running": { staged: [1, 2, 8], importStep: "running" },
  // `staging+empty`: nothing staged, and the tray's tab pressed — the empty tray
  "#staging-empty": { trayOpen: true },
  // `favorites`: the first three assets starred; `favorites+empty`: none (plan P7 Screens A)
  "#favorites": { screen: "favorites", favorites: [1, 2, 3] },
  "#favorites-empty": { screen: "favorites" },
  // `identify`: the backlog as the prototype opens it — five Unidentified
  "#identify": { screen: "identify" },
  // `identify+paused`: a pass paused after its first asset; `identify+failed`, `library+inspector+failed`,
  // `library+filters+failed`: untitled_scan_08's Visual search stage failed — Identify's band, its
  // inspector, and ⚑ with ! stage failed on
  "#identify-paused": { screen: "identify", run: "paused" },
  "#identify-failed": { screen: "identify", failed: true },
  "#library-inspector-failed": { failed: true, select: 18 },
  "#library-filters-failed": { failed: true, filters: { traits: [], tris: [], sizes: [], failed: true }, open: "filters" },
};

/** The Trash's pages (plan P7 Screens A): contract states `trash` and `trash+empty`. */
const TRASH: Record<string, ComponentProps<typeof TrashSpecimen>> = {
  // Rock_Mossy_L removed — what the prototype's duplicate review leaves in the Trash
  "#trash": { removed: [19] },
  "#trash-empty": {},
  // `trash+packed`: Grass_Ground_D — the Asset Store copy the duplicate review removed — has no file of its own
  "#trash-packed": { removed: [102], packed: true },
};

// `#shell` is the frame alone; anything else that is not a screen's page is the primitive sheet.
function page() {
  const library = LIBRARY[location.hash];
  if (library) return mount(LibrarySpecimen, { target: target!, props: library });
  // contract state `collections`: the prototype's two
  if (location.hash === "#collections") return mount(CollectionsSpecimen, { target: target! });
  // contract states `collections+ask`, `traits+ask`: a collection's ✕ and a trait's ✕ ask first
  if (location.hash === "#collections-ask") return mount(CollectionsSpecimen, { target: target!, props: { ask: true } });
  // contract state `collections+refused`: a taken name typed in the head — the red edge and the reason under it
  if (location.hash === "#collections-refused") return mount(CollectionsSpecimen, { target: target!, props: { refused: true } });
  // contract state `collections+rename`: the first card's name pressed — renamed in place
  if (location.hash === "#collections-rename") return mount(CollectionsSpecimen, { target: target!, props: { rename: true } });
  if (location.hash === "#traits-ask") return mount(TraitsSpecimen, { target: target!, props: { ask: true } });
  // contract states `duplicates`, `duplicates+three`, `duplicates+done`: the prototype's four groups,
  // as opened; the first kept and ↓ to the three-member one; every one decided
  if (location.hash === "#duplicates") return mount(DuplicatesSpecimen, { target: target! });
  if (location.hash === "#duplicates-three") return mount(DuplicatesSpecimen, { target: target!, props: { state: "three" } });
  if (location.hash === "#duplicates-done") return mount(DuplicatesSpecimen, { target: target!, props: { state: "done" } });
  // contract state `stats`: the Overview
  if (location.hash === "#stats") return mount(StatsSpecimen, { target: target! });
  // contract state `stats+graph`: ◉ Tag Graph — the canvas, its zoom, legend and label
  if (location.hash === "#stats-graph") return mount(StatsSpecimen, { target: target!, props: { graph: true } });
  // contract state `packages`: the prototype's eight packs by publisher; and none at all
  if (location.hash === "#packages") return mount(PackagesSpecimen, { target: target! });
  // contract state `packstats`: Forest Pack's ◉ Stats — the modal with its folders and switches
  if (location.hash === "#packstats") return mount(PackagesSpecimen, { target: target!, props: { stats: true } });
  if (location.hash === "#packages-empty") return mount(PackagesSpecimen, { target: target!, props: { empty: true } });
  // contract state `unity`: the prototype's two archives; and none
  if (location.hash === "#unity") return mount(UnitySpecimen, { target: target! });
  if (location.hash === "#unity-empty") return mount(UnitySpecimen, { target: target!, props: { empty: true } });
  // contract states `unity+pack`, `+model`, `+image`, `+sound`, `+nopreview`, `+prefab`, `+script`, `+added`, `+synced`: the City Pack's
  // browser on the prototype's sample archive — as it opens; two ticked and a model shown; Textures
  // and an extracted texture; a sound; a prefab (no picture, the walk stopped); the prefab after
  // ⇢ Add to project, its row not importable (`+added`); ↻ Sync's toast
  const pack = /^#unity-pack(?:-(model|image|sound|nopreview|prefab|script|added|synced))?$/.exec(location.hash);
  if (pack) return mount(UnitySpecimen, { target: target!, props: { pack: (pack[1] ?? "open") as "open" | "model" | "image" | "sound" | "nopreview" | "prefab" | "script" | "added" | "synced" } });
  // contract states `jobs`, `jobs+done`, `jobs+stopped`: the City Pack's browser with the jobs dock over
  // it — an extraction of two entries one in, ended, and stopped half-way
  const job = /^#jobs(?:-(done|stopped|waiting))?$/.exec(location.hash);
  if (job) return mount(UnitySpecimen, { target: target!, props: { pack: "open", jobs: (job[1] ?? "running") as "running" | "done" | "stopped" | "waiting" } });
  // contract state `approval` (R9): an agent's write_tags, the approval prompt open over the Library;
  // `jobs+waiting` above is the same request after Later — waiting in the dock with Review…
  if (location.hash === "#approval") return mount(ApprovalSpecimen, { target: target! });
  // contract state `traits`: the prototype's vocabulary; and the Mapping tab (not in the prototype)
  // `damaged`, `damaged+ask` (ADR-0041): the engine screen on a catalog that failed its integrity
  // check, offering the prototype's backup (a daily copy taken 1 Dec 2026, 09:30 on this machine's
  // clock); `-ask` presses Restore this backup… — the confirm.
  if (location.hash === "#damaged" || location.hash === "#damaged-ask") {
    const backup = { file: "catalog.db.daily-20261201-093000.bak", kind: "daily", taken_at: new Date(2026, 11, 1, 9, 30).getTime() / 1000 };
    const view = { kind: "failed" as const, code: "catalog_damaged", message: "", backup };
    const app = mount(EngineScreen, { target: target!, props: { view, onrestore: async () => null } });
    if (location.hash === "#damaged-ask") queueMicrotask(() => document.querySelector<HTMLElement>('[data-anchor="engine.restore"]')?.click());
    return app;
  }
  if (location.hash === "#traits") return mount(TraitsSpecimen, { target: target! });
  // contract states `traits+mapping`, `traits+mapping+rules`: the prototype's Fantasy RPG; and its Rock chosen
  if (location.hash === "#traits-mapping") return mount(TraitsSpecimen, { target: target!, props: { tab: "mapping" } });
  if (location.hash === "#traits-mapping-rules") return mount(TraitsSpecimen, { target: target!, props: { tab: "mapping", rock: true } });
  // contract state `settings`: the top of its scroll
  if (location.hash === "#settings") return mount(SettingsSpecimen, { target: target! });
  // contract state `settings+mcp`: MODEL CONTEXT PROTOCOL switched on and listening
  if (location.hash === "#settings-mcp") return mount(SettingsSpecimen, { target: target!, props: { mcp: true } });
  // contract states `settings+mcp+review`, `+remote`, `+nobytes`: FILE BYTES TO AGENTS (ADR-0032) on the
  // prototype's upgraded profile — Review → pressed, the destination marked remote, the master off
  if (location.hash === "#settings-mcp-review") return mount(SettingsSpecimen, { target: target!, props: { mcp: true, bytes: "review" } });
  if (location.hash === "#settings-mcp-remote") return mount(SettingsSpecimen, { target: target!, props: { mcp: true, bytes: "remote" } });
  if (location.hash === "#settings-mcp-nobytes") return mount(SettingsSpecimen, { target: target!, props: { mcp: true, bytes: "nobytes" } });
  // contract state `settings+mcp+two` (designs 3 §6): a second destination added — Remove on each, + Add destination
  if (location.hash === "#settings-mcp-two") return mount(SettingsSpecimen, { target: target!, props: { mcp: true, bytes: "two" } });
  // contract states `settings+mcp+readonly` and `settings+mcp+token` (R14): ALLOWED ACTIONS' Read-only
  // pressed; the destination given its own access token (ADR-0044)
  if (location.hash === "#settings-mcp-readonly") return mount(SettingsSpecimen, { target: target!, props: { mcp: true, preset: "readonly" } });
  if (location.hash === "#settings-mcp-token") return mount(SettingsSpecimen, { target: target!, props: { mcp: true, bytes: "token" } });
  // contract states `settings+models`, `+ask`, `+none`: IDENTIFY PROFILE's local models — both installed;
  // Remove models… pressed (the destructive confirm, Cancel focused); neither downloaded
  if (location.hash === "#settings-models") return mount(SettingsSpecimen, { target: target!, props: { local: "installed" } });
  if (location.hash === "#settings-models-ask") return mount(SettingsSpecimen, { target: target!, props: { local: "ask" } });
  if (location.hash === "#settings-models-none") return mount(SettingsSpecimen, { target: target!, props: { local: "none" } });
  // contract states `settings+missing`, `+locate`, `+verdict`, `+refused`: the Humble source's missing file —
  // the panel; Locate… where there is no file dialog; the verdict on the same bytes, and on another file
  // contract states `settings+cloud`, `+cloud+tested`, `+storage`, `+requests` (designs 2 §16): the four
  // cards below MODEL CONTEXT PROTOCOL on the prototype's answers; CLOUD TAGGING on and Test answered
  if (location.hash === "#settings-cloud" || location.hash === "#settings-requests") return mount(SettingsSpecimen, { target: target!, props: { drawn: true } });
  // …and `settings+storage` (designs 4): scrolled, as the contract's step is, to PREVIEW CACHE's head
  if (location.hash === "#settings-storage") return mount(SettingsSpecimen, { target: target!, props: { drawn: true, at: "storage.cache.heading" } });
  // …and `settings+about` (release review M9; plan r3-logs-about): the last card, scrolled to its heading
  if (location.hash === "#settings-about") return mount(SettingsSpecimen, { target: target!, props: { drawn: true, at: "about.heading" } });
  if (location.hash === "#settings-cloud-tested") return mount(SettingsSpecimen, { target: target!, props: { drawn: true, cloud: "tested" } });
  // `settings+missing+folder` and `+verdict` (designs 12 §2): a folder of missing files
  const moved = /^#settings-missing-folder(?:-(verdict))?$/.exec(location.hash);
  if (moved) return mount(SettingsSpecimen, { target: target!, props: { moved: (moved[1] ?? "open") as "open" | "verdict" } });
  const lost = /^#settings-missing(?:-(locate|verdict|refused))?$/.exec(location.hash);
  if (lost) return mount(SettingsSpecimen, { target: target!, props: { lost: (lost[1] ?? "open") as "open" | "locate" | "verdict" | "refused" } });
  // contract states `connect` and `connect+confirm`: the wizard's two steps; and step 1 with no candidates
  if (location.hash === "#connect") return mount(ConnectSpecimen, { target: target! });
  if (location.hash === "#connect-confirm") return mount(ConnectSpecimen, { target: target!, props: { step: "confirm" } });
  // contract state `connect+refused`: step 2 with a destination outside Assets/
  if (location.hash === "#connect-refused") return mount(ConnectSpecimen, { target: target!, props: { step: "confirm", refused: true } });
  if (location.hash === "#connect-none") return mount(ConnectSpecimen, { target: target!, props: { none: true } });
  // contract state `onboarding`: the first-run panel, step 1, on the prototype's two sources
  if (location.hash === "#onboarding") return mount(OnboardingSpecimen, { target: target! });
  // contract states `onboarding+typed`, `+scan`, `+done`, `+done+off`: the path field open and focused;
  // step 2 with one of two sources finished; every source ended — appraisal started, or switched off
  const firstRun = /^#onboarding-(typed|scan|done|done-off)$/.exec(location.hash);
  if (firstRun) return mount(OnboardingSpecimen, { target: target!, props: { step: firstRun[1] as "typed" | "scan" | "done" | "done-off" } });
  // contract states `palette`, `palette+query`, `palette+refused`, `palette+none`: the command palette over the Library
  if (location.hash === "#palette") return mount(PaletteSpecimen, { target: target! });
  if (location.hash === "#palette-query") return mount(PaletteSpecimen, { target: target!, props: { query: "rock" } });
  if (location.hash === "#palette-refused") return mount(PaletteSpecimen, { target: target!, props: { query: "stage", enter: true } });
  if (location.hash === "#palette-none") return mount(PaletteSpecimen, { target: target!, props: { query: "xyzzy" } });
  // contract states `drop+over` and `drop+ask`: drag-in over the Library
  if (location.hash === "#drop-over") return mount(DropSpecimen, { target: target!, props: { step: "over" } });
  if (location.hash === "#drop-ask") return mount(DropSpecimen, { target: target!, props: { step: "ask" } });
  // contract state `drop+none`: the same paths dropped again — every one refused, Close alone
  if (location.hash === "#drop-none") return mount(DropSpecimen, { target: target!, props: { step: "none" } });
  // contract states `tags`, `tags+set`, `tags+refused`: Edit tags… on Beaver_LowPoly, on three picks
  // (Beaver_LowPoly and the two mossy rocks), and with a namespace the person cannot write in typed
  if (location.hash === "#tags") return mount(DialogSpecimen, { target: target!, props: { dialog: "tags", ids: [1] } });
  if (location.hash === "#tags-set") return mount(DialogSpecimen, { target: target!, props: { dialog: "tags", ids: [1, 2, 19] } });
  if (location.hash === "#tags-refused") return mount(DialogSpecimen, { target: target!, props: { dialog: "tags", ids: [1], text: "colour:red" } });
  // contract states `collect`, `collect+refused`: Add to collection… on Beaver_LowPoly; a taken name
  if (location.hash === "#collect") return mount(DialogSpecimen, { target: target!, props: { dialog: "collect", ids: [1] } });
  if (location.hash === "#collect-refused") return mount(DialogSpecimen, { target: target!, props: { dialog: "collect", ids: [1], text: "forest ambience", refuse: true } });
  const trash = TRASH[location.hash];
  if (trash) return mount(TrashSpecimen, { target: target!, props: trash });
  if (location.hash === "#shell") return mount(ShellSpecimen, { target: target! });
  return mount(Gallery, { target: target! });
}

export default page();
