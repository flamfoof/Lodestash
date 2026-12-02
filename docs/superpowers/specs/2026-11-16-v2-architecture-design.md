# Lodestash v2 — architecture and rewrite design

- **Status:** accepted for implementation on branch `rewrite/v2` (2026-11-16)
- **Owner decisions (2026-11-16):** the MCP server is a thin client of the app's API; backend crates
  are kept or rewritten per the review; the UI stays Tauri 2 + Svelte 5 and is rebuilt from the
  design; work lands as local commits on `rewrite/v2`, nothing pushed.
- **Why:** [`../../reviews/2026-11-16-architecture-review.md`](../../reviews/2026-11-16-architecture-review.md)
- **Decisions recorded:** [ADR-0021](../../decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md),
  [ADR-0022](../../decisions/ADR-0022-mcp-is-a-standalone-thin-client.md),
  [ADR-0023](../../decisions/ADR-0023-one-visual-authority-and-a-contract-gate.md)
- **Implementation plan:** [`../plans/2026-11-16-v2-rewrite.md`](../plans/2026-11-16-v2-rewrite.md)

This document governs the v2 structure. Where it contradicts `ARCHITECTURE.md`, `ENGINE-API.md`
§1, `MCP-AND-ENGINES.md` §2 or `docs/design/README.md`, this document wins until those are
rewritten in the slice that implements the change (each carries a banner pointing here).
Product behaviour — what a screen does, what an operation means — is unchanged and stays owned by
`UI-SPEC.md`, `FEATURES.md`, `DATA-MODEL.md` and `ENGINE-API.md` §2–§8.

## 1. What done looks like

1. **Two deliverables.** `lodestash-desktop` (the app) and `lodestash-mcp` (the MCP server). The
   MCP binary links no catalog, SQLite or engine code — a build test fails if it does.
2. **One owner of the data.** Only the engine opens the catalog for writing; readers cannot write
   by type. Existing catalogs open and migrate with a backup taken first.
3. **One operation catalog.** Every operation is declared once. HTTP routes, MCP tools and the
   UI's TypeScript client are derived from that declaration. The agent-facing subset is 1:1 by
   construction, not by a parity test.
4. **The UI matches the design by measurement.** Every shipped screen passes the design-contract
   gate (§9) against the reconciled prototype at 1440×900, DPR 1, on the fixture catalog.
5. **No silent failure.** Startup, migration, config and job failures reach the user with a typed
   error; nothing falls back to "empty" or "defaults" without saying so.
6. **The review's ship-blocking and data-integrity bugs are fixed** with a regression test each
   (mapping in §12).
7. **Green gates:** `cargo test --workspace`, `cargo clippy --workspace --tests -D warnings`,
   `svelte-check`, the UI unit tests, the browser e2e + contract gate on the fixture catalog, and
   `scripts/check-docs.mjs` / `check-board.mjs`.

## 2. Process topology

```
                 ┌──────────────────────────── lodestash-desktop (one process) ──────────────────┐
  Tauri window ──┤ shell: single instance, window, --background, --serve                         │
  (WebView2)     │   └─ starts ─▶ lodestash-api (axum, 127.0.0.1:<port>)                          │
       │ HTTP    │                  ├─ GET /            built web UI (embedded)                  │
       └────────▶│                  ├─ /v1/*           operations (JSON) — UI cookie or bearer  │
                 │                  ├─ /v1/events      change feed (SSE)                         │
                 │                  └─ /v1/assets/{id}/{thumb,mesh,file,…}  bytes, Range-capable │
                 │                          │ calls                                              │
                 │                          ▼                                                    │
                 │                  lodestash-engine — the only owner of the catalog             │
                 │                    writer thread · reader pool · jobs · change bus · config   │
                 │                    uses lodestash-core / -ingest / -ai                         │
                 └─────────────────────────────────────────────────────────────────────────────────┘
                          ▲ HTTP + bearer (engine.json)          ▲ HTTP + bearer (engine.json)
  MCP host ── stdio ──▶ lodestash-mcp (separate binary)    Unity plugin (UPM, later)
  (Codex, Claude)       protocol + HTTP client only;
                        launches the app with --background if none is running
```

- The engine and the HTTP server run inside the desktop process. There is no separate daemon.
- `--serve` runs engine + server without a window (headless; dev, e2e, CI) and prints a one-time
  UI URL. `--background` is `--serve` started by the MCP binary; it exits after 30 minutes with no
  request and no window. A normal launch while a background instance runs focuses or opens its
  window instead (single-instance) — as built 2026-11-23 on the person's own profile (§8,
  [ADR-0034](../../decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md)).

## 3. Crates

| Crate | Role | May depend on |
|---|---|---|
| `lodestash-core` | Schema, migrations, catalog storage, pure search. `CatalogWriter` + `CatalogReader`. Typed errors. | rusqlite, serde, blake3, uuid |
| `lodestash-ingest` | Unchanged role: paths in, data out. | core (types only) |
| `lodestash-ai` | Unchanged role; `Embedder` becomes fallible. | core (types only) |
| `lodestash-protocol` | **New.** Wire DTOs, the operation catalog, error envelope, handshake, schemas. No I/O. *(As built, R25, 2026-12-01: the handshake is its shape and where `engine.json` is — the path is named here for the app and the MCP server, and opened by them.)* | serde, schemars, dirs |
| `lodestash-engine` | **New.** The service: absorbs `lodestash-app` and the desktop writer, read model, storage and media generation, and the domain half of `lodestash-api::ServerState` (import queue, approvals, export, discovery). | core, ingest, ai, protocol |
| `lodestash-api` | HTTP adapter only: routes derived from the catalog, auth, SSE, static UI, bytes. | engine, protocol |
| `lodestash-mcp` | **Binary.** MCP server over HTTP. | protocol, rmcp, HTTP client |
| `lodestash-desktop` | Thin Tauri shell. | api, engine (start/stop only) |

`lodestash-app` is deleted once absorbed. The web UI moves from `crates/lodestash-desktop/ui/`
to top-level `web/`: it is a client of `/v1`, not a Tauri frontend.

## 4. The engine

### 4.1 Ownership and threads

