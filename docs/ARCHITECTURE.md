# Architecture

> Last reviewed: 2026-11-21 — rewritten for v2 as built on branch `rewrite/v2` (plan P8). The
> governing design is the [v2 architecture spec](superpowers/specs/2026-11-16-v2-architecture-design.md)
> ([ADR-0021](decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md),
> [ADR-0022](decisions/ADR-0022-mcp-is-a-standalone-thin-client.md)); this file is the overview of
> what that design produced. Where they disagree the spec wins and this file is the bug.

This document covers the system architecture, the component breakdown, the data flow, and the
**language/stack decision** with the alternatives that were considered.

Guiding purpose (from the project brief): a **local PC tool whose main job is to identify and
retrieve assets for use in Unity** (Unreal support planned for a later phase), using a
tagging/identification system as the means.

---

## 1. The language decision

### Decision: **a Rust core, a web UI in a Tauri 2 window, AI through ONNX Runtime / Ollama / HTTP.**

Everything that touches the catalog, the files or a model is Rust: the scanner and indexer, the
SQLite catalog and search, preview generation, AI orchestration, the loopback HTTP API and the MCP
server. The UI is a **Svelte 5 web client** (`web/`) of that API, shown in a Tauri 2 window
(WebView2 on Windows) or any browser ([ADR-0001](decisions/ADR-0001-tauri-svelte-shell.md),
[ADR-0021](decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md)).

### Why Rust for the core

- **Local-first packaging.** One native binary per deliverable, no language runtime to install —
  the decisive advantage over PyInstaller's native-DLL bundling.
- **Indexer performance.** Scanning, hashing (BLAKE3), thumbnailing and embedding 100k+ files is
  CPU/IO-bound work that runs on plain threads with no GIL.
- **The data layer is first-class.** `rusqlite` (bundled SQLite + FTS5), `notify` (watch), `blake3`.
- **The MCP SDK (`rmcp`) is mature.**

### Why the UI is a web client

The first shell was egui on the GPU; it was slow to iterate on and hard to hold to the design
tokens, and was replaced by Tauri + Svelte in 2026-08 (ADR-0001). That shell talked to Rust
through 108 Tauri commands and a custom `lodestash://` scheme — a second facade beside the HTTP
API, with its own shapes and refresh rules. v2 deleted both (plan P5): the UI calls the same `/v1`
operations as every agent, so it runs in the app's window, in a browser against
`lodestash-desktop --serve`, and in the design-contract gate alike
([ADR-0023](decisions/ADR-0023-one-visual-authority-and-a-contract-gate.md)). The cost is a
loopback server that must authenticate two kinds of caller (§3.6).

### Why AI does **not** force Python

- The discrete models (SigLIP 2 for image and 3D, CLAP for audio) export to **ONNX** and run
  through the Rust **`ort`** crate, which loads an ONNX Runtime library at run time
  (`lodestash_engine::models::apply_ort_dylib_env`, called first in
  `crates/lodestash-desktop/src/lib.rs`).
- **Local vision-LLM tagging** runs in **Ollama**, called over HTTP; the **cloud** tagger is any
  OpenAI-compatible endpoint, opt-in per modality (`crates/lodestash-ai/src/{ollama,openai}.rs`).

### The Python sidecar — designed, not built

Deep extraction of Unity-serialized assets (compiled bundles, native `Texture2D`/`Mesh`/`AudioClip`
blobs) was planned as a bundled, optional **UnityPy** child process. It does not exist: there is no
`sidecar/` and no code that spawns one. The common case never needed it — a `.unitypackage` is a
gzip+tar of GUID folders holding the original FBX/PNG/WAV plus YAML `.meta`, read in pure Rust
(`crates/lodestash-ingest/src/unitypackage.rs`). See [`INGESTION.md`](INGESTION.md).

### Alternatives considered

| Option | Strengths | Outcome |
|---|---|---|
| **egui/eframe, one GPU context for UI and 3D** | Viewport and UI share a device; no webview | Built, then retired (2026-08-07, ADR-0001): slow to style to the design |
| **Tauri (Rust) + web frontend** | Best UI styling and iteration; CSS tokens; the browser renders SVG, audio and WebGL | **Shipped** (ADR-0001); since v2 a pure `/v1` client (ADR-0021) |
| **Pure Python + PySide6 / Qt Quick 3D** | Rich ML and UnityPy in-process | Windows distribution is the persistent pain; at odds with "local-first single binary" |
| **Rust UI + Python ML core (PyO3)** | Reuse the Python ML ecosystem | Reintroduces the packaging problem; ONNX/Ollama cover the AI needs |
| **Pure Rust incl. Unity deep-parsing** | One language | The `unity-asset` crates are unproven across Unity versions — the reason a sidecar was planned |

