# v2 tray conflict — the staging tray's conflict and running states, end to end

> 2026-11-30 · board card **V2-T1** (from `main` at `48950d2`). UI-SPEC §16.2 ended *"Not built:
> the conflict and running states (they belong to the import run and need §5.4's dup-guard
> answer)."* The engine's dup-guard was all-or-nothing — an import started for the assets not in
> the project, or answered `ImportSkipped` when every one was — with no way to ask which were
> there and no Overwrite / Skip existing. This plan gives the import that answer and the choice,
> on both planes, and builds the tray's two states to the prototype's drawing. The owner was away
> and said to take the recommended option on any question: each choice is recorded below
> (*Choices*).

## §1 The engine: which assets are in the project, and the person's choice

**Governing docs:** ENGINE-API §5.2–§5.4 and §6; DATA-MODEL §9; the non-destructive invariant
(CLAUDE.md).

- **`existing`** on `import_to_project` (`ImportRequest`) and `import_staged` (new input
  `ImportStagedArgs`, was `NoInput`): `ExistingChoice` = `skip` (default) · `overwrite` · `ask`.
  Left off the wire when `skip`, so a body from before it round-trips unchanged
  (`tests/dto_wire.rs`).
- **The answer** (`ImportAnswer`, untagged): `Started` gains `skipped_existing` and `overwriting`
  (omitted when empty); a new `Conflict` — `{job_id: null, existing, new}` — answers `ask` when
  any asset is there and starts nothing; `Skipped` (`imported_existing`) is the nothing-to-do it
  was. One builder (`ImportKickoff::to_json`) for both planes.
- **"Still resolves"** (`Engine::standing`, `crates/lodestash-engine/src/ops/projects.rs`): a
  record counts only while its copy is on disk. A copy deleted from the project is imported again
  as new, and its record taken over on ack. A project folder that does not resolve shows nothing
  gone: every record counts as present and none as replaceable.
- **Overwrite's fence — non-destructive.** A copy is replaceable only when it is the file an
  earlier import's ack recorded (`import_record.dest_path`), resolving through its real parent to a
  regular file inside the project (`writer::project_file`, the fence batch undo already deletes
  through), and not inside any library source root or the Asset Store cache
  (`inside_any`, roots canonicalised where they resolve, compared by spelling where they do not).
  Unreadable roots make nothing replaceable. Whatever is not replaceable is skipped and said in
  `skipped_existing`. The queue names the files the plugin may write over (`replace`, §5.3); the
  engine writes no file into a project itself — the plugin does — so the fence is what the engine
  promises and hands on. *(Superseded by V2-B1,
  [ADR-0036](../../decisions/ADR-0036-level-1-copies-into-the-project.md): with no plugin polling,
  the engine copies the import in itself and writes over exactly these files.)*
- **The closure** follows the same choice at enqueue (`enqueue_import`): a linked file already in
  the project is dropped by `skip`, replaced (where safe) by `overwrite`. Before, every closure
  member was re-sent to the plugin and only its duplicate record was caught.
- **Ack** (`ack_import` → `Op::RecordImports { replace, unstage }` →
  `Catalog::record_imports_replacing`): a replaced or gone copy's record takes the new path, GUID,
  time and batch (an upsert; still one row per `(asset_id, project_id)`), so undoing the earlier
  batch no longer touches it. Only assets the ack reports take over a record.
- **The tray clears on completion** (UI-SPEC §16.2): an `import_staged` run takes out of the
  project's tray, in the same write as the records, the picks the ack reported and the ones that
  were already there; a pick not reported stays staged.
- **Stop** (`cancel_job`, `Engine::drop_queued_import`): an import the editor has not polled
  leaves the queue and ends `cancelled`. Before, Stop on an import never ended it (no worker
  watches the flag).