- **Writer:** one thread owns the only `CatalogWriter`. Requests arrive as typed commands on a
  bounded channel and answer on a one-shot reply with a timeout. The loop runs each command under
  `catch_unwind`; a panic fails that command with `internal` and the thread keeps serving.
  Commands are grouped by area (`writer/{assets,tags,vocab,collections,sources,packages,identify,
  projects,history}.rs`), not one match.
  - *A caller that stops waiting is told the truth, and it stays true.* Each command carries a
    claim both sides race for: the writer **starts** it before running it, a caller whose wait ran
    out **withdraws** it. Withdrawn (it was still queued, or the inbox was full) answers `busy` —
    *not run, nothing written, try again* — and the writer skips it when it reaches it. Already
    started answers `busy` as *still running* — it will finish and commit on its own, so it must
    not be resent. Both are the `busy` kind (§4.4) and the message, which the code leads, says
    which. "Busy, try again" used to be said of a queued Delete from disk that then ran.
  - *Supervision cleans up after itself.* A tray job is opened through a guard that ends it as
    failed if the code that opened it unwinds; a pack worker reports back from `Drop` if it dies,
    so the one-at-a-time extract queue moves; an off-writer slice lowers its lane's in-flight flag
    however it ends.
  - *The generation moves whenever rows moved* — also when the command then failed or panicked
    (ADR-0016, amended): the mark means "the catalog changed", never "the command succeeded".
- **Readers:** a small pool of `CatalogReader`s (`SQLITE_OPEN_READ_ONLY`). `CatalogReader` exposes
  only read methods; writing through it does not compile.
- **Work lanes off the writer:** crawl/hash/rescan, extraction, embedding, tagging (local and
  cloud), previews, metrics, dependency scans. A lane computes off-thread and submits results to the
  writer as one command; the writer applies a result only if the asset's content stamp
  (hash + mtime) still matches what the lane read (fixes B7).
  - *As built (2026-11-20, P8 Task 2):* the stamp is the content hash, size and mtime of the
    asset's primary file (`VisualEmbedJob::stamp`); the embedding and tag store phases drop a
    result whose asset no longer has it or has left the library (`Catalog::stamp_is_current`,
    `appraise::still_current`). A kick runs the same store phases, so the rule is one rule.
    Metrics, dependencies and previews read and write in one writer turn and need no stamp.
