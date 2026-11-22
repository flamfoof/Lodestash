# v2 P7 — Pack previews: a model drawn from the archive, and each entry's colour space

> 2026-11-23 — written, then built, on `v2/p7-pack-previews` off `rewrite/v2` (82e71a7; merged
> with `rewrite/v2` dd91ebb before the final gates). Not pushed. *As built* at the end is the
> record.

**Goal:** close two things the pack browser still could not say before extraction — engine and
web.

1. **A picture entry's colour space.** The [bones & colour space plan](2026-11-22-v2-p8-bones-colorspace.md)
   left an extracted or in-pack picture's colour space unknown: its `.meta` is the archive's
   `asset.meta`, which the manifest read holds but did not keep. Keep it (a migration), catch up
   packs read before it without blocking, and serve it on `PackEntry` and as the fallback of an
   extracted or in-pack asset's `AssetStats.color_space`.
2. **A model entry's preview** ([Screens F](2026-11-22-v2-p7-screens-f.md) *API gaps*): a
   thumbnail of an FBX / OBJ / glTF entry read from the archive with `package_entry_preview`'s caps
   discipline, rendered the way an extracted model's thumbnail is, cached; a prefab or a script
   says "no preview" with a reason. Drawn in the pack browser's pane.

**Rules:** the archive, its `.meta`s, originals and the Unity Asset Store cache are only read;
nothing a `.unitypackage` declares sizes a read. Both are UI-only (`Ui` audience): the agent
surface and the MCP ↔ REST pairing are untouched. Wire shapes: ENGINE-API §2–§3; schema:
DATA-MODEL §7, §13, §14; screen behaviour: UI-SPEC §0.2/§4; pixels: DEVIATIONS `unity`.

## Decisions

- **The colour space is read where the `.meta` already is.** `parse_meta` runs
  `metrics::meta_color_space` (M39's rules) over the same text; an `asset.meta` over 64 KiB,
  skipped by the manifest before, is still scanned over the 64 KiB read (`read_meta_entry`) — the
  import settings precede a sprite sheet's list. No second read, no YAML parse of a cut file.
- **Stored on the entry, stamped on the pack (M40).** `package_entry.color_space` (`CHECK srgb |
  linear`) and `package.entry_meta_version` (`ENTRY_META_VERSION` = 1). `record_package_entries`
  writes the value and stamps the pack, so every read from now on — import, discovery, Sync, the
  scan's pack step — is current. A catalog's packs recorded before are `0`.
- **The catch-up re-reads an archive once, off the writer.** The idle lane's turn
  (`IdleLane::catch_up_entry_meta`) lists up to 64 packs behind: one with **no picture entry** (by
  extension) is stamped without a read; one whose archive is missing is skipped for the session;
  the first left is re-read by `read_manifest_with_progress` on a worker (`spawn_slice`, its own
  in-flight flag; the engine's stop is the read's cancel), and the result lands as
  `WriterMsg::EntryMetaRead` — `set_entry_color_spaces` writes each value only on the entry still
  recorded **at the offset it was read at** (an archive replaced in between does not paint stale
  locators) and stamps the pack. One archive in flight, none during an extraction; the version is
  the bookmark across restarts. A read that fails leaves the pack behind for the next start.
- **Served as a fallback, not copied.** An extracted or in-pack asset keeps `asset.color_space`
  `NULL` (its workspace copy has no `.meta`); `summaries_where` answers `COALESCE(asset's, its
  primary file's entry's, the entry with its GUID in its pack)`. `PackEntry.color_space` is the
  entry's own, else its asset's.
- **A model preview is the same operation.** `package_entry_preview` classifies an entry
  (`entry_drawn`): a picture (not PSD), a model it reads from memory (FBX, OBJ, **GLB** — not a
  `.gltf`, whose buffers are other files or data URIs the in-memory read does not decode), or a
  refusal with the reason (a prefab, a script or shader, another model format, a PSD) — `404`.
- **Bounded as the picture is, plus a parser's bounds.** Declared size over **64 MiB**
  (`ENTRY_MODEL_MAX_BYTES` = `mesh::UNTRUSTED_MODEL_MAX_BYTES`) is `413` before the archive is
  opened; the payload is verified against its tar header (`read_entry_payload`, `409`); the parse
  is `mesh::load_untrusted`: `ufbx::load_memory` with each allocator held to **512 MiB**, no
  external file (no `.mtl`, `.fbm`, texture — a path in a hostile FBX is not followed onto this
  machine), animation and embedded media skipped, **1,000,000 triangles** counted off the scene
  before the soup is flattened (`413`); a GLB through `three-d-asset`'s `RawAssets` holding only
  these bytes; a parser panic is an error. The render is the extracted thumbnail's
  (`thumb::generate_model_from_untrusted_bytes`): hulls dropped, decimated to the person's preview
  quality budget, one hero view on a transparent background, 512 px. Cached as
  `entry_<key>_512_<budget>.png`. Under a heavy-work slot (`Engine::heavy`).

**Trade-off accepted:** the catch-up costs one full inflate per older pack that has pictures — the
cost of a Sync, paid once, in the background. A library of many large packs takes a while to show
every Color space row; nothing waits on it.

## Review findings folded in (lead, 2026-11-22)

An independent review of `rewrite/v2` found five defects in the pack code; fixed first, each with
a test that failed before it (commits `6925c70`, `82e7f24`):

1. `extract_at_offsets_from` trusted the catalogued offset — now `header_confirms` checks the
   512-byte header (`<guid>/asset`, size) and fails as source-changed ("Sync the pack"); a Sync
   clears gone entries' locators (`Catalog::clear_entry_locators`).
2. `mint_in_pack_assets`' pack-wide "anything extracted?" guard → per entry (an unlinked extracted
   row at that pathname or GUID).
