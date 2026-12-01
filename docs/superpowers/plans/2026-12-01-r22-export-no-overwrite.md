# R22 — Export to folder never replaces a file already there

> 2026-12-01 · board card **R22** (from `main` at `9dce628`), from the
> [R20 plan](2026-12-01-r20-undo-keeps-changes.md)'s *Not done* and
> [ADR-0046](../../decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md)'s consequences.
> The owner was away and said to take the recommended option; each choice is recorded below
> (*Choices*).

**Governing docs:** ENGINE-API §2 (`export_asset`, `undo_export`), §4 (the export sandbox), §5.7
(Level 1's naming rule); DATA-MODEL §9.1 (`export_record`); UI-SPEC §16.2 (Export to folder);
ADR-0036 (a new file never replaces anything), ADR-0046 (record what was written; undo removes only
an unchanged copy, to the recycle bin); USER-GUIDE "Stage, then import", "Undo an import".

## Done means

- An export never writes over anything in the destination folder — a file of the person's, a
  folder, a link (a hard link to a file elsewhere included), or another pick of the same run.
- A taken name gives the copy the next free one, by Level 1's own rule and code (`free_name`).
- Each copy is written atomically: a temp file, then a link that refuses an existing name.
- The history records the name actually used and what was written there, so export undo removes
  exactly that file (to the recycle bin, while unchanged — ADR-0046 as is).
- The export result says how many were renamed (`ExportResult.renamed`), and so does the toast.
- An agent's export, once approved, follows the same rule.

## As built

- **Naming** (`crates/lodestash-engine/src/ops/export.rs` `copy_files`): each pick's name
  (`file_name_for`) goes through `file_copy::safe_name`, then `file_copy::free_name` against the
  destination folder and a per-run `taken` set — `Rock.png`, `Rock 1.png`, `Rock 2.png`, …: free
  of any file, folder or link of that name, of a `.meta` of that name, and of this run's names,
  compared without case; up to `Rock 999.png`. `safe_name`, `free_name` and `write_atomically`
  became `pub(super)`; there is one implementation.
- **The write** (`write_free`): `file_copy::write_atomically(&mut source, dest/name, None)` — a
  `create_new` dot-named temp file beside the target, written through `written::Hashing` and
  synced, then `fs::hard_link` to the name (which refuses an existing one; a rename after a last
  look where hard links are unsupported), the temp file removed. A name taken between the look and
  the link answers `AlreadyExists`; the next free name is tried (`free_name` remembers each name it
  gave, so the loop ends).
- **The record**: `copy_files` answers `Copied { files: [ExportedFile { pick, name, renamed,
  written }], error }`. `copy_export` records `Op::RecordExports` with each file's **written** name
  and its fingerprint, owner by pick index (it was a name→asset map, which two picks of one name
  would have collided in). Recorded **before** a failure is reported.
- **The answer**: `ExportReport.renamed` → the job's result → `ExportResult.renamed` (additive,
  `serde(default)`); `protocol.schema.json` and `web/src/api/generated.ts` regenerated. The toast
  (`web/src/features/jobs/jobs.ts` `exportLine`): *"Exported 4 files to D:/Out · 1 saved under a
  new name — its name was taken"*; plural *"· 3 saved under new names — their names were taken"*.
- **The agent plane**: `run_export` (the approved gated job) and `export_now` (the desktop's) share
  `copy_export`, so both follow the rule; tested on the gated path.
- **Undo**: unchanged (`writer/mod.rs` `undo_export_batch`) — it already removes the recorded name
  under the recorded folder, judged against the recorded fingerprint, to the bin.

**Tests** (`crates/lodestash-engine/src/ops/tests_export_names.rs`, temp dirs, an engine laid out by
`EngineConfig::under`, so its recycle bin is a folder):
`a_taken_name_gets_the_next_free_one_and_the_file_there_keeps_its_bytes`,
`two_picks_with_one_name_in_one_run_get_distinct_names` (and undo bins both),
`undo_removes_only_what_the_export_wrote_to_the_bin` (the person's `Rock.png` stays; the bin holds
`Moss.png` and `Rock 1.png`), `a_link_at_the_destination_name_is_never_written_through` (a hard link
to a file elsewhere, a junction, and a file symlink where the system lets a test make one),
`an_agents_export_takes_the_next_free_name_too`. Web: `JobsTray.test.ts` (the toast's line).

## Choices (the owner away: the recommended option, each recorded)

1. **Level 1's naming rule unchanged**, `.meta` names included: outside a Unity project a free
   `Rock.png.meta` costs nothing, and an export into a project's `Assets/` must not pair a copy with
   someone's orphaned `.meta`. One rule, one implementation, as the card asked.
2. **Names pass through `safe_name` first.** The export joined the asset's name to the folder as
   it was; a name with a separator or a character Windows refuses now becomes `_` (`safe_name`, as
   Level 1). Only a collision counts as `renamed`, not this cleaning.
3. **`write_atomically` replaces `fs::copy`**, and the fingerprint is of the bytes as written
   rather than read back (R20 choice 9, superseded). `fs::copy` writes through whatever is at the
   name — a hard link included, changing a file elsewhere — and cannot refuse an existing name.
   Tradeoff: the platform's copy fast path is gone, and an exported copy no longer keeps its
   source's modification time (Windows' `CopyFileEx` kept it); it carries the time of the export.
4. **A name taken mid-write is retried with the next free name**, not a failure: Level 1 stops a
   run there, but an export has no project state to protect and the person asked for the copy.
5. **What was written before a failure is recorded**, then the failure reported: before, a failed
   write dropped the history of the files already written, which undo then could not reach.
6. **`renamed` is information, not a skip**: nothing was lost or left, so the toast stays green;
   it follows the count, before any skips.
7. **No ADR of its own**: this applies ADR-0036's naming rule and ADR-0046's record to the export;
   ADR-0046's consequence that named this gap now points here.

## Not done

- **The modification time** of an exported copy is the export's, not the source's (choice 3).
- **The file-symlink half of the link test** runs only where the system lets a test make a file
  symlink (Windows needs Developer Mode or the privilege; this machine has neither, so it ran the
  hard-link and junction halves).
- **The app gate** has no export that reaches the copy: its export case is refused at the folder
  dialog (no window). The rule is held by the Rust tests above.

## Gates

(Windows, Rust 1.96.0 as pinned, `RUSTFLAGS=-D warnings`, a target directory of its own; on the
tree with `main` at `4d10861` — R21 — merged in.) `cargo fmt --all --check` clean;
`cargo clippy --workspace --all-targets --all-features` clean; `cargo test --workspace` 1,218
passed, 0 failed, 26 ignored (76 test binaries, doc-tests included). `bun run web:check` clean (496
files; the generated types match the schema); vitest 910 passed (81 files).
`node web/e2e/gate.mjs --app` 1,428 checks, 0 failed. `node scripts/check-docs.mjs` 0 dead
references; `node scripts/check-board.mjs` 0 stale citations.
