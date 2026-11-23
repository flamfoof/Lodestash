# v2 — the tag editor, the collection picker and Find similar

> 2026-11-23, branch `v2/tags-collections-similar` off `rewrite/v2` (cf8e868; 136ad05, the
> Folders view, merged in). The three asset actions [`HANDOFF.md`](../../HANDOFF.md) §5 listed as
> missing in v2 and `web/src/app/gaps.ts` disabled: **Edit tags…**, **Add to collection…**,
> **Find similar**. Behaviour is owned by [`UI-SPEC.md`](../../UI-SPEC.md) §2 (items 4a, 4b, 8)
> and §13; the menu by [`DESIGN-GUIDELINES.md`](../../DESIGN-GUIDELINES.md) §7; similarity by
> [`IDENTIFICATION-AND-SEARCH.md`](../../IDENTIFICATION-AND-SEARCH.md) §5; the wire by
> [`ENGINE-API.md`](../../ENGINE-API.md) §2. The prototype draws none of the three
> ([`DEVIATIONS.md`](../../design/DEVIATIONS.md) has a row for each).

## Goal

1. **Tag editor** — one asset or a pick set: add and remove with the vocabulary offered, tags shown
   as stored (`free:rock`), provenance kept (the person's edits are the person's), through
   `actions.ts` intents and the existing `tag_assets` / `untag_assets`.
2. **Collection picker** — pick existing / create new, for one asset or a set, through the existing
   collection operations.
