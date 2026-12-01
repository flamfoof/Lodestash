// The prototype states the contract covers. Each state starts from a fresh page load and runs its
// steps. `root` scopes the vocabulary walk; `screen` is the data-screen-label that must be visible
// once the steps ran (the extractor fails loudly if it is not — the canvas changed).
//
// The app gate (spec §10.4) drives the real app into the same named states by its own steps.

import { clickCss, clickText, settle, stopClock } from "./lib/prototype.mjs";

/**
 * Wait until the prototype has drawn its first screen — the onboarding panel with its visible
 * **Open library →** — before a state's first step (designs 9 B3). The page's load says nothing
 * about it: the runtime boots on DOMContentLoaded, compiles the logic class and renders without
 * a request, so `networkidle` and the fonts can both be done while nothing is on screen yet. On a
 * loaded CI runner that took longer than the settle after them, and `collections+refused`'s first
 * click found no button (CI run 46402082227). Every state starts here, so every state waits.
 */
export async function booted(page, timeout = 30_000) {
  await page.waitForFunction(
    () => {
      const own = (el) => [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent).join(" ").replace(/\s+/g, " ").trim();
      const panel = document.querySelector('[data-screen-label="First-run onboarding"]');
      return !!panel && [...panel.querySelectorAll("*")].some((e) => {
        const r = e.getBoundingClientRect();
        return own(e) === "Open library →" && r.width > 0 && r.height > 0;
      });
    },
    null,
    { timeout, polling: 100 },
  );
}

const openLibrary = (page) => clickText(page, "Open library →");
const nav = (label) => async (page) => {
  await openLibrary(page);
  await clickText(page, label);
};

const LIBRARY = '[data-screen-label="Library"]';
const FAVORITES = '[data-screen-label="Favorites"]';
const IDENTIFY = '[data-screen-label="Identify mode"]';
/** A card's ⤢, by the card's place in the prototype's order (0 Beaver_LowPoly … 18 Rock_Mossy_L). */
const quickLook = (index) => async (page) => {
  await openLibrary(page);
  await clickCss(page, `${LIBRARY} [title="Full-size preview"]`, index);
};

