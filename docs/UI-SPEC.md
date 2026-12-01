# UI Spec — Screens & Functionality

> Last reviewed: 2026-08-11 (check-docs verified every citation resolves)

The **screen-by-screen functional spec** for the Lodestash desktop app, derived from the interactive
prototype (`design/Lodestash Prototype.dc.html`) and **normalized against the owning design docs**.
Where the prototype and an owning doc disagreed, the resolution is stated inline as **⚖ Resolution**
and collected in §20. Visual language (tokens, type, icons, motion) stays owned by
[`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md); data shapes by [`DATA-MODEL.md`](DATA-MODEL.md);
search behavior by [`IDENTIFICATION-AND-SEARCH.md`](IDENTIFICATION-AND-SEARCH.md); the agent/engine
surface by [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) / [`ENGINE-API.md`](ENGINE-API.md); ingest by
[`INGESTION.md`](INGESTION.md); AI by [`AI-PIPELINE.md`](AI-PIPELINE.md). This doc owns **what each
screen shows and does**.

**Proposed MCP analysis controls (2026-09-10):**
[MCP-ASSET-ANALYSIS](MCP-ASSET-ANALYSIS.md) adds a focused workflow to the existing MCP settings,
approval and inspector surfaces. Show configured producer/destination and per-modality evidence
consent; expose actual tool/connection/writer availability separately. A batch-tag approval shows
selected asset IDs/names, AI producer, tag changes and optional description replacements before any
annotation write. Approval grants that operation, not human-confirmed status. Inspector readback must
show stored AI provenance even when confidence is null. No shell redesign is planned; exact wire
fields and approval lifecycle belong to ENGINE-API §8. These controls are not yet implemented.

The clarified workflow also needs vocabulary reads, tag accept/reject review and approved new
traits/categories (ENGINE-API §8.5). Reuse Vocabulary §9's distinct Traits/Mapping views. Show the
canonical match, usage guidance, evidence limitations and reason for each review decision; protected
manual/imported tags are flagged for human action. Vocabulary proposals show scope, parent taxonomy
and any future teaching effect separately from asset assignments. Creating a category never silently
remaps the library. Present existing tags, identification output and final reviewed assignments as
distinct stages; all remain AI-authored unless a human authored the underlying assignment.

Vocabulary used throughout (see the owning docs): **Library Source** ("library" in UI copy — e.g.
Synty, Asset Store cache) → DATA-MODEL §10; **package** (publisher → pack) → DATA-MODEL §7;
**status** `discovered/indexed` = **Unidentified**, `identified`, `confirmed` → DATA-MODEL §8;
**trait chip** = tag presentation → §13.4.

---

## 0. App shell

One window, three fixed regions plus overlays:

```
┌────────────────────────────────────────────────────────────┐
│ Top bar (48px, --ls-surface-raised)                        │
├──────────┬─────────────────────────────────┬───────────────┤
│ Sidebar  │ Main column                     │ Inspector     │
│ 210px    │  [type tab row]                 │ 300px         │
│          │  [screen content]               │ (when an      │
│          │                                 │  asset is     │
│          │                                 │  selected)    │
├──────────┴─────────────────────────────────┴───────────────┤
│ overlays: staging tray (fixed BR) · toasts · modals        │
└────────────────────────────────────────────────────────────┘
```

- **Background**: `--ls-bg` with two faint radial gradients (gold `rgba(231,183,101,.06)` top-right,
  arcane `rgba(73,214,201,.05)` bottom-left). Never behind text directly — it reads as ambience only.
- **Fonts**: Cinzel / Inter / JetBrains Mono per DESIGN-GUIDELINES §3, **bundled with the app**
  (offline invariant — no runtime font fetch).

*(v2, as built 2026-11-21 — v2 spec §8–§9, [ADR-0021](decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md).)*
The frame is one CSS grid, `web/src/app/Shell.svelte`: the top bar across, then sidebar | main |
inspector. There is no status bar (§0.5). The main pane carries the engine's config notices across
its top and the jobs tray in its bottom-left corner (§18); the staging tray has the window's other
corner (§16.2). The inspector's column is its 26 px edge tab when collapsed and the resizable panel
when open (§13); below 1280 px the open panel overlays the grid instead of pushing it (ADR-0009).
Below the 900 × 600 floor the frame stops shrinking and the page scrolls. The fonts are files under
`web/public/fonts/` and the CSP forbids fetching any other.

### 0.0 The window, the session and the engine

- **The UI is a web page the app serves to itself.** The window (Tauri 2; WebView2 on Windows) is
  a browser of the app's own loopback server and nothing else — no Tauri command, no custom
  scheme. The same page runs in an ordinary browser against `lodestash-desktop --serve`, which is
  how the design gate drives it. The modes, and the start-up order:
  [`crates/lodestash-desktop/README.md`](../crates/lodestash-desktop/README.md); the wire side:
  [ENGINE-API §1](ENGINE-API.md#1-lifecycle-the-two-callers--the-handshake).
- **Launch.** The window opens at once — 1440 × 900 by default, never smaller than 900 × 600, dark
  before its first paint — on the shell's own start-up page: *Lodestash is starting*, *Updating
  your library* (a migration, with the two schema versions), or a failure with its title, the
  engine's sentence and its code. Three failures carry their own title: another instance holds the
  catalog (`catalog_locked`, *Lodestash is already open* — if no window is open, a Lodestash
  without one has it: a `--serve`, or a background one where no window can open; a background one
  closes 30 minutes after its last request), the local server
  could not start (`api_unavailable`), and a build with no web UI (`ui_missing`)
  (`crates/lodestash-desktop/src/landing.rs`). Once the engine is ready the window signs in with a one-time code
  (`/session?code=`) and lands on the Library. Its size and position are remembered; a second
  launch focuses it. While an agent's background Lodestash runs, launching the app opens *that*
  one's window, signed in by it (ADR-0034) — so a request waiting for approval can be approved.
- **The engine screen.** Inside the UI, while the engine is not serving a library — connecting,
  starting, migrating, failed, unreachable (the app closed or restarting), this window signed out,
  or the window refused (wrong address or origin) — the whole window is the engine screen
  (`web/src/app/EngineScreen.svelte`): what is happening, a spinner while it is working, **Try
  again** where something can be done. A screen mounts only on a ready engine and unmounts when the
  engine goes away, so a stale library is never left on screen as if it were current.
  **A damaged catalog** (`catalog_damaged`, [ADR-0041](decisions/ADR-0041-daily-catalog-backups-and-an-integrity-check.md))
  is the one failure the window signs in for: the engine screen says *Your library’s catalog is
  damaged*, names the newest good backup and when it was taken, and offers **Restore this
  backup…** (gold), which asks first — the destructive confirm, *Restore the backup from
  {day}?*, Cancel focused — because what changed after the backup is not in it. Restoring moves
  the damaged file aside and opens the backup; the screen gives way to the library. With no good
  backup it says so and offers nothing. Drawn in the prototype (contract states `damaged`,
  `damaged+ask`). A failure an
  operation answers that looks blocking (`unavailable`, say) first asks the engine its status: if it
  is ready, the failure was that operation's and is a toast (`web/src/app/services.svelte.ts`).
- **One way to the data.** Every read and write is a `/v1` operation through one client
  (`web/src/api/client.ts`); reads live in one resource cache. The change feed (`/v1/events`)
  says which generations moved, and what is on screen re-reads — so an agent's write, the
  background lane or a finished job appears without a **Refresh** (this replaces §0.5's banner).
  A reconnect re-reads what is on screen, since events may have been missed. Thumbnails, previews
  and files are `/v1/assets/{id}/…` URLs the page loads with its session cookie.
- **Navigation is in-app.** The eleven destinations (§0.2) are the app's state, not URLs; the window
  cannot be navigated anywhere else and opens no second window. A link that leaves the app (a
  licence, the docs) is `open_external`, which opens the person's browser.
- **What the desktop does for the UI** — the folder and file pickers, reveal in Explorer, open with
  the default application, external links — are engine operations the shell carries out
  (`pick_folder`, `pick_file`, `reveal_asset`, `open_asset`, `open_external`). A window-less app
  under a test profile answers them `unavailable` (ENGINE-API §1, "Who acts on the desktop").
- **View preferences live in the engine**, not in browser storage: the page's origin carries a port
  that changes every launch, so browser storage would not survive a restart (§18).

### 0.1 Top bar (left → right)

1. **Logo** — rotated gold diamond (18px, 2px `--ls-gold` border, inner `--ls-gold-bright` dot, faint
   glow) + `LODESTASH` in Cinzel 16px gold, letter-spaced.
2. **Search-mode toggle** — a segmented `⟡ Tags | ✦ AI` control left of the box, as the prototype
   draws it (anchor `topbar.mode`). *(Removed by ADR-0007 in 2026-08 and restored by
   [ADR-0029](decisions/ADR-0029-the-tags-ai-toggle-stays-with-escalation.md), 2026-11-23 owner
   decision: the toggle stays, with ADR-0007's two silent failures fixed — items 3 and §2.6.)*
   Switching modes keeps each mode's result: Tags → AI → Tags shows the substring result again,
   and AI shows its result again for the same query without searching twice. A query edited since
   the AI search drops that result. Choosing a tag chip, ⌕ find tagged or an asset from Stats /
   Packages searches by name and sets Tags. **The mode is remembered** (FEATURES §0.2): the box
   opens in the mode last used, however it was set — the toggle, an escalation, a search by name —
   kept by the engine with the other view preferences (`UiPrefs.search_mode`, §19). Only the mode:
   the text and what AI was asked belong to the visit. *(Built 2026-11-30, [designs 7](superpowers/plans/2026-11-30-v2-designs-7.md).)*
3. **Search box** (grows to 400px, `--search-max-w`) — gold border + focus glow in Tags, the
   **arcane** border and glow in AI.
   - **Tags** — typing runs the live substring filter over name + pack + tags
     (IDENTIFICATION-AND-SEARCH §5A; grows into FTS5/BM25). Placeholder *"filter by tag, name, or
     pack…"*. An empty result offers **`✦ Ask AI for »query«`** as its first action (§2.6); Enter
     in the box does the same while that empty state shows. Either switches to AI and runs it.
   - **AI** — placeholder *"describe what you need — e.g. "pickup sound for rocks" — then Enter"*.
     **AI never runs on a keystroke:** Enter runs the semantic search (§5B) for the box's text, with
     the pulsing `✦ sieving…` in the box while it is on its way. Text typed but not yet asked shows
     *"Press Enter to ask AI"* with the same `✦ Ask AI for »query«` action, not a stale ranking. An
     empty box is the unfiltered grid. Unidentified assets are never returned (DATA-MODEL §8); an
     empty result is §2.6's *"Nothing close in your hoard"* — which is now what a search with
     nothing close answers, rather than its least far asset at 100 % (IDENTIFICATION-AND-SEARCH
     §5B, [ADR-0038](decisions/ADR-0038-an-ai-search-can-find-nothing-close.md)).
   - **No model.** When `models_status` lists no search model (SigLIP for pictures and models,
     CLAP for sounds), or the models without the ONNX Runtime they run on, AI mode asks the engine
     nothing and the Library says *"AI search needs a model"*, why, and **Open Settings** — never
     *"Nothing matches"* (the engine would otherwise rank by name under the AI label).
   - **An AI result** reads `✦ N ranked matches for "q"` at the head (§2 item 2), and each card
     and list row carries its `✦ NN%` match chip as Find similar's do (§2 item 5): the result's
     share of the best result's fused score, so the best reads 100% — relative, and said so on
     hover and to a screen reader (*"NN% of the best match"*; IDENTIFICATION-AND-SEARCH §5B,
     [ADR-0037](decisions/ADR-0037-an-ai-match-is-a-share-of-the-best.md)). An asset only its
     name matched has no chip; an answer the engine ranked by name has no head and no chips.
     *(Built 2026-11-30, [designs 13](superpowers/plans/2026-11-30-v2-designs-13.md); contract
     state `library+ai+results`.)*
4. **Type tab row** — see §0.3. *(⚖ Resolution: the prototype squeezed 4 category chips inline; the
   real enum has 7 types + All, so the type filter is its own row under the top bar.)*
5. **Health meter** (min-width 180px, right-aligned group) — label `Identified n / total` (mono) over
   a 6px gold-gradient progress bar with glow. Read-only; reflects non-Unidentified share.
6. **Project chip** — pill: colored project dot + `Name · Engine` + `▾`. Opens the **project
   switcher** (§16). Dot = per-project accent color; dims when the editor is stale
   (DESIGN-GUIDELINES §7 "Project chip").
7. **AI-profile pill** — arcane outline pill `✦ local · <GPU name>` showing the active identify
   profile tier (§11.2); links to Settings → AI.

### 0.2 Sidebar (210px, `--ls-surface`)

**⚖ Resolution:** the prototype's single labeled sidebar **replaces** the earlier icon-only nav rail.
One vertical panel, three stacked groups:

1. **Navigation** — 10 destinations, each a 32px row: 24px glyph + label + optional warn-badge
   (amber pill, mono count). Active row: `--ls-overlay` fill + 2px gold left-border.

   | Destination | Icon (`ls-*`) | Badge |
   |---|---|---|
   | Library | `nav-library` | — |
   | Favorites | `nav-favorites` | — |
   | Identify | `nav-identify` | Unidentified count |
   | Collections | `nav-collections` | — |
   | Packages | `nav-packages` | — |
   | Unity Assets | `unitypackage` | — |
   | Traits | `nav-traits` | — |
   | Stats | `nav-stats` | — |
   | Duplicates | `nav-duplicates` | open dup-group count |
   | Trash | `nav-trash` | trashed count |
   | Settings | `nav-settings` | — |

   **Unity Assets** is a distinct destination from **Packages** (FEATURES.md §5 vs §4.1): Packages is
   the aggregate view of *already-indexed* assets; Unity Assets manages `.unitypackage` archive
   sources — browse/preview one package, surgical per-asset extraction, and **Add to Library** pinning
   (`package.pinned`, DATA-MODEL §7). In the web UI it is the `unity` destination (`web/src/app/shell.ts`).

   Clicking **Library is the reset-to-everything affordance**: it clears library/type/status/pack/
   collection filters, the query, AI results, and the ⚑ content filters.
   Unbuilt destinations render the **stub screen** (§12) — never hide the row.
2. **STATUS facet group** (letter-spaced dim label): All / Unidentified / Identified / Confirmed,
   each with a rotated status-color diamond dot + count (mono, dim). Single-select; selecting also
   navigates to Library. Maps to `status` (DATA-MODEL §8; `discovered|indexed` fold into
   Unidentified).
3. **LIBRARIES facet group**: All libraries + one row per Library Source (name + count), single-
   select, navigates to Library. Below the rows: a dashed **`+ Add source…`** button (same action as
   Settings → Sources → Add).

Facet groups stay expanded on **every** screen — owner call 2026-08-06: the sidebar's
navigation must not vanish when a screen other than Library/Identify is active (they are Library
filters, and every facet click still navigates to Library). Sidebar scrolls as one column.
**Narrowed by ADR-0009** to *"on every screen, at every width where they fit"*: below 1120px the
whole sidebar becomes a 48px icon rail and both facet groups move into its flyout — one click away,
on every screen, for everyone. They are still never hidden by *screen*. DESIGN-GUIDELINES §4 owns
the ladder.

An **unavailable** Library Source (§11.1) renders its diamond as a red `✕` and dims the row; it
still selects. *(Drawn and built 2026-12-01 — plan [R8](superpowers/plans/2026-12-01-r8-spec-gaps.md)
§2; contract state `library+unavailable`. A library row has no diamond, so the `✕` (danger, 10 px)
stands before the name; the row's text is dim; the reason — *"<name> is unavailable — its folder
cannot be reached; its assets are still listed"* — is its tooltip and part of its accessible name.
From `list_sources`' `state`, re-read with the catalog.)*

### 0.3 Type tab row

Under the top bar, on Library and Identify: **five coarse category tabs** — `All · Models ·
Materials · Sounds · Images` (FEATURES.md §0.2) — each showing its count and colored by its bucket
token when active (2px underline). `All` never hides; a bucket with a zero count hides. The tabs are a **presentation
grouping over the unchanged 7-value `media_type` enum** (the enum stays
`model_3d | texture | audio | image | sprite | material | font` — a data-model invariant); finer
type distinctions live in the ⚑ Filters popover, not the top bar. Bucket → `media_type`:

| Tab | `media_type`(s) |
|---|---|
| Models | `model_3d` |
| Materials | `material` |
| Sounds | `audio` |
| Images | `image`, `texture`, `sprite`, `font` |

Materials were originally folded into Models; they became their own tab once the dependency graph
made them a thing you reach *for* (a material is what carries an export's textures — DATA-MODEL
§10), not just a by-product of a mesh.

*(The earlier second-row Library tabs are gone — the sidebar LIBRARIES facet group (§0.2) absorbed
the per-source filter.)*

**Favourites** (DATA-MODEL §12) — a **★ Favorites toolbar toggle** left of ⚑ Filters, with a gold
count pill when any exist; *not* a section inside the Filters popover, because it is a one-click view
switch rather than a facet to combine. Cards carry a `☆`/`★` tile top-right of the thumbnail (left of
the ⤢ affordance, on a `BG`-at-75% backdrop); list rows carry an outlined pill. `F` toggles the pin on
the selection (or the lead card), toasting *"★ Added to Favorites"* / *"Removed from Favorites"*.
A **Favorites screen** sits second in the nav (§0.2), header `★ Favorites` + starred count, with the
"Nothing starred yet → Browse Library" empty state.

*(v2 web UI, 2026-11-20 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
Built on `query_assets` with `favorites` — one fixed question, whatever the Library is filtered
by — and `library_counts.favorites` for the head's count. It is the Library's screen under another
head: the same cards, selection, inspector, Quick Look, staging tray, context menu and keys (the
grid is one tab stop; `F` unstars the lead), the Library's pager past one page, and no toolbar. A
card unstarred here leaves when the catalog says so. A card's pack or trait link goes to the
Library with that filter.

### 0.4 Keyboard map (global)

| Key | Context | Action |
|---|---|---|
| `Space` | asset selected | toggle Quick Look |
| `Esc` | Quick Look open → else selection → else | close QL / clear selection / stop audio |
| `← →` | Quick Look open | step prev/next within the visible set |
| `Backspace` | Folders view | up one level |
| `Ctrl/Cmd-A` | grid | pick every card on the **current page** |
| `← → ↑ ↓` | grid | move the lead selection (↑↓ by one row); focus follows it — off the page's edge onto the next page's first card or the previous page's last (§2 *Pagination*) |
| `Shift` + arrow / click | grid | extend the **pick set** (what the bulk bar acts on) from the lead |
| `Home` / `End` | grid | first / last of the visible page |
| `Enter` | grid, focus on a card | open it: the card becomes the lead (the inspector describes it) |
| `F2` | grid, focus on a card | move focus to the card's own buttons; inside, `← → ↑ ↓` step through them, `Home`/`End` jump to the ends, `Esc` or `F2` returns to the card |
| `Menu` key / `Shift-F10` | grid, focus on a card | open the context menu at the card |
| `Ctrl/Cmd-Z / Shift-Z` | catalog mutations | undo / redo (DESIGN-GUIDELINES §7) |
| `Ctrl/Cmd-K` | anywhere | open the command palette: asset search + navigation (ROADMAP P7; §0.6) |
| `/` | anywhere | focus the search box |
| `Delete` | asset selected | move it to Trash (through the §11.7 confirm gate) |
| `Shift+Delete` | asset selected | **Delete file…** for the pick set, else the lead: the §7 danger modal, always ([ADR-0027](decisions/ADR-0027-remove-and-delete.md)) |

Keys never fire while an input/textarea has focus — **except `Ctrl/Cmd-K`**, since the search
box is where people press it. `Space` is also left to a focused button or link, which it activates.
*`/` is bound since 2026-11-30 ([designs 7](superpowers/plans/2026-11-30-v2-designs-7.md)):* a global binding, so an open dialog, menu or
popover stops it like `Space`; it focuses the box with its text selected, and the `/` is not typed.

*(v2 web UI, 2026-11-18 — plan
[P7 Library](superpowers/plans/2026-11-17-v2-p7-library.md).)* `Space`, `F` and `Delete` are
bindings in the keymap's global scope, so an open menu, popover or dialog — each pushes a blocking
scope — stops them; `Esc` then closes only that overlay. With no overlay, `Esc` clears the pick
set first and the lead second. The grid is **one tab stop** and a card's buttons are never tab
stops: `F2` is how the keyboard reaches them, and every one of them is also a key or a
context-menu item (DESIGN-GUIDELINES §9 has the pattern). A right-click does not move the lead —
the inspector would open and shift the grid under the menu.

*(v2 web UI, 2026-11-19 — plan [P7b Library overlays](superpowers/plans/2026-11-18-v2-p7b-library-overlays.md).)* Quick Look
binds `Space` and `← →` in its own dialog scope, and each gives the key back when the focused
control uses it (Space to a button, the arrows to the scrubber). The ⚑ popover's `Esc` closes it
and returns focus to ⚑. The staging tray is a **dock, not an overlay**: it pushes no scope, so the
global keys keep their rules there; `Esc` inside it returns focus to where it came from instead of
clearing the selection.

Three of these rows were reconciled on 2026-08-26, after an audit found the two docs disagreeing
about what the keyboard does and the app implementing neither answer:

- **`/` and `Delete`** were only ever in DESIGN-GUIDELINES §9's keyboard-nav paragraph, never in
  this table — and this table is what anyone implementing the keyboard map reads. Both were
  missing from the app. They are here now, and `Delete` is deliberately **lead-only**: the bulk
  bar offers no trash action, and a key that can bin fifty assets at once should not arrive
  without a bar that says so.
- **`Ctrl/Cmd-A` is scoped to the current page**, not the whole filter, which is a narrowing of
  what this row used to claim. Pagination (§2) arrived after that line was written: a filter can
  hold eight thousand assets, one page holds fifty to a hundred, and the pick set this fills is
  what the bulk bar writes tags to. One keystroke arming a write over eight thousand rows the
  user cannot see is a footgun, not a shortcut. The page is already what `← →` in Quick Look
  treats as "the visible set".
- **`F` is a toggle**, per §0.3 — it set the star unconditionally until the same audit, so it
  could only ever add, while the card's ☆/★ tile and the context menu both toggled.

### 0.5 Status bar

> **Superseded in v2 (2026-11-21) — not built.** The v2 frame has no status bar: the prototype
> draws none, and its one job here — announcing another writer's change behind a **Refresh** — is
> done by the change feed, which re-reads what is on screen as the catalog moves (§0.0, v2 spec
> §9.2 rule 2). Its asset and library counts are the top bar's health meter and the sidebar's
> facets; its vector-preview count and catalog path are not shown anywhere. The v1 text follows
> for the record.

A 24px strip under everything: asset count · vector-preview count · source count · `reload` · the
catalog path (right). It is also where **another writer's change** surfaces
([ADR-0016](decisions/ADR-0016-coalesced-change-publication.md)). When an agent (through the engine
API) or the background lane (identification, previews, watch rescans, a finished unpack) changes the
catalog, the grid does **not** re-read under the user; the bar shows **Library updated · Refresh**
(gold, inside a polite live region, 28px hit target). Refresh re-reads the catalog snapshot, the
counts and every open screen's query, and clears only what it had seen when it started — a change
landing mid-read stays pending. The user's own writes refresh where they were made and are never
announced back. `reload` is the same action, always offered.

### 0.6 Command palette and drag-in

*(v2 web UI, 2026-11-23 — plan [palette and drag-in](superpowers/plans/2026-11-23-v2-palette-dropin.md).
Drawn in the prototype the same day — plan [designs 1](superpowers/plans/2026-11-23-v2-designs-1.md)
§4–§5 — and built to the drawing — plan [conform 2](superpowers/plans/2026-11-23-v2-conform-2.md)
§2–§3; states `palette`, `palette+query`, `palette+refused`, `palette+none`, `drop+over`,
`drop+ask`, measured by the gate. What the app adds to the drawing is a `design/DEVIATIONS.md` row
each.)*

**The command palette** (`Ctrl/Cmd-K`, §0.4) is one box over the library and the app — v1's
(`Palette.svelte` on `main`) and what P7's "keyboard-first" card asks for:

- **Assets** — the engine's own name search (`query_assets` `text`, six at most), asked once typing
  pauses (120 ms) and never while the palette is closed. Chosen, an asset is **shown, not opened**:
  the Library, every other constraint cleared, searched to its name, the asset the lead — so the
  inspector, Quick Look and the asset keys are one key away.
- **Tags** — listed only when typed for; chosen, the Library on that tag, as a Tag Graph tag opens
  it. *(Built to the drawing 2026-11-30 — plan [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md) §2.)* A tag is shown and
  matched **as stored, `namespace:value`** (`subject:rock`, `free:loot`): the vocabulary the Traits
  screen reads (`list_traits` — its traits and its other tags, each with its namespace), those in
  use, most used first. So typing `color:` lists that namespace's values — up to 24 while the text
  names a namespace, six otherwise. The Library filters by the tag's value (the tag facet's rule,
  in any namespace).
- **Selection** — the asset actions on the pick set, or with none the lead (the keys' rule, §0.4):
  each is `actions.ts`'s label, shortcut and intent, carried out by the screen's owner exactly as
  the context menu's. With nothing typed only what can run is listed; typed for, an action that
  cannot run is listed dim and **struck through** with `actions.ts`'s reason as its hint — with
  nothing selected at all, *Nothing is selected — select a card, or pick several…* — and Enter on
  it puts the reason in the status line, in amber, instead of running. A screen's omissions hold
  (Identify has no Stage).
- **Go to** — the eleven destinations (§0.2); **Library** — a type tab, grid or list, ★ only
  Favorites, Clear all filters, focus the search box, Tags/AI mode; **Settings** — a jump to one
  of §11's cards (it scrolls into view and takes focus); **App** — Add a folder to the library…
  (the folder dialog, then `add_source`), Undo, Redo.

Drawn: a 540 px panel hung 90 px under the top of the window over the dimmed app; the field with
⌕ and an `esc` cap (a spinner beside it while assets are searched); the groups as caps labels; a
row per command — mark, label, dim hint, key cap — the active one on the overlay fill with a 3 px
gold left edge; the list scrolls past 420 px; under it a status line saying what the list is
(*Type to search…*, *N results for »…«*, *Searching…*, or the refusal) beside the keys,
`↑ ↓ move · Enter runs · Esc closes`. Nothing found is said in the list: *Nothing matches »…« —
try an asset's name, a tag or a screen.* A found asset's hint is its kind and its pack.

Keys: the palette is a modal dialog, so its keymap scope blocks every global key behind it, a
dialog already open blocks `Ctrl/Cmd-K` itself (it does not open over a modal), `Esc` or a click
outside closes it and focus returns to where it was. It is the ARIA combobox pattern: focus stays
in the field, `↑ ↓` (`Page Up/Down`, `Ctrl+Home/End`) move the active option
(`aria-activedescendant`), `Enter` runs it. The cursor starts on the best match across groups —
a label that starts with the text, then a word of it that does, then the text anywhere, then a
keyword — and follows it as results arrive, until the person moves it. A command runs after the
palette has closed, so one that opens a dialog opens it over the app.

**Drag-in** (DESIGN-GUIDELINES §7 "Drag & drop"): folders dropped on the window become libraries,
**in place**. The page never sees a dropped path — the window has no IPC and a DOM drop carries
none — so the desktop shell hands the window's drag-and-drop events to the engine, and the change
feed tells the UI session (`drop`, ENGINE-API §2 "The change feed").

- While files are dragged over the window: a full-window overlay with a gold dashed border round
  a raised panel — the folder mark, "Drop folders to add them to your library · Files stay where
  they are — Lodestash only references them." It takes no input; the drag is the shell's.
- Dropped: **a question, never an immediate add** — the conservative reading of a spec that says
  only "add a source and ingest" (a stray drop of a drive root would index it). The dialog lists
  each path with what adding it would do (`dropped_paths`' verdicts): *becomes a new library*;
  *already the library X*; *inside the library X — already in your library*; *holds the library X
  — its assets would be listed twice, so it is not added*; *a file — drop the folder that holds
  it*; *not found* — each path in a well of its own, `+` and a gold verdict for a new library, `⊘`
  and a dim one for the rest. **Add N folders** (focused as the dialog opens) adds only the first kind (`answer_drop`, a scan job each,
  in the tray, a failure said when it ends); **Cancel**, `Esc` or ✕ forget the drop. With nothing
  to add the only button is **Close**. Nothing dropped is copied, moved or written to — the dialog
  says so.
- A file is not added and its folder is not guessed at (v1's rule: dropping a file is not a
  request to index everything beside it). A `.unitypackage` is a file too: packs come in through
  Unity Assets → Add Unity packages….
- No shell, no drag-in: a window-less app under a `LODESTASH_*` override (the gate's) answers the
  drop operations `503` and the page asks them nothing until a drop is announced.

---

## 1. Onboarding (first-run)

Modal over the dimmed Library (scrim `rgba(10,12,17,.6)` + blur; Library renders behind it).
Panel: 640px, `--ls-surface-raised`, 1px gold border, **clipped corners** (JRPG frame, §4 of
DESIGN-GUIDELINES), `lsRise` entry. Header: large logo diamond + `LODESTASH` Cinzel 24px.

**When it shows** (v2, owner rule 2026-11-23). At launch, when the engine's Settings say
`skip_onboarding` is false **and** the catalog has no library — decided once, when both are read,
so a library added in the session does not close the panel. Dismissing it in any way —
**Open library →**, **Watch progress**, **Skip setup**, Escape — writes `skip_onboarding: true`
to the engine's Settings (never the browser's storage), so it never opens again; once a library
exists it does not open either. Settings §11.7's "Show the first-run setup screen" turns the flag
back off: the panel then opens at the next launch whose catalog has no library.

**Step 1 — "Point it at your hoard."**
- Subtitle: *"Lodestash indexes everything you own — packs, folders, loose files — so you can find
  the one asset you need. Nothing leaves this machine."*
- **Source rows**: diamond dot (source accent) + name + mono path + count + outline tag pill
  (`auto-detected` arcane / `folder` slate). The Unity **Asset Store cache** is auto-detected via the
  discovery order in INGESTION §2 (`unity_cache_candidates`: an `is_dir` per candidate root, never a
  crawl; nothing on a profile override) and listed first when present; caption "Unity cache
  auto-detected" (or "No Unity cache found") at the end of the actions. Then the libraries there
  are, then each folder chosen here, `not scanned yet`, with a ✕ to drop it.
- **+ Add another folder…** (neutral outline) asks the app for a folder (`pick_folder`). An app with
  no folder dialog — `503 unavailable`, any process under a `LODESTASH_*` override — gets a field
  for the folder's path instead. Choosing writes nothing.
- **⌕ Scan N new sources** (arcane outline; → step 2): each chosen folder is `add_source` (a job: its
  own incremental scan, nothing copied or moved) and the detected cache `sync_unity_cache`. The
  files are not counted first — that would cost the scan (the narrowing below).
- **Open library →** (gold primary) closes it for good.
- Under the actions, past a hairline: **Appraise new assets on this machine** — a
  switch on Settings' `auto_identify`, local only — with a line on the local models
  (`models_status`) and one saying cloud tagging is off. The cloud is **not** offered here: it is
  strictly opt-in, in Settings, per kind of file (the local-first invariant). Then **+ Connect a
  Unity project…** — the Connect wizard (§17), optional; the panel steps aside while it is open —
  and **Skip setup — add folders later in Settings** (dismissing is for good, so there is no
  "Don't show this next time" to tick).
- No **existing-index banner** (*"Existing index found — N assets…"*): the panel only opens on a
  catalog with no library.
- *(Both steps drawn in the prototype as built, 2026-11-25 — plan
  [designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §2; states `onboarding`,
  `onboarding+typed`, `onboarding+scan`, `onboarding+done`, `onboarding+done+off`. The drawing
  settles where the typed path sits — above the actions, focused as it opens — and that **Watch
  progress** is the arcane outline beside the gold **Open library →**.)*

**Step 2 — scan progress.**
- Subtitle: *"Only new and changed files are scanned — the existing index is untouched. Non-content
  junk (scripts, DLLs, editor tools) is hidden automatically."* (INGESTION §3.)
- Gold progress bar + a mono log line per source scanned (`⟡ Scan <folder>…`, then `✓ … — N assets
  indexed` or `✕ … — <why>`), then a summary line with the totals.
- **On completion**: an **arcane** callout — *"✦ Appraisal has started. All N assets begin
  Unidentified. They are being appraised in the background, whatever you are looking at first —
  search gets better as it goes, and you do not have to wait here."* (amber, and saying appraisal is
  off, when `auto_identify` is off) with **Open library →** (gold primary) and **Watch progress**
  (→ Identify §3).
  *(ADR-0008: the old amber copy — "AI search can't see them until you run identification" — and its
  **✦ Run identification now** / **Skip to Library** fork are gone. The fork asked a new user to
  choose between two things they cannot yet evaluate; under ADR-0008 there is nothing to choose. The
  honest statement that assets start Unidentified is kept — softening it would hide why early AI
  searches come back thin.)*

**Two narrowings, both forced by what the backend can honestly report** (v1, 2026-08-28; v2 keeps
them):

- **No "M new files" count.** Counting un-indexed files means walking every source root, which costs
  the same as the scan the number is advertising; the button names the sources it will scan.
- **The progress bar measures sources completed, not files.** A scan reports nothing mid-crawl, and
  a fake bar that jumps 0 → 100 is worse than an honest one: each source is a job, the bar is jobs
  ended over jobs started, and each mono line is a source that genuinely finished, with the count
  it returned. A source that fails is logged and the others go on.

*As built (v2, 2026-11-23):* `web/src/app/OnboardingFlow.svelte` on
`web/src/features/onboarding/` — [plan](superpowers/plans/2026-11-23-v2-onboarding-relink.md).
v1's panel (shipped 2026-08-28) replaced a static explainer of three numbered sentences.

---

## 2. Library (home screen)

**Card art for 3D models is a vector preview that spins on hover** — see
[`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7 "Asset card" for the visual contract (traced
contour + tone bands in `--ls-type-model`, four stored viewpoints, ~0.45 s per frame, resting cards
return to the hero view). Grid behaviour that belongs here rather than there: only the **hovered**
card animates, hover-spin applies in the grid only (a **list row** shows the hero view and does not
spin), and the spin is presentation-only — it changes no selection, no filter, and nothing on disk.
A model whose preview hasn't been generated yet falls back to its rendered raster thumbnail, so the
grid never shows a hole while a scan is still draining.

The browse-everything grid. Composition top→bottom:

1. **Unidentified nudge** (when count > 0): slim amber banner — *"N assets are Unidentified —
   invisible to AI search until appraised."* + **Open Identify mode →**. Dismisses for the session.
2. **Result header row**: result label (`N assets · <library>` or, for an AI ranking, `✦ N ranked
   matches for "q"` — N the result's total, *"1 ranked match"* alone; built 2026-11-30, §0.1 item 3);
   active **pack** and **collection** filter chips (gold outline pill with ✕ to clear — activate
   once the P2 packages model / P3 collections exist); hint text
   `Space quick-looks · ⤢ full size · ⟡ stage` (dim, hidden < 1200px); **sort select**
   (⚖ resolution, **owner decision 2026-11-19: the prototype's five ship first** — default ·
   name A–Z · largest first · smallest first · tri count, direction being part of the choice.
   The longer list of DESIGN-GUIDELINES §7 — type, date modified, date added, status — and a
   separate asc/desc caret are a later addition; sort is disabled while AI-ranked results are
   shown — *drawn and built 2026-11-30, [designs 14](superpowers/plans/2026-11-30-v2-designs-14.md)
   §1, contract state `library+ai+results`*: the select stays, **inert** — struck through at 35 %,
   in the tab order, the reason its tooltip (*"AI results stay in ranked order — switch to Tags to
   sort"*), and the ⋯ menu's sort rows likewise; the AI result is asked in its ranked order, and
   the kept sort applies again to the next Tags result); **⚑ Filters** button; **grid-density
   segmented** (▪ Compact ▦ Cozy ▣ Large — card min-widths **150 / 205 / 288px**); **view
   toggle** ⊞ grid / ☰ list / 📁 folders — three stops in the Tauri shell (the egui build still
   offers only Grid / Folders), DESIGN-GUIDELINES §7 "Browse views". The **active-filter bar**
   (item 7) renders directly under this row whenever anything is filtered.
3. **Content filter popover** (⚑, 328px, elevation 2) — DESIGN-GUIDELINES §7: TRAIT chip cloud with
   search (arcane select-state), TRIANGLES buckets `≤1k · 1k–3k · 3k–6k · 6k+` (violet, models
   only), FILE SIZE tiers S/M/L/XL with live ranges from §11.4 (tier-colored). Multi-select within
   and across groups (AND across groups, OR within). Active filter count shows as a gold badge on
   the ⚑ button; "Clear all" resets. A fourth group, **APPRAISAL** (2026-11-21, not in the
   prototype — DEVIATIONS), holds one toggle, **! stage failed**: only the assets an appraisal
   stage failed on (`query_assets` `failed`, the cards' amber "!", ADR-0028); on, it is amber and
   the active-filter bar lists it as `! stage failed`.
4. **Bulk bar** (when ≥1 card is check-picked): `N selected` + tag-name input + **+ Add tag** /
   **− Remove tag** (skips Unidentified) + **◆ Confirm** + **⟡ Stage all** + ✕ Clear. Bulk tag edits are undoable.
   **◆ Confirm** (KANBAN R8, drawn and built 2026-12-01; `bulk.confirm` in `library+picks`) marks
   every pick Confirmed — the person checked them (DATA-MODEL §8), Unidentified ones too — through
   `set_confirmed`; on a set every pick of which is Confirmed already it reads and does **◇ Unconfirm**
   (neutral, as − Remove tag), as Stage all toggles. Its toast offers Undo. The same on Favorites'
   and Identify's bars.
   The name is read as the tag editor's field reads it (4a): `ns:value`, or a trait's name in the
   trait's own namespace, or a bare name in `free`; a namespace the person may not write in is said
   in a toast and nothing is sent.

   *(4a and 4b drawn in the prototype 2026-11-23 — plan [designs 1](superpowers/plans/2026-11-23-v2-designs-1.md) §7–§8; states `tags`, `tags+set`, `tags+refused`, `collect`, `collect+refused`. Both also open from the inspector — **✎ Edit tags…** at the end of the TRAITS heading, **⟡ Add to collection…** at the end of COLLECTIONS — and from the bulk bar.)*

   4a. **Edit tags…** (context menu, palette — DESIGN-GUIDELINES §7) opens a dialog on the asset, or
   on every identified asset of the pick set (Unidentified ones are left out, as above; with only
   those it is disabled, saying so). It lists each tag **as stored** — `namespace:value`, so
   `free:rock` and `subject:rock` are two rows — drawn by who wrote it (the person's own, a
   model's with its confidence, an importer's), and for a set how many carry it (`on 2 of 5`).
   Per row: **✓ keep** (a tag only a model or importer wrote: written again as the person's,
   beside theirs), **+ all** (a set: onto the assets that lack it) and **✕** (off every asset that
   carries it, from every source — the person says it is wrong). A field adds a tag to every
   target — typed `ns:value` names its namespace, a bare name that is one of the person's traits
   goes in that trait's namespace (as its `+ trait` chip writes it; a name two traits share across
   namespaces decides nothing), any other bare name in `free`; a namespace the
   person may not write in (only the facets `subject style material color mood usage audio free`
   — `technical` is measured, an importer's is the importer's) is said under the field and nothing
   is sent — with the vocabulary offered under it as `+ ns:value` chips: the person's traits
   first, then the tags in use by count, narrowed by what is typed, never what every target
   carries already nor what the person cannot write; ✓ keep and + all are likewise offered only
   on a tag the person could write. *As built to the drawing (2026-11-25,
   [conform 3](superpowers/plans/2026-11-25-v2-conform-3.md) §2):* a row offers **one** of the two —
   + all while a target lacks the tag, ✓ keep once every target carries it; a suggestion is never a
   tag *any* target carries (its row is there), and a trait is offered only when its scope takes
   every target; the refusal reads *»ns« is not a namespace you can write in — subject, style, …*
   and while it stands the suggestions are not narrowed by what is typed. Every write
   is the person's (`tag_assets` / `untag_assets`), its toast offers Undo by its op id, and the
   dialog shows the result as the catalog re-reads it.

   4b. **Add to collection…** opens a dialog of the named collections as membership chips
   (`+ name` / `✓ name`, gold — §13.7's look). For one asset a chip shows and toggles its
   membership; for a pick set, `+ name` adds the whole set in one write (one already in stays in
   once; the toast says how many were) and the chip turns ✓, pressing it again taking the set
   back out. A field makes a new collection and adds the targets to it (**+ Create & add**); a
   name the engine refuses (blank, taken — case ignored — or too long) is said under the field,
   in its words.
5. **The grid / list** (virtualized):
   - **Card** (DESIGN-GUIDELINES §7 anatomy): **3px** status left-border — the prototype's, which
     is the one visual authority since [ADR-0023](decisions/ADR-0023-one-visual-authority-and-a-contract-gate.md)
     and what the contract measures (`card.thumb` starts 3 px in). *(It read 1px from 2026-08-22,
     when DESIGN-GUIDELINES won on pixel details under the precedence chain ADR-0023 retired; the
     old `ui/` still draws 1px until it is deleted at v2 P5.)* Thumbnail region (104px, dark
     recess) with: status gem badge (top-right), **pick checkbox** (top-left, appears on
     hover/when any pick is active), `✦ NN%` AI-match pill (top-left, ranked results only: an AI result's share of its best,
     ADR-0037, or Find similar's closeness),
     **S/M/L/XL size badge** (the **letter only** — it sits on the artwork and has nowhere to
     grow; it read `S · 412 KB` until 2026-08-28, which repeated the byte size already in the stat
     line below and could wrap the badge onto a second row over the thumbnail. Exact size on hover,
     matching what the list row has always done) + `✓ in <project>` imported badge (bottom-left), **⤢ Quick Look** +
     **⟡ stage/✓ staged** actions (bottom-right, hover-revealed); body: type diamond + name
     (Unidentified: slate italic), mono pack line (pack name is a link → Pack stats §15) +
     short stats, trait chips (first 3 + `+N` expander; chips are click-to-search).
   - **Sound cards**: in place of the thumbnail — round arcane **▶/◼** play button + a 5-bar
     mini-waveform (slate when Unidentified, aqua otherwise); while that card is the active audio,
     an inline scrubber + mono time readout appears. One asset plays at a time (§13.2).
   - **Unidentified cards**: thumbnail at 30% opacity + grayscale behind a large slate mono `?`;
     chips replaced by a single `???` chip. The **identify shimmer** plays when an asset flips to
     Identified (respects reduced-motion by flipping instantly).

     *(Shipped 2026-08-29 — **400ms**, not the 0.6s written here: it fires per card and a grid
     that has just appraised a page has dozens going at once, where six-tenths of a second reads
     as the grid stuttering rather than as one card reporting. A ring in the status colour rather
     than a sweep across the card, for the same reason. Driven off the status the card is handed,
     not off an event: identification lands as a catalog write the grid re-reads, so there is no
     click to hang it on. Only the Unidentified → Identified edge fires — a re-identify queueing
     an asset back to `indexed` is not an accomplishment. Reduced motion is honoured globally, and
     that block **had to be fixed to honour it**: it neutralised `transition-duration` only, so a
     keyframe animation would have played in full for someone who asked for less motion.)*
   - **List rows** (32–38px, zebra): thumb 26px · type diamond · name · pack (link) · size badge ·
     stats · status gem+label · ⤢ · stage. Same selection/ring behavior.
   - Selected card/row: 2px gold ring. Confirmed cards: faint 1px gold ring at rest.
6. **Empty state**: large ⌕ + *"Nothing matches"* / (AI) *"Nothing close in your hoard"*, and the
   line *"N assets are still Unidentified — they can’t be found yet."* when any are (→ Open
   Identify mode), else *"Try a broader term or clear a filter."* For a Tags query the **first
   action is the AI escalation** — **`✦ Ask AI for »query«`** (arcane) — because a description is
   not a filename and the engine that can answer it is one press away
   ([ADR-0029](decisions/ADR-0029-the-tags-ai-toggle-stays-with-escalation.md)). The block draws
   **one** action in its place — the first that applies of ✦ Ask AI, **Clear all filters** (anything
   filtered) and **Open Identify mode** (anything Unidentified) — and the others on a row of their
   own under it, in the neutral outline. AI mode adds two states of its own (§0.1.3): *"Press Enter to
   ask AI"* while the text is not asked yet, and *"AI search needs a model"* with **Open Settings**
   when no model can run. *(Drawn in the prototype 2026-11-25 — plan
   [designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §4; states `library+nomatch`,
   `library+ai+waiting`, `library+ai+nomodel`: ✦ marks the AI states, ⌕ the Tags one; ✦ Ask AI is
   the arcane button and Open Settings the neutral outline.)* A
   filtered-empty result never shows a screen's teaching copy (DESIGN-GUIDELINES §7 "Empty
   states") — the screen is not empty, the filter is.
7. **Active-filter bar** — one strip under the toolbar listing **every** active constraint as a
   removable chip, because the filters live in four places (search box, type tabs, two sidebar facet
   groups, ⚑ popover, ★ toggle) and only pack and collection were ever visible. Left → right in the
   order filters compose: `query · type · status · library · pack · collection · ⚑ · ★`.
   Right-aligned: `n of N shown` + **Clear all** — the same reset the sidebar's Library row performs
   (§0.2), now with a name and a place.
   - **Chip vocabulary** (colour says which axis, never colour alone): query = gold + magnifier;
     type = its type token + rotated diamond (matching the §0.3 underline); status = its status token
     + the same gem shape the facet and card corner use; library / pack / collection = neutral chip
     with a mono axis prefix (`lib` / `pack`); trait = neutral chip keeping the type-coloured dash it
     carries on cards; triangles = violet; size tier = its §11.4 tier colour **with the live range**
     (`M 1–8 MB`), so the letter is never a mystery.
   - Removing a chip drives the control it came from, so there is exactly one source of truth per
     axis. Nothing active → **the bar is not rendered** (no empty rail). Beyond one row the tail
     collapses into a `+N more ▾` popover rather than wrapping the grid downward; **Clear all** stays
     pinned right.
   - Cost, accepted: one row of vertical space above the grid whenever anything is filtered.
*(Item 8 drawn in the prototype 2026-11-23 — plan [designs 1](superpowers/plans/2026-11-23-v2-designs-1.md) §9; states `similar`, `similar+unencoded`: the count as the head's figure, each card's `✦ N%` match chip, **✦ Identify now** when the asset is not encoded; reached from SIMILAR IN YOUR HOARD's **⌕ Find similar →**, §13.)*

8. **Find similar** (one identified asset — context menu, palette) shows the Library **ranked by
   that asset's embedding neighbours**, nearest first (`similar_assets`: cosine in the asset's
   own embedding space over the live library, itself left out, at most 50) under a head —
   *Similar to name*, the count as a figure over `SIMILAR`, **← Library** — in place of the toolbar
   and the filter bar, each card carrying its `✦ N%` match chip (`scores`) — in the ☰ list, each
   row, before its status (drawn and built 2026-11-30, [designs 7](superpowers/plans/2026-11-30-v2-designs-7.md), state `similar+list`): a
   ranking has no sort, page or filter of its own, and the Library's filters wait behind it
   (← Library, the sidebar, the search box or a facet leaves it). The cards, selection, inspector,
   Quick Look and menu are the Library's. Nothing listed says why, three ways apart: the asset has
   no embedding and no model is installed to make one — *"Find similar needs a model"* with
   **Open Settings**, worded as AI search's (ADR-0029); it has none yet though a model is there —
   *"Not encoded yet"* with **✦ Identify now**; it has one and nothing sits near —
   *"Nothing close in your hoard"*. No model has to be loaded to rank: the asset's stored vector
   is the query.

*(v2 web UI, 2026-11-23 — [plan](superpowers/plans/2026-11-23-v2-tags-collections-similar.md).)*
Items 4a, 4b and 8 are built as written, and since 2026-11-25 to the prototype's drawings
([conform 3](superpowers/plans/2026-11-25-v2-conform-3.md)): contract states measured by both
gates, entered from the inspector's headings and the bulk bar as well as the menu and the palette.
What each does beyond its drawing is a row in `design/DEVIATIONS.md`.

Card click = select (inspector opens); second click deselects. All filters compose:
type ∧ library ∧ status ∧ pack ∧ collection ∧ ⚑ filters ∧ query/AI.

*(v2 web UI, 2026-11-19 — plan [P7b Library overlays](superpowers/plans/2026-11-18-v2-p7b-library-overlays.md).)* Items 3, 4, 5
(list rows) and 7 are built as static compositions on fixture props and measured against the
design contract with positions; `/v1` wiring is plan P6b. Where they settle what is written above:
the ⚑ predicate is `features/filters/filters.ts` (an unmeasured model fails an active TRIANGLES
group); the active-filter bar's overflow is measured — the chips that wrap are offered under
`+N more ▾`; the bulk bar's tag buttons are never disabled for an empty name (pressing one says
why and puts focus in the field), and a tag intent carries only the identified assets; list rows
are 38 px and carry the card's pick box over their thumb, write the status in full
("Unidentified"), and draw their rings inside the row. The view toggle has three stops (⊞ ☰ 📁) since 2026-11-23 — the third is the Folders view, below.

**Pagination (thumbnail views):** the grid renders one page of the filtered result at a
time — a bottom pager bar shows `‹ Prev · Page x / y · Next ›` plus an **assets-per-page**
selector (50 default / 75 / 100 / Custom…, persisted in the view prefs). Only the current
page decodes thumbnails; keyboard navigation follows the selection across page boundaries.
The list view was to be exempt (rows are cheap; a single virtualized scroll) — *as built it is
paged too, and virtualised within the page* (below): a single scroll over keyset cursors and a
total that may be a lower bound would have to accumulate pages client-side, which the pager does
not need.
*As built in the web UI (v2 plan P6 Task 6.8):* pages are `query_assets`' keyset cursors — Prev
walks back along the cursors of the pages already seen — and Custom… is a number field in the
bar (1–500). Keyboard navigation crosses a page boundary *(2026-11-23,
[bug sweep 1](superpowers/plans/2026-11-23-v2-bug-sweep-1.md))*: → on the page's last card or ↓
on its last row steps to the next page and the lead (and focus) lands on its first card; ← on the
first card or ↑ on the first row steps back and lands on the last. Only when the pager has that
page and none is on its way; Shift (extending the pick set) and Home/End stay on the page. *The list is virtualised
(2026-11-23, [Folders view plan](superpowers/plans/2026-11-23-v2-folders-view.md)):* it draws
only the rows in view of its scroller, eight rows either side, each at its own place on a track as
tall as the page — plus the tab stop and the row focus is on, wherever they are — so the keyboard
never loses its place (End reaches the last row, and focus moving there scrolls it in) and the
grid still says `aria-rowcount` / `aria-rowindex` for the whole page. The grid of cards is not
virtualised: one page bounds it, and only that page decodes thumbnails. *Large results (2026-11-23, owner decision:
approximate totals are fine):* past 10,000 matches the engine stops counting and says so
(`query_assets` `total_is_lower_bound`); the count reads `10000+ assets · …`, the active-filter
bar `10000+ of N shown`, and the pager `Page x / y+`, where `y` is never fewer than the pages
walked plus one while another follows. A search's count is always exact.
*Drawn 2026-11-25 ([designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §21) and built to the
drawing ([conform 6](superpowers/plans/2026-11-25-v2-conform-6.md) §3; contract states
`library+paged`, `+exact`, `+last`):* the strip sits under the result on its hairline, 8 / 16 px
of padding, its controls 12 px apart — the assets-per-page choice at its left (its face
`100 per page ▾` over the native select), `‹ Prev · Page x / y · Next ›` centred, the page line in
mono, the end that cannot move at 35 %. **It is drawn only past one page**, in the Library as in
Favorites and the Trash: a result one page holds has nothing to step, so its page size is the one
stored in the view prefs.

*(Drawn in the prototype 2026-11-23 — plan [designs 1](superpowers/plans/2026-11-23-v2-designs-1.md) §6; states `library+folders`, `library+folders+pack`: the third stop is 🗀; the tree, breadcrumb and tiles as below; the narrow fold is not drawn. Built to the drawing 2026-11-25 — plan [conform 3](superpowers/plans/2026-11-25-v2-conform-3.md) §1.)*

**Folders view** (the view toggle's third stop, 📁 — DESIGN-GUIDELINES §7 "Browse views"; owner
decision 2026-11-19: the stop arrives with the view; built 2026-11-23,
[plan](superpowers/plans/2026-11-23-v2-folders-view.md)). The Library's body becomes two panes:
- **The tree** (244 px, left, under FOLDERS): **All libraries** — the top is a place, and the tree's
  first row, closing which hides the libraries; not drawn while the sidebar's library facet holds
  the view to one library — then the libraries, and under each one opened its folders, each with how
  many assets are at or under it (`library_folders`, one level at a time; a level past 200 folders
  ends in **Show N more…**). An in-pack or extracted asset is under its pack's name, so a library
  of packs is browsed pack by pack. It is an ARIA tree (the APG pattern): one tab stop; ↑ ↓ by one
  visible row, Home / End; → opens a folder or steps into an open one, ← closes it or steps out to
  its parent; a letter jumps to the next name starting with it; Enter / Space go to the folder, as a
  click does (the chevron only opens and closes). Each item states its level, its place in its
  level and the level's whole size (`aria-setsize`), loaded or not. In a view under 900 px wide
  (its own width — DESIGN-GUIDELINES §4, "The Folders view's tree") it folds behind a **▤ Folders**
  toggle before the breadcrumb, which opens it over the folder; Escape, a press outside or a folder
  chosen folds it again.
- **The folder** (right): a breadcrumb (`All libraries / <library> / <folder> / …`, each ancestor a
  link, the level shown bold, *Backspace goes up a level* at its end), the folder's own folders as
  tiles (the name over `N folders · M assets` — the folders directly under it that hold a match,
  then the matches at or under it; a folder with none under it reads `M assets` alone; a library's
  tile at the top counts its top-level folders — `library_folders`' `folders`, since 2026-11-30,
  [designs 7](superpowers/plans/2026-11-30-v2-designs-7.md)), then its own assets as cards — the
  grid's cards, selection, inspector, Quick Look and pager (`query_assets` `folder`). At the top the
  tiles are the libraries and no asset is listed: every asset is in one. A folder with folders but
  no assets of its own shows its tiles alone; an empty one, the Library's empty state.
- **Backspace** is up one level (§0.4). **Search** in the Folders view searches the folder's
  subtree (`subtree`), and the tree's counts follow the search and every facet. The sidebar's
  library facet keeps the tree to that library; with one library the view starts inside it.
- **Kept by the engine:** the stop (`layout: folders`) and the place (`UiPrefs.folder`) come back
  after a reload; the grid / list choice is kept beside it. What is open in the tree is not kept —
  the path to the place is opened again.

---

## 3. Identify (the appraisal workspace)

Backlog triage per DATA-MODEL §8. Arcane-tinted header:
- Cinzel title **"Appraise the Backlog"**; subtitle *"Fresh loot is Unidentified — no tags, no
  embeddings, invisible to AI search. Appraisal runs once per asset, locally."*
- Right: large mono **remaining count**.

**Appraisal is a background job, not a screen you sit on** (ADR-0008). It starts automatically after
a scan (respecting the `auto_identify` setting) and runs in the **job tray**, so the screen is a
dashboard you can walk away from:

- **Running row** (arcane): *"Running in the background — you can browse, stage and import while it
  works."* + **⏸ Pause**. Paused keeps its place (*"Stopped at 1,284 / 3,912 — nothing is lost"*) and
  **▶ Resume** continues; done collapses to `◆ All N appraised`.
- **Progress**: `done / total appraised`, throughput and an estimate over an arcane bar.
- **Queue order**, shown explicitly because it is no longer obvious: (1) what is on screen right
  now, (2) the rest of the current filter, (3) everything else, newest first. **Browsing re-orders
  the queue** — the assets you are about to want are appraised first, so the backlog stops being
  all-or-nothing.
  Implemented as an ordering the **whole** appraisal shares, not one queue's: tags, embeddings
  (text, visual, audio), metrics, previews and dependency scans all order by the same expression,
  because an asset that gets tagged and then waits behind 3,000 others for its embedding is never
  promoted and never flips on screen. The focus is a hint held in memory, never a column — it
  changes on every scroll, and a browse that dirtied rows to record where the eye is would be a
  write storm for something that stops being true the moment the user moves. It reaches the writer
  through shared state rather than an op, so browsing never queues behind a running pass, and the
  second tier is capped (500 ids) because the list is inlined into every queue query.
  Absent a focus the order is **newest first**, which is the third tier standing alone.
  *(Wired 2026-12-01 — plan [R8](superpowers/plans/2026-12-01-r8-spec-gaps.md) §3; before it,
  `Engine::set_appraise_focus` had no caller.)* The Library sends **`set_appraise_focus`** (a `Ui`
  operation, ENGINE-API §2): `visible` the cards in view of the grid's scroller, in drawn order;
  `filtered` the rest of the page — the part of the current filter the window holds. It is sent
  400 ms after the page, a scroll or a resize settles, and only when it changed; other screens
  leave it as it was. Tier 2 is the page, not the whole filter: the engine is not asked to resolve
  a query for a hint.
- **Where the backlog is**: one row per Library Source (name + a slate bar + remaining count) with
  its own **✦ Appraise** — a source or a pack is the unit people think in, not "all 3,912".
- Any single asset jumps the queue with the per-card **✦** (§2.5); it returns Identified in place
  with the shimmer.
- Grid shows the **session set**: everything still Unidentified **plus** assets identified this
  session (so results don't vanish as they flip). Cards are the §2 card minus stage/import actions
  (identification first). Each flip: tags fill in from the tagger, status gem `? → ✓`, shimmer.
- Per-asset identify: the inspector's **✦ Identify now** (§13) runs one asset.
- **Empty state** (backlog clear, nothing this session): verdant diamond ✓ + Cinzel *"Backlog
  clear"* + *"Every asset is appraised and searchable."* + **Go to Library →**. A toast also fires
  when Identify-all drains the backlog.
- Engine: `identify_asset` per IDENTIFICATION-AND-SEARCH §3 tiers; the run is a cancellable job
  (jobs/toasts per DESIGN-GUIDELINES §7). **Auto-identify new files** (§11.2) feeds this screen.

*(v2 web UI, 2026-11-20 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
Built on `identify_progress` (the count, the per-library lines, the running pass),
`identify_backlog` (all, or one library's), `identify_asset` (the inspector's ✦ Identify now, the
context menu), `cloud_run_estimate` (asked before every run: a run that would be billed is a
question first) and `query_assets` with `statuses: unidentified`. The **session set** is that
page followed by the assets that were on it since the screen opened and are no longer — each read
back by `asset_detail`, so a flipped card shows its new tags and status, and is dropped if it was
removed. Cards are the Library's without the stage button; the grid is one tab stop.
**What the engine cannot do yet is drawn, disabled, with its reason in words**: ⏸ Pause / ▶ Resume
(no operation — each switches on when its operation is in the generated catalog), and **Stop**
when the pass's job is not cancellable. Not drawn: throughput and a time estimate (the engine
reports neither), the queue-order explanation, the per-card ✦ and the identify shimmer.

**Failed stages** ([ADR-0028](decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md);
2026-11-20). When an appraisal stage has failed for some assets — they stay in the backlog and
are not tried again until the file changes or the person retries — a warning line under the head
says how many assets and in which stages (`identify_progress.failed_assets`, `.stage_failures`:
*"3 assets could not be fully appraised … — Visual search 3"*) with **Retry failed**
(`retry_failed_stages` with `all`). Each asset's own reasons are in its inspector (§13): an
APPRAISAL PROBLEMS section, one line per failed stage — the stage in words, what kind of failure,
the engine's reason, how often it was tried — and **Retry** for that asset
(`retry_failed_stages` with its id). Identify's context menu has no Stage, like its cards.
*As drawn (2026-11-25, designs 2 §15; built in plan [conform 5](superpowers/plans/2026-11-25-v2-conform-5.md)
§5):* the warning line is an amber band inside the head, under the last pass's bar (kept, with its
`n / N appraised`, after the pass ends — the engine keeps its counts until the next); the
inspector's section is a band per failed stage — the stage in bold, why, **Retry**; the run's row
says *Paused — what is appraised stays appraised; resume when you like.* and the head's button
reads *✦ Paused* while paused; ⚑'s chip reads **! stage failed**.

---

## 4. Packages

> **Packages vs Unity Assets** (§0.2): Packages is the aggregate view of *already-indexed* assets
> grouped by publisher → pack; **Unity Assets** manages `.unitypackage` archive *sources* (browse,
> surgical extraction, Add-to-Library pinning). FEATURES.md §4.1 / §5.

Everything you own, by **publisher → pack** (DATA-MODEL §7). Header: Cinzel "Packages" + subtitle.
One card per publisher: header row (▤ gold + name + total asset count) then a row per pack:
name · amber `N unid` outline pill (when > 0) · asset count · **◉ Stats** (→ Pack stats modal §15)
· **Browse →** (→ Library filtered to that pack). Package rows for still-packed Asset Store
`.unitypackage`s (status `discovered`) also offer **Extract** per INGESTION §2 — browse-without-
unpack stays cheap, extraction is on demand. Packs also carry a **tick box**, with an all/none
toggle on each publisher header and an **▶ Extract selected (N)** bar above the list: the ticked
packs queue and unpack **one at a time**, each through the normal job tray row (so each is
individually cancellable), and the bar shows the remaining queue with a **Cancel queue** for the
packs not yet started.

*(Shipped slice: cache discovery/validation with persisted custom roots, publisher→pack browse
straight off the download cache with pack counts + sizes, per-root "Use as library source",
per-pack Extract through the pending-package flow, the batch tick/queue described above, and —
for packs extracted this session — the `N assets` / `N unid` counts and **Browse →**. The `N unid` pill, ◉ Stats, and Browse→ need
catalog `package` rows — they land with the P2 Packages model.)*

*(v2 web UI, 2026-11-20 — plan [P7 Screens B](superpowers/plans/2026-11-20-v2-p7-screens-b.md).)*
Built on `package_overview`: a card per publisher, a line per pack with the `N unid` pill, its
count and its size, **◉ Stats** and **Browse →** (the Library on that pack). A pack whose archive
is gone says *archive missing* and offers **Retarget…** on its line (§15); one never unpacked whose
archive is there offers **Extract** (`unpack_package`, a job in the tray). **◉ Stats** opens §15's
modal: the four tiles, CONTENTS, the pack's folders (`package_tree`, collapsible), and the **Add to
Library** (`pinned`) and **Keep cached** switches; since 2026-11-22 ([P7 Screens D](superpowers/plans/2026-11-21-v2-p7-screens-d.md))
also its meta line (`publisher · licence · N exported to <project>`), TAGS IN THIS PACK and
HEAVIEST IN PACK, from `package_details`. Not built: the tick boxes and the **▶ Extract
selected (N)** queue.

**Unity Assets** (v2 web UI, 2026-11-21 — same plan): a card per pack added to the library
(`pinned`) — mark, name, `publisher · v<version>` (the publisher alone when the pack states no
version), what it mostly holds, its archive's path, `N assets · size` — with **Open →** (the pack
browser, below) and **↻ Sync** (`sync_package {package_id}`, a job: the pack's archive re-read —
read only — its new entries minted, nothing removed; ENGINE-API §2; when the job is done a toast
says `N entries · N new`, and apart how many entries the archive no longer has — kept). **＋ Add Unity packages…** is `pick_folder` → `discover_packages` (a job in the
tray) → `discovered_packages`, listed with a tick per pack — one already in the catalog unticked,
saying so — and **Add** is `import_packages`. Under the cards, ASSET STORE CACHE: the caches found
that are not a library yet (**Use as a library** → `add_source`), **↻ Sync cache**
(`sync_unity_cache`) and each cache library's state with **Check again**
(`refresh_source_health`). **The pack browser** (2026-11-22, plan P7 Screens D), behind **Open →**,
in the screen: the pack's head (**← Libraries**, its mark, name, line and path, `N assets · indexed
in place`, **↻ Sync**, **Browse in Library →**), then its archive's entries (`package_entries`)
under their folders, a tick per entry, `extracted` on those already in the workspace, and **▶
Extract selected (N)** — `extract_package_entries`, a job; the archive is only read and the pack is
not marked unpacked. A pack whose entries were never recorded says **↻ Sync** records them.
*(2026-11-22, plan [P7 Screens E](superpowers/plans/2026-11-22-v2-p7-screens-e.md), on P7 API gaps
3.)* A rail of the archive's folders (`package_entries`' `folders`, each with its entry count,
collapsible) under **All entries**; a folder narrows the list to `package_entries {folder}`. The
list is a page at a time — **← Prev · `1–500 of N` · Next →**, Next asking from the engine's
`next_offset` — and each entry carries its type's mark (`media_type`; none for a script, prefab or
`package.json`). Ticks hold across folders and pages. An entry's name shows it in a preview pane:
an image or texture entry is drawn from the archive before extraction (`package_entry_preview`),
anything else says there is no preview before extraction yet, and **▶ Extract this file** pulls
that one entry. Leaving the screen before a ↻ Sync ends does not lose its toast: the app, not
the screen, follows the job. *(2026-11-22, plan [P7 Screens F](superpowers/plans/2026-11-22-v2-p7-screens-f.md),
on [P7 API gaps 4](superpowers/plans/2026-11-22-v2-p7-api-gaps-4.md).)* Each listed entry ends with
its size and a third column — a sound's length or a picture's size (`2:41`, `2048²`), as its asset
records them, else as its payload's header in the archive said when the pack was read (M43, designs
8 §3 — so a never-extracted entry has one too) (`PackEntry.duration_ms`, `width_px`, `height_px`; empty where nothing has measured
it). A sound entry is previewed as its waveform before extraction (`package_entry_waveform`) over
the transport — **▶** plays it out of the archive (`package_entry_audio`, the entry's own bytes,
read within the waveform's bounds and served with `Range`) on the app's one player, as an
extracted sound plays; showing another entry or closing the pane stops it, and nothing is
extracted *(2026-11-23, plan [unreachable files and pack audio](superpowers/plans/2026-11-23-v2-unreachable-audio.md))*. Under **▶ Extract this file**, **⇢ Add to project** — the entry with
what it needs from the same archive (`package_entry_dependencies`: "Adds this file plus its **N
dependencies** … into <project>", "at least N" with a warning when the walk stopped at its bounds,
and a warning for references that leave the pack) — is `import_package_entries` into the active
project: a job that extracts what is not in the workspace yet and hands the assets to the ordinary
import; the app follows it, and once it is done a toast says what went to the import (*N assets
importing* — the prototype's *queued for the Unity plugin* is true only at Level 2, §16.3),
what the project already had, what was extracted, and — as a warning — what the import cannot carry
(`not_importable`, by name: a prefab, a script, an animator — the assets it uses are imported), and
each such entry's row in the list says **not importable** in amber after its name — by its GUID
(`not_importable_guids`), for the rest of the visit *(designs 8 §4; contract state
`unity+pack+added`)*; the
import's own job (`import_job_id`) is followed to its end too. While no project is active the
button is disabled and the reason is written under it. *(2026-11-23, plan
[P7 pack previews](superpowers/plans/2026-11-23-v2-p7-pack-previews.md).)* A model entry (FBX, OBJ,
GLB) is drawn from the archive before extraction too — the same `package_entry_preview`, a still
rendered as an extracted model's thumbnail is; a prefab, a script or shader, or a model in another
format says why it has no picture; a picture's line carries its import colour space ("sRGB" /
"linear") from its `asset.meta` in the archive (`PackEntry.color_space`). **A model entry the
catalog holds as an asset is orbitable before extraction** *(drawn and built 2026-11-30, plan
[designs 11](superpowers/plans/2026-11-30-v2-designs-11.md); contract state `unity+pack+model`)*:
Quick Look's orbit viewport over its still, its mesh the asset's (`asset_mesh` — its one payload
read out of the archive by the engine, verified and bounded, nothing extracted), captioned bottom
left *"drag to orbit · scroll zooms · double-click fits"* (*"still · loading the 3D view"* before;
*"still · no 3D view: …"* when it cannot be drawn, the still staying); drag orbits, right- or
Shift-drag pans, the wheel zooms, a double-click fits. An entry no asset stands for yet (a sealed
pack's, until it is extracted) is orbited the same way from its own mesh (`package_entry_mesh`,
the same pull and bounds), **untextured** — its slots keep their flat colour, as its still does —
*(built 2026-11-30, [designs 14](superpowers/plans/2026-11-30-v2-designs-14.md) §3; the drawing
is designs 11's, and the app gate measures it on the fixture's sealed Stone Cliffs)*. *(Designs 9, 2026-11-30 — plan
[designs 9](superpowers/plans/2026-11-30-v2-designs-9.md); contract states `unity+pack+prefab`,
`unity+pack+script`.)* **A prefab's hierarchy and a script's text are listed in the stage's
place**, read from the archive before extraction: a 300 px box on the pane fill inside a hairline,
scrolling both ways, under a caption in the rail heading's capitals (`HIERARCHY · 12 OBJECTS`,
`C# · 18 LINES`). A prefab (`package_entry_hierarchy`) is one 11 px mono row per GameObject or
nested prefab — its lead (`├ `, `└ `, `│ `) in the strong border's grey, its name bright, then dim
its components (`MeshFilter · MeshRenderer`, a script by its file's name) or `prefab` for a nested
one; past 500 objects the box ends `+ N more objects — the list stops at 500`. A script, shader or
text file (`package_entry_text`: `.cs`, `.shader`, `.hlsl`, `.json`, `.txt` and the rest of its
list) is its text, monospaced and read only — no highlighting — beside a gutter of line numbers;
past 256 KiB it ends `Truncated at 256 KiB — the rest is in the archive.` Nothing in the box is
run, compiled or evaluated. While it is read, and when the engine refuses it — a binary or
malformed prefab, one over 16 MiB, a file that is not text — the stage says so in one plain line,
in the engine's words. Anything else with no picture (a PDF, a `.dll`) says why, as before
(`unity+pack+nopreview` is now the readme PDF).
*(The pack browser drawn in the prototype, 2026-11-25 — plan
[designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §1; states `unity+pack`,
`unity+pack+model`, `unity+pack+image`, `unity+pack+sound`, `unity+pack+nopreview`,
`unity+pack+synced`. The drawing settles: the rail lists folders and the list entries; an entry's
type mark is the Library's diamond, none for what is not catalogued; the pane is there only while
an entry is shown; a prefab and a script say why they have no picture — the prototype's hierarchy
and code listing are withdrawn until the engine reads them from an archive.)* *(Redrawn by designs
9, 2026-11-30, once the engine reads them: the listing above.)*
*(Built to that drawing, 2026-11-25 — plan
[conform 4](superpowers/plans/2026-11-25-v2-conform-4.md) §1.)* While a pack is open the browser
**is** the screen: the Unity Assets head and the cards step aside for the pack's own head strip —
**← Libraries**, its mark, name, kind pill and archive path, `N assets · size · indexed in place`,
**↻ Sync**, **Browse in Library →** — a bar (`N ENTRIES IN THE ARCHIVE · n OF THE m LISTED
SURGICALLY EXTRACTED`, **▶ Extract selected (N)**), and the three panes edge to edge: the 290 px
rail, the entries (28 px rows; `✓ extracted` in green; size and third column right-aligned) and,
while an entry is shown, the 300 px pane — its stage, the entry's name, folder and one line of
facts, **▶ Extract this file**, **⇢ Add to project** and the note of what that brings. A sound's
position and length are whole seconds there (`0:00 / 0:21`), as the third column writes them.
↻ Sync's toast reads `↻ Synced <pack>: N entries · …`.

---

## 5. Duplicates

Review queue per DATA-MODEL §5 / DESIGN-GUIDELINES §7 — **never auto-delete**. Header subtitle:
*"Near-duplicates found across packs. Nothing is ever auto-deleted — you decide."*
**A queue, not a scrolling page.** Header carries `n / N groups reviewed` + a gold progress bar.
Left: a **group list** (280px) — one row per group (type diamond + keeper name + member count),
resolved rows dimmed with their outcome (`kept both` / `trashed 1`); `↑ ↓` moves and the list keeps
your place after every decision. Right: the group itself, in the **§13 compare pane** — reason line
(mono — e.g. `perceptual hash · 96% similar · different packs`), the two members side by side with
the **keeper** marked by a gold `★ keeper` ribbon (keeper = highest status, tie → earliest indexed),
and the same differ-is-gold stat table. Groups of three or more hold the keeper on the left and
cycle the right pane (`2 of 3 ›`) — always one comparison against the keeper, never a three-way
stare.

Actions (footer): **Keep both** (dismisses group) · **Merge tags** (union of tags onto keeper,
arcane) · **Remove duplicate** (danger outline; [ADR-0027](decisions/ADR-0027-remove-and-delete.md)'s
Remove — catalog-only, to the Trash; respects confirm-before-Trash §11.6).
Empty state: ⧉ *"No duplicates left to review."* + *"Lodestash flags byte-identical and
near-identical assets across packs. Nothing is ever deleted for you."*

*(v2 web UI, 2026-11-20 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
Built as the prototype draws it — **one card per group, stacked**, every member side by side with
the keeper marked — on `duplicate_groups` (byte-identical groups first, then near-identical ones
that are not the same members again). **Merge tags** writes each tag the keeper lacks
(`tag_assets`) and says "nothing to merge" when there is none; **Remove duplicate** is
`trash_assets` on the members that are not the keeper, through confirm-before-Trash, with Undo;
**Keep both** is `dismiss_duplicate_group` with the members drawn (a group that
changed since is refused, and said), undoable (2026-11-21). A line above the groups says
`n / N groups reviewed` once something was decided. **Not built then: the queue layout above** (built 2026-11-23, below) — the
280 px group list with `↑ ↓`, the header's progress bar, the §13 compare pane with its
differ-is-gold stat table, and the `2 of 3 ›` cycle for larger groups. Pixels follow the
prototype (ADR-0023); the queue is a design to draw there first.

*(Drawn in the prototype 2026-11-23 — plan [designs 1](superpowers/plans/2026-11-23-v2-designs-1.md)
§1; contract states `duplicates`, `duplicates+three`, `duplicates+done`.)* The drawing settles the
points above that were open:
- **Head:** the title block on the left; on the right, `n / N groups reviewed` (mono) over a
  180 px gold bar. *Reviewed* means decided — Keep both or Remove; Merge tags alone decides nothing.
- **Group list row:** type diamond, keeper name, a mono line — `byte-identical` or
  `near-identical · 96%` — and, at the end, `×N` members while open, the outcome once decided
  (`✓ kept both`, `✓ kept all` for three or more, `✓ removed N`), the row at 60 % opacity. The
  active row is the overlay fill with a 3 px gold left edge; the list is one tab stop and the row
  `↑ ↓` reached carries the focus ring inside it. After a decision the cursor moves to the next
  open group (wrapping), so the list keeps your place.
- **Pane:** ⧉ and the title — **Duplicate** for a byte-identical group, **Possible duplicate** for a
  near one — then the reason (mono). The keeper and one member side by side (160 px previews, the
  keeper's gold `★ keeper` ribbon and gold hairline), a 96 px legend column saying how the keeper
  was chosen, then one table: each member's stat rows (§13.4 per modality) plus Library, Pack,
  Status and Tags, gold where the two differ, dim where they agree, with a line counting the rows
  that differ. A larger group shows `‹ 2 of 3 ›` at the head's end and walks the members that
  are not decided yet.
- **Footer:** Keep both · Merge tags · **Remove duplicate** (ADR-0027's verb), acting on the member
  shown, and the line *"Remove is catalog-only — the file stays on disk, the asset waits in the
  Trash."*
- **Done:** the list keeps every row (dimmed, with its outcome) and the pane shows the empty state;
  with no groups at all the empty state takes the whole body.

*(Built to the drawing 2026-11-23 — plan [v2 conform 1](superpowers/plans/2026-11-23-v2-conform-1.md)
§1; the contract states measured in the gallery and on the app, the latter on `fixture-catalog
--duplicates`.)* Every decision is the engine's, so it survives a reload and reaches another window
through the change feed: **Keep both** is `dismiss_duplicate_group` with the member shown
(`member_id`: the pair is kept, the group is listed without it — DATA-MODEL §5 "Keep one member");
**Remove duplicate** is the `trash` intent (`actions.ts`) on that member, through confirm-before-Trash,
with Undo; **Merge tags** writes the member's tags the keeper lacks. What the session keeps is only
the queue's memory: a row decided here stays with its outcome until the screen is left; one that
leaves the engine's list with no decision made here (another window) goes. The pane's Library row is
each side's `asset_detail`. As built beyond the drawing: the queue lists byte-identical groups first,
then near ones, each by the bytes a removal would free; a near row says `near-identical · N%` and its
reason `perceptual hash · N% similar`, as drawn — the least alike member against the keeper, by the
hash bits the group was found by (`DuplicateGroup.similarity`, IDENTIFICATION-AND-SEARCH §8; built
2026-11-30, [designs 12](superpowers/plans/2026-11-30-v2-designs-12.md) §1); `‹ k of N ›` counts the members listed
now, so a member kept is no longer among them; a decided row under the cursor says the group is
reviewed and points at the open ones.

---

## 6. Collections

Pinned loadouts (DATA-MODEL §9 collections). Header: Cinzel title + subtitle *"…stash tabs for your
hoard. Add from any asset's inspector."* + inline **create** (name input + gold `+ Create`).
Grid of collection cards: ⟡ + name + count; strip of up to 5 member thumbs (type-color border;
♪ tile for sounds); **Browse →** (Library filtered by the collection, shown as a header chip) and
✕ delete (toast confirms *"assets untouched"*). Membership is toggled from the inspector (§13.5).

*(v2 web UI, 2026-11-20 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
Built on `list_collections` (its `preview` is the thumb strip; the staging tray is left out). The
inline create submits with Enter; its toast offers **Undo** (`create_collection` is undoable). A
name the engine refuses is said under the field, in the engine's words. **Rename** is in place:
the card's name is a button — a click or F2 opens a field with the name selected, Enter commits
(`rename_collection`), Escape or leaving abandons. ✕ asks before deleting (it is not undoable) and
the toast says the assets are untouched. **Browse →** clears the Library's other constraints and
shows the collection as its one active-filter chip (`coll · <name>`), which removes it.

---

## 7. Trash

Where **removed** assets wait ([ADR-0027](decisions/ADR-0027-remove-and-delete.md): Remove is the
catalog-only soft delete, `asset.deleted_at`; Delete moves the file to the OS recycle bin).
Subtitle: *"Removed from the library — files stay on disk. Restore any time, or delete the file to
the Recycle Bin."* Table rows: type diamond · name (muted) · `library · pack · stats` (mono) ·
**↩ Restore** · **Delete file…** (danger outline; absent for an asset inside a package, with the
reason as the row's tooltip). Empty state: ⊘ *"Trash is empty."* Removed assets leave search, dup
groups, and staging everywhere, and a rescan does not bring them back. **Delete file…** always
opens the danger modal (count, "goes to the Recycle Bin", the paths on demand); a deleted asset
leaves this screen — it comes back from the OS recycle bin, not from here.

*(v2 web UI, 2026-11-19 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
Built as above, on `query_assets` with `trash` (name order, the Library's pager past one page).
The danger modal reads each file's path when it opens and sends exactly those as
`confirmed_paths`: **Delete** is not offered before they are in, **Show paths** reveals them,
Cancel has focus, and Escape returns focus to the button that opened it. What became of each file
is said — a toast for what went; the modal stays, listing each file that did not go with the
engine's reason, until closed. A row the engine would refuse (`delete_blocked`) shows *"inside a
package — no file of its own to delete"* where the button would be, with the engine's sentence as
its tooltip. `Shift+Delete` in the Library opens the same modal for the pick set, else the lead;
an asset with no file of its own is told so in a toast and no modal opens. Not built: Delete in
the inspector's overflow (the inspector has no overflow menu yet).

---

## 8. Stats

Two tabs (segmented in the header): **▦ Overview** and **◉ Tag Graph**.

### 8.1 Overview
- **Stat tiles** (auto-fit ≥170px): assets indexed (`sub: N libraries · M packs`) · on disk
  (gold; avg sub-line) · triangles total (violet; model count) · identified % (amber while
  Unidentified remain, verdant at 100%).
- **SIZE BY TYPE**: per media_type — type diamond + label + total size, proportional type-color
  bar, mono meta (models: count/tris/avg; sounds: count/total runtime; images: count/avg size).
- **DISK WEIGHT BY PACK**: per pack — name + count + size + gold bar scaled to the heaviest;
  row click → Pack stats modal.
- **HEAVIEST ASSETS**: top 5 by size — tier badge + name + `library · pack — description` + stats;
  click selects in Library.
- **INSIGHTS**: generated advisory rows (accent glyph + message + action link), including at least:
  Unidentified backlog (→ Identify), open dup groups (→ Duplicates), heaviest model's share of
  total tris (→ View), heaviest pack's share of disk (→ Browse), traits teaching the identifier
  (→ Vocabulary, Traits tab).

*(v2 web UI, 2026-11-20 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
The Overview is built on `library_stats`: the four tiles, SIZE BY TYPE (grouped as the type tabs
group `media_type`; a group with nothing in it has no row), DISK WEIGHT BY PACK, HEAVIEST ASSETS
and INSIGHTS. A pack's line opens the **Library on that pack** (the Pack stats modal, §15, is not
rebuilt yet); a heaviest asset opens the Library searched to its name, with it selected; an
insight goes where it says. Insights drawn: the backlog, duplicate groups, the heaviest pack's
share, the traits teaching the identifier. The header's **▦ Overview · ◉ Tag Graph** toggle arrived
with §8.2 (plan P7 Screens E). *(2026-11-30, plan
[designs 8](superpowers/plans/2026-11-30-v2-designs-8.md) §1–§2.)* The model with the most
triangles is an insight of its own, after the duplicate groups as the prototype orders them —
"<model> alone is N% of all triangles in the library.", its ⬡ mark and **View →** in the model
colour; View → opens the Library on it, selected, as a heaviest asset does (`library_stats`'
`most_triangles`: the model, its triangles and its share, found in the scan that sums the
per-type figures; absent when no model has a triangle count). A heaviest asset's line is
`library · pack — description` when the asset has a description (`heaviest_descriptions`, its
first 160 characters; the line ellipsizes), `library · pack` when it has none.

### 8.2 Tag Graph
Full-bleed force-directed canvas of the identified library: **gold tag nodes** (radius ∝ usage,
labeled), small type-colored asset nodes, slate edges (asset↔tag), **dashed arcane edges** for
dependency links (model → texture, from `asset_relationship`). Interactions: scroll = zoom
(0.4×–3×, zoom widget top-right with reset), drag a node to untangle (pinned while held), hover
highlights + labels, **click a tag → Library filtered to that tag; click an asset → its inspector**.
Legend bottom-left; header shows `tags · links · assets` counts. Amber footnote when Unidentified
exist: *"? N Unidentified assets have no tags yet — they're not in the graph."*

*(v2 web UI, 2026-11-22 — plan [P7 Screens E](superpowers/plans/2026-11-22-v2-p7-screens-e.md).)*
Built on `tag_graph`, read while the view is shown: the gold tag nodes (the prototype's radius,
glow and label), an edge per pair of tags on one asset (`links`), scroll and the widget zoom
0.4×–3×, a node dragged is held while the rest settles, a tag pressed opens the **Library filtered
to that tag**; the head's line is `N tags · N links · N assets`, the footnote `unidentified`. At
most the 160 most used tags are drawn. Keyboard: the canvas is one tab stop (a listbox naming
every tag); arrow keys walk the tags, Enter searches the one walked to, + − 0 zoom.
*(2026-11-22, plan [P7 Screens F](superpowers/plans/2026-11-22-v2-p7-screens-f.md), on
[P7 API gaps 4](superpowers/plans/2026-11-22-v2-p7-api-gaps-4.md).)* The asset nodes are drawn from
`tag_graph`'s `assets` (each with its `media_type` and tags; at most 400, those carrying the most
tags): a small node in its type's colour, a slate edge to each of its tags that is drawn, its name
while hovered; the dependencies between two drawn assets (`dependency_edges`) are dashed arcane
edges; there are no tag-pair edges then. The head's links count the asset↔tag edges and those
dependencies. An asset pressed — or walked to (the arrow keys walk the tags, then the assets) and
Enter — opens the **Library on it, selected**. An asset none of whose tags is drawn is left out, and
the canvas's label says how many of how many (DEVIATIONS, `stats`).

---

## 9. Traits (Traits & Mapping)

> Nav label is **Traits** (matching the prototype); this screen still hosts both the Traits and
> Mapping tabs — "Traits" is the destination name, Mapping is a tab within it.

**One screen, two tabs** (header segmented control, same pattern as Stats §8): **❖ Traits** — the
vocabulary you tag with — and **⇢ Mapping** — the rules that interpret tags into canonical
categories. Both sides of "what do my words mean here" live together; raw tags are never modified
by either. Sidebar destination **Vocabulary** (`ls-nav-traits`; `ls-nav-mapping` becomes the
Mapping **tab** glyph). Deep links land on a tab (e.g. Stats' "Trait library →" insight → Traits).

### 9.1 Traits tab

The user's tagging vocabulary, and the human side of AI-PIPELINE §6.
**⚖ Resolution:** "Traits" is the user-facing evolution of the Tag manager (DESIGN-GUIDELINES §7):
a **trait** is a `tag` row promoted to first-class with `scope`, `usage_note`, `teach`, `color`,
`icon` (DATA-MODEL delta, §20). Free-form tags keep working underneath.

- Tab subtitle: *"Your own tagging vocabulary. Traits marked ✦ teaching are fed to the
  identifier — future scans tag with your words, not just its own."*
- **NEW TRAIT** card: name input (normalized: lowercase, spaces→dashes; dup-guarded) · **applies
  to** scope pills (`any / model / sound / image` — extend with the remaining media types as their
  taggers land) · **⚙ advanced** reveals the **USAGE** field (*"when should this trait apply? The
  identifier reads this during scans."*) · gold **+ Add trait**.
- **Trait cards** (grid ≥300px): colored chip (icon + name) + scope label + `N tagged` count;
  italic usage quote; **✎ style** expander (6-color palette + 8-glyph icon picker); **✦ teaching
  identifier / ⏸ paused** toggle (toasts explain the effect); **⌕ find tagged** (→ Library query);
  ✕ delete (*"existing tags on assets are kept"*).
- **✦ PROMOTE EXISTING TAGS**: chips for tags already in use (manual ones, or AI tags with ≥2 uses)
  not yet traits — one click promotes (`+ label · count`).
- **Teaching contract**: traits with `teach=1` are injected into the identifier's vocabulary/prompt
  (per-modality by scope) so future `identify_asset` runs can emit them (AI-PIPELINE §6);
  paused traits are excluded but keep their existing tags.

---

### 9.2 Mapping tab

The controlled-vocabulary editor over DATA-MODEL §4 (taxonomy / category / alias / rule /
`asset_category`). Not in the prototype — specced from DESIGN-GUIDELINES §7 ("two-pane: raw
tags → categories tree, rules between") and the §4 workflow (tab stubbed until built).

- **Tab header row**: subtitle *"Rules that sort messy tags into your clean categories — swap
  whole vocabularies without touching a single tag."* Right: **taxonomy switcher** (select +
  `● active` marker — multiple taxonomies coexist, one active), `v<version>` (mono),
  **+ New taxonomy** / **Import starter pack**.
- **Left pane — RAW TAGS**: the live tag vocabulary with usage counts and a search box (same data
  as the Traits tab, read-only here; traits show their chip styling). Rows show which category the
  active taxonomy currently maps
  them to (dim `→ Environment/Foliage`) or an amber `unmapped` pill. **Drag a tag onto a category**
  (right pane) to create an `exact_tag` rule; drop with `Alt` to create an **alias** instead.
- **Right pane — CATEGORY TREE**: the hierarchy (`path`-materialized), expandable rows with
  per-category mapped-asset counts. Row actions: rename, add child, delete (assignments cascade;
  confirm). Selecting a category opens its **detail card**:
  - **ALIASES**: chips (✕ to remove) + add field.
  - **RULES**: one row per `mapping_rule` — match-type badge (`exact_tag · alias · regex ·
    glob_path · media_type · embedding_knn`) + mono pattern + priority (editable number, lower
    wins) + min-confidence + enable toggle + ✕. **+ Add rule** opens an inline form; `embedding_knn`
    rules pick seed assets via a mini asset-picker ("near these examples").
- **Footer bar — apply pipeline**: **Preview** runs a dry-run (*"would assign 1,204 assets · 37
  conflicts · 12 pinned overrides untouched"*) with a diff list (asset, old → new category, winning
  rule); **Apply** materializes `asset_category` rows (`assigned_by='rule'`), bumps
  `taxonomy.version`, toasts what the run did (`MappingApplied`: assigned · hand-set kept ·
  unmatched, and apart the rules this build skips — `regex`, `embedding_knn`). An `exact_tag`
  rule's pattern is the tag as the catalog stores it, `<namespace>:<value>` (`free:rock`); the
  rule form adds the namespace of the tag in use by that name (`free` when none is); the engine
  stores any bare pattern that way too, and M38 rewrote the rules an earlier build wrote
  (ENGINE-API §2 `add_rule`). Conflicts resolve by priority then confidence; **pinned (manual)
  assignments always survive re-runs** and show a small lock glyph wherever they render.
- **Manual assignment** happens in the asset **inspector** (§13): a CATEGORY row under TRAITS —
  current category chip(s) + a picker; manual picks write `assigned_by='manual', is_pinned=1`.
- **Search integration**: categories appear as a facet group in the sidebar once a taxonomy is
  active (`asset_category` pre-filter, IDENTIFICATION-AND-SEARCH §5A); `apply_mapping` is the
  agent-plane equivalent (MCP surface).

---

*(v2 web UI, 2026-11-21 — plan [P7 Screens B](superpowers/plans/2026-11-20-v2-p7-screens-b.md).)*
Built: the two tabs as a control at the head's end. **Traits** as §9.1 on `list_traits`,
`upsert_trait`, `update_trait`, `demote_trait` — NEW TRAIT (normalised name; a name that is
already a trait is refused under the field before anything is sent, because `upsert_trait` would
take it as an update), the cards (teach toggle, find tagged → the Library searched to the name,
✎ style's six colours and eight glyphs, ✕ asks first), PROMOTE EXISTING TAGS (the person's own,
or the identifier's used at least twice). **Mapping** on the taxonomy, category and rule
operations: the switcher (`● active`, `v<version>`, make active, + New taxonomy, delete after
asking), RAW TAGS with the category an enabled exact-tag rule sends each to (or `unmapped`), the
category tree (top level or under the chosen one, rename in place, delete after asking), the
chosen category's rules (add with match type, pattern and priority; delete), and **Apply**.
Not built: drag a tag onto a category, aliases, a rule's enable toggle and editable priority,
`embedding_knn`'s example picker, Preview's dry run, Import starter pack, the sidebar's category
facet and the inspector's CATEGORY row.

*As drawn (2026-11-25, designs 2 §14; built to it in plan
[conform 5](superpowers/plans/2026-11-25-v2-conform-5.md) §4):* the tab's rows are the screen
body's own; the switcher is a face (the name, `● active`, ▾) over a native select; the two cards
are 1 : 1.4; RAW TAGS lists every tag, most used first, in a list that shows 14 rows and scrolls;
the tree is depth first with each category under its parent and siblings in the order they were
made (not by name), its label a pill gold-outlined while chosen; the chosen category's RULES and the
add-rule form sit under the tree, inside its card; Apply is the foot's call to action.

---

## 10. (merged into §9)

Traits and the Mapping editor share the single **Vocabulary** screen (§9). Number reserved so
later sections keep their references.

---

## 11. Settings

Scrollable single column (max 760px) of section cards (DESIGN-GUIDELINES §7 "Settings" groups —
this section is the authoritative expansion). Header subtitle: *"Sources, the identify profile
matched to your hardware, the preview cache and extracted packs, and the live engine bridge."*
(§11.6's two cards; it read *storage caps* until designs 5.)

### 11.1 WATCHED SOURCES
Row per `import_source`: status dot (dimmed when paused) · name + mono path · meta (`N packs ·
auto-detected / folder / watched`) · **⊘ blacklist chip** (`N excluded`, amber when non-empty;
expands the panel) · **enable toggle** (pause/resume watching — paused sources stay cataloged but
stop scanning). Expanded blacklist panel: excluded chips (folder amber / asset red diamond, ✕ to
remove) + input + **⊘ folder** / **⊘ asset** add buttons (DATA-MODEL §10 per-source blacklist).
Header: **+ Add source** (folder picker; Asset Store cache is offered via auto-detect).

**Source state is three-valued** — `available · paused · unavailable` (`import_source.state`,
DATA-MODEL §1). Adding a folder that does not exist is already refused; a source whose root goes
away **after** indexing (external drive unplugged, folder moved, pack uninstalled) is the normal end
state for this product, which only ever points at files it never moves. It is checked on library
open and after every scan — one `is_dir` per source **root**, never per asset, off the UI thread
with a timeout, defaulting to `available` while pending (a false "unavailable" flash on every open
would be worse than the gap it closes). A single missing file is a per-asset fact and never marks
the source.

While a source is unavailable the catalog stays fully browsable — search, facets, stats, stars and
traits all still work, which is the point of an index:

- **Banner** (once, top of the Library, dismissible for the session): `✕ <name> is unavailable — N
  assets are still listed, but their files cannot be reached.` + declared path (mono) + **Relink…**
  *(Drawn and built 2026-12-01 — plan [R8](superpowers/plans/2026-12-01-r8-spec-gaps.md) §2; state
  `library+unavailable`: the danger band — the config notice's tone — over the Unidentified nudge,
  one per unavailable library, its ✕ dismissing that library's for the session. **Relink…** opens
  Settings → WATCHED SOURCES, as Quick Look's **Relink library…** does. Before R8 nothing showed
  an unavailable library but its cards' plates.)*
- **Sidebar facet** (§0.2): the diamond becomes a red `✕` and the row dims — shape, not colour alone
  (DESIGN-GUIDELINES §9). The row still selects; filtering to an unavailable library is legitimate.
- **Cards / rows** (§2.5): the artwork becomes a stated `file unavailable` plate rather than a broken
  image; `⟡` goes inert but stays focusable and explains itself — staging a file the import would
  skip is a promise the tray cannot keep. Everything the catalog knows still reads.
  **`⤢` stays live** (narrowed 2026-08-22, shipped D7b): it is the route to the Quick Look panel
  below, which carries the declared path and **Relink**, and is the one useful action left on an
  unreachable asset. An inert `⤢` beside a live double-click on the same card is a contradiction,
  and it would leave the panel this section specifies reachable only by accident. The Inspector's
  **⇢ Add to project** follows `⟡`, not `⤢`.
- *(The plate, the row's ✕ and Quick Look's panel drawn in the prototype 2026-11-23 — plan [designs 1](superpowers/plans/2026-11-23-v2-designs-1.md) §10; states `library+missing`, `quicklook+unreachable`; the stripes are `--grad-hatch`.)*
- **Quick Look** (§14): an honest panel over the hatched stage — *"This file isn't reachable"*,
  `library · pack` and why (an unavailable library says when its folder was last there; a missing
  file states no time — a scan does not record one), the declared path with **⧉ Copy path**, and
  the way back: **Relink library…** for an unavailable library; for a single missing file (below)
  **⌕ Locate…** beside it, with a line saying which is which. Stage and Import are inert there by
  shape — struck through — with the reason. *(Built to the drawing 2026-11-25,
  [conform 3](superpowers/plans/2026-11-25-v2-conform-3.md) §5.)*
- **Staging / import** (§16.2): refuse out loud and partially — *"3 of 6 staged assets are
  unavailable — the import skipped them"*. The ones that imported are not rolled back; the ones that
  did not stay staged.
- **Never** auto-remove, auto-trash or purge on the next scan. The non-destructive invariant covers
  absence too.

**Relink panel** (expands from an unavailable row): declared path, **Choose…** for the new root (in
v2 the folder dialog; where the app has none — `pick_folder` `503` — a field under the row takes the
folder's path, and **Count matches** asks the same count), and
a **match count shown before committing** — *"◆ 4,198 of 4,206 files matched by relative path — 8
would stay unavailable"* — then **Relink N assets**. A relink that would strand half the library is
a thing you see first.

A relink is a **rename, not a re-scan**: `asset_file.rel_path` is relative by definition
(DATA-MODEL §2), so every row keeps its identity, tags, stars, status and import history. Only two
things hold an absolute path and both are rewritten — `import_source.root_path` and the
`package.package_path`s beneath it. A pack that does **not** sit under the declared old root is left
exactly as it is rather than re-anchored to a guess: it then reads as unavailable, which is true.
The count walks both location kinds, because counting only one lies — a loose file resolves as
`<new root>/<rel_path>`, an in-pack asset resolves through its **archive** (memoised per pack, so
thousands of entries cost one `stat` per pack rather than one each). Assets already extracted into
the workspace cache are outside both numbers: moving the root does not move them.
The Library banner's **Relink…** and Quick Look's **Relink library…** both navigate *here* rather
than opening a second copy of the panel — one place commits the change.

**Missing files** (v2, 2026-11-23). A single file a scan could not find is a per-asset fact
(`asset_file.missing`, DATA-MODEL §6.1): the row stays — tags, history and all — and is **drawn in
the Library like an unavailable library's assets** (since plan
[unreachable files and pack audio](superpowers/plans/2026-11-23-v2-unreachable-audio.md); before it, Settings only): the card's
`file unavailable` plate, the inert actions, and Quick Look's panel with **Locate…**, which runs
the same flow as Settings' row. The summary says so (`AssetSummary.unreachable`: `missing`,
`library_unavailable` for an unavailable library's file or archive, or — since 2026-11-30 —
`archive_missing` for an asset still inside a pack whose `.unitypackage` is gone, which Quick Look
answers with **Retarget…**, §14; a pack's extracted copy in the workspace is reachable either way)
from what the catalog knows, and one look per pack's archive — never a look at the disk per
asset. Exact and near duplicates and a rescan's skip list keep to files that were found. A scan follows a moved file by itself when its bytes single out where it went; what
it leaves missing is what it could not decide (byte-identical files moved together, a new place
that became an asset of its own, a move nobody scanned). The source's line says how many
(`SourceRow.missing`) in an amber **`N missing`** chip that opens them, by path (`missing_files`),
each with **Locate…** — the file dialog (`pick_file`), or where the app has none (`503`) a field
for the path of the file or the folder it is in now (focused as it opens; **Check** beside it). The engine's **verdict is shown before
anything is written**, in the field's place — **Close** or **Cancel** takes it away, and Locate… asks again — (`relink_asset_preview`; the file is hashed as heavy work, so a very large
one may answer "still reading" first — **Check again** gets the verdict, the hash being kept): the
file must be inside the asset's own library and hold **the bytes it was catalogued with** — identity follows content (ADR-0025). Only then is
**Relink** offered (`relink_asset`, judged again as it writes): the same asset at the new path,
keeping its id, tags, favourite, collections, import records and history. A path an untouched
duplicate holds is taken over (its entry removed, as a scan's take-over does); anything else is
refused with its reason — other bytes ("a different file is a different asset"), another library,
outside every library, a path held by an asset with data of its own, an asset never read, one in
the Trash or a pack, a library that is itself unreachable (relink the library above). A library
moved as a whole is the library relink above; a sub-folder moved inside it is followed by a Rescan
when its files' bytes single out where they went — and, by hand, by the folder's own relink:
**A folder of missing files** (designs 12 §2). The panel lists a folder's missing files together,
the folders in the order their first file is listed; a folder holding two or more of them (never
the library's own folder) gets a well of its own before its first file — `Frames/`, its path and
`N missing files` — with **Locate folder…**: the folder dialog (`pick_folder`) or, where the app
has none, a field for the folder's path (**Check**). The engine's **verdict on every missing file
under that folder, at any depth, is shown before anything is written**, in the field's place
(`relink_folder_preview`): each looked for at the same place under the chosen folder and judged as
one file's Locate… judges it — *"2 of 3 missing files under FantasyUIKit/Frames are in
FantasyUIKit/Frames_v2 with the bytes they were catalogued with — each keeps its tags, favourite,
collections and history. 1 would stay missing: a different file. Nothing on disk moves."* Only when
one or more match is **Relink N files** offered (`relink_folder`, judged again as it writes): those
are relinked **in one step**, each the same asset; the rest stay missing, untouched, each still
with its own Locate…. None matching is amber with **Close** alone.
Non-destructive: no file is moved, renamed or written. No relink offers **Undo** — each
records where the files are, which an undo could only make false again (DATA-MODEL §6.1 "A relink
is not undoable"); a wrong one is answered by relinking again.
*(Drawn in the prototype 2026-11-25 — plan [designs 2](superpowers/plans/2026-11-25-v2-designs-2.md)
§7; states `settings+missing`, `settings+missing+locate`, `settings+missing+verdict`,
`settings+missing+refused`. The drawing settles: the chip sits before the exclusions chip; the
verdict takes the path field's place in the file's well; a refusal is amber with **Close** alone —
no Relink is drawn where the bytes differ.)* *(The folder's well drawn 2026-11-30 — plan
[designs 12](superpowers/plans/2026-11-30-v2-designs-12.md) §2; states `settings+missing+folder`,
`settings+missing+folder+verdict`: the folder's well is a file's well — the red ✕, `Frames/` in
bold, its path and count dim and mono, **Locate folder…** at its end — before its first file, 6 px
above it.)*

*(Shipped interim: watching is real but **library-wide**, not per source — a **SOURCES ▸ Watch
sources for changes** checkbox (`AppConfig.watch_sources`, default on) drives one `notify` watcher
over every open root, debounced 1 s, rescanning only while the library is idle and at most once
every 30 s. The per-source pause toggle here needs `import_source.watch_enabled` (DATA-MODEL §2) to
be read by the app, which lands with the Sources-manager card.)*

### 11.2 IDENTIFY PROFILE
Three selectable tier cards — **Integrated / Balanced / Dedicated GPU** — each naming its model set
and preview quality. **⚖ Resolution:** tiers bind to the real per-GPU model sets in
[`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md) (the prototype's "TagNet-M" etc. are placeholders);
any cloud-verify step exists **only** when cloud AI is opted in per modality (AI-PIPELINE §5 —
local-first invariant). Picking a tier also sets on-screen quality (§11.3) to its recommendation.
Below: **Auto-identify new files** toggle — watched-source drops run `identify_asset`
automatically instead of only landing in the backlog.
Between the tiers and the toggle, **LOCAL MODELS** (v2, `models_status`; drawn 2026-11-25, plan
[designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §3, states `settings+models…`): the
device and the models folder, a well per model — *installed* or *not downloaded · about N MB* with
**Download** — and **Remove models…**, which asks first (the destructive confirm: Cancel focused,
the danger answer an outline). While the library is re-done for an installed model (after a model
change or its first install, [ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md))
its line reads *installed · re-indexing N assets for this model · about N MB* (`ModelRow.reindexing`;
the same line, type and colour — words beyond the drawing, design/DEVIATIONS.md). The v2 build has one CPU model set, so the tier cards are drawn and
not built; the models block is what it has.

### 11.3 ON-SCREEN QUALITY
Low / Medium / High tiles (fast·pixelated / balanced / sharp·heavier GPU). Grid-only; **Quick Look
always renders full detail**. Changing it re-renders grid thumbnails (toast).

### 11.4 FILE-SIZE LABELS
The S/M/L/XL thresholds (already implemented — `SizeTiers`): draggable 3-handle track over colored
segments, numeric S→M / M→L / L→XL fields, editable cap, **Reset defaults**
(1 / 4 / 8 MB, cap 10 MB). Invariants: 128 KB step, ≥128 KB gap, cap ≥ XL + 128 KB. Legend chips
show live ranges. Feeds the card badge, the ⚑ FILE SIZE filter, and Stats tier badges.
*Built to the drawing 2026-11-25 ([conform 5](superpowers/plans/2026-11-25-v2-conform-5.md) §6):*
each handle is a slider (← → by 128 KB, PageUp / PageDown by 1 MB, Home / End) as well as a drag;
a drag, a key, a field or the cap commits the thresholds already within the invariant (on the
128 KB step; a boundary moved up pushes those above it, one moved down stops 128 KB over the one
under it); XL's legend chip has no upper end (`8 MB+`), as ⚑'s chip — the cap only ends the
drawing.

### 11.5 MODEL CONTEXT PROTOCOL
Status pill (`● listening · 127.0.0.1:<port>` verdant / `○ offline`). Body: **Enable MCP server**
toggle. **⚖ Resolution vs prototype:** this card controls the **optional Streamable-HTTP
transport** of the one MCP server (MCP-AND-ENGINES §2; stdio needs no config and no token). When
enabled: **ENDPOINT** (`http://127.0.0.1:<port>/mcp`, ⧉ Copy) on a **stable configurable port
(default 4319)** — distinct from the engine API's ephemeral port; **ACCESS TOKEN** (mono, ↻
Regenerate rotates it; **kept until regenerated**, not per session — see *Shipped* below);
**ALLOWED ACTIONS** — a
**literal per-tool allow-list** (card 178, **superseding** the earlier three-permission-group
resolution): one toggle per real agent tool from the canonical inventory — the operation catalog's
`Agent` operations (`lodestash_protocol::OPERATIONS`, as `agent_tool_names()`): `get_server_info`,
`search_assets`, `semantic_search`, `get_asset`, `get_asset_preview`, `find_similar`,
`list_packages`, `export_asset`, `get_job_status`, `cancel_job` and the rest; the list is whatever
the catalog declares. **Default: every tool enabled** — a fresh install
behaves exactly as before, and the user switches tools **off**. A disabled tool is gated on **both**
planes at once: REST answers `403 tool_disabled`, MCP refuses the tool — because the MCP server
forwards every tool to that REST route, and the route consults one allow-list (`ServerState::allows`,
reading the engine's config on every request), which is what keeps the gate MCP↔REST 1:1 rather
than two lists that can drift. Persisted as `config.mcp_disabled_tools` (the names switched
off). Side-effecting export/import stays **additionally** confirm-gated per call server-side
(MCP-AND-ENGINES §5): the allow-list decides whether an agent may call a tool at all (a switched-off
tool stays in MCP's `tools/list` and is refused at the call — MCP-AND-ENGINES §2); the approval
modal still gates each mutation. The REST-only `…/file` byte route carries no tool name and is never
on the allow-list — it is always reachable behind the auth token.

**Shipped 2026-11-22 — ALLOWED ACTIONS**
([plan](superpowers/plans/2026-11-22-v2-p8-mcp-allowed.md)). Under the server's fields, **ALLOWED
ACTIONS · N of M on**: one row per agent tool as the engine lists them (`list_agent_tools`, the
catalog's order) — the tool's name in mono, its MCP description followed by what it does to the
library (reads only · changes the library · starts a job · waits for your approval), and its
switch. Flipping one is `set_agent_tool` (one tool per write; the person's session only), saved to
`config.mcp_disabled_tools`, announced on the change feed and applied from the next agent call —
stdio, HTTP or REST alike. The section is shown **whether or not the HTTP server is on**, since
the switches govern every agent transport, stdio included. Defaults: every tool on. Where this
differs from the prototype: DEVIATIONS.md, `settings+mcp`.
**◇ Read-only** (2026-12-01, [R14](superpowers/plans/2026-12-01-r14-agent-safety.md);
ADR-0039 §7; contract state `settings+mcp+readonly`) sits at the end of the heading's line: one
press switches off every tool whose **catalog effect** is not a read — *changes the library*,
*starts a job*, *waits for your approval* (`list_agent_tools`' `effect`, never a hand list) — and
leaves every read as it is, on or off. It is one `update_settings` write of
`mcp_disabled_tools`; its toast (*Read-only — switched off N tools that change the library; reads
stay as they were*) has **Undo**, which writes the list back as it was. Once every such tool is
off it is inert — struck through at 35 %, its reason (*Every tool that changes the library is
already off*) its tooltip.

**Shipped 2026-11-22 — the server's switch, port and token**
([plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md)). **Enable MCP server**
(`mcp_http_enabled`) runs `lodestash-mcp --http <port>` as the app's child and stops it; the port
(`mcp_http_port`, 1024–65535) is a field of its own. The pill and a status line say what the
server is doing — `● listening · 127.0.0.1:<port>`, `◌ starting`, `↻ restarting` (since
2026-11-23: it stopped by itself and is started again after a growing wait — 1, 2, 4, 8, 16 s;
the line says why it stopped, when and which try, "try 2 of 5"), `✕ stopped` with its last words
(it could not start, or its tries are used up; it stays off until the person changes the switch,
the port or the token), `— unavailable` with why (no `lodestash-mcp` beside the app; a profile that
shares the person's config or handshake), `○ offline` (`mcp_server_status`; announced on the
change feed). The
**access token** is the app's: minted on first need, **kept until ↻ Regenerate** (in the OS
credential store on the person's own profile on Windows; elsewhere held for the run — and when
the store will not take a regenerated token, the new one is held for the run and the old one is
cleared from the store, never left there to be loaded again on the next start), passed to
the child in its environment only, and never in a settings read, the status or a log. The card
shows it as dots until **Show** (**Hide**, **⧉ Copy**) — `reveal_mcp_token`, the person's session
only, never cached — and **↻ Regenerate** asks first, since every configured host is refused
afterwards. Under the fields, each host's registration command to copy (Claude Code, Codex; the
crate README's), which reads `LODESTASH_MCP_TOKEN` instead of carrying the token; the app registers
nothing itself. Where this differs from the prototype: DEVIATIONS.md, `settings+mcp`.

**Agent producer** (2026-12-01, [R9](superpowers/plans/2026-12-01-r9-approvals.md); drawn in
AGENT VOCABULARY, above *Tags an agent may write*): a well with a field and **Save** — the name an
agent's tag writes, reviews and proposals are credited to, as `ai:<name>` (ENGINE-API §8.3,
`agent_producer_id`). Its line says what it is credited to, or that until one is set agents cannot
write or review tags. It is checked as the engine checks it — 1–64 of letters, digits and
`. _ @ : + -`, never a name the app's own taggers write as — and a refused name is said on the line
in amber, with Save inert. Saved through `update_settings`; blank clears it.

**Shipped 2026-11-23 — AGENT VOCABULARY and FILE BYTES TO AGENTS, as drawn** (drawn in plan
[designs 1](superpowers/plans/2026-11-23-v2-designs-1.md) §3, built in plan
[conform 2](superpowers/plans/2026-11-23-v2-conform-2.md) §1; contract states
`settings+mcp+review`, `settings+mcp+remote`, `settings+mcp+nobytes`). Two sections close the
card, after ALLOWED ACTIONS, and like it they are shown whether or not the HTTP server is on — they
govern every agent plane.
- **AGENT VOCABULARY** ([ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md)) —
  *Tags an agent may write*: a three-stop control, **Open · Extend with approval · Controlled**
  (`update_settings`' `mcp_vocabulary_policy`: `open`, `extend_with_approval`, `controlled`;
  ENGINE-API §8.5, ADR-0031), the chosen stop gold, and under it one line saying what the chosen
  stop allows. A new install starts on **Extend with approval** (the stop its line calls *the
  default*); an install that predates the setting loads **Open**.
- **FILE BYTES TO AGENTS** ([ADR-0032](decisions/ADR-0032-agent-destination-consent.md)).
  Top→bottom: **Send file bytes to agents** — the master switch (`mcp_bytes_enabled`, moved here
  from ENGINE BRIDGE; *off: an agent gets metadata only — names, tags and sizes, never a preview or
  a file*); then each destination the person names (`agent_destinations`) — **Destination**: its
  name (*where the agent runs — e.g. Codex on this PC*) and **◉ Local · ☁ Remote**, with the line
  *"A label you set: Lodestash cannot see where a client runs, so this is not a security boundary.
  Marked remote, it is never sent audio."* — and a switch per modality, **Images & 3D previews**
  `visual_bytes` and **Audio** `audio_bytes`. Marked **Remote**, a destination's audio is
  withheld and its switch locked off, with *"⊘ Never sent to a destination you marked remote."*;
  nothing else about it changes (its images, its name). While the master is off, everything under
  it is inert at 60 % with the reason as its tooltip. Last, the summary — the engine's own answer
  (`agent_bytes_released`), never worked out by the card: *"● <name> (local) may receive images
  and audio."* in arcane (*An unnamed local host…* for an unnamed one; *Every agent…* with
  several), or *"○ Agents get metadata only — never a preview or a file."* dim.
  Without more, the engine cannot tell which host asks, so every agent gets only what every
  destination allows. **Own access token** (2026-12-01, [ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md);
  contract state `settings+mcp+token`, the none variant measured in `settings+mcp+remote`): a well
  under each stored destination's consents. With none, *none — uses the server's token* dim, the
  line *"Without one, this host uses the server's access token and gets only what every
  destination allows. With one, Lodestash knows it is this host."* and **+ Own token**
  (`regenerate_destination_token`). With one, the token as dots in gold until **Show**
  (`reveal_destination_token`, asked on Show and ⧉ Copy only, never cached, forgotten on Hide, a
  regenerate, a revoke and leaving the screen), **Hide**, **⧉ Copy**, **↻ Regenerate** and
  **Revoke** (`revoke_destination_token`) — the last two ask first, naming the destination — and
  the line *"Only this host holds it, so it gets this destination's consent alone. Revoke it, or
  remove the destination, and the host is refused."* A host holding it is told apart and gets its
  destination's consent alone, its own Remote label included. These stay live while the master
  switch is off (dimmed with the rest): a host's access can be taken away whatever its bytes.
  With no destination set up, one blank destination is drawn, and changing it creates the first;
  with several (the app's own — the drawing has one), each is drawn the same with **Remove** in
  its head and **+ Add destination** under them. Each change writes the whole list (the person's
  session only).
  **Defaults:** a **new install has everything off** and no destination. A profile that had
  `mcp_bytes_enabled: true` before destinations existed **carries over** as the master on, images
  and audio on, for an **unnamed** local destination, under an amber notice — *"Carried over —
  this profile sent bytes to agents before destinations existed, so images and audio stay on for
  an unnamed host. Review: say where the agent runs."* — whose **Review →** puts focus on the
  destination's name. Any change to that destination answers the notice, and so does leaving the
  name Review → focused as it is (kept as it is), or removing the destination.

### 11.6 STORAGE

**Two cards, not one** (reworked 2026-08-29). They were a single **STORAGE CAPS** card governing
two unrelated stores, and folding them together is what let three controls sit inert without
anyone noticing: `cache_extracted`, `preview_cache_cap_gb` and `auto_purge_preview_cache` were
loaded from config, written back to config, and read by nothing.

**PREVIEW CACHE** — thumbnails, decimated meshes, in-pack scratch. All regenerable from the source
asset, so it is capped and disposable: a cap slider (1–16 GB; **2 GB on a new install**, [ADR-0035](decisions/ADR-0035-the-preview-cache-starts-at-2-gb.md) — a saved cap is kept), **Auto-purge over cap**, live usage,
and **Clear preview cache**. Purge is oldest-by-mtime rather than truly
least-recently-*viewed* — reads do not touch mtime, and recording access times would mean a write
on every preview read for files that are cheap to rebuild. Applied at startup: the cache grows one
thumbnail at a time, and checking on that path would stat the whole tree per preview.

**EXTRACTED PACKS — WORKSPACE** — payloads pulled out of a `.unitypackage`. Not a cap but a
choice, per pack. **Keep every extracted pack cached** governs the sweep globally; each pack also
carries its own mark (§15, and on the Packages row). A pack that is *not* kept is still fully
searchable, filterable and previewable — its assets resolve out of the archive by surgical pull
instead of off disk, which is slower per open, not absent.

When anything in the workspace is unreferenced, the card says so in the size it would free —
*"3.55 GB is not referenced by the catalog · 1,179 folders left behind by packs that were
re-imported or removed"* — with a **Reclaim** button. It reports before it removes and appends
what went to `reclaimed.log` beside the workspace, because deleting gigabytes and keeping no
record is not something to do quietly. Below it, cached packs largest-first with their marks; a
pack whose archive has gone reads **archive missing**, is never reclaimed, and offers
**Retarget…** (§15).

**Reclaim refuses rather than guesses.** Both the size line and the sweep answer only when the
engine is Ready and the catalog can say what is still referenced; otherwise nothing is measured
(the size line stays at zero and the button disabled) and a sweep answers with the reason instead
of removing anything — "could not find out" is never read as "nothing is referenced". The sweep
also refuses while a pack is being analysed or extracted, and a file
belonging to an asset in the Trash counts as referenced ([`INGESTION.md`](INGESTION.md) §2).

*(The old text promised a workspace **cap** and a **Clear workspace** action. Neither shipped, and
neither is planned: a size cap needs last-used times the workspace does not record, and "clear
everything" is the wrong verb for a store where one folder may be a pack's only surviving copy.
Reclaim-what-is-unreferenced is the safe form of the same intent.)*

*As built 2026-11-29 ([designs 4](superpowers/plans/2026-11-29-v2-designs-4.md)):* the prototype and
the app draw the two cards, each a settings card with its caps head and a line. **PREVIEW CACHE**
(`data-settings="storage"`, where the palette's *Storage* lands): the cap, *Auto-purge over cap*,
then the *Preview cache* row (`<size> in N files`) with **Clear preview cache**. **EXTRACTED PACKS —
WORKSPACE** (`data-settings="workspace"`): *Keep every extracted pack cached*, the *Workspace* row
(the unreferenced size and folders, or *nothing to reclaim*) with **Reclaim…** behind the confirm,
then a row per cached pack, largest first, with its mark (*kept* / *evictable*) and, when its
archive is gone, *archive missing — never reclaimed* and a **Retarget…** button on the row.
Both cards wait on `storage_usage`; neither stores anything the one card did not.

*As built 2026-11-30 ([designs 6](superpowers/plans/2026-11-30-v2-designs-6.md)):* the row's
**Retarget…** is Packages' own flow (§15) — the same file dialog (`pick_file`, `.unitypackage`
only), `retarget_preview`'s GUID count, and `retarget_package` only on the person's yes — not a new
operation; where the app has no file dialog the refusal is said and nothing is counted. The
palette has a jump of its own to this card, **Settings › Extracted packs** (found by *workspace*,
*reclaim*, *extracted*); **Settings › Storage** still lands on PREVIEW CACHE.

### 11.6b Agent approval prompt (shipped; rebuilt on v2 2026-12-01)
A modal over a dimmed library, warning-bordered: **"An agent is asking to write files"**, the job's
one-line summary (`Export N asset(s) to <path>`), the reassurance that originals are only copied,
then **Deny** / **Approve**. No click-to-dismiss — the decision is deliberate. One prompt at a time,
oldest first; the window repaints itself when a request arrives rather than waiting for input.
Approving or denying raises a toast. This is the desktop half of ENGINE-API's server-side
confirmation gate.

Agent tag writes (`write_tags`, ENGINE-API §8.3, and an agent's one-tag `add_tag` — titled *…to
add a tag* — since R21, ADR-0047) wait on the same gate. The prompt lists, per
asset, that producer's current tags → the proposal, and any proposed caption, so the person
approves what will actually be written. Approving never confirms an asset.

*As built on v2, 2026-12-01 ([R9](superpowers/plans/2026-12-01-r9-approvals.md); contract states
`approval`, `jobs+waiting`, and `settings+requests`' Review…):* one prompt for the whole window,
mounted beside the screens (`ApprovalFlow`). **It opens by itself** when a request is waiting that
the person has not been shown — the oldest first — and after an answer on the next. **Review…**
opens it on one request: in the jobs dock, where a waiting row has Review… in Stop's place
(stopping a request is denying it, which the prompt offers), and in Settings → AGENT REQUESTS,
beside Deny and Approve. Its title says the kind of write (*…to write tags* / *…to review tags* /
*…to add words* / *…to write files*) with the producer it is credited to beside it in mono; then the
summary and what approving can and cannot touch. Then what it would do, as the engine works it out
from the parked request against what is stored **now** (`approval_preview`, ENGINE-API §2 — a read
that applies nothing): per asset a recessed well — its name and a mono line (its type; *replaces* /
*adds to the agent's tags*), the agent's tags as chips: kept (slate), **+** added (green), **−**
removed (red, struck) — a review's decisions the same, with each reason under them; **Description**
with the stored caption struck → the new one; *N tags from other sources stay as they are*. A
proposal lists its words (trait or category, scope, *taught to identification*); an export or import
where its files go. An asset that changed since the agent read it is said above the list: approving
would be refused, writing nothing. **Later** (focus starts on it, so a key pressed as the prompt
appears decides nothing) and Escape close it with the request still waiting; a click on the scrim
does nothing. A request put off with Later opens it by itself again only if a newer one arrives.
Approve waits for the preview — nothing is approved unseen.

**Approve cannot be clicked into** (2026-11-23, owner decision): it ignores activation for one
second after the window gains focus or becomes visible — a click or key that lands as the window
appears was aimed at whatever was in front of it a moment before. Deny is never held back
(`web/src/features/settings/focusGuard.ts`, Settings' AGENT REQUESTS). The prompt holds the same
second after it **opens** (2026-12-01): one that opens by itself as a request arrives lands under a
pointer aimed at something else, just as a raised window does (`FocusGuard.arm`).

### 11.7 ENGINE BRIDGE
Live status row (verdant dot glow when bridged): `Live — bridged to <project>` / `Bridge paused`,
sub-line `<engine> · imports sync to <dest> as you stage them`; enable toggle (paused ⇒ staged
items queue). Plus: **Confirm before moving to Trash** toggle; **Show the first-run setup screen**
toggle (binds `skip_onboarding`, same flag as §1; on, the panel opens at the next launch whose
catalog has no library — dismissing the panel turns it off).

**Shipped (interim).** The card shows what actually exists: `Listening on 127.0.0.1:<port> · API v1`
with a **Copy** button for the session token (the manual-paste flow of ENGINE-API §1), or
"Not listening" when the server couldn't start. The project/bridge status row and the two toggles
arrive with project registration (ENGINE-API §5).

*(v2 web UI, 2026-11-21 — plan [P7 Screens B](superpowers/plans/2026-11-20-v2-p7-screens-b.md).)* Built as one
column: WATCHED SOURCES (rows on `list_sources`; the watch switch; exclusions listed, added and
removed; Rescan; Relink… on an unavailable source — the folder dialog, then `relink_preview`'s
count before `relink_source`; + Add source → the folder dialog → `add_source`), IDENTIFY PROFILE
(the device, each model with Download — refused, and said, on a profile with no models folder —
and Remove models…, auto-identify), ON-SCREEN QUALITY, FILE-SIZE LABELS (four MB fields, Reset
defaults), CLOUD TAGGING (cloud tagging on/off; **Allow image bytes to leave this machine**, off
by default — ADR-0020; the endpoint, model, write-only key and per-run cap with the presets;
where the endpoint is, said before **Test**), STORAGE as §11.6's two cards (PREVIEW CACHE: the cap,
auto-purge, the cache's usage and Clear; EXTRACTED PACKS — WORKSPACE: keep every extracted pack, the
workspace's reclaimable size and Reclaim…, each cached pack),
ENGINE BRIDGE (`bridge_status`, **Confirm before Remove**, the first-run screen; agents' bytes
moved to §11.5's FILE BYTES TO AGENTS on 2026-11-23), AGENT REQUESTS (§11.6b's waiting jobs with Approve / Deny), RECENT IMPORTS AND EXPORTS
with ↩ Undo (asks first). Since 2026-11-22, MODEL CONTEXT PROTOCOL after FILE-SIZE LABELS (§11.5:
the switch, port and token; since the same day, ALLOWED ACTIONS). Not built: the GPU tiers.

*Drawn 2026-11-25 ([designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §16) and built to the
drawing the same day ([conform 6](superpowers/plans/2026-11-25-v2-conform-6.md) §2; contract
states `settings+cloud`, `+cloud+tested`, `+storage`, `+requests`):* every row of CLOUD TAGGING,
STORAGE, AGENT REQUESTS and RECENT IMPORTS AND EXPORTS is a well in the *Auto-identify* row's
shape; the cloud fields are a 2 × 2 grid under caps labels (ENDPOINT, MODEL, API KEY, MOST ASSETS
PER RUN · 0: no cap); **Save endpoint** and **Test** are the line buttons, and Test's answer sits
beside them — `Answered from <host:port>: <reply>`, with *— on this machine, so no permission is
needed* for a loopback endpoint (ADR-0020), or the engine's error in amber; STORAGE's
*Auto-purge over cap* comes first, then its rows; **Approve** is the green outline (never the
gold primary: an approval is not the screen's main action); an export's destination is a one-line
mono title. Still not drawn: the presets row and *Forget the key*.

*The preview cache's cap, drawn and built 2026-11-26 ([designs 3](superpowers/plans/2026-11-26-v2-designs-3.md) §3;
contract state `settings+storage`):* STORAGE opens with **Preview cache limit** and its figure in
bright gold mono, the 1–16 GB slider (`preview_cache_cap_gb`, written when the thumb is released), a
recessed bar of what the cache holds against the cap — green, amber past 80 %, red over — and under
it `<size> used` and the headroom (`N GB free` / `over by N GB`, in the bar's colour). The size is
`storage_report`'s, the same figure as the *Preview cache* row; *Auto-purge over cap* follows.

*STORAGE as two cards, drawn and built 2026-11-29 ([designs 4](superpowers/plans/2026-11-29-v2-designs-4.md);
contract state `settings+storage`):* §11.6's split, nothing else — every control writes what it
wrote in the one card. See §11.6's *As built*.

### 11.8 ABOUT

The last card (release review M9 and S10; drawn and built 2026-12-01,
[plan](superpowers/plans/2026-12-01-r3-logs-about.md); contract state `settings+about`). What this
Lodestash is, where it keeps the person's data, its licence, and help — every value from
`app_info` ([ENGINE-API](ENGINE-API.md) §2, the UI's own operations), read from the running app
alone. **Nothing is checked online**: there is no update check, in the background or here
([ADR-0039](decisions/ADR-0039-release-1-0-scope.md) point 4); *Release notes ↗* is how the person
finds out what is new.

Under the caps head and its line (*Everything Lodestash keeps is on this machine, in the folders
below. It never checks for updates by itself — the release notes say what is new.*), wells in the
*Auto-identify* row's shape:

1. **Lodestash 1.0.0** over `build <hash> · API v1 · catalog schema <n>` — the build is git's
   short hash the desktop was built from (`LODESTASH_BUILD` when a release pipeline sets one),
   left out when the build did not know it; the schema is left out while the catalog cannot be
   read.
2. **Catalog**, **Config**, **Models**, **Logs · the last 7 days** — each its folder on one mono
   line, cut with an ellipsis, and **Open folder** (`open_app_place`: the place is named and the
   app finds it — a path never comes from the page). A profile with no such folder (no models
   folder, no log file under a `LODESTASH_*` override) says so in the line, and a folder not
   created yet keeps its button inert with the reason as its tooltip (`Button`'s `unavailable`).
3. **MIT licence** — *Lodestash is open source. What it is built with keeps its own licences,
   listed in the notices.* — with **View third-party notices**, which opens
   `THIRD-PARTY-NOTICES.txt` beside the app's binary with its default application. A build run
   from the source tree has none there; the button is then inert and says so.
4. **Help** — **User guide ↗** (the repository's `docs/USER-GUIDE.md`) and **Release notes ↗**
   (its GitHub Releases page), opened in the person's browser through `open_external`.

The log files themselves: `%LOCALAPPDATA%\Lodestash\logs\lodestash-app.<date>.log` and
`lodestash-mcp.<date>.log`, a file a day, the last seven of each kept (`crates/lodestash-log`; the
desktop README, "Logs").

---

## 12. Stub screens

Any navigable destination whose screen isn't built renders: large dim glyph · Cinzel title · one
sentence of what it will be · *"Not wired yet."* · **← Back to Library**. Never a dead click, never
a hidden nav row.

---

## 13. Inspector (right panel, 300px)

Opens when an asset is selected; ✕ / Esc closes.

**Collapsed (nothing selected).** The rail collapses to a **26px edge tab** carrying a vertical
`INSPECTOR ‹` label — it never holds 300px open to print an instruction. Selecting anything reopens
it; the tab reopens it manually (for a pinned read of the last selection). A manual collapse sticks
until the next selection. *(Replaces the "Select an asset." empty state — ALIGNMENT-AUDIT N5.3.)*

*(v2 web UI, 2026-11-19 — plan Task D.1.)* Built, and drawn in the prototype: the tab stands in the
inspector's column on the screens whose cards open it (Library, Favorites, Identify) — 26px
including its hairline, the panel's own surface, `INSPECTOR` written down it over a `‹`. Closing the
panel (✕ / Esc) clears the selection, as it always has; the tab reopens the panel on the asset it
last described while the page still shows that asset, and is disabled — with a tooltip saying how
the panel opens — when there is nothing to go back to. Below 1280px the column stays 26px wide
whether the panel is open or not, so the overlaying panel covers the grid without moving it
(DESIGN-GUIDELINES §4).

**Resizable (owner decision 2026-11-19).** The open rail's left edge is a drag handle
(`col-resize`; `←`/`→` move it 16px when the handle has focus; double-click returns to 300px).
Width is clamped to 260–520px and never lets the grid fall below one card column; it is a
per-viewer preference that survives a restart. 300px is the default and the width the design
contract measures. Compare's 460px is a minimum while two are picked, not a second stored width.

*(v2 web UI, 2026-11-19 — plan Task D.1.)* Built as above. The handle is a focusable
`role="separator"` whose value is the width, so `Home` / `End` also go to the widest / narrowest
and `Enter` resets, as double-click does. "One card column" is the card minimum of the grid size in
use plus the grid's gutters; where a window is too narrow for both, the 260px floor wins. The
preference is kept in the viewer's browser storage (`lodestash.inspector.width`; the default is
remembered by forgetting it) and the panel works at 300px where storage is unavailable. The width
is shared by every screen that shows the inspector.

**Compare (exactly two picked).** The rail widens to **460px** and shows the two side by side:
preview over preview, then one stat table with a column each. Rows where the two **differ** are gold
on both sides; rows where they agree stay dim — the eye lands on the facts that decide it. Footer:
**Keep left** / **Keep right**. Entered by check-picking exactly two cards, or `C` on a duplicate
group (§5); three or more falls back to the bulk bar. This is the pane §5 reviews groups in.

*(v2 web UI, 2026-11-23; built since — below.)* **Not built in v2** — v1 had it (`CompareRows`); the prototype does not
draw it, so it waits to be drawn there first (ADR-0023), as §5's queue does. The v2 inspector
describes the lead whatever is picked. Nor is item 8's SIMILAR IN YOUR HOARD built: the prototype
draws it, ranked by shared tags; the engine's `similar_assets` is what would answer it.

*(Drawn in the prototype 2026-11-23 — plan [designs 1](superpowers/plans/2026-11-23-v2-designs-1.md)
§2; contract states `library+compare`, `library+compare+4`.)* **Compare holds two to four** (owner
request, widening the "exactly two" above): **two picked open it** in the inspector's column, as
above; **three or four** are offered as **⇔ Compare N** in the bulk bar, and five or more are the
bulk bar alone. The column is **460 px for two and 120 px wider per pick past two** (580, 700), a
minimum the resize handle cannot go under while it is open. Top→bottom: `COMPARE · N picked · M rows
differ` and ✕ (clears the picks); a 96 px preview per pick, each with its own ✕ (takes it out),
the type diamond, name and `library · pack`; one table — an 80 px key column and a column per pick,
the union of the picks' stat rows (`—` where a pick has none) plus Library, Pack, Status and Tags,
gold where any two differ and dim where all agree; the line *"Gold rows differ; rows that agree stay
dim."*; then a **Keep** per column, under its pick — **Keep left / Keep right** for two, **Keep this**
for more — which keeps that pick and **Removes** the others (catalog-only, to the Trash, through
confirm-before-Trash), said in the line under them. The same pane, at its own width, is the
duplicate review's (§5). The wider column narrows the view beside it — 648 px for three and 528 px
for four at a 1440 px window — so the library toolbar folds by the view's width: the hint goes
under 720 px, sort and grid size go behind `⋯` under 640 px (ADR-0009, amendment 2026-11-30;
drawn and built in [designs 6](superpowers/plans/2026-11-30-v2-designs-6.md) §3).

**SIMILAR IN YOUR HOARD is redrawn by embedding** (2026-11-23): the heading with *by look* at its
end (its tooltip: the asset's own embedding — how it looks or sounds, not its tags), three rows,
each ending in its **match %** in arcane mono instead of `→`, then **⌕ Find similar →** (§2 item
8's screen, ranked against this asset). An Unidentified asset shows the heading and *"Not encoded
yet — similar assets appear once it is appraised."* Models and pictures share one space, sounds
their own.

*(Built to the drawing 2026-11-23 — plan [v2 conform 1](superpowers/plans/2026-11-23-v2-conform-1.md)
§2.)* **Compare** is the inspector's column on the Library: two picks open it, ⇔ Compare 3 / 4 in the
bulk bar opens it for more (asked once per set; a fifth pick, or fewer than three, asks again); the
columns are in the order the assets were picked. Its width is a floor over the person's stored width
(the Shell's `inspectorMin`), never stored itself. Each pick's Library row comes from its
`asset_detail`; the other rows from its summary (`AssetSummary.stats` carries the §13.4 rows).
**Keep** sends the `trash` intent for the other picks — the path every Remove takes, so it asks first
and offers Undo — and makes the kept pick the lead; the removed picks leave the page, and with one
pick left Compare gives way to the inspector. **SIMILAR IN YOUR HOARD** is `similar_assets` with
`limit` 3; its `scores` (cosine) are the match %; a row selects that asset; ⌕ Find similar → is the
Find similar screen (an Unidentified asset's opens it on *Not encoded yet*). With an embedding and no
neighbour the section is not drawn.

*(Drawn and built 2026-11-30 — plan [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md) §1; contract states `favorites+compare`,
`identify+compare`.)* **Compare beyond the Library.** Favorites and Identify pick cards as the
Library does — each card's pick box, Ctrl/Shift-click — under the Library's bulk bar, drawn under
the screen's head (Identify's without **⟡ Stage all**: identification comes first, §3), and open the
same pane in the inspector's column: two picks open it, **⇔ Compare 3 / 4** asks for more, **Keep**
is the same `trash` intent. Leaving a screen leaves its picks behind (another screen lists other
assets).

Selected, one asset — top→bottom:

1. **Preview** (160px): thumbnail (Unidentified: 30% + grayscale + big `?`); sounds show a static
   waveform, animated EQ bars while playing; **⤢ full size** pill (→ Quick Look); ✕ close.
2. **Audio transport** (sounds): round ▶/◼ + scrubber + mono `pos / dur` (scrubber appears after
   first play; *"play to scrub the timeline"* hint before). One global audio at a time; switching
   assets/screens stops playback.
3. **Identity**: type diamond + name; status line (gem + label + `· Type`); a 2px gradient rule in
   the status color. At the status line's far end, the person's **◆ Confirm** (gold), or on a
   Confirmed asset **Unconfirm** (dim) — `set_confirmed` for this asset, its toast's Undo by
   `op_id` (DATA-MODEL §8). Any status may be confirmed. *(Drawn and built 2026-12-01 — plan
   [R8](superpowers/plans/2026-12-01-r8-spec-gaps.md) §1; `inspector.confirm` in `library+inspector`
   (Unconfirm) and `library+inspector+failed` (◆ Confirm).)*
4. **Stat block**: mono key/value rows (per-modality: Format/Tris/Materials/Rig/Size;
   Format/Duration/Sample rate/Channels/Size; Format/Resolution/Channels/Color space/Size — from
   INGESTION §4 metadata).
5. **TRAITS**: chips (manual = trait-colored w/ icon; AI = arcane outline + confidence underbar,
   AI-PIPELINE §6); Unidentified → *"No traits yet — run Identify."*; below, dashed **`+ trait`**
   quick-add chips from the Trait Library (scope-matched, not yet applied). A chip writes the
   trait in the trait's own namespace; "applied" means that `namespace:value` is on the asset, and
   a trait in a namespace the person may not write in (§2 item 4a) is not offered.
   *(Shipped 2026-07-23: the chips — one per facet value, coloured by facet (subject / style /
   material / mood / usage / audio / free), AI tags carrying a drawn confidence underbar and a
   hover reading `facet · NN% confident`. Empty state is "No traits yet — run Identify." Not yet:
   the dashed `+ trait` quick-add chips from the Trait Library, and accept/reject.)*

6. **LINKED FILES** (when the asset has dependencies — `asset_relationship`, DATA-MODEL §10):
   caption notes the parse source (`parsed from FBX bindings` / `.mtl sidecar` / `.meta GUID refs`);
   rows: kind glyph (◇ material violet / ▦ texture sapphire, textures indented) + mono name +
   state: **✓ in pack** (verdant) · **⤷ in library** (arcane; click opens that asset) ·
   **✕ missing** (red) · **⊘ ignored** (dim). Unresolved rows expand a **relink panel**: the
   declared reference and **⊘ Ignore link** / **↺ Restore link**. Footer warning when any missing.
   (⚖ requires the unresolved-reference delta, §20.)

   *(Shipped 2026-07-22: the read-only panel — caption `parsed from .meta GUID refs · prefab
   bindings`, one row per edge with a type glyph, direction arrow (`→` this asset uses it, `←` it
   uses this asset) and the linked name; clicking a row selects that asset in the grid, and when
   the current filter hides it, a toast says so rather than silently doing nothing. A `missing`
   edge rendered `✕ missing` and nothing else. Glyphs are limited to ◆/◇/• because the bundled
   text fonts have no chain glyph — see §15's dropped ◉, and the correction in
   [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §5: the glyphs are **not** missing, the sprite is
   simply the icon system.)*

   *(Completed 2026-08-29. The **four row states** ship — `same_pack` on `related_assets` answers
   ✓ vs ⤷, and that is not decoration: a dependency inside the pack travels with it, while one
   resolving across packs is what [`ENGINE-API.md`](ENGINE-API.md) §5.5 flags, since Unity
   reassigns GUIDs per import. The **relink panel** ships showing the declared reference and
   ⊘ Ignore / ↺ Restore, and the export-skip warning — which this note claimed was already there
   and was not — now exists and stops counting ignored rows.*

   ***Narrowed:*** *name-match suggestions (`NN% · use →`) and ⌕ Browse disk… are **not
   implementable as specified**, and are dropped rather than faked. Every edge in the harvest
   declares a **GUID**, not a path — `unity_meta` and `unity_prefab` are the only sources, and both
   record the referenced GUID in `declared_path`. A GUID has no name to match against the library,
   and no file chosen off disk resolves it, because what makes an asset the right target is its own
   `.meta` GUID, not where it sits. They become buildable the day an edge is declared by path (an
   `.mtl` sidecar or an FBX binding, [`DATA-MODEL.md`](DATA-MODEL.md) §10 lists both as intended
   `declared_path` forms); until then ⊘ is the honest action, and it is reversible.)*

7. **COLLECTIONS**: toggle chips (`+ name` / `✓ name` gold) — membership per §6.
8. **SIMILAR IN YOUR HOARD**: top 3 (thumb + name + pack, → that asset).

   *(Shipped 2026-08-29, and it is **embeddings, not shared tags**. The spec offered tags with
   "backed by `find_similar` (embeddings) once available" as the upgrade; the embeddings arrived
   first, and on a real library the tag half cannot work — 24 of 8,237 assets carry a tag against
   6,807 carrying an embedding, so a tag ranking would render this panel empty almost everywhere.
   Cosine KNN in the asset's own embedding space, self excluded, trashed rows excluded.

   The index is built once per embedding model and held in `Library`, dropped on reload: this
   panel fires on **every selection change**, and rebuilding per click would re-read every
   embedding out of SQLite to answer it — measured 221 ms cold against ~47 ms warm here. Brute
   force is deliberate at this size (`TECH-STACK.md` §6 has `sqlite-vec`/LanceDB for when the
   scan itself becomes the cost rather than the load).

   Before this the panel drew the asset's **dependency edges** — the same rows LINKED FILES shows
   directly above it — under a SIMILAR heading.)*
9. **Provenance footer**: `Source · <library · pack>` (pack → Pack stats), `License · <effective
   license>` (asset → package fallback, DATA-MODEL §9), and when imported: verdant
   `✓ imported in <project> → <dest>/`.

   For an **in-pack** asset, two more rows: **Path in pack** (the `Assets/…` path the pack
   declared for it) and **Archive** (the `.unitypackage` holding it) — both mono, selectable, each
   with a copy button. They exist because an in-pack asset has no file to reveal in Explorer, so
   *"where is this?"* is answerable nowhere else in the app, and that is the majority state (5,963
   of 7,691 here). An asset that has been **extracted** shows neither: it has a real file on disk,
   and pointing at the archive would send you where the bytes are no longer read from. The Archive
   row names the file §15's **Retarget…** repoints when it goes missing.

   *(Shipped 2026-08-27: the library · pack row, the pack linking to §15 the way it already does
   from every card and list row — this panel named the library and stopped, so the place you open
   to learn about an asset said less about where it came from than the card you opened it from.
   **License landed 2026-08-28** with the harvest behind it ([`INGESTION.md`](INGESTION.md) §2):
   the row reads the *effective* licence — the asset's own override falling back to its pack's
   ([`DATA-MODEL.md`](DATA-MODEL.md) §9) — and links it when a URL is known. It is **omitted, not
   shown as "unknown"**, when nothing in that chain states one; a row that always reads unknown is
   not provenance, which is why it waited for the harvest rather than shipping empty.)*
10. **Actions**: Unidentified → full-width **✦ Identify now**. Otherwise: **⟡ Stage / ✓ Staged**
    (gold outline) + **↧ Import / ✓ Imported** (gold primary; dup-guard toast when already in the
    active project) side-by-side, then **✦ Re-identify** (arcane outline; re-queues identification).

---

## 14. Quick Look

Centered modal (780×420, elevation 2, blur scrim; click-outside/Esc/Space closes; ←/→ step through
the current visible set, syncing selection). Left pane (440px): image/texture full preview;
models: the pre-render + caption *"low-res pre-render · orbit viewport in app"* (the real orbit
viewport per INGESTION §5 replaces it — built, below); sounds: large 30-bar waveform with played-portion coloring +
transport. **Always renders full detail** regardless of §11.3. Right pane: identity + stat block +
chips (as inspector §13.3–5, read-only) and **Stage / Import** for identified assets; footer
`← prev · Esc closes · ← → step · next →`.

*(v2 web UI, 2026-11-19 — plan [P7b Library overlays](superpowers/plans/2026-11-18-v2-p7b-library-overlays.md).)* Stepping
**wraps** at the ends of the visible page (the prototype's behaviour; this section did not say).
Closing puts focus on the card or row of the asset last shown when Quick Look was opened from the
grid, and back on the opener otherwise. Opening is an asset intent (`quick-look`), so a card, a
row, the menu, the inspector and `Space` all reach one owner. A sound plays its own file
(`file_url`) on the app's one player (`state/player`), one sound at a time.

*(v2 web UI, 2026-11-23 — plan [unreachable files and pack audio](superpowers/plans/2026-11-23-v2-unreachable-audio.md).)* An asset whose
file cannot be reached (`AssetSummary.unreachable`) shows §11.1's honest panel in the left pane
instead of its picture, waveform or viewport — nothing reads the file: *"This file isn't
reachable"*, its library and why (a scan could not find it; or the library's folder is away,
"last there 2 days ago" from the library's last-seen time — a missing *file* has no last-seen time
recorded, so none is said), the declared path, and **Locate…** (a missing file: the one-file
relink below §11.1 "Missing files") or **Relink library…** (an unavailable library: Settings →
WATCHED SOURCES), with **Copy path**. While a typed path has focus the arrows stay with it.

*(Drawn and built 2026-11-30 — plan [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md) §3; contract state `quicklook+archive`.)*
**An asset whose pack's archive is gone** — still inside its pack, never extracted, its
`.unitypackage` not on disk (`AssetSummary.unreachable.why` `archive_missing`) — gets the same
panel: *"<library> · <pack> — its pack's archive is not where it was."*, the archive in the well
under **ARCHIVE**, and **Retarget…** alone across it, then *"Retarget… points the pack at where its
.unitypackage is now; its assets and tags stay as they are."* Retarget… is §15's flow, unchanged
(`RetargetFlow`: the file dialog, the GUID count, the write only on yes); once the pack points at an
archive that is there, the panel and the card's plate go. One file is not located out of a pack:
the pack moves as a whole. An extracted copy in the workspace keeps its assets reachable.

**No last-seen time for a missing file** (closed 2026-11-30, plan [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md) §4): the
owner's drawing states none — *"…not found where the library last saw it."* ([PROVENANCE](design/PROVENANCE.md)
2026-11-25, correction 2) — and a scan records no time it last saw one file; that stands.

*(v2 web UI, 2026-11-23 — plan [orbit viewport](superpowers/plans/2026-11-23-v2-orbit-viewport.md).)*
**The orbit viewport** is built: an identified model (the prototype draws no viewport for an
Unidentified one, which keeps its `?` picture) is drawn live in the left pane from the engine's
`asset_mesh`, each material slot painted from `asset_slot_texture` (ENGINE-API §2) — served whole
up to the engine's 300,000-triangle ceiling, so Quick Look's "always full detail" holds and §11.3's
on-screen quality does not apply to it.

- **Mouse:** drag orbits; right-, middle- or Shift-drag pans; the wheel zooms; double-click fits.
- **Keys:** `F` fits the model back in view from anywhere in Quick Look (a dialog-scope binding).
  While the viewport has focus (Tab, or a click on it) it keeps `← → ↑ ↓` (orbit — so they no
  longer step, as the scrubber keeps them), `Shift` with them pans, `+` / `−` zoom; `Esc` and
  `Space` still close.
- **Caption** (the prototype's "low-res pre-render · orbit viewport in app"), in the same place:
  *"drag to orbit · right-drag pans · scroll zooms · F fits"* over the live model; *"low-res
  pre-render · loading the 3D view"* while its mesh loads, the pre-render showing; *"low-res
  pre-render · no 3D view: …"* with the reason when it cannot be drawn — no WebGL2 in this
  browser, no mesh in the file (the engine's 404), the file not on this machine (`not_local`), or
  a mesh the viewer refuses (malformed, or over the ceiling). The pre-render then stays. The status
  line's suffix reads *Model — 3D view* while the model is live.
- **Cost:** drawn on demand — a frame per change, nothing while still; one GPU context per open
  Quick Look, reused while stepping between models and given back when it closes; the viewer is
  its own chunk, loaded the first time a model is looked at. `DEVIATIONS.md` records the caption.
- **A model still inside its pack** — never extracted — is orbited the same way: the engine reads
  its one payload out of the archive (`asset_mesh`, ENGINE-API §2 and §8.2 — verified, bounded,
  never an unpack) and paints each slot from the graph, a texture in a pack pulled the same way.
  Past the bounds, or with the archive gone, the pre-render stays and the caption says why (*"it is
  too large to read out of its pack"*, *"its pack's archive is not where it was"*).

*(Drawn and built 2026-11-30 — plan [designs 11](superpowers/plans/2026-11-30-v2-designs-11.md); contract state `quicklook+material`.)*
**A material on its shader ball.** An identified material is drawn live in the same viewport on a
lit sphere — the grid ball's own tessellation — wearing its albedo (`asset_slot_texture` slot 0: the
texture its grid ball wears, resolved through the material's `.mat` texture bindings). Every map it
declares is named over the ball, top left, one caption each in the caption's own style
(`asset_material_maps`): the worn one as *"_BaseMap · T_Rock_Moss_Albedo"*, any other as *"_BumpMap ·
cliff_rock_normal — not drawn"* (the viewer is one Lambert program with one texture, TECH-STACK
§5.3), one the catalog cannot resolve as *"_OcclusionMap — not found"*, a muted one *"— ignored"*;
past six, *"+ N more maps"*. An albedo whose bytes could not be read once the ball settled says
*"— could not be read"* and the ball keeps its flat colour: never a broken render. The caption is
the model's (*"drag to orbit · right-drag pans · scroll zooms · F fits"*; before, *"shader-ball
picture · loading the 3D view"* / *"… · no 3D view: …"*), and the status suffix *Material — 3D
view* while it is live.

---

## 15. Pack stats (modal)

Opened from any pack-name link (cards, list rows, Packages, Stats). *(As built, 2026-11-25 —
[conform 4](superpowers/plans/2026-11-25-v2-conform-4.md) §9: Packages' ◉ Stats and Stats' pack
line open it, the latter on the Packages screen, where the modal lives; a card's and a list row's
pack name still filter the Library to the pack.)* 620px modal:
Cinzel pack name + mono meta line (`library · license · N exported to <project>`); 4 stat tiles
(assets / on disk / triangles / unidentified — amber when > 0); **CONTENTS** per-type rows
(diamond + label + `count · size · type-specific extra`); **TAGS IN THIS PACK** (top 12 chips —
click = search that tag *scoped to the pack*; empty → *"no tags yet — assets in this pack are
Unidentified"*); **HEAVIEST IN PACK** top 3 (tier badge + name + stats, click → select in Library);
footer **Browse <pack> in Library →** (gold primary).

**Keep cached** row (2026-08-29), beside the size it governs: *kept* — its assets open from
disk — or *evictable*, reclaimed once nothing references it (§11.6). Marking a pack that is not
extracted starts **no work**; it promises the bytes survive if you extract later, so one click can
never begin a gigabyte of disk writes. Backed by `package.keep_cached`, deliberately not `pinned`,
which already means Add to Library ([`DATA-MODEL.md`](DATA-MODEL.md) §13 M23).

**Retarget…** appears on a pack whose `.unitypackage` no longer resolves (on the Packages row,
where a missing archive is visible in the list; in Settings' EXTRACTED PACKS; and, since 2026-11-30,
in Quick Look on an asset the pack holds, §14). It counts how many of the pack's recorded entries
a candidate archive still accounts for **by GUID** and offers the swap — the same shape as the
source relink in §11.1, and for the same reason the count is *evidence, not a verdict*: a publisher
updating a pack legitimately reshuffles GUIDs, so a poor match is shown and the user decides. Only
`package.package_path` moves; every asset, locator and extracted byte stays where it is.

*(Shipped: tiles, CONTENTS, HEAVIEST, footer — opened by a plain **Stats** button on the Packages
and Unity Assets
pack rows, for packs whose assets are in the library. Triangles show `—` when nothing in the pack
has been measured yet (DATA-MODEL §14: unknown, not zero). The licence / exported meta line and
TAGS IN THIS PACK are drawn since 2026-11-22 from `package_details` (v2 web UI, plan P7 Screens D);
a chip opens the Library on the pack filtered to that tag, a HEAVIEST row on the pack searched to
the asset with it selected. The spec's ◉ prefix is dropped for now: the bundled text fonts have no glyph
for it and it renders as tofu — it returns with the icon sprite, DESIGN-GUIDELINES §5.)*

*Drawn 2026-11-25 ([designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §17) and built to
the drawing ([conform 6](superpowers/plans/2026-11-25-v2-conform-6.md) §1; contract state
`packstats`):* 620 px of content inside 22 px and the hairline; the pack's ▤ before its 18 px
name; the meta line in mono; the four small tiles (17 px figures, 10 px labels); CONTENTS one mono
line per type; **FOLDERS** — the pack's folders as tree rows, 14 px a level, the pack's own row
collapsing them; then two switch wells whose lines say what the switch does, whatever it is set to
— **Add to Library** (*Its own entry under LIBRARIES, and a card in Unity Assets.*) and **Keep
cached** (*Keep this pack's extracted files in the workspace even when nothing uses them.*); and
**Browse <pack> in Library →** across the foot.

> **The tofu premise was wrong** (measured 2026-08-29 — see
> [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §5). ◉, ⌕ and ⧉ all render. The sprite is still
> the right call for these — one icon system, scalable, themeable — but "the font cannot show it"
> is not the reason, and must not be cited as one for the next glyph.

---

## 16. Projects, staging tray & the import pipeline

The GUI face of ENGINE-API §5–6 / MCP-AND-ENGINES §3.

### 16.1 Project switcher (top-bar chip popover, 310px)
- **EXPORT TARGETS**: row per registered project — dot, name + engine, mono `path/dest`; right side:
  gold `N staged` badge (when > 0) + dim `N imported` count; ✓ marks the active project; click
  switches (staging trays swap — see 16.2).
- **RECENT EXPORTS · <project>**: last 4 import batches — `✓ N files → dest` + relative time +
  **↩ undo** (confirm-gated: removes that batch's copied files from the project and deletes its
  `import_record`s; catalog assets untouched).
- **+ Connect Unity project…** (dashed) → wizard (§17).
- Footnote: *"staging trays are per-project — switching never mixes picks."*

*(v2 web UI, 2026-11-19 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
Built: EXPORT TARGETS (dot, name, the editor's release — "Unity 6" for a `6000.0.x` editor — the
project's path, ✓ on the active one; a row is `set_active_project`), the footnote, Escape back to
the chip, and each row's gold `N staged` badge and dim `N imported` count (`list_projects`'
`staged` / `imported`, 2026-11-20). Since 2026-11-21 (plan
[P7 Screens C](superpowers/plans/2026-11-21-v2-p7-screens-c.md)): RECENT EXPORTS · <active
project> — its last four runs, `recent_imports {project_id, limit: 4}` (since 2026-11-22, plan
[P7 Screens D](superpowers/plans/2026-11-21-v2-p7-screens-d.md)), each `✓ N files → dest`, how long ago, and **↩ undo**, which
closes the switcher and asks (a danger modal) before `undo_import`; the toast says what was removed
to the Recycle Bin, left alone, kept (an original inside a library, never removed — V2-S1; or
changed since, written before the fingerprint, or on a drive with no Recycle Bin — ADR-0046) or
could not go. **+ Connect Unity project…** opens the wizard (§17).

### 16.2 Staging tray (fixed bottom-right, 300px, gold border + glow)
**⚖ Resolution:** staging is **per-project** — one staging collection per registered project
(replaces the single shared shortlist; DATA-MODEL §9 / ENGINE-API §6 delta in §20). The tray always
targets the **active** project; MCP `stage_asset`/`list_staged`/`import_staged` gain optional
`project_id` (default: active).

**…and one tray before there is a project at all** ([ADR-0010](decisions/ADR-0010-one-staging-tray.md),
2026-08-27). Per-project was read as *only* per-project, which made the tray unusable for anyone
without a registered editor — which, while the Unity plugin does not exist, is everyone. The app
worked around it by keeping its own in-memory list, so the tray on screen and the one ENGINE-API
§6 reads were different objects: `list_staged` answered `[]` while six picks sat in the tray.
There is now a single tray with no project, resolved by the same function as the per-project ones,
and **the first Connect wizard adopts it** rather than dropping the picks it holds. Picks also
survive a restart, which the in-memory list never did.

Contents:
- Header: `⟡ Staging` + project dot/name + mono count + `clear`.
- Thumb strip (34px tiles, type-color border, name tooltip).
- Dependency line: `N picks → M files incl. materials & textures` (dependency closure minus missing
  links, which are skipped with the §13.6 warning).
- Destination row: `→ <project> /` + editable dest subfolder (persists per project). The field
  shows `Assets/<subfolder>/`; the stored value is the subfolder alone (`update_project`
  `dest_subfolder`), written when the edit is committed (Enter or leaving the field), not per key.
- Primary: **Import all → <project>** *(⚖ user-facing verb is **Import** for into-project; "Export
  to folder" is reserved for the arbitrary-path `export_asset` flow)*; caption *"picks + linked
  files only — never the whole pack."*
- Secondary: **⤓ Export to folder…** (shipped 2026-08-22). The same picks, copied to a folder the
  user chooses — no editor, no plugin, no registered project. It needs nothing connected, so it
  sits beside Import rather than behind a menu (until §16.3's Level 1 was built, 2026-11-30, it was
  the **only** way a file left the library). Also offered on the Inspector and
  the card context menu, because a single pick should not have to be staged first.
  The native folder dialog **is** the confirmation: the approval gate in ENGINE-API §4 exists
  because an *agent* asked, and prompting the user to approve their own click would train them to
  dismiss the prompt that matters. The **sandbox is not skipped with it** — absolute, no `..`,
  never inside a library source root — because that rule protects the non-destructive invariant,
  not the agent boundary.
  The toast reports what happened, not that the request was accepted, and names skips by **reason**:
  *in a pack* (extract it first) and *unreachable* (§11.1) are different problems with different
  fixes, and one merged "missing" number would be useless. An export never unpacks an archive on
  the user’s behalf — extraction stays an explicit action (§5).
- **Conflict state** (dup-guard, ENGINE-API §5.4): amber panel *"N of these already exist in
  <project> — exporting again would replace those files."* → **Overwrite / Skip existing / ✕**.
- **Running state**: mono log lines (resolve → overwrite/skip note → missing-links warning →
  copying → done). Completion writes `import_record`s (one **batch**), clears the tray, pushes a
  history row, toasts.
- **Empty state** (owner decision 2026-11-19): with nothing staged the tray shows a message, it
  does not disappear — *"Stage candidates as you browse, then import the keepers together."*
  (DESIGN-GUIDELINES §7) under the usual head (`⟡ Staging` + project + `0 assets`), with **hide**
  where `clear` is. So that an empty tray never sits over the grid, it is **put away as its tab**
  by default: a small gold-edged `⟡ Staging` pill in the tray's corner, on the tray's layer. The tab
  opens the empty tray; **hide**, or `Esc` inside it, puts the tab back, and focus follows the swap
  both ways. Open-or-tab is view state and only matters while the tray is empty: staging anything
  shows the full tray, and a tray with picks cannot be put away. The tab is offered on the screens
  things are staged from (Library, Favorites, Identify); elsewhere an empty tray draws nothing.

*(v2 web UI, 2026-11-19 — plan [P7b Library overlays](superpowers/plans/2026-11-18-v2-p7b-library-overlays.md).)* Built: the
header, tiles, dependency line (with the §13.6 warning when links are missing), destination row,
**Import all → <project>** and **⤓ Export to folder…** side by side on one row, and the caption.
Without a project the head names none, the destination row is absent, and Import all is disabled
with the reason; Export still works. **clear** empties the tray (`clear_stage`); a card's or a
row's **✓ staged** takes that asset out (`unstage_assets`). **⤓ Export to folder…** asks the app for
the folder dialog (`pick_folder`) and then copies with the linked files, as a job in the jobs tray
(§18); once the job is done its result is a toast (2026-11-21): the files written, and — apart,
because their fixes differ — how many picks were still inside a pack (extract it first) and how
many could not be reached (`ExportResult` `in_pack` / `unreachable`), amber when anything was
skipped. An export never writes over a file in the folder (R22, ENGINE-API §2 `export_asset`): a
taken name gives the copy `Name 1.ext`, and the toast says how many after the count — *· 1 saved
under a new name — its name was taken* (`renamed`) — which is not a skip and leaves it green.
**Import all** is `import_staged` (an Import from a card or the inspector is
`import_to_project`), typed since 2026-11-20: a job the jobs tray follows, or "already in
<project> — nothing copied" when the dup-guard finds every asset there, and the render-pipeline
advisory (ENGINE-API §5.4) as a warning toast beside either. With nothing
staged the tray is its tab, and the tab opens the empty state above (plan Task D.1; contract state
`staging+empty`). *(The conflict and running states, built to the drawing 2026-11-30 — plan
[tray conflict](superpowers/plans/2026-11-30-v2-tray-conflict.md); contract states
`staging+conflict`, `staging+running`.)* **Import all** first asks the engine
(`import_staged {existing: "ask"}`, ENGINE-API §5.4). With picks already in the project — a
record whose copy is still on disk — the button and its caption give way to the amber panel,
*"⚠ N of these already exist in <project> — importing again would replace those files."* (the
drawing's verb is *exporting*; the tray's is Import), and **Overwrite / Skip existing / ✕**; focus
goes to **Skip existing**, the answer that replaces nothing, and ✕ or `Esc` drops the question.
**Overwrite** replaces only the copies Lodestash itself put into the project — never an original
or the Asset Store cache; a copy it cannot show is one is left, as Skip would. Answered (or with
nothing there), the import starts as a job and the tray shows its log: *resolving N picks + linked
files* (with the file count when nothing was skipped), *overwriting* or *skipping N already in
project*, the missing-links warning, then the drawing's *copying → Assets/<subfolder>/* — the app
copies the files itself (§16.3 Level 1; since 2026-11-30, V2-B1) — or, for a project whose Unity
plugin is polling (Level 2, the answer's `bridge`), *waiting for the editor → Assets/<subfolder>/*
until the plugin reports it. When the job is done, and the copying line has been up a step
(600 ms, the drawing's pace), the drawing's done line follows — *✓ imported — Unity 6 imports on
next editor focus* (the project's editor; for Level 2, *N files recorded*) — and a second later
the log gives way, what landed has left the tray (the engine takes it out with the records; the
run's picks stay drawn until then), and a toast says what landed, *✓ N files → <project> /
Assets/<subfolder>/*, with what it could not do said apart after it (a warning toast, R2):
*· N picks could not be read*, *· N copies left as they were* (copies an overwrite would no
longer write over, `left`) and *· N references could not be kept — re-point in Unity* (GUIDs it
could not carry or that nothing in the project answers to, ENGINE-API §5.7). An import stopped from the
jobs dock ends the log with a muted toast saying what was recorded before it stopped (a copy
records each file it finished).
An import from a card or the inspector does not ask: it skips what is there, as before.

### 16.3 Bridge levels
- **Level 1 — file-copy (no plugin)**: Lodestash copies files into the project; Unity imports on
  next editor focus. Registration via the wizard (§17). `import_record` provenance still written.
- **Level 2 — plugin bridge**: the Unity panel registers/heartbeats (`register_project`) and drains
  the import queue on the main thread with GUID capture (ENGINE-API §5.3). Same UI; richer results.

*(Level 1 built 2026-11-30 — card V2-B1, [plan](superpowers/plans/2026-11-30-v2-level1-bridge.md),
[ADR-0036](decisions/ADR-0036-level-1-copies-into-the-project.md).)* **Which level** is the
plugin's heartbeat: a project whose plugin polled its queue in the last minute is Level 2; any
other — a wizard-connected project, a plugin gone quiet — is Level 1 (ENGINE-API §5.1). Decided
once per import, as it is set going; the answer's `bridge` says which, and the tray's log and the
done line follow it (§16.2). Level 1 copies into `Assets/<subfolder>/` fenced away from every
library and the Asset Store cache, never over a file it did not put there (a same-named file of
the person's gets `Name 1.ext`), atomically. Each new file brings its own `.meta` — so its GUID,
and the references between what was copied together, survive — unless that GUID is already in
the project; then Unity mints a new one and the toast counts it (ENGINE-API §5.7,
[ADR-0040](decisions/ADR-0040-level-1-carries-each-files-meta.md)). Its records carry the GUIDs it
kept; batch undo (§16.1) removes its files, and their `.meta`, like any run's.

---

## 17. Connect Unity project (wizard)

Modal, 540px, two steps (`step 1/2 · pick folder` → `step 2/2 · confirm`):
1. **Pick folder**: candidate rows (recent/sibling folders) — name + mono path; right badge
   `✓ Unity project` (verdant, with `<version> · <pipeline>` read from
   `ProjectSettings/ProjectVersion.txt`) or `✕ not a project` (disabled). `⌕ Browse elsewhere…`.
   Caption: *"Nothing is written until you export."*
2. **Confirm**: detected summary (verdant row: name + path); mono detail rows — Editor (from
   ProjectVersion.txt), Render pipeline (feeds the `pipeline_mismatch` advisory, ENGINE-API §5.4),
   Bridge (`imports on editor focus — no plugin` for Level 1); **DESTINATION FOLDER** preset pills
   (`Assets/Imported · Assets/ThirdParty · Assets/Art/External`) + editable field; **← Back** ·
   **Connect project →** (gold). Connecting registers the project (DATA-MODEL §9), assigns its
   accent dot, creates its empty staging collection, and makes it active.

*(v2 web UI, 2026-11-21 — plan [P7 Screens C](superpowers/plans/2026-11-21-v2-p7-screens-c.md);
contract states `connect` and `connect+confirm`.)* Built as above, from the switcher's **+ Connect
Unity project…**. Since 2026-11-22 (plan [P7 Screens D](superpowers/plans/2026-11-21-v2-p7-screens-d.md)):
step 1's rows are `project_candidates` (Unity Hub's list, folders beside the registered projects,
library roots — ENGINE-API §2); an engine that does not look (`searched: false`: not the person's
own profile, so their Hub data is never read) lists none and says so, and one that looked and
found nothing says that — **⌕ Browse elsewhere…** (`pick_folder`) is the way in either way. A
browsed folder is read with `inspect_project_folder`: one that is not a Unity project is said in a
toast and step 1 stays. Step 2 shows what the folder's files say — Editor from `ProjectVersion.txt`,
Render pipeline from `Packages/manifest.json` (a hint; the plugin's report wins) — and "reported
when the editor connects" for what they do not; Bridge reads the drawing's "imports on editor focus
— no plugin" (a project just connected has no plugin polling: its imports are Level 1 copies,
§16.3; until 2026-11-30 it read "imports wait for the Lodestash Unity plugin"). The destination field must name a folder under
`Assets/` (refused under the field otherwise). **Connect project →** is one
`register_project {project_path, unity_version, pipeline, dest_subfolder, color}` (it makes the
project active and gives it its tray; a refused destination or colour leaves no project) — the dot
is the next of amber · red · coral · lime, and a project already connected keeps its own. A folder
already connected says so. Escape closes it and focus returns to the chip.
*(The refused destination drawn 2026-11-25 — plan
[designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §8, state `connect+refused`: the field's
edge red, the reason under it, **Connect project →** at 35 %.)*

---

## 18. Toasts & jobs

*(The jobs dock drawn in the prototype 2026-11-25 — plan
[designs 2](superpowers/plans/2026-11-25-v2-designs-2.md) §13; states `jobs`, `jobs+done`,
`jobs+stopped`: 300 px over the main pane's bottom-left corner, the staging tray's primitive
without its gold; the gold meter is the aggregate, a job's own bar arcane; **dismiss** only when
nothing runs. The destructive confirm is drawn in §3 and §11 of that plan, the Folders narrow fold
in §10.)*

Toasts: bottom-right (left of the tray), `--ls-overlay`, 3px accent left-border by intent
(success verdant / warn amber / info blue / AI arcane / action gold), ~3.2s, `lsRise` in. Every
mutating action confirms itself with a toast naming the object (*"⟡ Staged Beaver_LowPoly →
MyRPG"*), and destructive toasts carry Undo where DESIGN-GUIDELINES §7 permits. Long-running work
(scan, identify-all, extraction, import) surfaces in the jobs tray with progress + cancel
(`cancel_job`).

*(v2 web UI, 2026-11-19 — plan [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md).)*
The jobs tray is a dock over the main pane's bottom-left corner — the staging tray has the
window's other corner — drawn only while `list_jobs` has a job that has not finished, or one that
ended since the window opened (or since **dismiss**). Its head counts what is running and waiting
over a meter of the measured jobs; each row has the job's label, who asked (you / an agent /
background), a bar — or a spinner while the amount of work is not known (`total: 0`) — and **Stop**
where `cancellable` — an agent's request waiting for the person has **Review…** there instead, which opens the approval prompt (§11.6b; R9); a finished row says what it changed, or why it failed. The change feed's
`jobs_gen` re-reads it. It is a dock, not an overlay: no keymap scope, Escape hands focus back.
*As built to the drawing (2026-11-25, plan [conform 5](superpowers/plans/2026-11-25-v2-conform-5.md)
§3):* each job is a well — its mark (◌ arcane while it waits or runs, ✓ green done, ◼ amber
stopped, ✕ red failed), the label, a mono line (`you · done / total` while it runs; then what it
did — a stop keeps what was done, *nothing is undone*), its own arcane bar and **Stop**; ended, the
well is quieter, and the head says `none running` beside **dismiss**. An extraction's progress is
in bytes, so its ended line says where its entries went (*in the workspace — the archive was only
read*), not how many — its label counts them. **Extract selected** and **▶ Extract this file**
start such a job and say nothing in a toast: long work is a row, not a toast.

**The engine's config notices** sit across the top of the main pane on every screen: where an
unreadable settings file was set aside (`config_recovered`, dismissed with ✕ →
`dismiss_config_recovered`), and a standing line while the settings cannot be read at all
(`config_unreadable` — a state, so it has no dismiss).

**View preferences** (§19) are local state first: a change is drawn at once and written to the
engine after a 400 ms pause, one write at a time, each naming only the fields that changed; no
answer is copied back over a newer choice. Assets-per-page is one of them (`UiPrefs.page_size`,
2026-11-20): it lasts across launches like the rest. A new profile pages by 100 — the engine's
default — where §2 says 50; the engine's stored value is what the pager shows.

---

## 19. Screen ↔ engine-surface map

| UI | REST/MCP (ENGINE-API §2) |
|---|---|
| Library search (Tags/AI) | `search_assets` / `semantic_search` |
| Identify all / a library / selected | `identify_backlog` (all, or `library_id`), `identify_asset` (a selection), `identify_progress`, `list_jobs`, `get_job_status` |
| Confirm (the person checked these): the inspector's ◆ Confirm / Unconfirm, the bulk bar's ◆ Confirm / ◇ Unconfirm | `set_confirmed` (undo by its `op_id`) |
| What the Library shows, appraised first (§3) | `set_appraise_focus` |
| An unavailable library: the sidebar's ✕, the Library's band (§0.2, §11.1) | `list_sources` (`state`) |
| Before a cloud run | `cloud_run_estimate` |
| Trait quick-add, bulk tags, Edit tags… (§2 item 4a) | `tag_assets` / `untag_assets` (an agent's is `add_tag`); the editor's vocabulary `list_tags`, `list_traits` |
| Add to collection… (§2 item 4b) | `list_collections`, `collection_add` / `collection_remove`, `create_collection` |
| Find similar (§2 item 8); Similar in your hoard | `similar_assets` (the UI's; an agent's is `find_similar`) |
| Packages browse/extract | `package_overview`, `package_tree`, `unpack_package`, `set_package_pinned`, `set_package_keep_cached` (an agent's list is `list_packages`) |
| Unity Assets: import packs | `pick_folder`, `discover_packages` → `discovered_packages` → `import_packages`; `unity_cache_candidates`, `sync_unity_cache` |
| Watched sources (Settings, onboarding) | `list_sources`, `add_source`, `rescan_source`, `refresh_source_health`, `set_source_watch`, `list_source_excludes` / `add_source_exclude` / `remove_source_exclude` |
| Native dialogs | `pick_folder`, `pick_file` |
| Drag-in (§0.6) | `dropped_paths`, `answer_drop`, the feed's `drop` event |
| Command palette (§0.6) | `query_assets` (`text`, `limit` 6), `library_counts` (tags), and each command's own operation |
| Settings: models, and the top bar's inference-device chip | `models_status`, `download_model`, `remove_models` |
| Settings: storage | `storage_usage`, `reclaim_workspace`, `clear_preview_cache` |
| Settings: cloud endpoint | `api_presets`, `test_tagger`, `cloud_run_estimate` |
| Traits tab | `list_traits`, `upsert_trait`, `update_trait`, `demote_trait` |
| Mapping tab | `list_taxonomies`, `get_taxonomy`, `create_taxonomy`, `set_active_taxonomy`, `delete_taxonomy`, `add_category`, `rename_category`, `delete_category`, `add_rule`, `delete_rule`, `apply_mapping` |
| Stage / tray / import all | `stage_assets` (a set; an agent's is `stage_asset`), `staging_tray`, `unstage_assets`, `clear_stage`, `import_staged` |
| Inspector Import | `import_to_project` |
| Project switcher / wizard | `list_projects`, `set_active_project`, `update_project`, `register_project`, `project_candidates`, `inspect_project_folder`, `recent_imports` |
| Quick Look preview | `get_asset_preview` |
| Jobs tray, and the agent approval prompt (§11.6b) | `list_jobs`, `cancel_job`, `approve_job`, `deny_job`, `approval_preview` |
| Settings → Engine bridge, Connect | `bridge_status`, `list_projects`, `register_project` |
| Relink a library / retarget a pack | `relink_preview` → `relink_source`; `pick_file` → `retarget_preview` → `retarget_package` |
| Relink one missing file (§11.1) | `missing_files`; `pick_file` → `relink_asset_preview` → `relink_asset` |
| First-run onboarding (§1) | `get_settings` / `library_counts` (whether), `unity_cache_candidates`, `list_sources`, `pick_folder`, `add_source`, `sync_unity_cache`, `update_settings` (`skip_onboarding`, `auto_identify`), `models_status` |
| Recent exports (project switcher) and their undo | `recent_imports`, `undo_import`, `recent_exports`, `undo_export` |
| Collections | `list_collections`, `create_collection`, `rename_collection`, `delete_collection`, `collection_add` / `collection_remove`; a card's **Browse →** is `query_assets` with `collection_id` |
| Trash | `query_assets` with `trash` (each row's `delete_blocked`), `restore_assets`, `delete_asset_files` |
| Favorites | `query_assets` with `favorites`, `set_favorite` |
| Duplicates | `duplicate_groups` (`exact` \| `near`); *Remove duplicate* is `trash_assets`, *Merge tags* is `tag_assets` per tag onto the keeper |
| Stats overview / Tag Graph | `library_stats` / `tag_graph` |
| View preferences (inspector width, layout, grid size, sort, page size, the Folders view's place, the search mode) | `get_ui_prefs`, `update_ui_prefs` |
| A link that leaves the app (licence, docs) | `open_external` |

---

## 20. Resolutions & required spec deltas

Decisions this spec takes where the prototype and owning docs disagreed — **each is also reflected
in the owning doc** (same-change rule):

1. **Sidebar replaces nav rail** — one 210px labeled sidebar (nav + badges + status/libraries
   facets + add source). *(DESIGN-GUIDELINES §7 updated.)*
2. **Per-project staging** — one staging collection per project (`collection.is_staging=1` +
   `project_id`), not a single shared tray; stage ops gain optional `project_id` (default active).
   **Narrowed 2026-08-27** ([ADR-0010](decisions/ADR-0010-one-staging-tray.md)): *plus* exactly one
   tray with `project_id IS NULL`, for the picks made before an editor is connected. Without it
   "per-project" means "no tray at all" for every user until the plugin ships, which is how the
   shell came to keep a second, invisible tray of its own.
   *(DATA-MODEL §9 + M20, ENGINE-API §6, MCP-AND-ENGINES §2 updated.)*
3. **Import vs Export verbs** — "Import" = into a project (tracked, dup-guarded); "Export to
   folder" = arbitrary path (`export_asset`). The prototype tray's "Export to <project>" label is
   superseded.
4. **MCP settings card** = the optional Streamable-HTTP transport of the one MCP server: stable
   configurable port (default **4319**), rotating token, and a **literal per-tool allow-list**
   (FEATURES.md §6.5) toggling the real MCP tools (`search_assets`, `find_similar`, `identify_asset`,
   `suggest_tags`, `add_tag`/`retag`, …) — names must match the canonical inventory, and toggles keep
   MCP↔REST 1:1; import/export stays per-call confirm. *(MCP-AND-ENGINES §2 updated.)*
5. **Type taxonomy** — the 7-value `media_type` enum stands (data-model invariant). The **top-bar
   category tabs are four coarse buckets** (`All · Models · Sounds · Images`, §0.3) grouping the
   enum — a presentation choice, not an enum reduction (FEATURES.md §0.2). Element-color tokens
   extended: texture `#6FB1FF` (shares sapphire with image), material `#A98BFF` (shares amethyst
   with model), sprite `#5BD897` (verdant), font `#F2966E` (coral). *(DESIGN-GUIDELINES §2 updated.)*
6. **Identify profiles** — presentation tiers bind to AI-MODELS-BY-GPU model sets; cloud steps only
   under per-modality cloud opt-in. Prototype model names are placeholders.
7. **Unresolved dependencies** — `asset_relationship` gains an unresolved form: `to_asset_id`
   nullable + `declared_path TEXT` + `state` so the Linked-Files UI (ok / in library / missing +
   relink/ignore) has backing rows. **Amended 2026-08-29:** the state enum is
   `('resolved'|'missing'|'ignored')`, not `'library'` — whether a resolved edge is *in pack* or
   *in library* is a fact about the two ends' packages, derived per query (`same_pack`), not a
   state an edge can be stored in; it would go stale the moment either end moved. `'ignored'`
   replaces it, carrying §13.6's ⊘ mute, which must be a state rather than a `DELETE` because
   `record_dependencies` re-derives a harvest wholesale. *(DATA-MODEL §10 updated.)*
8. **Traits** — `tag` gains `scope`, `usage_note`, `teach`, `icon` (color exists); teaching traits
   are injected into the identifier vocabulary. Trait Library supersedes the bare "Tag manager"
   naming; mapping library unchanged. *(DATA-MODEL §2 note + AI-PIPELINE §6 updated.)*
9. **Import batches & undo** — `import_record` gains `batch_id` so Recent Exports can list and
   **undo** a batch (delete copied files + records; confirm-gated; catalog untouched).
   *(DATA-MODEL §9 updated.)*
10. **Grid density stops** — card min-widths 150/205/288 (Compact/Cozy/Large); the implementation's
    thumbnail-px stops map onto these card widths.
11. **Bridge levels** — Level 1 file-copy (wizard-registered, "imports on editor focus", no plugin)
    is a first-class path alongside the Level 2 plugin queue. *(ENGINE-API §5 note.)*

**Deliberately not adopted from the prototype:** fixed MCP endpoint semantics as a second protocol
surface (violates MCP↔REST 1:1); "no plugin" as the *only* bridge; 3-type taxonomy; fake AI model
names; shared staging tray.
