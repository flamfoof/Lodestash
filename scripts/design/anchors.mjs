// Named anchors: the elements whose geometry, type and colour the app must reproduce.
//
// `proto` locates the element in the prototype (see lib/measure.mjs for the locator forms); the
// app marks the same element with `data-anchor="<name>"`. `compare` lists what the gate checks:
//   box   → w and h (±1 px)          pos → x and y (±1 px)
//   type  → fontFamily, fontSize, fontWeight, letterSpacing, textTransform (exact)
//   color → color (exact)            fill → background (+ backgroundImage) (exact)
//   edge  → borderWidth, borderColor, radius (exact; 99 px and up is one "fully rounded")
//   space → padding, gap (±0.5 px)
// Choose what makes the anchor *recognisable*: a container's box and fill, a label's type and
// colour. Over-specifying (positions of everything) turns every layout fix into a contract edit.
//
// Add anchors per screen as the screen is rebuilt (plan P7); each state lists only its own.

const frame = {
  "topbar": { proto: { text: "LODESTASH", up: 2 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "topbar.wordmark": { proto: { text: "LODESTASH" }, compare: ["type", "color"] },
  "topbar.mode": { proto: { text: "⟡ Tags", up: 1 }, compare: ["box", "fill", "edge", "space"] },
  "topbar.mode.on": { proto: { text: "⟡ Tags" }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "topbar.mode.off": { proto: { text: "✦ AI" }, compare: ["type", "color", "fill", "space"] },
  "topbar.search": { proto: { placeholder: "filter by tag, name, or pack…", up: 1 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "topbar.category.on": { proto: { text: "◆ All", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "topbar.category": { proto: { text: "⬡ Models", up: 1 }, compare: ["type", "color", "fill", "edge", "space"] },
  "topbar.meter": { proto: { text: "Identified", up: 2 }, compare: ["box"] },
  "topbar.meter.label": { proto: { text: "Identified" }, compare: ["type", "color"] },
  "topbar.project": { proto: { text: "MyRPG · Unity 6", up: 2 }, compare: ["box", "type", "fill", "edge", "space"] },
  "topbar.hardware": { proto: { text: "✦ local · RTX 4070" }, compare: ["type", "color", "fill", "edge", "space"] },

  "sidebar": { proto: { text: "Collections", up: 3 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "sidebar.nav.on": { proto: { text: "Library", up: 2 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "sidebar.nav": { proto: { text: "Collections", up: 2 }, compare: ["box", "type", "color", "fill", "space"] },
  "sidebar.nav.badge": { proto: { text: "5", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "sidebar.heading": { proto: { text: "STATUS" }, compare: ["type", "color"] },
  "sidebar.facet": { proto: { text: "Unidentified", up: 2 }, compare: ["box", "type", "color", "fill", "space"] },
  "sidebar.addSource": { proto: { text: "Add source…", up: 1 }, compare: ["box", "type", "color", "edge", "space"] },
};

const LIBRARY = '[data-screen-label="Library"]';
const INSPECTOR = '[data-screen-label="Inspector"]';
const INSPECTOR_TAB = '[data-screen-label="Inspector tab"]';

const library = {
  "library.banner": { proto: { text: "Open Identify mode →", up: 1 }, compare: ["box", "fill", "space"] },
  "library.banner.action": { proto: { text: "Open Identify mode →" }, compare: ["type", "color"] },
  "library.toolbar": { proto: { text: "19 assets · all libraries", up: 2 }, compare: ["box", "space"] },
  "library.toolbar.count": { proto: { text: "19 assets · all libraries" }, compare: ["type", "color"] },
  "library.sort": { proto: { css: '[data-screen-label="Library"] select' }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "library.favorites": { proto: { text: "★ Favorites" }, compare: ["box", "type", "color", "edge", "space"] },
  "library.filters": { proto: { text: "⚑ Filters" }, compare: ["box", "type", "color", "edge", "space"] },
  "library.density": { proto: { text: "▦", up: 2 }, compare: ["box", "fill", "edge", "space"] },
  "library.density.on": { proto: { text: "▦", up: 1 }, compare: ["box", "color", "fill", "edge", "space"] },
  "library.hint": { proto: { text: "Space quick-looks · ⤢ full size · ⟡ stage" }, compare: ["type", "color"] },
  // Scoped: the Library nav row draws the same ⊞.
  "library.view": { proto: { text: "⊞", within: LIBRARY, up: 1 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "library.view.on": { proto: { text: "⊞", within: LIBRARY }, compare: ["box", "color", "fill", "edge", "space"] },
  "library.grid": { proto: { text: "Beaver_LowPoly", up: 5 }, compare: ["pos", "space"] },

  // Nothing selected: the inspector is its 26 px edge tab (UI-SPEC §13) — 25 px and a hairline on
  // its left, which the ruler does not read; the width carries it. Nothing staged: the tray is its tab.
  "inspector.tab": { proto: { css: INSPECTOR_TAB }, compare: ["box", "pos", "fill", "space"] },
  "inspector.tab.label": { proto: { text: "INSPECTOR", within: INSPECTOR_TAB }, compare: ["box", "pos", "type", "color"] },
  "staging.tab": { proto: { text: "⟡ Staging" }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },

  "card": { proto: { text: "Beaver_LowPoly", up: 4 }, compare: ["box", "fill", "edge"] },
  "card.thumb": { proto: { text: "Beaver_LowPoly", up: 4, child: 0 }, compare: ["box", "fill"] },
  "card.body": { proto: { text: "Beaver_LowPoly", up: 3 }, compare: ["box", "space"] },
  "card.type": { proto: { text: "Beaver_LowPoly", up: 2, child: 0 }, compare: ["box", "fill", "edge"] },
  "card.name": { proto: { text: "Beaver_LowPoly", up: 1 }, compare: ["type", "color"] },
  "card.meta": { proto: { text: "Forest Pack", up: 2 }, compare: ["box", "type", "color"] },
  "card.pick": { proto: { css: `${LIBRARY} [title="Select for bulk actions"]` }, compare: ["box", "pos", "fill", "edge"] },
  "card.quicklook": { proto: { css: `${LIBRARY} [title="Full-size preview"]` }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "card.imported": { proto: { text: "✓ in MyRPG", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "card.chip.lead": { proto: { text: "animal", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "card.chip": { proto: { text: "lowpoly", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "card.chip.more": { proto: { text: "+1", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "card.size": { proto: { text: "4.1 MB", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "card.stage": { proto: { text: "+ stage", up: 1 }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "card.favorite": { proto: { text: "☆", up: 1 }, compare: ["box", "type", "color", "fill", "edge"] },
  "card.status": { proto: { text: "◆", up: 1 }, compare: ["box", "type", "color", "fill", "edge"] },
};

// The inspector, with the prototype's first asset selected (Beaver_LowPoly: confirmed, imported,
// four traits, five linked files). `pos` only where it proves a rhythm: the panel, the name, the
// first stat row, the first link row and the action row — each is where it is only if everything
// above it has its height. The three library anchors are the ones the inspector's column moves.
const inInspector = (text, up = 0) => ({ text, within: INSPECTOR, ...(up ? { up } : {}) });
const inspector = {
  "library.toolbar": library["library.toolbar"],
  "library.grid": library["library.grid"],
  "card": library["card"],

  "inspector": { proto: { css: INSPECTOR }, compare: ["box", "pos", "fill"] },
  "inspector.preview": { proto: { css: INSPECTOR, child: 0 }, compare: ["box", "fill"] },
  "inspector.fullsize": { proto: inInspector("⤢ full size"), compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "inspector.close": { proto: inInspector("✕"), compare: ["box", "pos", "color", "fill", "edge"] },
  "inspector.body": { proto: { css: INSPECTOR, child: 1 }, compare: ["pos", "space"] },
  "inspector.name": { proto: inInspector("Beaver_LowPoly", 1), compare: ["pos", "type", "color"] },
  "inspector.status": { proto: inInspector("Confirmed", 2), compare: ["box", "type", "color", "space"] },
  "inspector.rule": { proto: { ...inInspector("Confirmed", 3), child: 2 }, compare: ["box", "fill", "edge"] },
  // The person's Confirm at the status line's end (KANBAN R8): Beaver_LowPoly's is the way back.
  "inspector.confirm": { proto: inInspector("Unconfirm"), compare: ["pos", "type", "color"] },
  "inspector.stat": { proto: inInspector("Format", 2), compare: ["box", "pos", "type", "space"] },
  "inspector.stat.key": { proto: inInspector("Format", 1), compare: ["type", "color"] },
  "inspector.stat.value": { proto: inInspector("FBX", 1), compare: ["type", "color"] },
  "inspector.heading": { proto: inInspector("TRAITS"), compare: ["type", "color"] },
  "inspector.chip.lead": { proto: inInspector("animal", 1), compare: ["box", "type", "color", "fill", "edge", "space"] },
  "inspector.chip": { proto: inInspector("lowpoly", 1), compare: ["box", "type", "color", "fill", "edge", "space"] },
  "inspector.trait.add": { proto: inInspector("hero-prop", 1), compare: ["box", "type", "color", "edge", "space"] },
  "inspector.link": { proto: inInspector("M_Beaver_Body", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "inspector.link.name": { proto: inInspector("M_Beaver_Body", 1), compare: ["type", "color"] },
  "inspector.link.state": { proto: inInspector("✓ in pack", 1), compare: ["type", "color"] },
  "inspector.collection": { proto: inInspector("Dungeon tileset picks", 1), compare: ["box", "type", "color", "edge", "space"] },
  "inspector.provenance": { proto: inInspector("Source ·", 1), compare: ["box", "type", "color", "edge", "space"] },
  "inspector.stage": { proto: inInspector("⟡ Stage", 1), compare: ["box", "pos", "type", "color", "edge", "space"] },
  "inspector.import": { proto: inInspector("✓ Imported", 1), compare: ["box", "type", "color", "fill", "edge", "space"] },
  "inspector.reidentify": { proto: inInspector("✦ Re-identify"), compare: ["box", "pos", "type", "color", "edge", "space"] },
};

// ---- the Library's overlays (plan P7b) ----
//
// Interpolated text sits in a <span> of its own in the prototype, so a chip or a button is one hop
// up from its text; static text ("+ Add tag") is the element's own.

const QUICKLOOK = '[data-screen-label="Quick Look"]';
const TRAY = '[data-screen-label="Staging tray"]';
const inLibrary = (text, up = 0) => ({ text, within: LIBRARY, ...(up ? { up } : {}) });
const inQuickLook = (text, up = 0) => ({ text, within: QUICKLOOK, ...(up ? { up } : {}) });
const inTray = (text, up = 0) => ({ text, within: TRAY, ...(up ? { up } : {}) });
const control = ["box", "type", "color", "fill", "edge", "space"];

// The active-filter bar (drawn 2026-11-26, designs 3 §5): a strip under the toolbar — a chip per
// constraint, `n of N shown`, Clear all. A chip's label is bound text (a span of its own), so the
// chip is two hops up. Its hairline is the bottom edge, which the ruler does not read: the height
// carries it.
const AF = '[data-screen-label="Active filters"]';
const afChip = (label) => ({ proto: { text: label, within: AF, up: 2 }, compare: ["pos", ...control] });
const afBar = { "filterbar": { proto: { css: AF }, compare: ["box", "pos", "space"] } };
const afTail = (shown) => ({
  "filterbar.shown": { proto: { text: shown, within: AF, up: 1 }, compare: ["pos", "type", "color"] },
  "filterbar.clear": { proto: { text: "Clear all", within: AF }, compare: ["pos", "type", "color"] },
});
const constrained = {
  ...afBar,
  "filterbar.chip.type": afChip("Sounds"),
  "filterbar.chip.status": afChip("Identified"),
  "filterbar.chip.favorite": afChip("Favorites"),
  ...afTail("1 of 19 shown"),
  "library.grid": { proto: { text: "footstep_grass_03", within: LIBRARY, up: 5 }, compare: ["pos", "space"] },
};
const libraryPack = {
  ...afBar,
  "filterbar.chip.pack": afChip("Forest Pack"),
  "filterbar.prefix": { proto: { text: "pack", within: AF, up: 1 }, compare: ["type", "color"] },
  ...afTail("3 of 19 shown"),
};

// ⚑ Filters open, rock ∧ ≤ 1k ∧ M chosen. The popover hangs from the button's right edge; the
// first chip of each group proves the rhythm of the groups above it. The search field's type is
// compared too: the prototype never styled it (Arial), which is a DEVIATIONS row, not a blind spot.
const filters = {
  "library.toolbar.count": { proto: inLibrary("2 assets · all libraries"), compare: ["type", "color"] },
  "library.filters": { proto: inLibrary("⚑ Filters"), compare: ["pos", ...control] },
  "library.filters.count": { proto: { ...inLibrary("⚑ Filters"), child: 0 }, compare: control },
  "filters": { proto: inLibrary("FILTER LIBRARY", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "filters.title": { proto: inLibrary("FILTER LIBRARY"), compare: ["pos", "type", "color"] },
  "filters.clear": { proto: inLibrary("Clear all"), compare: ["pos", "type", "color"] },
  "filters.heading": { proto: inLibrary("TRAIT"), compare: ["pos", "type", "color"] },
  "filters.heading.note": { proto: inLibrary("· models only"), compare: ["type", "color"] },
  "filters.search": { proto: { placeholder: "search traits…" }, compare: ["pos", ...control] },
  "filters.trait.on": { proto: inLibrary("rock", 1), compare: ["pos", ...control] },
  "filters.trait": { proto: inLibrary("moss", 1), compare: ["pos", ...control] },
  "filters.tris.on": { proto: inLibrary("≤ 1k", 1), compare: ["pos", ...control] },
  "filters.tris": { proto: inLibrary("1k–3k", 1), compare: control },
  "filters.size": { proto: inLibrary("S", 2), compare: ["pos", ...control] },
  "filters.size.on": { proto: inLibrary("M", 2), compare: control },
  "filters.size.tier": { proto: inLibrary("S", 1), compare: ["type", "color"] },
  "filters.size.range": { proto: inLibrary("0–1.0 MB", 1), compare: ["type", "color"] },
  // The active-filter bar under the toolbar (designs 3 §5): the three chips, n of N shown, Clear all.
  ...afBar,
  "filterbar.chip.trait": afChip("rock"),
  "filterbar.chip.tris": afChip("≤ 1k tris"),
  "filterbar.chip.size": afChip("M 1.0 MB–4.0 MB"),
  ...afTail("2 of 19 shown"),
};

// Three cards picked: the bulk bar between the toolbar and the grid, and a pick box that is on.
// The bar's hairline is its bottom edge, which the ruler does not read — its height carries it.
const picks = {
  "bulk": { proto: inLibrary("3 selected", 2), compare: ["box", "pos", "fill", "space"] },
  "bulk.count": { proto: inLibrary("3 selected", 1), compare: ["pos", "type", "color"] },
  "bulk.tag": { proto: { placeholder: "tag name…" }, compare: ["pos", ...control] },
  "bulk.add": { proto: inLibrary("+ Add tag"), compare: ["pos", ...control] },
  "bulk.remove": { proto: inLibrary("− Remove tag"), compare: control },
  // ◆ Confirm on the picks (KANBAN R8), between the tag edits and the stage toggle.
  "bulk.confirm": { proto: inLibrary("◆ Confirm", 1), compare: ["pos", ...control] },
  "bulk.stage": { proto: inLibrary("⟡ Stage all"), compare: ["pos", ...control] },
  "bulk.clear": { proto: inLibrary("✕ Clear"), compare: ["box", "pos", "type", "color"] },
  "card.pick.on": { proto: library["card.pick"].proto, compare: ["box", "pos", "fill", "edge"] },
  "library.grid": library["library.grid"],
};

// The ☰ stop: rows in a hairline frame. The first row's parts carry positions — the columns are
// fixed widths, so each x proves the ones before it; the second row proves the zebra and the pitch.
const firstRow = (extra) => ({ ...inLibrary("Beaver_LowPoly", 2), ...extra });
const list = {
  "library.toolbar": library["library.toolbar"],
  "library.view": library["library.view"],
  "library.view.on": { proto: inLibrary("☰"), compare: ["box", "pos", "color", "fill", "edge", "space"] },
  "list": { proto: inLibrary("Beaver_LowPoly", 3), compare: ["box", "pos", "edge"] },
  "row": { proto: firstRow(), compare: ["box", "pos", "fill", "space"] },
  "row.alt": { proto: inLibrary("Rock_Mossy_03", 2), compare: ["box", "pos", "fill"] },
  "row.thumb": { proto: firstRow({ child: 0 }), compare: ["box", "pos", "fill", "edge"] },
  "row.type": { proto: firstRow({ child: 1 }), compare: ["box", "pos", "fill", "edge"] },
  "row.name": { proto: inLibrary("Beaver_LowPoly", 1), compare: ["box", "pos", "type", "color"] },
  "row.name.unknown": { proto: inLibrary("SM_Asset_0117", 1), compare: ["type", "color"] },
  "row.pack": { proto: inLibrary("Forest Pack", 1), compare: ["box", "pos", "type", "color"] },
  "row.size": { proto: inLibrary("4.1 MB", 1), compare: ["box", "pos", "type", "color"] },
  "row.stats": { proto: inLibrary("1.2k tris · 4.1 MB", 1), compare: ["box", "pos", "type", "color"] },
  "row.status": { proto: inLibrary("Confirmed", 1), compare: ["box", "pos", "type", "color"] },
  "row.favorite": { proto: inLibrary("☆", 1), compare: ["pos", ...control] },
  "row.quicklook": { proto: { css: `${LIBRARY} [title="Full-size preview"]` }, compare: ["pos", ...control] },
  "row.stage": { proto: inLibrary("+ stage", 1), compare: ["pos", ...control] },
};

// The engine's config notices (designs 3 §7): the band across the top of the main pane, its mark,
// the message, and — for a file set aside — the ✕. Everything under it starts lower: the toolbar.
const CONFIG = '[data-screen-label="Config notice"]';
const CONFIG_UNREADABLE = '[data-screen-label="Config unreadable"]';
const libraryConfig = {
  "config": { proto: { css: CONFIG }, compare: ["box", "pos", "fill", "space"] },
  "config.mark": { proto: { css: CONFIG, child: 0 }, compare: ["type", "color"] },
  "config.line": { proto: { css: CONFIG, child: 1 }, compare: ["type", "color"] },
  "config.dismiss": { proto: { css: CONFIG, child: 2 }, compare: ["pos", "color"] },
  "library.toolbar": { proto: { text: "19 assets · all libraries", up: 2 }, compare: ["box", "pos", "space"] },
};
// A damaged catalog (ADR-0041): the engine screen — the empty-state block over the bare window,
// offering the newest good backup with the gold call to action.
const DAMAGED = '[data-screen-label="Catalog damaged"]';
const inDamaged = (text, up = 0) => ({ text, within: DAMAGED, ...(up ? { up } : {}) });
const DAMAGED_TITLE = "Your library’s catalog is damaged";
const damaged = {
  "engine": { proto: { css: DAMAGED }, compare: ["box", "pos", "fill"] },
  "engine.empty": { proto: inDamaged(DAMAGED_TITLE, 2), compare: ["pos", "space"] },
  // The app draws the logo mark (an SVG 32 px wide) where the prototype has a ◈ glyph 27 px wide:
  // its type and colour are compared; where the block sits is the title's and the block's.
  "engine.mark": { proto: inDamaged("◈", 1), compare: ["type", "color"] },
  "engine.title": { proto: inDamaged(DAMAGED_TITLE, 1), compare: ["pos", "type", "color"] },
  "engine.line": { proto: inDamaged("It failed its integrity check, so Lodestash did not open it. The newest good backup is from 1 Dec 2026, 09:30 — catalog.db.daily-20261201-093000.bak. Restoring it moves the damaged file aside; nothing is deleted.", 1), compare: ["type", "color"] },
  "engine.restore": { proto: inDamaged("Restore this backup…", 1), compare: control },
};
const libraryConfigUnreadable = {
  "config.unreadable": { proto: { css: CONFIG_UNREADABLE }, compare: ["box", "pos", "fill", "space"] },
  "config.unreadable.line": { proto: { css: CONFIG_UNREADABLE, child: 1 }, compare: ["type", "color"] },
};

// The ☰ stop with the first row picked by its box (designs 3 §1): the bulk bar pushes the list
// down; every row's pick box shows, centred over its thumb — the first on, the second off.
const ROW_PICK = `${LIBRARY} [title="Select for bulk actions"]`;
const listPicks = {
  "bulk": { proto: inLibrary("1 selected", 2), compare: ["box", "pos", "fill", "space"] },
  "list": { proto: inLibrary("Beaver_LowPoly", 3), compare: ["box", "pos", "edge"] },
  "row.pick.on": { proto: { css: ROW_PICK }, compare: ["box", "pos", "fill", "edge"] },
  "row.pick": { proto: { css: ROW_PICK, nth: 1 }, compare: ["box", "pos", "fill", "edge"] },
};

// Quick Look. The panel is centred in the window whatever is behind it, so every position here is
// the dialog's own layout. `peek` is what all three states share; each adds what its media type draws.
const peek = (name, typeLabel, lead) => ({
  "quicklook": { proto: { css: QUICKLOOK, child: 0 }, compare: ["box", "pos", "fill", "edge"] },
  "quicklook.preview": { proto: { css: `${QUICKLOOK} > div > div` }, compare: ["box", "pos", "fill"] },
  "quicklook.body": { proto: { css: `${QUICKLOOK} > div > div`, nth: 1 }, compare: ["box", "pos", "space"] },
  "quicklook.name": { proto: inQuickLook(name, 1), compare: ["pos", "type", "color"] },
  "quicklook.status": { proto: inQuickLook("Confirmed", 2), compare: ["box", "pos", "type", "color", "space"] },
  "quicklook.status.type": { proto: inQuickLook(typeLabel, 1), compare: ["type", "color"] },
  "quicklook.stat": { proto: inQuickLook("Format", 2), compare: ["box", "pos", "type", "space"] },
  "quicklook.chip.lead": { proto: inQuickLook(lead, 1), compare: ["pos", ...control] },
  "quicklook.stage": { proto: inQuickLook("⟡ Stage", 1), compare: ["box", "pos", "type", "color", "edge", "space"] },
  "quicklook.import": { proto: inQuickLook("✓ Imported", 1), compare: ["pos", ...control] },
});
const quicklook = {
  ...peek("Beaver_LowPoly", "Model — low-res pre-render", "animal"),
  "quicklook.scrim": { proto: { css: QUICKLOOK }, compare: ["box", "pos", "fill"] },
  "quicklook.caption": { proto: inQuickLook("low-res pre-render · orbit viewport in app"), compare: ["pos", ...control] },
  "quicklook.type": { proto: { ...inQuickLook("Beaver_LowPoly", 2), child: 0 }, compare: ["box", "fill", "edge"] },
  "quicklook.close": { proto: inQuickLook("✕"), compare: ["box", "pos", "color", "fill", "edge"] },
  "quicklook.rule": { proto: { ...inQuickLook("Confirmed", 3), child: 2 }, compare: ["box", "pos", "fill", "edge"] },
  "quicklook.stat.key": { proto: inQuickLook("Format", 1), compare: ["type", "color"] },
  "quicklook.stat.value": { proto: inQuickLook("FBX", 1), compare: ["type", "color"] },
  "quicklook.chip": { proto: inQuickLook("lowpoly", 1), compare: control },
  "quicklook.prev": { proto: inQuickLook("← prev"), compare: ["pos", "type", "color"] },
  "quicklook.hint": { proto: inQuickLook("Esc closes · ← → step"), compare: ["pos", "type", "color"] },
  "quicklook.next": { proto: inQuickLook("next →"), compare: ["pos", "type", "color"] },
};
// A sound: the 30-bar waveform over the transport. The scrubber is a native range input the
// prototype never styled — only where it sits is compared.
const bar = (extra) => ({ css: `${QUICKLOOK} > div > div > div > div > div`, ...extra });
const quicklookSound = {
  ...peek("rock_pickup_01", "Sound", "pickup"),
  "quicklook.wave": { proto: { css: `${QUICKLOOK} > div > div > div > div` }, compare: ["box", "pos", "space"] },
  "quicklook.wave.bar": { proto: bar(), compare: ["box", "pos", "fill", "edge"] },
  "quicklook.wave.bar.last": { proto: bar({ nth: 29 }), compare: ["box", "pos", "fill"] },
  "quicklook.transport": { proto: inQuickLook("▶", 2), compare: ["box", "pos", "space"] },
  "quicklook.play": { proto: inQuickLook("▶", 1), compare: ["box", "pos", "color", "fill", "edge"] },
  "quicklook.scrub": { proto: { css: `${QUICKLOOK} input[type="range"]` }, compare: ["box", "pos"] },
  "quicklook.time": { proto: inQuickLook("0:00.0 / 0:01.2", 1), compare: ["box", "pos", "type", "color"] },
};
const quicklookImage = peek("bark_oak_albedo", "Image — full preview", "albedo");
// A material on its shader ball (designs 11): Rock_Mossy_Mat, stepped into the sample by
// `ls-material` — the ball, its maps top left (one caption each), the live view's caption.
const quicklookMaterial = {
  ...peek("Rock_Mossy_Mat", "Material — 3D view", "rock"),
  "quicklook.status": { proto: inQuickLook("Identified", 2), compare: ["box", "pos", "type", "color", "space"] },
  "quicklook.import": { proto: inQuickLook("↧ Import", 1), compare: ["pos", ...control] },
  // Its text is the live view's once drawn (loading, or why there is none, before): no box.
  "quicklook.caption": { proto: inQuickLook("drag to orbit · right-drag pans · scroll zooms · F fits"), compare: ["pos", "type", "color", "fill", "edge", "space"] },
  "quicklook.maps": { proto: { css: '[data-screen-label="Material maps"]' }, compare: ["box", "pos", "space"] },
  // A map's line is bound text (a span of its own): its caption is one hop up.
  "quicklook.map": { proto: inQuickLook("_BaseMap · T_Rock_Moss_Albedo", 1), compare: ["pos", ...control] },
  "quicklook.map.missing": { proto: inQuickLook("_OcclusionMap — not found", 1), compare: ["type", "color", "fill", "space"] },
};

// The staging tray, bottom right, with two models and a sound in it. A sound has no picture: its
// tile holds the type mark instead.
const tile = (extra) => ({ css: `${TRAY} > div:nth-child(2) > div`, ...extra });
const staging = {
  "staging": { proto: { css: TRAY }, compare: ["box", "pos", "fill", "edge", "space"] },
  "staging.title": { proto: inTray("⟡ Staging"), compare: ["pos", "type", "color"] },
  "staging.project": { proto: inTray("MyRPG", 2), compare: ["pos", "type", "color", "space"] },
  "staging.project.dot": { proto: { ...inTray("MyRPG", 2), child: 0 }, compare: ["box", "fill", "edge"] },
  "staging.count": { proto: inTray("3 assets", 1), compare: ["pos", "type", "color"] },
  "staging.clear": { proto: inTray("clear"), compare: ["box", "pos", "type", "color"] },
  "staging.tiles": { proto: { css: `${TRAY} > div`, nth: 1 }, compare: ["box", "pos", "space"] },
  "staging.tile": { proto: tile(), compare: ["box", "pos", "fill", "edge"] },
  "staging.tile.sound": { proto: tile({ nth: 2 }), compare: ["box", "pos", "fill", "edge"] },
  "staging.tile.mark": { proto: tile({ nth: 2, child: 0 }), compare: ["box", "fill", "edge"] },
  "staging.deps": { proto: inTray("3 picks → 11 files incl. materials & textures", 1), compare: ["box", "pos", "type", "color"] },
  "staging.dest.label": { proto: inTray("→ /"), compare: ["pos", "type", "color"] },
  "staging.dest": { proto: { css: `${TRAY} input` }, compare: ["pos", ...control] },
  "staging.import": { proto: inTray("Export to →"), compare: ["pos", ...control] },
  "staging.caption": { proto: inTray("picks + linked files only — never the whole pack"), compare: ["box", "pos", "type", "color"] },
  "card.stage.on": { proto: inLibrary("✓ staged", 1), compare: control },
};

// The import run (UI-SPEC §16.2). The tray's head, tiles, lines and destination are `staging`'s;
// what replaces the button and its caption is measured, and the tray's box and place, which the
// new rows move. Asked: the amber panel, its sentence and the three answers. Running: the log.
const PANEL = `${TRAY} > div:nth-child(5)`;
const stagingRun = {
  "staging": staging["staging"],
  "staging.title": staging["staging.title"],
  "staging.count": staging["staging.count"],
  "staging.tiles": staging["staging.tiles"],
  "staging.deps": staging["staging.deps"],
  "staging.dest": staging["staging.dest"],
};
const stagingConflict = {
  ...stagingRun,
  "staging.conflict": { proto: { css: PANEL }, compare: ["box", "pos", "fill", "edge", "space"] },
  "staging.conflict.text": { proto: { css: `${PANEL} > div`, nth: 0 }, compare: ["box", "pos", "type", "color"] },
  "staging.overwrite": { proto: inTray("Overwrite"), compare: ["pos", ...control] },
  "staging.skip": { proto: inTray("Skip existing"), compare: ["pos", ...control] },
  "staging.cancel": { proto: inTray("✕"), compare: ["pos", ...control] },
};
const stagingRunning = {
  ...stagingRun,
  "staging.log": { proto: { css: PANEL }, compare: ["box", "pos", "type", "color", "space"] },
  "staging.log.line": { proto: { css: `${PANEL} > div`, nth: 0 }, compare: ["pos", "type", "color"] },
};

// The tray opened with nothing in it (its tab pressed): the head as ever, "hide" where "clear" is,
// and DESIGN-GUIDELINES §7's line.
const stagingEmpty = {
  "staging": staging["staging"],
  "staging.title": staging["staging.title"],
  "staging.project": staging["staging.project"],
  "staging.project.dot": staging["staging.project.dot"],
  "staging.count": { proto: inTray("0 assets", 1), compare: ["pos", "type", "color"] },
  "staging.hide": { proto: inTray("hide"), compare: ["box", "pos", "type", "color"] },
  "staging.empty": {
    proto: inTray("Stage candidates as you browse, then import the keepers together."),
    compare: ["box", "pos", "type", "color"],
  },
};

// ---- the screens after the Library (plan P7 Screens A) ----
//
// Every one opens with the same head: a Cinzel title over a muted line, on a hairline. Its box is
// measured once per screen — the head's height is what puts everything under it where it is.
const head = (screen, title, subtitle, up = 1) => ({
  "screen.head": { proto: { text: title, within: screen, up }, compare: ["box", "pos", "space"] },
  "screen.title": { proto: { text: title, within: screen }, compare: ["pos", "type", "color"] },
  "screen.subtitle": { proto: { text: subtitle, within: screen }, compare: ["pos", "type", "color"] },
});

// Trash, with the one row the duplicate review put there (Rock_Mossy_L). The row's parts carry
// positions: the name is a fixed 180 px, the meta line takes the rest, so the two buttons' x
// prove both. "Delete file…" and the subtitle are drawn into the prototype (PROVENANCE, ADR-0027).
const TRASH = '[data-screen-label="Trash"]';
const TRASH_LINE = "Removed from the library — files stay on disk. Restore any time, or delete the file to the Recycle Bin.";
const trashRow = (extra) => ({ text: "Rock_Mossy_L", within: TRASH, up: 2, ...extra });
const trash = {
  ...head(TRASH, "Trash", TRASH_LINE),
  "trash.list": { proto: { text: "Rock_Mossy_L", within: TRASH, up: 3 }, compare: ["box", "pos", "edge"] },
  "trash.row": { proto: trashRow(), compare: ["box", "pos", "fill", "space"] },
  "trash.row.type": { proto: trashRow({ child: 0 }), compare: ["box", "fill", "edge"] },
  "trash.row.name": { proto: { text: "Rock_Mossy_L", within: TRASH, up: 1 }, compare: ["box", "pos", "type", "color"] },
  "trash.row.meta": { proto: trashRow({ child: 2 }), compare: ["pos", "type", "color"] },
  "trash.restore": { proto: { text: "↩ Restore", within: TRASH }, compare: ["pos", ...control] },
  "trash.delete": { proto: { text: "Delete file…", within: TRASH }, compare: ["pos", ...control] },
};
// Nothing removed: the mark and the line, centred under the head.
const trashEmpty = {
  ...head(TRASH, "Trash", TRASH_LINE),
  "trash.empty": { proto: { text: "Trash is empty.", within: TRASH, up: 1 }, compare: ["pos", "space"] },
  "trash.empty.line": { proto: { text: "Trash is empty.", within: TRASH }, compare: ["type", "color"] },
};

// Favorites: the head with the starred count at its end, then the Library's own cards. The card
// is measured again here because it is this screen's grid that places it.
const FAVORITES = '[data-screen-label="Favorites"]';
const FAVORITES_LINE = "Assets you've starred — your go-to loot, one click away. Star anything from the ☆ on its card in any view.";
const inFavorites = (text, up = 0) => ({ text, within: FAVORITES, ...(up ? { up } : {}) });
const favoritesHead = {
  ...head(FAVORITES, "Favorites", FAVORITES_LINE, 2),
  "favorites.mark": { proto: inFavorites("★"), compare: ["pos", "color"] },
  "favorites.count": { proto: inFavorites("starred", 1), compare: ["pos", "type", "color"] },
  "favorites.count.unit": { proto: inFavorites("starred"), compare: ["type", "color"] },
};
const favorites = {
  ...favoritesHead,
  "library.grid": { proto: inFavorites("Beaver_LowPoly", 5), compare: ["pos", "space"] },
  "card": { proto: inFavorites("Beaver_LowPoly", 4), compare: ["box", "pos", "fill", "edge"] },
  "card.favorite": { proto: { css: `${FAVORITES} [title="Favorite"]` }, compare: ["box", "pos", "type", "color", "fill", "edge"] },
  "inspector.tab": library["inspector.tab"],
  "staging.tab": library["staging.tab"],
};
const favoritesEmpty = {
  ...favoritesHead,
  "favorites.empty": { proto: inFavorites("Nothing starred yet", 1), compare: ["pos", "space"] },
  "favorites.empty.mark": { proto: { ...inFavorites("Nothing starred yet", 1), child: 0 }, compare: ["box", "edge"] },
  "favorites.empty.title": { proto: inFavorites("Nothing starred yet"), compare: ["type", "color"] },
  "favorites.empty.line": { proto: inFavorites("Hover any asset and tap the ☆ to keep it here."), compare: ["type", "color"] },
  "favorites.empty.action": { proto: inFavorites("Browse Library →"), compare: control },
};

// Collections, as the prototype opens it: two cards. The first ("Dungeon tileset picks", three
// models) carries the positions; the second ("Forest ambience") has a sound's tile, which draws
// its type mark where a picture would be.
const COLLECTIONS = '[data-screen-label="Collections"]';
const COLLECTIONS_LINE = "Pinned loadouts of assets per project or theme — stash tabs for your hoard. Add from any asset's inspector.";
const inCollections = (text, up = 0) => ({ text, within: COLLECTIONS, ...(up ? { up } : {}) });
const firstCollection = (extra) => ({ ...inCollections("Dungeon tileset picks", 3), ...extra });
const collections = {
  ...head(COLLECTIONS, "Collections", COLLECTIONS_LINE, 2),
  "collections.name": { proto: { placeholder: "new collection name…" }, compare: ["pos", ...control] },
  "collections.create": { proto: inCollections("+ Create"), compare: ["pos", ...control] },
  "collections.grid": { proto: inCollections("Dungeon tileset picks", 4), compare: ["pos", "space"] },
  "collection": { proto: firstCollection(), compare: ["box", "pos", "fill", "edge", "space"] },
  "collection.second": { proto: inCollections("Forest ambience", 3), compare: ["box", "pos"] },
  "collection.mark": { proto: { ...inCollections("Dungeon tileset picks", 2), child: 0 }, compare: ["pos", "color"] },
  "collection.name": { proto: inCollections("Dungeon tileset picks", 1), compare: ["pos", "type", "color"] },
  "collection.count": { proto: inCollections("3 assets", 1), compare: ["pos", "type", "color"] },
  "collection.thumbs": { proto: firstCollection({ child: 1 }), compare: ["pos", "space"] },
  "collection.thumb": { proto: { css: `${COLLECTIONS} > div:nth-child(2) > div > div:nth-child(2) > div` }, compare: ["box", "pos", "fill", "edge"] },
  "collection.browse": { proto: inCollections("Browse →"), compare: ["pos", ...control] },
  "collection.delete": { proto: inCollections("✕"), compare: ["pos", ...control] },
};

// Identify, as the prototype opens it: the arcane-washed head with what is left and the one
// action, then the backlog's cards (the first is SM_Asset_0117). The head is a block around its
// row, so the title is three hops from it.
const IDENTIFY = '[data-screen-label="Identify mode"]';
const WHERE = '[data-screen-label="Backlog by library"]';
const IDENTIFY_LINE = "Fresh loot is Unidentified — no tags, no embeddings, invisible to AI search. Appraisal runs once per asset, locally.";
const inIdentify = (text, up = 0) => ({ text, within: IDENTIFY, ...(up ? { up } : {}) });
const identify = {
  ...head(IDENTIFY, "Appraise the Backlog", IDENTIFY_LINE, 3),
  // This head is washed in the AI's colour: its fill is measured too.
  "screen.head": { proto: inIdentify("Appraise the Backlog", 3), compare: ["box", "pos", "space", "fill"] },
  "identify.count": { proto: inIdentify("unidentified", 1), compare: ["pos", "type", "color"] },
  "identify.count.unit": { proto: inIdentify("unidentified"), compare: ["type", "color"] },
  "identify.all": { proto: inIdentify("✦ Identify all (5)", 1), compare: ["pos", ...control] },
  "library.grid": { proto: inIdentify("SM_Asset_0117", 5), compare: ["pos", "space"] },
  "card": { proto: inIdentify("SM_Asset_0117", 4), compare: ["box", "pos", "fill", "edge"] },
  "inspector.tab": library["inspector.tab"],
  "staging.tab": library["staging.tab"],
  // WHERE THE BACKLOG IS (drawn 2026-11-26, designs 3 §2), between the head and the cards: a line
  // per library holding backlog — Humble 3, Asset Store 2 — its name, slate bar, count, ✦ Appraise.
  // The hairline is the section's bottom edge, which the ruler does not read: its height carries it.
  "identify.where": { proto: { css: WHERE }, compare: ["box", "pos", "space"] },
  "identify.where.heading": { proto: { text: "WHERE THE BACKLOG IS", within: WHERE }, compare: ["pos", "type", "color"] },
  "identify.where.line": { proto: { text: "Humble", within: WHERE, up: 2 }, compare: ["box", "pos", "space"] },
  "identify.where.name": { proto: { text: "Humble", within: WHERE, up: 1 }, compare: ["box", "type", "color"] },
  "identify.where.bar": { proto: { text: "Humble", within: WHERE, up: 2, child: 1 }, compare: ["box", "pos", "fill", "edge"] },
  "identify.where.count": { proto: { text: "3", within: WHERE, up: 1 }, compare: ["type", "color"] },
  "identify.where.appraise": { proto: { text: "✦ Appraise", within: WHERE }, compare: ["pos", ...control] },
};

// Duplicates, the review queue (UI-SPEC §5, drawn 2026-11-23), as the prototype opens it: four
// groups in the 280 px list, the first (Rock_Mossy_03 against Rock_Mossy_L) in the compare pane —
// the keeper and the member side by side over the differ-is-gold stat table, then the three
// decisions. Each name appears twice (the list row and the member card), so the card is the
// second match.
const DUPLICATES = '[data-screen-label="Duplicate review"]';
const DUPLICATES_LIST = '[data-screen-label="Duplicate groups"]';
const DUPLICATES_LINE = "Near-duplicates found across packs. Nothing is ever auto-deleted — you decide.";
const inDuplicates = (text, up = 0) => ({ text, within: DUPLICATES, ...(up ? { up } : {}) });
const inQueue = (text, up = 0) => ({ text, within: DUPLICATES_LIST, ...(up ? { up } : {}) });
const duplicatesFrame = (progress) => ({
  ...head(DUPLICATES, "Duplicate Review", DUPLICATES_LINE, 2),
  "duplicates.progress.label": { proto: inDuplicates(progress), compare: ["pos", "type", "color"] },
  "duplicates.progress": { proto: { ...inDuplicates(progress, 2), child: 1 }, compare: ["box", "pos", "fill", "edge"] },
  "duplicates.list": { proto: { css: DUPLICATES_LIST }, compare: ["box", "pos", "edge"] },
  "duplicates.list.heading": { proto: inQueue("GROUPS"), compare: ["pos", "type", "color"] },
});
const duplicates = {
  ...duplicatesFrame("0 / 4 groups reviewed"),
  "duplicates.row.on": { proto: inQueue("Rock_Mossy_03", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "duplicates.row": { proto: inQueue("Sword_Iron_02", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "duplicates.row.name": { proto: inQueue("Sword_Iron_02"), compare: ["type", "color"] },
  "duplicates.row.kind": { proto: inQueue("byte-identical"), compare: ["type", "color"] },
  "duplicates.row.count": { proto: { ...inQueue("Sword_Iron_02", 3), child: 2 }, compare: ["type", "color"] },
  "duplicates.group.title": { proto: inDuplicates("Possible duplicate"), compare: ["pos", "type", "color"] },
  "duplicates.group.reason": { proto: inDuplicates("perceptual hash · 96% similar · different packs"), compare: ["type", "color"] },
  "duplicates.member": { proto: { ...inDuplicates("Rock_Mossy_03", 4), nth: 1 }, compare: ["box", "pos", "fill", "edge"] },
  "duplicates.member.other": { proto: inDuplicates("Rock_Mossy_L", 4), compare: ["box", "pos", "fill", "edge"] },
  "duplicates.member.thumb": { proto: { ...inDuplicates("Rock_Mossy_03", 4), nth: 1, child: 1 }, compare: ["box", "pos", "fill"] },
  "duplicates.member.name": { proto: { ...inDuplicates("Rock_Mossy_03"), nth: 1 }, compare: ["type", "color"] },
  "duplicates.keeper": { proto: inDuplicates("★ keeper"), compare: ["pos", ...control] },
  "duplicates.stats": { proto: inDuplicates("Format", 3), compare: ["box", "pos", "fill", "edge"] },
  "duplicates.stat": { proto: inDuplicates("Format", 2), compare: ["box", "pos", "space"] },
  "duplicates.stat.key": { proto: inDuplicates("Format"), compare: ["type", "color"] },
  "duplicates.stat.differ": { proto: inDuplicates("FBX"), compare: ["pos", "type", "color"] },
  "duplicates.stat.same": { proto: { ...inDuplicates("Materials", 2), child: 1 }, compare: ["type", "color"] },
  "duplicates.keep": { proto: inDuplicates("Keep both"), compare: ["pos", ...control] },
  "duplicates.merge": { proto: inDuplicates("Merge tags"), compare: ["pos", ...control] },
  "duplicates.trash": { proto: inDuplicates("Remove duplicate"), compare: ["pos", ...control] },
};
// One group decided (Keep both), ↓ to the third: three members, so the pane's `2 of 3` cycle; the
// decided row dimmed with its outcome. The focus ring on the row ↓ reached is a shadow, which the
// ruler does not read — the screenshot shows it.
const duplicatesThree = {
  ...duplicatesFrame("1 / 4 groups reviewed"),
  "duplicates.row.on": { proto: inQueue("grass_tile_02", 3), compare: ["box", "pos", "fill", "edge"] },
  "duplicates.row.outcome": { proto: inQueue("✓ kept both"), compare: ["type", "color"] },
  "duplicates.cycle": { proto: inDuplicates("2 of 3", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "duplicates.cycle.label": { proto: inDuplicates("2 of 3"), compare: ["type", "color"] },
  "duplicates.member.other": { proto: inDuplicates("Grass_Ground_D", 4), compare: ["box", "pos", "fill", "edge"] },
};
// Every group decided: the list keeps its rows, the pane says there is nothing left.
const duplicatesDone = {
  ...duplicatesFrame("4 / 4 groups reviewed"),
  "duplicates.row.outcome": { proto: inQueue("✓ kept both"), compare: ["type", "color"] },
  "duplicates.empty.title": { proto: inDuplicates("No duplicates left to review."), compare: ["pos", "type", "color"] },
  "duplicates.empty.line": { proto: inDuplicates("Lodestash flags byte-identical and near-identical assets across packs. Nothing is ever deleted for you."), compare: ["pos", "type", "color"] },
};

// Stats, as the prototype opens it (Overview): four tiles, then two rows of two sections. The
// screen's values are all interpolated, so its parts are found by place: the body is the screen's
// second child, and each section's first row proves the rhythm of what is above it.
const STATS = '[data-screen-label="Stats"]';
const statsBody = (path, extra = {}) => ({ css: `${STATS} > div:nth-child(2) > ${path}`, ...extra });
const statsSection = (row, nth) => statsBody(`div:nth-child(${row}) > div`, { nth });
const statsRow = (row, nth, rows, tail = "") => statsBody(`div:nth-child(${row}) > div:nth-child(${nth + 1}) > div:nth-child(2) > div${tail}`, rows);
const words = ["pos", "type", "color"];
const stats = {
  "screen.head": { proto: { text: "Stats", within: STATS, up: 2 }, compare: ["box", "pos", "space"] },
  "screen.title": { proto: { text: "Stats", within: STATS }, compare: words },
  "screen.subtitle": { proto: { text: "Stats", within: STATS, up: 1, child: 1 }, compare: words },
  "stats.body": { proto: { css: `${STATS} > div`, nth: 1 }, compare: ["pos", "space"] },
  "stats.tiles": { proto: statsBody("div:nth-child(1)"), compare: ["box", "pos", "space"] },
  "stats.tile": { proto: statsBody("div:nth-child(1) > div"), compare: ["box", "pos", "fill", "edge", "space"] },
  "stats.tile.last": { proto: statsBody("div:nth-child(1) > div", { nth: 3 }), compare: ["box", "pos"] },
  "stats.tile.value": { proto: statsBody("div:nth-child(1) > div > div"), compare: words },
  "stats.tile.label": { proto: statsBody("div:nth-child(1) > div > div", { nth: 1 }), compare: words },
  "stats.tile.sub": { proto: statsBody("div:nth-child(1) > div > div", { nth: 2 }), compare: words },
  // SIZE BY TYPE and DISK WEIGHT BY PACK
  "stats.types": { proto: statsSection(2, 0), compare: ["box", "pos", "fill", "edge", "space"] },
  "stats.heading": { proto: { text: "SIZE BY TYPE", within: STATS }, compare: words },
  "stats.type": { proto: statsRow(2, 0), compare: ["box", "pos"] },
  "stats.type.mark": { proto: statsRow(2, 0, {}, " > div > span"), compare: ["box", "fill", "edge"] },
  "stats.type.label": { proto: statsRow(2, 0, { nth: 1 }, " > div > span"), compare: words },
  "stats.type.size": { proto: statsRow(2, 0, { nth: 2 }, " > div > span"), compare: ["type", "color"] },
  "stats.type.bar": { proto: statsRow(2, 0, { nth: 1 }, " > div"), compare: ["box", "pos", "fill", "edge"] },
  "stats.type.meta": { proto: statsRow(2, 0, { nth: 2 }, " > div"), compare: words },
  "stats.packs": { proto: statsSection(2, 1), compare: ["box", "pos"] },
  "stats.pack": { proto: statsRow(2, 1), compare: ["box", "pos"] },
  "stats.pack.name": { proto: statsRow(2, 1, {}, " > div > span"), compare: words },
  "stats.pack.count": { proto: statsRow(2, 1, { nth: 1 }, " > div > span"), compare: ["type", "color"] },
  "stats.pack.size": { proto: statsRow(2, 1, { nth: 2 }, " > div > span"), compare: ["box", "type", "color"] },
  "stats.pack.bar": { proto: statsRow(2, 1, { nth: 1 }, " > div"), compare: ["box", "pos", "fill", "edge"] },
  // HEAVIEST ASSETS and INSIGHTS
  "stats.heaviest": { proto: statsSection(3, 0), compare: ["box", "pos"] },
  "stats.heavy": { proto: statsRow(3, 0), compare: ["box", "pos", "fill", "edge", "space"] },
  "stats.heavy.tier": { proto: statsRow(3, 0, {}, " > span"), compare: ["pos", "type", "edge", "space"] },
  "stats.heavy.name": { proto: statsRow(3, 0, {}, " > div > div"), compare: words },
  "stats.heavy.desc": { proto: statsRow(3, 0, { nth: 1 }, " > div > div"), compare: ["type", "color"] },
  "stats.heavy.stats": { proto: statsRow(3, 0, { nth: 1 }, " > span"), compare: ["type", "color"] },
  "stats.insights": { proto: statsSection(3, 1), compare: ["box", "pos"] },
  "stats.insight": { proto: statsRow(3, 1), compare: ["pos", "fill", "edge", "space"] },
  "stats.insight.mark": { proto: statsRow(3, 1, {}, " > span"), compare: ["pos"] },
  "stats.insight.text": { proto: statsRow(3, 1, { nth: 1 }, " > span"), compare: ["type", "color"] },
  "stats.insight.action": { proto: statsRow(3, 1, { nth: 2 }, " > span"), compare: ["type"] },
};

// Compare (UI-SPEC §13, drawn 2026-11-23): two cards picked — Rock_Mossy_03 and Rock_Mossy_L — and
// the inspector's column is the compare pane, 460 px: a preview per pick over one stat table with a
// column each (gold where they differ), and a Keep per column. Four picked (⇔ Compare 4) widen it
// by 120 px a pick past two.
const COMPARE = '[data-screen-label="Compare"]';
const inCompare = (text, up = 0) => ({ text, within: COMPARE, ...(up ? { up } : {}) });
const compareFrame = (count) => ({
  "compare": { proto: { css: COMPARE }, compare: ["box", "pos", "fill"] },
  "compare.heading": { proto: inCompare("COMPARE"), compare: ["pos", "type", "color"] },
  "compare.count": { proto: inCompare(count), compare: ["type", "color"] },
  "compare.close": { proto: { ...inCompare("✕") }, compare: ["box", "pos", "color", "fill", "edge"] },
});
const compare = {
  ...compareFrame("2 picked · 6 rows differ"),
  "library.grid": library["library.grid"],
  "compare.thumb": { proto: { ...inCompare("Rock_Mossy_03", 3), child: 0 }, compare: ["box", "pos", "fill", "edge"] },
  "compare.name": { proto: inCompare("Rock_Mossy_03"), compare: ["pos", "type", "color"] },
  "compare.pack": { proto: inCompare("Synty · Forest Pack"), compare: ["type", "color"] },
  "compare.table": { proto: inCompare("Format", 3), compare: ["box", "pos", "fill", "edge"] },
  "compare.row": { proto: inCompare("Format", 2), compare: ["box", "space"] },
  "compare.key": { proto: inCompare("Format"), compare: ["type", "color"] },
  "compare.differ": { proto: inCompare("FBX"), compare: ["pos", "type", "color"] },
  "compare.same": { proto: { ...inCompare("Materials", 2), child: 1 }, compare: ["type", "color"] },
  "compare.keep": { proto: inCompare("Keep left", 1), compare: ["pos", ...control] },
  "compare.keep.line": { proto: inCompare("Keep removes the other one from the library — to the Trash, catalog-only. Files stay on disk."), compare: ["type", "color"] },
};
const compare4 = {
  ...compareFrame("4 picked · 12 rows differ"),
  "compare.keep": { proto: inCompare("Keep this", 1), compare: ["pos", ...control] },
};
// Compare beyond the Library (designs 10 §1): the same pane on Favorites (two picked — Beaver_LowPoly
// and Rock_Mossy_03, 460 px) and on Identify (three, ⇔ Compare 3 — 580 px), each under its screen's
// bulk bar, with the pick boxes on.
const favoritesCompare = {
  ...compareFrame("2 picked · 6 rows differ"),
  "library.grid": favorites["library.grid"],
  "bulk": { proto: inFavorites("2 selected", 2), compare: ["box", "pos", "fill", "space"] },
  "bulk.count": { proto: inFavorites("2 selected", 1), compare: ["pos", "type", "color"] },
  "card.pick.on": { proto: { css: `${FAVORITES} [title="Select for bulk actions"]` }, compare: ["box", "pos", "fill", "edge"] },
  "compare.thumb": { proto: { ...inCompare("Beaver_LowPoly", 3), child: 0 }, compare: ["box", "pos", "fill", "edge"] },
  "compare.name": { proto: inCompare("Beaver_LowPoly"), compare: ["pos", "type", "color"] },
  "compare.pack": { proto: inCompare("Synty · Forest Pack"), compare: ["type", "color"] },
  "compare.table": { proto: inCompare("Format", 3), compare: ["box", "pos", "fill", "edge"] },
  "compare.differ": { proto: inCompare("1,248"), compare: ["pos", "type", "color"] },
  "compare.same": { proto: { ...inCompare("Format", 2), child: 1 }, compare: ["type", "color"] },
  "compare.keep": { proto: inCompare("Keep left", 1), compare: ["pos", ...control] },
};
const identifyCompare = {
  ...compareFrame("3 picked · 9 rows differ"),
  "library.grid": identify["library.grid"],
  "bulk": { proto: inIdentify("3 selected", 2), compare: ["box", "pos", "fill", "space"] },
  "bulk.count": { proto: inIdentify("3 selected", 1), compare: ["pos", "type", "color"] },
  "card.pick.on": { proto: { css: `${IDENTIFY} [title="Select for bulk actions"]` }, compare: ["box", "pos", "fill", "edge"] },
  "compare.name": { proto: inCompare("SM_Asset_0117"), compare: ["pos", "type", "color"] },
  "compare.table": { proto: inCompare("Format", 3), compare: ["box", "pos", "fill", "edge"] },
  "compare.keep": { proto: inCompare("Keep this", 1), compare: ["pos", ...control] },
  "compare.keep.line": { proto: inCompare("Keep removes the other 2 from the library — to the Trash, catalog-only. Files stay on disk."), compare: ["type", "color"] },
};

// ---- the last screens (plan P7 Screens B) ----

// Packages, as the prototype opens it: a card per publisher (a raised head — ▤, the name, how many
// assets — over a line per pack: name, the amber `N unid` pill when there are any, the count,
// ◉ Stats, Browse →). The first card carries the positions; the second proves the rhythm; the
// first pill is POLYGON City's, in the third card.
const PACKAGES = '[data-screen-label="Packages"]';
const PACKAGES_LINE = "Everything you own, by publisher → pack. Browse a pack to see just its contents.";
const inPackages = (text, up = 0) => ({ text, within: PACKAGES, ...(up ? { up } : {}) });
const packages = {
  ...head(PACKAGES, "Packages", PACKAGES_LINE),
  "packages.list": { proto: { css: `${PACKAGES} > div`, nth: 1 }, compare: ["pos", "space"] },
  "packages.group": { proto: inPackages("Synty", 3), compare: ["box", "pos", "fill", "edge"] },
  "packages.group.head": { proto: inPackages("Synty", 2), compare: ["box", "pos", "fill", "space"] },
  "packages.group.mark": { proto: { ...inPackages("Synty", 2), child: 0 }, compare: ["pos", "color"] },
  "packages.group.name": { proto: inPackages("Synty"), compare: ["type", "color"] },
  "packages.group.count": { proto: { ...inPackages("Synty", 2), child: 2 }, compare: ["type", "color"] },
  "packages.group.second": { proto: inPackages("Human3", 3), compare: ["box", "pos"] },
  "packages.pack": { proto: inPackages("Forest Pack", 2), compare: ["box", "pos", "space"] },
  "packages.pack.name": { proto: inPackages("Forest Pack"), compare: ["type", "color"] },
  "packages.pack.count": { proto: { ...inPackages("Forest Pack", 2), child: 1 }, compare: ["type", "color"] },
  "packages.pack.stats": { proto: inPackages("◉ Stats"), compare: ["pos", ...control] },
  "packages.pack.browse": { proto: inPackages("Browse →"), compare: ["pos", ...control] },
  "packages.unid": { proto: inPackages("unid"), compare: ["box", "type", "color", "edge", "space"] },
  // Drawn 2026-11-26 (designs 3 §4): the pack's size in a fixed column after its count; in the
  // third card, a cache pack never unpacked (Extract) and one whose archive is gone (Retarget…).
  "packages.pack.size": { proto: { ...inPackages("Forest Pack", 2), child: 2 }, compare: ["box", "type", "color"] },
  "packages.pack.extract": { proto: inPackages("Extract"), compare: control },
  "packages.pack.missing": { proto: inPackages("archive missing"), compare: ["type", "color"] },
  "packages.pack.retarget": { proto: inPackages("Retarget…"), compare: control },
};

// Unity Assets, as the prototype opens it: the head with its one call to action, then a card per
// .unitypackage that is its own library (mark, name, publisher, kind pill, archive path, figures,
// ↻ Sync, Open →). The first card carries the positions; the second proves the grid.
const UNITY = '[data-screen-label="Unity Assets"]';
const UNITY_LINE = ".unitypackage archives, indexed in place — nothing is unpacked until you preview or pull a file. Each package is its own library.";
const inUnity = (text, up = 0) => ({ text, within: UNITY, ...(up ? { up } : {}) });
const unity = {
  ...head(UNITY, "Unity Assets", UNITY_LINE, 2),
  "unity.add": { proto: inUnity("Add Unity packages…"), compare: ["pos", ...control] },
  "unity.grid": { proto: { css: `${UNITY} > div:nth-child(2) > div` }, compare: ["pos", "space"] },
  "unity.card": { proto: inUnity("POLYGON - City Pack", 4), compare: ["box", "pos", "fill", "edge", "space"] },
  "unity.card.second": { proto: inUnity("GDC Game Audio Bundle", 4), compare: ["box", "pos"] },
  "unity.card.mark": { proto: { ...inUnity("POLYGON - City Pack", 3), child: 0 }, compare: ["box", "pos", "fill", "edge"] },
  "unity.card.name": { proto: inUnity("POLYGON - City Pack"), compare: ["type", "color"] },
  "unity.card.meta": { proto: inUnity("Synty Studios · v1.14"), compare: ["type", "color"] },
  "unity.card.kind": { proto: inUnity("3D Models", 1), compare: ["type", "color", "edge", "space"] },
  "unity.card.path": { proto: inUnity("Asset Store-5.x/Synty Studios/POLYGON City Pack.unitypackage"), compare: ["type", "color"] },
  "unity.card.stats": { proto: inUnity("1240 assets · 412.0 MB"), compare: ["type", "color"] },
  "unity.sync": { proto: inUnity("↻ Sync"), compare: ["pos", ...control] },
  "unity.open": { proto: inUnity("Open →"), compare: ["pos", ...control] },
};

// Traits, as the prototype opens it: NEW TRAIT (name, applies-to pills, ⚙ advanced, + Add trait),
// the three trait cards (hero-prop and loopable teaching, trim-sheet paused), and PROMOTE EXISTING
// TAGS. The first card carries the positions; the second proves the grid.
const TRAITS = '[data-screen-label="Trait library"]';
const TRAITS_LINE = "Your own tagging vocabulary. Traits marked ✦ teaching are fed to the identifier — future scans tag with your words, not just its own.";
const inTraits = (text, up = 0) => ({ text, within: TRAITS, ...(up ? { up } : {}) });
const traits = {
  ...head(TRAITS, "Trait Library", TRAITS_LINE),
  "traits.body": { proto: { css: `${TRAITS} > div`, nth: 1 }, compare: ["pos", "space"] },
  "traits.new": { proto: inTraits("NEW TRAIT", 1), compare: ["box", "pos", "fill", "edge", "space"] },
  "traits.new.heading": { proto: inTraits("NEW TRAIT"), compare: ["type", "color"] },
  "traits.name": { proto: { placeholder: "trait name — e.g. hero-prop" }, compare: ["pos", ...control] },
  "traits.scope.label": { proto: inTraits("applies to"), compare: ["type", "color"] },
  "traits.scope.on": { proto: inTraits("any", 1), compare: ["pos", ...control] },
  "traits.scope": { proto: inTraits("model", 1), compare: control },
  "traits.advanced": { proto: inTraits("⚙ advanced"), compare: ["pos", ...control] },
  "traits.add": { proto: inTraits("+ Add trait"), compare: ["pos", ...control] },
  "traits.grid": { proto: { css: `${TRAITS} > div:nth-child(2) > div:nth-child(2)` }, compare: ["pos", "space"] },
  "trait": { proto: inTraits("hero-prop", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "trait.second": { proto: inTraits("loopable", 3), compare: ["box", "pos"] },
  "trait.chip": { proto: inTraits("hero-prop", 1), compare: ["pos", ...control] },
  "trait.scope": { proto: inTraits("models only"), compare: ["type", "color"] },
  "trait.count": { proto: inTraits("0 tagged"), compare: ["type", "color"] },
  "trait.usage": { proto: inTraits("Set-dressing props important enough for close-ups — higher poly budget is fine."), compare: ["type", "color"] },
  "trait.teach": { proto: inTraits("✦ teaching identifier", 1), compare: ["pos", ...control] },
  "trait.paused": { proto: inTraits("⏸ paused", 1), compare: control },
  "trait.find": { proto: inTraits("⌕ find tagged"), compare: ["pos", ...control] },
  "trait.style": { proto: inTraits("✎ style"), compare: ["pos", ...control] },
  "trait.delete": { proto: inTraits("✕"), compare: ["pos", "type", "color"] },
  "traits.promote": { proto: inTraits("✦ PROMOTE EXISTING TAGS", 1), compare: ["box", "pos", "fill", "edge", "space"] },
  "traits.promote.heading": { proto: inTraits("✦ PROMOTE EXISTING TAGS"), compare: ["type", "color"] },
  "traits.promote.line": { proto: inTraits("Tags already on your assets — your manual ones and the identifier's frequent picks. Promote one to make it a first-class trait with a color, icon, and usage note."), compare: ["type", "color"] },
  "traits.promote.tag": { proto: inTraits("rock · 3", 1), compare: ["pos", ...control] },
};

// Settings, at the top of its scroll: the head, the 760 px column, WATCHED SOURCES with its rows
// (dot, name, path, meta, the exclusions chip, the watch switch), and where the next card starts.
// The first row carries the positions; its chip is the cache's ("1 excluded"), so the chip's look
// is measured on the second row's ("exclusions").
const SETTINGS = '[data-screen-label="Settings"]';
const SETTINGS_LINE = "Sources, the identify profile matched to your hardware, the preview cache and extracted packs, and the live engine bridge.";
const inSettings = (text, up = 0) => ({ text, within: SETTINGS, ...(up ? { up } : {}) });
const firstSource = (up, extra = {}) => ({ ...inSettings("Unity Asset Store cache", up), ...extra });
const settings = {
  ...head(SETTINGS, "Settings", SETTINGS_LINE),
  "settings.body": { proto: { css: `${SETTINGS} > div`, nth: 1 }, compare: ["pos", "space"] },
  "settings.card": { proto: inSettings("WATCHED SOURCES", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "settings.card.heading": { proto: inSettings("WATCHED SOURCES"), compare: ["pos", "type", "color"] },
  "settings.add": { proto: inSettings("+ Add source"), compare: ["pos", ...control] },
  "settings.source": { proto: firstSource(4), compare: ["box", "pos", "fill", "edge"] },
  "settings.source.main": { proto: firstSource(3), compare: ["space"] },
  "settings.source.dot": { proto: firstSource(3, { child: 0 }), compare: ["box", "pos"] },
  "settings.source.name": { proto: inSettings("Unity Asset Store cache"), compare: ["pos", "type", "color"] },
  "settings.source.path": { proto: inSettings("C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x"), compare: ["type", "color"] },
  "settings.source.meta": { proto: inSettings("3 packs · auto-detected"), compare: ["type", "color"] },
  "settings.source.excludes": { proto: { css: `${SETTINGS} [title="Per-source blacklist"]`, nth: 1 }, compare: control },
  "settings.source.switch": { proto: firstSource(3, { child: 4 }), compare: ["box", "pos", "fill"] },
  "settings.card.second": { proto: inSettings("IDENTIFY PROFILE", 1), compare: ["pos"] },
};

// Settings → MODEL CONTEXT PROTOCOL switched on (UI-SPEC §11.5): the card's look, its state pill,
// the switch row, the ENDPOINT and ACCESS TOKEN fields and ↻ Regenerate. No positions: the cards
// above it (IDENTIFY PROFILE, the quality tiles, the size track) are drawn from other data and
// other designs than the prototype's, so where this card starts is theirs to say.
const inMcp = (text, up = 0) => inSettings(text, up);
const MCP_STATUS = '[data-screen-label="MCP status"]';
const MCP_TOKEN = '[data-screen-label="MCP token"]';
const MCP_HOST = '[data-screen-label="MCP host"]';
const MCP_DEST = '[data-screen-label="Agent destination"]';
const DEST_TOKEN = '[data-screen-label="Destination token"]';
const inToken = (text, up = 0) => ({ text, within: DEST_TOKEN, ...(up ? { up } : {}) });
const settingsMcp = {
  "settings.mcp": { proto: inMcp("MODEL CONTEXT PROTOCOL", 2), compare: ["fill", "edge", "space"] },
  "settings.mcp.heading": { proto: inMcp("MODEL CONTEXT PROTOCOL"), compare: ["type", "color"] },
  "settings.mcp.pill": { proto: inMcp("● listening · 127.0.0.1:4319", 1), compare: ["type", "color", "edge", "space"] },
  "settings.mcp.toggle": { proto: inMcp("Enable MCP server", 2), compare: ["fill", "edge"] },
  "settings.mcp.toggle.main": { proto: inMcp("Enable MCP server", 2), compare: ["space"] },
  "settings.mcp.toggle.title": { proto: inMcp("Enable MCP server"), compare: ["type", "color"] },
  "settings.mcp.toggle.line": { proto: inMcp("Serves the Lodestash tools over a local MCP endpoint on port 4319."), compare: ["type", "color"] },
  "settings.mcp.switch": { proto: { ...inMcp("Enable MCP server", 2), child: 1 }, compare: ["box", "fill"] },
  "settings.mcp.endpoint.label": { proto: inMcp("ENDPOINT"), compare: ["type", "color"] },
  "settings.mcp.endpoint.box": { proto: inMcp("http://127.0.0.1:4319/mcp", 2), compare: ["fill", "edge", "space"] },
  "settings.mcp.endpoint.value": { proto: inMcp("http://127.0.0.1:4319/mcp"), compare: ["type", "color"] },
  "settings.mcp.token.value": { proto: inMcp("•".repeat(24), 1), compare: ["type", "color"] },
  "settings.mcp.regenerate": { proto: inMcp("↻ Regenerate"), compare: ["type", "color", "edge", "space"] },
  // ALLOWED ACTIONS (plan 2026-11-22-v2-p8-mcp-allowed): its label and its first row — the
  // prototype's `identify_asset`, the app's first agent tool in catalog order. Look, not words:
  // the app has one row per real tool where the prototype has three group switches (DEVIATIONS).
  "settings.mcp.tools.label": { proto: inMcp("ALLOWED ACTIONS"), compare: ["type", "color"] },
  "settings.mcp.tool": { proto: inMcp("get_server_info", 3), compare: ["fill", "edge"] },
  "settings.mcp.tool.main": { proto: inMcp("get_server_info", 3), compare: ["space"] },
  "settings.mcp.tool.name": { proto: inMcp("get_server_info", 1), compare: ["type", "color"] },
  "settings.mcp.tool.line": { proto: inMcp("App, schema and API versions. · reads only", 1), compare: ["type", "color"] },
  "settings.mcp.tool.switch": { proto: { ...inMcp("get_server_info", 3), child: 1 }, compare: ["box", "fill"] },
  // The card as built (drawn 2026-11-26, designs 3 §6): what the server is doing, the port, the
  // token as dots with Show and ⧉ Copy, where it is kept, each host's command, the tools' count.
  "settings.mcp.line": { proto: { css: MCP_STATUS }, compare: ["type", "color"] },
  "settings.mcp.port.label": { proto: inMcp("Port (1024–65535)"), compare: ["type", "color"] },
  "settings.mcp.port": { proto: { ...inMcp("Port (1024–65535)", 1), child: 1 }, compare: ["type", "color", "fill", "edge", "space"] },
  "settings.mcp.port.save": { proto: inMcp("Save port"), compare: ["type", "color", "edge", "space"] },
  "settings.mcp.token.show": { proto: { text: "Show", within: MCP_TOKEN, up: 1 }, compare: ["type", "color", "edge", "space"] },
  "settings.mcp.token.copy": { proto: { text: "⧉ Copy", within: MCP_TOKEN }, compare: ["type", "color", "edge", "space"] },
  "settings.mcp.token.note": { proto: inMcp("Kept in this computer's credential store until you regenerate it. Anyone holding it can call every tool the app allows."), compare: ["type", "color"] },
  "settings.mcp.host.label": { proto: { text: "ADD TO CLAUDE CODE", within: MCP_HOST, up: 1 }, compare: ["type", "color"] },
  "settings.mcp.host.box": { proto: { css: MCP_HOST, child: 1 }, compare: ["fill", "edge", "space"] },
  "settings.mcp.host.copy": { proto: { text: "⧉ Copy", within: MCP_HOST }, compare: ["type", "color", "edge", "space"] },
  "settings.mcp.tools.count": { proto: inMcp("· 4 of 5 on", 1), compare: ["type", "color"] },
  // The Read-only preset beside the label (R14, ADR-0039 §7): live while a tool that writes is on.
  "settings.mcp.tools.readonly": { proto: inMcp("◇ Read-only"), compare: ["type", "color", "edge", "space"] },
};
// …after Read-only: the tools that write are off, the count says so, the preset is inert.
const settingsMcpReadonly = {
  "settings.mcp.tools.label": { proto: inMcp("ALLOWED ACTIONS"), compare: ["type", "color"] },
  "settings.mcp.tools.count": { proto: inMcp("· 2 of 5 on", 1), compare: ["type", "color"] },
  "settings.mcp.tools.readonly": { proto: inMcp("◇ Read-only"), compare: ["type", "color", "edge", "space"] },
};
// …with a second destination added (ADR-0032: a list): each has Remove; + Add destination under them.
const settingsMcpTwo = {
  "settings.mcp.dest.remove": { proto: { text: "Remove", within: SETTINGS }, compare: ["type", "color", "edge", "space"] },
  "settings.mcp.dest.second": { proto: { css: MCP_DEST, child: 0 }, compare: ["fill", "edge", "space"] },
  "settings.mcp.dest.add": { proto: inMcp("+ Add destination"), compare: ["type", "color", "edge", "space"] },
};

// MODEL CONTEXT PROTOCOL's lower half (drawn 2026-11-23), scrolled to the top of the screen: AGENT
// VOCABULARY (`mcp_vocabulary_policy`, ENGINE-API §8.5) and FILE BYTES TO AGENTS (ADR-0032 — the
// master switch, the destination you name and mark local or remote, a consent per modality). No
// positions: the states scroll, and the cards above are other designs. Three states: the sample
// profile's carried-over consent under review (the focus ring on the destination's name is a
// shadow, which the ruler does not read), the destination marked remote, and the master off.
const mcpVocab = {
  "settings.mcp.vocab.label": { proto: inMcp("AGENT VOCABULARY"), compare: ["type", "color"] },
  // Agent producer (R9; ENGINE-API §8.3): what an agent's tags are credited to — none in a new
  // install, so the field shows its placeholder and the line says what follows.
  "settings.mcp.producer": { proto: inMcp("Agent producer", 2), compare: ["fill", "edge", "space"] },
  "settings.mcp.producer.title": { proto: inMcp("Agent producer"), compare: ["type", "color"] },
  "settings.mcp.producer.field": { proto: { placeholder: "a name — e.g. codex@this-pc" }, compare: ["type", "color", "fill", "edge", "space"] },
  "settings.mcp.producer.save": { proto: inMcp("Save"), compare: ["type", "color", "edge", "space"] },
  "settings.mcp.producer.line": { proto: inMcp("What an agent's tags are credited to, as ai:<name>. Until it is set, agents cannot write or review tags."), compare: ["type", "color"] },
  "settings.mcp.vocab": { proto: inMcp("Tags an agent may write", 2), compare: ["fill", "edge", "space"] },
  "settings.mcp.vocab.title": { proto: inMcp("Tags an agent may write"), compare: ["type", "color"] },
  "settings.mcp.vocab.on": { proto: inMcp("Extend with approval", 1), compare: ["type", "color", "fill", "space"] },
  "settings.mcp.vocab.off": { proto: inMcp("Controlled", 1), compare: ["type", "color", "fill", "space"] },
  "settings.mcp.vocab.line": { proto: inMcp("An agent tags with your traits that apply to the asset; a new trait or category is a proposal you approve first. The default."), compare: ["type", "color"] },
  "settings.mcp.bytes.label": { proto: inMcp("FILE BYTES TO AGENTS"), compare: ["type", "color"] },
  "settings.mcp.bytes.master": { proto: inMcp("Send file bytes to agents", 2), compare: ["fill", "edge", "space"] },
  "settings.mcp.dest": { proto: inMcp("Destination", 2), compare: ["fill", "edge", "space"] },
  "settings.mcp.dest.field": { proto: { placeholder: "where the agent runs — e.g. Codex on this PC" }, compare: ["type", "color", "fill", "edge", "space"] },
  "settings.mcp.dest.line": { proto: inMcp("A label you set: Lodestash cannot see where a client runs, so this is not a security boundary. Marked remote, it is never sent audio."), compare: ["type", "color"] },
  "settings.mcp.consent": { proto: inMcp("Images & 3D previews", 3), compare: ["fill", "edge", "space"] },
  "settings.mcp.consent.key": { proto: inMcp("visual_bytes"), compare: ["type", "color"] },
};
const settingsMcpReview = {
  ...mcpVocab,
  "settings.mcp.carried": { proto: inMcp("Review →", 1), compare: ["fill", "edge", "space"] },
  "settings.mcp.carried.action": { proto: inMcp("Review →"), compare: ["type", "color"] },
  "settings.mcp.dest.where.on": { proto: inMcp("◉ Local", 1), compare: ["type", "color", "fill", "space"] },
  "settings.mcp.consent.switch": { proto: { ...inMcp("Images & 3D previews", 3), child: 1 }, compare: ["box", "fill"] },
  "settings.mcp.bytes.summary": { proto: inMcp("An unnamed local host may receive images and audio."), compare: ["type", "color"] },
};
const settingsMcpRemote = {
  ...mcpVocab,
  // A destination with no token of its own (R14, ADR-0043): its host uses the server's.
  "settings.mcp.dest.token": { proto: { css: DEST_TOKEN }, compare: ["fill", "edge", "space"] },
  "settings.mcp.dest.token.title": { proto: inToken("Own access token"), compare: ["type", "color"] },
  "settings.mcp.dest.token.none": { proto: inToken("none — uses the server's token"), compare: ["type", "color"] },
  "settings.mcp.dest.token.create": { proto: inToken("+ Own token", 1), compare: ["type", "color", "edge", "space"] },
  "settings.mcp.dest.where.on": { proto: inMcp("☁ Remote", 1), compare: ["type", "color", "fill", "space"] },
  "settings.mcp.consent.switch": { proto: { ...inMcp("Images & 3D previews", 3), child: 1 }, compare: ["box", "fill"] },
  "settings.mcp.consent.locked": { proto: inMcp("⊘ Never sent to a destination you marked remote."), compare: ["type", "color"] },
  "settings.mcp.bytes.summary": { proto: inMcp("An unnamed remote host may receive images."), compare: ["type", "color"] },
};
// …with one (R14, ADR-0043): dots until Show, ⧉ Copy, ↻ Regenerate, Revoke, and what it means.
const settingsMcpToken = {
  "settings.mcp.dest.token": { proto: { css: DEST_TOKEN }, compare: ["fill", "edge", "space"] },
  "settings.mcp.dest.token.title": { proto: inToken("Own access token"), compare: ["type", "color"] },
  "settings.mcp.dest.token.value": { proto: inToken("•".repeat(24)), compare: ["type", "color"] },
  "settings.mcp.dest.token.regenerate": { proto: inToken("↻ Regenerate", 1), compare: ["type", "color", "edge", "space"] },
  "settings.mcp.dest.token.line": { proto: inToken("Only this host holds it, so it gets this destination's consent alone. Revoke it, or remove the destination, and the host is refused."), compare: ["type", "color"] },
};
const settingsMcpNoBytes = {
  ...mcpVocab,
  "settings.mcp.bytes.switch": { proto: { ...inMcp("Send file bytes to agents", 2), child: 1 }, compare: ["box", "fill"] },
  "settings.mcp.bytes.summary": { proto: inMcp("Agents get metadata only — never a preview or a file."), compare: ["type", "color"] },
};

// The Connect wizard (UI-SPEC §17), opened from the switcher's "+ Connect Unity project…". The
// panel is centred in the window, so every position is the dialog's own layout. `wizard` is what
// both steps share. Step 1 measures the first candidate (a Unity project) and the last (not one);
// step 2 has SpaceMiner picked.
const CONNECT = '[data-screen-label="Connect Unity project"]';
const inConnect = (text, up = 0) => ({ text, within: CONNECT, ...(up ? { up } : {}) });
const wizard = (step) => ({
  "connect": { proto: { css: CONNECT, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "connect.scrim": { proto: { css: CONNECT }, compare: ["box", "pos", "fill"] },
  "connect.mark": { proto: { ...inConnect("Connect a Unity project", 1), child: 0 }, compare: ["box", "pos", "fill", "edge"] },
  "connect.title": { proto: inConnect("Connect a Unity project"), compare: ["pos", "type", "color"] },
  "connect.step": { proto: inConnect(step), compare: ["pos", "type", "color"] },
  "connect.close": { proto: inConnect("✕"), compare: ["box", "pos", "color", "fill", "edge"] },
});
const connect = {
  ...wizard("step 1 / 2 · pick folder"),
  "connect.caption": { proto: inConnect("ProjectSettings/ProjectVersion.txt", 1), compare: ["pos", "type", "color"] },
  "connect.caption.file": { proto: inConnect("ProjectSettings/ProjectVersion.txt"), compare: ["type", "color"] },
  "connect.candidate": { proto: inConnect("SpaceMiner", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "connect.candidate.mark": { proto: { ...inConnect("SpaceMiner", 3), child: 0 }, compare: ["type", "color"] },
  "connect.candidate.name": { proto: inConnect("SpaceMiner"), compare: ["pos", "type", "color"] },
  "connect.candidate.path": { proto: inConnect("G:/Projects/SpaceMiner"), compare: ["type", "color"] },
  "connect.candidate.badge": { proto: inConnect("✓ Unity project"), compare: ["pos", "type", "color"] },
  "connect.candidate.meta": { proto: inConnect("Unity 6000.0.32f1 · URP 17"), compare: ["type", "color"] },
  "connect.candidate.off": { proto: inConnect("Blender_Exports", 3), compare: ["pos", "fill", "edge"] },
  "connect.candidate.off.name": { proto: inConnect("Blender_Exports"), compare: ["type", "color"] },
  "connect.candidate.off.badge": { proto: inConnect("✕ not a project"), compare: ["type", "color"] },
  "connect.browse": { proto: inConnect("⌕ Browse elsewhere…"), compare: ["pos", "type", "color"] },
};
const connectConfirm = {
  ...wizard("step 2 / 2 · confirm"),
  "connect.lead": { proto: inConnect("Project detected — confirm where exports land."), compare: ["pos", "type", "color"] },
  "connect.found": { proto: inConnect("SpaceMiner", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "connect.found.mark": { proto: { ...inConnect("SpaceMiner", 3), child: 0 }, compare: ["box", "fill", "edge"] },
  "connect.found.name": { proto: inConnect("SpaceMiner"), compare: ["type", "color"] },
  "connect.found.path": { proto: inConnect("G:/Projects/SpaceMiner"), compare: ["type", "color"] },
  "connect.detail": { proto: inConnect("Editor", 2), compare: ["box", "pos", "space"] },
  "connect.detail.key": { proto: inConnect("Editor"), compare: ["type", "color"] },
  "connect.detail.value": { proto: inConnect("Unity 6000.0.32f1 — ProjectVersion.txt"), compare: ["type", "color"] },
  "connect.dest.heading": { proto: inConnect("DESTINATION FOLDER"), compare: ["pos", "type", "color"] },
  "connect.dest.on": { proto: inConnect("Assets/Imported", 1), compare: ["pos", ...control] },
  "connect.dest": { proto: inConnect("Assets/ThirdParty", 1), compare: control },
  "connect.dest.prefix": { proto: { css: `${CONNECT} input`, up: 1, child: 0 }, compare: ["pos", "type", "color"] },
  "connect.dest.field": { proto: { css: `${CONNECT} input` }, compare: ["pos", ...control] },
  "connect.back": { proto: inConnect("← Back"), compare: ["pos", ...control] },
  "connect.go": { proto: inConnect("Connect project →"), compare: ["pos", ...control] },
};

// First-run onboarding (UI-SPEC §1), the prototype's start screen: step 1 over the dimmed
// Library. The panel is centred, so its height and every position in it follow its contents;
// what is measured is what makes it recognisable — the frame, the type, the row and the buttons.
// The source row is the first (the Unity cache); its tag is the first `folder` pill. A bound text
// ({{ s.name }}) is a span of its own, so the row is three hops up from its name.
const ONBOARDING = '[data-screen-label="First-run onboarding"]';
const inOnboarding = (text, up = 0) => ({ text, within: ONBOARDING, ...(up ? { up } : {}) });
const onboarding = {
  "onboarding.scrim": { proto: { css: ONBOARDING }, compare: ["box", "pos", "fill"] },
  "onboarding": { proto: { css: ONBOARDING, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "onboarding.mark": { proto: { ...inOnboarding("LODESTASH", 1), child: 0 }, compare: ["box", "fill", "edge"] },
  "onboarding.wordmark": { proto: inOnboarding("LODESTASH"), compare: ["type", "color"] },
  "onboarding.title": { proto: inOnboarding("Point it at your hoard."), compare: ["type", "color"] },
  "onboarding.lead": { proto: inOnboarding("Lodestash indexes everything you own — packs, folders, loose files — so you can find the one asset you need. Nothing leaves this machine."), compare: ["type", "color"] },
  "onboarding.source": { proto: inOnboarding("Unity Asset Store cache", 3), compare: ["box", "fill", "edge", "space"] },
  "onboarding.source.name": { proto: inOnboarding("Unity Asset Store cache"), compare: ["type", "color"] },
  "onboarding.source.path": { proto: inOnboarding("C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x"), compare: ["type", "color"] },
  "onboarding.source.count": { proto: inOnboarding("3 packs"), compare: ["type", "color"] },
  "onboarding.source.tag": { proto: inOnboarding("folder", 1), compare: ["type", "color", "edge", "space"] },
  "onboarding.open": { proto: inOnboarding("Open library →"), compare: ["box", "type", "color", "fill", "edge", "space"] },
  "onboarding.scan": { proto: inOnboarding("⌕ Scan 2 new sources", 1), compare: ["type", "color", "edge", "space"] },
  "onboarding.add": { proto: inOnboarding("+ Add another folder…"), compare: ["box", "type", "color", "edge", "space"] },
  "onboarding.caption": { proto: inOnboarding("Unity cache auto-detected"), compare: ["type", "color"] },
  "onboarding.skip": { proto: inOnboarding("Skip setup — add folders later in Settings"), compare: ["type", "color"] },
};

// Step 1 as built (drawn 2026-11-25), with the path field open: what the panel holds beyond the
// rows and actions `onboarding` measures — a chosen folder's row and its ✕, the typed path, the
// appraisal switch and its two lines, + Connect a Unity project…, Skip setup. In a state of its
// own, so `onboarding` keeps the anchors both gates already measure.
const panelChild = (n, extra = {}) => ({ css: `${ONBOARDING} > div > div:nth-child(${n})`, ...extra });
const onboardingFrame = { "onboarding": onboarding["onboarding"] };
const onboardingTyped = {
  ...onboardingFrame,
  "onboarding.source.pending": { proto: inOnboarding("AssetLibrary", 3), compare: ["box", "fill", "edge", "space"] },
  "onboarding.source.pending.count": { proto: inOnboarding("not scanned yet"), compare: ["type", "color"] },
  "onboarding.source.remove": { proto: { css: `${ONBOARDING} [title="Do not add this folder"]` }, compare: ["box", "type", "color", "space"] },
  "onboarding.typed.note": { proto: inOnboarding("The folder dialog is not available here — type the folder's path."), compare: ["type", "color"] },
  "onboarding.typed.field": { proto: { css: `${ONBOARDING} input` }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "onboarding.typed.add": { proto: inOnboarding("Add folder"), compare: ["box", "type", "color", "edge", "space"] },
  "onboarding.extras": { proto: inOnboarding("Appraise new assets on this machine", 2), compare: ["box", "space"] },
  "onboarding.appraise": { proto: inOnboarding("Appraise new assets on this machine"), compare: ["type", "color"] },
  "onboarding.appraise.switch": { proto: { css: `${ONBOARDING} [title="Appraise new assets on this machine"]` }, compare: ["box", "fill", "edge"] },
  "onboarding.appraise.models": { proto: inOnboarding("The local models are installed — search by meaning runs on this machine."), compare: ["type", "color"] },
  "onboarding.appraise.cloud": { proto: inOnboarding("Cloud tagging is off — nothing leaves this machine unless you turn it on in Settings, per kind of file."), compare: ["type", "color"] },
  "onboarding.connect": { proto: inOnboarding("+ Connect a Unity project…"), compare: ["box", "type", "color", "edge", "space"] },
  "onboarding.connect.note": { proto: inOnboarding("Optional — where imports land. You can connect one later from the project chip."), compare: ["type", "color"] },
  "onboarding.skip": onboarding["onboarding.skip"],
};
// Step 2 (UI-SPEC §1): the title, the lead, the bar over the sources finished, a mono line per
// source; then the summary line, the callout and its two actions.
const SCAN_LEAD = "Only new and changed files are scanned — the existing index is untouched. Non-content junk (scripts, DLLs, editor tools) is hidden automatically.";
const onboardingStep2 = (title) => ({
  ...onboardingFrame,
  "onboarding.title": { proto: inOnboarding(title, 1), compare: ["type", "color"] },
  "onboarding.lead": { proto: inOnboarding(SCAN_LEAD), compare: ["type", "color"] },
  "onboarding.bar": { proto: panelChild(4), compare: ["box", "fill", "edge"] },
  "onboarding.bar.fill": { proto: panelChild(4, { child: 0 }), compare: ["box", "fill"] },
  "onboarding.log": { proto: panelChild(5), compare: ["type", "color", "space"] },
});
const onboardingScan = {
  ...onboardingStep2("Scanning your libraries…"),
  "onboarding.log.done": { proto: inOnboarding("✓ Scan Unity Asset Store cache — 11 assets indexed"), compare: ["type", "color"] },
  "onboarding.log.running": { proto: inOnboarding("⟡ Scan AssetLibrary…"), compare: ["type", "color"] },
};
const CALLOUT_ON = "✦ Appraisal has started. All 19 assets begin Unidentified. They are being appraised in the background, whatever you are looking at first — search gets better as it goes, and you do not have to wait here.";
const CALLOUT_OFF = "All 19 assets begin Unidentified. Appraisal on this machine is off — Identify appraises them when you ask.";
const onboardingEnded = (callout) => ({
  ...onboardingStep2("Scan complete."),
  "onboarding.log.summary": { proto: inOnboarding("✓ index up to date — 19 content assets across 2 libraries"), compare: ["type", "color"] },
  "onboarding.callout": { proto: inOnboarding(callout, 2), compare: ["box", "fill", "edge", "space"] },
  "onboarding.callout.gem": { proto: { ...inOnboarding(callout, 2), child: 0 }, compare: ["box", "edge"] },
  "onboarding.callout.text": { proto: inOnboarding(callout, 1), compare: ["type", "color"] },
  "onboarding.open": onboarding["onboarding.open"],
  "onboarding.watch": { proto: inOnboarding("Watch progress"), compare: ["box", "type", "color", "edge", "space"] },
});
const onboardingDone = onboardingEnded(CALLOUT_ON);
const onboardingDoneOff = onboardingEnded(CALLOUT_OFF);

// ---- wave B (drawn 2026-11-23, plan 2026-11-23-v2-designs-1): surfaces the app built first ----
// Interpolated text is a <span> of its own, so a control is one hop above its text.

// The command palette (UI-SPEC §0.6), centred under the top bar over a dimmed window.
const PALETTE = '[data-screen-label="Command palette"]';
const inPalette = (text, up = 0) => ({ text, within: PALETTE, ...(up ? { up } : {}) });
const paletteFrame = {
  "palette.scrim": { proto: { css: PALETTE }, compare: ["box", "pos", "fill"] },
  "palette": { proto: { css: PALETTE, child: 0 }, compare: ["box", "pos", "fill", "edge"] },
  "palette.field": { proto: { placeholder: "Search assets, tags and commands…" }, compare: ["pos", "type", "color"] },
  "palette.esc": { proto: inPalette("esc"), compare: ["type", "color", "edge", "space"] },
  "palette.hint": { proto: inPalette("↑ ↓ move · Enter runs · Esc closes"), compare: ["type", "color"] },
};
const palette = {
  ...paletteFrame,
  "palette.group": { proto: inPalette("GO TO"), compare: ["pos", "type", "color"] },
  "palette.row.on": { proto: inPalette("Library", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "palette.row": { proto: inPalette("Favorites", 2), compare: ["box", "pos", "fill", "space"] },
  "palette.row.label": { proto: inPalette("Favorites"), compare: ["type", "color"] },
  "palette.key": { proto: inPalette("Ctrl Z", 1), compare: ["type", "color", "edge", "space"] },
  "palette.status": { proto: inPalette("Type to search assets, tags and commands"), compare: ["type", "color"] },
};
const paletteQuery = {
  ...paletteFrame,
  "palette.group": { proto: inPalette("ASSETS"), compare: ["pos", "type", "color"] },
  "palette.row.on": { proto: inPalette("Rock_Mossy_03", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "palette.row.hint": { proto: inPalette("model · Forest Pack"), compare: ["type", "color"] },
  "palette.tag": { proto: inPalette("subject:rock"), compare: ["type", "color"] },
};
const paletteRefused = {
  ...paletteFrame,
  "palette.row.off": { proto: inPalette("Stage the selection"), compare: ["type", "color"] },
  "palette.status.refused": { proto: { ...inPalette("Nothing is picked — pick cards first (their box, or Shift-click)"), nth: 1 }, compare: ["type", "color"] },
};
const paletteNone = {
  ...paletteFrame,
  "palette.none": { proto: inPalette("Nothing matches — try an asset's name, a tag or a screen."), compare: ["type", "color"] },
};

// Drag-in (UI-SPEC §0.6): the overlay, and the question after a drop.
const DROP = '[data-screen-label="Drop overlay"]';
const ASK = '[data-screen-label="Add to your library"]';
const inAsk = (text, up = 0) => ({ text, within: ASK, ...(up ? { up } : {}) });
const dropOver = {
  "drop.overlay": { proto: { css: DROP }, compare: ["box", "pos", "fill", "edge"] },
  "drop.panel": { proto: { css: DROP, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "drop.title": { proto: { text: "Drop folders to add them to your library", within: DROP }, compare: ["type", "color"] },
};
const dropAsk = {
  "drop.dialog": { proto: { css: ASK, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "drop.title": { proto: inAsk("Add to your library?"), compare: ["pos", "type", "color"] },
  "drop.item.add": { proto: inAsk("D:/Downloads/KenneyNature", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "drop.item.path": { proto: inAsk("D:/Downloads/KenneyNature"), compare: ["type", "color"] },
  "drop.item.verdict": { proto: inAsk("A new library — indexed where it is"), compare: ["type", "color"] },
  "drop.item": { proto: inAsk("D:/Downloads/rock_diffuse.png", 3), compare: ["fill", "edge"] },
  "drop.cancel": { proto: inAsk("Cancel"), compare: ["pos", ...control] },
  "drop.add": { proto: inAsk("Add 1 folder", 1), compare: ["pos", ...control] },
};

// Edit tags… (UI-SPEC §2 item 4a) and Add to collection… (item 4b): the same md dialog.
const TAGS = '[data-screen-label="Edit tags"]';
const inTags = (text, up = 0) => ({ text, within: TAGS, ...(up ? { up } : {}) });
const tagsFrame = {
  "tags.dialog": { proto: { css: TAGS, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "tags.title": { proto: inTags("Edit tags"), compare: ["pos", "type", "color"] },
  "tags.field": { proto: { placeholder: "a name, or namespace:value" }, compare: ["type", "color", "fill", "edge", "space"] },
  "tags.add": { proto: inTags("Add"), compare: control },
  "tags.done": { proto: inTags("Done"), compare: control },
};
const tags = {
  ...tagsFrame,
  "tags.row": { proto: inTags("subject:animal", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "tags.chip.mine": { proto: inTags("subject:animal", 1), compare: ["type", "color", "fill", "edge", "space"] },
  "tags.chip.ai": { proto: inTags("style:lowpoly", 1), compare: ["type", "color", "fill", "edge", "space"] },
  "tags.who": { proto: inTags("yours"), compare: ["type", "color"] },
  "tags.keep": { proto: inTags("✓ keep"), compare: control },
  "tags.heading": { proto: inTags("SUGGESTIONS"), compare: ["type", "color"] },
  "tags.offer": { proto: inTags("+ usage:hero-prop", 1), compare: ["type", "color", "edge", "space"] },
};
const tagsSet = {
  ...tagsFrame,
  "tags.who": { proto: inTags("on 1 of 3"), compare: ["type", "color"] },
  "tags.all": { proto: inTags("+ all"), compare: control },
};
const tagsRefused = {
  ...tagsFrame,
  "tags.refusal": { proto: inTags("»colour« is not a namespace you can write in — subject, style, material, color, mood, usage, audio, free."), compare: ["type", "color"] },
};
const COLLECT = '[data-screen-label="Add to collection"]';
const inCollect = (text, up = 0) => ({ text, within: COLLECT, ...(up ? { up } : {}) });
const collectFrame = {
  "collect.dialog": { proto: { css: COLLECT, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "collect.title": { proto: inCollect("Add to collection"), compare: ["pos", "type", "color"] },
  "collect.chip": { proto: inCollect("+ Dungeon tileset picks", 1), compare: control },
  "collect.heading": { proto: inCollect("NEW COLLECTION"), compare: ["type", "color"] },
  "collect.field": { proto: { placeholder: "new collection name…" }, compare: ["type", "color", "fill", "edge", "space"] },
  "collect.create": { proto: inCollect("+ Create & add"), compare: control },
};
const collect = { ...collectFrame };
const collectRefused = {
  ...collectFrame,
  "collect.refusal": { proto: inCollect("A collection named »Forest ambience« exists — press it above to add to it."), compare: ["type", "color"] },
};

// Find similar (UI-SPEC §2 item 8): the Library's own head in place of its toolbar.
const SIMILAR = '[data-screen-label="Find similar"]';
const inSimilar = (text, up = 0) => ({ text, within: SIMILAR, ...(up ? { up } : {}) });
const similarFrame = {
  "similar.head": { proto: { css: SIMILAR }, compare: ["box", "pos", "edge", "space"] },
  "similar.title": { proto: inSimilar("Similar to"), compare: ["pos", "type", "color"] },
  "similar.line": { proto: inSimilar("Nearest first, by how the asset looks or sounds — its own embedding, compared with every other asset's."), compare: ["type", "color"] },
  "similar.unit": { proto: inSimilar("SIMILAR"), compare: ["type", "color"] },
  "similar.back": { proto: inSimilar("← Library"), compare: ["pos", ...control] },
};
const similar = {
  ...similarFrame,
  "similar.count": { proto: inSimilar("9"), compare: ["type", "color"] },
  "library.grid": { proto: { text: "Cart_Wooden", within: LIBRARY, up: 5 }, compare: ["pos", "space"] },
  "card.match": { proto: { text: "✦", within: LIBRARY }, compare: ["type", "color", "fill", "edge", "space"] },
};
// The ranking in the ☰ list (designs 7 §3): a row's match chip, before its status — the first
// row's, Cart_Wooden's. The row itself still sits where the list draws it.
const similarList = {
  ...similarFrame,
  "row": { proto: inLibrary("Cart_Wooden", 2), compare: ["box", "pos", "fill", "space"] },
  "row.match": { proto: { text: "✦", within: LIBRARY }, compare: ["type", "color", "fill", "edge", "space"] },
};
const similarUnencoded = {
  ...similarFrame,
  "similar.empty.title": { proto: { text: "Not encoded yet", within: LIBRARY }, compare: ["type", "color"] },
  "similar.empty.action": { proto: { text: "✦ Identify now", within: LIBRARY, up: 1 }, compare: control },
};

// An unreachable file (DESIGN-GUIDELINES "Unreachable file", UI-SPEC §11.1): ui_frame_gold.
const UNREACHABLE = '[data-screen-label="Unreachable file"]';
const inUnreachable = (text, up = 0) => ({ text, within: UNREACHABLE, ...(up ? { up } : {}) });
const libraryMissing = {
  "card.missing": { proto: { text: "file unavailable", within: LIBRARY, up: 1 }, compare: ["box", "fill"] },
  "card.missing.mark": { proto: { text: "file unavailable", within: LIBRARY, up: 1, child: 0 }, compare: ["type", "color"] },
  "card.missing.label": { proto: { text: "file unavailable", within: LIBRARY }, compare: ["type", "color"] },
  // The library facet is a chip in the active-filter bar (designs 3 §5).
  ...afBar,
  "filterbar.chip.lib": afChip("Humble"),
  "filterbar.prefix": { proto: { text: "lib", within: AF, up: 1 }, compare: ["type", "color"] },
};
// A library whose folder cannot be reached (KANBAN R8; UI-SPEC §11.1, §0.2): the band across the
// Library's top — its mark, the line, the declared path, Relink… and ✕ — over the Unidentified
// nudge, which starts lower; the sidebar's row, dimmed, with its red ✕; a card's plate.
const UNAVAILABLE = '[data-screen-label="Unavailable library"]';
const GONE_ROW = '[title^="Humble is unavailable"]';
const libraryUnavailable = {
  "library.unavailable": { proto: { css: UNAVAILABLE }, compare: ["box", "pos", "fill", "space"] },
  "library.unavailable.mark": { proto: { css: UNAVAILABLE, child: 0 }, compare: ["type", "color"] },
  "library.unavailable.line": { proto: { css: UNAVAILABLE, child: 1 }, compare: ["type", "color"] },
  "library.unavailable.path": { proto: { text: "D:/Downloads/HumbleBundle", within: UNAVAILABLE }, compare: ["type", "color"] },
  "library.unavailable.relink": { proto: { text: "Relink…", within: UNAVAILABLE }, compare: ["pos", "type", "color"] },
  "library.unavailable.dismiss": { proto: { css: UNAVAILABLE, child: 3 }, compare: ["pos", "color"] },
  "library.banner": { proto: { text: "Open Identify mode →", up: 1 }, compare: ["box", "pos", "fill", "space"] },
  "sidebar.library.unavailable": { proto: { css: GONE_ROW }, compare: ["box", "type", "color", "space"] },
  "sidebar.library.unavailable.mark": { proto: { css: `${GONE_ROW} [data-lib-gone]` }, compare: ["type", "color"] },
  "card.missing": { proto: { text: "file unavailable", within: LIBRARY, up: 1 }, compare: ["box", "fill"] },
};
const quicklookUnreachable = {
  "quicklook.unreachable": { proto: { css: UNREACHABLE }, compare: ["box", "pos", "fill", "space"] },
  "quicklook.unreachable.panel": { proto: { css: UNREACHABLE, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "quicklook.unreachable.title": { proto: inUnreachable("This file isn't reachable"), compare: ["type", "color"] },
  "quicklook.unreachable.path": { proto: inUnreachable("D:/Downloads/HumbleBundle/FantasyUIKit/Frames/ui_frame_gold.png"), compare: ["type", "color"] },
  "quicklook.locate": { proto: inUnreachable("⌕ Locate…"), compare: control },
  "quicklook.relink": { proto: inUnreachable("Relink library…"), compare: control },
};
// A pack's archive gone (designs 10 §3): rock_pickup_01 of RPG SFX, never extracted — the same panel
// with the archive in the well under ARCHIVE, and Retarget… alone across it.
const quicklookArchive = {
  "quicklook.unreachable": quicklookUnreachable["quicklook.unreachable"],
  "quicklook.unreachable.panel": quicklookUnreachable["quicklook.unreachable.panel"],
  "quicklook.unreachable.title": quicklookUnreachable["quicklook.unreachable.title"],
  "quicklook.unreachable.label": { proto: inUnreachable("ARCHIVE"), compare: ["type", "color"] },
  "quicklook.unreachable.path": { proto: inUnreachable("C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x/RPG SFX.unitypackage"), compare: ["type", "color"] },
  "quicklook.retarget": { proto: inUnreachable("Retarget…"), compare: ["pos", ...control] },
  "quicklook.unreachable.note": { proto: inUnreachable("Retarget… points the pack at where its .unitypackage is now; its assets and tags stay as they are."), compare: ["type", "color"] },
};

// The Folders view (UI-SPEC §2 "Folders view"): the 244 px tree beside the body, the breadcrumb
// and the folder tiles over the folder's own cards. The view toggle's three stops are measured
// with it (`library.view`).
const FOLDER_TREE = '[data-screen-label="Folder tree"]';
const BREADCRUMB = '[data-screen-label="Breadcrumb"]';
const inTree = (text, up = 0) => ({ text, within: FOLDER_TREE, ...(up ? { up } : {}) });
const foldersFrame = {
  "library.view": library["library.view"],
  "folders.tree": { proto: { css: FOLDER_TREE }, compare: ["box", "pos", "edge", "space"] },
  "folders.tree.heading": { proto: inTree("FOLDERS"), compare: ["pos", "type", "color"] },
  "folders.node": { proto: inTree("Synty", 2), compare: ["box", "pos", "fill", "space"] },
  "folders.node.count": { proto: inTree("3"), compare: ["type", "color"] },
  "folders.crumb": { proto: { text: "All libraries", within: BREADCRUMB }, compare: ["pos", "type", "color"] },
};
const libraryFolders = {
  ...foldersFrame,
  "folders.node.on": { proto: inTree("Asset Store", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "folders.crumb.here": { proto: { text: "Asset Store", within: BREADCRUMB }, compare: ["type", "color"] },
  "folders.tile": { proto: { text: "Nature Textures", within: LIBRARY, nth: 1, up: 3 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "folders.tile.name": { proto: { text: "Nature Textures", within: LIBRARY, nth: 1 }, compare: ["type", "color"] },
  "folders.tile.meta": { proto: { text: "3 assets", within: LIBRARY }, compare: ["type", "color"] },
};
const libraryFoldersPack = {
  ...foldersFrame,
  "folders.node.on": { proto: inTree("RPG SFX", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "folders.crumb.here": { proto: { text: "RPG SFX", within: BREADCRUMB }, compare: ["type", "color"] },
  "library.grid": { proto: { text: "rock_pickup_01", within: LIBRARY, up: 5 }, compare: ["pos", "space"] },
};

/** The shell's anchors (top bar and sidebar) — present in every state; the gate's shell specimen. */
// ---- drawn 2026-11-25 (plan 2026-11-25-v2-designs-2) ----

// The pack browser (UI-SPEC §4): the pack's head and the bar under it, the 290 px rail of the
// archive's folders, the page of entries (tick, type diamond, name, `✓ extracted`, size, third
// column), and — once an entry is shown — the 300 px pane: its stage, its lines, Extract this file,
// ⇢ Add to project and the note of what that brings. The pager is under 500 rows: its look only.
const PACK = '[data-screen-label="Pack browser"]';
const PACK_FOLDERS = '[data-screen-label="Pack folders"]';
const PACK_ENTRIES = '[data-screen-label="Pack entries"]';
const PACK_ENTRY = '[data-screen-label="Pack entry"]';
const inPack = (text, up = 0) => ({ text, within: PACK, ...(up ? { up } : {}) });
const inPackFolders = (text, up = 0) => ({ text, within: PACK_FOLDERS, ...(up ? { up } : {}) });
const inPackEntries = (text, up = 0) => ({ text, within: PACK_ENTRIES, ...(up ? { up } : {}) });
const inPackEntry = (text, up = 0) => ({ text, within: PACK_ENTRY, ...(up ? { up } : {}) });
const packFrame = (bar, extract, folderOn) => ({
  "pack.head": { proto: { css: PACK }, compare: ["box", "pos", "space"] },
  "pack.back": { proto: inPack("← Libraries"), compare: ["pos", ...control] },
  "pack.mark": { proto: { css: `${PACK} > div:nth-child(2)` }, compare: ["box", "pos", "fill", "edge"] },
  "pack.name": { proto: inPack("POLYGON - City Pack"), compare: ["type", "color"] },
  "pack.kind": { proto: inPack("3D Models", 1), compare: ["type", "color", "edge", "space"] },
  "pack.path": { proto: inPack("Asset Store-5.x/Synty Studios/POLYGON City Pack.unitypackage"), compare: ["type", "color"] },
  "pack.stats": { proto: inPack("1240 assets · 412.0 MB · indexed in place"), compare: ["type", "color"] },
  "pack.sync": { proto: inPack("↻ Sync"), compare: ["pos", ...control] },
  "pack.library": { proto: inPack("Browse in Library →"), compare: ["pos", ...control] },
  "pack.bar": { proto: { text: bar, up: 2 }, compare: ["box", "pos", "space"] },
  "pack.bar.line": { proto: { text: bar }, compare: ["type", "color"] },
  "pack.extract": { proto: { text: extract, up: 1 }, compare: ["pos", ...control] },
  "pack.folders": { proto: { css: PACK_FOLDERS }, compare: ["box", "pos", "fill", "space"] },
  "pack.folders.heading": { proto: inPackFolders("FOLDERS"), compare: ["type", "color"] },
  "pack.folder.on": { proto: inPackFolders(folderOn, 2), compare: ["box", "pos", "type", "color", "fill", "space"] },
  "pack.folder": { proto: inPackFolders("Models", 2), compare: ["box", "pos", "type", "color", "space"] },
  "pack.folder.count": { proto: inPackFolders("612"), compare: ["type", "color"] },
  "pack.entries": { proto: { css: PACK_ENTRIES }, compare: ["box", "pos", "space"] },
});
const packRow = (folder, name, size) => ({
  "pack.group": { proto: inPackEntries(folder, 1), compare: ["pos", "type", "color", "space"] },
  "pack.entry": { proto: inPackEntries(name, 2), compare: ["box", "pos", "space"] },
  "pack.entry.tick": { proto: { ...inPackEntries(name, 2), child: 0 }, compare: ["box", "pos", "fill", "edge"] },
  "pack.entry.type": { proto: { ...inPackEntries(name, 2), child: 1 }, compare: ["box", "fill", "edge"] },
  "pack.entry.name": { proto: inPackEntries(name), compare: ["type", "color"] },
  "pack.entry.size": { proto: inPackEntries(size, 1), compare: ["box", "type", "color"] },
});
const packPane = (name, folder, line) => ({
  "pack.pane": { proto: { css: PACK_ENTRY }, compare: ["box", "pos", "space"] },
  "pack.pane.stage": { proto: { css: `${PACK_ENTRY} > div` }, compare: ["box", "pos", "fill", "edge"] },
  "pack.pane.name": { proto: inPackEntry(name, 1), compare: ["pos", "type", "color"] },
  "pack.pane.folder": { proto: inPackEntry(folder), compare: ["type", "color"] },
  "pack.pane.line": { proto: inPackEntry(line), compare: ["type", "color"] },
  "pack.pane.add": { proto: inPackEntry("⇢ Add to project"), compare: ["pos", ...control] },
});
const CITY = "Assets/PolygonCity";
const BAR_PAGE = (n) => `1,318 ENTRIES IN THE ARCHIVE · ${n} OF THE 500 LISTED SURGICALLY EXTRACTED`;
const packPager = {
  "pack.pager.prev": { proto: inPackEntries("← Prev"), compare: control },
  "pack.pager.line": { proto: inPackEntries("1–500 of 1,318"), compare: ["type", "color"] },
  "pack.pager.next": { proto: inPackEntries("Next →"), compare: control },
};
const unityPack = {
  ...packFrame(BAR_PAGE(1), "▶ Extract selected (0)", "All entries"),
  ...packRow(`${CITY}/Audio`, "amb_city_traffic_loop.wav", "1.9 MB"),
  "pack.entry.third": { proto: inPackEntries("0:21", 1), compare: ["box", "type", "color"] },
  "pack.entry.extracted": { proto: inPackEntries("✓ extracted"), compare: ["type", "color"] },
  ...packPager,
};
const unityPackModel = {
  ...packFrame(BAR_PAGE(1), "▶ Extract selected (2)", "All entries"),
  ...packRow(`${CITY}/Audio`, "amb_city_traffic_loop.wav", "1.9 MB"),
  "pack.entry.on": { proto: inPackEntries("SM_Prop_Streetlight.fbx", 2), compare: ["box", "type", "color", "fill"] },
  ...packPane("SM_Prop_Streetlight.fbx", `${CITY}/Models`, "model · 184 KB · in the archive only"),
  "pack.pane.extract": { proto: inPackEntry("▶ Extract this file"), compare: ["pos", ...control] },
  "pack.pane.note": { proto: inPackEntry("3 dependencies", 3), compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "pack.pane.note.count": { proto: inPackEntry("3 dependencies", 1), compare: ["type", "color"] },
  // Orbitable before extraction (designs 11): the live view's caption over the stage.
  "pack.pane.caption": { proto: inPackEntry("drag to orbit · scroll zooms · double-click fits"), compare: ["pos", "type", "color", "fill", "edge", "space"] },
};
const unityPackImage = {
  ...packFrame("1,318 ENTRIES IN THE ARCHIVE · 1 OF THE 95 LISTED SURGICALLY EXTRACTED", "▶ Extract selected (0)", "Textures"),
  ...packRow(`${CITY}/Textures`, "PolygonCity_Texture_01.png", "1.3 MB"),
  "pack.entry.third": { proto: inPackEntries("1024²", 1), compare: ["box", "type", "color"] },
  ...packPane("PolygonCity_Texture_01.png", `${CITY}/Textures`, "texture · 1.3 MB · 1024² · sRGB · extracted"),
  "pack.pane.note": { proto: inPackEntry("Adds this file into — it needs nothing else from the archive.", 1), compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
};
const unityPackSound = {
  ...packPane("amb_city_traffic_loop.wav", `${CITY}/Audio`, "sound · 1.9 MB · 0:21 · in the archive only"),
  "pack.pane.wave.bar": { proto: { css: `${PACK_ENTRY} > div:first-child > div > div` }, compare: ["box", "fill", "edge"] },
  "pack.pane.play": { proto: { css: `${PACK_ENTRY} [title^="Play"]` }, compare: ["box", "pos", "type", "color", "fill", "edge"] },
  "pack.pane.scrub": { proto: { css: `${PACK_ENTRY} input[type=range]` }, compare: ["box", "pos"] },
  "pack.pane.time": { proto: inPackEntry("0:00 / 0:21", 1), compare: ["pos", "type", "color"] },
  "pack.pane.extract": { proto: inPackEntry("▶ Extract this file"), compare: ["pos", ...control] },
};
const OTHER_WHY = "No preview before extraction for this kind of file — extract it to see it.";
const unityPackNoPreview = {
  ...packPane("PolygonCity_Readme.pdf", `${CITY}/Documentation`, "not catalogued · 2.4 MB · in the archive only"),
  "pack.pane.reason": { proto: inPackEntry(OTHER_WHY, 1), compare: ["box", "pos", "type", "color", "space"] },
  "pack.pane.note": { proto: inPackEntry("Adds this file into — it needs nothing else from the archive.", 1), compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
};
// What a prefab or a script says, read from the archive (designs 9): the listing in place of the
// stage — its box, its caption, then a hierarchy's rows (lead, name, components) or a text's
// gutter and lines. The pane's other parts as `packPane` has them, without the stage.
const listingPane = (name, folder, line, head) => {
  const { "pack.pane.stage": _stage, ...pane } = packPane(name, folder, line);
  return {
    ...pane,
    "pack.pane.listing": { proto: { css: `${PACK_ENTRY} > div:first-child` }, compare: ["box", "pos", "fill", "edge", "space"] },
    "pack.pane.listing.head": { proto: inPackEntry(head), compare: ["pos", "type", "color"] },
  };
};
const unityPackPrefab = {
  ...listingPane("SM_Bld_Skyscraper_01.prefab", `${CITY}/Prefabs`, "not catalogued · 820 KB · in the archive only", "HIERARCHY · 12 OBJECTS"),
  "pack.pane.tree.row": { proto: inPackEntry("SM_Bld_Skyscraper_01", 2), compare: ["box", "pos", "type"] },
  "pack.pane.tree.name": { proto: inPackEntry("SM_Bld_Skyscraper_01"), compare: ["type", "color"] },
  "pack.pane.tree.parts": { proto: inPackEntry("MeshFilter · MeshRenderer · MeshCollider"), compare: ["type", "color"] },
  "pack.pane.tree.lead": { proto: inPackEntry("├"), compare: ["type", "color"] },
  "pack.pane.note": { proto: inPackEntry("at least 24 dependencies", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "pack.pane.note.caveat": { proto: inPackEntry("The app stopped reading the archive's references at its bounds — there may be more than it found.", 1), compare: ["pos", "type", "color"] },
};
const unityPackScript = {
  ...listingPane("CameraOrbit.cs", `${CITY}/Scripts`, "not catalogued · 4 KB · in the archive only", "C# · 18 LINES"),
  "pack.pane.code.gutter": { proto: { css: `${PACK_ENTRY} > div:first-child > div:nth-child(2) > div:first-child` }, compare: ["pos", "type", "color"] },
  "pack.pane.code.text": { proto: { css: `${PACK_ENTRY} > div:first-child > div:nth-child(2) > div:nth-child(2)` }, compare: ["pos", "type", "color"] },
};
// An ⇢ Add to project that could not carry the shown prefab: its row's amber mark (designs 8 §4).
const unityPackAdded = {
  "pack.entry.skipped": { proto: inPackEntries("not importable"), compare: ["box", "pos", "type", "color"] },
};
const unityPackSynced = {
  "toast": { proto: { text: "↻ Synced POLYGON - City Pack: 1,318 entries · nothing new", up: 1 }, compare: ["type", "color", "fill", "edge", "space"] },
};

// IDENTIFY PROFILE's local models (as built), the card scrolled to the top: the sub-heading, a
// model's well with its two lines, Remove models… — and with none installed, a row's amber line
// and Download. No positions past the heading: the tiers above are another drawing's.
const MODEL = "SigLIP 2 — visual search + tagging";
const modelsFrame = {
  "models.heading": { proto: inSettings("LOCAL MODELS"), compare: ["type", "color", "space"] },
  "models.row": { proto: inSettings(MODEL, 3), compare: ["box", "fill", "edge", "space"] },
  "models.row.name": { proto: inSettings(MODEL, 1), compare: ["type", "color"] },
};
const settingsModels = {
  ...modelsFrame,
  "models.row.line": { proto: inSettings("installed · about 412 MB", 1), compare: ["type", "color"] },
  "models.remove": { proto: inSettings("Remove models…"), compare: control },
};
const settingsModelsNone = {
  ...modelsFrame,
  "models.row.line": { proto: inSettings("not downloaded · about 412 MB", 1), compare: ["type", "color"] },
  "models.download": { proto: inSettings("Download"), compare: control },
};
// The destructive confirm (DESIGN-GUIDELINES §7): the scrim, the 440 px panel, the title, the
// message, Cancel (which has the focus) and the danger answer.
const CONFIRM = '[data-screen-label="Confirm"]';
const inConfirm = (text, up = 0) => ({ text, within: CONFIRM, ...(up ? { up } : {}) });
const settingsModelsAsk = {
  "confirm.scrim": { proto: { css: CONFIRM }, compare: ["box", "pos", "fill"] },
  "confirm": { proto: { css: CONFIRM, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "confirm.title": { proto: inConfirm("Remove the local models?", 1), compare: ["pos", "type", "color"] },
  "confirm.message": { proto: inConfirm("Their files leave this machine's models folder. Identify cannot tag or search by meaning until they are downloaded again.", 1), compare: ["pos", "type", "color"] },
  "confirm.cancel": { proto: inConfirm("Cancel"), compare: ["pos", ...control] },
  "confirm.yes": { proto: inConfirm("Remove models", 1), compare: ["pos", ...control] },
};
// The Library's empty state and its three new forms (ADR-0029): the mark, the title, the line,
// and the action — arcane for ✦ Ask AI, the neutral outline for Open Settings.
const emptyState = (mark, title, line, action) => ({
  "empty": { proto: inLibrary(title, 2), compare: ["pos", "space"] },
  "empty.mark": { proto: inLibrary(mark, 1), compare: ["pos", "type", "color"] },
  "empty.title": { proto: inLibrary(title, 1), compare: ["pos", "type", "color"] },
  "empty.line": { proto: inLibrary(line, 1), compare: ["pos", "type", "color"] },
  "empty.action": { proto: inLibrary(action, 1), compare: ["pos", ...control] },
});
const NO_MODEL = "No search model is installed. SigLIP finds pictures and models by meaning, CLAP finds sounds — install one in Settings under Identify profile.";
// The query's chip carries a ⌕ too, above the block's: the block's mark is the second.
const libraryNoMatch = {
  ...emptyState("⌕", "Nothing matches", "5 assets are still Unidentified — they can’t be found yet.", "✦ Ask AI for »mossy boulder«"),
  "empty.mark": { proto: { ...inLibrary("⌕", 1), nth: 1 }, compare: ["pos", "type", "color"] },
  ...afBar,
  "filterbar.chip.query": afChip("mossy boulder"),
};
const libraryAiWaiting = emptyState("✦", "Press Enter to ask AI", "AI search reads meaning, not names.", "✦ Ask AI for »pickup sound for rocks«");
const libraryAiNoModel = emptyState("✦", "AI search needs a model", NO_MODEL, "Open Settings");
// An AI result (plan designs 13; ADR-0037): the head's label in place of the count, the first card
// where the grid starts, and its match chip — type, colour, fill, edge and padding, not its box:
// the percentage's digits are the data's. The sort select is there, inert (plan designs 14 §1): its
// box and look are measured; that it is struck and at 35 % is the app's tests' to say.
const libraryAiResults = {
  "library.toolbar.count": { proto: inLibrary('✦ 4 ranked matches for "mossy rock"'), compare: ["type", "color"] },
  "library.sort": { proto: { css: '[data-screen-label="Library"] select' }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "library.grid": { proto: { text: "Rock_Mossy_03", within: LIBRARY, up: 5 }, compare: ["pos", "space"] },
  "card.match": { proto: { text: "✦", within: LIBRARY }, compare: ["type", "color", "fill", "edge", "space"] },
};
// Find similar's two other empty states, under the head `similar` measures.
const similarNoModel = {
  "similar.empty.title": { proto: inLibrary("Find similar needs a model", 1), compare: ["pos", "type", "color"] },
  "similar.empty.line": { proto: inLibrary(NO_MODEL, 1), compare: ["type", "color"] },
  "similar.empty.action": { proto: inLibrary("Open Settings", 1), compare: control },
};
const similarNone = {
  "similar.empty.title": { proto: inLibrary("Nothing close in your hoard", 1), compare: ["pos", "type", "color"] },
  "similar.empty.line": { proto: inLibrary("No other asset sits near ambience_cave_loop in its embedding space.", 1), compare: ["type", "color"] },
};
// The drop with nothing to add: every path refused, and one button.
const dropNone = {
  "drop.dialog": { proto: { css: ASK, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "drop.item": { proto: inAsk("D:/Downloads/KenneyNature", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "drop.item.verdict": { proto: inAsk("Already the library “KenneyNature” — nothing to add", 1), compare: ["type", "color"] },
  "drop.close": { proto: inAsk("Close — nothing to add", 1), compare: ["pos", ...control] },
};

// Settings → a library's missing files (UI-SPEC §11.1): the amber chip on the source's line, the
// panel under it, a file's well with Locate…, the typed path, and the verdict with its answers.
const MISSING = '[data-screen-label="Missing files"]';
const inMissing = (text, up = 0) => ({ text, within: MISSING, ...(up ? { up } : {}) });
const MISSING_NOTE = "Point each at where it is now — the same bytes keep the asset, its tags and its history; a different file is refused. A file moved inside the library is also found by Rescan.";
const missingFrame = {
  "missing.chip": { proto: { css: `${SETTINGS} [title="Files a scan could not find"]` }, compare: ["pos", ...control] },
  "missing.panel": { proto: { css: MISSING }, compare: ["pos", "fill", "space"] },
  "missing.heading": { proto: inMissing("MISSING FILES"), compare: ["pos", "type", "color"] },
  "missing.note": { proto: inMissing(MISSING_NOTE), compare: ["pos", "type", "color"] },
  "missing.file": { proto: inMissing("ui_frame_gold", 3), compare: ["pos", "fill", "edge", "space"] },
  "missing.file.name": { proto: inMissing("ui_frame_gold", 1), compare: ["pos", "type", "color"] },
  "missing.file.path": { proto: inMissing("FantasyUIKit/Frames/ui_frame_gold.png", 1), compare: ["type", "color"] },
  "missing.locate": { proto: inMissing("Locate…"), compare: ["pos", ...control] },
};
const settingsMissing = { ...missingFrame };
const settingsMissingLocate = {
  ...missingFrame,
  "missing.path": { proto: { css: `${MISSING} input` }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "missing.check": { proto: inMissing("Check"), compare: ["pos", ...control] },
  "missing.path.note": { proto: inMissing("The file dialog is not available here — type the path of the file, or of the folder it is in."), compare: ["pos", "type", "color"] },
};
const settingsMissingVerdict = {
  ...missingFrame,
  "missing.verdict": { proto: inMissing("◆ Same bytes as ui_frame_gold was catalogued with — it will point at FantasyUIKit/Frames_v2/ui_frame_gold.png, keeping its tags, favourite, collections and history. Nothing on disk moves.", 1), compare: ["pos", "type", "color"] },
  "missing.relink": { proto: inMissing("Relink ui_frame_gold", 1), compare: ["pos", ...control] },
  "missing.cancel": { proto: inMissing("Cancel", 1), compare: ["pos", ...control] },
};
const settingsMissingRefused = {
  ...missingFrame,
  "missing.verdict": { proto: inMissing("✕ That file's content is not ui_frame_gold's — a different file is a different asset (identity follows content). A rescan lists it as an asset of its own.", 1), compare: ["pos", "type", "color"] },
  "missing.cancel": { proto: inMissing("Close", 1), compare: ["pos", ...control] },
};
// A folder of missing files (designs 12 §2): its well before its first file, with Locate folder…,
// then the verdict on all of them and Relink N files. The panel's frame and the first file are
// `missingFrame`'s, measured again under the folder well.
const missingFolderFrame = {
  ...missingFrame,
  "missing.folder": { proto: { css: `${MISSING} [data-mf-folder]` }, compare: ["pos", "fill", "edge", "space"] },
  "missing.folder.name": { proto: inMissing("Frames/", 1), compare: ["pos", "type", "color"] },
  "missing.folder.line": { proto: inMissing("FantasyUIKit/Frames · 3 missing files", 1), compare: ["type", "color"] },
  "missing.folder.locate": { proto: inMissing("Locate folder…"), compare: ["pos", ...control] },
};
const settingsMissingFolder = { ...missingFolderFrame };
const settingsMissingFolderVerdict = {
  ...missingFolderFrame,
  "missing.folder.verdict": { proto: inMissing("◆ 2 of 3 missing files under FantasyUIKit/Frames are in FantasyUIKit/Frames_v2 with the bytes they were catalogued with — each keeps its tags, favourite, collections and history. 1 would stay missing: a different file. Nothing on disk moves.", 1), compare: ["pos", "type", "color"] },
  "missing.folder.relink": { proto: inMissing("Relink 2 files", 1), compare: ["pos", ...control] },
  "missing.folder.cancel": { proto: inMissing("Cancel", 1), compare: ["pos", ...control] },
};

// The Connect wizard's step 2 with a destination outside Assets/: the field's red edge, the
// reason under it, Connect dimmed. The panel and the rest are `connect+confirm`'s.
const connectRefused = {
  "connect": connectConfirm["connect"],
  "connect.dest.field": { proto: { css: `${CONNECT} [data-wiz-dest]` }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "connect.dest.why": { proto: inConnect("The folder has to stay inside Assets/ — no “..”", 1), compare: ["pos", "type", "color"] },
  "connect.connect": { proto: inConnect("Connect project →"), compare: ["pos", ...control] },
};

// The Folders view's narrow fold: the ▤ Folders toggle at the head of the breadcrumb, and — once
// pressed — the tree over the folder's left edge (raised, with its shadow) and the folder shown.
const TREE_OVER = '[data-screen-label="Folder tree overlay"]';
const foldersNarrow = {
  "folders.crumbs": { proto: { css: BREADCRUMB }, compare: ["box", "pos", "space"] },
  "folders.toggle": { proto: { text: "▤ Folders", within: BREADCRUMB }, compare: ["pos", ...control] },
};
const foldersNarrowOpen = {
  "folders.toggle": { proto: { text: "▤ Folders", within: BREADCRUMB }, compare: ["pos", ...control] },
  "folders.overlay": { proto: { css: TREE_OVER }, compare: ["box", "pos", "fill", "edge", "space"] },
  "folders.overlay.heading": { proto: { text: "FOLDERS", within: TREE_OVER }, compare: ["pos", "type", "color"] },
  "folders.overlay.row.on": { proto: { text: "RPG SFX", within: TREE_OVER, up: 2 }, compare: ["box", "pos", "color", "fill", "space"] },
  "folders.overlay.row": { proto: { text: "Humble", within: TREE_OVER, up: 2 }, compare: ["box", "pos", "color", "fill", "space"] },
};

// The destructive confirm with other words (the panel is `settings+models+ask`'s): its frame,
// title, message and the danger answer.
const confirmWith = (title, message, yes) => ({
  "confirm": settingsModelsAsk["confirm"],
  "confirm.title": { proto: inConfirm(title, 1), compare: ["pos", "type", "color"] },
  "confirm.message": { proto: inConfirm(message, 1), compare: ["pos", "type", "color"] },
  "confirm.cancel": settingsModelsAsk["confirm.cancel"],
  "confirm.yes": { proto: inConfirm(yes, 1), compare: ["pos", ...control] },
});
// Restoring a damaged catalog's backup (ADR-0041): the destructive confirm over the engine screen.
const damagedAsk = confirmWith("Restore the backup from 1 Dec 2026?", "The damaged catalog is moved aside, never deleted, and the backup is copied into its place. Tags, confirmations and collections from after 1 Dec 2026, 09:30 are not in it.", "Restore backup");
const collectionsAsk = confirmWith("Delete »Dungeon tileset picks«?", "The collection goes; the 3 assets in it stay in your library, untouched. This cannot be undone.", "Delete collection");
const traitsAsk = confirmWith("Remove the trait »hero-prop«?", "It leaves your trait library and is no longer taught to the identifier. The tags on assets are kept.", "Remove trait");
// A collection name that is taken: the field's red edge and the reason under it (hung from the
// field's row, so nothing in the head moves).
const collectionsRefused = {
  "collections.name": { proto: { css: `${COLLECTIONS} input` }, compare: ["box", "pos", "color", "fill", "edge", "space"] },
  "collections.name.why": { proto: inCollections("A collection named »Forest ambience« exists — a name is used once.", 1), compare: ["pos", "type", "color"] },
};
// Trash with an asset inside a package: Restore, then the reason where Delete file… would be.
const trashPacked = {
  "trash.row": { proto: { text: "Grass_Ground_D", within: TRASH, up: 2 }, compare: ["box", "pos", "fill"] },
  "trash.restore": { proto: { text: "↩ Restore", within: TRASH }, compare: ["pos", ...control] },
  "trash.nodelete": { proto: { text: "inside a package — no file of its own to delete", within: TRASH }, compare: ["pos", "type", "color"] },
};
// The jobs dock (UI-SPEC §18): the staging tray's primitive without its gold, bottom-left of the
// main pane — the head and its count, the meter over what is running, a job's well (mark, label,
// mono line, its own bar, Stop); ended, the meter and Stop go and `dismiss` comes.
const JOBS = '[data-screen-label="Jobs"]';
const inJobs = (text, up = 0) => ({ text, within: JOBS, ...(up ? { up } : {}) });
const JOB = "Extract 2 entries · POLYGON - City Pack";
const jobsFrame = (count, line) => ({
  "jobs": { proto: { css: JOBS }, compare: ["box", "pos", "fill", "edge", "space"] },
  "jobs.title": { proto: inJobs("Jobs"), compare: ["pos", "type", "color"] },
  "jobs.count": { proto: inJobs(count, 1), compare: ["type", "color"] },
  "jobs.row": { proto: inJobs(JOB, 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "jobs.row.mark": { proto: { ...inJobs(JOB, 3), child: 0 }, compare: ["type", "color"] },
  "jobs.row.label": { proto: inJobs(JOB, 1), compare: ["type", "color"] },
  "jobs.row.line": { proto: inJobs(line, 1), compare: ["type", "color"] },
});
const jobsRunning = {
  ...jobsFrame("1 running", "you · 1 / 2"),
  "jobs.meter": { proto: { css: `${JOBS} > div:nth-child(2)` }, compare: ["box", "pos", "fill", "edge"] },
  "jobs.meter.fill": { proto: { css: `${JOBS} > div:nth-child(2) > div` }, compare: ["box", "fill"] },
  "jobs.row.bar": { proto: { ...inJobs(JOB, 2), child: 2 }, compare: ["box", "fill", "edge"] },
  "jobs.stop": { proto: inJobs("Stop"), compare: ["pos", ...control] },
};
const jobsDone = {
  ...jobsFrame("none running", "2 entries in the workspace — the archive was only read"),
  "jobs.dismiss": { proto: inJobs("dismiss"), compare: ["pos", "type", "color"] },
};
// An agent's request waiting for the person (R9), after Later: its mark and line, Review… where Stop
// would be; nothing runs, so no meter and no dismiss.
const WAITING_JOB = "Write tags on 2 asset(s) as ai:codex@this-pc";
const jobsWaiting = {
  "jobs": { proto: { css: JOBS }, compare: ["box", "pos", "fill", "edge", "space"] },
  "jobs.title": { proto: inJobs("Jobs"), compare: ["pos", "type", "color"] },
  "jobs.count": { proto: inJobs("1 waiting", 1), compare: ["type", "color"] },
  "jobs.row": { proto: inJobs(WAITING_JOB, 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "jobs.row.mark": { proto: { ...inJobs(WAITING_JOB, 3), child: 0 }, compare: ["type", "color"] },
  "jobs.row.label": { proto: inJobs(WAITING_JOB, 1), compare: ["type", "color"] },
  "jobs.row.line": { proto: inJobs("an agent · waiting for your approval", 1), compare: ["type", "color"] },
  "jobs.review": { proto: inJobs("Review…"), compare: ["pos", ...control] },
};

// The agent approval prompt (UI-SPEC §11.6b; drawn 2026-12-01, plan r9-approvals): centred over the
// dimmed window, its hairline the warning colour; the title and the producer beside it, the job's
// summary and what approving touches; per asset a recessed well — its name and mono line, the
// agent's tags kept, added (+, green) and removed (−, red, struck), the caption it writes, the
// other sources it leaves; then Later, Deny and Approve.
const APPROVAL = '[data-screen-label="Agent approval"]';
const inApproval = (text, up = 0) => ({ text, within: APPROVAL, ...(up ? { up } : {}) });
const chipLook = ["box", "type", "color", "edge", "space"];
const approval = {
  "approval.scrim": { proto: { css: APPROVAL }, compare: ["box", "pos", "fill"] },
  "approval": { proto: { css: APPROVAL, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "approval.title": { proto: inApproval("An agent is asking to write tags"), compare: ["pos", "type", "color"] },
  "approval.summary": { proto: inApproval(WAITING_JOB), compare: ["pos", "type", "color"] },
  "approval.note": { proto: inApproval("Written as the agent's, beside the tags already there — yours are never touched. Approving never marks an asset as checked by you."), compare: ["pos", "type", "color"] },
  // Bound text is a span of its own: one more step up than the markup reads.
  "approval.asset": { proto: inApproval("Rock_Mossy_03", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "approval.asset.name": { proto: inApproval("Rock_Mossy_03"), compare: ["pos", "type", "color"] },
  "approval.asset.meta": { proto: inApproval("model_3d · replaces the agent's tags"), compare: ["type", "color"] },
  "approval.chip.keep": { proto: inApproval("subject:rock", 1), compare: chipLook },
  "approval.chip.add": { proto: inApproval("+ subject:boulder", 1), compare: chipLook },
  "approval.chip.remove": { proto: inApproval("− subject:pebble", 1), compare: chipLook },
  "approval.caption": { proto: inApproval("A mossy boulder split down one side.", 2), compare: ["type"] },
  "approval.others": { proto: inApproval("3 tags from other sources stay as they are"), compare: ["type", "color"] },
  "approval.later": { proto: inApproval("Later"), compare: ["type", "color"] },
  "approval.deny": { proto: inApproval("Deny"), compare: ["pos", ...control] },
  "approval.approve": { proto: inApproval("Approve"), compare: ["pos", ...control] },
};
const jobsStopped = {
  ...jobsFrame("none running", "stopped — 1 of 2 extracted; nothing is undone"),
  "jobs.dismiss": { proto: inJobs("dismiss"), compare: ["pos", "type", "color"] },
};

// Traits' Mapping tab (UI-SPEC §9.2): the two-stop tab control at the head's end, the intro, the
// library switcher with its version and Delete…, the two cards (RAW TAGS: a mapped row and an
// unmapped one; CATEGORY TREE: the add row, a category), Apply; with a category chosen, its rules.
const MAPPING = '[data-screen-label="Mapping"]';
const TABS = '[data-screen-label="Traits tabs"]';
const RULES = '[data-screen-label="Mapping rules"]';
const inMapping = (text, up = 0) => ({ text, within: MAPPING, ...(up ? { up } : {}) });
const inRules = (text, up = 0) => ({ text, within: RULES, ...(up ? { up } : {}) });
const mappingFrame = {
  "traits.tabs": { proto: { css: TABS }, compare: ["box", "pos", "fill", "edge", "space"] },
  "traits.tab.on": { proto: { text: "⇢ Mapping", within: TABS }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "traits.tab": { proto: { text: "❖ Traits", within: TABS }, compare: ["type", "color", "fill", "space"] },
  "mapping": { proto: { css: MAPPING }, compare: ["pos", "space"] },
  "mapping.intro": { proto: inMapping("Rules that sort messy tags into your clean categories — swap whole vocabularies without touching a single tag."), compare: ["pos", "type", "color"] },
  "mapping.library": { proto: inMapping("Fantasy RPG", 1), compare: ["pos", ...control] },
  "mapping.library.active": { proto: inMapping("● active"), compare: ["type", "color"] },
  "mapping.version": { proto: inMapping("v7", 1), compare: ["type", "color"] },
  "mapping.delete": { proto: inMapping("Delete…"), compare: ["pos", ...control] },
  "mapping.new": { proto: { css: `${MAPPING} input` }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "mapping.create": { proto: inMapping("+ New taxonomy"), compare: ["pos", ...control] },
  "mapping.raw": { proto: inMapping("RAW TAGS", 1), compare: ["pos", "fill", "edge", "space"] },
  "mapping.raw.heading": { proto: inMapping("RAW TAGS"), compare: ["pos", "type", "color"] },
  "mapping.raw.row": { proto: inMapping("rock", 2), compare: ["box", "pos", "space"] },
  "mapping.raw.name": { proto: inMapping("rock", 1), compare: ["type", "color"] },
  "mapping.raw.count": { proto: { ...inMapping("rock", 2), child: 1 }, compare: ["type", "color"] },
  "mapping.raw.to": { proto: { ...inMapping("rock", 2), child: 3 }, compare: ["type", "color"] },
  "mapping.raw.unmapped": { proto: inMapping("unmapped"), compare: control },
  "mapping.tree": { proto: inMapping("CATEGORY TREE", 1), compare: ["pos", "fill", "edge", "space"] },
  "mapping.tree.add": { proto: inMapping("+ Top level"), compare: ["pos", ...control] },
  "mapping.category": { proto: inMapping("Environment", 2), compare: ["box", "pos", "space"] },
  "mapping.category.child": { proto: inMapping("Foliage", 2), compare: ["box", "pos", "space"] },
  "mapping.category.rules": { proto: inMapping("1 rule", 1), compare: ["type", "color"] },
  "mapping.apply": { proto: inMapping("Apply Fantasy RPG", 1), compare: ["pos", ...control] },
};
const traitsMapping = { ...mappingFrame };
const traitsMappingRules = {
  "mapping.category.on": { proto: inMapping("Rock", 1), compare: ["pos", ...control] },
  "mapping.rules": { proto: { css: RULES }, compare: ["pos", "space"] },
  "mapping.rules.heading": { proto: inRules("RULES"), compare: ["pos", "type", "color"] },
  "mapping.rule": { proto: inRules("free:rock", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "mapping.rule.type": { proto: inRules("exact_tag", 1), compare: control },
  "mapping.rule.pattern": { proto: inRules("free:rock", 1), compare: ["type", "color"] },
  "mapping.rule.priority": { proto: inRules("priority 100", 1), compare: ["type", "color"] },
  "mapping.rule.pattern.field": { proto: { css: `${RULES} [data-map-pattern]` }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "mapping.rule.add": { proto: inRules("+ Add rule"), compare: ["pos", ...control] },
  "mapping.tree.under": { proto: inMapping("+ Under Rock", 1), compare: ["pos", ...control] },
};
// Identify as built: the run's row (its line, ▶ Resume / ⏸ Pause, Stop); the failed-stage line
// with Retry failed; the inspector's APPRAISAL PROBLEMS; the ⚑ popover's APPRAISAL chip, on.
const RUN = '[data-screen-label="Identify run"]';
const FAILED = '[data-screen-label="Identify failed"]';
const PROBLEMS = '[data-screen-label="Appraisal problems"]';
const identifyPaused = {
  "identify.run": { proto: { css: RUN }, compare: ["box", "pos", "space"] },
  "identify.run.line": { proto: { text: "Paused — what is appraised stays appraised; resume when you like.", within: RUN, up: 1 }, compare: ["type", "color"] },
  "identify.run.resume": { proto: { text: "▶ Resume", within: RUN, up: 1 }, compare: ["pos", ...control] },
  "identify.run.stop": { proto: { text: "Stop", within: RUN }, compare: ["pos", ...control] },
  "identify.progress": { proto: inIdentify("1 / 5 appraised", 1), compare: ["pos", "type", "color"] },
};
const FAILED_LINE = "1 asset could not be fully appraised and will not be tried again until the file changes or you retry — Visual search 1";
const identifyFailed = {
  "identify.failed": { proto: { css: FAILED }, compare: ["box", "pos", "fill", "edge", "space"] },
  "identify.failed.line": { proto: { text: FAILED_LINE, within: FAILED, up: 1 }, compare: ["type", "color"] },
  "identify.failed.retry": { proto: { text: "Retry failed", within: FAILED }, compare: ["pos", "type", "color"] },
};
const inspectorFailed = {
  "inspector.problems": { proto: { css: PROBLEMS }, compare: ["box", "pos"] },
  "inspector.problems.heading": { proto: { text: "APPRAISAL PROBLEMS", within: PROBLEMS }, compare: ["pos", "type", "color"] },
  "inspector.problem": { proto: { text: "Visual search", within: PROBLEMS, up: 3 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "inspector.problem.stage": { proto: { text: "Visual search", within: PROBLEMS, up: 1 }, compare: ["type", "color"] },
  "inspector.problem.retry": { proto: { text: "Retry", within: PROBLEMS }, compare: ["pos", "type", "color"] },
  // Its status line ends in ◆ Confirm (KANBAN R8): the gold form, on an Unidentified asset.
  "inspector.confirm": { proto: { text: "◆ Confirm", within: '[data-screen-label="Inspector"]' }, compare: ["pos", "type", "color"] },
};
const filtersFailed = {
  "filters.appraisal": { proto: inLibrary("APPRAISAL"), compare: ["pos", "type", "color"] },
  "filters.failed.on": { proto: inLibrary("! stage failed"), compare: ["pos", ...control] },
  "filterbar.chip.failed": afChip("stage failed"),
};

// Settings' cards as built. No positions down the page: each card is scrolled to and measured for
// its own look — the card, its heading and line, a row's well with its two lines, its controls.
const CLOUD = '[data-screen-label="Cloud tagging"]';
const STORAGE = '[data-screen-label="Storage rows"]';
const REQUESTS = '[data-screen-label="Agent requests"]';
const RUNS = '[data-screen-label="Recent runs"]';
const within = (scope) => (text, up = 0) => ({ text, within: scope, ...(up ? { up } : {}) });
const inCloud = within(CLOUD), inStorage = within(STORAGE), inRequests = within(REQUESTS), inRuns = within(RUNS);
// STORAGE is two cards (UI-SPEC §11.6; drawn and built 2026-11-29, designs 4): PREVIEW CACHE, then
// EXTRACTED PACKS — WORKSPACE, whose rows are the drawn "Storage rows".
const PREVIEW = '[data-screen-label="Preview cache"]';
const WORKSPACE = '[data-screen-label="Extracted packs"]';
const inPreview = within(PREVIEW), inWorkspace = within(WORKSPACE);
const CAP = '[data-screen-label="Preview cache cap"]';
const inCap = within(CAP);
const settingsCloud = {
  "cloud": { proto: { css: CLOUD }, compare: ["fill", "edge", "space"] },
  "cloud.heading": { proto: inCloud("CLOUD TAGGING"), compare: ["type", "color"] },
  "cloud.row": { proto: inCloud("Cloud tagging", 2), compare: ["box", "fill", "edge", "space"] },
  "cloud.row.title": { proto: inCloud("Cloud tagging"), compare: ["type", "color"] },
  "cloud.row.line": { proto: inCloud("Identify may ask the endpoint below for tags."), compare: ["type", "color"] },
  "cloud.switch": { proto: { ...inCloud("Cloud tagging", 2), child: 1 }, compare: ["box", "fill"] },
  "cloud.label": { proto: inCloud("ENDPOINT"), compare: ["type", "color"] },
  "cloud.field": { proto: { css: `${CLOUD} [data-cloud-url]` }, compare: ["box", "type", "color", "fill", "edge", "space"] },
  "cloud.save": { proto: inCloud("Save endpoint"), compare: control },
  "cloud.test": { proto: inCloud("Test"), compare: control },
};
const settingsCloudTested = {
  "cloud.switch": { proto: { ...inCloud("Cloud tagging", 2), child: 1 }, compare: ["box", "fill"] },
  "cloud.answer": { proto: inCloud("Answered from localhost:11434: ready — on this machine, so no permission is needed", 1), compare: ["type", "color"] },
};
// Scrolled to PREVIEW CACHE's heading, so the two heads and where the second card starts are
// measured with positions; the rest is each card's look.
const settingsStorage = {
  "storage.cache": { proto: { css: PREVIEW }, compare: ["fill", "edge", "space"] },
  "storage.cache.heading": { proto: inPreview("PREVIEW CACHE"), compare: ["pos", "type", "color"] },
  "storage.cache.intro": { proto: inPreview("Thumbnails and viewer scratch, all rebuilt from the source asset — so it is capped, and safe to clear."), compare: ["pos", "type", "color"] },
  "storage.row": { proto: inPreview("Preview cache", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "storage.row.title": { proto: inPreview("Preview cache"), compare: ["type", "color"] },
  "storage.row.line": { proto: inPreview("3.0 MB in 19 files — thumbnails and viewer scratch", 1), compare: ["type", "color"] },
  "storage.clear": { proto: inPreview("Clear preview cache"), compare: control },
  "storage.workspace": { proto: { css: WORKSPACE }, compare: ["pos", "fill", "edge", "space"] },
  "storage.workspace.heading": { proto: inWorkspace("EXTRACTED PACKS — WORKSPACE"), compare: ["pos", "type", "color"] },
  "storage.workspace.intro": { proto: inWorkspace("What was pulled out of packs. A pack not kept stays searchable, read from its archive; only what nothing uses is reclaimed."), compare: ["type", "color"] },
  "storage.rows": { proto: { css: STORAGE }, compare: ["pos", "space"] },
  "storage.keep": { proto: inStorage("Keep every extracted pack cached", 2), compare: ["box", "fill", "edge", "space"] },
  "storage.reclaim": { proto: inStorage("Reclaim…"), compare: control },
  "storage.workspace.line": { proto: inStorage("212 MB is not referenced by the catalog · 3 folders left behind", 1), compare: ["type", "color"] },
  "storage.pack": { proto: inStorage("POLYGON - City Pack", 3), compare: ["box", "fill", "edge", "space"] },
  // A cached pack whose archive has gone offers Retarget… on its row (designs 6 §2; UI-SPEC §11.6): Nature Textures.
  "storage.retarget": { proto: inStorage("Retarget…"), compare: control },
  // The preview cache's cap (drawn 2026-11-26, designs 3 §3): the limit and its figure, the slider,
  // the usage bar against the cap, what is used and what is free.
  "storage.cap.label": { proto: inCap("Preview cache limit"), compare: ["type", "color"] },
  "storage.cap.value": { proto: inCap("8 GB", 1), compare: ["type", "color"] },
  "storage.cap.slider": { proto: { css: `${CAP} input` }, compare: ["box"] },
  "storage.cap.bar": { proto: { css: CAP, child: 2 }, compare: ["box", "fill", "edge"] },
  "storage.cap.used": { proto: inCap("3.0 MB used", 1), compare: ["type", "color"] },
  "storage.cap.free": { proto: inCap("8.0 GB free", 1), compare: ["type", "color"] },
};
const settingsRequests = {
  "requests": { proto: { css: REQUESTS }, compare: ["fill", "edge", "space"] },
  "requests.heading": { proto: inRequests("AGENT REQUESTS"), compare: ["type", "color"] },
  "requests.row": { proto: inRequests("Write 12 tags to 4 assets", 3), compare: ["box", "fill", "edge", "space"] },
  "requests.row.line": { proto: inRequests("asked by Codex", 1), compare: ["type", "color"] },
  // Review… (R9): the approval prompt on this request — what it would write.
  "requests.review": { proto: inRequests("Review…"), compare: control },
  "requests.deny": { proto: inRequests("Deny"), compare: control },
  "requests.approve": { proto: inRequests("Approve"), compare: control },
  "runs": { proto: { css: RUNS }, compare: ["fill", "edge", "space"] },
  "runs.heading": { proto: inRuns("RECENT IMPORTS AND EXPORTS"), compare: ["type", "color"] },
  "runs.import": { proto: inRuns("✓ 3 files → MyRPG / Assets/Imported", 1), compare: ["type", "color"] },
  "runs.export": { proto: inRuns("⤓ 5 files → D:/Exports/dungeon-props", 1), compare: ["type", "color"] },
  "runs.undo": { proto: inRuns("↩ Undo"), compare: control },
};
// ABOUT (UI-SPEC §11.8; drawn 2026-12-01): the card, the build's well, the first data folder's
// well with its mono path and Open folder, and the licence's and help's buttons.
const ABOUT = '[data-screen-label="About"]';
const inAbout = within(ABOUT);
const settingsAbout = {
  "about": { proto: { css: ABOUT }, compare: ["fill", "edge", "space"] },
  "about.heading": { proto: inAbout("ABOUT"), compare: ["type", "color"] },
  "about.intro": { proto: inAbout("Everything Lodestash keeps is on this machine, in the folders below. It never checks for updates by itself — the release notes say what is new."), compare: ["type", "color"] },
  "about.version": { proto: inAbout("Lodestash 1.0.0", 2), compare: ["box", "fill", "edge", "space"] },
  "about.version.title": { proto: inAbout("Lodestash 1.0.0"), compare: ["type", "color"] },
  "about.version.line": { proto: inAbout("build 436a024 · API v1 · catalog schema 43"), compare: ["type", "color"] },
  // The folder rows are a list: each title is bound text, a span of its own, so the well is 3 up.
  "about.folder": { proto: inAbout("Catalog", 3), compare: ["box", "fill", "edge", "space"] },
  "about.folder.title": { proto: inAbout("Catalog"), compare: ["type", "color"] },
  "about.folder.path": { proto: inAbout("C:\\Users\\you\\AppData\\Roaming\\Lodestash"), compare: ["type", "color"] },
  "about.open": { proto: inAbout("Open folder"), compare: control },
  "about.notices": { proto: inAbout("View third-party notices"), compare: control },
  "about.guide": { proto: inAbout("User guide ↗"), compare: control },
  "about.notes": { proto: inAbout("Release notes ↗"), compare: control },
};
// Pack stats (UI-SPEC §15), in a contract state for the first time: the modal, its title and meta
// line, a tile, the section headings, and what the app added — FOLDERS and the two switch rows.
const PACKSTATS = '[data-screen-label="Pack stats"]';
const inPackStats = within(PACKSTATS);
const packStats = {
  "packstats": { proto: { css: PACKSTATS, child: 0 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "packstats.title": { proto: inPackStats("Forest Pack", 1), compare: ["pos", "type", "color"] },
  "packstats.heading": { proto: inPackStats("CONTENTS"), compare: ["type", "color"] },
  "packstats.folders.heading": { proto: inPackStats("FOLDERS"), compare: ["pos", "type", "color"] },
  "packstats.folder": { proto: { text: "Models", within: '[data-screen-label="Pack folders in stats"]', up: 2 }, compare: ["box", "pos", "type", "color", "space"] },
  "packstats.folder.count": { proto: { text: "Models", within: '[data-screen-label="Pack folders in stats"]', up: 2, child: 3 }, compare: ["type", "color"] },
  "packstats.pin": { proto: inPackStats("Add to Library", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "packstats.pin.title": { proto: inPackStats("Add to Library"), compare: ["type", "color"] },
  "packstats.keep": { proto: inPackStats("Keep cached", 2), compare: ["box", "pos", "fill", "edge", "space"] },
  "packstats.browse": { proto: inPackStats("Browse in Library →"), compare: ["pos", ...control] },
};
// Unity Assets' ASSET STORE CACHE card, under the pack cards.
const CACHE = '[data-screen-label="Asset Store cache"]';
const inCache = within(CACHE);
const unityCache = {
  "unity.cache": { proto: { css: CACHE }, compare: ["box", "pos", "fill", "edge", "space"] },
  "unity.cache.heading": { proto: inCache("ASSET STORE CACHE"), compare: ["pos", "type", "color"] },
  "unity.cache.sync": { proto: inCache("↻ Sync cache"), compare: ["pos", ...control] },
  "unity.cache.row": { proto: inCache("Unity Asset Store cache", 3), compare: ["box", "pos", "fill", "edge", "space"] },
  "unity.cache.row.name": { proto: inCache("Unity Asset Store cache", 1), compare: ["type", "color"] },
  "unity.cache.row.state": { proto: inCache("available · 3 packs", 1), compare: ["type", "color"] },
  "unity.cache.check": { proto: inCache("Check again"), compare: ["pos", ...control] },
  "unity.cache.found": { proto: inCache("A cache that is not a library yet", 3), compare: ["box", "pos"] },
  "unity.cache.use": { proto: inCache("Use as a library"), compare: ["pos", ...control] },
};

// Stats' Tag Graph: the canvas's box, the zoom control, the legend and its words, the label.
const GRAPH_LABEL = '[data-screen-label="Tag graph label"]';
const statsGraph = {
  "graph.canvas": { proto: { css: `${STATS} canvas` }, compare: ["box", "pos"] },
  "graph.zoom": { proto: { css: `${STATS} [title="Zoom out"]`, up: 1 }, compare: ["box", "pos", "fill", "edge", "space"] },
  "graph.legend": { proto: { text: "dependency link", within: STATS, up: 1 }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
  "graph.legend.link": { proto: { text: "dependency link", within: STATS }, compare: ["type", "color"] },
  "graph.label": { proto: { css: GRAPH_LABEL }, compare: ["pos", "type", "color", "fill", "edge", "space"] },
  "graph.label.keys": { proto: { text: "arrow keys walk the tags, then the assets · Enter opens · + − 0 zoom", within: GRAPH_LABEL }, compare: ["type", "color"] },
};
// A collection's name being renamed in place: the field where the name was.
const collectionsRename = {
  "collections.rename": { proto: { css: `${COLLECTIONS} [data-coll-rename]` }, compare: ["box", "pos", "type", "color", "fill", "edge", "space"] },
};

// The Library past one page (UI-SPEC §2 "Pagination"): the count in the toolbar — a lower bound
// past 10,000 — and the pager's strip under the result: the per-page choice at its left, then
// ‹ Prev · Page x / y · Next ›, centred.
const PAGER = '[data-screen-label="Pager"]';
const inPager = (text, up = 0) => ({ text, within: PAGER, ...(up ? { up } : {}) });
const pager = (count, line) => ({
  "library.toolbar.count": { proto: inLibrary(count, 1), compare: ["type", "color"] },
  "pager": { proto: { css: PAGER }, compare: ["box", "pos", "space"] },
  "pager.perpage": { proto: inPager("100 per page", 1), compare: ["pos", ...control] },
  "pager.prev": { proto: inPager("‹ Prev"), compare: ["pos", ...control] },
  "pager.line": { proto: inPager(line, 1), compare: ["pos", "type", "color"] },
  "pager.next": { proto: inPager("Next ›"), compare: ["pos", ...control] },
});
// …with the bundle's library a chip, and the lower bound in the bar too: `10000+ of N shown` (designs 3 §5).
const libraryPaged = { ...pager("10000+ assets · GDC Game Audio Bundle", "Page 1 / 100+"), ...afBar, "filterbar.chip.lib": afChip("GDC Game Audio Bundle"), ...afTail("10000+ of 12499 shown") };
const libraryPagedExact = pager("138 assets · GDC Game Audio Bundle", "Page 1 / 2");
const libraryPagedLast = pager("138 assets · GDC Game Audio Bundle", "Page 2 / 2");

export const FRAME_ANCHORS = Object.keys(frame);

/** Anchors per state. A state not listed here still contributes to the vocabulary. */
export const ANCHORS = {
  onboarding,
  library: { ...frame, ...library },
  "library+inspector": inspector,
  "library+filters": filters,
  "library+picks": picks,
  "library+compare": compare,
  "library+compare+4": compare4,
  "favorites+compare": favoritesCompare,
  "identify+compare": identifyCompare,
  "library+list": list,
  quicklook,
  "quicklook+sound": quicklookSound,
  "quicklook+image": quicklookImage,
  "quicklook+material": quicklookMaterial,
  staging,
  "staging+empty": stagingEmpty,
  "staging+conflict": stagingConflict,
  "staging+running": stagingRunning,
  trash,
  "trash+empty": trashEmpty,
  favorites,
  "favorites+empty": favoritesEmpty,
  collections,
  identify,
  duplicates,
  "duplicates+three": duplicatesThree,
  "duplicates+done": duplicatesDone,
  stats,
  packages,
  unity,
  traits,
  settings,
  "settings+mcp": settingsMcp,
  "settings+mcp+review": settingsMcpReview,
  "settings+mcp+remote": settingsMcpRemote,
  "settings+mcp+nobytes": settingsMcpNoBytes,
  connect,
  "connect+confirm": connectConfirm,
  palette,
  "palette+query": paletteQuery,
  "palette+refused": paletteRefused,
  "palette+none": paletteNone,
  "drop+over": dropOver,
  "drop+ask": dropAsk,
  tags,
  "tags+set": tagsSet,
  "tags+refused": tagsRefused,
  collect,
  "collect+refused": collectRefused,
  similar,
  "similar+unencoded": similarUnencoded,
  "similar+list": similarList,
  "library+missing": libraryMissing,
  "library+unavailable": libraryUnavailable,
  "quicklook+unreachable": quicklookUnreachable,
  "quicklook+archive": quicklookArchive,
  "library+folders": libraryFolders,
  "library+folders+pack": libraryFoldersPack,
  "unity+pack": unityPack,
  "unity+pack+model": unityPackModel,
  "unity+pack+image": unityPackImage,
  "unity+pack+sound": unityPackSound,
  "unity+pack+nopreview": unityPackNoPreview,
  "unity+pack+prefab": unityPackPrefab,
  "unity+pack+script": unityPackScript,
  "unity+pack+added": unityPackAdded,
  "unity+pack+synced": unityPackSynced,
  "onboarding+typed": onboardingTyped,
  "onboarding+scan": onboardingScan,
  "onboarding+done": onboardingDone,
  "onboarding+done+off": onboardingDoneOff,
  "settings+models": settingsModels,
  "settings+models+ask": settingsModelsAsk,
  "settings+models+none": settingsModelsNone,
  "library+nomatch": libraryNoMatch,
  "library+ai+waiting": libraryAiWaiting,
  "library+ai+results": libraryAiResults,
  "library+ai+nomodel": libraryAiNoModel,
  "similar+nomodel": similarNoModel,
  "similar+none": similarNone,
  "drop+none": dropNone,
  "settings+missing": settingsMissing,
  "settings+missing+locate": settingsMissingLocate,
  "settings+missing+verdict": settingsMissingVerdict,
  "settings+missing+refused": settingsMissingRefused,
  "settings+missing+folder": settingsMissingFolder,
  "settings+missing+folder+verdict": settingsMissingFolderVerdict,
  "connect+refused": connectRefused,
  "library+folders+narrow": foldersNarrow,
  "library+folders+narrow+open": foldersNarrowOpen,
  "collections+ask": collectionsAsk,
  "collections+refused": collectionsRefused,
  "traits+ask": traitsAsk,
  "trash+packed": trashPacked,
  jobs: jobsRunning,
  "jobs+done": jobsDone,
  "jobs+stopped": jobsStopped,
  "traits+mapping": traitsMapping,
  "traits+mapping+rules": traitsMappingRules,
  "identify+paused": identifyPaused,
  "identify+failed": identifyFailed,
  "library+inspector+failed": inspectorFailed,
  "library+filters+failed": filtersFailed,
  "settings+cloud": settingsCloud,
  "settings+cloud+tested": settingsCloudTested,
  "settings+storage": settingsStorage,
  "settings+requests": settingsRequests,
  "settings+about": settingsAbout,
  packstats: packStats,
  "unity+cache": unityCache,
  "stats+graph": statsGraph,
  "collections+rename": collectionsRename,
  "library+paged": libraryPaged,
  "library+paged+exact": libraryPagedExact,
  "library+paged+last": libraryPagedLast,
  "library+list+picks": listPicks,
  "library+constrained": constrained,
  "library+pack": libraryPack,
  "library+config": libraryConfig,
  "library+config+unreadable": libraryConfigUnreadable,
  damaged,
  "damaged+ask": damagedAsk,
  approval,
  "jobs+waiting": jobsWaiting,
  "settings+mcp+two": settingsMcpTwo,
  "settings+mcp+readonly": settingsMcpReadonly,
  "settings+mcp+token": settingsMcpToken,
};