export const STATES = {
  onboarding: { screen: "First-run onboarding", steps: async () => {} },
  library: { screen: "Library", steps: openLibrary },
  // AI search mode recolours the search well and mode toggle (arcane rings); nothing else draws them.
  "library+ai": {
    screen: "Library",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "✦ AI");
    },
  },
  "library+inspector": {
    screen: "Inspector",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "Beaver_LowPoly");
    },
  },
  // ⚑ open with one value chosen in each group — rock ∧ ≤ 1k ∧ M leaves the two mossy rocks — so
  // the on and the off form of every chip is drawn and the button carries its count.
  "library+filters": {
    screen: "Library",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "⚑ Filters");
      await clickText(page, "rock"); // the popover's chip comes before any card's in the document
      await clickText(page, "≤ 1k");
      await clickText(page, "M"); // the size chip's letter; nothing else is a bare "M"
    },
  },
  // The first three cards picked: the bulk bar, and a pick box that is on.
  "library+picks": {
    screen: "Library",
    steps: async (page) => {
      await openLibrary(page);
      for (const i of [0, 1, 2]) await clickCss(page, `${LIBRARY} [title="Select for bulk actions"]`, i);
    },
  },
  // Compare (UI-SPEC §13, drawn 2026-11-23): two cards picked — Rock_Mossy_03 (1) and Rock_Mossy_L
  // (18), the near-duplicate pair — open it in the inspector's column, 460 px.
  "library+compare": {
    screen: "Compare",
    steps: async (page) => {
      await openLibrary(page);
      for (const i of [1, 18]) await clickCss(page, `${LIBRARY} [title="Select for bulk actions"]`, i);
    },
  },
  // Four picked (the three models and a sound): the bulk bar offers ⇔ Compare 4, and the column
  // widens by 120 px a member past two.
  "library+compare+4": {
    screen: "Compare",
    steps: async (page) => {
      await openLibrary(page);
      for (const i of [0, 1, 18, 7]) await clickCss(page, `${LIBRARY} [title="Select for bulk actions"]`, i);
      await clickText(page, "⇔ Compare 4");
    },
  },
  "library+list": {
    screen: "Library",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "☰");
    },
  },
  // The ☰ stop with the first row picked by its box (drawn 2026-11-26, plan designs 3 §1): the bulk
  // bar over the list, and the pick box on every row while anything is picked — on, and off.
  "library+list+picks": {
    screen: "Library",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "☰");
      await clickCss(page, `${LIBRARY} [title="Select for bulk actions"]`, 0);
    },
  },
  // The active-filter bar's other chips (designs 3 §5): ♪ Sounds, the sidebar's Identified, and ★
  // Favorites over the one sound starred first (its toast waited out) — a type's diamond, a
  // status's gem, the star; and a pack's, from Packages' first Browse → (Forest Pack).
  "library+constrained": {
    screen: "Active filters",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "♪ Sounds");
      await clickText(page, "Identified", 1); // the sidebar facet: the top bar's meter says it first
      await clickCss(page, `${LIBRARY} [title="Favorite"]`, 0);
      await settle(page, 3400);
      await clickText(page, "★ Favorites");
    },
  },
  "library+pack": { screen: "Active filters", steps: async (page) => { await nav("Packages")(page); await clickText(page, "Browse →"); } },
  // The engine's config notices over the Library (designs 3 §7), as the app built them. No step a
  // person takes reaches either: the prototype's `ls-config` window event stands in for the engine.
  "library+config": { screen: "Config notice", steps: async (page) => { await openLibrary(page); await configEvent(page, "recovered"); } },
  "library+config+unreadable": { screen: "Config unreadable", steps: async (page) => { await openLibrary(page); await configEvent(page, "unreadable"); } },
  // A damaged catalog (ADR-0041): the engine screen offering the newest good backup, and its
  // restore confirm. The engine's integrity check reaches it; the `ls-damaged` window event stands in.
  damaged: { screen: "Catalog damaged", steps: damagedEvent },
  "damaged+ask": {
    screen: "Confirm",
    steps: async (page) => {
      await damagedEvent(page);
      await clickText(page, "Restore this backup…");
    },
  },
  // Quick Look per media type: a model (Beaver_LowPoly), a sound (rock_pickup_01), an image
  // (bark_oak_albedo). The ⤢ also selects the asset, so the inspector is open behind the scrim.
  quicklook: { screen: "Quick Look", steps: quickLook(0) },
  "quicklook+sound": { screen: "Quick Look", steps: quickLook(7) },
  "quicklook+image": { screen: "Quick Look", steps: quickLook(12) },
  // A material on its shader ball (designs 11; UI-SPEC §14): the sample's Library holds no material,
  // so the window event `ls-material` adds Forest Pack's Rock_Mossy_Mat (no other state moves); its
  // ⤢ — the twentieth card — opens Quick Look: the ball, its maps top left, the live caption.
  "quicklook+material": {
    screen: "Material maps",
    steps: async (page) => {
      await openLibrary(page);
      await page.evaluate(() => window.dispatchEvent(new CustomEvent("ls-material")));
      await settle(page, 300);
      await clickCss(page, `${LIBRARY} [title="Full-size preview"]`, 19);
    },
  },
  // Two models and a sound staged. Each "+ stage" raises a 3.2 s toast: wait them out, so what
  // is measured does not depend on timing.
  staging: {
    screen: "Staging tray",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "+ stage", 0); // Beaver_LowPoly
      await clickText(page, "+ stage", 0); // Rock_Mossy_03 — the first card now reads "✓ staged"
      await clickText(page, "+ stage", 5); // rock_pickup_01
      await settle(page, 3400);
    },
  },
  // The import run (UI-SPEC §16.2): the same three staged, then the tray's Export to → pressed.
  // Beaver_LowPoly and rock_pickup_01 are in the project already, so the tray asks — the amber
  // panel, Overwrite / Skip existing / ✕, in place of the button and its caption.
  "staging+conflict": {
    screen: "Staging tray",
    steps: async (page) => {
      await STATES.staging.steps(page);
      await clickText(page, "Export to →");
    },
  },
  // …answered Skip existing: the log, a line every 600 ms on the prototype's timers. The page's
  // clock is stopped first and stepped until the third line (resolve, skipping 2, copying) is
  // drawn — before the "done" line and the tray's clearing a second later: a fixed moment, not a
  // race. The app's run waits at its third line too, for the editor (UI-SPEC §16.2).
  "staging+running": {
    screen: "Staging tray",
    steps: async (page) => {
      await STATES.staging.steps(page);
      await clickText(page, "Export to →");
      if (!page.virtualTime) await page.clock.install(); // on virtual time it is stopped already
      await clickText(page, "Skip existing");
      const lines = () =>
        page.evaluate(() => document.querySelectorAll('[data-screen-label="Staging tray"] > div:nth-child(5) > div').length);
      for (let i = 0; i < 40 && (await lines()) < 3; i++) await page.clock.runFor(50);
      if ((await lines()) !== 3) throw new Error(`the running log shows ${await lines()} lines, not 3`);
      await settle(page, 300);
    },
  },
  // Nothing staged: the tray is its tab, bottom right (drawn in every Library-family state, and
  // measured in `library`). Pressing the tab opens the empty tray; "hide" puts the tab back.
  "staging+empty": {
    screen: "Staging tray",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "⟡ Staging");
    },
  },
  // The first three cards starred in the Library (Beaver_LowPoly, Rock_Mossy_03, Sword_Iron_02),
  // then the screen; each star raises a toast, waited out. The fresh page is the empty state.
  favorites: {
    screen: "Favorites",
    steps: async (page) => {
      await openLibrary(page);
      for (const i of [0, 1, 2]) await clickCss(page, `${LIBRARY} [title="Favorite"]`, i);
      await clickText(page, "Favorites");
      await settle(page, 3400);
    },
  },
  "favorites+empty": { screen: "Favorites", steps: nav("Favorites") },
  // Compare beyond the Library (designs 10 §1; UI-SPEC §13): the three starred as `favorites` does,
  // then two of them picked on Favorites — Beaver_LowPoly and Rock_Mossy_03 — open it, 460 px.
  "favorites+compare": {
    screen: "Compare",
    steps: async (page) => {
      await openLibrary(page);
      for (const i of [0, 1, 2]) await clickCss(page, `${LIBRARY} [title="Favorite"]`, i);
      await clickText(page, "Favorites");
      await settle(page, 3400);
      for (const i of [0, 1]) await clickCss(page, `${FAVORITES} [title="Select for bulk actions"]`, i);
    },
  },
  identify: { screen: "Identify mode", steps: nav("Identify") },
  // …and on Identify: three of the backlog picked — SM_Asset_0117, mesh_export_final2 and
  // tex_0042 — the bulk bar (no ⟡ Stage all there) offers ⇔ Compare 3, and the column is 580 px.
  "identify+compare": {
    screen: "Compare",
    steps: async (page) => {
      await nav("Identify")(page);
      for (const i of [0, 1, 3]) await clickCss(page, `${IDENTIFY} [title="Select for bulk actions"]`, i);
      await clickText(page, "⇔ Compare 3");
    },
  },
  collections: { screen: "Collections", steps: nav("Collections") },
  packages: { screen: "Packages", steps: nav("Packages") },
  unity: { screen: "Unity Assets", steps: nav("Unity Assets") },
  traits: { screen: "Trait library", steps: nav("Traits") },
  stats: { screen: "Stats", steps: nav("Stats") },
  // The review queue (UI-SPEC §5, drawn 2026-11-23): four groups, the first (Rock_Mossy_03 against
  // Rock_Mossy_L) open in the compare pane.
  duplicates: { screen: "Duplicate review", steps: nav("Duplicates") },
  // Keep both on the first group: it stays in the list, dimmed with its outcome, and the cursor
  // moves on; ↓ by keyboard to the third (three members: the keeper against `2 of 3`), so the
  // focused row carries the focus ring. The toast is waited out.
  "duplicates+three": {
    screen: "Duplicate review",
    steps: async (page) => {
      await nav("Duplicates")(page);
      await clickText(page, "Keep both");
      await page.keyboard.press("ArrowDown");
      await settle(page, 3400);
    },
  },
  // Every group decided: the list keeps the four rows, dimmed with their outcomes, and the pane
  // says there is nothing left. The third group takes two decisions (two members to the keeper).
  "duplicates+done": {
    screen: "Duplicate review",
    steps: async (page) => {
      await nav("Duplicates")(page);
      for (let i = 0; i < 5; i++) await clickText(page, "Keep both");
      await settle(page, 3400);
    },
  },
  // The prototype's one way into the Trash is the duplicate review: its "Remove duplicate"
  // leaves one row (Rock_Mossy_L). The toast it raises is waited out, as in `staging`.
  trash: {
    screen: "Trash",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "Duplicates");
      await clickText(page, "Remove duplicate");
      await clickText(page, "Trash");
      await settle(page, 3400);
    },
  },
  "trash+empty": { screen: "Trash", steps: nav("Trash") },
  settings: { screen: "Settings", steps: nav("Settings") },
  // MODEL CONTEXT PROTOCOL switched on: its switch is the row's second child, beside the text.
  "settings+mcp": { screen: "Settings", steps: mcpOn },
  // The card's lower half (drawn 2026-11-23): AGENT VOCABULARY and FILE BYTES TO AGENTS, scrolled
  // to the top of the screen. The sample profile is an upgraded one — bytes carried over for an
  // unnamed host — and "Review →" puts the focus ring on the destination's name.
  "settings+mcp+review": {
    screen: "Settings",
    steps: async (page) => {
      await mcpOn(page);
      await clickText(page, "Review →");
      await scrollToText(page, "AGENT VOCABULARY");
    },
  },
  // The destination marked remote: audio withheld and locked off, images kept (ADR-0032 clears only
  // what remote makes impossible), the carried-over notice answered.
  "settings+mcp+remote": {
    screen: "Settings",
    steps: async (page) => {
      await mcpOn(page);
      await clickText(page, "☁ Remote");
      await scrollToText(page, "AGENT VOCABULARY");
    },
  },
  // The master switch off — what a new install has: metadata only, the rest inert.
  "settings+mcp+nobytes": {
    screen: "Settings",
    steps: async (page) => {
      await mcpOn(page);
      await switchBeside(page, "Send file bytes to agents");
      await scrollToText(page, "AGENT VOCABULARY");
    },
  },
  // The Connect wizard (UI-SPEC §17): the top bar's project chip, then the switcher's "+ Connect
  // Unity project…" — step 1; picking SpaceMiner (a Unity project) is step 2.
  // A second byte destination added (ADR-0032: a list, drawn 2026-11-26): each has Remove, and
  // + Add destination sits under them.
  "settings+mcp+two": {
    screen: "Agent destination",
    steps: async (page) => {
      await mcpOn(page);
      await clickText(page, "+ Add destination");
      await scrollToText(page, "FILE BYTES TO AGENTS");
    },
  },
  // ALLOWED ACTIONS' Read-only preset (R14; ADR-0039 §7, drawn 2026-12-01): every tool whose
  // catalog effect is not "reads only" switched off at once — the count falls, the preset is inert
  // now (struck, 35 %), and the toast offers Undo.
  "settings+mcp+readonly": {
    screen: "Settings",
    steps: async (page) => {
      await mcpOn(page);
      await clickText(page, "◇ Read-only");
      await scrollToText(page, "ALLOWED ACTIONS");
      await settle(page, 300);
    },
  },
  // A destination given its own access token (R14; ADR-0044, drawn 2026-12-01): dots until Show,
  // ⧉ Copy, ↻ Regenerate and Revoke (each of the last two asks first), and what it means.
  "settings+mcp+token": {
    screen: "Settings",
    steps: async (page) => {
      await mcpOn(page);
      await clickText(page, "+ Own token");
      await scrollToText(page, "FILE BYTES TO AGENTS");
      await settle(page, 300);
    },
  },
  connect: { screen: "Connect Unity project", steps: openConnect },
  "connect+confirm": {
    screen: "Connect Unity project",
    steps: async (page) => {
      await openConnect(page);
      await clickText(page, "SpaceMiner");
    },
  },

  // ---- wave B (drawn 2026-11-23): surfaces the app built before the prototype drew them ----

  // The command palette (UI-SPEC §0.6), Ctrl-K over the Library: with nothing typed (GO TO,
  // LIBRARY, APP; the cursor on the first row), "rock" typed (ASSETS and TAGS first), "stage" typed
  // and Enter on a command that cannot run (struck through, its reason in the status line), and
  // nothing found.
  palette: { screen: "Command palette", steps: openPalette },
  "palette+query": { screen: "Command palette", steps: async (page) => { await openPalette(page); await typeInto(page, "rock"); } },
  "palette+refused": {
    screen: "Command palette",
    steps: async (page) => {
      await openPalette(page);
      await typeInto(page, "stage");
      await page.keyboard.press("Enter");
      await settle(page, 300);
    },
  },
  "palette+none": { screen: "Command palette", steps: async (page) => { await openPalette(page); await typeInto(page, "xyzzy"); } },
  // Drag-in (UI-SPEC §0.6): the overlay while something is dragged over the window, then the
  // question after the drop. The window's own drag events, dispatched.
  "drop+over": { screen: "Drop overlay", steps: async (page) => { await openLibrary(page); await dragEvent(page, "dragenter"); } },
  "drop+ask": {
    screen: "Add to your library",
    steps: async (page) => {
      await openLibrary(page);
      await dragEvent(page, "dragenter");
      await dragEvent(page, "drop");
    },
  },
  // Edit tags… (UI-SPEC §2 item 4a): from the inspector's TRAITS heading for one asset; from the
  // bulk bar for three picks (`on 2 of 3`, + all); a namespace that cannot be written, refused.
  tags: { screen: "Edit tags", steps: async (page) => { await inspect(page, "Beaver_LowPoly"); await clickText(page, "✎ Edit tags…"); } },
  "tags+set": {
    screen: "Edit tags",
    steps: async (page) => {
      await openLibrary(page);
      for (const i of [0, 1, 18]) await clickCss(page, `${LIBRARY} [title="Select for bulk actions"]`, i);
      await clickText(page, "✎ Edit tags…");
    },
  },
  "tags+refused": {
    screen: "Edit tags",
    steps: async (page) => {
      await inspect(page, "Beaver_LowPoly");
      await clickText(page, "✎ Edit tags…");
      await page.fill('[data-screen-label="Edit tags"] input', "colour:red");
      await clickText(page, "Add");
    },
  },
  // Add to collection… (UI-SPEC §2 item 4b): from the inspector's COLLECTIONS heading; a name that
  // is taken, refused under the field.
  collect: { screen: "Add to collection", steps: async (page) => { await inspect(page, "Beaver_LowPoly"); await clickText(page, "⟡ Add to collection…"); } },
  "collect+refused": {
    screen: "Add to collection",
    steps: async (page) => {
      await inspect(page, "Beaver_LowPoly");
      await clickText(page, "⟡ Add to collection…");
      await page.fill('[data-screen-label="Add to collection"] input', "forest ambience");
      await clickText(page, "+ Create & add");
    },
  },
  // Find similar (UI-SPEC §2 item 8): the Library ranked against Beaver_LowPoly under its own
  // head; and against an Unidentified asset, which has no embedding yet.
  similar: { screen: "Find similar", steps: async (page) => { await inspect(page, "Beaver_LowPoly"); await clickText(page, "⌕ Find similar →"); } },
  "similar+unencoded": { screen: "Find similar", steps: async (page) => { await inspect(page, "SM_Asset_0117"); await clickText(page, "⌕ Find similar →"); } },
  // The same ranking in the ☰ list (drawn 2026-11-30, plan designs 7 §3): each row's match chip
  // before its status.
  "similar+list": {
    screen: "Find similar",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "☰");
      await clickText(page, "Beaver_LowPoly");
      await clickText(page, "⌕ Find similar →");
    },
  },
  // An unreachable file (DESIGN-GUIDELINES "Unreachable file", UI-SPEC §11.1): the Library on the
  // Humble library, where ui_frame_gold's card carries the plate; its Quick Look's panel.
  "library+missing": { screen: "Library", steps: async (page) => { await openLibrary(page); await clickText(page, "Humble"); } },
  "quicklook+unreachable": { screen: "Unreachable file", steps: quickLook(14) },
  // A pack's archive gone (designs 10 §3; UI-SPEC §14): RPG SFX — indexed in place, never extracted
  // — loses its .unitypackage (the window event `ls-archive`), so rock_pickup_01's Quick Look says
  // so, its ARCHIVE in the well, with Retarget… alone.
  // A library whose folder cannot be reached (UI-SPEC §11.1, §0.2; KANBAN R8): Humble's drive gone
  // (the window event `ls-unavailable` — the engine's source check is what reaches it in the app).
  // The Library's band over the Unidentified nudge, the sidebar's ✕ and dimmed row, the cards' plate.
  "library+unavailable": {
    screen: "Unavailable library",
    steps: async (page) => {
      await openLibrary(page);
      await page.evaluate((lib) => window.dispatchEvent(new CustomEvent("ls-unavailable", { detail: lib })), "Humble");
      await settle(page, 300);
    },
  },
  "quicklook+archive": {
    screen: "Unreachable file",
    steps: async (page) => {
      await openLibrary(page);
      await page.evaluate((pack) => window.dispatchEvent(new CustomEvent("ls-archive", { detail: pack })), "RPG SFX");
      await settle(page, 300);
      await clickCss(page, `${LIBRARY} [title="Full-size preview"]`, 7);
    },
  },
  // The Folders view (UI-SPEC §2 "Folders view"): the view toggle's third stop, then the tree's
  // Asset Store (its packs as tiles; "Asset Store" is first the sidebar's facet, then the tree's
  // row); then its RPG SFX (the pack's assets as cards).
  "library+folders": {
    screen: "Folder tree",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "🗀");
      await clickText(page, "Asset Store", 1);
    },
  },
  "library+folders+pack": {
    screen: "Folder tree",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "🗀");
      await clickText(page, "Asset Store", 1);
      await clickText(page, "RPG SFX");
    },
  },

  // ---- drawn 2026-11-25 (plan 2026-11-25-v2-designs-2): what was built and never drawn ----

  // The pack browser (UI-SPEC §4) behind a Unity card's Open →: the City Pack's archive — its
  // folders, the first page of its 1,318 entries — with nothing shown yet.
  "unity+pack": { screen: "Pack browser", steps: openPack },
  // Two entries ticked (Extract selected (2)) and a model shown: its still, Extract this file,
  // ⇢ Add to project and what it brings.
  "unity+pack+model": {
    screen: "Pack entry",
    steps: async (page) => {
      await openPack(page);
      for (const i of [0, 1]) await clickCss(page, '[data-screen-label="Pack entries"] [title="Pick for Extract selected"]', i);
      await clickText(page, "SM_Prop_Streetlight.fbx");
    },
  },
  // The list narrowed to a folder (no pager: it fits a page) and a texture that is extracted already.
  "unity+pack+image": {
    screen: "Pack entry",
    steps: async (page) => {
      await openPack(page);
      await clickText(page, "Textures");
      await clickText(page, "PolygonCity_Texture_01.png");
    },
  },
  // A sound: its waveform over the transport.
  "unity+pack+sound": { screen: "Pack entry", steps: async (page) => { await openPack(page); await clickText(page, "amb_city_traffic_loop.wav"); } },
  // A file with no picture and nothing to read (the readme PDF): why the pane shows neither.
  // (Until designs 9 this was the prefab; a prefab now shows its hierarchy.)
  "unity+pack+nopreview": {
    screen: "Pack entry",
    steps: async (page) => {
      await openPack(page);
      await clickText(page, "Documentation");
      await clickText(page, "PolygonCity_Readme.pdf");
    },
  },
  // A prefab (designs 9): its hierarchy read from the archive, and a dependency walk that stopped
  // at its bounds with references that leave the pack.
  "unity+pack+prefab": {
    screen: "Pack entry",
    steps: async (page) => {
      await openPack(page);
      await clickText(page, "Prefabs");
      await clickText(page, "SM_Bld_Skyscraper_01.prefab");
    },
  },
  // A script (designs 9): its text, read only, monospaced, with its line numbers.
  "unity+pack+script": {
    screen: "Pack entry",
    steps: async (page) => {
      await openPack(page);
      await clickText(page, "Scripts");
      await clickText(page, "CameraOrbit.cs");
    },
  },
  // ⇢ Add to project on that prefab (designs 8 §4): the assets it uses are imported, and its own
  // row says it is not importable.
  "unity+pack+added": {
    screen: "Pack browser",
    steps: async (page) => {
      await openPack(page);
      await clickText(page, "Prefabs");
      await clickText(page, "SM_Bld_Skyscraper_01.prefab");
      await clickText(page, "⇢ Add to project");
    },
  },
  // ↻ Sync's toast, measured while it is up (3.2 s).
  "unity+pack+synced": { screen: "Pack browser", steps: async (page) => { await openPack(page); await clickText(page, "↻ Sync"); } },

  // First-run onboarding as built (UI-SPEC §1). `onboarding` is step 1 as it opens; here the
  // prototype has no folder dialog — as the app under a profile override — so + Add another
  // folder… opens the path field, focused: every part of step 1 at once.
  "onboarding+typed": { screen: "First-run onboarding", steps: async (page) => { await clickText(page, "+ Add another folder…"); } },
  // Step 2 while it runs: each source is a job; the first has ended, the second takes 6 s.
  "onboarding+scan": { screen: "First-run onboarding", steps: scanFirstRun },
  // …and once every source ended: the summary line and the arcane callout (appraisal has started).
  "onboarding+done": { screen: "First-run onboarding", steps: async (page) => { await scanFirstRun(page); await settle(page, 5800); } },
  // The same with "Appraise new assets on this machine" switched off first: the amber callout.
  "onboarding+done+off": {
    screen: "First-run onboarding",
    steps: async (page) => {
      await clickCss(page, '[data-screen-label="First-run onboarding"] [title="Appraise new assets on this machine"]');
      await scanFirstRun(page);
      await settle(page, 5800);
    },
  },

  // IDENTIFY PROFILE's local models (as built), scrolled to the top: both installed; Remove models…
  // asks first — the destructive confirm, Cancel focused; and once removed, each offers Download.
  "settings+models": { screen: "Settings", steps: async (page) => { await nav("Settings")(page); await scrollToText(page, "IDENTIFY PROFILE"); } },
  "settings+models+ask": {
    screen: "Confirm",
    steps: async (page) => {
      await nav("Settings")(page);
      await scrollToText(page, "IDENTIFY PROFILE");
      await clickText(page, "Remove models…");
    },
  },
  "settings+models+none": { screen: "Settings", steps: async (page) => { await removeModels(page); await scrollToText(page, "IDENTIFY PROFILE"); } },
  // The Library's own empty states (ADR-0029): an empty Tags result offers ✦ Ask AI; AI with text
  // not asked yet waits for Enter; AI with no search model says why.
  "library+nomatch": { screen: "Library", steps: async (page) => { await openLibrary(page); await search(page, "filter by", "mossy boulder"); } },
  "library+ai+waiting": { screen: "Library", steps: async (page) => { await openLibrary(page); await clickText(page, "✦ AI"); await search(page, "describe", "pickup sound for rocks"); } },
  // An AI result (drawn 2026-11-30, plan designs 13): Enter asks, and after the ✦ sieving… the
  // head reads `✦ N ranked matches for "q"` and each card carries its match — a share of the best
  // result's (ADR-0037), so the first reads 100%. Sort is inert while it is shown (designs 14 §1).
  "library+ai+results": {
    screen: "Library",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "✦ AI");
      await search(page, "describe", "mossy rock");
      await page.press('input[placeholder^="describe"]', "Enter");
      await settle(page, 1400);
    },
  },
  "library+ai+nomodel": {
    screen: "Library",
    steps: async (page) => {
      await removeModels(page);
      await clickText(page, "Library");
      await clickText(page, "✦ AI");
      await search(page, "describe", "pickup sound for rocks");
    },
  },
  // Find similar's other two empty states: no model to encode an Unidentified asset with; and an
  // encoded asset with nothing near it (ambience_cave_loop, a long loop among one-shot effects).
  "similar+nomodel": {
    screen: "Find similar",
    steps: async (page) => {
      await removeModels(page);
      await clickText(page, "Library");
      await clickText(page, "SM_Asset_0117");
      await clickText(page, "⌕ Find similar →");
    },
  },
  "similar+none": { screen: "Find similar", steps: async (page) => { await inspect(page, "ambience_cave_loop"); await clickText(page, "⌕ Find similar →"); } },
  // A second drop of the same paths, once the folder is a library: nothing can be added.
  "drop+none": {
    screen: "Add to your library",
    steps: async (page) => {
      await openLibrary(page);
      await dragEvent(page, "dragenter");
      await dragEvent(page, "drop");
      await clickText(page, "Add 1 folder");
      await settle(page, 3400);
      await dragEvent(page, "dragenter");
      await dragEvent(page, "drop");
    },
  },

  // Settings: a library's missing files (UI-SPEC §11.1). The Humble source's `1 missing` chip opens
  // them; Locate… asks for the path (no file dialog), focused; the verdict on a path is said before
  // anything is written — the same bytes offer Relink, another file is refused.
  "settings+missing": { screen: "Missing files", steps: openMissing },
  "settings+missing+locate": { screen: "Missing files", steps: async (page) => { await openMissing(page); await clickText(page, "Locate…"); } },
  "settings+missing+verdict": { screen: "Missing files", steps: (page) => locate(page, "D:/Downloads/HumbleBundle/FantasyUIKit/Frames_v2") },
  "settings+missing+refused": { screen: "Missing files", steps: (page) => locate(page, "D:/Downloads/HumbleBundle/FantasyUIKit/Frames_v2/ui_frame_silver.png") },
  // A sub-folder moved by hand (designs 12 §2): two more of Fantasy UI Kit's frames lost with
  // ui_frame_gold (the window event `ls-moved`), so FantasyUIKit/Frames gets a well of its own —
  // Locate folder… — and, its new place typed and checked, the verdict on all three before
  // Relink 2 files (one was saved again on the way: a different file).
  "settings+missing+folder": { screen: "Missing files", steps: openMovedFolder },
  "settings+missing+folder+verdict": {
    screen: "Missing files",
    steps: async (page) => {
      await openMovedFolder(page);
      await clickText(page, "Locate folder…");
      await page.fill("[data-mf-folder-path]", "D:/Downloads/HumbleBundle/FantasyUIKit/Frames_v2");
      await clickText(page, "Check");
    },
  },
  // The Connect wizard's step 2 with a destination that leaves Assets/: refused under the field,
  // and Connect waits.
  "connect+refused": {
    screen: "Connect Unity project",
    steps: async (page) => {
      await openConnect(page);
      await clickText(page, "SpaceMiner");
      await page.fill("[data-wiz-dest]", "../Shared/Art");
      await settle(page, 300);
    },
  },

  // ---- drawn 2026-11-25, third commit (plan designs 2 §10 on) ----

  // The Folders view's narrow fold (DESIGN-GUIDELINES §4): two cards picked, Compare's 460 px
  // leave the view 770 px, under 900 — the tree folds behind ▤ Folders at the head of the
  // breadcrumb; pressed, the tree opens over the folder's left edge, the focus on the folder shown.
  "library+folders+narrow": { screen: "Breadcrumb", steps: narrowFolders },
  "library+folders+narrow+open": { screen: "Folder tree overlay", steps: async (page) => { await narrowFolders(page); await clickText(page, "▤ Folders"); } },
  // The destructive confirm on a collection's ✕ and a trait's ✕ (they asked nothing before), and
  // a collection name that is taken, refused under the field.
  "collections+ask": { screen: "Confirm", steps: async (page) => { await nav("Collections")(page); await clickCss(page, '[data-screen-label="Collections"] [title="Delete this collection"]'); } },
  "collections+refused": {
    screen: "Collections",
    steps: async (page) => {
      await nav("Collections")(page);
      await page.fill('[data-screen-label="Collections"] input', "forest ambience");
      await clickText(page, "+ Create");
    },
  },
  "traits+ask": { screen: "Confirm", steps: async (page) => { await nav("Traits")(page); await clickCss(page, '[data-screen-label="Trait library"] [title="Remove this trait"]'); } },
  // Trash with an asset that is inside a package (the three-member group's Asset Store copy,
  // removed in the duplicate review): no Delete file…, the reason written in its place.
  "trash+packed": {
    screen: "Trash",
    steps: async (page) => {
      await nav("Duplicates")(page);
      await clickText(page, "grass_tile_02");
      await clickText(page, "Remove duplicate");
      await clickText(page, "Trash");
      await settle(page, 3400);
    },
  },
  // The jobs dock (UI-SPEC §18): two entries ticked in the pack browser and ▶ Extract selected —
  // a job, one of its two entries done (the second takes 6 s); then ended; and one stopped half-way.
  jobs: { screen: "Jobs", steps: async (page) => { await extractTwo(page); await settle(page, 900); } }, // the bars' .4 s ease has ended
  "jobs+done": { screen: "Jobs", steps: async (page) => { await extractTwo(page); await settle(page, 5800); } },
  "jobs+stopped": { screen: "Jobs", steps: async (page) => { await extractTwo(page); await clickText(page, "Stop"); } },

  // ---- drawn 2026-11-25, fourth commit on (plan designs 2 §14 on) ----

  // Traits' second tab, Mapping (UI-SPEC §9.2): the library switcher, RAW TAGS, the CATEGORY TREE;
  // with a category chosen, its RULES and the add-rule form.
  "traits+mapping": { screen: "Mapping", steps: async (page) => { await nav("Traits")(page); await clickText(page, "⇢ Mapping"); } },
  "traits+mapping+rules": { screen: "Mapping rules", steps: async (page) => { await nav("Traits")(page); await clickText(page, "⇢ Mapping"); await clickText(page, "Rock"); } },
  // Identify as built. A pass paused after its first asset (the one in hand finishes): the row
  // with ▶ Resume and Stop. A pass run to its end, where one asset's Visual search stage failed
  // (ADR-0028): the line under the head with Retry failed; that asset's inspector; the ⚑ chip.
  "identify+paused": {
    screen: "Identify run",
    steps: async (page) => {
      await nav("Identify")(page);
      await clickText(page, "✦ Identify all (5)");
      await settle(page, 300); // the first asset is in hand (750 ms), the second not yet (1500 ms)
      await clickText(page, "⏸ Pause");
      await settle(page, 700);
    },
  },
  "identify+failed": { screen: "Identify failed", steps: appraiseAll },
  "library+inspector+failed": {
    screen: "Appraisal problems",
    steps: async (page) => {
      await appraiseAll(page);
      await clickText(page, "Library");
      await clickText(page, "untitled_scan_08");
    },
  },
  "library+filters+failed": {
    screen: "Library",
    steps: async (page) => {
      await appraiseAll(page);
      await clickText(page, "Library");
      await clickText(page, "⚑ Filters");
      await clickText(page, "! stage failed");
    },
  },

  // Settings' cards as built, each scrolled to the top. CLOUD TAGGING as a new install has it
  // (off, nothing set); then switched on, a local endpoint typed and Test answered. STORAGE as
  // two cards. AGENT REQUESTS with one waiting, and RECENT IMPORTS AND EXPORTS under it.
  "settings+cloud": { screen: "Cloud tagging", steps: (page) => settingsAt(page, "CLOUD TAGGING") },
  "settings+cloud+tested": {
    screen: "Cloud tagging",
    steps: async (page) => {
      await settingsAt(page, "CLOUD TAGGING");
      await switchBeside(page, "Cloud tagging");
      await page.fill("[data-cloud-url]", "http://localhost:11434/v1");
      await clickText(page, "Test");
    },
  },
  // STORAGE's two cards (UI-SPEC §11.6; designs 4), scrolled to the first one's head.
  "settings+storage": { screen: "Preview cache", steps: (page) => settingsAt(page, "PREVIEW CACHE") },
  "settings+requests": { screen: "Agent requests", steps: (page) => settingsAt(page, "AGENT REQUESTS") },
  // ABOUT (UI-SPEC §11.8; release review M9, S10; drawn 2026-12-01, plan r3-logs-about): the last
  // card, scrolled to — the build, the four data folders with Open folder, the licence and help.
  "settings+about": { screen: "About", steps: (page) => settingsAt(page, "ABOUT") },
  // An agent's request (UI-SPEC §11.6b; drawn 2026-12-01, plan r9-approvals): the approval prompt
  // opens by itself on a write_tags over the Library — per asset the agent's tags it adds, removes
  // and keeps, the caption it writes, the other sources it leaves; then Later, and the request
  // waits in the jobs dock with Review…. No step a person takes makes an agent ask: the
  // prototype's `ls-agent-request` window event stands in for one.
  approval: { screen: "Agent approval", steps: async (page) => { await openLibrary(page); await agentRequest(page); } },
  "jobs+waiting": {
    screen: "Jobs",
    steps: async (page) => {
      await openLibrary(page);
      await agentRequest(page);
      await clickText(page, "Later");
      await settle(page, 400);
    },
  },
  // Pack stats (UI-SPEC §15) from a pack's ◉ Stats in Packages — the modal was in no state — with
  // what the app added: the pack's folders, Add to Library and Keep cached.
  packstats: { screen: "Pack stats", steps: async (page) => { await nav("Packages")(page); await clickText(page, "◉ Stats"); } },
  // Unity Assets' ASSET STORE CACHE card, under the pack cards: the cache that is a library, and
  // one found that is not yet (Use as a library).
  "unity+cache": { screen: "Asset Store cache", steps: nav("Unity Assets") },
  // Stats' Tag Graph (UI-SPEC §8.2), in a state for the first time: the canvas, its zoom control,
  // the legend as the app words it, and the label that says what is drawn and how the keys walk it.
  "stats+graph": { screen: "Tag graph label", steps: async (page) => { await nav("Stats")(page); await clickText(page, "◉ Tag Graph"); } },
  // A collection's name pressed: it is a field holding the name, focused.
  "collections+rename": { screen: "Collections", steps: async (page) => { await nav("Collections")(page); await clickText(page, "Dungeon tileset picks"); await settle(page, 300); } },
  // A library past one page (UI-SPEC §2 "Pagination"): the audio bundle — 12,480 assets — browsed
  // in the Library from its pack browser. Past 10,000 matches the count is a lower bound
  // ("10000+", "Page 1 / 100+"); narrowed by a search to 140 it is exact ("Page 1 / 2"), and its
  // second page is the last. The pin's toast is waited out.
  "library+paged": { screen: "Pager", steps: browseBundle },
  "library+paged+exact": { screen: "Pager", steps: async (page) => { await browseBundle(page); await search(page, "filter by", "music_loop"); } },
  "library+paged+last": {
    screen: "Pager",
    steps: async (page) => {
      await browseBundle(page);
      await search(page, "filter by", "music_loop");
      await clickText(page, "Next ›");
    },
  },
};

