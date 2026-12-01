# ADR-0040 — Level 1 carries each file's own `.meta`, so its GUID survives the copy

- **Status:** accepted 2026-11-30 (owner away; the recommended option), card **R2** —
  [plan](../superpowers/plans/2026-11-30-r2-level1-guids.md). **Point 5 is amended by
  [ADR-0046](ADR-0046-undo-and-overwrite-keep-what-you-changed.md)** (card R20): the `.meta` follows its file's verdict — to the
  recycle bin with an unchanged copy, kept with a changed one — and its fingerprint is recorded.
- **Supersedes:** [ADR-0036](ADR-0036-level-1-copies-into-the-project.md) point 4's "**No
  `.meta` is written**" and its consequence "Materials keep their texture references only by
  name"; [`ENGINE-API.md`](../ENGINE-API.md) §5.5's "GUIDs are reassigned per import" for files
  copied together at Level 1
- **Relates to:** [ADR-0039](ADR-0039-release-1-0-scope.md) point 6 (1.0 ships Level 1, which
  must keep a copied prefab's and material's references);
  [release-readiness review](../reviews/2026-11-30-release-readiness.md) M6, S5;
  [`ENGINE-API.md`](../ENGINE-API.md) §5.7; [`MCP-AND-ENGINES.md`](../MCP-AND-ENGINES.md) §3; the
  non-destructive invariant ([ADR-0027](ADR-0027-remove-and-delete.md))

## Context

A Unity prefab, material or animator names the files it uses by **GUID**, and a file's GUID lives
in its `.meta`. ADR-0036's Level 1 copy wrote no `.meta`, so Unity minted a fresh GUID for every
copied file and every reference inside what was copied broke: pink materials, prefabs with missing
meshes — the headline job failing on ordinary Asset Store content, the biggest day-one trust risk
of 1.0 (review M6). ADR-0036 left it out for one reason: a carried GUID can collide with one the
project already has, and two files with one GUID make Unity reassign one of them — possibly the
person's own.

## Decision

1. **A new file brings its own `.meta`**, byte for byte: the one beside its source on disk (a
   library that is a Unity project's folder), else the `asset.meta` its `.unitypackage` entry
   carries — read for extracted pack members too, since the workspace keeps payloads only. A
   pack's meta must name the entry's own GUID, and is read whole up to 4 MiB.
2. **Only when the GUID is free.** "Already in the project" is one scan per import run of the
   `guid:` line of every `.meta` under the project's `Assets/`, `Packages/` and
   `Library/PackageCache/` — what Unity resolves references against — skipping what Unity skips
   (dot-names, `~` folders) and never following a link; bounded at 1,000,000 files. A GUID already
   carried earlier in the same run counts as present too.
3. **The collision rule.** A GUID present for a different file: the `.meta` is not written, Unity
   mints a fresh GUID for the copy, and the run counts it (`guids_reassigned`). A GUID present for
   *the same asset* is the dup-guard's: that asset is already in the project and follows
   Skip / Overwrite (ENGINE-API §5.4) before any copy is made. A scan that did not finish (the
   bound, or Stop) carries no `.meta` at all — a GUID cannot be shown free.
4. **The fence is unchanged.** The `.meta` goes into the fenced folder, at the name `free_name`
   already proved free (no file, link or `.meta` there), through the same temp-file-then-link write
   that refuses an existing name; it is written right after its file, as one unit of the run.
   Nothing is written inside a library root or the Asset Store cache, and the libraries are only
   read.
5. **Recorded and undone with its file.** The carried GUID is the record's `unity_guid` — so the
   dup-guard has GUIDs at Level 1 too — and batch undo removes `<file>.meta` with the file. An
   overwrite writes no `.meta`: the copy keeps the one it has (Unity's, with the person's import
   settings), and its record takes that `.meta`'s GUID.
6. **The run says what it could not keep.** The job's result adds `guids_kept`,
   `guids_reassigned` and `outside` — the distinct GUIDs the copied files reference (a material's
   textures, a prefab's meshes and scripts, a model's material remaps) that nothing in the project
   answers to once the copy is in. The tray's toast names `left`, and the sum of the last two as
   references that could not be kept.

## Consequences

- A prefab, its mesh, its material and the material's texture copied together still point at each
  other in Unity; so does a pick whose dependencies the project already has.
- A Level 1 import now reads every `.meta` of the project once: a few seconds on a large project
  with its package cache, skipped when nothing in the run could carry or name a GUID.
- An extracted pack member's `.meta` costs a forward read of its archive up to that entry — the
  price of any read of a `.unitypackage` (INGESTION §2) — once per pack per run, stopped by Stop.
- A pack entry with no `asset.meta`, or one over 4 MiB, is copied as before: Unity mints its GUID,
  and a copied file that references it counts it in `outside`.
- Tested: `crates/lodestash-engine/src/ops/tests_level1_guids.rs`, `unity_meta.rs` and
  `file_copy.rs` unit tests, `lodestash-ingest` `entry_metas_are_read_whole_up_to_the_carry_cap`,
  `staging.test.ts`, and the app gate's import run (the fixture's lone sound brings its pack's
  `asset.meta`, undone with it).
