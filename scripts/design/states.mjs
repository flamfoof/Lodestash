// The prototype states the contract covers. Each state starts from a fresh page load and runs its
// steps. `root` scopes the vocabulary walk; `screen` is the data-screen-label that must be visible
// once the steps ran (the extractor fails loudly if it is not — the canvas changed).
//
// The app gate (spec §10.4) drives the real app into the same named states by its own steps.

import { clickCss, clickText, settle } from "./lib/prototype.mjs";

const openLibrary = (page) => clickText(page, "Open library →");
const nav = (label) => async (page) => {
  await openLibrary(page);
  await clickText(page, label);
};

const LIBRARY = '[data-screen-label="Library"]';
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
  // Quick Look per media type: a model (Beaver_LowPoly), a sound (rock_pickup_01), an image
  // (bark_oak_albedo). The ⤢ also selects the asset, so the inspector is open behind the scrim.
  quicklook: { screen: "Quick Look", steps: quickLook(0) },
  "quicklook+sound": { screen: "Quick Look", steps: quickLook(7) },
  "quicklook+image": { screen: "Quick Look", steps: quickLook(12) },
  // Two models and a sound staged. Each "+ stage" raises a 3.2 s toast: wait them out, so what
  // is measured does not depend on timing.
  staging: {
    screen: "Staging tray",
    steps: async (page) => {
      await openLibrary(page);
      await clickText(page, "+ stage", 0); // Beaver_LowPoly
      await clickText(page, "+ stage", 0); // Rock_Mossy_03 — the first card now reads "✓ staged"
      await clickText(page, "+ stage", 5); // rock_pickup_01
      await page.waitForTimeout(3400);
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
      await page.waitForTimeout(3400);
    },
  },
  "favorites+empty": { screen: "Favorites", steps: nav("Favorites") },
  identify: { screen: "Identify mode", steps: nav("Identify") },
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
      await page.waitForTimeout(3400);
    },
  },
  // Every group decided: the list keeps the four rows, dimmed with their outcomes, and the pane
  // says there is nothing left. The third group takes two decisions (two members to the keeper).
  "duplicates+done": {
    screen: "Duplicate review",
    steps: async (page) => {
      await nav("Duplicates")(page);
      for (let i = 0; i < 5; i++) await clickText(page, "Keep both");
      await page.waitForTimeout(3400);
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
      await page.waitForTimeout(3400);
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
  // The destination marked remote: both consents cleared (the destination changed), audio locked
  // off, the carried-over notice answered.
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
  connect: { screen: "Connect Unity project", steps: openConnect },
  "connect+confirm": {
    screen: "Connect Unity project",
    steps: async (page) => {
      await openConnect(page);
      await clickText(page, "SpaceMiner");
    },
  },
};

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
  await page.waitForTimeout(250); // the panel's rise
}
