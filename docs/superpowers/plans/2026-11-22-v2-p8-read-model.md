# v2 P8 — The SQL-Backed Read Model

> 2026-11-22 — written, and steps 1–4 built, on `v2/p8-read-model`.

**Goal:** the last engine item of P8 that the rewrite plan names, "SQL-backed read model": the
Library's reads answered by SQL against the catalog instead of from a whole-catalog snapshot
rebuilt every time the catalog generation moves — with every `/v1` answer byte-for-byte what the
snapshot answered. Done when the plan below is written, the first slices are built behind the
existing operations, equivalence is proven on the fixture catalog and on randomized catalogs, the
gates are green, and what remains is listed.

**Branch:** `v2/p8-read-model` off `rewrite/v2` (e616a91). Not pushed. No web UI changes, no wire
change.

## What "SQL-backed read model" means here

Read from the docs, then confirmed against the code:

- The v2 spec §4.3 moved the desktop's `library.rs` snapshot into the engine "unchanged in
  semantics" as a **generation-checked cache** — `Engine::read` rebuilds it whole when the catalog
  generation moved — and says "a SQL-backed paged/faceted listing replaces the snapshot later
  (§13); the snapshot's tests are its contract". §15 accepts its "whole-library memory and rebuild
  cost until P8", sized against ~8k assets.
- The architecture review (R1) is why: the read facade was "an in-memory snapshot of the whole
  library, reloaded in full after every user write", while the agent facade answered the same
  questions with per-request SQL and different shapes.
- In the code (`read_model.rs`, 3.9k lines): `Library::reload` runs about a dozen whole-catalog
  queries (every source's loose, in-pack and extracted rows, perceptual hashes, previews,
  favourites, tags, import states, dismissals) into `Vec<Row>` + `HashMap`s. ~25 operations read
  it through `Engine::read`, and any one of them pays the rebuild if a write happened since.
  `query_assets` filters, sorts and keyset-pages it in Rust; `library_counts` folds it.

So, concretely: **list/filter/sort/facet reads are answered by SQL against the catalog**, with
the parts SQLite cannot compute exactly (below) done in Rust over narrow rows, and **no read on
the Library's path builds or waits for the snapshot**. The snapshot stays until its last consumer
moves; it is then deleted with `Engine::read`.

## The problem, measured

`crates/lodestash-engine/tests/read_model_bench.rs` (ignored; `cargo test -p lodestash-engine
--release --test read_model_bench -- --ignored --nocapture`) builds a **100,000-asset** synthetic
catalog in a temp dir (`tests/support/synthetic.rs`: 5 libraries, ~2,000-asset packs, 60% in-pack
/ 28% loose / 12% extracted, tags, previews, favourites, trash, failures, duplicate groups; 79 MB
on disk), starts an engine on it with no model and nothing to appraise, and times each read
(median of 9; heap counted by a global allocator). The base commit (e616a91) and this branch were
run alternately, twice each, on the same machine; the figures are the two runs' range.