- **One job registry** (replaces three): id, kind, origin, progress, state
  (`queued|running|awaiting_approval|done|failed|cancelled`), error text on failure.
  - *As built (2026-11-19, plan Task 2.5):* `crates/lodestash-engine/src/jobs.rs` —
    `JobRegistry`, `Job`, `JobState`, `Outcome`, and the R.2 guard (`JobGuard`), which now ends
    an abandoned job as failed *with a reason*. A job has a public id (`<kind>_<uuid>`, what
    `/v1/jobs/{id}` takes) and a number (the tray's). The tray (`JobRegistry::snapshot`) and
    `get_job_status` (`Job::to_wire`, since Task 3.1 the engine's own operation) read it. The wire
    keeps `error` for `failed` (`/v1` only grows). The
    registry keeps every job of the session; the tray shows the unfinished ones and the last 20.
    *As built (2026-11-19, P3 Task 3.1):* **one record per piece of work.** `Op::IdentifyIds` and
    `Op::ExtractPackage` carry the caller's job, and the writer adopts it
    (`JobRegistry::adopt`) instead of opening its own `appraise`/`extract` job — an unpack's job
    goes through both phases (analyse, extract) and ends with the unpack's real outcome, not when
    the command is accepted. The `unpack` kind counts toward the one-at-a-time extract gate once it
    is `running`; queued, it does not (it would hold the gate shut against its own command). A
    job that ends with a count and no result answers `result: {changed}`.
- **Change bus:** the existing mark-then-publish design (ADR-0016) moves here unchanged in
  behaviour: catalog and job generations, origins, at most one publication per 250 ms. It feeds
  `/v1/events` and the read model.

### 4.2 Catalog lifecycle

- **Create if missing** (fixes S1). `catalog_db_path()` resolves; the engine creates the file.
- **Exclusive lock:** the engine holds `std::fs::File::try_lock` on `<catalog>.lock` for its
  lifetime. A second engine on the same catalog fails fast with `catalog_locked`. The lock is
  taken before the config is opened, and an engine that does not get it reads the config but
  cannot write it (§4.5, ADR-0024).
- **Migration:** `BEGIN IMMEDIATE`, re-read `user_version` inside the transaction, then migrate.
  Before the first migration step on an existing file, copy it to
  `<catalog>.v<from>.bak` (kept: the last two written — the new one is never the one pruned, and
  a failed prune never fails the open; `DATA-MODEL.md` §13). A schema newer than this build is
  refused for writing with `schema_too_new` (the reader already refuses).
- **Engine status** is a value the UI and agents can read (`GET /v1/status`):
  `starting | migrating{from,to} | ready | failed{code,message}`. Every failure here renders as a
  blocking screen in the UI with the message and what to do — never an empty library.
- *As built (2026-11-17):* until `GET /v1/status` exists the old shell reads `Engine::report()`
  through one Tauri command, `engine_status` (it also records the dismissal of
  `config_recovered`), and `App.svelte` draws a blocking notice with the code and message while
  the state is not `ready`, a dismissible line for a recovered config, and a standing line for as
  long as the config is unreadable (`config_unreadable`, §4.5). **A read from an engine
  that is not `ready` is an error** (`ReadError::NotReady(status)`), not an empty
  library — so every shell read, and the `lodestash://` byte routes (`503`), say why instead of
  drawing nothing. *Since P5 (2026-11-19)* that command, the old shell and `lodestash://` are
  gone: start-up status is the shell's own page (§8), and after `ready` it is `GET /v1/status` and
  the feed's `status` event — which `web/` does not draw yet (P5 plan, "Gaps").

### 4.3 Read model

The desktop `library.rs` snapshot model moves into the engine unchanged in semantics (its tests
move with it) and becomes a **generation-checked cache**: each read compares the catalog
generation it was built at with the current one and rebuilds lazily if they differ. Agent and
background writes therefore become visible to the UI without a "Refresh" banner (fixes R2's
backend half). Every read response carries the generation it reflects
(`X-Lodestash-Gen` header).

**A rebuild is all or nothing, and a failed one is never served.** The snapshot is built from a
dozen queries; `Library::reload` returns an error if any of them fails and leaves the previous
snapshot untouched, and `Engine::read` then answers `ReadError::Rebuild` **without stamping** the
generation — so the next read tries again, where a failed query used to be logged, skipped and the
half-built result served as current. A panic while the read lock is held costs one rebuild: the
poison is cleared, where it used to make every later read rebuild the whole library and
`Engine::reload` a no-op. Counts read through the model's reader for a decision (the tagging queue
behind the cloud cost estimate, the workspace paths the reclaim must keep) are `Result`s for the
same reason: a failed count is not zero.

A SQL-backed paged/faceted listing replaces the snapshot later (§13); the snapshot's tests are
its contract.

*As built (P8, 2026-11-22; [plan](../plans/2026-11-22-v2-p8-read-model.md)):* **the snapshot is
gone.** Every read is answered by SQL over one definition of the library's rows
(`catalog::listing`, `read_sql`), in one read transaction, with nothing cached — so a write costs
the next read nothing and no read queues behind a rebuild. Each read was first proven to answer,
byte for byte, what the snapshot answered (the fixture catalog and randomized catalogs, before
and after writes); those answers are recorded and the reads held to them, which is what "the
snapshot's tests are its contract" became. What the paragraph above guarantees still holds
without a rebuild to fail: a read that cannot be answered is an error, never a partial library
served as current, and a failed count is not zero. `Engine::read`, `Engine::reload`,
`ReadModelGuard` and `ReadError::Rebuild` went with the snapshot.

### 4.4 Errors

`EngineError { kind, message, detail }` with `kind ∈ {not_found, invalid, conflict, denied,
unavailable, busy, too_large, internal}`. Core grows typed kinds (`CoreError::Conflict`,
`::RevisionConflict`, `::Invalid`, `::NotFound`, `::SchemaTooNew`/`::SchemaTooOld`/`::SchemaIncomplete`, `::Db`) and
`CoreError::kind()` (`not_found | invalid | conflict | unavailable | internal`), so mapping never
parses strings.
HTTP mapping: 404/422/409/403/503/429/413/500, body `{error:{code,message,detail}}`
(`ENGINE-API.md` §4).

*As built (2026-11-18, plan Task R.4):* the v1 routes map a catalog error by its kind
(`routes::db_err`: 404/422/409/503 with core's sentence as the message; an internal fault is 500
with its text logged, not sent). The writer has its first typed refusal: `WriteError::Conflict`
(code `conflict`), answered by Delete from disk when an asset moved after the delete was
confirmed (`DATA-MODEL.md` §9). Every other command still refuses as `WriteError::Failed`.

*As built (2026-11-19, P3 Task 3.1):* the operations answer `Result<_, ApiError>` — there is no
separate `EngineError` type; `ApiError { code, message, detail }` is the kind-carrying error, and
the engine builds it with `ops::core_err` (by `CoreError::kind()`, the mapping `db_err` had) and
`ops::write_err` (`Busy`/`StillRunning` → `busy`, `Conflict` → `conflict`, `Unavailable` →
`unavailable`, `Internal` → `internal`, its text logged; `Failed` keeps each operation's v1
code). The router maps a code to its status in one table (`routes::status_for`).

### 4.5 Config

- One `ConfigStore` in the engine; all reads go through it (no direct `AppConfig::load()`).
- Writes are atomic (write temp, fsync, rename) under one lock.
- A config file that fails to parse is moved to `config.json.corrupt-<unix-ts>`, the engine
  continues on defaults **and reports it** in engine status (`config_recovered`) until the user
  dismisses it (fixes B12).
- Settings are read and written by section. Secrets (cloud API key) are write-only over the API:
  reads return `{configured: bool}` (fixes U8). Reading settings never writes the file.
- Settings changes apply live to the engine (allow-list, byte release, egress consent) — fixes S2
  by making the consent fields part of the typed `Settings` DTO in `lodestash-protocol`.
- *As built (Task 2.4):* `crates/lodestash-engine/src/config_store.rs`. The store loads the file
  once and serves reads from memory (an edit made by hand while the app runs is not seen, and the
  next save replaces it); `update` saves temp → `sync_all` → rename under the store's one mutex and
  leaves memory unchanged when the save fails. A file that was read and does not parse is
  renamed to `config.json.corrupt-<unix-ts>`; `Engine::report()` carries `config_recovered` (that
  path) beside the status until `Engine::dismiss_config_recovered`. `Settings` is sectioned in Rust
  (`appearance`, `library`, `identify`, `cloud`, `agents`, `storage`, each applied on its own) and
  flat on the wire — the sections are `#[serde(flatten)]`, so the object is the one the old
  shell's `get_settings`/`set_settings` already exchange. The secret is write-only: a read carries
  `api_key_configured: bool` and no `api_key`. Live application: `ConfigStore::on_change`
  observers; every appraise pass reads the consent from the store when it starts. *Since P3 Task
  3.1* the agent surface keeps no copy at all: the allow-list, byte release and agent producer are
  read from the store on every request.
- *As built (boundary review, 2026-11-17;
  [ADR-0024](../../decisions/ADR-0024-the-boundary-fails-closed.md)):*
  - **What a write does not say changes nothing.** `api_key` absent, `null`, empty or blank keeps
    the stored key, a value replaces it, and only `clear_api_key: true` removes it (an empty key
    used to clear it, so a field typed into and erased wiped the key on the next save).
    `api_max_per_run` and `api_base_url` are optional on a write and absent keeps the stored value
    — the DTO has no default of its own (an omitted cap used to read as `0`, uncapped). Every
    other optional field is "off" or "none" when absent; `lodestash-protocol`'s
    `tests/dto_wire.rs` lists them and fails when one is added.
  - **A file that was not read is never written over.** Only a file that was read and fails to
    parse is corrupt. One that cannot be read (held open by another program, access denied), or
    that is corrupt and cannot be moved aside, leaves the store *blocked*: it holds a fallback
    that switches nothing on (every agent tool off, no background identification, no rescans),
    `Engine::report()` carries `config_unreadable` (why), and every update is refused until the
    file loads. The read is retried briefly at open and again at each update; the update that
    finds the file readable takes its config, tells the observers and is itself refused
    (`ConfigError::Reloaded`) — it was decided against the fallback.
  - **Only the catalog's owner writes the config.** `Engine::start` takes the catalog lock before
    it opens the config; an engine that is refused the lock gets `ConfigStore::open_read_only`,
    which reads the file and answers every update `ConfigError::ReadOnly`. A second instance used
    to save its start-time copy over the first instance's changes.
  - **Observers hear commits in commit order.** One thread tells them at a time; a commit that
    lands meanwhile is delivered next, and an older config is never delivered after a newer one
    (it used to be possible, leaving a just-revoked consent live in the agent planes).
  - **A save and its key change succeed or fail together.** The credential store is changed
    before the file is written, and put back when the write fails. On Linux and macOS, where the
    key rests in the file, the file is created `0600`.

### 4.6 Identification plan

`AppraisePlan { scope: All | Assets(ids) | Source(id) | Package(id), stages: Set<Stage>, budget,
origin }` replaces the overloaded `only: Option<&[i64]>`. Stage order is fixed in one function:
metrics → dependencies → previews → audio embed → audio tags → image/3D embed → tags → promote.
Audio rows are excluded from the generic tag stage (fixes B5). The idle lane builds a plan with
all backfill stages (fixes B4).

*As built (2026-11-19, plan Task 2.5;
[ADR-0026](../../decisions/ADR-0026-one-appraisal-plan-and-a-stage-owns-its-media.md);
`AI-PIPELINE.md` §2.2 owns the behaviour):* `crates/lodestash-engine/src/appraise/plan.rs` —
`AppraisePlan`, `Scope` (core's `AppraiseScope`, where the SQL is), `Stage`, `Stages`, `Budget`,
and `run`, the one function that orders stages (`Stage::ORDER`).

- **Scope confines every stage**, promotion included; an empty set runs nothing. A scoped pass
  runs the backfills for its assets. The dependency graph reconcile alone is library-wide: a
  scoped pass harvests and leaves it due.
- **Budget** is `Unbounded`, `PerStage` (a kick: 20 s each) or `Pass` (an idle slice: one second
  in all), tested before every unit; the generic tag stage is bounded by a count.
- **The idle lane** builds `AppraisePlan::idle(identify)`: metrics, dependencies, previews and
  promote always — with `auto_identify` off too — and the four model stages when it is on and a
  model is installed. The plan hands model stages to the lane (`Offload`), which runs each as one
  off-writer slice; the empty-scope signal is gone. The audio stages gained the read / compute /
  store split the visual ones had.
- **B3 is fixed here, not in P8:** the preview queue leaves out a model still inside its package,
  and the preview stage resolves a job without pulling.
- *Since P8 (2026-11-19;
  [ADR-0028](../../decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md),
  [P8 plan](../plans/2026-11-19-v2-p8-integrity.md)):* a stage that fails records it in
  `asset_stage_failure` (M34) and writes nothing in the result's place; its queue leaves the asset
  out and the flag stays raised (`DATA-MODEL.md` §8.1). No stage stores a zero vector, and the
  search index does not rank one (B9).
- *Since P8 (2026-11-21):* a result is stored only against the content stamp it was read from
  (B7); every pass answers to a `PassCtl` — its job's Stop and the person's pause — asked before
  each asset, so Stop and Pause land at the next asset and a job's counts move per asset
  (`AI-PIPELINE.md` §2.2); a model with no mesh is `nothing_to_draw`, not a failure (M37).

## 5. The operation catalog (`lodestash-protocol`)

Every operation is declared once with a macro:

```rust
operations! {
    /// Search the asset catalog by text; returns asset summaries.
    search_assets: GET "/v1/search" (SearchArgs) -> Vec<AssetSummary>, audience = Agent, effect = Read;
    /// Apply one attributed tag batch (approval-gated for agents).
    write_tags: POST "/v1/tags/batch" (TagBatchRequest) -> TagBatchKickoff, audience = Agent, effect = Gated;
    set_favorite: POST "/v1/assets/{id}/favorite" (SetFavorite) -> WriteResult, audience = Ui, effect = Write;
    …
}
```

The macro generates:

- `OPERATIONS: &[OpSpec]` — name, method, path template, audience, effect, summary, and the
  input/output JSON Schemas (schemars).
- `trait Operations` — one method per operation, `fn op(&self, ctx: &Caller, input: In) ->
  Result<Out, ApiError>`. The engine implements it; a missing operation does not compile.
- The HTTP router (in `lodestash-api`): one route per spec. Input is assembled generically from
  path parameters + query string (GET/DELETE) or path parameters + JSON body (POST/PUT), then
  deserialised into the input type.
- A schema export (`protocol.schema.json`) from which the web client's types are generated
  (`web/src/api/generated.ts`); CI fails if the generated file is stale.

**Audiences.** `Agent` operations are MCP tools and HTTP routes (the 1:1 invariant, now
structural). `Ui` operations are HTTP only and require the UI session. The UI may call `Agent`
operations too. Long-running operations return a job id; `get_job_status`/`cancel_job` are agent
operations.

**Paths stay as `ENGINE-API.md` §2 defines them** — no `/v1` break. New UI-only operations get
REST paths under the same conventions.

## 6. HTTP server (`lodestash-api`)

- **Bind:** `127.0.0.1`, ephemeral port; write `engine.json` (existing fields plus `exe`, the
  path to the running binary, used by the MCP launcher). Remove it on clean exit — *as built
  (2026-11-17):* the desktop calls `lodestash_api::remove_handshake` on `RunEvent::Exit`, and it
  removes the file only while it still names this process's pid (a newer instance's file stays).
- **Caller identity:**
  - *Agent*: `Authorization: Bearer <engine.json token>`. Agent calls go through the per-tool
    allow-list and the approval gates exactly as today (`ENGINE-API.md` §8.4). *As built
    (2026-11-17, ADR-0024):* the gate finds a request's tool in the catalog
    (`routes::operation_for`) rather than in a list of its own, and where two operations share a
    route (`GET /v1/search`) the handler asks the same function which one a request is — the
    decoded, last `mode` — so the gate and the handler cannot read one request two ways.
    *As built (2026-11-19, P3 Task 3.1):* the router itself is derived — one handler for every
    route, input assembled from path + query/body and read by the input schema (`ENGINE-API.md`
    §2, "The routes are the catalog"); the engine implements `Operations`; `ServerState` holds the
    engine, the token and the allow-list view, nothing else.
  - *UI*: the shell opens the window at `/session?code=<one-time, 60 s>`; the server exchanges it
    for an `HttpOnly; SameSite=Strict; Path=/` cookie and redirects to `/`. A UI caller is the
    human; agent approval gates do not apply to it, the destructive-action confirmations in the UI
    do.
- **Request checks:** `Host` must be `127.0.0.1:<port>` or `localhost:<port>` (DNS-rebinding
  defence). Any request carrying an `Origin` header must be same-origin; requests with a cookie
  and no matching `Origin` on a non-GET method are refused (CSRF).
  - *As built (2026-11-19, P3 Task 3.2;* `crates/lodestash-api/src/{auth,session}.rs`*):* wrong
    `Host` is `421 misdirected_request`; a state with no bound port answers nothing. "Same-origin"
    is exact: `Origin` must equal `http://<the request's Host>` (so `localhost` vs `127.0.0.1` is
    cross-origin). A present-but-wrong bearer is `401` even beside a valid cookie. The code is
    32 hex (UUID v4), the session 64 hex (two); sessions live until exit, 32 at most. The first
    `Ui` operation is `dismiss_config_recovered`, so the bearer refusal (`403 denied`) is real.
- **Static UI:** the built `web/dist` is embedded in release builds and read from disk in debug.
  *(As built, R25, 2026-12-01: a release embeds the app's files only — not the specimen gallery
  or the source maps `web/dist` also holds.)*
  The server sets the CSP; no inline script.
- **Bytes:** thumbnails, previews, meshes, slot textures and files are `/v1/assets/{id}/…` routes,
  async, streaming, single-range `Range` support, `ETag` from the content stamp. Agent callers
  pass the existing egress / byte-release gate; the UI caller does not (fixes U11; replaces the
  `lodestash://` scheme).
- **Events:** `GET /v1/events` (SSE): `changed {catalog_gen, jobs_gen, config_gen, origins[]}`
  and `status {engine status}`. Heartbeat every 15 s.
  - *As built (2026-11-19, P3 Task 3.3):* the adapter's own route (a stream, not a catalog
    operation), behind the same caller check; one stream for both callers — payloads are
    generations, origins and the status, nothing that names an operation. `status` is sent on
    connect and whenever `Engine::report()` changes (compared every 250 ms). The change bus gained
    the `config` domain (ADR-0016 amendment). A connection's queue holds 16 events; when it is full
    the feed ends rather than buffer. `GET /v1/status` is the catalog operation `get_status`
    (`Audience::Engine`: HTTP only, either caller, not on the allow-list). `X-Lodestash-Gen` is on
    every successful `Effect::Read` JSON answer (§4.3). (2026-11-23, plan
    [palette and drag-in](../plans/2026-11-23-v2-palette-dropin.md): the UI session's stream also
    carries `drop` — `{over, id}`, the window's drag-in, never a path; an agent's stream never does.)