---

## 2. System overview

Two deliverables, one data owner (v2 spec §2):

```
                 ┌──────────────────────────── lodestash-desktop (one process) ─────────────────────────┐
  Tauri window ──┤ shell: the window, single instance, --serve / --background, the start-up page        │
  (WebView2)     │   └─ starts ─▶ lodestash-api (axum, 127.0.0.1:<ephemeral port>)                      │
       │ HTTP    │                  ├─ /session?code=     the person's sign-in → session cookie          │
       └────────▶│                  ├─ /v1/*              operations (JSON) — cookie or bearer token     │
   (or a browser │                  ├─ /v1/events         change feed (SSE)                              │
    on --serve)  │                  ├─ /v1/assets/{id}/…  bytes: thumb, preview, mesh, slottex, file     │
                 │                  └─ everything else    the built web UI (web/dist)                    │
                 │                          │ calls (tokio blocking pool)                                │
                 │                          ▼                                                           │
                 │                  lodestash-engine — the only owner of the catalog                    │
                 │                    writer thread · readers · read model · jobs · change bus · config │
                 │                    uses lodestash-core / -ingest / -ai                               │
                 └──────────────────────────────────────────────────────────────────────────────────────┘
                          ▲ HTTP + bearer (engine.json)                ▲ HTTP + bearer (engine.json)
  MCP host ── stdio ──▶ lodestash-mcp (separate binary)          Unity editor plugin (UPM — not in
  (Codex, Claude Code)  protocol + HTTP client only;              this repo; its /v1 contract is kept)
                        launches the app with --background
                        when no app answers
```

**One operation catalog, many callers.** Every operation is declared once in `lodestash-protocol`
and implemented once by the engine. The HTTP routes, the MCP tools (the `Agent` operations) and
the web client's TypeScript types are derived from that declaration, so the agent surface is
**1:1 between MCP and REST by construction** ([`ENGINE-API.md`](ENGINE-API.md) §2). The UI, an MCP
host and the Unity plugin differ only in how they authenticate and which audiences they may call.

There is no separate daemon. The engine and the server live in the desktop process; with no
window they run headless (`--serve` for a person or a test, `--background` for an MCP host).

---

## 3. Components

### 3.1 `lodestash-core` — catalog storage and pure search

The schema, migrations and every SQL statement; pure search (`fusion.rs`, `vector.rs`,
`query.rs`). No UI, no HTTP, no threads of its own.

- **Catalog store** — SQLite (WAL) via `rusqlite`; relational tables + FTS5 in one file
  ([`DATA-MODEL.md`](DATA-MODEL.md)). **Readers cannot write by type:** `Catalog::open_reader`
  answers a `CatalogReader` (`crates/lodestash-core/src/catalog/reader.rs`), opened
  `SQLITE_OPEN_READ_ONLY` and exposing read methods only.
- **Search** — structural pre-filter → BM25 (FTS5) and vector KNN → Reciprocal Rank Fusion
  (`fusion::rrf_fuse`). The vectors are **not** in SQLite: a resident brute-force index per
  model (`vector::BruteForceIndex`, `catalog/snapshots.rs`), rebuilt when the model's generation
  (M30) moves. `sqlite-vec` was deferred on measurement; the `VectorIndex` trait is the seam an ANN
  index would replace.
- **Mapping library** — taxonomy + alias + priority rules → derived `asset_category`, keeping
  pinned manual assignments (`catalog/taxonomy.rs`).
- **Typed errors** — `CoreError` and `CoreError::kind()` (`not_found | invalid | conflict |
  unavailable | internal`), so no layer above parses a message (`error.rs`).

### 3.2 `lodestash-ingest` — paths in, data out

Crawling, format detection, `.unitypackage` reading (`unitypackage.rs` — the manifest, surgical
payload pulls), `.meta` harvesting, metrics, perceptual hashing, dependency extraction, the source
watch (`watch.rs`), thumbnails and previews — including a **CPU rasteriser** for 3D multiview
renders (`render3d.rs`; no GPU context). Detail in [`INGESTION.md`](INGESTION.md).