| read, 100k assets | before (snapshot) | after (SQL) |
|---|---|---|
| snapshot build / rebuild | 375–433 ms, **+96.7 MB held**, 109 MB peak | (not on the Library's path) |
| `query_assets`, first page — warm | 19 ms | 61–70 ms |
| `query_assets`, third page (cursor) — warm | 19–21 ms | 59–65 ms |
| `query_assets`, `size_desc` — warm | 22–25 ms | 63 ms |
| `query_assets`, text "rock" — warm | 37–38 ms | 81–89 ms |
| `query_assets`, models in the ≥6k bucket — warm | 6–7 ms | 16–17 ms |
| `query_assets`, tag "stone" by name — warm | 11–15 ms | 49–53 ms |
| `library_counts` — warm | 57–68 ms | 105–109 ms |
| **after a write:** `query_assets`, first page | **472–573 ms** | **87 ms** |
| **after a write:** `library_counts` | **521 ms** | **132–133 ms** |
| **after a write:** one `asset_thumb` | **436 ms** | **0.3–0.5 ms** |

"Warm" means no write since the snapshot was built — the snapshot's best case. Any write (a star,
a tag, an agent's write, a background measurement) moved the generation and made the next read of
*any* snapshot-backed operation rebuild all of it, holding ~97 MB, while every other snapshot
read queued behind the lock. During a scan or an Identify pass the generation moves every few
hundred milliseconds, so the snapshot's warm case is the exception exactly when the library is
busy.

## Design

**One definition of the library's rows** (`lodestash_core::catalog::listing`). The snapshot was
the union of three per-source hydrate queries — loose files, in-pack assets, extracted ones.
`ROWS` + `IN_LIBRARY` are that union as one predicate; every new query is over it. In SQL:

- `listing_keys(ListingFilter)` — the rows a Library query keeps: trash or live, media-type codes,
  stored status codes, libraries, a pack's / a collection's / the failed assets (each live only, as
  the snapshot's `only` sets were), favourites (starred **and live**), tag values (any of). Answers
  `(id, rel_path, size, tris, favourite)` — narrow.
- `library_rows(ids)` — everything the snapshot's `Row` held for those ids (path parts, pack
  locator, preview and favourite flags): what a page's summaries and the byte routes need.
- `library_tallies()` — the rows counted by type, status, trash, in-pack and favourite, aggregated
  in Rust (a `GROUP BY` sorts every row: 111 ms against 34 ms at 100k).
- `library_duplicate_members()`, `staged_library_ids()`, `media_type_codes()`, `status_codes()`.
- `CatalogReader::consistent(f)` — one read transaction, so a page's keys and the summaries drawn
  for them cannot straddle a write.

**What stays in Rust, shared not re-written** (`lodestash_engine::read_sql`): the name key (the
file stem, Unicode-lowercased — SQLite's `lower()` is ASCII-only), the triangle buckets and size
tiers (`ContentFilter::passes` with the person's tiers), the substring half of search, the
full-text ranks (`read_sql::search_ranks` / `ai_ranks`, which the snapshot now calls too), and the
order: `(primary, name key, id)`, a total order, so keyset paging is stable. The page is
*selected* (`select_nth_unstable`), not the whole match sorted. Stored codes are mapped through the
same parsers the snapshot used (an unknown status reads as `discovered`, an unknown media type
matches no type filter), so a code this build does not know answers the same both ways.

**Connections.** The SQL reads run on a read-only connection of their own
(`Engine::with_library_reader`), not the agents' — a long agent read does not hold up a page, and
the snapshot's rebuild lock is not on their path.

**What moved** (this branch): `query_assets`, `library_counts`, the Identify screen's backlog
counts (`identify_progress`, polled through a pass; a library's backlog job), and the per-asset
byte routes — `asset_thumb`, `asset_mesh`, `asset_slot_texture`, `asset_waveform`
(`Engine::library_row`; `asset_file` already read the catalog directly). A grid page and its
pictures read no snapshot.

**Proof** (`crates/lodestash-engine/src/tests_read_sql.rs`). The snapshot's answers are kept as
the oracle (`Engine::library_query_snapshot`, `Engine::counts_snapshot`, `Library::query` — all
`#[cfg(test)]` now). On the fixture catalog (19 + 2 assets) and four randomized 300-asset catalogs
(non-ASCII case folding, dotted and extension-less names, an unknown media type and status,
missing files, deleted files, lost pack locators, negative and >u32 triangle counts, trashed
favourites, trashed tray and collection members, kept and stale-kept duplicate groups): every page
of ~70 random queries' cursor walks, every sort walked whole, `library_counts`, and — for every
asset id and three that are none — what the byte routes read (known or not, path, type, pack
locator, albedo, slot textures, stored preview); again after a write. Mutating the SQL path in
six places it could plausibly diverge (ASCII lowercase, the deleted-file and lost-locator rules,
favourites in the Trash, tag name vs normalised name, the kept-group check, trashed tray members,
the `u32` triangle cast, unknown statuses, the missing-triangles sort) fails the tests each time.

**Indexes.** None added, so no M38: nothing measured needed one. The narrow filters already ride
indexes (`idx_asset_media`, `idx_asset_status`, `idx_asset_favorite`, `idx_asset_package`,
`idx_assettag_tag`); the Trash listing (8 ms at 100k with 8% trashed) and the duplicate members
(12 ms, on `idx_asset_hash`) are scans not worth an index; the whole-library listing (~42 ms) and
the tallies (~34 ms) read every row by design, which no index changes.

## The tradeoff

A warm Library read now costs its query — ~60–90 ms at 100k for a whole-library page, ~3x the
snapshot's warm in-memory answer — in exchange for no rebuild after a write (~5x faster there),
none of the ~97 MB the snapshot holds once nothing reads it, and reads that no longer queue behind
one lock. What it makes harder later: the order is still computed in Rust over every matching
row (the name key is not in SQL), so a whole-library page stays O(library); getting it to O(page)
means storing the name key — a column every path that writes `rel_path` keeps, or a generated
column over a Unicode-aware SQL function every connection registers.

## Migration steps

1. ~~Core: the row predicate and the listing, row, tally, duplicate, staged and code queries; a
   read transaction.~~ *Done.*
2. ~~Engine: `read_sql` (ranks, order, keyset page, rows, thumb job, counts); a Library reader.~~
   *Done.*
3. ~~`query_assets` and `library_counts` on SQL; the snapshot path kept as a test oracle;
   equivalence on fixture and randomized catalogs.~~ *Done.*
4. ~~The byte routes and the Identify backlog counts on SQL.~~ *Done.*
5. **Per-asset screens:** `asset_detail` (its `abs_path` and library name), `staging_tray`,
   `reveal_asset` / `open_asset`, `delete_files`' targets and roots (`write_targets`, `roots`), the
   bridge's `known_source`, `source_root`, `unity_cache_candidates`, `connect`'s roots, the identify
   estimate's tagging-queue count. Each is a `library_rows` / `source_infos` / one-count lookup;
   each gets an oracle comparison like `media_agrees`.
6. **Whole-library screens:** `collections` (per-collection preview items), the Packages screen
   (`packages`, `pack_tree`, `pack_details`), Stats (`stats`, `tag_graph`), Duplicates (exact
   groups by `library_duplicate_members` + `library_rows`; near-duplicates need the perceptual
   hashes of up to 4,000 rows, a bounded read), `sources` and a scan's `known_sizes`, storage usage
   and reclaim (`referenced_workspace_paths` is already SQL). These are aggregates; most become one
   `GROUP BY` or a bounded read. Equivalence the same way.
7. **Delete the snapshot:** `Library`'s rows and maps, `reload`, `Engine::read` /
   `ReadModelGuard` / `ReadError::Rebuild`, `Engine::reload`, the `GridQuery`/`page`/`focus_order`
   path if nothing calls it by then (the appraise focus is set from the web's own page today), and
   the oracles with them — the equivalence tests are then rewritten as fixed expectations on the
   fixture catalog. ARCHITECTURE §5 and the v2 spec §4.3 lose the snapshot.
8. **If warm latency matters at 100k+:** the stored name key (above), then `ORDER BY … LIMIT`
   in SQL for the unfiltered sorts.

## As built (2026-11-22)

Steps 1–4. Code: `crates/lodestash-core/src/catalog/listing.rs` (the predicate and queries),
`CatalogReader::consistent` (`reader.rs`), `crates/lodestash-engine/src/read_sql.rs`,
`Engine::with_library_reader` (`ops/mod.rs`), `Engine::library_row` (`ops/files.rs`), the
operations in `ops/library.rs`, `ops/files.rs`, `ops/identify.rs`; `ui_summaries` draws from a
`Facts` built from either path. The fixture builder's data half moved to
`crates/lodestash-engine/fixture/catalog.rs` so the engine's tests build the same catalog (the
binary and its tests are unchanged). Tests: 851 → 856 (the five equivalence tests); two ignored
measurements (`read_model_bench.rs`).

Gates: `cargo test --workspace` 856 passed, 0 failed; `cargo clippy --workspace --tests -- -D
warnings` and `cargo fmt --check` clean; `protocol-schema --check` and `gen-api-types --check`
current (no wire change); `bun run web:check` 0 errors; `node web/e2e/gate.mjs --app` 470 checks,
0 failed; `check-docs` 0 dead, `check-board` 0 stale. Conformance read against the v2 spec §4.3,
ARCHITECTURE §5 and ENGINE-API §2 (`X-Lodestash-Gen` is still taken before the read, which now
sees at least that generation): no operation, field or audience changed, so MCP ↔ REST is as it
was; DATA-MODEL is untouched (no migration); the doc claims about the snapshot that are still true
(the delete fence's confirmed paths, DATA-MODEL §9) were left.

**What is left:** steps 5–8 — about twenty snapshot reads behind per-asset and whole-library
screens, then the snapshot's deletion.