- **System operations** (UI audience): pick folder/file, reveal in Explorer, open external URL.
  They run in-process via `rfd`/`opener`. With these, the UI needs no Tauri IPC at all. *(2026-11-23:)*
  what is dropped on the window is the shell's too — it hears the window's own drag-and-drop
  events and hands the paths to the engine (`Engine::take_drop`); the UI reads and answers the drop
  with `dropped_paths` / `answer_drop` (ENGINE-API §2), still with no IPC.

## 7. MCP server (`lodestash-mcp`)

- A standalone binary depending on `lodestash-protocol`, `rmcp`, an HTTP client and serde only.
- **Tools:** listed from `OPERATIONS` filtered to `Agent`; each tool's input schema is the spec's
  schema. A call fills the path template from the input, sends the rest as query or body, and
  relays the app's body and status as the tool result (`isError` on non-2xx). One generic
  implementation serves every tool.
- **Finding the app:** read `engine.json` on every call (an app restarted onto a new port is
  picked up). A handshake is an address only while the process it names (`pid`) is running —
  checked before the version and before anything is sent, because the request carries the token
  ([ADR-0024](../../decisions/ADR-0024-the-boundary-fails-closed.md)). If the file is missing,
  names a dead process, or its port refuses, launch the app with `--background` — binary from
  `LODESTASH_APP`, else a sibling `lodestash-desktop` next to the MCP binary, else `engine.json`'s
  last `exe` (only as an absolute local path to a file named `lodestash-desktop`) — and wait up to
  20 s for a handshake whose `api_version` is `v1`. Otherwise answer `app_unavailable`, or the
  retryable `app_starting` while an app this server started is still coming up: one launched app at
  a time.