3. **Find similar** — the Library ranked by the engine's embedding neighbours, saying why when there
   are none (consistent with ADR-0029's no-model message); compare if the spec or prototype has it.

## Decisions

- **No new architecture.** Each dialog is a presentational feature component
  (`features/tags/TagEditor.svelte`, `features/collections/CollectionPicker.svelte`) driven by an
  app flow (`app/TagEditFlow.svelte`, `app/CollectFlow.svelte`) shaped like `DeleteFlow`:
  `edit(ids)` / `collect(ids)` opens it, every press is one mutation through `Mutations`, and the
  dialog draws the assets its owner hands in, so a write shows when the catalog is re-read —
  nothing keeps a copy of a tag or a membership. `LibraryApp` only routes the three intents.
- **Tags as stored.** A row per `namespace:value`; a bare typed name goes in `free` (the engine's
  default), `ns:value` names its namespace. **✓ keep** writes a model's or importer's tag again as
  `manual` beside theirs — never rewriting theirs — and **✕** is `untag_assets`, which removes
  every source (the person says it is wrong). The vocabulary is `list_tags` (namespace, value,
  count — the UI may call an `Agent` read) after the person's traits (`list_traits`).
- **Only the person's namespaces.** The writer accepts a person's tag only in
  `HUMAN_NAMESPACES` (`lodestash-core` `catalog/tagbatch.rs`) and answers anything else with a
  bare "The tag was not saved." (found by the app gate's first run). No operation answers that
  list, so `features/tags/tags.ts` `PERSON_NAMESPACES` repeats it: the editor says why under the
  field and sends nothing, offers no suggestion it could not write, and draws no ✓ keep / + all
  on an importer's or a measured tag. Cost: two copies of one list until the vocabulary operation
  (ENGINE-API §8.5 `get_vocabulary`, proposed) answers it.
- **Unidentified assets are left out** of Edit tags…, as the bulk bar leaves them out (UI-SPEC §2
  item 4): `edit-tags` `applies: identified`, unavailable with only Unidentified ones.
- **A set's membership is not read per asset.** For one asset the picker shows
  `asset_detail.collection_ids`; for a set, reading every member's detail would cost a request per
  asset, so `+ name` adds the set (an asset already in stays in once — `changed` says how many
  were new) and the chip shows ✓ for what was added while the dialog is open.
- **Find similar needs one UI operation.** `find_similar` (an agent tool) answers the agent summary
  and `[]` both for "no embedding" and "nothing close". The UI needs the grid's `AssetSummary` and
  the reason, so **`similar_assets`** (`GET /v1/library/similar/{id}`, `Ui`, read-only) answers
  `{assets, embedded}` — the same KNN over the resident snapshot, bounded to 1–200 (default 50).
  UI-only: the agent already has its tool, so the MCP↔REST 1:1 invariant is untouched. The
  "no model" sentence is the app's own `aiUnavailable` (ADR-0029's), shown only when the asset has
  no embedding: ranking needs no loaded model, the stored vector is the query.
- **Find similar is a Library mode, not a route.** `similarTo` in `LibraryApp` swaps the page for
  the neighbours under `screens/SimilarScreen.svelte` (LibraryScreen with a head, as Favorites
  is); the Library's filters wait behind it, and ← Library, the sidebar, the search box, a facet
  or a tag search leaves it. Tradeoff: it is not in the URL or history, so a reload returns to the
  plain Library.
- **Compare is not built.** UI-SPEC §13 specifies a two-asset compare pane, but the prototype does
  not draw it and the visual authority is the prototype (ADR-0023) — the same reason §5's queue
  waits. Recorded in UI-SPEC §13.

## Tasks

- [x] Engine: `SimilarAssetsArgs`, `SimilarAssets`, `similar_assets` in the catalog;
      `Engine::similar_page`; HTTP test on seeded vectors (no model loaded).
- [x] Web data: `reads.similar`, `reads.vocabulary`, `writes.createCollection`.
- [x] Tag editor: `features/tags/tags.ts` (`parseTag`, `tagRows`, `suggestions`) + tests;
      `TagEditor.svelte`; `TagEditFlow.svelte`.
- [x] Collection picker: `CollectionPicker.svelte`; `CollectFlow.svelte`.
- [x] Find similar: `SimilarScreen.svelte`; `LibraryApp` wiring.
- [x] `gaps.ts` emptied; `actions.ts` `edit-tags` rule; tests (`App.test.ts`, `gaps.test.ts`,
      `actions.test.ts`, `library.test.ts`).
- [x] App gate: the old "disabled, says why" check replaced by three behaviours.
- [x] Docs: UI-SPEC §2/§13/§19, ENGINE-API §2, IDENTIFICATION-AND-SEARCH §5, DEVIATIONS, KANBAN,
      HANDOFF §5.

## As built

- **Engine** (`crates/lodestash-engine/src/ops/library.rs` `similar_page`): ranks on the agents'
  reader, as `find_similar` does (asked inside the library reader's consistent transaction, the
  first version answered "The catalog query failed"; the cause was not pinned down) — then draws the summaries in one read transaction, as a page.
  *Cause found 2026-11-23* ([bug sweep 1](2026-11-23-v2-bug-sweep-1.md), item 1): the snapshot
  build began a nested transaction; it now joins, and `similar_page` is back in one read.
  `crates/lodestash-api/tests/library.rs`
  `similar_assets_ranks_the_neighbours_and_says_when_it_cannot`: nearest first, itself left out,
  `limit`, a removed asset spending no slot, `embedded: false`, `404`.
- **Web**: as Decisions. `App.test.ts` "Edit tags…, Add to collection… and Find similar" drives all
  three on the scripted engine — the namespace on the wire, keep and remove, Undo by op id, `on 1
  of 2` and + all, toggle and create-and-add with a taken name said in place, the ranking in the
  engine's order and ← Library, and the three empty states.
- **App gate** (`web/e2e/lib/app.mjs`): `edit tags:` (written as `manual`, read back from
  `asset_detail`, removed), `add to collection:` (a new collection with the asset in, read back;
  a taken name refused under the field, not a toast), `find similar:` (every identified fixture
  asset carries a stand-in `fixture` vector, so the cards must be `similar_assets`' answer in its
  order, the asset itself not among them; then ← Library). Its first run found the namespace
  refusal above.
- **Gates** (2026-11-23): `cargo test --workspace` 956 passed, 0 failed; clippy `--tests -D
  warnings` clean; `cargo fmt --check`; `protocol-schema --check`; `web:check`; vitest 746;
  `design:tokens`, `design:check`; gallery gate 563 checks, 0 failed; app gate 525 checks,
  0 failed; `check-docs` 0 dead, `check-board` 0 stale.

## Not done

- **Compare** (UI-SPEC §13, two picked) and the inspector's **SIMILAR IN YOUR HOARD** (§13.8):
  to be drawn in the prototype first; `similar_assets` can answer the latter.
- No similarity **score** on a card (`✦ NN%`): the cards would need a field the grid does not draw.
- A pick set's per-asset collection membership is not shown (see Decisions).
- The inspector's `+ trait` quick-add and the bulk bar still write a bare name into `free`
  whatever the trait's namespace; the editor writes a trait's own namespace. Harmless while every
  trait is `free`; a future ticket if traits get other namespaces. *Fixed 2026-11-23* by
  [bug sweep 1](2026-11-23-v2-bug-sweep-1.md), item 2.
