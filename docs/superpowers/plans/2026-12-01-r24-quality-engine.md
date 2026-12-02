# R24 — Code quality, the engine side

> 2026-12-01 · board card **R24** (from `main` at `b1b3566a`), the
> [code quality review](../../reviews/2026-12-01-code-quality-review.md)'s **Agent A** batch:
> `crates/lodestash-core/`, and `src/` of `lodestash-engine`, `lodestash-ingest` and
> `lodestash-ai`. Card R25 has the rest of the tree and ran beside this one, so nothing outside
> those folders was edited but the three docs a deletion made stale. The owner was away and said
> to take the recommended option; each choice is recorded below.

**Governing docs:** the review (its findings cite `main` at `56f966a9`; each was checked against
the code before it was acted on); AI-PIPELINE §2 ("What v1 had and v2 does not"), §5.1 (the cloud
API key); DATA-MODEL §8 (`embedding_dirty`), §8.1 (stage failures); INGESTION §2 (workspace
retention) and "The preview cache"; ADR-0027 (Remove and Delete), ADR-0028 (a failed stage is
recorded); ENGINE-API §3 (`Job`).

## Done means

- Removing the cloud API key never reports a key gone that the credential store still holds.
- The functions the review found with no caller, and the writer commands only tests sent, are
  gone — or are listed here with the reason they stay.
- No comment in these crates names a symbol that does not exist, or describes the egui shell as
  present.
- A panic while the change feed's marks or the snapshot cache is held does not take every later
  write, read or search with it.
- The test helpers copied between test files are one kit per crate, and no assertion changed.

## As built

### F3 — clearing the API key (the one item to fix before 1.0)

The bug, as the review states it: `ConfigStore::place_key` called `SecretStore::clear`, which
threw away the OS credential store's answer and returned nothing; the save went on, Settings
answered `api_key_configured: false`, and the next start read the key back out of the store
(`with_stored_key`) and used it.