- **Never retried.** A request that timed out after it was sent may still land (ADR-0011's rule
  stands).
- **Transport:** stdio first. Streamable HTTP on `127.0.0.1:4319` (the design's Settings → MCP card:
  endpoint, access token, allowed actions) is phase 3: the app's "Enable MCP server" toggle starts
  and stops `lodestash-mcp --http 4319` as a child process.
- The Unity plugin keeps talking to the app's `/v1` directly (`ENGINE-API.md` §5); it is not an
  MCP client.
- *As built (P8, 2026-11-22; [plan](../plans/2026-11-22-v2-p8-mcp-http.md)):* `lodestash-mcp --http [port]`
  serves the same tools over Streamable HTTP (MCP **2025-11-25**; rmcp's
  `transport-streamable-http-server`, stateless, JSON answers, no session) on `127.0.0.1` only.
  The access token comes from `LODESTASH_MCP_TOKEN` (≥ 32 visible ASCII characters, or the
  process exits before binding); every request passes `Host` (loopback name and this port, else
  421), `Origin` (absent or this server's own, else 403) and the bearer token (else 401) before
  rmcp sees it. It prints its endpoint, leaves when stdin closes, and forwards exactly as stdio
  does. The app's side came next, the same day
  ([plan](../plans/2026-11-22-v2-p8-mcp-settings.md)): the engine owns the child — it owns the
  config, the change feed and the token's operations — and the desktop hands it the binary beside
  the app and this process's handshake (`McpLaunch`). The token is the app's, kept until
  ↻ Regenerate, in the child's environment only. Then the card's ALLOWED ACTIONS
  ([plan](../plans/2026-11-22-v2-p8-mcp-allowed.md)): one switch per agent tool
  (`list_agent_tools` / `set_agent_tool`, the person's only) on the existing allow-list; a
  switched-off tool stays in `tools/list` and is refused `tool_disabled` on every transport.
- *As built (P4, 2026-11-16; `crates/lodestash-mcp/README.md`):*
  - **The app's REST answer is the tool's answer**: REST's containers (`{results}`, `{tags}`, …)
    and default limits; an `image/*` body is an image block; a non-2xx body is `isError` with the
    envelope. Input the operation's type refuses is `isError`/`invalid` and is not sent; an unknown
    tool name is a JSON-RPC error. `get_server_info` adds `mcp: {version, transport, handshake,
    port}`.
  - `LODESTASH_ENGINE_JSON` overrides the handshake path, and a launched app is given it (today's
    desktop ignores it). `LODESTASH_APP`, when set, is the only candidate — it never falls through
    to another binary. Ready means a `v1` handshake whose port accepts a connection; an app that
    exits with a failure before publishing is reported at once instead of after 20 s.
  - The launch is detached: no stdio, its own process group, and outside the host's job object
    where Windows allows breakaway. On Windows the server clears the inherit flag on its own stdio
    handles first, or the background app would hold the host's pipes open after the server exits.
  - *(2026-11-23, owner decision; [plan](../plans/2026-11-23-v2-policy-handoff.md).)* **The
    launched app's environment is cleared** and refilled from a short allow-list
    (`launch::inherited`): the system and user folder variables (on Windows `SystemRoot`,
    `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `TEMP`, …; elsewhere `HOME`, `TMPDIR`, the XDG
    folders, the locale, the display and session bus), Unity's `ASSETSTORE_CACHE_PATH`,
    `LODESTASH_*` but the HTTP access token — and the handshake path it is told to publish to.
    Nothing else of an agent host's environment reaches it: no `ORT_DYLIB_PATH` (it would choose
    the DLL the app loads), proxy, certificate or `WEBVIEW2_*` variable, and no `PATH`.
  - The `asset://{id}/file` resource stays, read through the `asset_file` operation's route (the
    resource summaries advertise; a resource is not a tool, so `Engine` audience is no barrier).
- *As built (boundary review, 2026-11-17; ADR-0024):*
  - **Liveness** is `OpenProcess` + `GetExitCodeProcess` on Windows and `kill(pid, 0)` on Linux and
    macOS — no new dependency. A pid this user cannot query is not the app and reads as dead. The
    same test applies to the handshake a launched app publishes, so a dead app's file is never
    mistaken for the new app's. A **live** app of another API version that answers is refused at
    once (launching would not help); a dead one's file is just stale.
  - **One launch.** The started process is remembered while it runs. A call that arrives meanwhile
    waits for that process's handshake for its own 20 s and then answers `app_starting`
    (`detail.sent: false`); a start that exits with a failure is reported to every call waiting on
    it. The app starts in its own directory, not the host's.
  - **Leaving.** The server exits within about a second of the host closing stdin, even with a
    call still waiting on the app (it used to wait out the call — up to 120 s).
  - **What a model reads** names files with the home directory shown as `~`: the handshake path in
    error `detail` and in `get_server_info`'s `mcp.handshake`, and binary paths in messages.

## 8. Desktop shell (`lodestash-desktop`)

- Tauri 2 with `tauri-plugin-single-instance` and `tauri-plugin-window-state`. No commands, no
  custom scheme, no IPC capabilities beyond the defaults.
- Startup: tracing → ORT path → parse flags → take single-instance → start engine (status
  `starting`) → bind server → open the window at the session URL. The window shows the engine
  status screen until `ready`, so a slow migration or a failure is visible, not a white window.
- Window minimum size equals the design floor (900×600, ADR-0009).
- The debug build starts Vite and points the window at it (Vite proxies `/v1` and `/session` to
  the engine), as `devserver.rs` does today.
- *As built (2026-11-19, P5;* [plan](../plans/2026-11-19-v2-p5-thin-shell.md)*):*
  - **No capability file at all**, and the window is created in code (`window.rs`), not declared
    in `tauri.conf.json`. Dependencies: `lodestash-engine`, `lodestash-api`, the two plugins, `rfd`.
  - **The window opens before the engine starts**, on the shell's own page (`shell/`, a Tauri
    asset; `landing::Notice`). That page — not the web UI — is the status screen for start-up:
    starting, migrating, `catalog_locked` (nothing is bound, the owner's handshake is left alone),
    any other failed start (served as `--serve` does, and shown), the API failing to bind
    (`api_unavailable`), a build with no UI (`ui_missing`). Once `ready` the window signs in at
    `/session?code=` and the status is the web UI's to show (`/v1/status`, the feed).
  - **Navigation** (`landing::Gate`): the shell's page and the origins the shell opened, compared
    by scheme, host and port; `window.open` is always denied.
  - **Single instance applies to the person's own profile.** A process under a `LODESTASH_*`
    location override is another app (`boot::Profile`): no single-instance, no remembered
    geometry, its own webview store — so a test or a fixture run can never focus the real window
    in place of opening. Two launches on one overridden catalog meet at the catalog lock.
    `LODESTASH_ENGINE_JSON` naming the platform's own `engine.json` is not an override (2026-11-23:
    `lodestash-mcp` always names the file it waits on, and the app it launched was otherwise never
    the person's).
  - **A normal launch while a `--background` instance runs** (§2) opens that instance's window
    *(owner decision and as built, 2026-11-23,
    [ADR-0034](../../decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md),
    [plan](../plans/2026-11-23-v2-policy-handoff.md))*. On the person's own profile `--background`
    runs a **windowless Tauri event loop holding the single-instance lock** (`background.rs`); the
    normal launch is a second instance, handed over by `tauri-plugin-single-instance` (the OS's
    channel — never the HTTP API, a bearer token or an MCP tool), and the background instance opens
    its window, mints its own one-time sign-in code for it in-process (`window::sign_in`) and stops
    its idle exit. A second headless launch is ignored (`window::on_second_launch`), in either
    instance. Under a location override, and on a Linux session with no display, `--background`
    stays headless as before and a normal launch beside it still meets `catalog_locked`; a private
    profile may name a lock of its own (`LODESTASH_INSTANCE_ID`) so a test can run the loop on a
    sandbox lock. Before this, the launch showed `catalog_locked`, and an agent's job waiting for
    approval could not be approved.
  - **Debug.** Vite is started *after* the server binds (it needs the engine's origin,
    `LODESTASH_ENGINE`), on `:5180`. The server's `Origin` rule is unchanged: the proxy applies it
    one hop out and only then presents a request as the engine's origin (`scripts/dev-proxy.mjs`).
    Only a Vite this process started is given the sign-in code; otherwise the window uses the
    UI the engine serves.
  - **Cost of the model, as predicted in §15:** the page's origin carries an ephemeral port, so
    browser storage does not survive a restart of the window (P5 plan, "Gaps").

## 9. The web UI (`web/`)

### 9.1 Layout

```
web/src/
  app/       Shell.svelte (CSS grid only), router, keymap (scope stack), overlay host
  api/       client.ts (fetch, error envelope, AbortSignal), generated.ts, events.ts, media.ts
  data/      query.svelte.ts (resource cache), resources/*, mutations.ts
  state/     view (route, query, filter, sort, density), selection, player, toasts, prefs
  ui/        primitives — the only place with visual CSS
  features/  asset, inspector, library, filters, quicklook, staging, jobs, tags, settings/*, traits,
             mapping, onboarding, import, viewer3d
  screens/   thin compositions, one per nav destination
  fixtures/  the prototype's data as typed values — what the specimen pages and tests render
  gallery/   the primitive sheet and the screen specimens the gate measures (gallery.html#…)
  styles/    tokens.css (imported from docs/design), reset, layers, breakpoints
```

### 9.2 Rules (enforced by lint or test, not by review)

1. **Server data lives in the resource cache only.** A resource is a key → `{data, error, status,
   gen}`; requests are deduplicated and stale responses discarded (AbortSignal + generation).
   Components never fetch, never keep a private copy, never bump a counter.
2. **Invalidation is driven by the change feed.** An SSE `changed` event invalidates the
   resources whose tag matches (catalog / jobs / config); active resources refetch. Mutations
   return the op id they created; undo targets that id, never the log head (fixes U4).
3. **Primitives own all visual CSS.** Screens and features carry grid placement only. Stylelint
   rejects colour, length, shadow, z-index, duration and opacity literals outside `tokens.css`.
4. **Interaction semantics:** real `<button>`/`<a>`/`<input>`; no `role="button"` on a div. One
   `Dialog` primitive owns scrim, Escape, focus trap, focus restore and `inert` on the
   background. One keymap with a scope stack; overlays push a scope, so shortcuts never act
   behind a modal (fixes U5). The asset grid is one tab stop with roving focus (fixes U6).
5. **Errors:** every API failure is a typed `ApiError`; one presentation policy (toast for
   transient, inline for form, blocking screen for engine status). No empty `catch`.
6. **Leaves emit intents.** Asset actions (favourite, trash, restore, identify, stage, export,
   import) live in one `features/asset/actions.ts` used by card, row, menu, inspector and keymap.

*As built (2026-11-19, P6 Tasks 6.6–6.7;* [plan](../plans/2026-11-16-v2-p6-web-foundation.md)*):*
rules 1, 2 and 5 are `web/src/api/client.ts` (`ApiError`, `policyFor` — plus `none` for a call the
caller aborted), `web/src/data/query.svelte.ts` (sequence + generation guards, a write's generation
as a floor) and `web/src/data/mutations.ts`; `scripts/design/check-imports.mjs` enforces "never
fetch" in `bun run web:check`. Beside §9.1's files: `api/wire.ts` (the input-to-request rule),
`data/live.ts` (the feed bound to the cache), and one `data/resources.ts`. *(P6 Task 6.8:)* the
app's one of each is `app/services.svelte.ts`; the Library's resources and writes are
`data/library.ts`; rule 6's actions can be blocked with a reason (`app/gaps.ts`) where the API
cannot carry one out, and `state/` has `toasts`, `player` and `prefs`.

### 9.3 Component library

Primitives: Button (primary, secondary, ghost, danger, link × sizes), IconButton, ToggleButton,
SegmentedControl, Tabs, Chip/TraitChip, Badge, Pill, Input, SearchField, Select, Checkbox,
Switch, Slider, Tooltip, Popover, Menu/ContextMenu (positioned by measurement), Dialog,
ConfirmDialog, Toast, Banner, EmptyState, ProgressBar, Spinner, Icon (typed names, one sprite,
`currentColor`), Kbd, Stat, SectionCard, ListRow, TreeRow, Toolbar.

Composites: AssetCard, AssetRow, AssetGrid (one page, roving focus — UI-SPEC §2's pagination
bounds what it renders, so it is not virtualised; the list view is), AssetContextMenu,
StatusGem, TypeMark, SizeTier, ImportedBadge, AudioTransport, Waveform, TagEditor, LinkedFiles,
CollectionsPicker, ComparePane, FilterBar, FilterPanel, StagingTray, JobTray, SourceRow,
ProjectSwitcher.

## 10. Design authority and the contract gate

### 10.1 One visual authority

`docs/design/Lodestash Prototype.dc.html` is the **only** visual authority. It is the three-way
merge of the two prototypes on the owner's canvas
(<https://claude.ai/artifact/R3t8jcVqrSz14THqSA9tJF>): the root page (Unity Assets, Unity import,
Add source) and the handoff page (Favorites), merged over their common 2026-07-14 base. The only
conflict, the nav list, resolves to the eleven rows `FEATURES.md` specifies. The file records its
provenance (source hashes) in `docs/design/PROVENANCE.md`; `scripts/design/import-canvas.mjs`
re-imports and re-merges when the canvas changes.

Behaviour stays owned by `UI-SPEC.md` / `FEATURES.md`. Where the prototype's *pixels* and a
spec's *behaviour* disagree, the one table `docs/design/DEVIATIONS.md` records the row (screen,
element, prototype, shipped, reason). An unrecorded difference is a gate failure. The precedence
chain in `docs/design/README.md` and the process in `ALIGNMENT-AUDIT.md` are retired.

### 10.2 Tokens from the prototype

`scripts/design/extract-contract.mjs` renders the prototype, walks every screen, and records the
vocabulary actually drawn: colours (with alpha), font families/sizes/weights/letter-spacing,
radii, spacing, shadows, durations. `docs/design/tokens.css` names every value in that
vocabulary; a check fails if the prototype draws a value with no token, or a token is unused.
Values the prototype uses once or twice are named, not snapped — consolidating them is a design
decision recorded in `DEVIATIONS.md`, not an implementer's.

### 10.3 The contract

For each screen and state (`library`, `library+inspector`, `library+filters`, `library+picks`,
`library+list`, `identify`, `favorites`, `collections`, `packages`, `unity`, `unity+import`,
`traits`, `stats`, `duplicates`, `trash`, `settings`, `onboarding`, `quicklook`,
`quicklook+sound`, `quicklook+image`, `staging`, `project-switcher`, `connect-wizard`) the
extractor records, for named anchors, the box (x, y, w, h), padding, gap, font, colours, border
and radius → `docs/design/contract.json`. Anchors are located in the prototype by structure and
text and in the app by `data-anchor`.

*As built (2026-11-30, V2-Q2;* [plan](../plans/2026-11-30-v2-robustness.md)*):* the extraction is
deterministic — two runs write identical files. The prototype runs on Playwright's clock, stopped
once its first screen is drawn and moved only by a state's own waits, so its timers (a toast's
dismissal, the watched-folder drop) fire at the same step on every run; its fonts are the
bundled bytes inline, never fetched; finite animations are finished in the task that measures.