### 3.3 `lodestash-ai` — taggers and embedders

`Tagger` and `Embedder` traits with ONNX (SigLIP 2, CLAP, zero-shot tag heads), Ollama and
OpenAI-compatible cloud implementations, chosen per modality by config. Embeddings always run
locally. Outbound endpoints are parsed and checked before a byte leaves
([ADR-0020](decisions/ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md)). Detail
in [`AI-PIPELINE.md`](AI-PIPELINE.md).

### 3.4 `lodestash-protocol` — the operation catalog

Wire DTOs, the error envelope, the `engine.json` handshake and the `operations!` declaration
(`crates/lodestash-protocol/src/ops.rs`): for each operation its name, method, path, **audience**
(`Agent` — an MCP tool and a route; `Engine` — a route either caller may use, not a tool; `Ui` —
the person's session only), **effect** (`Read | Write | Job | Gated` — `Gated` parks an agent's
call on the person's approval; byte routes are flagged `bytes`) and input and output types. The macro generates `OPERATIONS`, the `Operations` trait (one method per operation —
a missing implementation does not compile) and `dispatch`. Its `protocol-schema` binary exports
`protocol.schema.json`, from which `web/src/api/generated.ts` is generated
(`scripts/gen-api-types.mjs`). No I/O; a test fails if SQLite, `axum` or `tokio` enters its tree.

### 3.5 `lodestash-engine` — the service

The only code that opens the catalog for writing (ADR-0021). `Engine::start` takes the catalog
lock, opens the config store, starts the writer, and reports a status
(`starting | migrating | ready | failed{code,message}`). It implements every operation
(`impl Operations for Engine`, `crates/lodestash-engine/src/ops/`, one module per area) and owns
the job registry, the change bus, the config store, the model manager, appraisal
(`appraise/` — the plan and one module per stage), the agent approval gate, the import queue and
the export sandbox. What only a desktop can do — reveal, open, the file dialogs, external links —
is a seam (`ops::Desktop`) the shell attaches; Delete reaches the OS recycle bin through another
(`recycle::RecycleBin`, [ADR-0027](decisions/ADR-0027-remove-and-delete.md)). Threads and
lifecycle in §5.

### 3.6 `lodestash-api` — the HTTP adapter

Loopback-only (`127.0.0.1`, ephemeral port). It owns only what an adapter owns: the bearer token,
the UI's one-time codes and sessions, the `Host`/`Origin`/CSRF checks, the change-feed stream, the
UI's files and the response mapping. The router is **derived** — one handler for every catalog
operation (`crates/lodestash-api/src/routes.rs`), input assembled from path + query or body and
read by the operation's input type; each call runs on tokio's blocking pool, since the runtime is
one thread and the engine is synchronous.

Two callers: an **agent** presents `Authorization: Bearer <token>` from the `engine.json`
handshake (the MCP server, the Unity plugin, a script) and passes the per-tool allow-list and the
approval gates; **the person** — the app's own web UI — signs in once at `/session?code=` for an
`HttpOnly; SameSite=Strict` cookie and is not gated as an agent. The full contract — handshake,
session, request checks, the static UI and its CSP — is [`ENGINE-API.md`](ENGINE-API.md) §1; the
routes, the feed and the bytes §2.

### 3.7 `lodestash-desktop` — the shell

A thin Tauri 2 shell: **no `#[tauri::command]`, no custom scheme, no capability file**
(`crates/lodestash-desktop/src/lib.rs`). Its window opens at once on the shell's own page
(`shell/`) — the start-up status screen — while the engine starts on another thread; once the
engine is ready and the server bound, it mints a one-time code in-process and navigates to
`<origin>/session?code=…`. It may navigate only to its own page and the origin it opened
(`landing::Gate`), and never opens a second window. Single instance and remembered geometry apply
to the person's own profile only; a process under a `LODESTASH_*` override is another app
(`boot::Profile`). `--serve` and `--background` run the same start with no window
(`headless.rs`); on the person's own profile `--background` does so under a windowless event loop
that holds the single-instance lock, and a normal launch wakes it into its window
(`background.rs`, [ADR-0034](decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md)). A debug build starts the Vite dev server of `web/` after the server binds and
loads the UI through its proxy (`devserver.rs`, `scripts/dev-proxy.mjs`). How to run it, the
modes and the overrides: [`crates/lodestash-desktop/README.md`](../crates/lodestash-desktop/README.md).

