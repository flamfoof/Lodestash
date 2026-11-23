# v2 review fixes 1 — an independent review of `rewrite/v2`

> 2026-11-22 — built on `v2/review-fixes-1` off `rewrite/v2` (82e71a7). Not pushed. Each finding
> was confirmed by reading its code path and by a test that failed before the fix; each fix is its
> own `fix(...)` commit. The `.unitypackage` / pack-entry code was out of scope (another branch).

**Goal:** close the six findings of an independent review of `rewrite/v2`, keep a failing-first
test for each, and write back to the owning docs what changed. Done when every gate is green.

## The findings, as fixed

| # | Severity | Finding | Fix | Test (failed before) |
|---|---|---|---|---|
| 1 | Medium | `CatalogReader::consistent` ended its `BEGIN DEFERRED` only on the normal path. A panic in `f` left it open behind the engine's poison-recovering reader mutex (`ops/mod.rs`, `lock`), so every later call saw `!is_autocommit()`, joined the stale snapshot and never let the WAL checkpoint past it. Also `read_sql::dup_group` indexed `members[0]` of a list a row deleted between two reads could empty. | A drop guard (`ReadTxn`) rolls the read transaction back however `f` leaves. `dup_group` returns `None` under two members; `exact_groups` / `near_groups` skip it. | `tests_catalog::a_panic_inside_a_consistent_read_ends_its_transaction`; `read_sql::tests::a_group_with_fewer_than_two_members_left_is_no_group` |
| 2 | Low | `keep_duplicate_group` (dismiss/restore) found the group with two queries outside `consistent`. | `groups_in` runs inside one `consistent` read, as `duplicate_groups` already did. | None deterministic: the window is between two statements on one connection. The panic it could cause is #1's `dup_group` test; the existing `lodestash-api/tests/stats.rs` dismiss tests stay green. |
| 3 | Medium impact, low likelihood | The `exact_tag` step was numbered 39 for a while before it became M38. A catalog that reached v39 under that build skips M38 and this build's M39, so `asset.bone_count` / `color_space` are missing and every read of them fails. | After migrating, a writing open checks the columns a version promises (`EXPECTED_COLUMNS`, `pragma_table_info`) and adds any that are missing, as M39 declares them, under the write lock (`Catalog::repair_missing_columns`). A reader refuses with `CoreError::SchemaIncomplete` ("open the Lodestash app once to repair it"). DATA-MODEL §13. | `tests_lifecycle::a_catalog_at_v39_without_m39s_columns_is_repaired_on_open` (a temp catalog forced to that state) |
| 4 | Low | M38's SQL lowered ASCII only, did not collapse tabs or newlines, and skipped namespaced patterns that were not normalised (`Material:Metal_Plate`). It could store a different form from `add_rule`. | The data step is Rust (`DATA_STEPS`, run after the step's SQL inside its transaction, so after the backup) and calls `exact_tag_pattern_in`, the function `add_rule` uses. See *M38: edited, not followed*. DATA-MODEL §13 M38. | `tests_mapping_rules::m38_stores_each_exact_tag_pattern_as_add_rule_would` |
| 5 | Low | `TokenSlot::replace`: when the credential store refused the regenerated token, the old token stayed in the store and the next start loaded it, so the revoked token worked again. | When the write fails, the stored token is cleared. An error is logged if even that fails. The new token is held for the run (`token_kept: false`). UI-SPEC §11.5. | `mcp_server::tests::a_regenerate_the_store_refuses_still_revokes_the_stored_token` (a test credential store that refuses writes) |
| 6 | Policy | `asset_thumb`, `asset_mesh` and `asset_slot_texture` read the library row, which keeps a Removed asset for the Trash, so an agent with `mcp_bytes_enabled` could still read a trashed asset's picture and geometry. (`asset_file` and `get_asset_preview` already refused it.) | Safe default: ADR-0027 says a removed asset is no longer listed, so an agent gets `not_found` on every byte route (`Engine::byte_row`). The person's Trash still draws it. ENGINE-API §2 byte-route note and §8, MCP-AND-ENGINES. | `lodestash-api/tests/bytes.rs::a_removed_asset_is_not_found_by_an_agent_and_still_drawn_for_the_person` (both callers) |

Also: the read model's recorded answers now say which ones still prove snapshot equivalence
([read-model plan](2026-11-22-v2-p8-read-model.md), *As built*; `tests_read_sql.rs` module doc).
That is `synthetic-1..4.json`, except their three package questions, which were re-blessed for
the pack-id fix. `fixture.json` was re-recorded after the snapshot was deleted, so it now catches
regressions only.

## M38: edited, not followed

M38 has run only on test catalogs. The owner's real catalog is at v31, and no build that ran M38
ever shipped. Editing the step in place gives every catalog that runs it the correct result, and
`SCHEMA_VERSION` stays where it is. A corrective M40 would have two costs:

- it would raise the version every reader checks (`open_reader` refuses any other), only to
  repair test catalogs;
- it would leave two definitions of the same rewrite in the ledger.

The trade-off is that a test catalog which already ran the SQL M38 keeps any namespaced pattern
that was not normalised. The next `add_rule` stores the right form, and such a rule can be
deleted and added again.

## As built

- 2026-11-22, six `fix(...)` commits plus this record. Gates: `cargo test --workspace` 894 passed,
  0 failed, 23 ignored (baseline 888, plus the six tests above); `cargo clippy --workspace --tests
  -- -D warnings` and `cargo fmt --check` clean; `protocol-schema --check` and `bun run web:check`
  clean (svelte-check 0 errors, generated types match); `node web/e2e/gate.mjs --app` 496 checks,
  0 failed; `check-docs` 0 dead, `check-board` 0 stale.
- Not done: no test reproduces #2's two-query window itself (see the table). #3's check covers only
  M39's columns: `EXPECTED_COLUMNS` lists only steps that add nullable columns, so re-adding one
  changes no row.