### 10.4 The gate

`web/e2e/` runs Playwright in Chromium against `lodestash-desktop --serve` on the **fixture
catalog** (`tests/fixtures/`, built by a Rust helper with the prototype's 19 assets, packs,
statuses and libraries). Per screen/state it:

1. asserts each anchor's measured properties against the contract (±1 px geometry, exact colour
   and font) unless `DEVIATIONS.md` lists it;
2. compares a full-window screenshot against the app's own approved baseline (regression);
3. writes a side-by-side report (prototype | app | diff) for human review.

The suite never touches the user's catalog or config (`LODESTASH_CATALOG`, `LODESTASH_CONFIG_DIR`
point into a temp dir), never returns early, and fails a check that exceeds 5 s unless it
declares a longer budget (the existing CSV report per run is kept).

*As built (2026-11-19, P6 Task 6.8;* [plan](../plans/2026-11-16-v2-p6-web-foundation.md)*):*
`node web/e2e/gate.mjs --app` (`web/e2e/lib/app.mjs`). The fixture catalog is built by
`crates/lodestash-engine/fixture/fixture-catalog.rs` (a bin the gate runs, not `tests/fixtures/`).
Step 1 is built, with one addition: where real data cannot equal the prototype's (the engine's
order, fields no operation answers), the anchor is listed in the gate with the reason and checked
for everything else. It also checks behaviour through the change feed. Steps 2 and 3 — the
screenshot baseline and the side-by-side report — are not built.

