# v2 Level 1 bridge — with no plugin polling, the engine copies the import into the project

> 2026-11-30 · board card **V2-B1** (from `main` at `d069588`). UI-SPEC §16.3 has always drawn
> Level 1 — *"Lodestash copies files into the project; Unity imports on next editor focus.
> Registration via the wizard (§17). `import_record` provenance still written."* — and only
> Level 2's server half existed: every import waited in a queue no plugin drains, and the tray's
> running line said "waiting for the editor" (the [tray conflict plan](2026-11-30-v2-tray-conflict.md),
> choice 8). This plan builds Level 1 end to end. It changes the rule "the engine writes no file
> into a Unity project", so it has an ADR:
> [ADR-0036](../../decisions/ADR-0036-level-1-copies-into-the-project.md). The owner was away and
> said to take the recommended option on any question: each choice is recorded below (*Choices*).

## §1 When Level 1 applies

**Governing docs:** UI-SPEC §16.3, §17; ENGINE-API §5.1–§5.3.

- **The heartbeat is the queue poll.** `poll_import_queue` stamps, in memory
  (`Agents::plugin_seen`), when each project's plugin last polled. `Engine::bridge_for(project)`
  is `plugin` within `PLUGIN_LIVE` (60 s) of a poll, `copy` otherwise.
- **Decided once**, in `enqueue_import` — as the person's import is set going, or an agent's is
  approved. `Plugin` pushes the `QueueEntry` as before; `Copy` hands the same entry (never queued)
  to a worker, `copy_into_project`.
- **A plugin appearing mid-run** is handed nothing: the copy is not in the queue. The next import
  is the plugin's. A queued import whose plugin goes quiet stays queued (Stop ends it).
- **On the wire:** `ImportStarted.bridge` (`ImportBridge`: `copy` | `plugin`, `serde(default)`
  `plugin`), set by the one builder (`ImportKickoff::to_json`), so MCP and REST answer the same
  body; the import job's result carries `bridge` on both levels.

## §2 The copy

**Governing docs:** ENGINE-API §5.4–§5.7 (§5.7 is new); DATA-MODEL §9; the non-destructive
invariant; the [undo fence plan](2026-11-30-v2-undo-fence.md) (`sandbox::inside_any`,
`writer::project_file`).

`crates/lodestash-engine/src/ops/file_copy.rs`:

- **Destination** — the request's `dest_subfolder`, else the project's (`project.dest_subfolder`,
  the wizard's), else `Lodestash`. Both levels now get the same folder (the queue entry used to
  carry the request's alone). A `dest_subfolder` that is not a plain relative path is refused
  `422 invalid` at the request, on both planes (`ImportError::BadFolder`).
- **Every write fenced.** `fenced_dir` makes `Assets/<subfolder>` one level at a time and judges
  each level where it resolves (`admitted`) **before** anything is made in it: inside the project
  root, outside every library source root and the Asset Store cache (`sandbox::originals`). A
  junction into a library, a link out of the project, a project inside a library root, source roots
  that cannot be read — each refuses the run with nothing written.
- **Never over what is there.** A new file takes `free_name`: `Rock.png`, `Rock 1.png`, … — free
  of any file, link or `.meta` of that name, and of this run's names (no case). An `overwrite`
  writes only over `Engine::standing`'s replaceable copies, re-checked at write time
  (`replaceable`: `project_file`, a regular file, outside the originals) — one that no longer
  passes is counted `left`.
- **Atomic.** `write_atomically`: a dot-named temp file beside the target (`create_new`, so never
  through a link; Unity skips dot-names), synced, then a hard link (which refuses an existing name)
  or, where links are unsupported, a rename after a last look; an overwrite renames over the
  checked copy. A failure removes the temp file.
- **No `.meta`** — Unity makes one per new file; an overwritten copy keeps its own (and its GUID).
- **The bytes** — `Engine::import_source`, the file route's resolver without the agent byte gate
  or the request-path slots: the asset's file or its extracted workspace copy (as export resolves
  it), else its one payload pulled out of the `.unitypackage` (`pull_in_pack`, the file route's own
  verified pull, now shared — `resolve_file` calls it under `heavy`). Unreadable picks are
  `unreachable`.
- **Recorded as an ack is.** `ack_import`'s write is now `record_landed`, called by both: one
  batch `imp-<job id>`, `rerecord` for replaced or gone copies, the tray's landed picks unstaged —
  so the dup-guard, Overwrite / Skip existing, the tray clearing and batch undo are unchanged.
  `unity_guid` is `null`.