*Retired:* the egui crate (`lodestash-ui`, 2026-08-07); the first Svelte UI
(`crates/lodestash-desktop/ui`), its 108 Tauri commands and the `lodestash://` scheme (v2 P5,
[plan](superpowers/plans/2026-11-19-v2-p5-thin-shell.md)); `lodestash-app` (absorbed into the
engine, v2 Task 2.2); `lodestash-desktop --mcp` (now exits 2 with a pointer to `lodestash-mcp`).

### 3.8 `web/` — the UI

A Svelte 5 + TypeScript client of `/v1`, built by Vite and served by the app (embedded in a
release build). `main.ts` makes the services — the API client, the resource cache, mutations, the
toasts and the engine's status — and connects the change feed **before** anything mounts;
`App.svelte` draws the engine screen until the engine is `ready`, then the frame and its screens.
Layout and rules: v2 spec §9; the shell's behaviour: [`UI-SPEC.md`](UI-SPEC.md) §0. The rules that
matter architecturally (spec §9.2):

- Only `web/src/api/` calls `fetch` or opens an `EventSource` (`scripts/design/check-imports.mjs`).
- Server data lives in one resource cache (`data/query.svelte.ts`), invalidated by the change
  feed's generations (`data/live.ts`) — no refresh banner, no hand-bumped counters.
- Every failure is one `ApiError` type with one presentation policy (`api/client.ts`).
- Primitives (`ui/`) own all visual CSS; values are tokens from the prototype
  (`docs/design/tokens.css`), and the contract gate measures the screens against it (ADR-0023).

### 3.9 `lodestash-mcp` — the MCP server

