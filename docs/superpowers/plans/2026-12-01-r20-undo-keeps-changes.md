# R20 — import undo, export undo and Overwrite never destroy a file the person changed

> 2026-12-01 · board card **R20** (from `main` at `20a4251`), from the
> [pre-release review](../../reviews/2026-12-01-pre-release-review.md) S1. Decision:
> [ADR-0046](../../decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md). The owner was
> away and said to take the recommended option; each choice is recorded below (*Choices*).

**Governing docs:** DATA-MODEL §9, §9.1, §13 (M44); ENGINE-API §2 (`undo_import`, `undo_export`),
§5.4, §5.7; ADR-0027 (the recycle-bin seam), ADR-0036, ADR-0040; the
[undo fence plan](2026-11-30-v2-undo-fence.md); USER-GUIDE "Overwrite or Skip existing", "Undo an
import".

## Done means

- Every file Lodestash writes — a Level 1 copy, its carried `.meta`, an export copy — is recorded
  with its length and BLAKE3; an acked plugin import is fingerprinted where it landed.
- Undo (import and export) removes a file only while it still matches, and to the recycle bin,
  never `remove_file`; the `.meta` follows its file. A changed file, a record from before M44 and a
  volume with no bin are kept with their records and said apart in the answer and the toast.
- Overwrite replaces only a copy that still matches — at kick-off (`Engine::standing`, so the
  plugin is never offered it) and again just before the Level 1 rename (`left`).
- The originals fence, the link checks and the atomic writes are unchanged.
- No test touches the real Recycle Bin.

## As built

- **The fingerprint** — `lodestash_core::catalog::Fingerprint { size, blake3 }`, the catalog's
  own content hash (BLAKE3, hex; `lodestash_ingest::crawler::hash_file` gives the same digest).
  `crates/lodestash-engine/src/written.rs`: `judge` (length first, then the hash; a link or a
  folder is `Changed`; no record is `Unrecorded`), `of_regular_file`, `of_bytes`, and `Hashing`, a
  reader that fingerprints what passes through it.
- **M44** (`MIGRATION_44_WRITTEN_FINGERPRINTS`): `import_record.written_size`, `written_hash`,
  `meta_size`, `meta_hash`; `export_record.written_size`, `written_hash`. Columns only, backed up
  first by the existing lifecycle, all six in `EXPECTED_COLUMNS`. `SCHEMA_VERSION` 44. Readers:
  `import_batch_written`, `export_batch_written`, `project_import_written` (on `CatalogReader`
  too). `record_imports` writes and an upsert replaces them; `record_exports` takes them.
- **Writes.** Level 1 (`ops/file_copy.rs`): `write_atomically` fingerprints the bytes through
  `Hashing` as they go into the temp file and returns what it wrote; the carried `.meta`'s too.
  Ack (`ops/projects.rs` `as_landed`): what is at each acked path, through `project_file`'s fence.
  Export (`ops/export.rs` `copy_files`): read back from where it landed.
