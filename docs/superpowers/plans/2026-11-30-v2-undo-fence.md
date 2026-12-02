# v2 undo fence — batch undo never deletes an original; an early refusal reads the body first

> 2026-11-30 · board card **V2-S1** (from `main` at `2d3bec2`). Two findings, one data-safety and
> one CI: V2-T1's [plan](2026-11-30-v2-tray-conflict.md) (*Not done*) found that batch undo of an
> import deletes a recorded file even inside a library source root registered over the project's
> `Assets/`, which the non-destructive invariant forbids (CLAUDE.md; ADR-0027 makes Delete, to
> the recycle bin, the only exception); and the macOS CI leg failed `lodestash-mcp`'s
> `an_agent_cannot_switch_a_tool_over_either_transport` two runs in three. The owner was away and
> said to take the recommended option on any question: each choice is recorded below (*Choices*).

## §1 Batch undo holds to the originals fence

> **Amended 2026-12-01 by [ADR-0046](../../decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md)** (card R20):
> past this fence, undo no longer deletes — it sends a copy to the recycle bin, and only one still
> exactly as the run wrote it (M44's fingerprint); a changed copy, one recorded before M44 and one
> on a volume with no bin are kept with their records. The "Every place the engine removes a file"
> table below is as it was on 2026-11-30.

**Governing docs:** ENGINE-API §2 (`undo_import`, `undo_export`, the export sandbox) and
§5.4–§5.6; DATA-MODEL §9 and §9.1; UI-SPEC §16.1; the non-destructive invariant.

- **The test that failed first.** `batch_undo_never_deletes_a_file_inside_a_library_root`
  (`crates/lodestash-engine/src/ops/tests_import_conflict.rs`, V2-T1's world: `Assets/Shared`
  registered as a library, the `earlier` batch recording `Assets/Shared/shared.png`). Before the
  fix it failed on its first assertion — the library file was gone (`left: None`).
- **The fence.** `sandbox::inside_any` (moved from `ops/projects.rs`, so overwrite and undo share
  one rule) over `sandbox::originals` — every library source root, then the Unity Asset Store
  cache's — judged where the file **resolves**. `undo_import_batch` applies it after
  `project_file`; the library roots are read on the writer when the undo runs (a library added
  since the import counts), the cache roots come with the op (`Op::UndoImportBatch.cache_roots`,
  from `Engine::unity_cache_roots`). Unreadable roots refuse the undo whole.
- **What undo does with such a file:** **kept** — not deleted, its `.meta` not deleted, its
  `import_record` kept (`Catalog::forget_import_batch` takes the files to keep) — and counted in
  the answer's new `UndoneBatch.kept`. The run stays listed with what is left; undoing it again
  keeps the file again. A recorded file already gone is not "kept": its record goes as before.
- **Export undo, the same rule.** `undo_export_batch` already refused a destination spelt inside a
  library root; it now also judges the file where it resolves (a junction into a library) and
  fences the Asset Store cache, and counts and keeps such files the same way
  (`Op::UndoExportBatch.cache_roots`, `Catalog::forget_export_batch` with a keep list). Its test's
  library case moved from `refused` to `kept`, with the record kept.
- **Reported to the person.** `kept` is on the wire (additive, `serde(default)`; schema and
  `web/src/api/generated.ts` regenerated); the switcher's undo toast (`undoneLine`) and Settings'
  history toast say `· N kept (an original in a library, never removed)` (`keptPart`).

**Tests:** `tests_import_conflict.rs` — the library root (bytes, `.meta`, `kept`, the record left,
a second undo), the Asset Store cache (set to the folder Lodestash's copies sit in: both kept, the
gone copy's record gone), a junction in the project into the library root. `writer/mod.rs` —
`undoing_an_export_keeps_files_that_resolve_inside_a_library_or_the_cache` (a junction
destination, a cache destination) and the existing export test's library case. `ops/tests.rs` —
`an_export_through_a_link_into_the_library_or_into_the_cache_is_refused` (§1's last row below).

### Every place the engine removes a file — checked

| Site | Where it deletes | Verdict |
|---|---|---|
| `undo_import_batch` (`writer/mod.rs`) | recorded copies in a Unity project | **Fixed** — the originals fence, above |
| `undo_export_batch` (`writer/mod.rs`) | recorded copies in an export folder | **Fixed** — resolved, and the cache fenced; kept files keep their records |
| `delete_asset_files` (`writer/mod.rs`, ADR-0027) | the person's own files | By design: the person's explicit Delete, to the recycle bin, never unlinked, never an agent operation |
| `Engine::standing` (`ops/projects.rs`) | — names the copies an overwrite may replace | Already fenced; now through the shared `sandbox::inside_any` |
| `checked_dest` (`ops/export.rs`) | — a write, not a delete: an export **overwrites** a same-named file (`fs::copy`) | **Fixed** — same gap: a link into a library, or the cache, passed the lexical check. Now refused `forbidden_destination` (ENGINE-API §2 "Export sandbox") |
| `storage::clear_preview_cache`, `sweep_dead_mesh_cache`, `purge_previews_over_cap` | the app's preview cache (`cache_dir`) | The app's own regenerable files; no project or library is in scope |
| `storage::execute_reclaim` | the extraction workspace | The app's own extracted copies, and only the folders no live asset resolves through. *Corrected 2026-12-01 (the code quality review): this row said "no caller in v2"; it is called by `storage::reclaim_on_writer`, the writer's half of the `reclaim_workspace` operation (`Op::ReclaimWorkspace`), which plans and deletes in one writer turn and refuses while a pack is being extracted* |
| `lodestash-ingest` (`unitypackage.rs`, `thumb.rs`, `mesh.rs`) | temp files and caches the extraction and previews wrote | Their own writes only |
| `models.rs`, `config_store.rs`, `thumbs.rs`, the catalog's backup rotation, `lodestash-api`'s handshake | the app's own models, config temp, previews, backups, handshake | The app's own files |
| `recycle::Folder` | a test's stand-in bin | Tests only |

The engine writes no file into a Unity project itself — the plugin does (ENGINE-API §5.3) — so
batch undo is the only engine delete inside a project. *(Since V2-B1,
[ADR-0036](../../decisions/ADR-0036-level-1-copies-into-the-project.md), the engine also writes
into a project — a Level 1 copy, under this fence — and still deletes there only by batch undo.)*

## §2 The macOS failure: an early refusal closed the connection with the body unread

**Governing docs:** ENGINE-API §2 (the body rule), §4; MCP-AND-ENGINES (the MCP server forwards
to the app; ADR-0022).

- **Found.** The test's export call is the first in it that reaches the app *with a body* and is
  refused early: `refuse_caller` in `crates/lodestash-api/src/routes.rs` answers `403
  tool_disabled` before `assemble` reads the body (so do the caller check's `401` and the
  Host/Origin checks). hyper 1.11 then makes one attempt to drain the body
  (`poll_drain_or_close_read`); when the body has not arrived yet it closes the read side, and
  the connection closes after the answer with the body still arriving — the kernel resets it.
  ureq 2.12.1 (`send` in `crates/lodestash-mcp/src/forward.rs`, an agent built with `.timeout`)
  calls `set_read_timeout`/`set_write_timeout` before **every** buffer fill
  (`DeadlineStream::fill_buf`); on macOS `setsockopt` on a reset socket fails with `EINVAL`, so the
  second fill — inside the headers, hence *"Error encountered in a header: Invalid argument"* —
  fails before ureq reads the answer already buffered, and the server says `app_unavailable`.
  The lead's hypothesis holds. The raw `Connection: close` PUT before it is a separate connection
  and not the cause; the race (does the body reach hyper before it answers, does the reset land
  before the second fill) is why it is intermittent.
- **Proven locally (Windows).** A probe (not kept) sent the export's headers alone: the `403`
  came back at once, and after the body was then written the next read failed with
  `ConnectionAborted` (10053) — the reset. The pinning test below failed before the fix with
  *"answered before the body was sent"*. **Not proven:** the macOS `EINVAL` itself — no Mac here;
  only the macOS CI leg can show the flake gone.
- **Fixed at the root.** `read_body_first`, the router's outermost layer: a request that declares
  a `Content-Length` of at most `MAX_BODY` (2 MiB, the most any operation reads) has its body read
  before any check or handler runs, so whatever answers, nothing is left unread and the
  connection is kept (Go's `net/http` drains an unread body up to 256 KiB for the same reason).
  A body that does not arrive as declared is `400 invalid_argument`.
- **Pinned on every OS.** `crates/lodestash-api/tests/early_refusal.rs`, over a real listener:
  the gate (`403 tool_disabled`) and the caller check (`401`) say nothing while the declared body
  is missing (a 400 ms quiet window), answer once it is sent, and the same connection then
  answers `GET /v1/server-info` — kept, not reset. No reset race is needed to see it fail.

## Choices (the owner away: the recommended option, each recorded)

1. **A kept file keeps its record**, rather than the record being forgotten with the rest: the
   copy is still in the project, so the dup-guard must go on seeing it (§5.4's "still resolves"),
   and the run stays listed. Tradeoff: such a run can never be fully undone while the library
   stays registered over that folder — which is the point.
2. **A field of its own, `kept`**, rather than folding these into `refused` ("gone already, or
   outside the run's folder"), whose toast would have said the wrong thing. Additive and
   defaulted, so an older client reads it as absent.
3. **Export undo follows the same rule** — one `UndoneBatch` contract; its library case moves from
   `refused` (record forgotten) to `kept` (record kept).
4. **A gone file is not kept** — the existence check comes before the fence, so a missing copy
   inside a fenced folder still lets its record go.
5. **The library roots are read on the writer** at the moment of the delete; the cache roots
   travel in the op (they are the engine's, not the catalog's).
6. **The server reads the body, bounded, before anything answers** — one layer, every early
   refusal (gate, caller check, Host/Origin, an unknown route) — rather than draining at each
   refusal site, which would miss the ones not listed, or changing the client (`forward.rs` never
   retries, and a per-read deadline would only hide the reset). Tradeoff: a body of up to 2 MiB is
   read before the caller is checked; the server is loopback-only and already reads that much for
   any authenticated call.
7. **The export destination's fence is widened too** (a link, the cache) although it is a write,
   not a delete: an export overwrites a same-named file, so the same gap reached originals.
8. **No ADR** (CLAUDE.md rule 7): no invariant relaxed, no default flipped — the invariant is
   enforced where it was not. ENGINE-API and DATA-MODEL record the behaviour.

## Not done

- **macOS is not verified here** — see §2; the next macOS CI run is the evidence.
- **`UndoneBatch.changed` for an import** counts records forgotten, not files removed, although
  its doc comment says "Files removed" — older than this card; left as it was.
- **A library registered over the app's own preview cache or workspace** would have its files
  swept by the cache's own maintenance — the app's folders, not a project's; not fenced.
- **`forbidden_destination`'s message** still says "inside a library source root" when the
  folder is the Asset Store cache.
- **An unframed (chunked) or over-2 MiB body** refused early is still unread, as before; no
  caller of the app sends one (the MCP server sends `Content-Length` bodies well under the bound).

## Gates

(Windows, Rust 1.96.0 as pinned, `RUSTFLAGS=-D warnings` throughout, a target directory of its
own.) `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --all-features`
clean; `cargo test --workspace` 1038 passed, 0 failed, 24 ignored (66 test binaries — one new,
`lodestash-api/tests/early_refusal.rs`). `bun run web:check` clean (473 files; the generated
types match the schema); vitest 826 passed (74 files). `node scripts/check-docs.mjs` 0 dead
references; `node scripts/check-board.mjs` 0 stale citations.