A standalone binary (ADR-0022) that links the protocol, `rmcp` and an HTTP client — never
the catalog, SQLite, the engine or the app's server (`crates/lodestash-mcp/tests/deps.rs`). It
speaks stdio to a host that spawns it, or, with `--http [port]`, Streamable HTTP on `127.0.0.1`
behind a `Host`/`Origin`/bearer-token door (`src/http.rs`, `hyper` driving rmcp's service;
[plan](superpowers/plans/2026-11-22-v2-p8-mcp-http.md)) — the app's engine runs that mode as its
child when Settings → MCP is on (`lodestash-engine/src/mcp_server.rs`, the desktop's
`boot::mcp_launch`; [plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md)). Its tools are
the catalog's `Agent` operations; one generic handler turns a call into the operation's HTTP
request and relays the app's answer. It reads `engine.json` on every call, trusts it only while the
named process is alive, and launches the app with `--background` when none answers; it never
retries a request ([ADR-0024](decisions/ADR-0024-the-boundary-fails-closed.md)). Detail in
[`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2 and
[`crates/lodestash-mcp/README.md`](../crates/lodestash-mcp/README.md).

### 3.10 Engine plugins — not in this repo

- **Unity** (primary): a UPM C# package whose `EditorWindow` browses the catalog over `/v1` and
  drains the app's import queue on Unity's main thread. Out of scope for v2 (spec §14); its `/v1`
  contract is preserved ([`ENGINE-API.md`](ENGINE-API.md) §5).
- **Unreal** (planned, later): the same shape, a thin REST client.

---

## 4. Primary data flows

### 4.1 Add a library

```
Person adds a folder / Unity packages (add_source, import_packages)  → a job
  → crawl & detect (magic bytes); a .unitypackage's manifest is read, its entries minted as
    in-pack assets — bytes stay in the archive until something needs them (DATA-MODEL §7, M14)
  → .meta harvest (GUID, labels) → BLAKE3 hash (exact dedup) → rows on the writer (relational + FTS)
  → appraisal backlog marked: metrics, dependencies, previews, embeddings, tags
```

### 4.2 Find & retrieve (the main loop)

```
Query (text; Tags or AI search; facets)
  → structural pre-filter (media_type, status, library, pack, tags, collection)
  → BM25 (FTS5) ⊕ vector KNN (resident index) → RRF fuse
  → grid of cards (thumbnails over /v1/assets/{id}/thumb) → inspector, Quick Look
  → stage onto the project's tray (stage_assets) → "Import into the open project":
        UI / Unity panel / MCP import_to_project
          → engine resolves the dependency closure + dup-guard (import_record)
          → enqueue on the project's import queue → job_id
          → plugin drains the queue on Unity's MAIN THREAD (AssetDatabase) → acks path + GUID
          → engine writes import_record (provenance) → job done (get_job_status / the jobs tray)
     or "Export to a path": export_asset → dependency closure into a sandboxed folder
```

### 4.3 Tag / identify

```
One appraisal pass = one plan { scope, stages, budget, origin }   (AI-PIPELINE §2.2, ADR-0026)
  metrics → dependencies → previews            (no model; always, also in the background lane)
  → audio embed → audio tags                   (CLAP; the only stages that touch a clip's tags)
  → image/3D embed → tags                      (SigLIP; local ONNX/Ollama  OR  cloud, by consent)
  → promote                                    (status lifecycle, DATA-MODEL §8)
  each stage writes its result, or records its failure (ADR-0028) — never both, never a zero vector
  a result is stored only against the content stamp it was read from
  → mapping engine maps raw/AI tags → asset_category (skips pinned manual assignments)
```

A kick runs the plan under a job; the background lane runs the model-free stages inline and each
model stage as read-on-the-writer / compute-on-a-worker / store-on-the-writer
([ADR-0013](decisions/ADR-0013-inference-off-the-writer.md)). Every pass asks its job's Stop and
the person's Pause before each asset.

---

## 5. Concurrency & process model

- **The engine owns the catalog** (ADR-0021). `Engine::start`
  (`crates/lodestash-engine/src/engine.rs`) takes `<catalog>.lock` with `File::try_lock` — a second
  engine on the same catalog reports `catalog_locked` — before it opens the config, so only the
  lock holder writes the config
  ([ADR-0024](decisions/ADR-0024-the-boundary-fails-closed.md)). A missing catalog is created; an
  existing one is backed up before its first migration step and migrated inside
  `BEGIN IMMEDIATE`; a schema newer than the build is refused (DATA-MODEL §13). Start-up is a
  status, never an empty library: a read from an engine that is not `ready` is an error
  (`Engine::with_library_reader` → `ReadError::NotReady`, `unavailable`).
- **All writes funnel through one dedicated writer** (a thread owning the connection, fed by a
  channel; `crates/lodestash-engine/src/writer/`) — `rusqlite::Connection` is `!Sync` and SQLite
  serialises writes anyway, so there is no pool of writers
  ([ADR-0002](decisions/ADR-0002-single-writer-thread.md)). What is enforced: a reader cannot
  write (`CatalogReader` has no writing method), and a second process cannot open the catalog
  (the lock). Inside the engine that the writer thread alone holds the writing connection is
  still convention — `CatalogWriter` is an alias of `Catalog`
  (`crates/lodestash-core/src/catalog/reader.rs`).
  Commands arrive on a bounded inbox (`INBOX_CAPACITY`, 1024) and a caller waits at most
  `REPLY_TIMEOUT` (120 s): a command still queued then is **withdrawn** and answers `busy` (it will
  not run); one already running answers `busy` as *still running* (it will finish; do not resend).
  Every command runs under `catch_unwind`, so a panic answers `internal` and the thread keeps
  serving; whatever it had committed still moves the catalog generation.
- **Readers.** Read-only connections, each opened once the engine is `ready`: one behind the
  agents' operations (`Engine::with_reader`), one behind the Library's SQL reads
  (`Engine::with_library_reader`) — each under its own mutex. A panic while one is held poisons
  nothing: the next read takes the connection as it is.
- **The read model is SQL** (P8, [plan](superpowers/plans/2026-11-22-v2-p8-read-model.md);
  `lodestash_core::catalog::listing`, `lodestash_engine::read_sql`). One predicate defines the
  library's rows; every screen's read — the Library's pages and counts, the byte routes, asset
  detail, the tray, Delete's targets, collections, Packages, Duplicates, Stats, the tag graph,
  the libraries, storage, a rescan's known sizes — is queries over it, with the parts SQLite has
  no function for (the duplicate groups' union-find, a pack's folder tree, a search's full-text
  ranks) computed in Rust over narrow rows. The Library's page is SQL end to end: the name key it
  orders and searches by — a stem lowercased by Unicode's rules, which SQLite's `lower()` is not —
  is computed in Rust but stored (`asset.name_key`, M41) by every writer of a path, so the
  filters, the size and triangle buckets, the order and the page cut are SQL and a page in name
  order is read off an index (~0.1 ms at 100k assets); its total is exact up to 10,000 and a
  lower bound past it (`total_is_lower_bound`). A catalog from before M41 is backfilled by the
  writer in quiet seconds, and is ordered in Rust until it is. One read transaction per
  answer, nothing cached: a write costs the next read nothing, and no read waits for another.
  A read that needs a transaction of its own (an embedding snapshot's build, an analysis
  revision) joins the answer's rather than beginning a second, which SQLite refuses
  (`Catalog::read_txn`).
  A read that cannot be answered is an error, never an empty library. Every successful answer
  carries the generation it reflects (`X-Lodestash-Gen`, taken before the read). The snapshot
  this replaced — a copy of the whole catalog rebuilt on every generation (~0.4 s and ~97 MB at
  100k assets) — was deleted once each read was proven to answer what it answered; those answers
  are recorded and the reads held to them (`tests_read_sql.rs`, `tests/golden/read_model/`).
- **Work off the writer.** A scan's walk and hashing, extraction, embedding and tagging (local
  and cloud) compute off the writer thread and hand their result to it as one command. An
  embedding or tag result is stored only if the asset's content stamp — the primary file's hash,
  size and mtime — still matches what was read (`Catalog::stamp_is_current`); metrics,
  dependencies and previews read and write in one writer turn and need none (v2 spec §4.1).
  Heavy work is limited by the engine; extraction runs one pack at a time.
- **Change publication** ([ADR-0016](decisions/ADR-0016-coalesced-change-publication.md)): nothing
  is emitted from inside a write. A committed turn marks what it changed — `catalog` (tagged
  `user` / `agent` / `background`), `jobs`, `config` — and one publisher sends at most one event per
  250 ms window with a generation per domain (`Engine::subscribe`). `lodestash-api` streams it as
  `/v1/events` with the engine's status; the web cache invalidates by it.
- **One job registry** (`crates/lodestash-engine/src/jobs.rs`). Every long-running piece of work —
  a scan, an unpack, an identify pass, a model download, an export waiting for approval — is one
  job: a public id, kind, origin, progress, a state (`queued | running | awaiting_approval | done |
  failed | cancelled`) and, when it failed, why. The jobs tray and `get_job_status` are two views of
  it. A job is opened through a guard that ends it as failed if its work unwinds. In memory by
  design: a crash loses the queue, never the catalog.
- **The HTTP server** runs on its own thread with a one-thread tokio runtime; each operation runs on
  the blocking pool. `--background` measures idleness by open requests and event streams
  (`ServerState::idle_for`).
- **Idempotency**: derived artifacts (previews, embeddings, tags) are keyed by content and
  model; an unchanged asset is not recomputed, and a failed stage is not retried until its input
  changes or the person retries it.
- **Off-machine and out-of-process**: Ollama and the cloud tagger, both optional and behind
  interfaces; the cloud only under per-modality consent.

---

## 6. Repository layout

```
asset_viewer/
├─ crates/
│  ├─ lodestash-core/      # catalog storage, migrations, pure search (no UI, no HTTP)
│  ├─ lodestash-ingest/    # crawl, detect, .unitypackage, .meta, metrics, previews, watch
│  ├─ lodestash-ai/        # Tagger/Embedder traits + ONNX/Ollama/cloud implementations
│  ├─ lodestash-protocol/  # the operation catalog + wire DTOs + handshake (no I/O)
│  ├─ lodestash-engine/    # the service: writer, read model, jobs, config, models, appraise/, ops/
│  │                       #   fixture/fixture-catalog.rs — the gate's fixture catalog builder
│  ├─ lodestash-api/       # loopback HTTP adapter: derived routes, session, feed, bytes, static UI
│  ├─ lodestash-mcp/       # MCP server binary — a thin client of /v1 (ADR-0022)
│  └─ lodestash-desktop/   # the app: Tauri 2 window, --serve / --background; shell/ start-up page
├─ web/                    # the UI (Svelte 5): src/{api,data,state,ui,features,screens,app,gallery}
│                          #   e2e/gate.mjs — the design-contract gate
├─ scripts/                # dev.mjs, release.mjs (+ notices.mjs: the installer), dev-proxy.mjs, gen-api-types.mjs, check-docs/-board, design/
├─ tests/corpus/           # small, licence-clean regression samples
└─ docs/
```

`lodestash-core` stays UI- and server-free, and `lodestash-engine` never depends on `tauri`,
`axum` or `lodestash-api` (TECH-STACK §1): the shell and the API are adapters over the one
service, which is what keeps every caller on the same operations. A `lodestash-cli` is planned and
lands with its first command.
