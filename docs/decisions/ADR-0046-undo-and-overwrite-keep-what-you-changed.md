# ADR-0046 — Undo and Overwrite keep what you changed, and undo goes to the Recycle Bin

- **Status:** accepted 2026-12-01 (owner away; the recommended option), card **R20** —
  [plan](../superpowers/plans/2026-12-01-r20-undo-keeps-changes.md), from the
  [pre-release review](../reviews/2026-12-01-pre-release-review.md) S1
- **Amends:** [ADR-0036](ADR-0036-level-1-copies-into-the-project.md) point 3 ("an overwrite
  writes only over the copies `Engine::standing` admits") and point 4 (records "exactly as an ack
  is"); [ADR-0040](ADR-0040-level-1-carries-each-files-meta.md) point 5 ("batch undo removes
  `<file>.meta` with the file"); the [undo fence plan](../superpowers/plans/2026-11-30-v2-undo-fence.md)
  §1 (what undo does with a file that passes the originals fence: it deleted it)
- **Relates to:** [ADR-0027](ADR-0027-remove-and-delete.md) (Delete goes to the recycle bin; the
  same seam); [`DATA-MODEL.md`](../DATA-MODEL.md) §9, §9.1, §13 (M44);
  [`ENGINE-API.md`](../ENGINE-API.md) §2 (`undo_import`, `undo_export`), §5.4, §5.7;
  [`USER-GUIDE.md`](../USER-GUIDE.md) "Overwrite or Skip existing", "Undo an import"

## Context

An import or export record kept the path Lodestash wrote to and nothing about what it wrote.
So undo deleted whatever regular file was at that path now — with `std::fs::remove_file`, outside
the Recycle Bin — and its `.meta`; Overwrite renamed the new copy over whatever regular file was
there. A material the person tweaked in Unity (Unity rewrites a `.mat` on every edit, and the URP
upgrader rewrites materials too), a prefab they changed, or their own file later saved under a name
Lodestash once used, was lost for good. The user guide promised the opposite: Overwrite "only ever
replaces copies Lodestash itself put into the project", and "nothing is ever deleted permanently".

## Decision

1. **Record what was written** (M44). Every file Lodestash writes carries its length and the
   BLAKE3 of its bytes — the catalog's own content hash (DATA-MODEL §5) — on its record:
   `import_record.written_size`/`written_hash` for a Level 1 copy, `meta_size`/`meta_hash` for the
   `.meta` it carried, `export_record.written_size`/`written_hash` for an export copy. A Level 1
   copy is fingerprinted from the bytes as they pass into its temp file (no second read); an export
   copy is read back from where it landed. A plugin's ack (Level 2) is fingerprinted from what is at
   the acked path when the ack arrives — the plugin wrote it, so that is what undo and Overwrite
   later judge.
2. **Undo removes only what is unchanged, and to the Recycle Bin.** A recorded file is removed
   only when it is a regular file with its recorded length and hash. It goes to the recycle bin
   through Delete's seam (`crate::recycle`, the `trash` crate) — never `remove_file` — and its
   `.meta` after it. Anything else is **kept**, its `.meta` and its record with it, so the run
   stays listed and the dup-guard still sees the copy:
   - **changed** — other bytes, another length, a link or a folder: edited, or another file now at
     that name (`UndoneBatch.kept_changed`);
   - **written before M44** — no fingerprint (`kept_unverified`, below);
   - **no recycle bin** on that volume, as Delete refuses it (`kept_no_bin`).
   The originals fence (V2-S1, `kept`) is judged first and unchanged. The toast says each apart:
   *"N files from MyRPG removed to the Recycle Bin · M kept because they changed"*.
3. **The `.meta` follows its file's verdict.** It is removed (to the bin) when its file is, and
   kept when its file is. Its own fingerprint is recorded but does not decide: Unity rewrites a
   `.meta` whenever import settings change or it upgrades the format, so judging it would keep
   nearly every copy, and the file is what the person's work is in.
4. **Overwrite replaces only what is unchanged.** `Engine::standing` admits a copy as replaceable
   only when it also still matches its fingerprint; one that does not is in the project and left
   (`skipped_existing` at kick-off, as an unsafe copy always was), and the plugin is never told it
   may write over it. A Level 1 copy judges again **after** the new bytes are in their temp file,
   immediately before the rename, and a copy that changed in between is left and counted in the
   job's `left`.
5. **The replaced copy is renamed over, not sent to the bin first.** Recycling it first is a second
   move, so the name would stand empty between the two — long enough for Unity, refreshing, to
   delete the orphaned `.meta` and with it the GUID every reference in the person's scenes uses,
   which is the harm ADR-0040 exists to prevent; and the move to the bin is itself not atomic with
   the check. What is renamed over is proven to be Lodestash's own bytes, whose original is still in
   the library, so nothing of the person's is lost by it. The residual window is the microseconds
   between the last check and the rename. *(2026-12-02, R27: on Windows a rename over a copy another
   process holds open is refused; it is tried again for about a second, and the copy is judged
   before every attempt, so one saved during the wait is left.)*
6. **Records from before M44 are kept, never removed nor replaced.** Nothing can show that such a
   file is still Lodestash's copy, so undo keeps it — *"kept — written before this version, so
   Lodestash can't tell whether you changed it"* — and Overwrite leaves it. The person can delete
   it by hand. (Level 1 shipped one day before this; real records of that age are few.)

## Consequences

- Undo and Overwrite can no longer destroy a file the person changed, and an undo no longer
  removes anything outside the Recycle Bin.
- A run whose copy was changed can never be fully undone while the change stands: it stays listed
  with what is left, and undoing it again keeps the same files. That is the point; the person
  removes their own work by hand if they mean to.
- False positives are possible and safe: a `.mat` Unity merely re-serialised on import (a newer
  `serializedVersion`) counts as changed and is kept. The guide says how to remove it by hand.
- Undo now reads each copy once to hash it, and the OS bin is slower than an unlink (tens of
  milliseconds a file on Windows). Both run on the writer thread, as Delete does, so a very large
  undo holds other writes for that long. Accepted: undo is a rare, explicit act; Delete already
  pays the same.
- Export still overwrote a same-named file in the destination folder when it wrote (an older
  rule, `copy_files`' "name collisions overwrite"); this ADR covered undoing an export, not that
  write. **Done by card R22** ([plan](../superpowers/plans/2026-12-01-r22-export-no-overwrite.md)):
  an export now takes the next free name (`Rock 1.png`), as Level 1 does, writes atomically, and
  records the name it used — so it never writes over anything, and undo removes only its own copy.
  Since R22 an export copy's fingerprint is taken from the bytes as they go into its temp file, as
  a Level 1 copy's is (point 1's read-back is how R20 built it).
- Tested: `crates/lodestash-engine/src/written.rs`; `writer/mod.rs`
  `import_undo_removes_only_unchanged_copies_to_the_bin_and_keeps_the_rest`,
  `import_undo_keeps_a_copy_when_there_is_no_recycle_bin`,
  `export_undo_removes_only_unchanged_copies_to_the_bin_and_keeps_the_rest` and the existing undo
  tests, now against a folder bin; `ops/tests_level1.rs`
  `undo_of_a_level_1_batch_keeps_a_copy_changed_since` and `skip_and_overwrite_hold_to_what_is_there`;
  `ops/tests_import_conflict.rs` `overwrite_never_replaces_a_copy_changed_since_it_was_written`;
  `ops/tests_level1_guids.rs` `overwrite_keeps_the_existing_meta`; `ops/file_copy.rs`
  `an_atomic_write_never_replaces_a_file_that_is_there_unless_told`; `lodestash-core`
  `m44_adds_written_fingerprints_after_a_backup_and_keeps_every_row` and
  `a_current_catalog_without_m44s_columns_is_repaired_on_open`; `ConnectWizard.test.ts`; the app
  gate's import run (undone into the gate's folder bin). No test reaches the real Recycle Bin: a
  test's engine gets a folder bin (`EngineConfig::under`, `LODESTASH_CONFIG_DIR`), and the engine's
  own unit tests map the system bin to a refusing one.