// Every state starts from a fresh load: its steps run once the first screen is drawn (`booted`).
for (const state of Object.values(STATES)) {
  const steps = state.steps;
  state.steps = async (page) => {
    await booted(page);
    await stopClock(page); // virtual time from here (V2-Q2)
    await steps(page);
  };
}

async function settingsAt(page, heading) {
  await nav("Settings")(page);
  await scrollToText(page, heading);
}

/**
 * Identify → Identify all, to its end (five assets at 750 ms each), then past the prototype's own
 * watched-folder drop — two new files 9 s after the Library first opens — and both toasts, so what
 * is measured is still: the pass's failure line, and a backlog of the two that arrived after it.
 */
async function appraiseAll(page) {
  await nav("Identify")(page);
  await clickText(page, "✦ Identify all (5)");
  await settle(page, 12500);
}

async function extractTwo(page) {
  await openPack(page);
  for (const i of [0, 1]) await clickCss(page, '[data-screen-label="Pack entries"] [title="Pick for Extract selected"]', i);
  await clickText(page, "▶ Extract selected (2)");
}

/** Unity Assets → the audio bundle's Open → → Browse in Library →: the Library on a virtual library. */
async function browseBundle(page) {
  await nav("Unity Assets")(page);
  await clickText(page, "Open →", 1);
  await clickText(page, "Browse in Library →");
  await settle(page, 3400);
}

