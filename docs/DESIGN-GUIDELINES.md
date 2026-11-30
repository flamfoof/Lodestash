# Lodestash — Design Guidelines

> Last reviewed: 2026-08-11 (check-docs verified every citation resolves)

A design system for **developers and designers** building Lodestash. **Dark-mode first**, themed with
restrained **JRPG inventory/appraisal** flavor, and tuned to present **a lot of information that stays
easy to digest**.

> 🎨 **See it live:** open [`design/Lodestash Prototype.dc.html`](design/Lodestash%20Prototype.dc.html)
> in a browser for the rendered prototype, and [`design/icons/index.html`](design/icons/index.html)
> for the icon set. Icons ship as a sprite in [`design/icons/icons.svg`](design/icons/icons.svg).

---

## 1. Design principles

1. **Information density without clutter.** This is a power tool for people with 10k–100k assets. Favor
   compact rows, tabular figures, and scannable "stat blocks" over airy marketing layouts — but use
   whitespace, dividers, and hierarchy so density never becomes noise.
2. **Dark-first.** Designed for long sessions in a dark workspace. Light surfaces are *raised* panels,
   not the page. Use **glow** (focus rings, status auras) instead of heavy drop shadows.
3. **Theme in the accents, never in the legibility.** The JRPG flavor lives in color, borders, icons,
   naming, and micro-motion — **not** in body text, contrast, or core controls. If flavor ever fights
   readability, readability wins.
4. **Status is the spine of the UI.** Every asset is somewhere on `Unidentified → Identified →
   Confirmed`. Color, icon, and border communicate it instantly (see §6).
5. **One glance = type, status, identity.** A card/row must answer "what kind, how processed, what is
   it" before you read a word.
6. **Accessible by default.** Meet WCAG AA contrast on text; **never rely on color alone** — always pair
   with an icon, label, or shape.

### The JRPG metaphor (why it fits)
Lodestash's core loop *is* a classic JRPG mechanic: you acquire **unidentified items** (`???`) and
**appraise/identify** them to reveal their traits. We lean into that:

| Lodestash concept | JRPG framing | UI expression |
|---|---|---|
| Unidentified asset | An unidentified item (`???`) | Grey gem badge with `?`, muted card |
| Identification (AI) | Appraisal / identify spell | "Identify" action + shimmer reveal |
| Asset metadata | Item **stat block** | Tabular stats (tris, size, duration…) |
| Tags / traits | Item traits/affixes | Trait chips with confidence |
| Category (Model/Sound/Image) | **Element type** | Type color + type icon |
| Status (Unid/Id/Confirmed) | **Rarity tier** | Border/aura color + gem icon |
| Collections | Party loadout / stash tabs | Pinned groups |

Keep it tasteful: think **Octopath / Persona menu polish**, not cluttered fantasy skeuomorphism.

---

## 2. Color tokens (dark mode)

CSS custom properties are the source of truth (prefix `--ls-`). All pairings below meet AA for their
intended text/background use.

**The values live in one place: [`design/tokens.css`](design/tokens.css)** (2026-11-16,
[ADR-0023](decisions/ADR-0023-one-visual-authority-and-a-contract-gate.md)). Every token there is a
value the prototype actually draws, measured by `scripts/design/extract-contract.mjs` and kept honest
by `scripts/design/check-tokens.mjs` (a drawn value without a token, or a token nothing draws, fails).
The tables below give the **meaning** of the base colours; their alpha variants
(`--ls-gold-a15` = gold at 15 %), the type, spacing, radius, shadow, gradient and motion tokens are
listed only in that file. Values the app needs that the prototype has no instance of sit in its
marked `app-only` block, each with its reason.

### Surfaces & text
| Token | Hex | Use |
|---|---|---|
| `--ls-bg` | `#0E1117` | App background (deepest) |
| `--ls-surface` | `#161B26` | Panels, sidebar, cards |
| `--ls-surface-raised` | `#1E2533` | Raised cards, popovers, header |
| `--ls-overlay` | `#232C3D` | Modals, menus, hover fills |
| `--ls-border` | `#2C3547` | Hairline dividers, card borders |
| `--ls-border-strong` | `#3A465C` | Inputs, emphasized separators |
| `--ls-text` | `#E6E9F0` | Primary text |
| `--ls-text-muted` | `#A7B0C0` | Secondary text, labels |
| `--ls-text-dim` | `#6E7689` | Tertiary, placeholders, captions |

### Brand & action accents
| Token | Hex | Meaning |
|---|---|---|
| `--ls-gold` | `#E7B765` | **Lodestone** — primary brand/action accent ("the guiding light") |
| `--ls-gold-bright` | `#FFD98A` | Hover/active highlight, glow |
| `--ls-arcane` | `#49D6C9` | **Arcane teal** — AI / "Search with AI" / magic actions |
| `--ls-arcane-bright` | `#7BF0E5` | AI hover/glow |
| `--ls-violet` | `#A98BFF` | Special / rare emphasis |