3. A cancelled dependency walk answered `complete: true` and was cached → `complete: false`,
   `cancelled`, never cached.
4. `package_entry_preview` / `_waveform` / `_dependencies` now run their archive work under
   `Engine::heavy` (a cached answer takes no slot).
5. `deps::referenced_guids` dedupes with a `HashSet`.

## Tasks

- [x] Ingest: `UnityMeta.color_space`, `read_meta_entry`; `mesh::load_untrusted` (+ bounds),
  `gltf_from_raw`; `thumb::generate_model_from_untrusted_bytes`
- [x] Core: M40, `EXPECTED_COLUMNS`, `PackageEntryRecord.color_space`, `stamp_entry_meta`,
  `packages_behind_entry_meta`, `set_entry_color_spaces`, the summaries' fallback,
  `PackageEntryRow.color_space`
- [x] Engine: `entry_drawn`, `entry_model_preview`; the idle-lane catch-up and its message;
  `PackEntry.color_space`; the fixture's Stone Cliffs model a real ASCII FBX, its albedo an sRGB
  `.meta` (the 19 assets untouched)
- [x] Protocol: `PackEntry.color_space` (optional in the schema, always sent); the preview op's
  description; `protocol.schema.json`, `generated.ts`
- [x] Web: `previewable` / `drawnModel` / `noPreviewReason` / `entryColorSpace`; the pane draws the
  model, says a prefab's or script's reason, and a picture's colour space; vitest; the app gate
- [x] Docs: DATA-MODEL §7, §13 (M40, the repair list), §14; ENGINE-API §2, §3; INGESTION §2, §3;
  UI-SPEC §4; DEVIATIONS `unity` and the stat-block row; Screens F's gaps, API gaps 4's and the
  bones plan's *Not done*; KANBAN; HANDOFF

## As built (2026-11-23)

**Tests** (real small files, temp directories only):

- ingest `unitypackage::tests::the_manifest_keeps_each_pictures_color_space` — sRGB, a normal map
  linear, another importer none, a `.meta` past 64 KiB still read for it (nothing else of it);
  `mesh::gltf_tests::an_untrusted_model_is_read_from_its_bytes_within_bounds` — ASCII FBX, OBJ
  (its `mtllib` not followed), GLB load; a `.gltf`, a GLB naming its buffer as another file, junk
  refused, not crashed on; the byte and triangle bounds said apart;
  `thumb::tests::a_model_held_in_memory_is_drawn_as_a_thumbnail`.
- core `tests_lifecycle::m40_adds_an_entrys_color_space_and_queues_packs_read_before_it` (M39 →
  M40 backed up, rows kept, the queue, offset-matched writes, the in-pack fallback, the `CHECK`);
  `a_catalog_at_v40_without_m40s_columns_is_repaired_on_open`.
- engine `ops::tests_pack_previews` — a model entry drawn (FBX, OBJ), cached, `422` for junk,
  `413` for a declared 5 GiB, a prefab / script / `.blend` `404` with the reason, `409` after a
  re-export, the archive only read; a picture entry's colour space on `PackEntry` and on its
  extracted asset's stats; the idle-lane catch-up (read once, a sound-only pack stamped without a
  read, a missing archive left behind and not retried this session).
- web: `unity.test.ts` (drawn kinds, reasons, colour words), `App.test.ts` (the model's preview
  URL and refusal line, a script's reason).
- app gate: Stone Cliffs' model drawn before extraction (`naturalWidth > 0`), its script's reason,
  its albedo's `sRGB` from the archived `.meta`.

**Gates (2026-11-23, after merging `rewrite/v2` dd91ebb):** `cargo test --workspace` 907
passed, 0 failed, 23 ignored (888 at the branch point; the merge brought its own); clippy
`--workspace --tests -D warnings` clean; `cargo fmt --check` clean; `protocol-schema --check` and
`gen-api-types --check` match; `bun run web:check` 0 errors (382 files); vitest 621 passed in 57
files; `bun run design:check` 27 states, 438 anchors; `gate.mjs --gallery` 545 checks, 0 failed;
`gate.mjs --app` 496 checks, 0 failed (Stone Cliffs: the model drawn 512×512 before extraction,
the script's reason, sRGB said); `check-docs` 0 dead references; `check-board` 0 stale
citations. Built with `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`,
`CARGO_INCREMENTAL=0` in a target directory of this branch's own (disk).

**Not done:**

- **An orbitable model, a prefab's hierarchy, a script's code** inside the archive — the
  prototype's richer panes. A model is a still; the others say why they have none.
- **A `.gltf` entry** is not drawn before extraction (its buffers are other files or data URIs);
  GLB is.
- **A sound entry's audio** and **sizes of entries no appraisal measured** (Screens F's other gaps)
  are unchanged.
- **The heavy-work slots are shared** with agents' archive pulls (two in all): a pack browser that
  asks for a picture and its dependencies at once while an agent pulls can be answered `busy`; the
  pane then says it could not draw it.
