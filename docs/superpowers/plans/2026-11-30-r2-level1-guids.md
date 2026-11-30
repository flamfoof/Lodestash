# R2 — a Level 1 import keeps the references inside what it copies

> 2026-11-30 · board card **R2** (Release lane, from `main` at `13f8aef`). The
> [release-readiness review](../../reviews/2026-11-30-release-readiness.md)'s Batch 2: **M6** (the
> copy carries each file's `.meta`), **S5** (the toast says what the copy could not do), **M7** (the
> docs say 1.0 ships Level 1 and the plugin is 1.1, [ADR-0039](../../decisions/ADR-0039-release-1-0-scope.md)).
> M6 supersedes [ADR-0036](../../decisions/ADR-0036-level-1-copies-into-the-project.md) point 4,
> so it has an ADR: [ADR-0040](../../decisions/ADR-0040-level-1-carries-each-files-meta.md). The
> owner was away and said to take the recommended option: each choice is recorded below.

## §1 The `.meta` travels with its file (M6)

**Governing docs:** ENGINE-API §5.5, §5.7; DATA-MODEL §9 (`import_record.unity_guid`); UI-SPEC
§16.3; the non-destructive invariant. The rule, the collision handling and the fence are ADR-0040's
Decision — not restated here.

As built:

- `crates/lodestash-engine/src/ops/unity_meta.rs` — `own_guid` (the top-level `guid:` line),
  `scan_project` (the project's GUIDs, once per run), `Engine::own_metas` (each pick's `.meta`:
  beside its source, else its pack's `asset.meta`), `unanswered` (the references count).
- `crates/lodestash-engine/src/ops/file_copy.rs` — `copy_run` reads the metas and scans the
  project before the first write; each new file is followed by its `.meta` when its GUID is free;
  `write_atomically` now writes from any reader (a file or a `.meta`'s bytes); the result adds
  `guids_kept`, `guids_reassigned`, `outside`; `AckAsset.unity_guid` is the carried GUID (or an
  overwritten copy's existing one).
- `lodestash-ingest` `read_entry_metas` — `read_entry_texts`' one verified forward pass, with the
  meta read whole up to `META_CARRY_CAP` (4 MiB) and a stop callback.
- `lodestash-core` `Catalog::pack_entry_locator` — a pack member's entry whether extracted or not
  (the file's own locator, else the pack's entry under the asset's GUID).

## §2 The toast is honest (S5)

**Governing docs:** UI-SPEC §16.2; DEVIATIONS.

`web/src/features/staging/staging.ts` `importedLine` takes `ImportMisses` (`unreachable`, `left`,
`unkept` = `guids_reassigned + outside`) and says each apart after the drawing's head; any of them
makes the toast a warning (`LibraryApp.svelte`). The run's toast is not drawn, so the change is a
DEVIATIONS text row (`staging+running`), not a redraw. No DTO changed: the import job's result is
untyped JSON in `JobStatus.result` (ENGINE-API §5.7 documents its fields), so the schema and
`generated.ts` are unchanged.

## §3 The docs say it (M7)

ROADMAP P5's exit criteria and the v1 definition of done, MILESTONES M5 and its note: 1.0 ships
Level 1 with GUIDs kept; the plugin is 1.1 (ADR-0039). ENGINE-API §5.5 and §5.7,
MCP-AND-ENGINES §3, UI-SPEC §16.2–§16.3 and DATA-MODEL §9 carry the `.meta` behaviour; ADR-0036
and the Level 1 plan point at ADR-0040.

## Choices (the owner away: the recommended option, each recorded)

1. **"Already in the project" is a scan, not the catalog.** Lodestash's records know only what it
   imported; the person's own files and Unity's packages carry GUIDs too. One scan per run of
   `Assets/`, `Packages/` and `Library/PackageCache/` — the folders Unity resolves references
   against — reading 1 KiB of each `.meta`. Tradeoff: a large project costs seconds per import;
   skipped when no pick could carry or name a GUID.
2. **A scan that does not finish carries nothing** (bound 1,000,000 files, or Stop): a GUID that
   cannot be shown free is not written. Fail closed — the cost is Unity minting GUIDs, as before.
3. **The `.meta` is written after its file**, not before: a `.meta` without its asset is deleted by
   Unity on refresh, and the file alone is what ADR-0036 already wrote. If something put a `.meta`
   there in between, the hard-link write refuses it and the file counts as reassigned.
4. **A pack meta is read for extracted members too.** The workspace keeps payloads only, so the
   archive is the one place an extracted member's `.meta` exists. Tradeoff: one forward read of the
   archive up to the last pick, per pack per run.
5. **The pack meta must name its entry's GUID** (the folder name). One that names another is not
   carried.
6. **4 MiB cap on a carried meta** (the walk's 64 KiB would drop a sprite sheet's slicing).
7. **No meta is synthesised.** A pack entry with no `asset.meta`, or a raw file with no sidecar, is
   copied alone — Unity's own behaviour — and any copied file that references it counts it in
   `outside`.
8. **`outside` reads the copied bytes**, not the catalog's edges: the catalog records a material's
   textures and a prefab's renderer bindings only, while a prefab's scripts and meshes, a model's
   remaps and a shader reference are what break in Unity. Bounded as a pack walk (4 MiB a file,
   64 MiB in all); Unity's built-in GUIDs are not counted, nor a file's GUID in its own `.meta`.
9. **The toast sums the two reference counts** into one phrase ("N references could not be kept —
   re-point in Unity"); the result keeps them apart for an agent.
10. **The import result stays untyped.** Typing it would make `import_to_project` (a Gated, not a
    Job, operation) the first non-Job op with a typed result, against the catalog test
    `only_a_job_says_a_typed_result`; documenting the fields in ENGINE-API §5.7 was the smaller
    change.
11. **The fixture's lone sound carries an `asset.meta`** — only it: a sound's meta is read by
    nothing else, so no measured gallery or app state changes — and the app gate checks it lands,
    and leaves with undo.
12. **The KANBAN UPM card is untouched**, though the review's M7 names it: this card was told to
    touch no other card. ROADMAP and MILESTONES say "1.1"; the card's own text can follow.

## Not done

- **The plugin (Level 2) keeps its own GUID path**: an ack reports the GUIDs Unity gave; nothing
  here changes it.
- **An overwrite keeps the project's `.meta`**, so a copy whose pack has a *different* GUID than the
  one the project holds keeps the project's — by design (the person's import settings), noted.
- **A Stop during a pack meta read** stops between archive chunks; the scan stops between folders.
  Neither is bounded by a deadline beyond that.

## Gates

(Windows, Rust 1.96.0 as pinned, `RUSTFLAGS=-D warnings`, a target directory of its own.)
`cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --all-features` clean;
`cargo test --workspace` 1108 passed, 0 failed, 25 ignored (67 test binaries) — including
`tests_level1_guids.rs` (7), `unity_meta.rs` (3), the ingest carry-cap test, and
`tests_pack_import.rs` `add_to_project_without_a_plugin_copies_the_extracted_closure`, which now
expects the model's archived `asset.meta` beside its copy (`guids_kept: 1`). `bun run web:check`
clean (479 files; the generated types match the schema). vitest 862 passed (76 files; one earlier
run of the suite failed once and was not reproduced in three runs since — not traced).
`node web/e2e/gate.mjs --app` — 1336 checks, 0 failed (`staging+running` 8/8; the Level 1 import
run copied Rock_Mossy_03.fbx, ambience_cave_loop.ogg and cliff_rock_normal.png into MyRPG with the
sound's own `.meta` — its pack's `AudioImporter` text, `guids_kept: 1`, nothing reassigned or
outside — *✓ 3 files → MyRPG / Assets/Imported/*, and undo removed the files and the `.meta`).
`check-docs` 0 dead references; `check-board` 0 stale citations.