async function narrowFolders(page) {
  await openLibrary(page);
  await clickText(page, "🗀");
  await clickText(page, "Asset Store", 1);
  await clickText(page, "RPG SFX");
  for (const i of [0, 1]) await clickCss(page, `${LIBRARY} [title="Select for bulk actions"]`, i);
}

async function openMissing(page) {
  await nav("Settings")(page);
  await clickCss(page, '[data-screen-label="Settings"] [title="Files a scan could not find"]');
}

/** The missing files with FantasyUIKit/Frames moved: `ls-moved` steps in two more of its frames. */
async function openMovedFolder(page) {
  await nav("Settings")(page);
  await page.evaluate(() => window.dispatchEvent(new CustomEvent("ls-moved")));
  await settle(page, 300);
  await clickCss(page, '[data-screen-label="Settings"] [title="Files a scan could not find"]');
}

/** Locate… on the missing file, a path typed, Check: the verdict. */
async function locate(page, path) {
  await openMissing(page);
  await clickText(page, "Locate…");
  await page.fill("[data-mf-path]", path);
  await clickText(page, "Check");
}

/** Settings → Remove models… → Remove models; its toast waited out. */
async function removeModels(page) {
  await nav("Settings")(page);
  await clickText(page, "Remove models…");
  await clickText(page, "Remove models");
  await settle(page, 3400);
}