## 11. Compatibility

- Existing catalogs open unchanged; v2 migrations are additive (indexes for P1; later a per-stage
  failure state for R8). A backup precedes every migration.
- `config.json` keeps its format; new fields default.
- `engine.json` gains `exe`; readers ignore unknown fields.
- `/v1` paths and shapes from `ENGINE-API.md` §2 are preserved; additions only.

## 12. Bugs this design fixes

| Review ID | Fixed by |
|---|---|
| S1 fresh install | §4.2 create-if-missing |
| S2 dead consent toggles | §4.5 typed Settings DTO from protocol |
| S3 Remove from Library errors | engine port of the op, regression test |
| B1, B2 move/rename | core `reconcile_moves` fix (repoint present set; one-to-one hash matching) |
| B3, B4, B5 in-pack previews, idle lane, audio tags | §4.6 AppraisePlan |
| B6, B7 failures recorded as done | §4.1 content stamp; per-stage failure state (phase 8, ADR-0028) |
| B8 IPv6/underscore producer | canonical producer id in `lodestash-ai` |
| B11 `./` archives | ingest path normalisation |
| B12 config loss | §4.5 |
| B13 non-atomic project registration, undo-trash | core transactions; record changed ids |
| B14 unpinned downloads | SHA-256 pins + read timeouts in the model manager |
| B15 lexical delete fence | canonicalise before `starts_with`; refuse in-pack rows |
| P1 quadratic crawl | index migration |
| U1–U7 | §9.2 rules 1–4 |
| U8 | §4.5 secrets write-only |
| U9 | §4.1 supervised writer |
| U10 | §8 single instance + §4.2 lock |
| U11 | §6 bytes |
| R6 UI-thread IPC | §2/§6: the UI talks async HTTP |