**Tests** (temp dirs and fixture projects only): `ops/tests_import_conflict.rs` — a partial
conflict asked (`existing`/`new`, nothing queued, no job), skip (the rest queued, the existing copy
untouched, the gone copy's record moved to the new batch), all-conflict asked then skipped
(nothing to do), overwrite (only Lodestash's copy offered and replaced; a recorded file inside a
library root left alone and named), overwrite with nothing safe (nothing to do), a project folder
that is gone (every record present, none replaced), `import_staged` with the choice and the tray
clearing only what landed, a stopped import not handed out, the wire default. Parity:
`lodestash-mcp/tests/e2e.rs` `the_import_choice_answers_the_same_on_both_planes` — the same
conflict body through the MCP tool and a raw REST body, for both operations, and the same skip.

## §2 The web: the tray asks, then follows the run

**Governing docs:** UI-SPEC §16.2; the prototype's tray (`exportConflict`, `exportRunning`).

- **Drawn already.** The prototype draws both states (the amber panel and the log, reached by
  **Export to →** on a tray holding picks that are in the project); no contract state measured
  them. New states `staging+conflict` and `staging+running` (`scripts/design/states.mjs`): the
  running one stops the page's clock and steps it until the log's third line, a fixed moment
  before the drawing's *done* line and its clearing. Anchors (`anchors.mjs`): the tray, its head,
  tiles, lines and field, then the panel, its sentence and the three answers; the log and its
  first line — 11 and 8. Contract re-extracted: 109 states, 1198 anchors (was 107, 1179). The
  prototype is unchanged (no PROVENANCE row). Screenshots: `docs/design/screenshots/2026-11-30/`.
- **Built.** Two primitives: `ChoicePanel` (the amber question with a row of answers: warning,
  neutral, dismiss) and `RunLog` (mono lines, a polite live region; `--run-log-min-h` 48 px, the
  drawing's). `StagingTray` takes `run` (`TrayRun`: conflict counts, or log lines) and reports
  `onchoose`; the actions and caption give way to either; focus goes to **Skip existing**; ✕ or
  `Esc` drops the question. `staging.ts`: `conflictLine`, `runLines`. `LibraryApp`: the whole
  tray asks first (`existing: "ask"`), answers with the choice, follows the job
  (`services.follows`), and on done says how many files were recorded.
- **Measured.** Gallery `#staging-conflict` 11/11 and `#staging-running` 8/8 with positions; the
  app gate reaches both on the fixture catalog — Beaver_LowPoly's copy now written into the
  fixture's project (`fixture/catalog.rs`) — 11/11 and 8/8; a behaviour plays the plugin (poll,
  ack) and checks the tray empties and the toast. `fresh` stops an import a state left running.
- **Tests:** `staging.test.ts` (the sentence's grammar, the lines), `StagingTray.svelte.test.ts`
  (the panel, answers and focus, Escape, the log, back to the actions), `App.test.ts` (ask →
  conflict → Skip existing → log → done toast; ✕ asks nothing more).

## Choices (the owner away: the recommended option, each recorded)

1. **Overwrite is shipped, fenced** rather than left out: the copies it may replace are already the
   ones batch undo is allowed to delete (Lodestash's own, in the project), and the fence adds the
   library roots and the Asset Store cache. Tradeoff: the engine cannot itself prevent a plugin
   from writing elsewhere — the contract is `replace`, which the future plugin must honour.
2. **The default stays `skip`** — what every import did before (proceed for the rest), so no
   caller changes behaviour; `ask` is opt-in. No default moved and no invariant relaxed, so **no
   ADR** (CLAUDE.md rule 7); ENGINE-API §5.4 records the decision.
3. **`ask` is a mode of the same operation**, not a new read operation: one call, one catalog
   entry, MCP and REST alike; the answer that starts nothing is a third body of the same type.
4. **"Still resolves" implemented** as §5.4 always said; conservative when the project folder is
   unreachable (present, not replaceable).
5. **The closure follows the choice** — a skipped pick's material already in the project is not
   re-sent.
6. **The tray clears in the engine**, at ack, with the records — not in the window after the job,
   which a closed window would never do; only what is in the project leaves.
7. **A nothing-to-do answer leaves the tray as it is** (the prototype empties it): an answer that
   starts nothing writes nothing (DEVIATIONS row).
8. **The running line says "waiting for the editor"**, not the drawing's *copying*: the plugin
   copies (Level 1 is not built). Text only; every measured property matches (DEVIATIONS row).
9. **Only the whole tray asks**; an import from a card or the inspector keeps skipping what is
   there with a toast, as before (UI-SPEC §16.2 draws the question in the tray only).
10. **Stop ends an unpolled import** — needed so the running state, and the gate, can end without
    a plugin; one already handed out still waits for its ack.

## Not done

- **The Unity plugin** that would honour `replace` does not exist (§5.6); overwrite is proven
  against the queue and a simulated ack, not a real editor.
- **No `project_id` on `import_staged`** — UI-SPEC §16.2's resolution names it; ENGINE-API §6 still
  says it does not exist. Out of scope.
- **The conflict is not re-asked when the tray changes underneath it** (a pick staged or the
  project switched while the panel is up): the counts are those of the question; answering asks
  the engine again, which decides on what is there then.
- **A finding, not fixed:** batch undo (`undo_import_batch`) deletes a recorded file even when it
  lies inside a library root registered over a project's `Assets/` — overwrite now refuses that
  case; undo does not. A ticket of its own. *(Fixed by V2-S1, [plan](2026-11-30-v2-undo-fence.md):
  undo keeps such a file, with its record, and reports it in `kept`.)*

## Gates

(At `5084a6f`; the commit after it touches only this plan. `RUSTFLAGS=-D warnings` throughout, a
target directory of its own.) `cargo fmt --all --check` clean; `cargo clippy --workspace
--all-targets --all-features` clean; `cargo test --workspace` 1029 passed, 0 failed, 24 ignored
(65 test binaries). `bun run design:tokens` — 363 tokens, 0 problems (one added,
`--run-log-min-h`); `bun run design:check` — 109 states, 1198 anchors (was 107, 1179).
`bun run web:check` clean (472 files); vitest 818 passed (74 files); `bun run scripts:test` 33
passed. `node web/e2e/gate.mjs --gallery` — 1471 checks, 0 failed (`staging-conflict` 11/11,
`staging-running` 8/8, with positions); `node web/e2e/gate.mjs --app` — 1272 checks, 0 failed
(`staging+conflict` 11/11, `staging+running` 8/8, and the import-run behaviour). `check-docs` 0
dead references, `check-board` 0 stale citations.