/** Type into the top bar's search box (found by how its placeholder starts). */
async function search(page, placeholder, text) {
  await page.fill(`input[placeholder^="${placeholder}"]`, text);
  await settle(page, 400);
}

/** Step 1's ⌕ Scan: step 2, the first source's job already ended. */
async function scanFirstRun(page) {
  await clickText(page, "⌕ Scan 2 new sources");
}

/** Unity Assets → the first card's Open →: the City Pack's browser. */
async function openPack(page) {
  await nav("Unity Assets")(page);
  await clickText(page, "Open →");
}

async function openPalette(page) {
  await openLibrary(page);
  await page.keyboard.press("Control+k");
  await settle(page, 400);
}

/** Type into whatever has focus (the palette's field takes it as it opens). */
async function typeInto(page, text) {
  await page.keyboard.type(text);
  await settle(page, 300);
}

/** What the engine would report about its config, stood in for by the prototype's own window event. */
async function configEvent(page, kind) {
  await page.evaluate((kind) => window.dispatchEvent(new CustomEvent("ls-config", { detail: kind })), kind);
  await settle(page, 300);
}

/** An agent's `write_tags` arriving (R9), stood in for by the prototype's window event. */
async function agentRequest(page) {
  await page.evaluate(() => window.dispatchEvent(new Event("ls-agent-request")));
  await settle(page, 400);
}

