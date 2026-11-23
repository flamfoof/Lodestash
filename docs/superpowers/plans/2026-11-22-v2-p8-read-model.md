# v2 P8 — The SQL-Backed Read Model

> 2026-11-22 — written, and steps 1–4 built, on `v2/p8-read-model`; steps 5–7 built on
> `v2/p8-read-model-2` (the snapshot is gone). 2026-11-23 — step 8 built on `v2/p8-read-model-3`
> (M41, the stored name key; totals capped) — see *As built, step 8*.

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

*(Written for steps 1–4; steps 5–8 below measure the same trade for the other screens.)* A warm
Library read now costs its query — ~60–90 ms at 100k for a whole-library page, ~3x the
snapshot's warm in-memory answer — in exchange for no rebuild after a write (~5x faster there),
none of the ~97 MB the snapshot holds once nothing reads it, and reads that no longer queue behind
one lock. What it makes harder later: the order is still computed in Rust over every matching
row (the name key is not in SQL), so a whole-library page stays O(library); getting it to O(page)
means storing the name key — a column every path that writes `rel_path` keeps, or a generated
column over a Unicode-aware SQL function every connection registers. *(Step 8 took the first:
a column the writers keep. What that makes harder: a new writer of a primary file's path must
call `set_name_key`. A row it inserts without a key only sends the Library back to Rust order
until the backfill keys it; a path it *changes* without one leaves a stale key that the order
trusts — `tests_name_key.rs` holds today's four writers to it. See As built, step 8.)*

## Migration steps

1. ~~Core: the row predicate and the listing, row, tally, duplicate, staged and code queries; a
   read transaction.~~ *Done.*
2. ~~Engine: `read_sql` (ranks, order, keyset page, rows, thumb job, counts); a Library reader.~~
   *Done.*
3. ~~`query_assets` and `library_counts` on SQL; the snapshot path kept as a test oracle;
   equivalence on fixture and randomized catalogs.~~ *Done.*
4. ~~The byte routes and the Identify backlog counts on SQL.~~ *Done.*
5. ~~**Per-asset screens:**~~ *Done.* `asset_detail` (its `abs_path` and library name), `staging_tray`,
   `reveal_asset` / `open_asset`, `delete_files`' targets and roots (`write_targets`, `roots`), the
   bridge's `known_source`, `source_root`, `unity_cache_candidates`, `connect`'s roots, the identify
   estimate's tagging-queue count. Each is a `library_rows` / `source_infos` / one-count lookup;
   each gets an oracle comparison like `media_agrees`.
6. ~~**Whole-library screens:**~~ *Done.* `collections` (per-collection preview items), the Packages screen
   (`packages`, `pack_tree`, `pack_details`), Stats (`stats`, `tag_graph`), Duplicates (exact
   groups by `library_duplicate_members` + `library_rows`; near-duplicates need the perceptual
   hashes of up to 4,000 rows, a bounded read), `sources` and a scan's `known_sizes`, storage usage
   and reclaim (`referenced_workspace_paths` is already SQL). These are aggregates; most become one
   `GROUP BY` or a bounded read. Equivalence the same way.
7. ~~**Delete the snapshot:**~~ *Done* (the equivalence tests became recorded answers, not
   hand-written expectations — see *As built*). `Library`'s rows and maps, `reload`, `Engine::read` /
   `ReadModelGuard` / `ReadError::Rebuild`, `Engine::reload`, the `GridQuery`/`page`/`focus_order`
   path if nothing calls it by then (the appraise focus is set from the web's own page today), and
   the oracles with them — the equivalence tests are then rewritten as fixed expectations on the
   fixture catalog. ARCHITECTURE §5 and the v2 spec §4.3 lose the snapshot.
8. ~~**If warm latency matters at 100k+:** the stored name key (above), then `ORDER BY … LIMIT`
   in SQL for the unfiltered sorts.~~ *Done 2026-11-23* — see *As built, step 8*.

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

## As built, steps 5–8 (2026-11-22, branch `v2/p8-read-model-2`)

**Every read is SQL; the snapshot is deleted.** Code: the new queries in
`crates/lodestash-core/src/catalog/listing.rs` (pack tallies, members, tag counts and imports;
type tallies with the distinct pack names; heaviest; perceptual rows; a source's loose sizes; the
live count), all over `ROWS` + `IN_LIBRARY`; in `crates/lodestash-engine/src/read_sql.rs` the
duplicate groups (`exact_groups`, `near_groups`, `dup_group`, `near_components`), `packages`,
`pack_tree`, `pack_details`, `overview`, `known_sizes`, and the read model's surviving shapes
(`LibraryQuery`, `ThumbJob`, `PackageRow`, …); the operations in `ops/` read through
`Engine::with_library_reader`, one read transaction per answer. Moved (step 5): `asset_detail`,
`staging_tray`, `reveal_asset` / `open_asset` (`Engine::shown_path`), `delete_asset_files`'
targets and roots (`Engine::delete_targets`), the libraries (`Engine::source_infos`:
`list_sources`, a library's root, the bridge's known library, Connect's and the cache candidates'
known roots), a rescan's known sizes and exclusions (`Engine::known_to_rescan`), the cloud
estimate's queue. Moved (step 6): `list_collections`' previews, `package_overview`,
`package_tree`, `package_details`, `duplicate_groups` and Keep both, `library_stats`, `tag_graph`,
`storage_usage`, `clear_preview_cache`. Deleted (step 7): `read_model.rs` (the `Library`, its
`reload`, its unit tests), `Engine::read` / `reload` / `ReadModelGuard`, the read slot and its
connection, `ReadError::Rebuild`, and `grid.rs` but for `media_key`.

**Proof, in three stages.** (1) While the snapshot still existed, each moved read kept its old
body as an oracle (`*_snapshot`) and `tests_read_sql::screens_agree` asked both every screen —
every asset id and three that are none, every pack, both duplicate kinds in every `dismissed`
mode — on the fixture catalog and four randomized ones, before and after writes (star, trash,
tag, Keep both). The synthetic catalog gained what the screens read: near and far perceptual
hashes, imports into the active project and another, two packs of one name, a second unknown
media code. Nineteen plausible mutations of the SQL side: 15 failed the tests; of the other four,
two were in code both paths shared (the Hamming bound, the detail's on-disk check), one rewrote a
query into one that answers the same (grouping a pack's tallies by id, re-keyed by name after),
and one changed a tie no catalog here has (the five heaviest with a missing size). (2) Every
answer was then recorded — one BLAKE3 per question in `crates/lodestash-engine/tests/golden/read_model/`
(temp folder, separators, `*_at` and uuids normalised out), each recorded question first asked
of the snapshot too. (3) The snapshot was deleted; the same reads are held to the recording
(`LODESTASH_BLESS=1` re-records; a moved answer is written out whole and named). The same 19
mutations against the recording alone: 17 fail it — the shared-code two now included — and the
two that cannot are the equal rewrite and the absent tie. **Which recordings still prove
snapshot equivalence:** `synthetic-1..4.json` — less their three package questions, re-blessed
for the pack-id fix (ce12901) after the snapshot was gone; `fixture.json` was re-recorded after
the snapshot was deleted (bones & colour space, bb576d9), so it is regression-only (review-fixes-1). The folds that were the snapshot's
unit-tested rules (keeper, cross-pack, reclaimable order, near union-find, pack tree, keyset
paging) are unit tests of `read_sql` now.

**What the oracle needed, and what changed on purpose.** The snapshot's own order was not total
where nothing showed it: its rows sorted by name only (ties fell to hydrate order, which decided
the near-duplicate cap and group keys) and a pack's per-type rows by count only (ties fell to
`HashMap` order). Both were made total — `(name, id)`, `(count, code)` — before the comparison,
and the SQL path keeps that order. Two lookups are now by the library's id where the snapshot
went by its **name**, which two libraries can share: the source root on Delete's targets (it
names the library a Remove writes its exclusion to), and a rescan's known sizes (re-adding a
folder named like another library used to find that library's files). ~~Packages still groups a
pack's figures by **name**, as the snapshot did — two packs of one name both show the sum; that
is the screen's contract today, and worth a ticket.~~ *Fixed 2026-11-22 (branch
`v2/p8-mcp-http`):* `package_overview`, `package_tree` and `package_details` key a pack's rows by
its id (`Catalog::library_pack_tallies` / `library_pack_members` / `library_pack_tag_counts` /
`library_pack_imports`); `tests_read_sql::two_packs_of_one_name_each_count_their_own` holds each
pack to the Library's own `package_id` count. The four synthetic recordings were re-blessed for
those three questions only (both phases): the shared-name pair's rows now carry their own counts
(e.g. seed 1: 6 and 5 instead of 11 each; the second pack's per-type rows used to be empty while
its count was the sum). The Stats overview's `packs` still counts distinct pack *names*, as its
DTO says.

**Measured** (`read_model_bench`, 100k assets, median of 9 — 3 for near groups and after a
write — release, this machine; "before" is `rewrite/v2` 2cc15f6 with the same bench file, where
these screens still read the snapshot; the after column is a quiet run, the noisy runs in
between were 20–60% slower):

| read, 100k assets | before (snapshot) | after (SQL) |
|---|---|---|
| `asset_detail` | 22.5 ms | 19.6 ms |
| `staging_tray` | 20.6 ms | 9.4 ms |
| `library_stats` | 41 ms | 122 ms |
| `package_overview` | 8.6 ms | 36 ms |
| `duplicate_groups` exact | 361 ms | 130 ms |
| `duplicate_groups` near | 774 ms | 266 ms |
| `tag_graph` | 340 ms | 146 ms |
| **after a write:** `library_stats` | **1,130 ms**, 109 MB peak | **130 ms**, 0.3 MB |
| **after a write:** `package_overview` | **929 ms**, 109 MB peak | **52 ms** |
| **after a write:** `asset_detail` | **770 ms**, 109 MB peak | **33 ms** |
| **after a write:** `query_assets`, first page | 266 ms | 85 ms |

Warm, the two whole-library aggregates cost more than the snapshot's in-memory fold — a scan of
the live rows each (Stats: the type tallies, the five heaviest, the open duplicate groups, the
libraries' counts). Every other screen is faster even warm (the snapshot's duplicate and graph
paths rebuilt the staged set or the status per call), and after any write every screen is 7–23×
faster with no ~100 MB peak. Nothing is held between reads.

**Step 8 — not built (then; built 2026-11-23, see *As built, step 8* below).** Where a quiet whole-library page's ~60 ms goes at 100k assets
(`where_the_sql_read_spends_its_time`, median of 5): the listing scan, 89k narrow rows
materialised, **44 ms**; the name keys and selecting the page in Rust, **13 ms**; and inside the
first, the exact `total` every page answers — counted alone, **19 ms**. A stored name key with
`ORDER BY name_key, id LIMIT n` would replace the first two for the unfiltered sorts, so such a
page would cost about the count plus one page — an estimate, not measured, of 20–25 ms — and
still grow with the library through the count. Making it cost its page needs the count to go
too (an approximate total past some size, or one cached per generation): a product decision —
may "1–100 of 100,000" read "1–100 of 100,000+"? — left to the owner. The key itself is a
migration (a later one — M39 went to `bones` and `color_space`, 2026-11-22: the column; a Unicode-aware `ls_name_key` registered on the writer for the
backfill, since SQLite's `lower()` is ASCII-only; the four `rel_path` writers kept in step —
`record_crawl`'s two inserts and `moves.rs`'s two updates) plus moving the size tiers, the
triangle buckets (with the snapshot's `u32` cast of a stored count) and the substring search into
SQL. Not started in this session; no migration was made and DATA-MODEL is unchanged.

**Tests and gates.** `cargo test --workspace` 834 passed, 0 failed (868 before: the snapshot's
39 unit tests, the five equivalence tests and one engine test went with it; the five
recorded-answer tests and six `read_sql` fold tests came in); `cargo clippy --workspace --tests
-- -D warnings` and `cargo fmt --check` clean; `protocol-schema --check` and `gen-api-types
--check` current — no operation, field or audience changed, so MCP ↔ REST is as it was;
`bun run web:check` 0 errors (no web change); `node web/e2e/gate.mjs --app` 470 checks, 0
failed (a first run timed out once on "Identify on an asset starts a job … ends there", a 12 s
wait for the tray's done state; the rerun passed); `check-docs` 0 dead, `check-board` 0 stale.

*Merged with `rewrite/v2` 70d8be7* (Screens E, the SigLIP-path fix, P7 API gaps 4): nothing it
added read the snapshot — its new reads are catalog queries on the operations' reader. Its one
change to a recorded answer, the Tag Graph's asset nodes, is recorded as a question of its own
(`tag_graph assets`), so the rest of the graph is still held to the snapshot's recording;
the new field's values are held by API gaps 4's own test
(`the_tag_graph_places_each_asset_with_its_type_and_its_tags`). On the merged tree: 847
passed, 0 failed; the app gate 473 checks, 0 failed (the Identify-job check included).

## As built, step 8 (2026-11-23, branch `v2/p8-read-model-3`)

**A Library page costs about its own size.** Owner decision 2026-11-23 (HANDOFF §6): a total
past some size may be approximate.

- **The key, stored (M41).** `asset.name_key` — `catalog::name_key(rel_path)`, the stem (the
  whole path when there is none) lowercased by `str::to_lowercase`, the function the engine's
  card name was already lowercased with — and `idx_asset_name_key` (DATA-MODEL §2, §13). Written
  by every writer of a primary file's path through `set_name_key`: `record_crawl`'s insert (from
  v41 on), `mint_in_pack_assets`, and `moves.rs`'s repoint and supersede. Backfilled by the
  writer: one slice of 5,000 (`Catalog::backfill_name_keys`, ~31 ms at 100k) per quiet second,
  ahead of the idle lane and under its escape hatch too, without moving the generation (no
  answer changes). Resumable — `NULL` is the bookmark — and never at startup: the migration adds
  a column and an index only. `name_keys_complete` (the same index) decides the path per page:
  until every library row is keyed, `read_sql::query_in_rust` — the step-1 path, unchanged —
  answers. A catalog whose version says 41 without the column has it re-added, with its index
  (`EXPECTED_COLUMNS`).
- **The page in SQL.** `Catalog::listing_page` / `listing_count` over the same `ROWS` +
  `IN_LIBRARY` and the same filter half, which now also holds the size tiers
  (`SizeTiers::byte_range`, `MAX(COALESCE(size, 0), 0)`), the triangle buckets
  (`TriBucket::range`, `MAX(tri_count, 0) & 0xFFFFFFFF` — the snapshot's `as u32`) and, for a
  search, the name half (`instr(name_key, needle)`, a byte search like `str::contains`) or the
  full-text hits (`json_each`). Without text the order and the cut are SQL: `(primary, name_key,
  id)` with the row-value cursor, `limit + 1` rows saying whether another page follows. A search
  keeps Rust's rank order over the rows SQL kept. Facets no caller sets (a minimum rating, a link
  constraint) keep nothing, as `ContentFilter::passes` read them.
- **The total.** Without text, counted to 10,000 and stopped one past (`read_sql::TOTAL_CAP`;
  `LibraryQuery::exact_total` counts all — the Identify backlog does). Wire: `AssetPage.total`
  plus `total_is_lower_bound`, omitted when false — every exact answer is the shape it was, and
  the recordings did not move (ENGINE-API §2). `query_assets` is `Ui`-only; the agents' search
  (`search_assets`) does not read it, so MCP ↔ REST is unchanged. The web draws a lower bound as
  `10000+ assets · …`, `10000+ of N shown` and `Page x / y+` (UI-SPEC §2 "Pagination";
  DEVIATIONS: the prototype's count is always exact).
- **Indexes measured.** Only `idx_asset_name_key`. At 100k: a name-order page off it 0.1 ms, page
  500 by cursor 0.1 ms, the capped count 2.2 ms against 24 ms exact. Tried and not added: an
  expression index for the triangle order (first page 0.2 ms, but a cursor page needed a seek
  rewrite and a deep page in the no-count run still scanned, 46 ms — worse than the 33 ms scan);
  for the size orders, an index on the size and on `asset.primary_file_id` (the planner without
  statistics kept scanning `asset`, 39 ms; forcing `asset_file` first was fast with a cursor and
  pathological under a type filter). The size and triangle orders are one bounded scan with a
  top-`limit` sorter, ~31–34 ms. Favourites in name order (18 ms) is the planner preferring
  `idx_asset_favorite` without statistics; the app never runs `ANALYZE`.

**Proof.** (1) `tests_read_sql::the_sql_order_answers_as_the_rust_order_{1..4,at_2000}`: on the
four synthetic seeds (300 assets) and a 2,000-asset one — with triangle counts negative, past
`u32` and at `u32::MAX` added — 60 (12 at 2,000) random questions, every sort walked at 13 and
50, each triangle bucket and size tier alone; every page from both paths equal (ids, cursor,
total), from five made-up cursors too; each first page again cut at caps 1, 7 and 60 (total
`min(n, cap)` and the flag; a search's exact) and counted exactly; again after the screens'
writes. (2) The recordings (`tests/golden/read_model/`) are answered by the SQL path now (each
test asserts it) and did not move — `synthetic-1..4.json` are the snapshot's answers, so the SQL
path matches the snapshot there byte for byte. (3) `the_idle_writer_backfills_a_catalog_from_before_m41`:
keys cleared, the writer refills them unasked, the keys and every page as before.
(4) `catalog/tests_name_key.rs`: every writer keeps the key (crawl, mint, repoint, supersede of a
stem-less file) over names built to break a non-Unicode lowercase (İ, final Σ, ß/ẞ, ǅ, the Kelvin
and Ångström signs, decomposed accents, non-BMP scripts, dotfiles, `..`, trailing dots); `name_key`
equals the engine's old formula written out; SQLite's `ORDER BY` and `instr` over the stored keys
equal Rust's `Ord` and `contains`; the backfill fills bounded slices to the writers' keys; M41
backs up, adds unfilled, and is repaired; the name-order page plans on the index with no sort
(and sorts without it). **Mutations: 14 of 14 fail a test** — an ASCII lowercase; each of the
four writers not keeping the key (the supersede one only after the test parked a stem-less file:
any other parked file keeps its stem, so its key); the `u32` cut (only after the odd counts were
added); `>=` for `>` in the cursor; a constant-primary cursor at the constant read as past it;
missing triangles first; negative sizes unclamped; the full-text hits dropped; `>=` for `>` at
the cap; no `limit + 1`; the writer never backfilling.

**Measured** (`read_model_bench`, 100k assets, median of 9 — 3 after a write — release, this
machine; before is `rewrite/v2` 971853a with the same bench, two runs each):

| read, 100k assets | before (Rust order) | after (step 8) |
|---|---|---|
| `query_assets`, first page | 66–82 ms, 10.4 MB peak | **4.3–4.4 ms**, 0.2 MB |
| `query_assets`, third page (cursor) | 65–111 ms | **4.4–4.5 ms** |
| `query_assets`, `size_desc` | 66–72 ms | 31–34 ms |
| `query_assets`, text "rock" | 91–92 ms | 53–54 ms |
| `query_assets`, models ≥6k tris | 21 ms | 11 ms |
| `query_assets`, tag "stone" by name | 55–64 ms | 28–32 ms |
| **after a write:** `query_assets`, first page | 89–94 ms | **7.8–7.9 ms** |

`library_counts` (~105 ms warm, ~136 ms after a write) and the other screens are unchanged:
they are aggregates over every row, which this step does not touch.

**Tests and gates.** `cargo test --workspace` 921 passed, 0 failed (907 before: six
`tests_name_key`, six step-8 engine tests, two range unit tests); `cargo clippy --workspace
--tests -- -D warnings` and `cargo fmt --check` clean; `protocol-schema --check` and
`gen-api-types --check` current (the one field added); `bun run web:check` 0 errors; vitest 623
passed; `bun run design:check` 27 states; `node web/e2e/gate.mjs --gallery` 545 checks and
`--app` 496 checks, 0 failed each; `check-docs` 0 dead, `check-board` 0 stale.

**What remains.** The size and triangle orders and a search still read every match (no index
measured to help them without `ANALYZE`); `library_counts` and Stats remain whole-library
aggregates. A catalog moved between operating systems keeps keys computed with the first one's
path rules (`Path::file_stem` on a `\` in a path), as the Rust key always was.