B9 (zero vectors) is fixed in phase 8 with R8. (B3, in-pack preview re-inflation, was planned for
phase 8 and is fixed with the plan — §4.6.)

*As built (P8 engine half, 2026-11-21; [plan](../plans/2026-11-19-v2-p8-integrity.md)):* B6/R8
and B9 by per-stage failure state (M34, ADR-0028), B7 by the content stamp, B14 by digest pins on
every model file — and, since 2026-11-23, the ONNX Runtime from NuGet's package by its SHA-512 and
each DLL's SHA-256 — and B15 by
comparing resolved paths. MCP streamable HTTP: the transport and the app's toggle that runs it are
built (§7 *As built*, 2026-11-22); the SQL-backed read model is in progress (§4.3).

## 13. Phases

Detailed tasks are in the plan. Each phase ends green and committed.

| Phase | Outcome |
|---|---|
| P0 | Review, this spec, ADRs, plan, reconciled prototype, board cards, banners on superseded docs |
| P1 | Core hardening: reader/writer types, typed errors, migration lifecycle, indexes, B1/B2/B11/B13 |
| P2 | `lodestash-protocol` (catalog for today's 27 agent ops) and `lodestash-engine` (absorbs app, writer, read model, storage, media, domain half of ServerState); S1/S3/U8/U9, config, AppraisePlan |
| P3 | `lodestash-api` as an adapter: derived routes, UI session, request checks, SSE, bytes, static UI, system ops |
| P4 | `lodestash-mcp` standalone (stdio), auto-launch, forbidden-dependency test, end-to-end test with a real app on the fixture catalog |
| P5 | Thin Tauri shell; delete Tauri commands, `lodestash://`, old `ui/` (`--mcp` and `agent_bridge.rs` went with P4) |
| P6 | Web foundation: contract extractor, tokens, primitives, data layer, generated client, shell, fixture catalog, gate |
| P7 | Screens, in order: Library (+Inspector, Quick Look, staging, filters) → Identify → Favorites → Collections → Packages → Unity Assets (+import, add source) → Traits/Mapping → Stats → Duplicates → Trash → Settings → Onboarding → project switcher / Connect wizard |
| P8 | R8 failure state, B3/B6/B7/B9/B14/B15, SQL-backed read model, MCP streamable HTTP, doc reconciliation |

## 14. Out of scope

Godot and Unreal plugins; the Unity UPM plugin itself (its `/v1` contract is preserved);
moving library membership and blacklists from `config.json` into the catalog (worth doing, but
it is a schema and UX change of its own); a hosted inference provider.

## 15. Risks

- **The engine crate becomes the largest crate.** Accepted: it replaces three facades. Internal
  modules follow the areas in §4.1 so no file exceeds ~1,000 lines.
- **Serving the UI over loopback HTTP** adds auth and request checks the Tauri IPC model did not
  need. §6 is the full list; a security review runs on P3.
- **The snapshot read model** kept whole-library memory and rebuild cost until P8 (measured at
  100k assets: ~0.4 s and ~97 MB per rebuild). *Retired in P8* (§4.3 *As built*): reads are SQL
  with nothing held. *And step 8 (2026-11-23):* a Library page is ordered and cut in SQL over a
  stored name key (M41), so it costs about its own size; its total is exact to 10,000 and a
  lower bound past that (owner decision 2026-11-23).
- **Contract anchors located by text in the prototype** break if the canvas changes copy. The
  extractor fails loudly on a missing anchor; re-import is a deliberate step.
- **The app has no UI between P5 and the first P7 screen** on this branch. Acceptable on a branch;
  `main` is untouched.