- `SecretStore::clear` answers `bool` (`#[must_use]`): `true` when the store holds nothing
  afterwards — the entry removed, or none there (`keyring`'s `NoEntry`) — and `false` when the
  store refused. `OsCredential` logs a refusal at `error` (`secrets.rs`, `deleted`).
- `ConfigStore::place_key` answers `Result`: a refused clear is
  **`ConfigError::KeyNotRemoved`**, returned before anything is written. `update` hands it back,
  so the whole update is refused — memory, the file and the credential store agree, the rule
  `update` already kept for a save that fails. `save_settings` answers it as `unavailable`:
  *"the settings were not saved: the API key was not removed: the credential store refused, so
  the key is still stored and still in use. Nothing was saved — try again"*. A read of Settings
  then says `api_key_configured: true`, which is the truth, and a restart agrees with it.
- `restore_key` (a failed save putting the store back) logs a clear it could not make, as it
  already did for a store it could not write.
- `mcp_server.rs` `TokenSlot::replace`: the MCP token's clear is asked **and** read back.
- **Chosen:** refuse the whole update, not "save the rest and keep the key". The review suggested
  keeping `in_keychain: true`; Settings reads `api_key_configured` off the key in memory, so that
  alone would still have said the key was gone. Refusing costs this: a change sent in the same
  save as a refused clear is not saved either, and is sent again.
- **Left:** `SecretVault::clear` (the agent destinations' tokens) keeps its signature —
  `crates/lodestash-api/tests/destination_tokens.rs` implements the trait, and that crate is
  R25's. `OsVault::clear` now logs a refused delete instead of dropping it; its callers
  (`mcp_server/destinations.rs`) still cannot act on one. For R25 or a later card.

Tests (a store that refuses the delete — `FakeSecrets::refuse_deletes` in `config_store.rs`):
`a_clear_the_credential_store_refuses_fails_and_the_key_stays_configured` (the Settings write;
the key still in use, Settings still says configured, the change sent with it not saved, the file
byte-identical, no observer told, a restart loads the key; then the store lets go and the same
clear works and stays), `a_key_kept_in_the_file_is_not_cleared_past_an_entry_the_store_keeps`,
and `secrets::tests::a_missing_entry_is_cleared_and_a_refused_delete_is_not` (what the OS store's
answers mean; no real store is touched).

### Deleted

Each was searched for across `crates/`, `web/`, `scripts/` and `docs/` first.

| Crate | Deleted | Note |
|---|---|---|
| core `catalog/mod.rs` | `package_source_root`, `audio_assets_needing_embedding`, `remove_category_assignment`, `assets_with_edges` | no caller. The doc comment of the audio embed queue had drifted onto the audio *tag* queue; it is back on `audio_assets_needing_embedding_within` |
| core `catalog/mod.rs` | `flag_identify_all`, `flag_identify_untagged` | called only by tests of themselves |
| core `catalog/mod.rs` | the `changed` count in `promote_statuses_within` | accumulated, then `let _ = changed;` |
| engine `config.rs` | `AppConfig::record_open`, `record_project_open`, `add_source_to_project`, `add_pack_only_source`, `remove_source_from_project` | no caller |
| engine `config.rs` | `AppConfig::touch_recent`, `upsert_single_path_project`, `MAX_RECENT` | private, and called only by the five above |
| engine `models.rs` | `clap_installed`, `download_clap`, `siglip_installed`, `download_siglip`, `NO_MODELS_DIR` | no caller; the `_in` / `_into` forms are what the product calls, and carry the docs now |
| engine | `Engine::appraise_progress`, `egress::agent_may_receive_any`, `thumbs::needs_thumbnail`, `appraise::audio::audio_duration_ms`, `appraise::tag::tag_preview`, `persist::crawl_records_in_workspace` | no caller |
| engine `writer/mod.rs` | `Op::IdentifyAll`, `Op::IdentifyOne` | sent only by tests. They now send what the product sends: `testkit::identify_all` (`Op::IdentifyBacklog` under a job, as `identify_backlog` does) and `testkit::identify` (`Op::IdentifyIds`) |
| engine `writer/mod.rs` | `Op::RemoveFromLibrary`, `remove_from_library` | the non-undoable asset-level remove ADR-0027 withdrew; sent only by tests |
| ingest | `crawler::now_unix`, `mesh::load_gltf`, `metrics::triangle_count`, `thumb::evict_cache`, `thumb::write_package_icon`, `vectorize::view_svg` | no caller (`view_svg`: only its own test) |
| ingest `thumb.rs` | `package_icon_path` | called only by `write_package_icon` |
| ai | `endpoint::is_remote`, `OllamaTagger::with_host` | no caller |

Docs that named them, updated in the same change: AI-PIPELINE §2 ("What v1 had and v2 does
not"), DATA-MODEL §8 (the `embedding_dirty` rule), INGESTION §2 (`workspace_rel`'s two formats)
and "The preview cache" (the pack-icon row and its cap exception, the "Known gap" note). Dated
plans, the archived `HANDOFF-V1.md` and the boards' older cards name some of them too; they are
records of their day and were left.

### Left, and why

**From the brief's own list**

- **`Op::PersistScan`** — `crates/lodestash-api/tests/library.rs` and `tests/routes.rs` send it,
  and that crate is R25's. With it stays the `unreachable!` in the scan arm.
- **`Job::detail`** — not unread. It is a field of the `/v1` `Job` (ENGINE-API §3: "what an
  approval shows beyond the summary"), set by the approval gate (`ops/gate.rs`), answered by
  `get_job_status` (`JobStatus.detail`) and carried on the frame. The web UI does not read it; an
  agent's host does. Removing it would change a versioned wire shape, in `lodestash-protocol`.
- **`flag_identify_assets`** — see *Found, not fixed*.
- **`persist::crawl_record`** — the review calls it uncalled once its sibling goes; `crawl_records`
  calls it.

**The review's "only tests call" list** (decided per function)

- The unscoped queue readers `visual_assets_needing_embedding`, `audio_assets_needing_tags`,
  `assets_needing_metrics`, `assets_needing_dep_scan`, `assets_needing_tags`,
  `assets_needing_preview`: how tests read a queue. Three are called from test suites outside
  this batch (`lodestash-api/tests`, `lodestash-ai/tests`, `lodestash-engine/tests`), and the
  family was kept whole.
- `assets_for_source`, `record_imports`, `add_asset_tag`, `remove_asset_tag`,
  `assign_category_manual`, `create_starter_taxonomy`, `bump_taxonomy_version`,
  `embeddings_for_knn`, `export_batch_files`, `import_batch_files`: readers and set-up that tests
  of product behaviour go through, several from `lodestash-engine/fixture` and
  `lodestash-api/tests`.
- `apply_tag_review`, `fusion::rrf_fuse`: thin forms of `apply_tag_review_guarded` and
  `rrf_fuse_scored`, which the product calls; their tests exercise the product's logic through
  them.
- `unmaterialize_package`: the seam of DATA-MODEL §7's un-materialize (unpin / evict).
- `unitypackage::extract_to_workspace`, `extract_at_offsets`, `write_package`: the no-progress
  forms of what the product calls, and the fixture builder the engine's pack tests use.
- `lodestash-ai` `worker::embed_dirty`: the text-embedding worker of AI-PIPELINE §3; deleting it
  reaches into core's text queue, which is a decision about that stage, not a clean-up.
- `media::parse_range`: the review gives it to R25, after this lands, with the live parser in
  `lodestash-api`.

**Uncalled now that their caller is gone, and left**

- `workspace::plan_eviction` / `WorkspaceEntry` (ingest) — `evict_cache` was their one caller;
  they are the planner of INGESTION §2's workspace retention.
- `Catalog::retire_assets` and `Exclude::anchored` (core) — `remove_from_library` was their one
  caller. `retire_assets` is the plain form of the `retire` that Delete runs
  (`retire_deleted_files`), and its test covers the undo-history rule both share;
  `Exclude::anchored` writes the anchored value `Exclude::matches` reads.
- `LibraryProject::add_path` / `remove_path` (engine `config.rs`) — called only by the deleted
  mutators. Nothing in v2 adds a folder to a config project; the fields are persisted, so what
  becomes of the project model wants its own card.

### Stale comments

- Symbols that no longer exist: `ServerState::set_allowed` (`config.rs`), `no_entry_preview`
  (`ops/packages.rs` → `entry_drawn`), `generate_texture` (`thumbs.rs`, gone with
  `needs_thumbnail`), `revert_set_tags` (`writer/mod.rs` → `revert_tag_batch`), `sample_albedo`
  (`render3d.rs` → `sample`), `idx_asset_name_key_pending` (`catalog/listing.rs` →
  `idx_asset_name_key`), `persist_to_catalog` (`tests_catalog.rs`, `tests_moves.rs` →
  `persist_scan`), and `crawl_records_in_workspace` (`storage.rs`, `writer/mod.rs`). The eighth
  the review lists, `lodestash-protocol/tests/dto_wire.rs`, is R25's.
- The egui shell and the `lodestash-ui` crate described as present: `audio.rs`, `thumbs.rs`,
  `types.rs` (four), `grid.rs`, `persist.rs`, `scan.rs`, `writer/mod.rs`, `config.rs`, ingest
  `metrics.rs`, `render3d.rs` (the CPU rasteriser's reason no longer cites eframe's GL context)
  and `vectorize.rs`, core `catalog/mod.rs` and `tests_catalog.rs`. Two that say what *was*
  (`jobs.rs`, `vectorize.rs` `rasterize`) are history and stay.
- Leftover statements: `let _ = changed;` (above) and `let _ = path;` in `ops/sources.rs`, now
  `#[cfg_attr(not(test), allow(unused_variables))]` on the closure's parameter.
- `writer/identify.rs`: a failed `stamp_entry_meta` was dropped silently; it is logged at `debug`
  (the review's §5).

### Locks

- `changes.rs`: the seven `expect("changes lock")` sites read through a poisoned lock (`marks`),
  the pattern the rest of the crate uses. The marks are flags and counters set in one statement.
- `catalog/snapshots.rs`: `SnapshotCache::lock` the same. A snapshot is built while the cache is
  held and enters it only when whole, so a build that panicked left the cache as it was.
- Tests: `changes::tests::a_panic_while_the_marks_are_held_does_not_stop_the_feed`,
  `tests_snapshots::a_panic_while_the_cache_is_held_does_not_stop_later_snapshots`.

### One test kit per crate

- **`crates/lodestash-engine/src/testkit.rs`** (`#[cfg(test)]`): `SETTLE` (eight copies),
  `engine_over` and `engine_in_profile` (five copies of one body; four put the profile at
  `<root>/profile`), `rec` and `rec_of` (five copies, two shapes), and the two kicks above.
- **`crates/lodestash-core/src/testkit.rs`** (`#[cfg(test)]`): `rec` and the `Record` fields a
  test varies (`sized`, `at`, `hashed`). `tests_folders.rs`, `tests_slices.rs` and
  `tests_failures.rs` call it directly; `tests_catalog.rs`, `tests_moves.rs`, `tests_relink.rs`
  and `library_ui.rs` keep a one-line `rec` of their own signature over it, so their calls are
  untouched.
- Every record built is field-for-field what it was: where a copy named the record by its whole
  path and the kit names it by its last segment, every caller passes a bare file name.
- **Not made:** a kit for `lodestash-ai` (its one `rec` has one caller, in the file that defines
  it). `lodestash-api/tests/common` (the ninth `SETTLE`, a `rec`) is R25's. The `png` / `wav`
  byte builders under `ops/tests_*` were not in the brief.

### Tests

`cargo test --workspace`: **1,218 → 1,215** passed, 26 ignored as before.

- Deleted with the code they tested (8): `config::tests::touch_recent_is_newest_first_deduped_and_capped`,
  `upsert_names_project_from_folder_stem`, `upsert_is_idempotent_for_same_path`,
  `upsert_disambiguates_same_stem_different_path`;
  `tests_engine::remove_from_library_needs_no_open_project`,
  `remove_from_library_mirrors_into_the_open_projects_config`,
  `removing_a_root_level_file_excludes_only_that_file`;
  `vectorize::tests::view_svg_extracts_one_group_and_unhides_it`.
- Rewritten, the deleted half gone (3): `flag_identify_scopes_untagged_and_selected` →
  `flag_identify_assets_flags_exactly_the_given_ids`;
  `identifying_an_asset_again_clears_its_failures_and_identify_all_does_not` →
  `…_and_no_other_assets`; `undo_never_restores_a_deleted_or_removed_asset` →
  `undo_never_restores_a_deleted_asset`.
  `identify_flags_keep_a_good_vector_and_still_queue_a_missing_one` lost its two library-wide
  cases.
- Sent differently, asserting what they asserted (7 call sites in `tests_appraise.rs`,
  `tests_facets.rs`, `tests_failures.rs`, `tests_requeue.rs`): the kicks. One assertion's reason
  changed: `with_auto_identify_off_the_next_kick_requeues_for_the_new_model` asked through the
  per-card op, whose pass covered the whole backlog; it asks through ✦ Identify all, whose pass
  does (`Op::IdentifyIds` confines its pass to the assets named — AI-PIPELINE §2.2).
- New (5): the three F3 tests and the two lock tests.

## Found, not fixed

**`identify_asset` does not retry an asset's failed stages, and the docs say it does.** ADR-0028
point 5 and DATA-MODEL §8.1 list "the person identifies that asset again (the per-asset ✦,
`identify_asset`)" among the things that remove a failure row. The only code that does it is
`Catalog::flag_identify_assets`, which nothing in the product calls: `Op::IdentifyIds` flags
through `Catalog::mark_for_identify`, which leaves the rows, and every stage queue skips an asset
with a failure row whatever the scope. Tried on the engine (a picture whose file was missing at
its first identify, put back, then identified again): its four failure rows are still there and it
has no vector; `retry_failed_stages` is the only way out. So `flag_identify_assets` was **not**
deleted — it and its test are the one place the documented rule is held — and its doc comment
says so. Wiring it is a behaviour change with a question in it (a library's ✦ Appraise also goes
through `Op::IdentifyIds`, and ADR-0028 says a whole-library kick must *not* clear failures), so
it wants its own card, with the two docs corrected or the code made to match.

*Fixed in KANBAN R26 ([plan](2026-12-01-r26-reidentify-clears-failures.md)): the code was made to
match. `Op::IdentifyIds` says who chose its ids (`IdentifySet`); named assets flag through
`flag_identify_assets`, a library's Appraise through `mark_for_identify` as before.*

## Not done

- The split of `catalog/mod.rs` and `writer/mod.rs` (the review's A5): after 1.0.
- The review's A4 items outside the brief: comments on the `clippy::type_complexity` allows, the
  module-wide `too_many_arguments` allow in `appraise/mod.rs`, reasons on the bare `#[ignore]`s.
- The four lock helpers and the ~70 inline `unwrap_or_else(|p| p.into_inner())` sites (the
  review's §4): `changes.rs` got a helper of its own rather than a crate-wide one.

## Gates

On the final tree, Rust 1.96.0, `CARGO_TARGET_DIR` of this card's own:

- `cargo fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets --all-features`, `RUSTFLAGS=-D warnings` — 0 warnings.
- `cargo test --workspace` — 1,215 passed, 0 failed, 26 ignored (76 suites).
- `bun run web:check` — `svelte-check` 496 files, 0 errors, 0 warnings; styles, imports, icons 0
  findings; `generated.ts` matches `protocol.schema.json` (no DTO changed).
- `node web/e2e/gate.mjs --app` — 1,428 checks, 0 failed (the debug app on the fixture catalog,
  every state's anchors measured).
- `node scripts/check-docs.mjs` — 0 dead references (166 docs). `node scripts/check-board.mjs` — 0
  stale citations; its notes went from 70 to 72: a ticked 2026-08-30 card on the historical
  `KANBAN-SVELTE.md` names the two library-wide flags this card deleted. That board is a record
  and the card was left as written.
