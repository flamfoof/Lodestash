# v2 P8 — `bones` and `color_space`, measured end to end

> 2026-11-22 — written, then built, on `v2/p8-bones-colorspace` off `rewrite/v2` (2a46f38). Not
> pushed. The last two facets of the [P8 plan](2026-11-19-v2-p8-integrity.md)'s Task 6. *As built*
> at the end is the record.

**Goal:** a skinned model's bone count and a picture's colour space are measured during appraisal,
stored (M39), served in `AssetStats`, and drawn where the prototype draws them (the stat block's
**Rig** and **Color space** rows). Done when each is measured from a real small file in tests, a
catalog at M38 migrates and catches up without a blocking pass, the app gate checks both on the
fixture catalog, and the docs say so.

## What the docs intend

- **The rows** (UI-SPEC §13.4; the prototype's stat blocks): a model's Format / Tris / Materials /
  **Rig** / Size — Beaver_LowPoly's Rig reads "none"; a picture's Format / Resolution / Channels /
  **Color space** / Size — "sRGB", or "linear" for `cliff_rock_normal`. A metric that is not known
  has no row.
- **The wire** (ENGINE-API §3): `stats.bones` beside `materials`; `color_space` on a picture.
- **The facet rules** (DATA-MODEL §14): read where the file is already open, nullable, NULL is
  unknown and never zero, read-only on the source, a new facet re-measured lazily by the idle lane
  (M35's pattern), never by pulling a payload out of its archive.
- **The earlier finding** (P8 plan; P7 API gaps plan): bone counts need the mesh parse and its
  cache to carry a skeleton count; a texture's colour space is Unity's import setting
  (`sRGBTexture` in the `.meta`), not something the pixels say.

## Decisions

- **Bones are the ones a skin binds.** An FBX skin's clusters each bind one bone node; a glTF
  skin lists its joints. The count is the distinct nodes across the model's skins — what a
  `SkinnedMeshRenderer` carries, the figure a bone budget is about. A skeleton node that binds no
  vertex is not counted; `0` means not skinned.
- **glTF is read too, not FBX alone.** `three-d-asset` surfaces no skin, but the parse already
  holds the file's bytes (`RawAssets::get`): `skins[*].joints` is read off the `.gltf` JSON or the
  `.glb`'s JSON chunk with `serde_json` (already a dependency) — no second read of the file, no new
  crate. The GLB header is bounds-checked; a chunk length past the file is not followed.
- **Kept beside the geometry.** `load_cached`'s parse writes `<key>.bones` beside `<key>.msh` and
  `<key>.mats` (`mesh::model_counts`, one function for both counts). A cache from before costs one
  parse, once, and then keeps both. The dead-cache sweep leaves both files alone.
- **The colour space is the `.meta`'s, or unknown.** Never the pixels: a PNG's `sRGB`/`iCCP` says
  how it was authored, not how Unity samples it, and one file can be imported linear as a mask and
  sRGB as an albedo. `metrics::meta_color_space` scans the importer's block line by line (no YAML
  parse of a possibly cut file): `TextureImporter` or `IHVImageFormatImporter`; `textureType: 1`
  (a normal map) is linear — Unity offers no switch for it; otherwise `sRGBTexture` 1 / 0; a
  `.meta` from before Unity 5.5 has `linearTexture` alone (1 linear, 0 sRGB). At most the first
  64 KiB is read (`META_READ_MAX`, the bound the package reader puts on an `asset.meta`); the
  import settings come before a sprite sheet's list, which is what grows a texture's `.meta`.
- **Wire codes, worded by the web.** `color_space` is `srgb` | `linear` (a `CHECK` on the column);
  the stat block writes "sRGB" / "linear". The block also words an 8-bit `pixel_format` as the
  prototype does (`rgb8` → RGB) — the fixture now sends real codes, so the M35 row had to be read
  the same way.
- **Re-measure: the idle lane, per version, per media type.** `METRICS_VERSION` 2.
  `REMEASURE_MEDIA` says which media types each version measures something new for: `1` (M35)
  models, sounds, pictures; `2` (M39) models and pictures. An asset is listed only when it is
  behind a version that applies to it — a sound measured for M35 is not read again. Incremental
  and resumable: batches of 32 in the idle lane's slice, the deadline tested before every file, the
  stamped version is the bookmark across restarts.

**Trade-off accepted:** a picture's colour space is read when the picture is measured — a `.meta`
edited on its own (sRGB switched in Unity) is not noticed until the picture's bytes change. A
second watch on sidecars would fix it, at the cost of a queue keyed on a file that is not an asset.

## Cost of the catch-up (an existing catalog)

Opening an M38 catalog adds two columns (milliseconds; backed up first by `VACUUM INTO`, as every
step since M32). Then, in the idle lane only:

- **A model** behind costs one parse — the same `ufbx` / `three-d-asset` parse the scan paid
  (milliseconds for a prop, seconds for a dense character FBX) — because no `<key>.bones` exists
  yet. It also writes `<key>.msh` back where the preview proxy had removed it; the next dead-cache
  sweep removes it again.
- **A picture** behind costs its header read (dimensions, pixel format; a DDS or PSD decodes) and
  at most 64 KiB of its `.meta`.
- **A sound** costs nothing.
- **An in-pack asset** is not listed (review B3: no payload pulled out of an archive to fill a
  stat); it is measured when its pack is extracted.

## Tasks

- [x] Ingest: `ModelCounts { materials, bones }` from both loaders; `model_counts` kept as
  `.mats` + `.bones`; `ColorSpace`, `color_space`, `meta_color_space`, `META_READ_MAX`
- [x] Core: M39 (`bone_count`, `color_space` with its `CHECK`), `AssetFacts.bone_count` /
  `color_space`, `set_measured`, the summary read, `METRICS_VERSION` 2, `REMEASURE_MEDIA`
- [x] Protocol: `AssetStats.bones` / `color_space` (absent or a value, like M35's four);
  `protocol.schema.json` and `generated.ts` regenerated
- [x] Web: the gap type removed from `model.ts` (every stat-block row is on the wire);
  `colorSpaceLabel`, `channelsLabel`; the web fixture on wire codes
- [x] Fixture catalog: the prototype's Materials, Rig, Sample rate, Channels and Color space on the
  19 (`prototype_facts`) — Beaver_LowPoly's bones `0`, the others' unknown, as the prototype draws
- [x] App gate: a behaviour reads the stat block back (Rig: none, Color space: linear / sRGB, no Rig
  row where bones are unknown); the three `quicklook.chip.lead` `y` exemptions and the `stats`
  reason gone from REAL_DATA
- [x] Docs: DATA-MODEL §2, §13 (M39), §14; ENGINE-API §3; INGESTION §3; DEVIATIONS; P8 plan, P7
  API gaps plan, read-model plan (its name key is now "a migration after M39"); KANBAN; HANDOFF

## As built (2026-11-22)

**Tests** (real small files, temp directories only):

- `lodestash-ingest` `metrics::tests::a_skinned_model_says_its_bones` — an ASCII FBX 7.4 skin of
  two clusters over a three-bone skeleton is `2` (the unbound bone is not counted), kept as
  `.bones`, read back from it, and re-derived once when only `.mats` exists; an OBJ is `0`; a
  picture has none.
- `metrics::tests::a_pictures_color_space_is_its_meta_import_setting` — no `.meta` unknown;
  `sRGBTexture` 0 / 1; a normal map linear whatever the switch; `linearTexture` alone;
  `IHVImageFormatImporter`; another importer and no setting unknown; a setting past 64 KiB not
  read; the `.meta`'s bytes unchanged.
- `mesh::gltf_tests::a_gltf_counts_its_skins_joints` — two skins sharing a joint are three bones
  in a `.gltf` and a `.glb`; no skin `0`; a lying GLB chunk length and bad JSON are `0`.
- `lodestash-core` `tests_lifecycle::m39_adds_bones_and_color_space_and_queues_only_what_they_apply_to`
  — M38 → M39 backed up, every row and value kept, the two unknown, nothing re-queued for metrics,
  the re-measure queue holds the model and the picture and not the sound or the font, and the
  `CHECK` refuses `sRGB`.
- `lodestash-engine` `tests_facets` — a new file is measured for both at once (a `.meta` beside the
  picture says linear); `an_asset_measured_for_m35_is_remeasured_for_bones_and_color_space_but_a_sound_is_not`
  — a kick does not, an idle turn does, the sound stays at version 1, the `.meta` is untouched.
- `lodestash-api` `bones_and_color_space_are_in_an_assets_stats` — `asset_detail` and
  `query_assets` carry them; before measuring, both are absent (not `null`).
- `fixture-catalog` — the 19's stat-block facets served as the prototype draws them, and the idle
  lane does not re-measure them from the placeholder files.
- Web: `present.test.ts` — the labels, and Rig `none` / `N bones` / no row.
- The read model's recorded answers (`tests/golden/read_model/`): the fixture's 102 answers that
  carry an asset's stats were re-recorded — every one of them now holds a facet the fixture did
  not have, and the other 44 did not move. The synthetic catalogs stamped `metrics_version = 1`
  by hand to mean "nothing left to measure"; a version bump put their pictures and models back
  in the re-measure queue (a failure recorded on an unreachable file moved 43–65 answers each).
  They now stamp `METRICS_VERSION`, and their answers are as recorded.

**Gates (2026-11-22):** `cargo test --workspace` 879 passed, 0 failed, 23 ignored (873 before:
six new tests); clippy `--workspace --tests -D warnings` clean; `cargo fmt --check` clean; the
schema export and `generated.ts` `--check` match; `bun run web:check` 0 errors; vitest 618 passed;
`bun run design:check` 27 states, 432 anchors; `gate.mjs --gallery` 539 checks, 0 failed;
`gate.mjs --app` 490 checks, 0 failed (48 anchors differ on real data with a reason, three fewer
exemptions than before); `check-docs` 0 dead references; `check-board` 0 stale citations.

**Disk:** this machine's G: and C: ran out of space during a full debug build (13 GB before it
failed to link). The suite was run with `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_INCREMENTAL=0` (4.5 GB) — the same code, without debug
info.

**Not done:**

- **An extracted or in-pack picture's colour space** is unknown: its `.meta` is the archive's
  `asset.meta`, which the manifest reads (`unitypackage::parse_meta`, 64 KiB bound) but does not
  keep. Carrying it would be a `package_entry` column filled when a pack is read, and a back-fill
  for packs already read — each a re-read of the archive, the cost review B3 was about. Most of an
  Asset Store library is in packs, so on such a library most pictures show no Color space row.
  *Built since* by [pack previews](2026-11-23-v2-p7-pack-previews.md) (M40): that column, filled
  when a pack is read, caught up once per older pack in the idle lane.
- **A filter or sort on either facet**: none is specified (UI-SPEC's ⚑ popover has TRIANGLES and
  FILE SIZE; the query parser's §6 grammar lists `bones` but the parser is not wired to
  `query_assets`). The columns are typed so one can be added in SQL.
- **A `.meta` edited alone** is not re-read until its picture changes (the trade-off above).
