# Lodestash 1.0 code quality review

<!-- check-docs: historical -->
> A snapshot of `main` at `56f966a9` (2026-12-01): it cites code as it was, by short path. Cards R24 and R25 in [`../KANBAN.md`](../KANBAN.md) pick its findings up.

Tree: `main` at `56f966a9`. Read-only review by search and reading; no builds, tests or gates were run (the gate run owns compiler-level lint). Paths are repo-relative. Counts come from scripts over `git ls-files`; where a number is a heuristic it says so.

## Summary

**Grade: B+** (A- for line-level discipline, B for shape). Line by line this is an unusually clean tree: no `TODO`/`FIXME`, no `dbg!`, no `unwrap()` in product code, 32 `expect()`s that each state an invariant I could verify, no `any`/`@ts-ignore`/`eslint-disable` in the web, every `unsafe` block carries a `SAFETY` note, the writer runs each command under `catch_unwind`, and 1,181 Rust and 955 web/script tests have no `skip`/`only`. I found nothing that can crash the app or lose data. The debt is structural and historical: two god-files with a 1,038-line function, about 93 public functions with no product caller left over from v1, v1 residue in manifests and comments, and a release bundle that ships dev-only content.

The five things most worth doing:

1. Stop embedding the specimen gallery and source maps in the release binary (about 3.8 MB of the 4.3 MB of embedded assets).
2. Commit the removal of the tracked personal screenshot under `.reasonix/` and ignore that folder.
3. Make clearing the API key report a credential-store failure instead of swallowing it.
4. Delete the dead v1 surface: 28 uncalled public functions, 4 writer commands only tests send, 6 unused workspace dependencies.
5. After 1.0, split `catalog/mod.rs` and `writer/mod.rs` along the seams listed under "Size and shape".

One correction to the brief: **`storage::execute_reclaim` is called in v2.** `crates/lodestash-engine/src/storage.rs:296` calls it from `reclaim_workspace`, which `ops/system.rs:196` reaches through `Op::ReclaimWorkspace`. The claim "no caller in v2" in `docs/superpowers/plans/2026-11-30-v2-undo-fence.md:62` is stale. The other named items are confirmed dead (details below).

## Fix before 1.0

Nothing here crashes or loses data. These are the items that would embarrass or mislead in a public 1.0.