- **Undo** (`writer/mod.rs` `undo_import_batch`, `undo_export_batch`, `remove_if_unchanged`): the
  existing fences in their order, then `judge`, then the bin passed in the op
  (`Op::UndoImportBatch.bin`, `Op::UndoExportBatch.bin` — `Engine::recycle_bin()`, Delete's). The
  `.meta` goes to the same bin after its file. The three new counts ride in
  `WriteResult.report` (`UndoKept`) to `UndoneBatch.kept_changed`, `kept_unverified`,
  `kept_no_bin` (additive, `serde(default)`); schema and `generated.ts` regenerated.
- **Overwrite.** `Engine::standing` judges each copy that passed the other fences; `copy_run`
  reads the records' fingerprints again and `write_atomically(…, Some(fp))` judges once more after
  the temp file is synced, just before the rename — a changed copy is left (`Ok(None)` → `left`)
  and the temp file removed.
- **The words.** `web/src/features/projects/projects.ts` (`undoQuestion`, `undoneLine`,
  `keptPart`), Settings' undo toast and both confirmations: *"N files from MyRPG removed to the
  Recycle Bin · M kept because they changed"*; the confirmations say the files go to the Recycle
  Bin and that any changed since stay.

**The recycle-bin seam in tests.** The same as Delete's: a test's engine is laid out by
`EngineConfig::under` (or `LODESTASH_CONFIG_DIR`, the app gate) and gets `Recycle::Folder`; the
engine's own unit tests map `Recycle::System` to `NoBin`; writer unit tests pass a
`recycle::FolderBin` (and `NoBin`, and a `FailsOn` stand-in for a file in use) directly.

## Choices (the owner away: the recommended option, each recorded)

1. **BLAKE3 and the length**, not size-and-mtime: a changed file can keep both (a tool that
   restores the modification time, a coarse timestamp, a same-length edit), and the catalog
   already hashes with BLAKE3. Length first, so a file of another size is never read.
2. **A record from before M44 is kept, never removed nor replaced** — *"kept — written before this
   version, so Lodestash can't tell whether you changed it"*. Tradeoff: such a run can only be
   cleaned up by hand. Level 1 shipped the day before; few real records predate M44.
3. **An ack is fingerprinted at ack time**, rather than left unrecorded: otherwise a plugin import
   could never be undone or overwritten. What is at the path then is what the plugin wrote.
4. **The `.meta` follows its file** (the brief's rule); its fingerprint is recorded but not judged
   — Unity rewrites `.meta`s on settings changes and format upgrades, so judging it would keep
   almost every copy. Recorded so a later rule can use it.
5. **Overwrite renames over, it does not recycle first.** Not atomic: the bin move and the write are
   two operations with the name empty between them, and Unity deletes an orphaned `.meta` — the
   GUID — on refresh. What is replaced is proven Lodestash's own bytes. The check runs as late as
   it can (after the temp write), leaving microseconds.
6. **A changed copy keeps its record** (the brief's rule; V2-S1 choice 1's reasoning): it is still
   in the project, so the dup-guard sees it and the run stays listed.
7. **New counts as three fields, not folded into `kept`**: `kept` keeps its meaning (an original),
   and the toast says each reason apart. Carried through `WriteResult.report` so the writer's
   shared `WriteResult` is unchanged (R21 works in the same file).
8. **A failure to read a file to judge it is `failed`** (the record stays, the run stays listed),
   not `kept`: it should have been judged and could not be.
9. **An export copy is fingerprinted by reading it back**, not while copying: `fs::copy` stays the
   copy (it keeps the platform's fast path), and what undo judges is what is on disk.
   *(Superseded by R22: an export now writes through `write_atomically`, which fingerprints the
   bytes as they go in — [R22 plan](2026-12-01-r22-export-no-overwrite.md) choice 3.)*

## Not done

- **An export still writes over a same-named file in the destination** (`copy_files`' older
  "name collisions overwrite" rule, now noted in ADR-0046). That is a write, not an undo, and
  outside R20; it wants a card of its own (take the next free name, as Level 1 does). *Done by
  card R22 ([plan](2026-12-01-r22-export-no-overwrite.md)).*
- **A large undo holds the writer** while it hashes each copy and the OS bin moves it (tens of ms a
  file on Windows) — as Delete already does. Not measured on a large run.
- **A `.mat` Unity re-serialised on import alone** counts as changed and is kept (a safe false
  positive; the guide says to delete such a file by hand).
- **The real OS Recycle Bin path is not exercised by any test** — by design; `SystemBin` is
  Delete's, unchanged.

## Gates

(Windows, Rust 1.96.0 as pinned, `RUSTFLAGS=-D warnings`, a target directory of its own.)
`cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --all-features` clean;
`cargo test --workspace` 1,209 passed, 0 failed, 26 ignored (76 test binaries, doc-tests
included). `bun run web:check` clean (496 files; the generated types match the schema); vitest
909 passed (81 files) — one earlier run, made while a cargo build was loading the machine, failed
one file and passed on the next two runs. `node web/e2e/gate.mjs --app` 1,427 checks, 0 failed
(its import run is undone into the gate's folder bin). `node scripts/check-docs.mjs` 0 dead
references; `node scripts/check-board.mjs` 0 stale citations.