### Element-type colors (categories)
| Token | Hex | Category |
|---|---|---|
| `--ls-type-model` | `#A98BFF` | **Models** (3D) — amethyst |
| `--ls-type-sound` | `#49C9E0` | **Sounds** (audio) — aqua |
| `--ls-type-image` | `#6FB1FF` | **Images** — sapphire |
| `--ls-type-texture` | `#6FB1FF` | **Textures** — shares sapphire with images |
| `--ls-type-material` | `#A98BFF` | **Materials** — shares amethyst with models |
| `--ls-type-sprite` | `#5BD897` | **Sprites** — verdant |
| `--ls-type-font` | `#F2966E` | **Fonts** — coral (app-only: the prototype's data has no font asset) |

One row per `media_type` value (the 7-value enum, [`DATA-MODEL.md`](DATA-MODEL.md)); shared hues
keep the palette calm — the type **icon** disambiguates within a hue family (§9: never color alone).

### Status / rarity colors
| Token | Hex | Status |
|---|---|---|
| `--ls-status-unidentified` | `#8A93A6` | **Unidentified** — slate (the `???`) |
| `--ls-status-identified` | `#5BD897` | **Identified** — verdant |
| `--ls-status-confirmed` | `#E7B765` | **Confirmed** — gold seal |

### Semantic
| Token | Hex | Use |
|---|---|---|
| `--ls-success` | `#5BD897` | Success/done |
| `--ls-warning` | `#F2B84B` | Caution, "Unidentified backlog" nudges |
| `--ls-danger` | `#F2666E` | Errors, destructive |
| `--ls-info` | `#5AA9F0` | Neutral info (app-only) |
| `--ls-focus` | `#FFD98A` | Focus colour; the ring itself is `--ring-focus` (drawn in the prototype since 2026-11-23 — the duplicate queue's rows, the MCP card's destination field; it was mouse-only before) |

> **Dark-mode elevation rule:** surfaces get *lighter* as they rise (`bg → surface → raised →
> overlay`). Reserve shadows for modals; use a 1px `--ls-border` + optional accent glow elsewhere.

---

## 3. Typography

| Role | Font | Notes |
|---|---|---|
| Display / titles | **Cinzel** (fantasy serif caps) | Logo, page/section titles **only**. Sparing — never body. |
| UI / body | **Inter** (fallback: Segoe UI, system-ui) | Everything functional. Default body **13px**. |
| Numeric / stats | **JetBrains Mono** (or Inter `tabular-nums`) | Stat blocks, counts, sizes, durations — aligned columns. |

### Sizes (`--fs-<px>`)
The prototype draws sizes from 8 to 64 px; each has a token named by its size (`--fs-13` is the
body size). The most used are 11 px (secondary text, chips, meta lines), 12 px (controls, labels),
13 px (body), and 9–10 px for compact labels such as size tiers, badges and section headings.
Weights `--fw-400` body, `--fw-500` labels, `--fw-600` headings, `--fw-700` display.
Line height is the prototype's one root value, `--lh-body` (1.45), set once on the page and
inherited — every text box height in the design contract is measured with it.
Consolidating sizes is a design decision taken in the prototype, not in code (ADR-0023 §2).

---

## 4. Spacing, radius, density, elevation

- **Spacing** (`--space-<px>`): the prototype's paddings and gaps, 1–90 px; 5, 8 and 10 px carry
  most layouts.
- **Radius** (`--r-<px>`, `--r-pill`): 4 px small controls, 6 px controls and inputs, 10 px cards,
  pill for chips and badges; 2, 5, 7, 8, 9 and 12 px also appear.
- **Density:** default **compact** — list row height **32px**, control height 30–34px. Offer a
  "Comfortable" toggle (+4px) for accessibility.
- **JRPG frame (optional, sparing):** header/hero panels may use a **beveled/clipped corner** treatment
  (`clip-path` cut top-left & bottom-right) with a 1px `--ls-gold` edge to evoke a menu frame. Never on
  dense list cards.
- **Elevation:** `0` flat (`--ls-surface`), `1` raised (`--ls-surface-raised` + 1px border), `2`
  popover (`--ls-overlay` + a drop shadow such as `--shadow-8-24-a45`), `focus` (`--ring-focus`).
  Accent glows (`--glow-gold-14-a50` on a primary hover, …) are the prototype's hover language.
  Stacking uses the `--z-*` ladder only.

### Responsive ladder (ADR-0009)

The shell spends a fixed 210px sidebar + the inspector (300px by default, 26px collapsed; UI-SPEC §13) before the grid gets anything, and the
library toolbar carries about ten controls. One stated ladder, so the next control added has a known
place to go when the window shrinks. Nothing is ever removed outright — each step moves something
behind a gesture.

| Below | What changes |
|---|---|
| **1400px** | The toolbar's keyboard hint hides. |
| **1280px** | The inspector **overlays** the grid instead of pushing it, keeping its edge tab ([`UI-SPEC.md`](UI-SPEC.md) §13): the tab's 26px column stays whether the panel is open or not, so opening it moves nothing. |
| **1120px** | The sidebar becomes a **48px icon rail**; labels, counts and both facet groups move into a flyout it opens. |
| **960px** | Sort, density and undo/redo fold into one `⋯` overflow. ★, ⚑ and the view toggle **never** fold — they change what you are looking at. |

**Floor: 900 × 600.** Below that the shell scrolls; the product does not claim to support it.

**The Folders view's tree** (UI-SPEC §2) folds by the view's **own** width, not the window's — the
inspector pushing at 1280 px and up narrows it as much as a small window does: under **900 px**
(PACK-DIRECTORY-NAV §2's "~900 px") the 244 px tree folds behind a **▤ Folders** toggle at the
head of the breadcrumb, the folder keeps the whole width, and the toggle opens the tree over the
folder's left edge (elevation 2) with focus in it; Escape, a press outside it, or choosing a folder
folds it again. Built 2026-11-23 ([bug sweep 1](superpowers/plans/2026-11-23-v2-bug-sweep-1.md)).

**The library toolbar** (ADR-0009 amendment, 2026-11-30) takes the window's two steps by the
view's own width as well: a wide inspector column narrows the view at any window width —
Compare's 700 px for four ([`UI-SPEC.md`](UI-SPEC.md) §13) leaves it 528 px at 1440 — and there
its fixed controls alone are wider than the pane. Under a **720 px** view the hint hides; under
**640 px** sort and grid size fold into `⋯`. Either rule, the window's or the view's, folds them.
Drawn and built in [designs 6](superpowers/plans/2026-11-30-v2-designs-6.md) §3.

**Top bar** (ADR-0009 amendment, 2026-11-17): its controls fold to their icon, label kept as
accessible name and tooltip — the local-inference chip below a 1432 px window, the category tab
labels below 1232 px, the wordmark's name and the search-mode labels below 1032 px. The search
well, health meter and project chip never fold.

**Ordering principle:** decoration first, then chrome that can be recalled on demand, then chrome
that changes state. **The grid is never what shrinks to make room for a control.**

---

## 5. Iconography

- **Style:** 24×24 grid, **stroke-width 1.8**, round caps/joins, minimal fill.
  A faint **gem/diamond motif** ties the set to the theme (status gems, logo star).
- **Sizes:** 16 (inline/rows), 20 (toolbar), 24 (nav), 32 (empty states **and art placeholders** —
  the type mark a card, the Inspector or Quick Look draws where a preview would go).
  **This ladder is the answer** (2026-08-30): the shell shipped a parallel 14/18/22/28/40 and
  `UI-SPEC.md` §0.1 a third reading (nav 16), so all three disagreed. Every `<Icon size>` in the
  shell is now one of these four rungs and nothing else — a fifth value in a diff is a bug, not a
  refinement.
- **Top bar: every icon is the 16 rung** (owner decision 2026-11-19, "make it look good"; chosen
  from screenshots of the v2 web UI at 1440 px and at each fold step — 1420, 1220, 1020 and the
  900 px floor).

  | Role | Rung | Why |
  |---|---|---|
  | Search-mode marks (Tags / AI) | 16 | sits beside a 12 px label; 16 is the cap-to-descender height of that line, so mark and word read as one weight |
  | Search glass, in the well | 16 | the same stroke weight as the marks either side of it; 20 crowds a 32 px well and outweighs the 13 px placeholder |
  | Category tab marks | 16 | as the search-mode marks; and the tabs fold to the icon alone, where 16 in a 38 px tab matches the 16 px nav icons of the rail below it |
  | Project chip caret | 16 | the chevron fills half its grid, so it draws about 8 px wide — the size of the `▾` it replaces |
  | Local-inference mark | 16 | one weight across the bar; folded, it is a 16 px mark in a pill the height of the project chip |

  20 (the "toolbar" rung) was tried and rejected: beside 12 px labels in a 48 px bar the icons
  become the loudest thing in it, and the prototype's control widths cannot hold them. The 16 px
  icon is wider than the glyph the prototype drew, and the contract measures the control at the
  glyph's width — so the label block is centred in the control and lets the difference out evenly
  at both ends (2 to 5 px a side) rather than letting the icon run into its label. Folded to the
  icon alone, a tab or chip is simply its icon and its padding; the two search-mode segments keep
  their labelled icon-slot width, because the search well needs the 14 px at the floor.
  *Known limit:* this is the top bar only. Elsewhere in the v2 web UI an icon given a glyph's slot
  is still drawn at the smaller of its size and the slot — below the ladder — until the same pass
  is made over the toolbar, cards and panels.
- **Glyphs are not the fallback for a missing icon — and they are not missing.** Several notes in
  [`UI-SPEC.md`](UI-SPEC.md) (§1's ⌕, §15's ◉, §13.9's ⧉, §13.6's chain glyph) record a symbol being
  dropped *because the bundled fonts render it as tofu*. **Measured in the running app on
  2026-08-29, that premise is false**: rendering ⧉ ⌕ ◉ ⟡ ⊘ ↺ ⤷ ✕ ✓ ◆ ◇ ✦ ⤢ ⇢ ↧ ⚑ ⧗ ▶ ◼ ★ ✎ ⌗ at
  26px in all three stacks (UI / mono / display) and comparing each bitmap against the `.notdef`
  box produced **no misses** — a browser's last-resort fallback covers what Inter does not, and
  there is no way to opt out of it. (A width comparison says otherwise and is wrong: plenty of real
  glyphs share `.notdef`'s advance, which is how the claim survived.)

  The **decisions stand** — those places use the sprite, and should: one icon system, scalable,
  recolourable, consistent. But the *reason* is design, not capability. Do not drop a glyph on the
  grounds that the font lacks it without re-measuring; that shortcut has already been copied into
  four sections and three commit messages from a single mistaken reading.

- **Color:** each icon's stroke is **baked as its theme-token hex** in the SVG source (the sprite has
  no viewer context to inherit from); an icon that must follow the surrounding text color swaps the
  baked hex for `currentColor` at the point of use.
- **Delivery (current):** the SVG set is the source of truth — `docs/design/icons/` holds one file
  per icon plus the **`icons.svg` sprite** (symbol ids below) and an `index.html` preview. The Svelte
  shell renders the sprite directly (`<use href="/icons.svg#ls-…">`); the retired egui `theme.rs`
  glyph map was the pre-cutover fallback.

**In the sprite** (`docs/design/icons/icons.svg` — 56 symbols, shipped in both that source sprite
and the app's bundled `public/icons.svg`; reference by `<use href="icons.svg#ls-…">`):

| id | Meaning | | id | Meaning |
|---|---|---|---|---|
| `ls-logo` | Logo / wordmark | | `ls-type-all` | All types |
| `ls-nav-library` | Library | | `ls-type-sound` | Sounds |
| `ls-nav-favorites` | Favorites ★ | | `ls-type-model` | Models (3D) |
| `ls-nav-collections` | Collections | | `ls-type-image` | Images |
| `ls-nav-identify` | Identify mode (appraise) | | `ls-type-texture` | Textures |
| `ls-nav-packages` | Packages | | `ls-type-material` | Material (sphere) |
| `ls-nav-traits` | Traits | | `ls-type-sprite` | Sprites (frame strip) |
| `ls-nav-stats` | Stats | | `ls-type-font` | Fonts |
| `ls-nav-duplicates` | Duplicates | | `ls-status-unidentified` | Unidentified `?` gem |
| `ls-nav-trash` | Trash | | `ls-status-identified` | Identified ✓ gem |
| `ls-nav-settings` | Settings | | `ls-status-confirmed` | Confirmed ★ gem |
| `ls-nav-mapping` | Mapping (rules/categories) | | `ls-action-fullsize` | Quick Look / full size |
| `ls-search` | Search (generic) | | `ls-action-clear` | Clear (✕) |
| `ls-search-tags` | Search by Tags | | `ls-action-regenerate` | Regenerate thumbnail |
| `ls-search-ai` | Search with AI (NL) | | `ls-action-expand-open/closed` | Expander chevrons |
| `ls-project` | Project chip | | `ls-action-stage` | Staging tray / shortlist |
| `ls-import` | Import (into project) | | `ls-action-copy` | Copy |
| `ls-download` | Download | | `ls-action-exclude` | Exclude / blacklist (⊘) |
| `ls-play` / `ls-pause` | Transport play/pause | | `ls-action-ai-sieve` | AI sieve |
| `ls-tag-add` | Add tag | | `ls-action-filters` | Filters/facets popover |
| `ls-dependency` | Dependency (with-deps import) | | `ls-folder` | Folder (closed) — pack-browser tree/folder rows |
| `ls-non-content` | Non-content (hidden junk) | | `ls-folder-open` | Folder (open, gold — current path) |
| `ls-color` | Color search swatch | | `ls-file` | File (generic) |
| `ls-variants` | Variants (stacked tile) | | `ls-unitypackage` | Unity package |
| `ls-similar` | Similar (near-dup) | | `ls-view-grid` / `ls-view-list` | View toggle |
| `ls-grid-compact/cozy/large` | Grid density | | | |

All 56 symbols are **folded into the sprite** — there is no "individual files only" set left to
promote. The former promote-on-first-reference list (`logo`, `nav-mapping`, `search`, `search-ai`,
`search-tags`, `project`, `import`, `download`, `play`/`pause`, `tag-add`, `dependency`,
`non-content`, `color`, `variants`, `similar`) is 16/16 in both sprites, and the pre-B7 "Unicode
glyph stand-ins until SVG rendering lands" fallback (the egui `theme.rs` glyph map) was retired at the
B7 cutover.

---

## 6. Status system (the spine)

The single most important visual language. Every asset shows status three ways (color **+** gem icon
**+** label) so it's never color-only.

| Status | Token | Gem icon | Card treatment |
|---|---|---|---|
| **Unidentified** | `--ls-status-unidentified` | `ls-status-unidentified` (`?`) | Muted card, dashed/slate border, name shown as `???`-styled until identified |
| **Identified** | `--ls-status-identified` | `ls-status-identified` (✓) | Normal card, 3px verdant left-border (`--bw-3`, the prototype's — ADR-0023) |
| **Confirmed** | `--ls-status-confirmed` | `ls-status-confirmed` (★) | Gold left-border + faint gold aura on hover |

- **Identify mode** filters to Unidentified and offers batch "Identify." On completion, play a brief
  **appraise shimmer** (≤400ms gold sweep) as the card transitions to Identified — satisfying, not
  distracting; respect `prefers-reduced-motion`.
- A persistent **library health meter** (e.g., "8,420 / 10,000 Identified") lives in the header as a
  thin gold progress bar — turns the backlog into a visible quest.

---

## 7. Core components

> **Screen-by-screen functional spec:** [`UI-SPEC.md`](UI-SPEC.md) owns what each screen shows and
> does; this section owns the reusable components and their visual rules.

### Top bar
Logo + search-mode toggle + global search (§below) + library health meter (`Identified n/total` over a
gold progress bar) + **project chip** (§below) + active AI-profile pill (shows GPU tier / model set,
links to AI-MODELS-BY-GPU). Height 48px, `--ls-surface-raised`. The media-type filter is its own
**tab row** beneath the bar ([`UI-SPEC.md`](UI-SPEC.md) §0.3), not inline chips.

### Search bar
**A box with a mode toggle** ([ADR-0029](decisions/ADR-0029-the-tags-ai-toggle-stays-with-escalation.md),
superseding ADR-0007): a segmented `⟡ Tags | ✦ AI` control (`ls-search-tags` / `ls-search-ai`)
left of the box, as the prototype draws it. Tags: gold accent, typing filters by name/pack/tag
instantly. AI: the **arcane-teal** accent + subtle glow, and the box's glyph turns to `✦`; it runs
on Enter, never on a keystroke, with a pulsing `✦ sieving…` (arcane, 11px, 0.45 ↔ 1 opacity over
1s) inside the box while it works.

The toggle never dead-ends a description: an empty Tags result offers `✦ Ask AI for »query«` as
its empty state's first action (an arcane button), and Enter does the same there. Switching modes
keeps each mode's result. AI with no search model installed says so instead of *"nothing
matches"*. Full behaviour: UI-SPEC §0.1.2–3 and §2 item 6.

### Active-filter bar
The one place that answers "why am I seeing these?". A single strip under the library toolbar, one
removable chip per active constraint, `n of N shown` + **Clear all** pinned right; **not rendered at
all** when nothing is filtered. Chips carry their axis's own colour *and* a shape or a mono axis
prefix (§9: never colour alone), and removing one drives the control it came from — one source of
truth per axis. Anatomy and the chip vocabulary: UI-SPEC §2 item 7.
### Sidebar (navigation + facets)
A single **210px labeled sidebar** (`--ls-surface`), three stacked groups
([`UI-SPEC.md`](UI-SPEC.md) §0.2): **navigation** (Library / Identify / Collections / Packages /
Vocabulary / Stats / Duplicates / Trash / Settings — glyph + label + amber warn-badges for Identify/
Duplicates/Trash counts; Library doubles as the reset-to-everything affordance), then a **STATUS**
facet group (All / Unid / Identified / Confirmed with diamond dots), then a **LIBRARIES** facet
group (one row per Library Source) with a dashed **+ Add source…**. Each facet row shows a
**count** in dim tabular figures; the active row gets a 2px gold left-border + `--ls-overlay` fill.
Unbuilt destinations render a stub screen — never hide the row. *(Supersedes the earlier icon-only
nav-rail treatment.)*

### Asset card (grid) — the "item card"
The hero component. Compact, scannable:
```
┌───────────────────────────┐  ← left border = status color
│      [ thumbnail ]   ◈?    │  ◈ = status gem (top-right)
│                            │
│ ⬡ Beaver_LowPoly      ▾    │  ⬡ = type icon (amethyst=Model)
│ Forest Pack · 1.2k tris    │  stat line (tabular)
│ ⟨animal⟩⟨lowpoly⟩⟨+3⟩      │  trait chips (+overflow)
└───────────────────────────┘
```
- Thumbnail/icon auto-generated; placeholder shimmer while pending.
- Hover: raise + faint type-colored glow; quick actions appear (Preview, Import, Tag).
- Density target: ≥ 5 columns at 1440px; virtualized grid.

**3D previews are vector, and they spin on hover.** A model's card art is not a rendered bitmap but
a **traced contour preview**: a silhouette plus two nested tone bands, painted in the type colour
(`--ls-type-model`) via `currentColor`, so one artifact serves the 32 px list row, the card, and the
780 px Quick Look with no per-size asset. It reads as flat and low-fidelity **by design** — that is
the card language, not a downscaled render.

The artifact stores **four viewpoints** (45° apart), and **hovering the card cycles them** at ~0.45 s
per frame so the asset reads in the round without being opened. Leaving the card returns it to the
hero view — a card at rest is always the same canonical angle, so a resting grid stays scannable.
Only the hovered card animates.

Authoring note: the four views live in one SVG document as `<g id="v0">…<g id="v3">` with only `v0`
displayed, so a web renderer spins it by toggling visibility rather than fetching four images.

*Applies to `model_3d` only.* Textures, sprites and audio keep their raster thumbnail and waveform —
neither gains anything from being vectorised.

### Asset list row (table)
For max density: `[type] name | package | stats (tabular cols) | status gem | tags…`. 32px rows,
zebra via `--ls-surface`/`--ls-surface-raised`, sortable columns.
*(v2 web UI, 2026-11-19: 38 px rows, the prototype's — UI-SPEC §2 item 5 allows 32–38 — with the
zebra as `--ls-row-alt`, no column headers (sorting is the toolbar's), and the card's selection,
focus and pick model unchanged: the grid renders rows or cards from one loop.)*
*(2026-11-30, [designs 7](superpowers/plans/2026-11-30-v2-designs-7.md):* a ranked row — Find
similar's — carries the card's `✦ N%` match chip before its status, its room taken from the stats
column, so the columns after it stay where they are; an unranked row has no such column.)*

### Detail / preview pane — the "stat block"
Split: preview (3D viewport / audio player+waveform / image viewer) over a **stat block**:
- **Header:** type icon + name + status gem + rarity-colored rule.
- **Stats grid** (2-col, tabular): format, dimensions/tris/verts/materials/bones (3D); resolution/
  channels/color space (image); duration/sample-rate/channels (audio); file size; source package.
- **Traits:** tag chips with confidence; AI vs manual vs imported distinguished (see chips).
- **Provenance & license:** a quiet footer line — **source pack(s)**, a **license/attribution** value
  (`ls-non-content`-muted style, never shouty), and any **"imported in <project> → <path>"** records.
- **Actions:** **Stage** (`ls-action-stage`), Import (`ls-import`, with dependency count), Add to collection,
  Re-identify, Edit tags. If the asset is already imported into the active project, the Import button
  shows an **"already imported"** state (see badge below) and asks before duplicating.

### Tag / trait chips
Pill, `--r-pill`, 11–12px. Provenance + confidence encoded:
- **Manual** — solid gold-tinted, no meter.
- **AI** — arcane-teal outline + a tiny confidence meter (filled arc/bar); low confidence = dimmer.
- **Imported** (Unity label) — neutral slate.
- Editable: hover reveals ✕ (remove) / ✓ (confirm). `ls-tag-add` to add.

### Mapping library editor
Two-pane: raw tags (left) → canonical categories tree (right), with rules between. Drag to alias;
rules list with priority. Pinned (manual) assignments get a small lock.

### Staging tray (the shortlist)
A **collect-then-import** dock (`ls-action-stage`), pinned bottom-right. Holds the **active
project's** shortlist — staging is **per-project** ([`DATA-MODEL.md`](DATA-MODEL.md) §9): switching
projects swaps trays, never mixes picks. Items you (or Claude over MCP) stage while browsing appear
in the GUI tray and the Unity panel alike. Compact thumbnail strip with a count badge, a dependency
summary line (`N picks → M files incl. materials & textures`), a **dest subfolder** field, and a
primary **Import all → <project>** (`ls-import`) action; dup-guard conflicts offer Overwrite / Skip
existing ([`UI-SPEC.md`](UI-SPEC.md) §16.2). Empty state: "Stage candidates as you browse, then
import the keepers together." Use `--ls-gold` for its accent (it's an action surface, not an AI one).
*(v2 web UI, 2026-11-19: the `Tray` primitive — fixed bottom-right on `--z-tray`, above the page and
below every overlay, an `<aside>` landmark. It is a dock, not an overlay: no keymap scope, no
trap; §9 has its focus rule.)*

**Empty state** (owner decision 2026-11-19: a message, not a hidden tray). With nothing staged the
tray is put away as its **tab** — a small gold-edged `⟡ Staging` pill in the same corner, floating
on the tray's layer, so it takes nothing from the grid (§4: the grid is never what shrinks) — and
the tab opens the tray on the line above, with **hide** in place of `clear`. Behaviour is
[`UI-SPEC.md`](UI-SPEC.md) §16.2's; both forms are drawn in the prototype (contract states
`library` and `staging+empty`).

### "Already imported" badge
When an asset already has an `import_record` for the active project, mark it with a small **`ls-import`
check badge** in `--ls-success` on the card/row and an inline "in <project>" note in the stat block.
On Import, this turns the action into a confirm ("Re-import? It's already in Assets/…") — never a
silent duplicate. Pair the color with the icon (never color-only, per §9).

Four states, bottom-left of the artwork beside the size tier (UI-SPEC §2.5):

| State | Treatment |
|---|---|
| In the **active** project | `✓ in <project>` in `--ls-success` — check + colour + the project's name |
| In **other** projects only | `✓ in N others`, dim (`--ls-text-dim`) — history, not a warning |
| **Never** imported | no badge at all — absence is the common case and must cost nothing |
| Imported, **source changed since** | `✓ older copy` in `--ls-warning` — the only actionable one |

On a **list row** there is no room for the project name: the check alone, after the name, with the
full text on hover.

### Unreachable file (source unavailable)
The one visual language for "the drive is out" (UI-SPEC §11.1). It has to read as *the drive*, not
as *the app failing* — the difference is the whole design.

| Surface | Treatment |
|---|---|
| **Card artwork** | a hatched plate: 45° repeating stripes over `--ls-bg`, `✕` in `--ls-danger`, the words `file unavailable`. Never a failed `<img>` — a broken-image glyph reads as a bug |
| **List row** | no room for the words: `✕` in `--ls-danger` in the thumb slot, the sentence on hover |
| **Actions that need the bytes** | **inert, never hidden** — keep `tabindex="0"`, set `aria-disabled`, and put the reason in the `title`. Marked by **shape** (strike-through) as well as colour, per §9 |
| **Actions that do not** | stay live. `⤢` Quick Look is the route to the panel that offers Relink |
| **Everything else** | unchanged. Name, pack, tier, tags, stars and the imported badge all still read — that is what an index is for |

A control that vanishes teaches nothing; one that silently does nothing is worse.

*(v2 as built, 2026-11-23 — plan [unreachable files and pack audio](superpowers/plans/2026-11-23-v2-unreachable-audio.md).)*
The plate, the row's `✕` and live `⤢` are as above, for a missing file as for an unavailable
library. The inert actions are v2's one inert-with-reason pattern since 2026-11-25
([conform 3](superpowers/plans/2026-11-25-v2-conform-3.md)): `actions.ts` `whyNot` gives the reason
and `Button` `unavailable` draws it — struck through and dim, `aria-disabled`, the reason in the
`title`, a press doing nothing. A card's controls keep `tabindex="-1"`: they are reached through
the grid's own keyboard model, not by Tab; Quick Look's Stage and Import are tab stops. The plate's
stripes are `--grad-hatch` (the background and the recess, 6 px each); its words are the UI face.

### Project chip
The active registered Unity project shows as a small **`ls-project` chip** in the top bar (next to the
AI-profile chip) — name + a connected/stale dot. Stale (editor closed) dims it and disables "into
project" actions, which then fall back to **Export to folder**.

### Variants, color & 2D previews
- **Variant tile** — a collapsed group renders as a *stacked* tile (`ls-variants`) with a count badge;
  click to fan out members. Reuses the card; the stack edge uses `--ls-border-strong`.
- **Color-coded tags** — chips may carry a `tag.color`; nested groups indent under a parent. Keep AA
  contrast on the label regardless of chip color.
- **Color search** — a row of dominant-color swatches in the filter sidebar; selecting one filters by
  `dominant_color` proximity. Pair each swatch with a hex label (never color-only).
- **Animated sprite preview** — play/pause + FPS + frame scrubber (mirrors the audio transport);
  **pixel-perfect** (nearest-neighbor) by default for pixel art.
- **Material sphere** — preview PBR/MaterialX map sets on a lit sphere in the shared viewport.
- **Font specimen** — alphabet + a sample string at a few sizes as preview/thumbnail.

### Jobs / progress
Identification, ingestion, exports, **and imports** show as a **job tray** (bottom) with per-job
progress + an aggregate header meter. Use `--ls-arcane` for AI jobs, `--ls-gold` for ingest/IO and
import.

### Feedback
- **Toasts** bottom-right, `--ls-overlay`, 1px accent left-border by type (success/warn/danger/info).
  **One action slot**, right of the message: `Undo` when the action is reversible, `Show` when the
  useful next move is to look at what failed. Never both, never three. Lifetime: **6s with an
  action** (twice the plain toast — long enough to read, act, and still get out of the way);
  hovering or focusing the stack freezes every timer in it; **3 at a time**, the fourth collapsing
  the oldest into `+N more`. An undo confirms in its own toast (`Restored 6 assets`) with **no**
  action of its own — redo is Ctrl/Cmd-Shift-Z, not a loop of toasts.
- **Empty states** — one anatomy everywhere (they are where a new user meets a screen, so they are
  the copy that teaches the product):
  - **icon** 32px, stroked, `--ls-text-dim` — the screen's own nav glyph, never a new drawing and
    never an emoji;
  - **title** 15px `--ls-text`, a statement of fact, not an apology (no "Oops", no exclamation mark);
  - **line** 11px dim, one sentence ≤ 40ch, teaching the concept behind the screen — not restating
    the absence the title already named;
  - **action** exactly one, and only when there is something to do here. A screen you cannot act on
    gets no button.
  - **Empty ≠ filtered-empty.** Teaching copy is for a screen with nothing in it; a filtered result
    with no matches is UI-SPEC §2.6 and needs a way *out*, not a lesson. Its first action is the
    main one (for a Tags query, `✦ Ask AI for »query«`); the ways out — Clear all filters, Open
    Identify mode — may follow it.
- **Destructive confirms** are modals with a danger accent; never a bare toast.

### Selection & context menu
- **Multi-select:** click selects; Ctrl/Cmd-click toggles; Shift-click range; marquee drag selects;
  Ctrl/Cmd-A selects all within the current filter. Selected cards get a 2px `--ls-gold` border + a
  check overlay (top-left); a selection count shows in the top bar. Bulk actions operate on the set.
- **Right-click context menu** (`--ls-overlay`, §4 elevation 2): Open, **Quick Look** (Space),
  **Reveal in Explorer/Finder**, **Open with default app**, **Copy name**, **Copy path**,
  Add to / Remove from Favorites (F), Stage, Import…, **Export to folder…** (UI-SPEC §16.2 — it
  needs no project), Add to collection, Edit tags, Re-identify, Find similar, **Remove** (Del — the
  soft delete of §Trash & restore; ADR-0027).
  Engine actions gray out (with a tooltip) when no project is active. The same menu serves single
  and multi selection: opened on a card in the pick set it acts on the whole set, on any other card
  on that card alone; items that need exactly one asset (Open, Reveal, Open with, Find similar) gray
  out for a set. In the v2 web UI the items, their order and their reasons are defined once, in
  `web/src/features/asset/actions.ts`.
- **Text selection: content yes, chrome no.** The shell sets `user-select: none` so dragging across
  a grid never paints a selection, and content opts back in — the inspector, Quick Look, dialogs,
  settings, stat blocks and mono paths. A card's name is a `<button>` (in the v2 web UI the card
  itself is a container and its name is the button stretched over it), so a drag over one can never
  produce a text selection whatever the CSS says: for those, **Copy name / Copy path** in the
  context menu is the route that actually reaches the text. Finding an asset ends in using it
  somewhere else, and a catalog whose names must be retyped by hand has not finished the job.

### View / sort toolbar
A strip above the grid: a **⚑ Filters** button (opens the content-filter popover below; gold fill +
count badge when any filter is active) · a **view toggle** (grid / list / detail) · a **grid-size
selector** (Compact / Cozy / Large segmented control, grid only — the discrete-stop equivalent of a
zoom slider, driving the single persisted `thumb_size`) · a **sort** dropdown (Relevance · Name ·
Type · Size · Date modified · Date added · Status) with an asc/desc caret.

**What ships first** (owner decision 2026-11-19): the prototype's five — **default · name A–Z ·
largest first · smallest first · tri count** — with the direction as part of the choice, no caret.
The list above (type, the two dates, status, relevance as a named key) and the asc/desc caret are
a later addition, made when the engine's library query sorts by them (v2 plan P3 Task 3.6).

*(Date added and Status shipped 2026-08-29; the dropdown had offered neither. **Date added is
`asset.id`** — the row is assigned its id on insert, so that ordering already *is* "when Lodestash
first saw it", and a timestamp column would carry the same information at the cost of three hydrate
queries and a struct field. **Status sorts by lifecycle rank**, not the code string: `discovered`
and `indexed` both read as Unidentified to the user and must sort together, which alphabetical order
would break by putting `confirmed` between them. Unidentified comes first — the point of the sort is
to bring the work to the top.)* View, sort, and grid size **persist**
(app config) so a library reopens the way you left it.

### Content filter popover (⚑ Filters)
A dedicated multi-select **content filter**, distinct from the sidebar facet nav — opened from the ⚑
Filters button, anchored below it (never clipping the viewport edge). Three chip sections that **AND**
together (empty section = no constraint), over the current asset list, composing on top of the facet
selection and search:
- **TRAIT** — the library's tags/traits (most-frequent first) with a search field; selected chips
  arcane-teal. *(Backed by AI tags — P4; shown disabled until then.)*
- **TRIANGLES** (models only) — buckets `≤1k · 1k–3k · 3k–6k · 6k+`; selected violet. Assets without
  a tri count are excluded when the facet is active. *(Backed by 3D metadata — P1; disabled until then.)*
- **FILE SIZE** — the **S / M / L / XL** tiers with their resolved ranges; selected chip tinted by
  tier colour (S success · M sound-aqua · L warning · XL danger). Fully backed by `size_bytes`.
Header "FILTER LIBRARY" + **Clear all**. Every thumbnail carries its size-tier badge (top-right,
tier-coloured). The filter predicate is a **pure, unit-tested** function ([`TECH-STACK.md`](TECH-STACK.md) §5.1).

### Browse views (Flat · Folders) & the Library filter
Assets from many sources must never blur into one anonymous pile — "where is this from?" is answerable
at every level. Two **browse views**, toggled in the view/sort toolbar and persisted:
- **Flat** — every asset in the current filter as one virtualized grid (the default). With more than
  one source in the project, a **Library filter** ("Library: All · Synty · Human3" — the
  `import_source.name` facet, [`DATA-MODEL.md`](DATA-MODEL.md) §10) narrows the grid to one source,
  and each asset's Library Source shows in the inspector stat block.
- **Folders** — a directory browser over the sources: a **breadcrumb** (`All libraries / Synty /
  PolygonCity / …`, clickable segments; **Backspace** = up one level), **folder tiles** (📁 name +
  contained-asset count) for the subdirectories at the current level, then the assets that live
  directly in that folder. The top level lists the project's sources as tiles (single-source projects
  descend automatically). Typing in search while in Folders searches the **current subtree**; the
  media-type tabs keep filtering both tiles' counts and assets. **An in-pack asset browses under its
  pack**: its path gets a synthetic `<pack>/` first segment, because every `.unitypackage` lays its
  contents out under `Assets/…` and one source can hold dozens of them — browsing by the stored
  relative path alone merges every pack into one `Assets` folder, which is the anonymous pile this
  view exists to prevent. This is how a pack-structured library
  (`Synty/PolygonCity/…`) is browsed pack-by-pack before P2 packages land; the sidebar
  Libraries/Packages tree (publisher → category → pack, §above) complements it once package metadata
  exists.
  *v2 web UI (2026-11-23):* the Folders view is the view toggle's third stop, and adds the pack
  browser's persistent left tree (PACK-DIRECTORY-NAV §5) — libraries, then their folders, with
  counts — beside the breadcrumb, the tiles and the folder's assets ([`UI-SPEC.md`](UI-SPEC.md) §2
  "Folders view").

### Drag & drop
- **Drag out:** drag selected asset(s) to the OS — Explorer/Finder, a DCC, or the **Unity Editor** — as
  a native file drag of the underlying path(s). Complements `import_to_project` (drag = a manual drop;
  the panel = a *tracked* import with provenance).
- **Drag in:** drop files/folders onto the window to add a source and ingest (the "Open folder" path).
  Show a full-window drop overlay with a gold dashed border. A drop is answered before anything is
  added: a folder that overlaps no library becomes one, in place; a file, a library, a folder inside
  or holding one is said and left alone ([`UI-SPEC.md`](UI-SPEC.md) §0.6).

### Quick Look (preview peek)
**Space** on the focused/selected asset opens a centered, dismissible large-preview overlay (the
preview-pane content above, read-only) without leaving the grid; Space/Esc closes; arrow keys step to
the next asset. Mirrors OS "quick look" muscle memory.

### Trash & restore
Two verbs, and only two ([ADR-0027](decisions/ADR-0027-remove-and-delete.md)). **Remove** is the
soft delete (`asset.deleted_at`, [`DATA-MODEL.md`](DATA-MODEL.md) §8): the asset leaves every
catalog view, a rescan does not bring it back, and it waits in the **Trash** view in the sidebar,
where **Restore** returns it. **Delete file…** is a danger-accent modal that moves the file to the
OS recycle bin — never a permanent delete — so the copy says where the file goes and that the
recycle bin is where it comes back from. There is no "Empty Trash": a removed asset costs a row.

### Settings / Preferences
A scrollable screen (max content width ≈ 760px, section cards on `--ls-surface`, `--r-lg` radius,
letter-spaced 10px section labels) behind `ls-nav-settings` in the **sidebar** (§Sidebar; the
Library entry is the reset-to-everything affordance, §Browse views). The card-by-card expansion is
[`UI-SPEC.md`](UI-SPEC.md) §11. Groups:
- **Library** (the Sources manager below), incl. a **per-source blacklist** — folder/asset exclusions
  that skip cataloguing (never touch disk); a new field on `import_source`
  ([`DATA-MODEL.md`](DATA-MODEL.md) §1) honoured by the crawler ([`INGESTION.md`](INGESTION.md)).
- **Appearance** — density (§4), follow-OS reduced-motion, and **on-screen (grid) quality**
  (Low/Medium/High): the grid-thumbnail render size, a GPU/perf tradeoff. **Grid-only** — full-detail
  previews are reserved for full-size **Quick Look** (§below), which always renders at full detail.
- **File-size labels** — the byte thresholds behind the **S / M / L / XL** badge and the File-size
  filter: three editable boundaries + an editable cap (0 KB → 10 MB), a live preview track, and a
  reset. Boundaries keep a ≥128 KB gap and the cap stays ≥ XL + 128 KB. A pure `size_tier_of`
  ([`TECH-STACK.md`](TECH-STACK.md) §5.1) feeds the badge, the filter, and the legend. Persisted.
- **AI** — per-modality local/API provider + active GPU profile / identify tier
  ([`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md)).
- **MCP** — enable/configure the **existing** MCP server ([`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2;
  stdio default, optional loopback HTTP) with a per-tool allow-list (identify / tag / search); never a
  second protocol surface, and the MCP↔REST 1:1 invariant holds.
- **Storage** — thumbnail/embedding cache + the **extracted-archive workspace** (location, size caps,
  **retention days** default 7, [`INGESTION.md`](INGESTION.md) §2, **Clear cache / Clear workspace**).
- **Engine** — default export folder, loopback port/token, live-sync, confirm-before-Trash.
- **First-run** — a **Show the first-run setup screen** toggle bound to the same persisted
  `skip_onboarding` flag that dismissing the onboarding panel writes (UI-SPEC §1); off = open straight
  into the library on launch.

### Sources manager
Manage the catalog's `import_source` roots ([`DATA-MODEL.md`](DATA-MODEL.md) §1): **Add folder / Asset
Store cache**, **Rescan**, **toggle Watch**, **Remove from library** (keeps files), with per-source
counts and last-scanned time, plus a recent-libraries list for quick reopen. This is the multi-library
home that the M0 startup-restore builds toward.

### Tag manager
Curate the raw tag vocabulary ([`DATA-MODEL.md`](DATA-MODEL.md) §2): **rename**, **merge** (two tags →
one, re-points `asset_tag`), **delete**, set `tag.color` / nesting (`parent_id`), with usage counts.
Tag-entry fields get **autocomplete** over existing `norm_name`. Distinct from the controlled-vocabulary
**mapping library editor** above — tags stay free-form.

### Duplicate review
Surface dedup groups (BLAKE3 exact + perceptual near-dup, [`DATA-MODEL.md`](DATA-MODEL.md) §5) as a
**review queue**: grouped cards with the keeper highlighted and per-group **keep / merge tags / move to
trash** — **never auto-delete**. Reachable from the sidebar with a count.

### Undo / redo
Catalog mutations — tag add/remove/confirm, collection membership, mapping apply, move-to-trash — are
**undoable** (Ctrl/Cmd-Z / Ctrl/Cmd-Shift-Z) with a brief toast ("Removed 3 tags · Undo"). Ingest/scan
and engine imports are **not** undoable (jobs / external side effects) — confirm those up front instead.

---

## 8. Motion

Subtle, fast, purposeful. Durations are `--dur-<ms>` tokens; the prototype's working set is micro
120 ms (hover, most transitions), 150–200 ms (menus, panels) and 400 ms (reveals), with longer
values only for loops such as the shimmer.

`prefers-reduced-motion: reduce` is a **required second column**, not a nice-to-have — it removes
movement, never information. Anything that was *telling* you something still says it.

| Animation | Default | Reduced |
|---|---|---|
| Identify shimmer (Unidentified→Identified) | gold sweep, ~0.6s | flips instantly |
| Model hover-spin (card art) | rotate 8° + scale, 0.8s | hero view holds still |
| Appraisal / job progress | bar eases, accent glow | bar jumps, no glow — it still updates |
| Toast enter / leave | rise + fade | fade only, same timing |
| Card hover action tray | opacity 120ms | instant (`pointer-events` still follows visibility) |
| Inspector open / close | width eases 180ms | snaps |
| Modal / onboarding entry | `lsRise` + scrim blur | no rise; the scrim still dims |

Progress meters animate smoothly; never spin gratuitously.

---

## 9. Accessibility

- **Contrast:** body text ≥ 4.5:1, large/secondary ≥ 3:1 against its surface. Verified for the tokens
  above on `--ls-surface`/`--ls-surface-raised`.
- **Never color-only:** status, type, provenance always also carry an icon/label/shape.
- **Focus:** one ring, everywhere — a single global `:focus-visible` rule sets
  `box-shadow: var(--ring-focus)` (`0 0 0 2px #FFD98A`; `--el-focus-ring` in the old `ui/`), so
  card, list row, trait chip, facet row, nav row, type tab, icon button, select and the search box
  all inherit it. *(The old `ui/` used `role="button"` spans where a nested `<button>` would be
  invalid HTML. The v2 web UI has none: a card is a container whose controls are siblings, each a
  real `<button>` — spec §9.2 rule 4.)* Three rules that are the whole recipe:
  - **`:focus-visible` only, never `:focus`.** A mouse click must not leave a ring behind it — that
    is what makes people reach for `outline: none` and lose keyboard focus altogether.
  - **Never layout-shifting.** It is a shadow, so nothing reflows when it appears; on a card it
    *stacks* with the selection ring rather than replacing it.
  - **Never colour alone.** Focus is a ring; selection is a border **plus** ring; status is a left
    rail **plus** a gem. Three facts, three shapes.
- **Keyboard nav:** **Space** = Quick Look, **Enter** = open, **Del** = move to Trash (the lead
  selection only), `/` focuses search, Ctrl/Cmd-A picks every card on the current page. The full
  map with its contexts and precedence lives in **UI-SPEC §0.4**, which owns it — this line
  names the keys the accessibility contract depends on, and it drifted from that table until
  2026-08-26 (`Del` and `/` were here, absent there, and implemented in neither). The **grid is one tab stop** — a roving `tabindex` keeps exactly
  one card tabbable and the arrow keys move within it, so Tab never walks 50–100 cards to leave the
  grid. Arrows move the lead selection (↑↓ by a whole row), **Home/End** jump to the ends, and
  **Shift** with an arrow or a click extends the *pick set* the bulk bar acts on.
  *(The old `ui/` read the row length off the resolved `grid-template-columns`. The v2 grid counts
  its columns once per resize from its observed width — the arithmetic `auto-fill` does — and lays
  out with that count, so the keyboard's rows are the drawn rows and no style is read per key
  press.)*
  **A card's own buttons** (pick box, ☆, ⤢, stage, the pack link, chips) follow one pattern, the
  ARIA grid's "cell that contains widgets": they are never tab stops; **F2** on a card moves focus
  to its first button, the arrows step through that card's buttons, **Esc** or **F2** returns to
  the card. Each button's action is also a key or a context-menu item (Menu key / Shift-F10 opens
  it at the card), so F2 is a convenience and never the only road. The grid is an ARIA `grid`; each
  card is a `gridcell` that states its own `aria-rowindex` / `aria-colindex`, because the cards
  must not change parent when the column count changes — the inspector opening changes it, and a
  card rebuilt under the keyboard loses focus.
  **Focus follows the lead**: if the two came apart, Tab would return you to a card the inspector is
  not describing, and the ring would point at the wrong asset.
  **Overlays and docks** *(v2 web UI, 2026-11-19)*. An overlay — menu, popover, dialog, Quick Look —
  pushes a blocking keymap scope, so nothing global fires behind it, and gives focus back to what
  opened it when it closes (Quick Look: to the card of the asset last shown). A **dock** — the
  staging tray — is part of the page: no scope, no trap, inert under a modal like the rest of the
  page. It shares one rule with the overlays: leaving it never drops focus on the document — `Esc`
  inside it, or the dock disappearing with focus inside, returns focus to where it came from.
- **Hit targets:** ≥ 28px in compact, ≥ 32px comfortable. In mockup content ≥ 44px.
- **Motion/again:** reduced-motion respected per the §8 table; no essential info conveyed by
  animation alone.

---

## 10. Developer handoff

- **Tokens are CSS custom properties** (`--ls-*`, `--fs-*`, `--sp-*`, `--r-*`) — mirror them as a
  single source (e.g. a `tokens.css` / a Rust `theme.rs` constants module for the egui build). The
  style guide HTML defines the canonical values in `:root`.
- **egui mapping:** translate tokens to an egui `Visuals`/`Style` (dark base; `widgets` fills =
  surface/raised/overlay; `selection`/`hyperlink` = gold; accent overrides per component). Keep the
  named constants 1:1 with the CSS tokens so design and app never drift.
- **Icons:** consume `design/icons.svg` by symbol id; size via CSS `width/height`, color via
  `color`/`currentColor`.
- **Naming:** components and states use the status vocabulary from this doc (Unidentified/Identified/
  Confirmed) and the icon ids — so design specs, code, and tickets share one language.

---

### Quick reference card
- **Dark-first**, glow over shadow, surfaces lighten as they rise.
- **Gold = brand/action, Teal = AI, type colors = category, status colors = rarity.**
- **Every asset = type icon + status gem + stat block.** One glance tells you kind/status/identity.
- **Density is a feature** — tabular numerals, 13px body, 32px rows — but always paired with hierarchy.
- **Theme in accents, never legibility.** Honor reduced-motion and AA contrast.
