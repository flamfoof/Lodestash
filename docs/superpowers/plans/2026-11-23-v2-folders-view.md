# v2 — the Library's Folders view and a virtualised list

> 2026-11-23, branch `v2/folders-view` off `rewrite/v2` 90a04a0 (rewrite/v2 cf8e868 merged in
> before the final gates). Closes two items of [HANDOFF §5](../../HANDOFF.md)'s P7 line: the
> Library's Folders view and list virtualisation. Board card **V2-FV** ([KANBAN](../../KANBAN.md)).

## Governing docs

- [UI-SPEC §2](../../UI-SPEC.md) — the view toggle's three stops (owner decision 2026-11-19: the
  Folders stop arrives with the Folders view), item 5 "(virtualized)", *Pagination*, and the
  **Folders view** paragraph this work adds; §0.4 (Backspace = up one level).
- [DESIGN-GUIDELINES §7 "Browse views"](../../DESIGN-GUIDELINES.md) — breadcrumb, folder tiles
  with counts, then the folder's own assets; an in-pack asset browses under its pack's name.
- [PACK-DIRECTORY-NAV §2/§5](../../design/PACK-DIRECTORY-NAV.md) — the 244 px persistent tree,
  `direct (recursive)` counts. v1's `FoldersView.svelte` / `folder_page` (on `main`) for behaviour.
- [ENGINE-API §2](../../ENGINE-API.md) — `query_assets` (keyset paging, `total_is_lower_bound`),
  `package_tree`, and the two additions below.
- The prototype draws no Folders view (its toggle has two stops), so there is no contract state
  to measure: behaviour is held by the app gate on real data, and the differences are
  [`DEVIATIONS.md`](../../design/DEVIATIONS.md) rows.

## Decisions

1. **One value for the toggle.** `UiLayout` gains `folders`. The engine stores it as the config's
   existing `web.browse = "folders"` (v1's browse view), so the flat view's row style is kept
   beside it — leaving Folders by ⊞ or ☰ sets both.
2. **A tree and the spec's tiles.** The task asked for a tree (libraries → folders) and the spec
   draws breadcrumb + tiles + assets; both are built: the tree on the left (PACK-DIRECTORY-NAV's),
   the breadcrumb, tiles and cards on the right. The folder's assets are **cards** (the grid,
   paged); the list layout stays the flat view's.
3. **A level is read, not the tree.** `library_folders` answers one level (bounded: one grouped
   scan of the rows under it, one row per folder, paged by offset), so a library of thousands of
   folders never answers its whole tree. A pack is a folder named after it (the browse path).
4. **The list stays paged and is virtualised within the page.** UI-SPEC had the list as "a single
   virtualized scroll"; over keyset cursors and a total that may be a lower bound that means
   accumulating pages client-side. The task asked that it work with the pager, so it does — and
   the spec now says so. Cost accepted: a list of more than 500 still pages.
5. **The grid is not virtualised.** One page bounds it and only that page decodes thumbnails
   (UI-SPEC §2 *Pagination*); the "(virtualized)" in item 5 is the list's.

## Tasks

- [x] Core: `ListingFilter.folder` (`FolderScope {path, subtree}`) over `BROWSE_PATH`;
      `Catalog::library_folder_level`, `library_folder_roots` (on `CatalogReader`). Tests:
      `catalog/tests_folders.rs` (sibling-prefix, non-ASCII, pack segment, facets, Trash).
- [x] Protocol + engine: `library_folders` (UI, read); `query_assets` `folder` / `subtree`
      (skipped when absent, so no existing cursor's signature moves); `UiLayout::Folders`,
      `UiPrefs.folder`. Tests: `ops/tests_folders.rs`, `ops/frame.rs`, `lodestash-api` frame and
      catalog tests.
- [x] Web: `features/library/folders.ts` (model, keys), `FolderTree.svelte` (APG tree),
      `ui/FolderTile`, `TreeRow`'s `treeitem` form, `app/folders.svelte.ts` (levels as resources,
      `useResources`), LibraryScreen's folders branch, the toolbar's third stop, prefs.
- [x] List virtualisation in `AssetGrid` (`listWindow`), measured on 10,000 rows.
- [x] Gate: two app-gate behaviours (`folders:`, `list: virtualised`); `DEVIATIONS.md` rows.
- [x] Docs: UI-SPEC §2, DESIGN-GUIDELINES §7, ENGINE-API §2, KANBAN, HANDOFF §5, this plan.

## As built

**Engine.** `library_folders` (`GET /v1/library/folders`): `library_id` absent → the libraries
holding a match, each a node with `path: ""`; with it, the folders of `path` in that library —
`{library_id, path, name, direct, recursive, has_children}` in name order (Unicode-lowercased,
then as written), `total`, `next_offset` (`limit` 200, ≤ 1000). The counts follow every
`query_assets` facet, a search included (`read_sql::counted_filter`). 404 an unknown library; 400 a
path with no library, an empty / `.` / `..` segment, or a facet `query_assets` would refuse.
`query_assets?folder=` needs exactly one `library_ids`; `subtree=true` widens it to everything
under the folder. Measured at **100,000 assets** (release build, `a_level_at_100k_assets_costs_its_subtree`,
`#[ignore]`d): roots 35 ms, the library's top level 104 ms, a 10,000-asset folder 28 ms, a
100-asset leaf 18 ms; a leaf's first page of 100 16 ms, its count 16 ms. The floor (~15 ms) is a
scan of the library's rows: the browse path is an expression, so no index serves a prefix.

**Web.** The tree's levels are one resource per page (`useResources` acquires a key that joins the
set and releases one that leaves, so opening a folder refetches nothing already read). Where the
view *is* is the engine's (`prefs.folder`, written debounced like the rest); what is open is the
window's — the path to the place is opened again on a reload. A kept library that is gone (`404`)
sends the view to the top. With one library the top is skipped; the sidebar's library facet keeps
the tree to its library.