/** A catalog that failed the engine's integrity check, stood in for by the prototype's window event. */
async function damagedEvent(page) {
  await page.evaluate(() => window.dispatchEvent(new Event("ls-damaged")));
  await settle(page, 300);
}

async function dragEvent(page, type) {
  await page.evaluate((type) => window.dispatchEvent(new Event(type, { cancelable: true })), type);
  await settle(page, 300);
}

/** Open the Library and select an asset by its card's name: the inspector describes it. */
async function inspect(page, name) {
  await openLibrary(page);
  await clickText(page, name);
}

/** Press the switch on the Settings row titled `title`: the row's second child, beside its text. */
async function switchBeside(page, title) {
  const ok = await page.evaluate((title) => {
    const label = [...document.querySelectorAll('[data-screen-label="Settings"] *')].find((e) => e.textContent?.trim() === title && e.children.length === 0);
    const toggle = label?.parentElement?.parentElement?.children[1];
    if (!(toggle instanceof HTMLElement)) return false;
    toggle.click();
    return true;
  }, title);
  if (!ok) throw new Error(`the switch beside "${title}" was not found`);
  await settle(page);
}

// MODEL CONTEXT PROTOCOL switched on.
async function mcpOn(page) {
  await nav("Settings")(page);
  await switchBeside(page, "Enable MCP server");
}

/** Scroll the element whose own text is `text` to the top of its scroller. */
async function scrollToText(page, text) {
  await page.evaluate((text) => {
    const own = (el) => [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent).join(" ").replace(/\s+/g, " ").trim();
    [...document.querySelectorAll("*")].find((e) => own(e) === text)?.scrollIntoView({ block: "start" });
  }, text);
  await settle(page, 300);
}

async function openConnect(page) {
  await openLibrary(page);
  await clickText(page, "MyRPG · Unity 6");
  await clickText(page, "Connect Unity project…");
  await settle(page, 250); // the panel's rise
}