| # | Where | Why | Fix | Size |
|---|---|---|---|---|
| F1 | `crates/lodestash-api/build.rs:23-25` and `:42-60`; `web/vite.config.ts:56`, `:58` | A release build embeds every file under `web/dist`. Vite builds `gallery.html` as a second entry and writes source maps, so the shipped exe serves `/gallery.html` (the design specimens on the prototype's fixture library) and carries 3.32 MB of `.map` files plus 0.49 MB of gallery bundle, out of 4.34 MB of assets. `static_ui.rs:79-89` serves any embedded name. | In `build.rs` `walk`, skip `gallery.html`, `assets/gallery-*` and `*.map`. The contract gate serves `web/dist` itself (`web/e2e/gate.mjs:341`), so it is unaffected. Add a test that the embedded list holds neither. | S |
| F2 | `.reasonix/attachments/clipboard-20260806-033156.892118-000001.png` (tracked at HEAD, 340 KB) | A clipboard screenshot of the owner's real library: purchased pack names and the status-bar path `…ers\RedSlimeTech\AppData\Roaming\Lodestash\catalog.db`. The working tree already deletes it, but the deletion is uncommitted and `.reasonix/` is not ignored, so the next attachment gets staged too. | Commit the deletion and add `.reasonix/` to `.gitignore`. Whether to purge it from pushed history is the owner's call. | S |
| F3 | `crates/lodestash-engine/src/config_store.rs:354-359`; `secrets.rs:55-59` and `:129-133` | Clearing the cloud API key calls `secrets.clear()`, which does `let _ = e.delete_credential()` and returns nothing; `place_key` then reports `in_keychain: false`. If the delete fails, the next start loads the key back (`config_store.rs:319-321`) and the person's removed key is live again with no message. The MCP token path already handles this case (`mcp_server.rs:186-195` clears, re-reads and logs). | Have `SecretStore::clear` / `SecretVault::clear` return `bool` (a missing entry counts as cleared); in `place_key` log an error and keep `in_keychain: true` when it fails so Settings does not claim the key is gone. Cover it with the existing test double. | S |
| F4 | Repo root, untracked and not ignored: `$null` (0 bytes), `Main.dc.html` (0 bytes), `AGENTS.md`, `밠/` (holds an empty `.thumbnails`); `.gitignore:35-43` | One `git add .` publishes them. The `.gitignore` also repeats its `node_modules/` block twice. | Delete the two empty files and the stray folder, decide on `AGENTS.md` (commit or ignore), dedupe the block. See also the note at the end about three files my own commands created. | S |
| F5 | `Cargo.toml:45` (`rayon`), `:77-81` (`eframe`, `egui`, `rfd` 0.15), `:84-86` (`three-d`), `:95` (`egui_extras`) | Six `[workspace.dependencies]` no member uses, with comments describing a renderer the app dropped at the B7 cutover ("eframe runs the Glow renderer", "three-d 0.18 shares eframe 0.29's GL context"). None is in `Cargo.lock`, so the build is unaffected; it is the first file a reader of the 1.0 repo opens. `rodio`'s comment (`:90-93`) still says "playback". | Remove the six entries and their comments; reword the `rodio` comment to "decode only". | S |

## Fix soon

### 1. Dead code left from v1 (M)

Public functions with **no caller at all** (one reference in the tree: the definition). Clippy does not flag `pub` items in a library crate, so these survive `-D warnings`.

- `lodestash-core/src/catalog/mod.rs`: `package_source_root` :1289, `audio_assets_needing_embedding` :4248, `remove_category_assignment` :5824, `assets_with_edges` :7012.
- `lodestash-engine/src/config.rs`: `record_open` :759, `record_project_open` :767, `add_source_to_project` :778, `add_pack_only_source` :790, `remove_source_from_project` :844.
- `lodestash-engine/src/models.rs`: `clap_installed` :256, `download_clap` :267, `siglip_installed` :587, `download_siglip` :600.
- `lodestash-engine/src`: `engine.rs:616 appraise_progress`, `egress.rs:235 agent_may_receive_any`, `thumbs.rs:56 needs_thumbnail`, `appraise/audio.rs:311 audio_duration_ms`, `appraise/tag.rs:665 tag_preview`, `persist.rs:74 crawl_records_in_workspace` (and `persist.rs:20 crawl_record`, whose only caller it is).
- `lodestash-ingest/src`: `crawler.rs:139 now_unix`, `mesh.rs:433 load_gltf`, `metrics.rs:228 triangle_count`, `thumb.rs:241 evict_cache`, `thumb.rs:294 write_package_icon`.
- Others: `lodestash-ai/src/endpoint.rs:83 is_remote`, `lodestash-ai/src/ollama.rs:64 with_host`, `lodestash-api/src/handshake.rs:42 with_catalog`, `lodestash-protocol/src/error.rs:51 into_envelope`.

Public functions **only tests call** (65 by the same scan). The ones that are product logic rather than test seams:

- The docs' named set, confirmed: `flag_identify_all` `catalog/mod.rs:6167`, `flag_identify_untagged` :6178, and also `flag_identify_assets` :6192.
- Queue readers superseded by their `_within` forms: `visual_assets_needing_embedding` :4209, `audio_assets_needing_tags` :4228, `assets_needing_metrics` :4264, `assets_needing_dep_scan` :4280, `assets_needing_tags` :6787, `assets_needing_preview` :7311.
- `catalog/mod.rs`: `unmaterialize_package` :1763, `assets_for_source` :1804 (28 test references), `add_asset_tag` :4571, `remove_asset_tag` :4539, `export_batch_files` :5006, `import_batch_files` :5108, `record_imports` :5531, `create_starter_taxonomy` :5656, `assign_category_manual` :5804, `bump_taxonomy_version` :5842, `embeddings_for_knn` :7724; `tagbatch.rs:919 apply_tag_review`; `fusion.rs:25 rrf_fuse`.
- `lodestash-engine/src/media.rs:555 parse_range`: 13 test references and no product caller. The live `Range` parser is a second implementation at `lodestash-api/src/routes.rs:639`. The tests cover the copy nobody runs.
- `lodestash-ingest/src/unitypackage.rs`: `extract_to_workspace` :709, `extract_at_offsets` :833, `write_package` :1464 (a fixture builder living in product code); `vectorize.rs:321 view_svg`.
- `lodestash-ai/src/worker.rs:15 embed_dirty`.

Writer commands only tests send (`crates/lodestash-engine/src/writer/mod.rs`):

- `Op::IdentifyAll` :308 (arm :2523) and `Op::IdentifyOne` :323 (arm :2534): confirmed.
- `Op::RemoveFromLibrary` :155 (arm :2179, helper `remove_from_library` :3667): sent only by `tests_engine.rs:475` and `:534`. ADR-0027 withdrew the non-undoable asset-level remove, so this is the superseded v1 path.
- `Op::PersistScan` :179: product sends only `PersistScanFor`; ten test sites send the plain form. That is why the arm needs the `unreachable!` at :2212.

`Job::detail` (`jobs.rs:152`, set at `ops/gate.rs:56`, sent at `jobs.rs:340`): confirmed unread by the web. It appears only in `web/src/api/generated.ts`.

Web:

- `web/src/ui/ReviewCard.svelte` (105 lines): exported from `ui/index.ts`, imported nowhere, not even by the gallery.
- `web/src/app/overlay.ts:49 isTopModal` and `web/src/features/settings/settings.ts:73 kbToMb`: no caller.
- Test-only: `features/settings/settings.ts:76 mbToKb`, `features/jobs/jobs.ts:11 jobTone`; `features/filters/filters.ts:85 traitCounts` is used by the gallery and tests only.
- About 100 exported types and constants are used only inside their own file (over-exported, harmless; `noUnusedLocals` cannot see them).

### 2. Stale comments after the v2 rewrite (S)

References to symbols that no longer exist:

- `crates/lodestash-engine/src/config.rs:731`: "Feeds the API's `ServerState::set_allowed`".
- `crates/lodestash-engine/src/ops/packages.rs:489`: intra-doc link to `no_entry_preview`.
- `crates/lodestash-engine/src/thumbs.rs:61`: "`generate_texture`".
- `crates/lodestash-engine/src/writer/mod.rs:2952`: "`revert_set_tags` restores on undo".
- `crates/lodestash-ingest/src/render3d.rs:14`: "see `sample_albedo`".
- `crates/lodestash-core/src/catalog/listing.rs:678`: "Answered from `idx_asset_name_key_pending`". No such index exists; the query at :681-684 scans `name_key IS NULL`.
- `crates/lodestash-core/src/catalog/tests_catalog.rs:3210`: "`persist_to_catalog`".
- `crates/lodestash-protocol/tests/dto_wire.rs:48`: "lodestash-mcp lib.rs tests". That crate has no `lib.rs`.

Comments describing the egui shell or the removed `lodestash-ui` crate as if present (18 lines in 13 files). The ones that mislead: `lodestash-engine/src/audio.rs:3-5` ("Playback stays in the UI crate: its rodio sink is `!Send`"), `lodestash-ingest/src/metrics.rs:4`, `lodestash-engine/src/thumbs.rs:3`, `types.rs:3`, `:34`, `:64`, `:185`, `grid.rs:1`, `persist.rs:1`, `scan.rs:4-7`, `writer/mod.rs:306`, `lodestash-ingest/src/render3d.rs:6` (the CPU-rasteriser rationale cites eframe's GL context), `lodestash-core/src/catalog/mod.rs:6747`.

Leftover statements: `crates/lodestash-core/src/catalog/mod.rs:2127-2128` (`// Keep the old count contract…` / `let _ = changed;` on a value nothing reads) and `crates/lodestash-engine/src/ops/sources.rs:184` (`let _ = path;` to quiet the non-test build; `#[cfg_attr(not(test), allow(unused_variables))]` on the closure parameter says it better).

Docs that contradict the code: `docs/superpowers/plans/2026-11-30-v2-undo-fence.md:62` (see Summary).

### 3. Size and shape (L, after 1.0)

Functions of 150 lines or more (13; 37 are 100 or more; 2,493 functions scanned):

| Lines | Function | Where |
|---|---|---|
| 1,038 | `run` (one `match` over 66 `Op` variants, brace depth 9) | `lodestash-engine/src/writer/mod.rs:2037` |
| 439 | `writer_main` | `writer/mod.rs:1428` |
| 255 | `apply_tag_batch_guarded` | `lodestash-core/src/catalog/tagbatch.rs:657` |
| 242 | `judge_folder` | `lodestash-engine/src/ops/bridge.rs:661` |
| 232 | `drain_api_tags` | `lodestash-engine/src/appraise/cloud.rs:20` |
| 223 | `evidence` | `lodestash-engine/src/ops/evidence.rs:290` |
| 216 | `reconcile_moves` | `lodestash-core/src/catalog/moves.rs:76` |
| 214 | `record_crawl` | `lodestash-core/src/catalog/mod.rs:1318` |
| 214 | `apply_tag_review_guarded` | `catalog/tagbatch.rs:926` |
| 187 | `copy_run` | `lodestash-engine/src/ops/file_copy.rs:125` |
| 182 | `park_tag_batch` | `lodestash-engine/src/ops/tags.rs:253` |
| 178 | `judge_relink` | `ops/bridge.rs:387` |
| 160 | `vocabulary` | `lodestash-engine/src/ops/analysis.rs:148` |

`run` is the only function past depth 8. Its `ExtractPackage` arm alone is about 170 lines (:2627-2795).

**`crates/lodestash-core/src/catalog/mod.rs` (8,223 lines).** Two `impl Catalog` blocks hold nearly all of it: :793-2137 and :3711-7854. Twenty sibling modules already exist, so the pattern is set. Natural seams, by line range:

- `schema.rs`: `MIGRATIONS`, `SCHEMA_VERSION`, `open`, the migration steps (:528-1105).
- `crawl.rs`: `upsert_package`, `record_crawl`, `mint_in_pack_assets`, `materialize_in_pack_assets`, `reconcile_missing` (:1242-1925).
- `packages.rs`: entry rows, locators, entry meta, `list_packages`, pipeline and keep-cached (:3716-4172, :6225-6520, :6855-6980).
- `queues.rs`: every `*_needing_*` reader (:4173-4300, :6787-6800, :7145, :7311).
- `dependencies.rs`: `record_dependencies*`, inferred texture edges, `dependency_closure`, relationship ignore/restore (:4302-4469, :6980-7096).
- `tags.rs`: `set_tags`, `tags_for_asset`, `normalize_tag`, trait upserts (:2138-2200, :4470-4678, :6550-6786).
- `projects.rs`: projects, staging tray, export/import batches, import states (:4679-5632).
- `mapping.rs` (or into the existing `taxonomy.rs`): taxonomy creation and `apply_mapping` (:5633-6131).
- `search.rs`: embeddings, `search_assets`, `hybrid_search*`, `QuerySpace` (:7463-7917).
- `rows.rs`: the 40-odd plain row structs at :19-447 and :3482-3710.

**`crates/lodestash-engine/src/writer/mod.rs` (5,410 lines; 1,420 of them the inline test module from :3989).**

- `op.rs`: `Op`, `Probe`, `WriteResult`, `Target` (:43-620).
- `handle.rs`: `WriterHandle`, `WriteError`, `Inbox`, `spawn`, `supervised` (:947-1240).
- `main_loop.rs`: `open_checked_catalog`, `writer_main`, `DailyBackups`, watch rebuild (:1242-2035).
- `run.rs`: the dispatch only, each arm a call into a per-area function.
- `packs.rs`: `harvest_pack_metadata`, `sync_pack`, `spawn_extract_worker`, `materialize_extract`, the `ExtractPackage` arm (:646-770, :3449-3666).
- `undo.rs`: `undo_export_batch`, `undo_import_batch`, `remove_if_unchanged`, `project_file` (:3079-3448).
- `delete.rs`: `deletable`, `confirm_unmoved`, `delete_from_disk` (:3775-3987).
- `tests.rs`: the inline module, as every other engine area already does.

Other large product files, for reference: `lodestash-ingest/src/unitypackage.rs` 3,061, `mesh.rs` 1,964 (tests from :1167), `lodestash-engine/src/config_store.rs` 1,812 (tests from about :870), `ops/mod.rs` 1,695, `read_sql.rs` 1,572, `ops/library.rs` 1,379, `config.rs` 1,354. Web: `web/src/app/LibraryApp.svelte` 1,348 lines of which 954 are script (the one web file that wants splitting into flows), `screens/LibraryScreen.svelte` 725, `ui/Button.svelte` 646 (499 of them CSS variants, fine).

### 4. Duplication (M)

- **Poison-tolerant lock helper, four copies**: `lodestash-api/src/session.rs:29`, `lodestash-engine/src/jobs.rs:368`, `ops/mod.rs:209`, `throughput.rs:16` (this one is `pub`), plus the same expression inline at about 70 more sites. One `pub(crate)` helper per crate would do.
- **`engine.json` location, two copies**: `lodestash-api/src/handshake.rs:50-62` and `lodestash-mcp/src/launch.rs:59-71` have identical bodies. If one changes, the MCP server stops finding the app. The `Handshake` struct is also declared twice (`lodestash-api/src/handshake.rs:9`, `lodestash-protocol/src/handshake.rs:9`) although `lodestash-api` already depends on `lodestash-protocol`.
- **HTTP `Range` parsing, two copies**: `lodestash-api/src/routes.rs:639` (live) and `lodestash-engine/src/media.rs:555` (tested, uncalled).
- **Path separator normalisation**: `replace('\\', "/")` at 17 product sites (`lodestash-core/src/types.rs`, `lodestash-engine/src/persist.rs:23`, `paths.rs`, `sandbox.rs`, `scan.rs`, `read_sql.rs`, `writer/mod.rs`, seven files under `ops/`, `lodestash-ingest/src/mesh.rs`, `unitypackage.rs`). No shared `to_slashes`.
- **Temp-file-then-rename write**, written out at nine sites: `config_store.rs:642`, `models.rs:499` and `:686`, `ops/entries.rs:466`, `ops/file_copy.rs:484`, `thumbs.rs:158`, `lodestash-ingest/src/mesh.rs:902-914`, `thumb.rs:85`, `unitypackage.rs:1414`.
- **Request digest**: `ops/analysis.rs:51-53` and `ops/tags.rs:115-117` are the same three lines; the `blake3::hash(text).to_hex()[..N]` idiom appears at four more (`ops/discovery.rs:51`, `evidence.rs:98`, `library.rs:114`, `media.rs:354`).
- **Namespace folding**: `tagbatch.rs:318 namespace_of` repeats what `catalog/mod.rs:2196-2197` does inside `normalize_tag`.
- **Cache keys over (path, size, mtime)**: `lodestash-ingest/src/mesh.rs:1003`, `thumb.rs:51`, `thumb.rs:408`.
- **Timing constants**: `SETTLE = 5 s` is declared nine times (`lodestash-api/tests/common/mod.rs:20`; `lodestash-engine/src/tests_engine.rs:14`; `ops/tests.rs:19`, `tests_agent_writes.rs:19`, `tests_export_names.rs:20`, `tests_import_conflict.rs:21`, `tests_level1.rs:21`, `tests_level1_guids.rs:20`, `tests_unreachable.rs:19`). `STATUS_POLL = 250 ms` twice (`lodestash-api/src/events.rs:41`, `lodestash-desktop/src/window.rs:40`); `POLL = 100 ms` twice (`mcp_server.rs:71`, `lodestash-mcp/src/launch.rs:36`).
- **Test harness helpers copied between files**: `engine_over` five times under `lodestash-engine/src/ops/` (`tests.rs:24`, `tests_connect.rs:18`, `tests_entries.rs:16`, `tests_pack_import.rs:21`, `tests_pack_previews.rs:98`); `fn rec(..) -> CrawlRecord` fourteen times with seven signatures; `png(w, h)` four times under `ops/tests_*`; `wav` four times. The engine has `appraise/testkit.rs` already; an `ops/testkit.rs` would absorb most of it.

### 5. Locks and error handling (S)

- `crates/lodestash-engine/src/changes.rs:102`, `:115`, `:124`, `:133`, `:149`, `:151`, `:156` and `crates/lodestash-core/src/catalog/snapshots.rs:97` panic on a poisoned mutex, where 74 other sites recover with `into_inner`. Both are safe today: the `changes` critical sections only set flags, and nothing I could find in `build_snapshot` panics. The snapshot one is worth changing anyway, because `snapshots.rs:204-225` holds the process-wide cache lock across a whole table read; one panic there would make every later semantic search panic until restart.
- `crates/lodestash-engine/src/writer/identify.rs:559`: `let _ = catalog.stamp_entry_meta(..)`. A failed catalog write is retried next turn, which is fine, but it is silent; log it at `debug`.
- Cache writes that discard errors are deliberate and documented (`lodestash-ingest/src/mesh.rs:900-914`, `ops/entries.rs:394-395` and `:525-526`, `ops/entry_contents.rs:204-205` and `:256-257`, `media.rs:543-545`). Leave.
- Not audited in depth: whether agent-facing error text can carry absolute paths. `ops/mod.rs:323` rewrites the home directory in answers, which suggests it is handled; I did not trace every `ApiError`.

### 6. Dependencies and manifests (S)

- `crates/lodestash-ai/Cargo.toml`: `serde` is declared and never named in `src/` (only `serde_json` is).
- `rodio` (`crates/lodestash-engine/Cargo.toml`, used at `audio.rs:11`, `appraise/audio.rs:26` and `:331`) is used only as a decoder, but it links `cpal`, and with it `alsa` on Linux (the reason CI installs `libasound2-dev`). v2 plays audio in the webview. Decoding through `symphonia` directly, or a `rodio` version whose playback is optional, would drop an audio-output stack the app never opens. M.
- `crates/lodestash-engine/Cargo.toml`: no `authors` or `description`, unlike the other eight crates; `rust-version = "1.89"` while the workspace and `.clippy.toml` say 1.80. Since `lodestash-api`, `-desktop` and the tests depend on the engine, the app's real floor is 1.89 and the toolchain pin is 1.96. State one number.
- `crates/lodestash-engine/clippy.toml` is tracked and empty. If it exists to shadow the root `msrv = "1.80"`, it needs a comment saying so; otherwise delete it.
- `tests/corpus/README.md` is the only file under the root `tests/` and lists "planned samples" that never arrived.
- `docs/TECH-STACK.md` does not name `walkdir` (`crates/lodestash-ingest/Cargo.toml`), `typescript` or `@sveltejs/vite-plugin-svelte` (`web/package.json`). Every other direct dependency is named. Its section 5.3 sits before 5.2.
- Duplicate versions: 35 crates resolve at more than one version (`cargo tree -d`). They are transitive (`windows-sys` ×5, `windows-core` ×3, `syn` ×3, `getrandom` ×3, `hashbrown` ×3, `thiserror`, `dirs`, `base64`, `schemars` ×2 each). `dirs` and `schemars` are the two that are also direct dependencies, so those are the ones to check for an alignable version; I did not trace which parent pulls the second copy.
- `tempfile` in the engine's normal dependencies is right: `appraise/resolve.rs:126` uses it in product code.

### 7. Lint suppressions (S)

Rust, product and fixture code: 15 `#[allow]` and 3 `cfg_attr(.., allow(dead_code))`.

- Justified by their comment: `jobs.rs:166` and `ops/files.rs:380` (`deprecated`: `fetch_update` until the toolchain pin moves), `types.rs:235`, `fixture/fixture-catalog.rs:69`, the three `cfg_attr(not(windows), ..)` at `lodestash-desktop/src/system.rs:40`, `lodestash-engine/src/secrets.rs:25` and `:89`.
- Correct but uncommented: `clippy::type_complexity` at `catalog/mod.rs:5658`, `ops/bridge.rs:660`, `ops/projects.rs:646`, `lodestash-ingest/src/mesh.rs:152`, `:448`, `:459`; `clippy::result_large_err` at `lodestash-mcp/src/http.rs:325`; `clippy::too_many_arguments` at `fixture/catalog.rs:97`, `:126`, `:153`.
- Too broad: `crates/lodestash-engine/src/appraise/mod.rs:20` is a module-wide `#![allow(clippy::too_many_arguments)]` with no comment. It silences the lint for every submodule of `appraise`; put it on the functions that need it.

Web: 0 `eslint-disable`, 0 `@ts-ignore`/`@ts-expect-error`, 0 `any`, 0 non-null assertions. 62 `svelte-ignore`: 55 are `state_referenced_locally` on props that are fixed for a component's life (commented at first use, e.g. `web/src/app/LibraryApp.svelte:74-75`), 7 are a11y on pointer-only surfaces (`ui/Dialog.svelte:137`, `ui/EntryRow.svelte:49` and `:51`, `ui/ResizeHandle.svelte:89`, `features/palette/CommandPalette.svelte:174`, `features/traits/MappingTab.svelte:161`, `gallery/Gallery.svelte:573`). Two `as unknown as` casts at typed boundaries (`api/client.ts:221`, `api/events.ts:134`), both reasonable.

### 8. Tests (S)

- No vacuous tests found. A scan flagged 15 Rust tests with no assertion in the body; the three I opened delegate to asserting helpers (`tests_name_key.rs:221`, `tests_read_sql.rs:613-628`, `dto_wire.rs:35`). All 955 web/script tests contain an `expect`/`assert`.
- 35 `#[ignore]`, each explained, but 14 are bare `#[ignore]` with the reason only in a doc comment, so `cargo test` prints none: `lodestash-ai/src/onnx.rs:184`, `:201`, `:253`; `siglip.rs:179`; `lodestash-ai/tests/clap_audio.rs:43`, `siglip_multiview.rs:75`, `siglip_search.rs:23`; `catalog/tests_catalog.rs:1969`, `tests_folders.rs:279`; `lodestash-engine/src/thumbs.rs:273`; `lodestash-ingest/src/decimate.rs:527`, `mesh.rs:1941`. Use `#[ignore = "…"]` as the other 21 do.
- 80 sleeps inside test bodies. Most are short waits inside polling loops. The ones that are the synchronisation itself (sleep, then assert that nothing happened) are inherently timing-bound: `lodestash-engine/src/tests_watch.rs:92` (2.5 s) and `:130` (three waits of 1.5 s or more), `tests_appraise.rs:438` and `tests_requeue.rs:505` (2 s each), `models/tests.rs:224` (3 s), `mcp_server/tests.rs:474`, `:558`, `:579` (0.3-0.9 s each), `tests_pause.rs:148`, `tests_auto_identify.rs:111`, `lodestash-api/tests/routes.rs:673` (1.5 s), `lodestash-api/tests/events.rs:264`. They are the natural candidates when a run goes flaky under load.

## Leave

- **The 32 `expect()`s in product code.** I checked each. `normalize_tag(..).expect("checked above")` at `tagbatch.rs:347`, `vocabulary.rs:253` and `:430` follows a validator that already rejected the only `None` case (an empty label; the namespace cannot make it `None`). `handles.progress.expect(..)` at `writer/mod.rs:2708` and `:3546` holds because `JobRegistry::adopt` and `open(.., true)` always carry progress (`jobs.rs:564-571`). `routes.rs:559` and `:567` format digits into a header. `persist.rs:30` is behind a `filter(is_some)`. `raster.rs:156` receives the image crate's own buffer. `lodestash-mcp/src/tools.rs:326` looks up a name in the static catalog.
- **`unreachable!` at `writer/mod.rs:2212`.** The arm binds exactly the two variants. It goes away if `Op::PersistScan` is deleted.
- **The writer's `catch_unwind` (`writer/mod.rs:1158`) and the ONNX loaders' (`lodestash-ai/src/onnx.rs:48`, `clap.rs:51`, `siglip.rs:52`).** They depend on unwinding. Do not add `panic = "abort"` to the release profile.
- **`eprintln!` at `lodestash-desktop/src/background.rs:166`, `:195`, `:203`, `:213`, `headless.rs:65`, `:71`, `:80`, `lib.rs:53`, `lodestash-mcp/src/main.rs:46`.** Command-line failure text for the headless and MCP entry points, where stderr is the interface.
- **`ponytail:` notes (32).** The project's marker for an accepted shortcut with its ceiling stated. They are the reason there are no `TODO`s; each reads as a decision, not a leftover.
- **`#[allow(deprecated)]` on `fetch_update`** (`jobs.rs:166`, `ops/files.rs:380`). Correct until the pinned toolchain passes the rename.
- **Test seams that are `pub`**: `Engine::start_with` (56 test uses), `set_mcp_token_store`, `set_destination_token_vault`, `set_mcp_restart_policy`, `set_recycle_bin`, `set_query_embedder`, `set_preview_renderer`, `set_payload_resolver`, `set_unity_hub_file`, `set_unity_cache_roots`, `set_models_dir`, `set_quiet_after`, and `lodestash-api`'s `set_ui`, `set_event_timing`, `mint_ui_code_valid_for`. Integration tests in other crates need them. `#[doc(hidden)]` would mark the intent.
- **`let _ = fs::remove_file(..)` on temp and partial files** (about 20 sites) and `let _ = tx.send(..)` to a receiver that may be gone. Correct best-effort cleanup.
- **`web/src/fixtures/library.ts` and `web/src/gallery/`.** Dev-only by design and imported by no product module; the problem is only that the release embeds them (F1).
- **`tempfile` as a normal dependency of the engine**, and `lodestash-desktop` keeping its name (`crates/lodestash-desktop/Cargo.toml:11-14` explains why).
- **`web/src/api/generated.ts` (4,108 lines)** is generated and checked by `gen-api-types.mjs --check`.
- **Module docs.** Every product module opens with `//!` except `lodestash-desktop/src/main.rs`, `lodestash-protocol/src/dto/common.rs` and `lodestash-protocol/src/macros.rs`.

## Counts

| Measure | Count |
|---|---|
| Rust lines under `crates/` | 141,840 (about 72k product, 70k test) |
| Web and script lines (`web/src`, `scripts`) | 70,349 (4,108 generated) |
| `TODO` / `FIXME` / `XXX` / `HACK` | 0 |
| `ponytail:` accepted-shortcut notes | 32 |
| `dbg!`, `todo!`, `unimplemented!` | 0 |
| `println!` in product code | 0 |
| `eprintln!` in product code | 9 (CLI entry points) |
| `console.*` / `debugger` in `web/src` (non-test) | 0 |
| `unwrap()` in product code | 0 |
| `expect()` in product code | 32 (8 on locks) |
| `panic!` / `unreachable!` in product code | 0 / 1 |
| `unsafe` blocks | 4, all with `SAFETY` notes (`lodestash-mcp/src/launch.rs`) |
| Poison-tolerant lock sites / poison-panicking | 74 / 8 |
| `#[allow]` in product and fixture code | 15, plus 3 `cfg_attr`; 8 more in tests |
| `eslint-disable`, `@ts-ignore`, `any` | 0 |
| `svelte-ignore` | 62 (55 state, 7 a11y) |
| `let _ =` in product code | 76 (most are channel sends and cleanup) |
| Functions ≥ 100 / ≥ 150 lines | 37 / 13 of 2,493 |
| Longest function | 1,038 lines (`writer::run`) |
| Largest file | 8,223 lines (`catalog/mod.rs`) |
| `pub` functions with no product caller | 93 (28 with no caller at all) |
| Writer `Op` variants only tests send | 4 of 64 non-test variants |
| Unused workspace dependencies | 6 |
| Crates resolved at more than one version | 35 |
| Rust tests / web and script tests | 1,181 / 955 |
| `#[ignore]` (bare) | 35 (14) |
| `skip` / `only` / `todo` in web tests | 0 |
| Sleeps inside Rust test bodies | 80 |
| Comment references to missing symbols | 8 |

## Batch plan

Two agents, split by directory so neither touches the other's files.

**Agent A owns `crates/lodestash-core/`, `crates/lodestash-engine/src/`, `crates/lodestash-ingest/src/`, `crates/lodestash-ai/src/`.**

- A1 (before 1.0): F3, the credential clear (`config_store.rs`, `secrets.rs`, and the `mcp_server.rs` caller of `clear`).
- A2: delete the 28 uncalled functions in these crates and the four test-only `Op` variants with the tests that exist only for them; decide per function for the test-only list. This contradicts `docs/AI-PIPELINE.md:113` and `docs/DATA-MODEL.md:764`, which A updates in the same change.
- A3: stale comments in these crates (section 2), the two leftover `let _` statements, lock handling in `changes.rs` and `snapshots.rs`.
- A4: suppressions in these crates (comment the `type_complexity` allows, narrow `appraise/mod.rs:20`), bare `#[ignore]` reasons, an `ops/testkit.rs` for `engine_over`, `rec`, `png`, `SETTLE`.
- A5 (after 1.0, alone): the `catalog/mod.rs` and `writer/mod.rs` splits. Nothing else should be in flight in those two files.

**Agent B owns the repo root, every `Cargo.toml`, `crates/lodestash-api/`, `-mcp/`, `-protocol/`, `-desktop/`, `-log/`, `web/`, `scripts/`, and all of `docs/` except the two lines above.**

- B1 (before 1.0): F1 (`lodestash-api/build.rs` plus a test), F2 and F4 (`.gitignore`, the tracked screenshot, stray root files), F5 (root `Cargo.toml`).
- B2: manifests: `serde` out of `lodestash-ai`, engine metadata and the MSRV statement, the empty `clippy.toml`, `tests/corpus/README.md`, the `rodio` decision.
- B3: handshake duplication (`lodestash-api/src/handshake.rs`, `lodestash-protocol/src/handshake.rs`, `lodestash-mcp/src/launch.rs`), `with_catalog`, `into_envelope`, and a test pinning that both sides compute the same `engine.json` path.
- B4: web dead code (`ui/ReviewCard.svelte`, `ui/index.ts`, `app/overlay.ts`, `features/settings/settings.ts`, `features/jobs/jobs.ts`).
- B5: docs: `TECH-STACK.md` (`walkdir`, `typescript`, the Svelte Vite plugin, section order), the `execute_reclaim` line in the undo-fence plan, `dto_wire.rs:48`.

One cross-boundary item: removing `media.rs:555 parse_range` (A) leaves `routes.rs:639` (B) as the only `Range` parser, so its tests should move with it. Do it as one change under B after A2 lands. `docs/KANBAN.md` cards for both batches are best added by the lead, so the two agents do not both edit the board.

## Note on this review's footprint

Three untracked files appeared in the repo root during the review: `1'` (12 bytes), `4'` (0 bytes) and `793` (0 bytes), stamped 09:39-09:45 on 2026-12-01. Their names match comparison operators inside quoted `awk` programs I ran (`$1>1`, `$1>=4`, `NR>=793`), so they are side effects of my commands. My attempt to delete them was blocked by the permission system, so they are still there and need removing by hand. Nothing tracked was modified. `scripts/design/lib/prototype.mjs` (modified) and `scripts/design/lib/prototype.test.mjs` (untracked) also show in `git status`; those are not mine.