**The list.** `AssetGrid` in `layout="list"` draws `listWindow(top, height, rowHeight, n)` — the
rows in view of the nearest scrolling ancestor, 8 rows of overscan each side, 40 before anything is
measured — each row absolutely placed (`top = index × row height`, the height measured from the
first row drawn) inside a `RowFrame` as tall as every row, plus the tab stop and the focused row
wherever they are. Keys move the lead; the lead's row is drawn, then focused, and focusing scrolls
it in. Measured in vitest/jsdom on a **10,000-row page** (`AssetGrid.virtual.svelte.test.ts`):
24 rows drawn at mount (171 ms, of which jsdom spends ~5–7 ms building each row), 33 while
scrolling; a scroll step of two rows median 11 ms, worst 20 ms; a jump that redraws the whole
window median 43 ms. Unvirtualised the same page would build all 10,000 rows — at that rate, about a minute in jsdom (an estimate, not run). On
the fixture (19 rows) the app gate checks `aria-rowcount`, the rows drawn and End.

**Gates** (final, after merging rewrite/v2 cf8e868): see the last commit's message and KANBAN V2-FV.

## Deviations (`DEVIATIONS.md`)

- The view toggle's third stop: `library.view` 32 px wider, and the toolbar controls left of it and
  the ⚑ popover 32 px further left, in the Library states.
- The Folders view itself (no anchor: no contract state draws it).

## Not done / open

- The prototype does not draw the Folders view; a contract state for it waits on a drawing.
- What is open in the tree is not kept across reloads (only the place).
- The tree has no responsive fallback below ~900 px (PACK-DIRECTORY-NAV §2's) — at the icon-rail
  width it keeps its 244 px. *Built 2026-11-23* — [bug sweep 1](2026-11-23-v2-bug-sweep-1.md),
  item 5.
- Keyboard navigation still does not cross a page boundary (UI-SPEC §2 *Pagination*); the list is
  not one scroll over every page. *Crossing built 2026-11-23* —
  [bug sweep 1](2026-11-23-v2-bug-sweep-1.md), item 4.
- A search's folder counts during M41's name-key backfill find names not yet keyed by their
  full-text hits only (`counted_filter`).