- **The job** — progress per file; `done` with `{project_id, recorded, replaced, already_imported,
  batch_id, bridge: "copy", unreachable, left}`; **Stop** is checked between files: the one in hand
  is finished, what was written is recorded, the job ends `cancelled` with that result; a failed
  write ends it `error`, what was written before still recorded.

## §3 Jobs, UI, MCP

**Governing docs:** UI-SPEC §16.2–§17; MCP-AND-ENGINES §2–§3; DEVIATIONS.

- **The tray** (`LibraryApp.svelte`, `staging.ts`): `runLines` takes `bridge` — the drawing's
  *⟡ copying → Assets/<subfolder>/* for a copy, *waiting for the editor* for a plugin. When the job
  is done and the copying line has been up 600 ms (the prototype's step), the drawing's done line
  (`doneLine`: *✓ imported — Unity 6 imports on next editor focus*), then a second later the run
  gives way and the toast (`importedLine`: *✓ N files → MyRPG / Assets/Imported/*, unreadable
  picks apart). The run's picks stay drawn until then (`runTray`) though the engine takes what
  landed out of the tray at once. A stopped run says what it recorded before it stopped.
- **The wizard's Bridge row** is the drawing's, *imports on editor focus — no plugin*
  (`connect.ts`); ⇢ Add to project's toasts no longer name the plugin (`unity.ts`, `UnityApp`).
- **DEVIATIONS**: the `staging+conflict`/`staging+running` row keeps only the verb (*Import*) and
  the folder's spelling, plus the Level 2 wait the prototype has no drawing for; the
  `connect+confirm` row loses its Bridge difference; the `staging` row no longer says Export to
  folder is the only way out of the library.
- **The approval gate** is unchanged: an agent's import parks; approved, it copies.
- **The catalog**: `ImportBridge` and `ImportStarted.bridge`; `import_to_project`,
  `import_staged` and `import_queue` summaries say how an import lands. Schema and
  `web/src/api/generated.ts` regenerated; MCP and REST read the one entry.

**Tests** (temp dirs and fixture projects only):
`crates/lodestash-engine/src/ops/tests_level1.rs` — a plain copy (bytes, default folder, no
`.meta`, no temp file, recorded, the dup-guard sees it, `bridge` on the wire); a dependency closure
into the project's own folder; a pack-sourced asset pulled from a real archive, and an archive gone
(`unreachable`); skip and overwrite (Unity's `.meta` kept, a same-named file of the person's left
and the copy named `Moss 1.png`); undo of a Level 1 batch; Stop mid-run (stopped from inside the
archive pull: one whole file, recorded, `cancelled`); a junction into the library and a link out
of the project refused, and `../` refused at the request; unreadable roots refused; a polling
plugin takes the import, and a plugin that starts polling mid-copy is handed nothing; an agent's
import copies only once approved; a tray import clears what landed. `file_copy.rs` unit tests —
free names, safe names, the atomic write. `tests_pack_import.rs`
`add_to_project_without_a_plugin_copies_the_extracted_closure` (an extracted closure copied, and a
project inside the library root refused). The Level 2 tests (`tests_import_conflict.rs`,
`tests.rs`, `tests_pack_import.rs`, `lodestash-api` `bridge.rs`/`routes.rs`, `lodestash-mcp`
`e2e.rs`) now poll first — the heartbeat — and the MCP parity test checks `bridge: "copy"` on both
planes before it. Web: `staging.test.ts`, `StagingTray.svelte.test.ts`, `App.test.ts` (copying,
the done line after the step, the picks held, the toast), `ConnectWizard.test.ts`,
`unity.test.ts`. App gate: `staging+running` reaches the copying line on a stopped page clock (as
the gallery stops the prototype's); the import-run behaviour copies two picks into the fixture's
MyRPG, checks the files on disk, the earlier copy untouched, the tray emptied and the toast, then
undoes the run; `fresh` undoes any run a state left.

## Choices (the owner away: the recommended option, each recorded)

1. **The queue poll is the heartbeat**, not `last_seen_at`: the wizard registers too, so a
   registration cannot say a plugin is there. Kept in memory, like the queue; 60 s, about two
   long-polls. Tradeoff: after a restart a plugin's project is Level 1 until its first poll.
2. **Decided once per import, at set-going** — not re-decided while queued. A queued import whose
   plugin dies waits (Stop ends it) rather than silently switching to a copy the person did not see
   start; a copy is never handed to a plugin, so no file is copied twice.
3. **Pack sources are pulled**, not skipped: export skips an in-pack pick (it never unpacks), but a
   plugin fetching `file_url` would get the pulled payload, so Level 1 lands what Level 2 would.
   The pull is the file route's own (no new extraction), uncapped by the request slots because it
   runs on the job's thread.
4. **No `.meta` is written** — the spec names none for Lodestash, and Unity generates them; copying
   a pack's own `.meta` would keep GUID references but can collide with GUIDs already in the
   project.
5. **A name taken by someone else's file gets the next free name** (Unity's `Name 1.ext`), rather
   than skipping the pick or refusing the run: nothing is replaced, and the pick still lands.
6. **A project inside a library root is refused whole**, as the export sandbox refuses a library
   destination — even though nothing there would be overwritten — so the engine never writes into
   a scanned folder.
7. **What a stopped or failed copy wrote is recorded**, so it is visible and undoable; the job
   still ends `cancelled` / `error`.
8. **Agent byte consent does not apply to the copy**: the bytes go into the person's project, not
   to the agent, and the import itself was approved.
9. **The folder falls back to the project's own** for both levels (it was the request's alone, so
   `import_staged` never sent the wizard's folder to the plugin).
10. **The UI paces the done line** (600 ms after the copying line, a second before giving way) —
    the drawing's timeline — which is also what lets the app gate measure the running state on a
    stopped clock. Tradeoff: a finished copy is said 1.6 s later than it could be.
11. **An ADR** (ADR-0036): the rule "the engine writes no file into a Unity project" changed.

## Not done

- **The Unity plugin** (Level 2's client) still does not exist; until it does every import is
  Level 1.
- **No GUIDs at Level 1** — `unity_guid` stays `null`; nothing reads the `.meta` Unity writes
  later. A copied material's texture references are by the pack's GUIDs, which Unity reassigns
  (ENGINE-API §5.5) — the material may need its textures re-pointed in Unity. *(Done in R2,
  [ADR-0040](../../decisions/ADR-0040-level-1-carries-each-files-meta.md),
  [plan](2026-11-30-r2-level1-guids.md): each file brings its own `.meta` when its GUID is free.)*
- **The copy is not limited by the heavy-work slots**: a big import pulling many in-pack payloads
  runs on its own thread beside any request-path archive reads.
- **A project folder that does not exist** fails the job ("not available"); the wizard only
  connects folders that exist, so this is a project moved since.
- **A copy to overwrite that changes between the answer and the write** (made a link, moved into a
  library) is left and counted in `left`; the toast does not say `left` apart yet. *(It does since
  R2: [plan](2026-11-30-r2-level1-guids.md).)*

- **The app gate's page clock stays faked after `staging+running`**: Playwright cannot uninstall a
  clock, so `fresh` resumes it and later states run on a fake clock flowing at real speed. One run
  in five failed a later reload (`delete: for a pack member…`, *the Library's first card did not
  appear*); the next run passed. Not proven to be the clock; worth a look if it recurs. *(V2-Q1,
  [plan](2026-11-30-v2-flakes.md) §2: `fresh()`'s `resume()` had installed the clock at the first
  state; `staging+running` now has a browser context of its own and `fresh()` no longer touches
  the clock.)*

## Gates

(On the tree merged with `main` at `c674ade` — designs 8. Windows, Rust 1.96.0 as pinned,
`RUSTFLAGS=-D warnings` throughout, a target directory of its own.) `cargo fmt --all --check`
clean; `cargo clippy --workspace --all-targets --all-features` clean; `cargo test --workspace`
1061 passed, 0 failed, 25 ignored (66 test binaries). `bun run design:tokens` — 363 tokens, 0
problems; `bun run design:check` — 111 states, 1207 anchors (no contract change from this card).
`bun run web:check` clean (473 files; the generated types match the schema); vitest 831 passed (74
files). `node web/e2e/gate.mjs --gallery` — 1486 checks, 0 failed (`staging-running` 8/8,
`staging-conflict` 11/11, `connect-confirm` 21/21, with positions); `node web/e2e/gate.mjs --app`
— 1282 checks, 0 failed (`staging+running` 8/8 on the copying line, and the Level 1 import-run
behaviour: three files copied into MyRPG — the two picks and a linked texture — the earlier copy
untouched, the tray emptied, *✓ 3 files → MyRPG / Assets/Imported/*, undone). `check-docs` 0 dead
references; `check-board` 0 stale citations.
