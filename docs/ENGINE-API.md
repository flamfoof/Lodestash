# Engine API — the loopback HTTP/JSON contract

> Last reviewed: 2026-11-21 — §1 checked against the code on `rewrite/v2` (v2 plan P8); §2–§4 are
> kept as built by each operation's own change (P3, [P7 API ops](superpowers/plans/2026-11-19-v2-p7-api-ops.md),
> P8). Design rationale: [v2 spec](superpowers/specs/2026-11-16-v2-architecture-design.md) §5–§6.

The loopback HTTP/JSON API every client of the app speaks: the app's **own web UI** (a cookie
session), and with the bearer token the **MCP server** (`lodestash-mcp`), the **Unity editor
plugin** and any script. **The operations are declared once**, in `lodestash-protocol`'s catalog
(`OPERATIONS`); the engine implements each (`impl Operations for Engine`), the HTTP router and the
MCP tools are derived from that one list, and `crates/lodestash-protocol/protocol.schema.json` is
its export, from which the web client's types are generated (§2 "The routes are the catalog").

> **Relationship to MCP.** [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) is the **AI control plane** (for
> LLM clients that *reason* about which assets to pull). This doc is the **deterministic plane** (for
> the plugin and tooling that *execute* exact operations). Every MCP tool maps **1:1** onto an
> endpoint here (§2) — neither plane has an operation the other can't reach, so they can never drift.
> Plugins do **not** speak MCP; they speak this REST API.

[`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §5 states the security principles (loopback only, a
token, `Origin`/`Host` checks, sandboxed paths, server-side confirmation); §1 below is how this
server carries them out, and wins on any detail.

---

## 1. Lifecycle, the two callers & the handshake

The API is **loopback-only**. It runs inside the app process (`lodestash-desktop`), which owns
the engine; there is no separate daemon. One server, three paths:

| Path | What | Who may call |
|---|---|---|
| `/v1/…` | the operations (§2), the byte routes, the change feed | an **agent** (bearer token) or **the person** (session cookie) |
| `/session?code=` | the person's sign-in | anyone holding a one-time code |
| everything else | the app's own web UI (`web/dist`; `crates/lodestash-api/src/static_ui.rs`) | anyone — the page needs no credential to load, only to call `/v1` |

Every request, on all three, first passes the `Host`/`Origin` checks (item 4 below). The engine's
status (`GET /v1/status`) and the change feed (`GET /v1/events`) are routes like the others (§2).
There is no other channel: the app's window has no Tauri command and no custom scheme (the v1
`lodestash://` scheme and the 108 commands were deleted in v2 plan P5), and the MCP server is a
separate binary that calls these routes (ADR-0022) — `lodestash-desktop --mcp` only exits with a
pointer to it.

**How the app runs** (`crates/lodestash-desktop/src/{lib.rs,window.rs,headless.rs,boot.rs}`):

- **The window** (no flag; as built, v2 plan P5): the window opens at once on the shell's own page,
  the engine starts, the server binds, and the window goes to `/session?code=<a code minted
  in-process>` and lands on the UI. It is a client like any other — a cookie session over HTTP; the
  shell has no Tauri command and no custom scheme, and the window may navigate only to this origin.
  Until the engine is `ready` — starting, migrating, failed, the catalog held by another instance,
  the server unable to bind, a build with no UI — the window shows the shell's own page with the
  reason instead (`crates/lodestash-desktop/src/landing.rs`, `Notice`). On the person's own profile
  a second launch focuses the first window and exits before an engine starts
  (`tauri-plugin-single-instance`); a launch while a `--background` instance holds the catalog
  opens **that** instance's window, which mints its own sign-in code in-process — woken over the
  OS's single-instance channel only, never over this API
  ([ADR-0034](decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md)). A debug build loads the UI through the Vite dev server it starts itself, whose proxy
  applies the `Origin` rule below and then presents the request as this server's origin — the
  rule here is not relaxed (`scripts/dev-proxy.mjs`).
- **`--serve`**: engine + server, **no window**. It prints exactly one line to stdout,
  `http://127.0.0.1:<port>/session?code=<code>` — the person's way in — and exits on Ctrl-C or when
  its stdin closes. Logs go to stderr and the log file (below). (A release build is a Windows
  GUI-subsystem process: its stdout reaches a pipe or a redirect, not an interactive console.)
- **`--background`**: `--serve` without the line — what `lodestash-mcp` launches when no app
  answers. It exits after **30 minutes with no request and no open event stream**
  (`ServerState::idle_for`), or on Ctrl-C. On the person's own profile it holds the
  single-instance lock under a windowless event loop: a normal launch wakes it into its window,
  and from then on it has no idle exit — it ends when the window closes (ADR-0034).
- **Who acts on the desktop.** The folder and file dialogs, reveal, open and external links
  (`pick_folder`, `pick_file`, `reveal_asset`, `open_asset`, `open_external`, `open_app_place`, §2) are the shell's
  actions on the person's screen, and so is what is dropped on its window (`dropped_paths`,
  `answer_drop`: the shell hands the window's own drag-and-drop events to the engine —
  `Engine::drag_over`, `Engine::take_drop` — since the page has no IPC and a DOM drop has no path). A process **with a window** has them. A **window-less** one
  (`--serve`, `--background`) has them only as the person's own app; under any profile override
  (`LODESTASH_CATALOG`, `LODESTASH_CONFIG_DIR`, `LODESTASH_CACHE_DIR`, `LODESTASH_ENGINE_JSON`) it
  is a test, a gate run or a fixture, nobody is in front of it, and it has none: those
  operations answer `503 unavailable` and nothing is launched
  (`boot::acts_on_the_desktop` in `crates/lodestash-desktop/src/boot.rs`). Plain `--serve` and
  `--background` on the person's own profile keep them — the only caller is the person's own UI
  session, in their browser on this machine.
- A catalog another running instance holds (`catalog_locked`) is not served: a headless start
  exits with code 3 rather than write over that instance's handshake, and the window shows the
  reason on its own page and binds nothing. Any other start failure is served, so a client can
  read it (`GET /v1/status`); the window shows it too.
- A catalog that fails its integrity check (`catalog_damaged`;
  [ADR-0041](decisions/ADR-0041-daily-catalog-backups-and-an-integrity-check.md), DATA-MODEL §13)
  is served the same way, and the window signs in to the UI instead of showing its own page: the
  engine screen offers the newest good backup and the person restores it
  (`restore_catalog_backup`, §2). Until then no read is served and no write is taken.
- **Overrides** (tests, the web gate): `LODESTASH_CATALOG` (the catalog file),
  `LODESTASH_CONFIG_DIR` (a private config — its cloud key stays in its file and Delete uses a
  folder, never the OS keychain or recycle bin), `LODESTASH_CACHE_DIR`, `LODESTASH_ENGINE_JSON`
  (the handshake file), `LODESTASH_WEB_DIST` (the UI's files). A window started under any of the
  first four is not the person's app: it takes no single-instance lock, keeps no window geometry
  and stores its webview data under its own cache or config directory.
  **Models follow the profile.** The AI models are read from `<data>/Lodestash/models` only by
  the person's own profile. A process under `LODESTASH_CATALOG`, `LODESTASH_CONFIG_DIR` or
  `LODESTASH_CACHE_DIR` has **no** models — it neither loads, downloads into nor removes the real
  ones — unless `LODESTASH_MODELS_DIR` names a folder (which also works on its own, to keep
  models elsewhere). So a test's result never depends on what the machine has installed
  (`lodestash_engine::models::models_root_from`). The ONNX Runtime library is a program file, not
  profile data, and stays where it is. **So does the Unity Asset Store cache:** only the person's
  own profile looks for one (`ASSETSTORE_CACHE_PATH`, then where Unity keeps it); any other
  profile finds none (`unity_cache_candidates`, `sync_unity_cache`).
  **Logs follow the profile too** (release review M8, `crates/lodestash-log`). Every mode — and
  `lodestash-mcp` — writes a daily file besides stderr, `lodestash-app.<date>.log` /
  `lodestash-mcp.<date>.log`, the last seven of each kept, every line scrubbed of tokens, keys,
  the session cookie and the sign-in code, and a panic's message, location and backtrace recorded
  before the process ends. The person's own profile writes to `%LOCALAPPDATA%\Lodestash\logs`;
  `LODESTASH_LOGS_DIR` names another folder; otherwise a process under an override keeps its logs
  inside it (`<LODESTASH_CONFIG_DIR>/logs`, else `<LODESTASH_CACHE_DIR>/logs`) or, with only the
  catalog or the handshake overridden, keeps no file — never in the person's folder
  (`lodestash_log::logs_dir_from`). `lodestash-mcp` never logs to stdout, its MCP channel.

Startup sequence:

1. The app binds an HTTP listener to **`127.0.0.1:<port>`** (ephemeral port; never `0.0.0.0`).
2. It generates a **per-session bearer token** and writes a **handshake file** an agent client
   reads — to `LODESTASH_ENGINE_JSON` when set, else the platform path below:

   ```json
   // engine.json
   { "version": 1, "port": 51731, "token": "b3f1…", "pid": 8123, "api_version": "v1",
     "catalog_id": "e5406dff133f7c9196a15354e6dbbb71",
     "exe": "C:\\Program Files\\Lodestash\\lodestash-desktop.exe" }
   ```

   `catalog_id` names the catalog the app has open (M31, v1 plan S11). The v1 headless MCP server
   compared it with its own catalog before forwarding; the v2 `lodestash-mcp` has no catalog of its
   own and does not. An optional `exe` (v2 spec §6) names the app binary, which `lodestash-mcp`
   may launch again when the app is gone — its last resort, after `LODESTASH_APP` and the binary
   installed beside it, and only as an absolute local path to a file named `lodestash-desktop`
   ([ADR-0024](decisions/ADR-0024-the-boundary-fails-closed.md)). The app writes it from v2 plan
   Task 3.5 (`std::env::current_exe`), in every mode — the window, `--serve` and `--background`.

   Where the file is, and what it holds, are each stated once — `lodestash-protocol`'s
   `handshake_file` and `Handshake` — for the app that writes it and for `lodestash-mcp`, which
   reads it; neither restates the rule.

   | OS | Handshake file |
   |---|---|
   | **Windows** | `%LOCALAPPDATA%\Lodestash\engine.json` |
   | **macOS** | `~/Library/Application Support/Lodestash/engine.json` |
   | **Linux** | `~/.local/share/lodestash/engine.json` |

   The file is **rewritten each session** (token rotates) and removed on clean shutdown — by the
   process it names only, so an instance started since keeps its own (`remove_handshake`). A crash
   removes nothing, so a stale file (dead `pid`) **must** be ignored by clients: the port in it may
   by then belong to another program, and a request sent there hands over the token.
   `lodestash-mcp` checks that `pid` is a running process before the version and before it
   connects (ADR-0024).

   **Permissions, precisely** (`handshake.rs`): on Unix the file is `chmod 0600` after writing. On
   **Windows there is no explicit mode set** — the protection is the per-user ACL that
   `%LOCALAPPDATA%` already carries, which keeps other non-administrator users out of the profile.
   That is adequate, and it is not the same guarantee, so it is written down rather than implied by
   "user-only permissions": anything running **as this user** can read the token, and the loopback +
   `Origin` checks in §4 are what stand between that and a hostile local process.
3. An agent client reads `engine.json`, then sends every request with
   `Authorization: Bearer <token>` and a loopback `Host` (an `Origin`, if it sends one, must be
   the same loopback origin). The person signs in once through `/session` (below).
4. The server **validates `Host`, `Origin` and the caller** on every request (as built, v2 plan
   Task 3.2, `crates/lodestash-api/src/auth.rs`):
   - `Host` other than `127.0.0.1:<port>` or `localhost:<port>` — another name that resolves
     here (DNS rebinding), another port, none — → **`421 misdirected_request`**;
   - an `Origin` that is not this server's own origin as the request addressed it
     (`http://<Host>`) → **`403 forbidden_origin`**;
   - then, on `/v1`: `Authorization: Bearer <token>` is an **agent**; a bearer that is not the
     token is **`401 unauthorized`** whatever else is sent. Beside a valid bearer,
     `X-Lodestash-Destination-Token: <a destination's own token>` makes the agent **that agent
     destination** (`Caller::Destination`, [ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md)):
     its byte consent is that destination's alone (§8.2). A value that is not a token the engine
     holds now — replaced, revoked, its destination removed — is **`401 unauthorized`**, never
     read as an agent with no token of its own. Without a bearer, the UI's session cookie
     is **the person**; with neither, `401`. A cookie-authenticated request other than GET/HEAD
     must carry a (same-origin) `Origin`, else `403 forbidden_origin` (CSRF). Token, code and
     session comparisons are constant-time in the secret's length.

   **The UI's session.** The app mints a one-time code in-process (`ServerState::mint_ui_code`:
   60 s, single use — redeeming spends it, valid or not) and opens `GET /session?code=<code>`,
   which answers `303` to `/` with `Set-Cookie: lodestash_session=<244 random bits>; HttpOnly;
   SameSite=Strict; Path=/` (no `Max-Age`: good until the app exits), or `401 unauthorized` for a
   code that is unknown, used or expired. The cookie is never in a response body or a log line.
   **The person is not an agent:** no tool switch (§8.4) and no approval gate (§2) applies to a
   cookie caller, and bytes are theirs without any byte consent (§8.2); the UI's own operations
   (`Audience::Ui`) refuse a bearer caller, **`403 denied`**.

   **Who may call what** is the operation's audience in the catalog: `Agent` — an MCP tool and a
   route, either caller, agents through the tool switch; `Engine` — a route only, either caller,
   no tool switch (the plugin's import queue, `get_status`, the byte routes); `Ui` — a route
   only, the person only. **What an agent reads of the status** is redacted: `GET /v1/status` and
   the feed's `status` event name a set-aside config by its file name and write the home
   directory as `~` (`Engine::status_for`).

5. **The UI** is the built `web/dist`: embedded in a release build (`crates/lodestash-api/build.rs`,
   one `include_bytes!` per file), read from `web/dist` on disk in a debug build, and from
   `LODESTASH_WEB_DIST` in either when it is set (`UiSource::for_build`). A release embeds the
   app only: the design specimens (`gallery.html`, `assets/gallery-*`) and the source maps
   (`*.map`) that `web/dist` also holds are left out (`embed.rs`), so a release answers `404`
   for them; a debug build, reading the directory, serves them.
   A request path is percent-decoded and must be plain segments (no `.`/`..`, empty, backslash,
   drive or NUL), so it names only files under the UI's root. A path with no file and no extension
   is a client-side route and answers `index.html`; a missing file is `404`; a build with no UI is
   `503` saying so. Every UI answer carries a CSP — scripts only from this origin and never inline,
   nothing remote (inline styles allowed) — plus `nosniff`, `no-referrer` and `X-Frame-Options:
   DENY`.

> The stdio MCP server opens no network surface of its own; it is a client of this API and reads
> the token from `engine.json` like the plugin (v2 plan P4). Its optional Streamable-HTTP mode
> (`lodestash-mcp --http`, P8) listens on `127.0.0.1` with its own access token and the same
> `Host`/`Origin` rules as item 4 — [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2 — and is still a
> client of this API with this token. The app runs that mode as its own child when Settings → MCP
> is on, with its own access token in the child's environment and this process's handshake as
> `LODESTASH_ENGINE_JSON` (`mcp_server_status`, `reveal_mcp_token`, `regenerate_mcp_token` in §2;
> the person's own profile, or one whose config and handshake are both overridden — never a partial
> override). The agent destinations' own tokens (ADR-0044) go to the child the same way, in
> `LODESTASH_MCP_DESTINATION_TOKENS`; it admits a host holding one and forwards it with every
> request as `X-Lodestash-Destination-Token` (item 4). A stdio `lodestash-mcp` started with
> `LODESTASH_DESTINATION_TOKEN` sends that one with every request.

All endpoints are versioned under **`/v1/`**. Content type is `application/json` unless noted
(the byte routes stream bytes, §2).

---

## 2. Endpoint catalog — the operation catalog as routes

**The catalog is the source.** Every row below is an entry in `lodestash-protocol`'s `OPERATIONS`
(`crates/lodestash-protocol/src/ops.rs`) — name, method, path, audience, effect, input and output
types. The router, the MCP tool list and `protocol.schema.json` (the web client's generated types;
`cargo run -p lodestash-protocol --bin protocol-schema [-- --check]`) are derived from it; nothing
keeps a second list. The first table is the **agent surface**: each row is an MCP tool and a route
— the 1:1 invariant, by construction — described in [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2.
Rows marked "—" are `Engine` routes (no MCP tool); the second table is the UI's own. Mutating and
side-effecting routes are flagged; the server **confirms and sandboxes them regardless of client**
(§4).

| MCP tool | REST endpoint | Notes |
|---|---|---|
| `search_assets` | `GET /v1/search` | `q`, `limit`, and the §8.1 scope (`media_type`, `source_id`, `package_id`, repeated `tags`) applied before ranking |
| `semantic_search` | `GET /v1/search?mode=ai` | natural-language `q`; requires embeddings; same scope. `{results}`, each a summary with `match` — its fused score as a share of the first result's (1 for the first; relative, not a probability — IDENTIFICATION-AND-SEARCH §5B, ADR-0037); `search_assets`' results carry none. A neighbour under its space's floor (SigLIP 0.07; CLAP none) does not rank, so a search with nothing close and no word match answers `{results: []}` ([ADR-0038](decisions/ADR-0038-an-ai-search-can-find-nothing-close.md)) |
| `list_libraries` | `GET /v1/libraries` | libraries in id order, cursor-paged (§8.1) |
| `list_assets` | `GET /v1/assets` | walk one library — ordered keyset pages or a random sample (§8.1) |
| `get_assets` | `POST /v1/assets/read` | read-only: detail for 1–100 ids, unavailable ones listed (§8.1) |
| `find_similar` | `GET /v1/assets/{id}/similar` | `limit`; cosine over `vec_asset` ("more like this") |
| `get_asset` | `GET /v1/assets/{id}` | full **asset detail** (§3) |
| `get_asset_evidence` | `GET /v1/assets/{id}/evidence` | read-only; `kind` (`auto`\|`thumbnail`\|`model_views`\|`text`), `max_dimension` (512, ≤ 1024), `views` (1, ≤ 4, models only) → typed `AssetEvidence` manifest; `denied` without byte release; over MCP its `representations` arrive as image blocks (§8.2) |
| `get_asset_preview` | `GET /v1/assets/{id}/preview` | streams a rendered PNG (turntable, texture, waveform). Optional `kind` (`thumbnail`, the default, \| `model_views`), `view`, `views`, `max_dimension`: one of `get_asset_evidence`'s images, the same file (§8.2); with only `id` it answers as it always has |
| — `asset_file` | `GET /v1/assets/{id}/file` | streams the source bytes (the MCP `resource_link` target); an in-pack payload from its verified scratch copy, never an unpack |
| — `asset_thumb` | `GET /v1/assets/{id}/thumb` | the grid thumbnail: PNG (image, texture, sprite, material, sound's waveform); a model's traced preview as SVG |
| — `asset_mesh` | `GET /v1/assets/{id}/mesh` | a model's geometry as `LSM1` for the viewer, split by material slot; a material's is the shader ball, one mesh wearing slot 0. A model **still inside its pack** is read from its one payload — the verified surgical pull `asset_file` uses, never an unpack, nothing written to the workspace or the catalog — under a heavy-work slot (§8.2: `busy`, `deadline_exceeded`), recorded over 64 MiB `413 too_large` before the archive is opened, and parsed from memory as `package_entry_preview` parses a model entry (`mesh::load_untrusted_slotted`: no other file opened, ≤ 1,000,000 triangles); a pull the archive refuses answers its code (`archive_missing`, `source_changed`) |
| — `asset_slot_texture` | `GET /v1/assets/{id}/slottex/{slot}` | the PNG one material slot of a model is painted with; a material's slot 0 is its albedo (the texture its grid ball wears). A model on disk paints as its thumbnail does (its own texture, else the graph's); a model still inside its pack, and a material, from the graph alone — the resolved texture read where it is on disk, else pulled out of its pack as the model is (recorded over 32 MiB `413` before the archive is opened; decoded within 8192 px a side). A slot nothing paints is `404` ([designs 11](superpowers/plans/2026-11-30-v2-designs-11.md)) |

> **The byte routes** (v2 plan Task 3.4, `routes::file`). The five rows above (and the UI's
> `package_entry_preview`, `package_entry_mesh` and `package_entry_audio`, below) answer bytes, not
> JSON, and share one transport: the body is streamed from a file (generated media is cached by the
> engine, keyed on its source's stamp); no `Range` is `200` with the whole file; one
> `Range: bytes=…` range is `206` with `Content-Range` (`bytes=a-b`, `a-`, `-n`), one past the end
> `416`; several ranges, or an `If-Range` that does not match, get the whole file. `ETag` is the
> served file's stamp (path, length, mtime) and `If-None-Match` naming it is `304`. Every answer
> carries `X-Content-Type-Options: nosniff` and a `Content-Security-Policy` with `sandbox`, so an
> asset's SVG or HTML opened as a page cannot run as this origin. An agent passes the byte-release
> gate on each — the asset's modality consented to by every agent destination, under the master
> switch `mcp_bytes_enabled` (§8.2 "Byte release", ADR-0032), else `403 bytes_not_released` — and
> once more when the file is ready; the person does not. A
> **Removed** asset (the Trash, ADR-0027) is no longer listed, so to an agent with bytes released
> every byte route answers it `404 not_found`, as for an id that never existed; the person's
> Trash still draws it (`thumb`, `mesh`, `slottex`). The
> four rows marked "—" are `Engine`-audience: HTTP only, either caller, no tool switch.
| `list_tags` | `GET /v1/tags?prefix=` | typed: `{tags: [{namespace, value, count}]}` — live-asset counts, most used first; `limit` (default 500) |
| `add_tag` | `POST /v1/assets/{asset_id}/tags` | *mutating, approval-gated* for an agent → `202` job (kind `add_tag`, [ADR-0047](decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md)): a one-asset, one-tag `write_tags` (§8.3) — `append`, as `ai:<agent_producer_id>` (`409 producer_not_configured` while none is set, nothing parked), the asset's `annotation_revision` read at the request and checked at approval (changed since: the job fails, nothing written), previewed by `approval_preview`, re-checked against the allow-list at approval. The person's own call writes at once (`200 {changed}`), as `ai:legacy-agent`, never as the person (S05). Both are held to the vocabulary policy (§8.5, [ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md)): under `open` any in-schema term, under `controlled` and `extend_with_approval` a term that is not an applicable trait is `vocabulary_term_unknown` (422) and nothing is written or parked |
| `write_tags` | `POST /v1/tags/batch` | *mutating, approval-gated* → `202` job; attributed batch of tags + caption (§8.3); held to the vocabulary policy (§8.5); `vocabulary_revision` recommended — sent, a stale one is `vocabulary_conflict`; absent, it is still a valid request |
| `get_vocabulary` | `GET /v1/vocabulary` | read-only; typed `Vocabulary`: the traits, the taxonomy's categories, aliases and rules, paged together, one `revision` for the whole vocabulary, the `policy`, and `writable_namespaces` `{person, agent}` — the one list of the namespaces each author may write, which the web's tag editor reads (§8.5) |
| `review_tags` | `POST /v1/tags/review` | *mutating, approval-gated* → `202` job; accept/reject named AI associations with reasons (§8.5) |
| `propose_vocabulary_changes` | `POST /v1/vocabulary/proposals` | *mutating, approval-gated* → `202` job; new traits / taxonomy categories, all or none (§8.5) |
| `list_collections` | `GET /v1/collections` | typed: `{collections: [{id, name, is_staging, asset_count, preview}]}` — the named collections by name, then the active staging tray (`is_staging`); `asset_count` is live members; `preview` is the first five members in the order added (`id`, `name`, `media_type`, `preview_url`) |
| `apply_mapping` | `POST /v1/mapping/apply` | *mutating*; `{taxonomy_id}` — the whole taxonomy; there is no narrower scope → `{op_id: null, changed, gen, assigned, pinned_kept, unassigned, rules_applied, rules_skipped}`: assets a rule assigned (`changed` is the same number), assets whose pinned assignment was left alone, live assets no rule matched, rules evaluated, and enabled rules skipped because their match type (`regex`, `embedding_knn`) is not evaluated yet. Not undoable |
| `identify_asset` | `POST /v1/identify` | *long-running* → `job_id`; `{asset_ids}` — every tier the appraisal plan has for each asset (ADR-0026); a caller does not pick tiers. The assets are named, so their recorded stage failures are forgotten first and every stage tries them again (DATA-MODEL §8.1; `identify_backlog` forgets none). **An agent's run uses local models only** ([ADR-0047](decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md)): it never calls the cloud tagger, and while cloud tagging is configured it leaves the generic tag stage — and the assets queued for it — to the person's own run, as the idle lane does; the person's call (the UI session) tags through the cloud as an Identify-screen run does. While the person has paused identification (`pause_identify`) it is `409 conflict`; the job is cancellable (`cancel_job` ends the pass at its next asset) |
| `suggest_tags` | `GET /v1/assets/{id}/suggest-tags` | read-only tag proposals + confidences |
| `list_packages` | `GET /v1/packages` | every pack, unfiltered and unpaged |
| `unpack_package` | `POST /v1/packages/unpack` | *long-running* → returns `job_id` |
| `export_asset` | `POST /v1/export` | *side-effecting*; arbitrary **sandboxed** `dest_path`. Typed (`ExportJob`): the export's job — §3 `Job` — whose `result`, once `done`, is `{written, renamed, missing, in_pack, unreachable, dest_path, dependencies_included, requested_dependencies, dependencies_added}`. The two skip reasons are apart because their fixes differ: `in_pack` wants the pack extracted, `unreachable` wants the drive back; `missing` is their sum. **An export never writes over anything in the folder** (R22): a name already taken — by a file, a folder or a link, by a `.meta` of that name, or by another pick of the same run, compared without case — gives the copy the first free one, `Rock.png` → `Rock 1.png`, as a Level 1 import does (§5.7); each copy is written to a temp file and linked into place, which refuses a name taken meanwhile (the next free one is then tried). `renamed` counts the copies saved under another name (absent from an answer older than it: 0). The history records the name each copy was actually written under and what was written there, so `undo_export` removes exactly those files. An agent's export, once approved, runs the same copy |
| `import_to_project` | `POST /v1/import` | *side-effecting*; into a **registered project** (§5). Typed (`ImportAnswer`), one of three bodies: **started** — the job (§3 `Job`: `job_id`, `kind`, `state`, `summary`, `progress`, `result`, `error`, `detail`) plus `bridge` (`copy` — the engine copies it in, Level 1, §5.7; `plugin` — queued for a polling plugin, Level 2, §5.3), `pipeline_mismatch` when there is something to advise, `skipped_existing` / `overwriting` when assets were already in the project (§5.4; each absent when empty); **a choice to make** — `{job_id: null, existing: [ids], new: [ids]}` when asked with `existing: "ask"` and some are there; or **nothing to do** — `{job_id: null, imported_existing: [ids]}` (plus `pipeline_mismatch`) when every asset asked for is already in the project and none is replaced. Input `existing?`: `skip` (default) · `overwrite` · `ask` (§5.4). `import_staged` takes the same `existing?` and answers the same type |
| `register_project` | `POST /v1/projects/register` | the plugin announces the open editor, or the Connect wizard connects a folder (§5.1) → typed `{project_id, is_active}`. Optional `dest_subfolder` and `color` are set in the same transaction (as `update_project`: absent leaves, `""` clears; a bad one is `invalid_argument` and nothing is registered) |
| `list_projects` | `GET /v1/projects` | typed: `{projects: [{id, name, project_path, unity_version, pipeline, is_active, last_seen_at, color, dest_subfolder, staged, imported}]}`, active first. `staged` is the live assets in that project's own staging tray; `imported` the live assets that have an import record for it |
| `stage_asset` / `list_staged` / `import_staged` | `POST` / `GET /v1/stage`, `POST /v1/stage/import` | the shortlist (§6); `stage_asset` answers `{op_id: null, changed, gen}`; removing from it is the UI's (`unstage_assets`, `clear_stage`) |
| `get_job_status` | `GET /v1/jobs/{id}` | progress/result for long ops |
| `cancel_job` | `POST /v1/jobs/{id}/cancel` | idempotent; job flips to `cancelled` |
| `get_server_info` | `GET /v1/server-info` | app + schema + API version |
| — `get_status` | `GET /v1/status` | the engine's state — `{state: starting\|migrating\|ready\|failed, …, config_recovered, config_unreadable, catalog_damaged}` (`from`/`to` while migrating, `code`/`message` when failed; `catalog_damaged: {problems, backup: {file, kind, taken_at} \| null}` while the code is `catalog_damaged`, else `null`). Either caller; not a tool and not on the allow-list; answers while the library cannot be read |
| — (UI) `dismiss_config_recovered` | `POST /v1/status/dismiss-config-recovered` | the person has seen that the config was reset; answers the engine status. The UI session only (§1) |
| — (UI) `restore_catalog_backup` | `POST /v1/status/restore-catalog-backup` | `{file}` — the person restores a damaged catalog from the backup `get_status` offers: the damaged file is moved aside (never deleted), the backup is copied into place and opened. Refused (`restore_failed`) for a name that is not one of the catalog's good backups, and while the catalog is not damaged; answers the engine status once the restored file has opened (or with where it is, after 30 s), never the damaged one it replaced (R16). The UI session only (§1); [ADR-0041](decisions/ADR-0041-daily-catalog-backups-and-an-integrity-check.md) |
| — | `GET /v1/events` | the change feed (SSE) — below. Either caller; the adapter's own route, not a catalog operation |

**The UI's own operations** (`Audience::Ui`, v2 plan Task 3.6; the UI session only — a bearer
caller is `403 denied`; shapes in §3 "The Library's shapes"):

| Operation | REST endpoint | Notes |
|---|---|---|
| `query_assets` | `GET /v1/library/assets` | the grid: `text`, `mode` (`tags`\|`ai`), repeated `media_types`, `statuses` (`unidentified`\|`identified`\|`confirmed` or the lifecycle codes), `library_ids`, `tags`, `tri_buckets`, `sizes`; `package_id`, `collection_id`, `favorites`, `trash`, `failed` (only assets an appraisal stage failed on — a card's `failed_stages`); `folder` — the Folders view: only assets directly in that folder of the one library `library_ids` names (a `library_folders` path, `""` its top; `subtree: true` widens it to everything under the folder); a `folder` without exactly one library, or `subtree` without a `folder`, is `400`; `sort` = `default`\|`name`\|`size_desc`\|`size_asc`\|`tris` (each total, ties by name then id); `limit` (≤ 500), `cursor` → `{assets, total, total_is_lower_bound?, next_cursor, matches?}`. `matches` is present only on an AI ranking (`mode=ai`, and a model encoded `text` — the engine's one query encoder, `semantic_search`'s): each of `assets`' match in its order, its fused RRF score as a share of the best fused score of every row the query keeps (so the result's best is `1` on whichever page, and the match never rises down the default order), `null` for an asset only its name matched (IDENTIFICATION-AND-SEARCH §5B, [ADR-0037](decisions/ADR-0037-an-ai-match-is-a-share-of-the-best.md)); absent for a Tags search and for AI mode with no model, which ranks by name, and when the ranking placed none of the rows kept. AI mode holds each space to its floor as `semantic_search` does ([ADR-0038](decisions/ADR-0038-an-ai-search-can-find-nothing-close.md)): a neighbour under it is not close and is not kept, so nothing close and no word match is `total: 0`. An AI ranking is the UI's own order — the app asks it with no `sort` (UI-SPEC §2 item 2). `total` is every match, exactly — except that a page without `text` stops counting past 10,000 (owner decision 2026-11-23): it then answers `total: 10000` and `total_is_lower_bound: true` ("10,000+"), so a page costs about its own size however large the library. The field is omitted when the total is exact (every answer the shape had before), and a search's total is always exact. Exact counts per facet are `library_counts`'. Keyset paging: a page starts after the previous page's last place, so a write between pages repeats or skips nothing that was there; a cursor from another query is `400 invalid_cursor` |
| `library_folders` | `GET /v1/library/folders` | the Folders view's tree (UI-SPEC §2), one level at a time: `library_id` (absent: the top — every library holding a match, in id order, each as a node with `path: ""`) and `path` (a folder of that library, `/`-separated, as a node's `path`; absent or `""`: the library's top), `limit` (default 200, ≤ 1000), `offset`, and `query_assets`' facets read as it reads them (`text`, `mode`, `media_types`, `statuses`, `package_id`, `collection_id`, `tags`, `tri_buckets`, `sizes`, `favorites`, `failed`) → `{library_id, path, direct, recursive, folders: [{library_id, path, name, direct, recursive, has_children, folders}], total, next_offset}`. A folder's place is its asset's path in the library; an in-pack or extracted asset's is its path in the pack under a first segment that is the pack's name (DESIGN-GUIDELINES §7 "Browse views"). `direct` counts the matches directly in a folder, `recursive` those at or under it, `has_children` that a folder under it holds one, and `folders` how many folders directly under it do (a tile's `N folders`; at the top, a library's top-level folders — counted in the same scan, each folder once); a folder holding no match is not listed. Folders are in name order (Unicode-lowercased, then as written); `total` is the level's, and `next_offset` the `offset` of the rest (`null` when this answer ends it). **Bounded:** a level is one grouped SQL scan of the rows under it and answers one row per folder, never per asset (about 100 ms for the top of a 100,000-asset library in a release build, 20 ms for a leaf: the plan's *As built*). Its counts are always exact. An unknown library is `404`; a `path` with no `library_id`, or with an empty, `.` or `..` segment, is `400` |
| `library_counts` | `GET /v1/library/counts` | status, type, tab and library facets; favourites, Trash, staged, duplicate groups (exact, not kept) |
| `asset_detail` | `GET /v1/assets/{id}/detail` | the inspector's `AssetDetail` (a removed asset too; a deleted one is `404`) |
| `asset_material_maps` | `GET /v1/assets/{id}/maps` | a **material's** texture maps, for Quick Look's shader ball (UI-SPEC §14) → `MaterialMaps {asset_id, maps: [MaterialMap {property, texture, texture_id, state, albedo}]}` — every `uses_texture` binding it declares, in declaration order: `property` the material property it fills (`_BaseMap`, `_BumpMap`…; `null` when recorded without one), `texture` the texture's name when it resolves, else what the material declared (a GUID), `state` as `AssetLink.state` (`missing`: the catalog holds no such texture), and `albedo` on the one map the ball wears (`asset_slot_texture` slot 0; the viewer draws no other). The catalog only — no file is opened. Not a material, or no such asset: `404`. `Ui` audience ([designs 11](superpowers/plans/2026-11-30-v2-designs-11.md)) |
| `similar_assets` | `GET /v1/library/similar/{id}?limit=` | Find similar (UI-SPEC §2 item 8) and the inspector's SIMILAR IN YOUR HOARD (§13 item 8) → `{assets, embedded, scores}`: the live assets nearest the asset in its **own** embedding space (cosine over the resident snapshot, as `find_similar`), nearest first, itself left out, a removed asset never spending a slot, as the grid's `AssetSummary`s. **Bounded:** `limit` defaults to 50 and is held to 1–200. The asset's stored vector is the query, so no model has to be loaded. `embedded: false` — the asset has no embedding yet — answers `assets: []` for that reason, which the UI tells apart from "nothing close" (`embedded: true`, empty). `scores` is each asset's cosine similarity to it, in `assets`' order (1 is the same vector), drawn as a match % (2026-11-23). An unknown id is `404`. The UI's, not a tool: an agent's "more like this" is `find_similar`, which answers the agent summary and `[]` for both cases |
| `staging_tray` | `GET /v1/stage/tray` | the active project's tray in staged order, `{project, assets, closure: {files, missing}}` |
| `asset_waveform` | `GET /v1/assets/{id}/waveform?bars=` | a sound's normalised peaks and duration |
| `recent_ops` | `GET /v1/history?limit=` | `{undo, redo}` — op ids, kinds, times |
| `get_settings` / `update_settings` | `GET` / `PUT /v1/settings` | the `Settings` DTO; the PUT answers what is stored. Its agent byte consent (§8.2 "Byte release", 2026-11-23): `agent_destinations` `[{id, name, remote, visual_bytes, audio_bytes, carried_over}]` — always on a read; on a write absent keeps the list, a list replaces it (an empty or repeated `id` is a new destination the engine names; a `remote` one's `audio_bytes` is stored `false`; `carried_over` can be cleared, never raised; `own_token` is the engine's — a write neither raises nor clears it, only `regenerate_destination_token` / `revoke_destination_token` do (ADR-0044); an `id` that is not 1–32 of `A–Z a–z 0–9 - _` is a new destination; more than 16, or a name over 80 characters, is `400 invalid_argument`) — and the read-only `agent_bytes_released` (`visual`, `audio`; absent is neither). `Ui` only: an agent can neither read nor change consent |
| `list_traits` | `GET /v1/traits` | `{traits, tags}` — the trait vocabulary (name, namespace, scope, usage, colour, icon, `count`, `manual_count`, `ai_count`, `teach`), and under `tags` the tags in use that are not traits (what **promote** offers), most used first |
| `set_favorite` | `POST /v1/assets/favorite` | `{asset_ids, on}` |
| `trash_assets` / `restore_assets` | `POST /v1/assets/trash` / `…/restore` | the UI's **Remove** / **Restore** (ADR-0027); undoable |
| `delete_asset_files` | `POST /v1/assets/delete-files` | the UI's **Delete**: `{asset_ids, confirmed_paths}` → each file to the recycle bin, never unlinked; per file `deleted`/`refused`/`failed` with the reason; not undoable; never an agent operation (ADR-0027, DATA-MODEL §9) |
| `tag_assets` / `untag_assets` | `POST /v1/tags/assign` / `…/unassign` | one tag on many assets, as the person (`manual`); undoable |
| `collection_add` / `collection_remove` | `POST /v1/collections/{collection_id}/add` / `…/remove` | `{asset_ids}` |
| `create_collection` | `POST /v1/collections` | `{name}` → `{op_id, changed, gen, id, name}`; the name is trimmed, 1–80 characters (`422 invalid`) and not another collection's, case ignored (`409 conflict`); undoable by its `op_id` |
| `rename_collection` | `PUT /v1/collections/{collection_id}` | `{name}`, the same rule; an unknown id is `404`, a staging tray `422` |
| `identify_backlog` | `POST /v1/identify/backlog` | `{library_id?}` → `202` with a job (kind `identify`): one appraisal pass over everything unidentified, or over one library's backlog. The pass is bounded, so the job ends when the pass does, with `result.changed`; what is left is `identify_progress.remaining`. Asking again while that job waits or runs answers the same job. An unknown library is `404`; while identification is paused (`pause_identify`) it is `409 conflict` and starts nothing. The job is `cancellable`: its cancel ends the pass at the next asset, and the job ends `cancelled` |
| `identify_progress` | `GET /v1/identify/progress` | `{active, done, total, failed, remaining, libraries: [{id, name, remaining}], failed_assets, stage_failures: [{stage, kind, count}]}` — whether a requested pass is running, its counters, and the live unidentified assets in all and per library. `failed_assets` is how many live assets an appraisal stage has failed on and will not try again by itself (DATA-MODEL §8.1) — they are still in `remaining`; `stage_failures` is the same per stage and kind. (`failed` is older and narrower: assets the cloud tagger could not tag in the running pass). `paused`: the person paused identification in this session. `throughput_per_min`: assets appraised per minute over recent unpaused work, and `eta_seconds`: how long `remaining` would take at that rate, less the assets a stage has stopped on (`failed_assets`, and models with nothing to draw) — both `null` (**unknown**) until there is a basis: at least three assets over at least ten seconds of unpaused work in the last five minutes. Nothing is extrapolated, and pausing forgets what was measured |
| `pause_identify` | `POST /v1/identify/pause` | `{}` → `identify_progress`'s answer, `paused: true`. For this session only — in memory; a restart is not paused. While paused no model stage starts: a running pass stops at its next asset, a new `identify_backlog` or `identify_asset` is `409 conflict`, and the background lane measures (metrics, dependencies, previews, promotion) but identifies nothing. A backlog pass the pause cuts short is remembered. Pausing twice is pausing once |
| `resume_identify` | `POST /v1/identify/resume` | `{}` → `identify_progress`'s answer, `paused: false`. A backlog pass the pause cut short starts again as a new job (it queues behind the old one if that is still stopping). Resuming what is not paused changes nothing |
| `stage_failures` | `GET /v1/identify/failures` | `?stage=&limit=` (default 200, maximum 1000) → `{failed_assets, counts: [{stage, kind, count}], failures: [{asset_id, name, stage, kind, reason, attempts, failed_at}]}` — what appraisal failed on, newest first. `failed_assets` and `counts` are of every failure, not of the rows returned. `stage` is `metrics`\|`dependencies`\|`preview`\|`audio_embed`\|`audio_tags`\|`visual_embed`\|`tags`; `kind` is `unreachable`\|`unreadable`\|`failed`; an unknown stage is `400`. A model with nothing to draw (`nothing_to_draw`, DATA-MODEL §8.1) is not a failure: it is in neither the rows nor the counts, and a retry of `all` leaves it — it shows only in the asset's own `stage_failures`. `Ui`: a reason can name a path on the person's disk |
| `retry_failed_stages` | `POST /v1/identify/retry-failed` | `{asset_ids}` **or** `{all: true}`, with an optional `stage` → `{op_id: null, changed, gen}` — `changed` is the failure rows forgotten. It only forgets: the assets' queue flags were never cleared, so the next pass (`identify_backlog`, or the background lane) takes them up, and a file that still cannot be read fails again, once. Naming neither `asset_ids` nor `all`, an empty list, or both is `400` — an absent field never means "all" (ADR-0024). Not undoable |
| `set_confirmed` | `POST /v1/assets/confirm` | `{asset_ids, on}` → `{op_id, changed, gen}` — the one status a person sets (DATA-MODEL §8); `on: false` returns each asset to the status its appraisal earned. `changed` counts the assets whose state moved (one already in that state, or in the Trash, does not); **undoable** by `op_id` (`null` when nothing changed — nothing is logged). Never an agent operation: `confirmed` is the claim that a person looked |
| `set_appraise_focus` | `POST /v1/identify/focus` | `{visible?, filtered?}` → `{}` — where the person is looking (UI-SPEC §3): the asset ids on screen, in drawn order, then the rest of what they browse; the next appraisal turn's queues take them first, in that order, then everything else newest first. Each list is cut to 500; both empty is newest first again. **Order only**: no asset joins or leaves a queue, nothing is written, and it is held in memory (`Engine::set_appraise_focus`), not sent through the writer — browsing never waits behind a running pass. `Ui` audience: an agent does not steer the person's appraisal |
| `cloud_run_estimate` | `GET /v1/identify/cloud-estimate` | `{confirm, queued, calls, capped, endpoint, model}` (AI-PIPELINE §5.1) — `confirm` only when cloud tagging is configured at an endpoint not known to be free; `calls` is the queue under the per-run cap. Reads settings and counts a queue; sends nothing |
| `duplicate_groups` | `GET /v1/duplicates?kind=&dismissed=` | `kind` = `exact` (default: one content hash) \| `near` (perceptual hashes within 6 bits, over the first 4,000 hashed assets); `dismissed` = `hide` (default) \| `include` \| `only` — groups the person kept → `{groups: [{key, kind, reason, similarity, size_bytes, keeper_id, cross_pack, assets, dismissed}]}`. **`similarity`** is a near group's whole percent — its least alike member against the keeper, `100 × (64 − d) / 64` for `d` differing hash bits, rounded down ([IDENTIFICATION-AND-SEARCH](IDENTIFICATION-AND-SEARCH.md) §8) — and `null` for an exact group (optional in the schema, always sent); a near `reason` reads `perceptual hash · 96% similar · …`. Members are full `AssetSummary`s, keeper first — the highest status, then the earliest indexed; the group that would free the most comes first. A review queue: nothing resolves itself, and a removed asset leaves its group. An unknown `kind` or `dismissed` is `400` |
| `dismiss_duplicate_group` | `POST /v1/duplicates/dismiss` | *Keep both*: `{kind, key, asset_ids?, member_id?}` — a group as `duplicate_groups` showed it → `{op_id, changed, gen}`. The group is found by kind and key as it is **now** and remembered by its member set (DATA-MODEL §5, M36): it leaves the default list, the `library_counts` badge and `library_stats.duplicate_groups`; a copy joining it, or a member leaving, makes another group, listed again. **`member_id`** (a member, not the keeper) keeps just that member beside the keeper — the review's decision about the member shown of a larger group (UI-SPEC §5): remembered as the pair, the group is listed without it, and kept once no member is left beside the keeper (DATA-MODEL §5 "Keep one member"); the keeper is `400 invalid_argument`, a member not listed now `409`. `asset_ids`, when sent, must be exactly the group's members as listed now (a member kept apart is not listed). A group no longer there, or whose members are not the ones named, is `409 conflict` — it changed since it was shown — with the current members in `detail`. Keeping a kept group is `changed: 0`. Undoable (`op_id`) |
| `restore_duplicate_group` | `POST /v1/duplicates/restore` | `{kind, key, asset_ids?, member_id?}` → `{op_id, changed, gen}` — un-keep: the group is listed for review again, with every member kept apart in it (one op; `member_id`: that member's pair alone). Found as for `dismiss_duplicate_group`, with the same `409`; a group that was not kept is `changed: 0`. Undoable |
| `library_stats` | `GET /v1/library/stats` | the Stats overview over the live library: `total_assets`, `libraries`, `packs`, `bytes_total`, `triangles_total`, `duration_ms_total`, `models`, `identified`, `unidentified`, `by_type`, `by_pack` (the 12 heaviest packs **by id** — two packs that share a name are two rows — each `{package_id, name, count, bytes}`), `heaviest` (five `AssetSummary`s), `duplicate_groups` (exact groups the person has not kept), `heaviest_descriptions` (one per `heaviest` entry, in its order: the asset's `description` (DATA-MODEL §2) trimmed and cut to 160 characters, `null` where it has none — the line under its name; an `AssetSummary` carries no description), `most_triangles` (`{asset, triangles, percent}` — the live model with the most triangles, the lower id on a tie, as an `AssetSummary`, and its share of `triangles_total` in whole percent rounded half up — the insight "<model> alone is N% of all triangles in the library"; found in the same scan that sums the per-type figures; `null` when no live model has a triangle count). The last two are optional in the schema and always sent |
| `tag_graph` | `GET /v1/library/tag-graph` | `{tags: [{id, namespace, value, count}], links: [{a, b, weight}], dependency_edges: [{from, to, kind}], asset_count, link_count, unidentified, assets: [{id, name, media_type, tags}]}` (UI-SPEC §8.2). **`assets`** are the asset nodes: tagged live assets with their `media_type` and the `tags` (`TagNode.id`s) they carry — the asset↔tag edges. **Bounded:** at most 400 assets, those carrying the most tags first (then by id), and at most 24 tags each, the most used first (then by id); `asset_count` says how many there are in all, so `assets.length < asset_count` means some were left out. `dependency_edges` whose ends are both among `assets` can be drawn between them. A read that fails is an error, never an empty graph |
| `list_sources` | `GET /v1/sources` | `{sources: [{id, name, kind, root_path, state, watch_enabled, asset_count, last_seen_at, last_scanned_at, excludes}]}` — `state` is `available`\|`paused`\|`unavailable`; `excludes` is how many entries `list_source_excludes` has for it |
| `add_source` / `rescan_source` | `POST /v1/sources` `{path}` / `POST /v1/sources/{source_id}/rescan` | `202` with a job (kind `scan`): the folder is walked on the job's own thread and its records handed to the writer — one record for the crawl and its write. Incremental (a file known at the same size and time is not re-hashed), and it honours the config's exclusions **and** the library's own (below). `path` must be an absolute folder (`422 invalid`); a folder with nothing indexable ends the job `error` and adds no library. Asking again while it runs answers the same job. The job is cancellable: the walk hears the cancel at its next directory (or before its next file is hashed), and a cancelled scan writes nothing (INGESTION §1) |
| `refresh_source_health` | `POST /v1/sources/refresh` | re-derives every library's `state` from disk; a library whose folder is gone keeps every asset |
| `set_source_watch` | `PUT /v1/sources/{source_id}/watch` | `{watch}`; the derived `state` is refreshed in the same call |
| `list_source_excludes` / `add_source_exclude` / `remove_source_exclude` | `GET` / `POST` / `DELETE /v1/sources/{source_id}/excludes` | `{excludes: [{kind, value}]}`; a write takes `kind` (`folder`\|`asset`) and `value` (a path relative to the library's root; the DELETE takes them in the query). A scan skips what they name |
| `unity_cache_candidates` | `GET /v1/unity-cache/candidates` | `{candidates: [{path, packs}]}` — Asset Store cache folders that exist and are not libraries yet; a look, never a crawl |
| `sync_unity_cache` | `POST /v1/unity-cache/sync` | `202` with a `scan` job over every cache folder; `404` when there is none. Only the person's own profile looks where Unity keeps its cache — a process under a `LODESTASH_*` override looks nowhere (§1) |
| `package_overview` | `GET /v1/packages/overview` | `{packages: [{id, name, publisher, category, count, unidentified, bytes, triangles, by_type, pinned, keep_cached, package_path, archive_present, extracted, version?, license?, license_url?}]}` — counts are of the pack's own assets in the catalog (by pack id: two packs of one name are counted apart, as are their `package_tree` and `package_details`); `version`, `license` and `license_url` are what the pack states about itself (DATA-MODEL §7), absent when unknown. (`list_packages` stays the agents' shape) |
| `package_tree` | `GET /v1/packages/{package_id}/tree` | `{folders: [{path, name, depth, direct, recursive, has_children}]}` |
| `package_details` | `GET /v1/packages/{package_id}/details` | UI-SPEC §15's modal beyond the row → `{package_id, tags: [{tag, count}], heaviest, active_project, imported_to_active, imported_anywhere}`: the twelve tags most of its live assets carry (most used first, then by name), its three largest live assets as `AssetSummary`s, the active project's name (`null`: none) and how many of its live assets were imported there and into any project. `404` for an unknown pack |
| `sync_package` | `POST /v1/packages/{package_id}/sync` | a Unity card's **↻ Sync**: `202` with a job (kind `sync`, cancellable) that re-reads the pack's archive — **read only**; the archive and every original are never written — then records the entries it holds now, re-harvests what the pack says about itself (version, licence) and mints the in-pack assets that are new. Nothing is removed: an entry the archive no longer has keeps its asset and whatever was extracted. Result — typed in the catalog (`PackSynced`, §3 "A typed result") — `{entries, added, gone}`. An archive that is not there is `409 conflict` (Retarget… it first); an unknown pack `404`; asking again while it runs answers the same job |
| `package_entries` | `GET /v1/packages/{package_id}/entries?folder=&limit=&offset=` | UI-SPEC §0.2's pack browser: the entries recorded for the pack's archive (its manifest locators), one page → `{package_id, entries: [{guid, pathname, size_bytes, asset_id, extracted, media_type, width_px, height_px, duration_ms, color_space}], total, next_offset, folders}`, in pathname order (then GUID). `folder` is an `Assets/…` pathname prefix (absent: all). **Paging:** `limit` defaults to 500 and is held to 5000 whatever is asked; `offset` (default 0) skips that many; `total` counts the matches before either cut them, and `next_offset` is the `offset` of the next page — `null` on the last. A large pack is read a page at a time, or narrowed to one folder from `folders`. **`folders`** — sent on the first page only (no `offset`, or `0`; empty on later pages, which would repeat it) — is every folder at or under `folder` that holds a matching entry, in path order, as `package_tree`'s `{path, name, depth, direct, recursive, has_children}`, counting **entries** (`direct`: in it; `recursive`: at or under it); an entry at the archive's root or with no pathname is in none. `asset_id` is the live asset for the entry (`null` for one Lodestash does not classify); `extracted`, that its file is in the workspace; `media_type` (DATA-MODEL §2's enum) is its asset's type, else what its pathname's extension says as a scan classifies a file (`detect::by_extension`) — `null` for a file Lodestash does not catalogue (a script, a prefab, a `package.json`). `width_px` / `height_px` (a picture) and `duration_ms` (a sound) are its asset's once appraisal measured them, else what the entry's payload header said when the pack's manifest was read (DATA-MODEL §7, M43: PNG, JPEG, GIF, BMP, WebP, TIFF, PSD, DDS and — by its pathname — TGA; WAV, FLAC, Ogg Vorbis and Opus) — `null` otherwise. Listing reads nothing from the archive: those values are read in the manifest's own pass (discovery, ↻ Sync, or the idle lane's catch-up for a pack recorded before), which inflates every payload anyway; a payload's first 64 KiB are looked at as it streams past (an Ogg stream's last 64 KiB too), nothing is extracted or decoded. `color_space` (`srgb` \| `linear`, a picture) is what the entry's own `asset.meta` in the archive says, kept when the pack's manifest was read (DATA-MODEL §7, M40), else its asset's — `null` when not known. A pack whose entries were never recorded lists none — **↻ Sync** records them |
| `package_entry_preview` | `GET /v1/packages/{package_id}/entries/{guid}/preview` | a PNG thumbnail (512 px on its longer side) of one **image** or **model** entry of the pack's archive, read **before it is extracted** — streamed as the byte routes are (§2 "The byte routes"). Read only, and bounded by this build, **never by what the archive declares**: an entry recorded over 32 MiB is `413 too_large` before the archive is opened; the payload read is verified against its own tar header (`read_entry_payload`) and a mismatch — the archive replaced since it was read — is `409 conflict`, as is an archive that is not there; the decode refuses an image over 8192 px a side or 256 MiB of pixels before allocating it (`422 invalid`, as is bytes that are not a picture). **A model** (`.fbx`, `.obj`, `.glb` — not `.gltf`, whose buffers are other files) is drawn the way an extracted model's thumbnail is — collision hulls dropped, decimated to the person's preview-quality budget, one 3/4 hero view on a transparent background: recorded over 64 MiB it is `413` before the archive is opened; the payload is verified against its tar header as above; it is parsed **from memory only** (`mesh::load_untrusted`: no other file is opened — no `.mtl`, `.fbm` folder, texture or buffer it names; animation and embedded media skipped), with `ufbx`'s allocators held to 512 MiB each and more than 1,000,000 triangles refused before they are flattened (`413`); bytes that are not a model, or a model with no mesh, are `422`. The reads take a heavy-work slot (§8.2: `busy` when both are taken, `deadline_exceeded` past the deadline). Anything else — a prefab, a script or shader, a model in another format, a PSD — or an entry not recorded for the pack is `404`, its message saying why it has no picture; an entry whose locator a Sync cleared (no longer in the archive) is `409`. Cached in the preview cache, keyed on the archive's path, length and time and the entry's locator (a model's also on its proxy budget); nothing is extracted and no asset is minted |
| `package_entry_mesh` | `GET /v1/packages/{package_id}/entries/{guid}/mesh` | a **model** entry's geometry as `LSM1` for the pack browser's orbit view, read **before it is extracted** — the viewer's own format, split by material slot, streamed as the byte routes are. For an entry no asset stands for yet (a sealed pack's), which `asset_mesh` cannot name ([designs 14](superpowers/plans/2026-11-30-v2-designs-14.md) §3; `Ui`, REST only). Bounded **exactly as `asset_mesh`'s in-pack path** (§8.2 "The viewer reads through the same pull"): recorded over 64 MiB it is `413 too_large` before the archive is opened; the payload is the verified surgical pull (`pull_in_pack`: its tar header checked against the recorded GUID and size, the archive's identity in the scratch key — a replaced archive is `source_changed`, a missing one `archive_missing`) under a heavy-work slot (`busy`, `deadline_exceeded`); it is parsed from memory by `mesh::load_untrusted_slotted` (no other file opened, ≤ 1,000,000 triangles, 512 MiB per `ufbx` allocator) and sent whole up to 300,000 triangles, decimated past it. **Untextured:** a slot is painted from the catalog's graph, which only an asset has, so nothing names a texture for it. Bytes that are not a model, or hold no mesh, are `404` (as `asset_mesh` answers them); anything but an FBX, OBJ or GLB entry, or an entry not recorded for the pack, is `404` with why; an entry whose locator a Sync cleared `409`. Cached in the mesh cache on the pulled payload's stamp; nothing is extracted and no asset is minted |
| `package_entry_waveform` | `GET /v1/packages/{package_id}/entries/{guid}/waveform?bars=` | a **sound** entry's waveform, read **before it is extracted** → `Waveform` (`asset_waveform`'s `{peaks, duration_s}`; `bars` 16–2000, default 200). Bounded as `package_entry_preview` is — an entry recorded over 32 MiB is `413` before the archive is opened, the payload is verified against its own tar header (`409` when the archive was replaced or is gone) — and the decode **streams**: one peak per 64 frames is kept, never the samples, and a sound longer than 15 minutes (at the rate it states, held to 192 kHz) is refused as soon as the decode passes that point. Bytes that are not a sound are `422`; an entry that is not `audio` by its extension, or not recorded, `404`. Cached in the preview cache under the archive's stamp; an uncached read takes a heavy-work slot (§8.2); nothing extracted, nothing minted |
| `package_entry_audio` | `GET /v1/packages/{package_id}/entries/{guid}/audio` | a **sound** entry's own bytes, read **before it is extracted** — the pack browser's ▶ (UI-SPEC §4) — streamed as the byte routes are (§2 "The byte routes": `Range` → `206`, `ETag`), with the `Content-Type` of its extension (`audio/wav`, `audio/mpeg`, `audio/ogg`, `audio/flac`, `audio/mp4`, `audio/aiff`). Bounded as `package_entry_waveform` is: recorded over 32 MiB it is `413` before the archive is opened; the payload is verified against its own tar header (`409` when the archive was replaced or is gone, or the locator was cleared); under a heavy-work slot (§8.2). A gzip stream cannot seek, so the verified payload is written once into the preview cache under the archive's stamp and that copy is served — the archive is only read, nothing is extracted, no asset is minted, the catalog is not written. An entry that is not `audio` by its extension, or not recorded, is `404`. `Ui` audience: a bearer caller is `403` |
| `package_entry_hierarchy` | `GET /v1/packages/{package_id}/entries/{guid}/hierarchy` | a **prefab** entry's GameObject hierarchy, read from its Unity YAML **before it is extracted** — the pack browser's listing in the stage's place (UI-SPEC §4; plan [designs 9](superpowers/plans/2026-11-30-v2-designs-9.md)) → `PackEntryHierarchy {package_id, guid, nodes: [PrefabNode {depth, name, components, more_components, instance, source_guid}], total}`, depth-first in the file's own `m_Children` order. A node is a GameObject (`m_Name`, its components' Unity types in its own order, `Transform` / `RectTransform` left out; a `MonoBehaviour` named by its script's file stem where this pack holds the script, else `MonoBehaviour`) or a **nested prefab** (`instance: true`; named by its `m_Name` override, else its source's file stem when the source is in this pack — `source_guid` — else empty; its insides are in its source, which is not read). **Bounded by this build:** a prefab recorded over 16 MiB is `413` before the archive is opened; at most 500 nodes are answered and `total` counts them all; at most 12 components a node, the rest counted in `more_components`; a name is cut to 120 characters. A line scan of the YAML (no general parser; `stripped` stand-ins and wrapped flow mappings read as `deps` reads them) — nothing is evaluated, no script resolved past its name, no other prefab opened. A prefab in Unity's **binary** serialization, text that is not Unity YAML, or YAML with no GameObject is `422`, its message one plain line the pane shows as it is. Not a `.prefab`, or not recorded: `404`. The payload is verified against its own tar header (`409` when the archive was replaced or is gone); cached in the preview cache under the archive's stamp; an uncached read takes a heavy-work slot (§8.2); nothing extracted, nothing minted. `Ui` audience (designs 9 *Choices*: no agent tool names a pack's entries) |
| `package_entry_text` | `GET /v1/packages/{package_id}/entries/{guid}/text` | a **script, shader or text** entry's text, read **before it is extracted**, to be read — never compiled, run or evaluated → `PackEntryText {package_id, guid, language, text, lines, truncated, size_bytes}`. Which entries, by extension, and `language`: `.cs` C#, `.js` JavaScript, `.shader` `.hlsl` `.cginc` `.compute` `.glsl` `.shadergraph` `.shadersubgraph` shader, `.json` `.asmdef` `.asmref` `.inputactions` JSON, `.txt` text, `.md` Markdown, `.xml` `.uxml` XML, `.uss` USS, `.yaml` `.yml` YAML, `.csv` CSV; anything else `404`. **Bounded by this build:** only the first 256 KiB of the payload is inflated and read (`read_entry_head`, verified against the tar header as a whole read is), whatever the entry's size; past it `truncated: true` and `text` stops at its last whole line. Decoded as UTF-8 (its byte-order mark dropped; bytes that are not UTF-8 shown as `�`) or UTF-16 by its mark; line breaks as `\n`; a NUL in it says it is binary — `422`, one plain line. Cached under the archive's stamp; an uncached read takes a heavy-work slot; nothing extracted. `Ui` audience |
| `package_entry_dependencies` | `GET /v1/packages/{package_id}/entries/{guid}/dependencies` | what one entry needs from **its own archive** — the count beside ⇢ Add to project → `{package_id, guid, entries: [PackEntry], outside, complete}`. Read off the archive's Unity metadata: every GUID a YAML payload references (`.mat`, `.prefab`, `.asset`, `.controller`, `.anim` and Unity's other YAML formats) and those in a model's `.meta` (its `externalObjects` remaps), followed through the pack — `entries` are the pack's entries reached (the entry itself excluded), in pathname order, as `package_entries` lists them; `outside` counts GUIDs that are no entry of this pack (a shader, a script, Unity's or another pack's), not followed; Unity's built-in resources are not counted. A texture or a sound references nothing and is not read. **Bounded by this build:** one forward pass per level of references, at most 8; at most 512 entries read, a payload only up to 4 MiB, 64 MiB of text in all; a `.meta` only up to 64 KiB and only among the 4 members after its payload. Every payload read is verified against its own tar header (`409` when the archive was replaced or is gone). `complete: false` says a bound was reached or something could not be read (or, inside ⇢ Add to project's job, the job was cancelled part-way) — `entries` is then what was found. Unknown entry `404`. Cached per entry under the archive's stamp — never a cancelled walk; an uncached walk takes a heavy-work slot (§8.2). The archive is only read |
| `import_package_entries` | `POST /v1/packages/{package_id}/entries/import` | **⇢ Add to project** from the pack browser: `{guids, with_dependencies?, project_id?, dest_subfolder?}` (1–1000 recorded entries; `with_dependencies` defaults to `true`; the active project when `project_id` is absent) → `202` with a job (kind `add_to_project`, cancellable). Checked first: an unknown pack, entry or project is `404`, an archive that is not there `409 conflict`, no project at all `409 project_not_registered`, a bad `dest_subfolder` `422`. The job walks the entries' closure as `package_entry_dependencies` does, **extracts** what of it Lodestash catalogues and is not in the workspace yet — through `extract_package_entries`' own path (its job, kind `unpack`, in the pack's one-at-a-time queue; minting what had no asset) — then hands the assets to `import_to_project`'s import (the person's: not gated; its dup-guard, its queue for the Unity plugin, its ack that writes the import records and the undoable batch). Result — typed (`EntriesImported`, §3 "A typed result") — `{project_id, entries, extracted, queued, already_imported, import_job_id, not_importable, not_importable_guids, outside, complete}`: `import_job_id` is the import's own job (kind `import`, done when the plugin acks), `null` when the project had everything; `not_importable` names (by pathname, by GUID when the manifest named none) the entries the import cannot carry — nothing Lodestash catalogues, a prefab, a script, an animator — and `not_importable_guids` the same entries by `PackEntry.guid`, in the same order (optional in the schema, always sent): the pack browser marks their rows. An entry set with nothing importable ends `error`. The archive and the Unity Asset Store cache are only read |
| `extract_package_entries` | `POST /v1/packages/{package_id}/extract` | surgical extraction: `{guids}` (1–1000 of the pack's recorded entries) → `202` with a job (kind `unpack`) that pulls only those payloads into the workspace, in the same one-at-a-time queue as `unpack_package`. The archive is only read, and each payload's own tar header must confirm its catalogued locator (`<guid>/asset`, its size) before a byte is placed — a pack re-exported since its last Sync fails the job as source-changed ("Sync the pack") instead of placing another entry's bytes. The pack is **not** recorded as unpacked — a selection is not the whole of it.
 A GUID that is not a recorded entry is `404` (nothing is guessed); an archive that is not there is `409 conflict` |
| `set_package_pinned` / `set_package_keep_cached` | `PUT /v1/packages/{package_id}/pinned` / `…/keep-cached` | `{pinned}` / `{keep}` |
| `discover_packages` | `POST /v1/packages/discover` | `{path}` → `202` with a job (kind `discover`) that reads every `.unitypackage` under the folder. Nothing is written to the catalog; what it found, manifest locators included, is kept by the engine for this session |
| `discovered_packages` | `GET /v1/packages/discovered?path=` | `{path, packages: [{group, publisher, name, abs_path, size_bytes, version, assets, category, duplicate_of}]}` from that folder's last finished discovery; `404` when it has not been searched |
| `import_packages` | `POST /v1/packages/import` | `{path, packs: [{abs_path, name?, publisher?, category?}]}` — the named packs become pinned libraries in place (nothing copied or unpacked). Packs are named by archive path and their locators come from the engine's own discovery: a folder not searched, or a pack that search did not find, is `409 conflict` |
| `pick_file` | `POST /v1/system/pick-file` | `{title?, extensions?}` → `{path}` (`null`: cancelled); the native file dialog, owned by the app's window; `extensions` are letters and digits, no dot |
| `dropped_paths` | `GET /v1/system/drop` | drag-in (UI-SPEC §0.6): `{over, drop}` — `over` while files are dragged over the window; `drop` the one waiting for an answer, `null` when none: `{id, items: [{path, verdict, library}], more}`. The first 64 paths, in the order the shell gave them (`more` counts the rest, never added). `verdict` is judged when read, against the libraries there are: `add` (a folder that is no library and overlaps none), `library` (it is the library `library`), `inside` (inside the library `library`), `contains` (holds the library `library` — added, its assets would be listed twice), `file` (a library is a folder), `missing` (gone, unreadable, not absolute). Comparison is by path components, ignoring case on Windows. A later drop replaces one not answered. `503 unavailable` with no shell attached (§1 "Who acts on the desktop") |
| `answer_drop` | `POST /v1/system/drop/{id}` | `{add}` → `{jobs: [JobStatus]}`. `add: true`: every path whose verdict — judged again now — is `add` becomes a library through `add_source`'s scan, a job each (a folder with nothing indexable ends its job `error` and adds no library); `false`: the drop is forgotten. Either way nothing dropped is copied, moved or written to, and the drop is gone; an id that is not the waiting drop's is `409 conflict` and adds nothing. `503` with no shell |
| `upsert_trait` | `POST /v1/traits` | `{namespace?, value, scope?, usage?, teach?}` — creates a trait, or promotes a tag already in use (it keeps its assignments). `scope` is `any`\|`model`\|`sound`\|`image` |
| `update_trait` | `PUT /v1/traits/{trait_id}` | `{teach?, color?, icon?}` — only what is named; `""` clears a colour or icon. A colour is one of the six palette tokens or `#RRGGBB` (`422` otherwise: it is drawn into CSS) |
| `demote_trait` | `POST /v1/traits/{trait_id}/demote` | back to a plain tag; assets keep it |
| `list_taxonomies` / `get_taxonomy` | `GET /v1/taxonomies` / `GET /v1/taxonomies/{taxonomy_id}` | the mapping libraries (active first); one with its `categories` (`{id, label, path}`, by path) and its `rules` (`{id, category_id, category_path, match_type, pattern, priority, enabled}`, in the order they run) |
| `create_taxonomy` | `POST /v1/taxonomies` | `{name, activate?}`; a name is 1–80 characters and unique ignoring case |
| `set_active_taxonomy` / `delete_taxonomy` | `POST /v1/taxonomies/{taxonomy_id}/activate` / `DELETE /v1/taxonomies/{taxonomy_id}` | deleting takes its categories, rules and the assignments they made |
| `add_category` | `POST /v1/taxonomies/{taxonomy_id}/categories` | `{parent_id?, label}` — the path is the parent's plus the label, composed by the engine (a label has no `/`); a path already there is `409` |
| `rename_category` / `delete_category` | `PUT` / `DELETE /v1/categories/{category_id}` | `{label}` — the paths under it follow; deleting takes its subtree |
| `add_rule` / `delete_rule` | `POST /v1/taxonomies/{taxonomy_id}/rules` / `DELETE /v1/rules/{rule_id}` | `{category_id, match_type, pattern, priority?}` — `match_type` is `exact_tag`\|`alias`\|`media_type`\|`glob_path`\|`regex`\|`embedding_knn`, `priority` defaults to 100 (lower runs first). **An `exact_tag` pattern is the tag as the catalog stores it, `<namespace>:<value>`** (`tag.norm_name`, DATA-MODEL §4) — what `apply_mapping` compares it with, exactly. The engine stores it in that form: both halves normalised as a tag is (`Material:Metal_Plate` → `material:metal plate`), and a **bare value** given the namespace of the tag stored under that value — the most used one when several namespaces carry it, then by name — or `free` when none does (`rock` → `free:rock`). To match a value in every namespace, use an `alias` rule. A pattern with nothing left once normalised (`""`, `_`, `mood:`) is `422 invalid`. Other match types are stored as given. Deleting a rule removes the assignments it made; a pinned one stays. Apply with `apply_mapping` |
| `models_status` | `GET /v1/models` | `{device, models_dir, models: [{id, label, installed, size_mb, reindexing}]}` — `id` is `siglip`\|`clap`\|`ort`; `device` is what inference runs on (`cpu`: the only device this build uses). `reindexing` is how many assets the model's space still owes a vector or zero-shot tags while a re-index for it is under way — after a model change or its first install ([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md)) — else `null` (always for `ort`). A profile that is not the person's own has `models_dir: null` and nothing installed unless `LODESTASH_MODELS_DIR` names a folder (§1) |
| `download_model` | `POST /v1/models/download` | `{model}` → `202` with a job (kind `download`, cancellable) whose counters are bytes; an unknown model is `422`, a profile with nowhere to put it `503`. Every file is fetched from an immutable address and installed only if it is the pinned length and digest (AI-MODELS-BY-GPU "What the app itself downloads"); a job that met other bytes ends `error` saying so, with nothing installed. `ort` is Microsoft's NuGet package, pinned by its SHA-512 and each DLL's SHA-256 ([ADR-0030](decisions/ADR-0030-the-onnx-runtime-comes-from-nuget.md)), into the person's own profile only (another profile is `503`), and on win-x64 only — elsewhere the job's error says how to install it by hand. A verified runtime is bound in the running process and the embedders try again: no restart (R4); were another runtime already bound, the job ends `error` saying to restart |
| `remove_models` | `POST /v1/models/remove` | removes the SigLIP and CLAP folders, nothing beside them |
| `storage_usage` | `GET /v1/storage` | a look, never a sweep: `{preview_cache_bytes, preview_cache_files, reclaimable_bytes, reclaimable_files, reclaimable_folders, kept_folders, packs: [{id, name, package_path, keep_cached, files, archive_present}]}`. `503` when the engine cannot say what is still referenced — never an empty plan |
| `reclaim_workspace` | `POST /v1/storage/reclaim` | removes the extracted-pack folders no live asset resolves through → `{removed, freed_bytes, log}`. Re-planned on the writer in the turn that deletes; `409 conflict`, nothing removed, while a pack is extracting |
| `clear_preview_cache` | `POST /v1/storage/clear-previews` | `{removed}`; everything in the cache regenerates |
| `api_presets` | `GET /v1/settings/api-presets` | `{presets: [{label, base_url, model_hint, free}]}` — the list the budget guard itself reads |
| `test_tagger` | `POST /v1/settings/test-tagger` | one call to the **saved** cloud endpoint with a generated sample image (never one of the person's assets) → `{ok, endpoint, reply, error}`: the model's raw text, or the raw reason there is none. The key goes to the endpoint and is never in the answer |
| `relink_preview` / `relink_source` | `GET /v1/sources/{source_id}/relink-preview?path=` / `POST /v1/sources/{source_id}/relink` `{path}` | the preview answers `{matched, total}` — how many of the library's files the folder has, by relative path — and moves nothing. The relink is a rename, not a rescan: every asset keeps its id, tags and history; `state` is re-derived in the same call. `path` is an absolute folder that exists (`422`). Not undoable (`op_id: null`; DATA-MODEL §6.1 "A relink is not undoable") |
| `missing_files` | `GET /v1/sources/{source_id}/missing?limit=` | a library's assets whose files a scan could not find (`asset_file.missing`), loose and live, by path: `{source_id, total, files: [{asset_id, name, rel_path, media_type, size_bytes}]}` (limit default 50, at most 500). `SourceRow.missing` counts them. Unknown library `404` |
| `relink_asset_preview` / `relink_asset` | `GET /v1/assets/{asset_id}/relink-preview?path=` / `POST /v1/assets/{asset_id}/relink` `{path}` | one missing file pointed at where it is now (UI-SPEC §11.1 "Missing files"). `path` is absolute (`422`): the file, or a folder holding a file of the asset's file name. The preview answers `{verdict, ok, message, path, rel_path, other_id, other_name}` and writes nothing; the file is read (BLAKE3) as **heavy work** (§8.2: a slot, `busy` when both are taken, `deadline_exceeded` past the deadline while the read runs on) and the hash is kept by the file's path, length and modification time (the last 4,096 — enough for a folder relink's files), so a retry — and the `relink_asset` that follows a verdict — reads nothing again, and a file rewritten since is read afresh. `ok` — `same` (the bytes it was catalogued with, at a free path in its own library) or `absorbs` (that path is held by an untouched duplicate of the same bytes, whose row the relink removes, as DATA-MODEL §6.1 step 6) — or refused: `different`, `unverified` (never read), `held` (an asset with data of its own), `outside`, `other_library`, `not_found`, `not_missing`, `in_pack`, `trashed`, `library_unavailable`, each with its sentence. The relink judges again — the catalog's half once more in the writer's transaction — and writes only when `ok`; otherwise `409` with the message. A rename of one row, not a rescan: id, tags and history stay; nothing on disk moves. Not undoable (`op_id: null`), as `relink_source` — by design: [DATA-MODEL](DATA-MODEL.md) §6.1 "A relink is not undoable". Unknown asset `404` |
| `relink_folder_preview` / `relink_folder` | `GET /v1/sources/{source_id}/relink-folder-preview?from=&path=` / `POST /v1/sources/{source_id}/relink-folder` `{from, path}` | a sub-folder moved by hand inside its library (UI-SPEC §11.1 "Missing files"; [designs 12](superpowers/plans/2026-11-30-v2-designs-12.md) §2): every missing file under `from` (relative to the library's folder, `/`-separated, at any depth; `""` is the folder itself; `..` or `.` is `422`) is looked for at the same place under `path` (an absolute folder that exists, else `422`) and judged exactly as `relink_asset_preview` judges one — its bytes read as heavy work in **one** job for the folder (a retry answers from the kept hashes), then the catalog's half. The preview answers `{verdict, ok, message, rel_path, total, matched, absorbs, left: [{why, count}]}` and writes nothing: `matched` (at least one holds the bytes it was catalogued with) or `none`, `nothing_missing`, `outside`, `other_library`, `library_unavailable`; `left` says why the rest would stay missing — `different`, `not_found`, `held`, `unverified`, `not_missing`, `outside` — in that order. The relink judges again and writes the matching files in **one** writer transaction, each judged once more there; the rest stay missing, untouched. `changed` is the number relinked; nothing matching is `409` with the message. Each keeps its id, tags and history; nothing on disk moves; not undoable (`op_id: null`). Unknown library `404` |
| `retarget_preview` / `retarget_package` | `GET /v1/packages/{package_id}/retarget-preview?path=` / `POST /v1/packages/{package_id}/retarget` `{path}` | the preview reads the candidate archive's manifest and answers `{matched, total}` by GUID — reported, never a verdict (an updated pack reshuffles GUIDs). The archive is read on a worker, not on the request: the request waits at most 2 s and otherwise answers `busy` (429, "still being read — ask again"); the finished read is kept by the file's path, size and mtime (the last 8), so asking again answers at once, and a changed file is read afresh. Retargeting moves only the pack's path. `path` is an absolute file that exists (`422`) |
| `recent_imports` / `undo_import` | `GET /v1/history/imports?limit=&project_id=` / `POST /v1/history/imports/undo` `{batch_id}` | import runs into projects, newest first (`{batch_id, project_id, project_name, dest, file_count, imported_at}`; default 4, at most 50); with `project_id`, that project's runs only, and the limit counts them alone (an unknown id answers none). Undo sends the files that run copied into the project — each still exactly as it wrote it — to the **recycle bin**, and forgets their `import_record`s → `{op_id: null, changed, gen, refused, failed, kept, kept_changed, kept_unverified, kept_no_bin}` — `changed` is the **files it removed** (designs 9 B2: it was the records forgotten, which counted a file already gone twice and one deleted by a half-finished undo not at all); a file already gone is `refused`; catalog assets are untouched. **Originals are never removed** (V2-S1): a recorded file that resolves inside any library source root (a library registered over the project's own `Assets/`, say) or the Unity Asset Store cache is **kept** — with its `.meta` and its record, so the run stays listed — and counted in `kept`; it is the fence overwrite holds to (§5.4). **Nor is a file the person changed, nor anything for good** ([ADR-0046](decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md)): a file goes only while it is a regular file with the length and BLAKE3 the record kept (DATA-MODEL §9, M44), to Delete's recycle bin, never unlinked, its `.meta` after it; one that changed (`kept_changed`), one recorded before M44 (`kept_unverified`) and one on a volume with no recycle bin (`kept_no_bin`) stay — `.meta` and record with them. The `.meta` follows its file's verdict. The three are additive and default to 0. Source roots that cannot be read refuse the whole undo |
| `recent_exports` / `undo_export` | `GET /v1/history/exports?limit=` / `POST /v1/history/exports/undo` `{batch_id}` | exports to a folder (`{batch_id, dest_path, files, exported_at}`). Undo sends exactly the files the run recorded, under the folder it recorded, to the recycle bin (`changed` counts them, a file already gone among them — gone is what undo wanted); originals are never in scope — a file whose folder is now inside a library source root, or **resolves** (through a link) inside one or the Unity Asset Store cache, is kept with its record and counted in `kept`, as `undo_import`'s is — and a file that changed since the run wrote it, one recorded before M44 and one on a volume with no recycle bin are kept and counted as `undo_import`'s are (`kept_changed`, `kept_unverified`, `kept_no_bin`; ADR-0046) |
| `delete_collection` | `DELETE /v1/collections/{collection_id}` | the collection and its memberships; assets untouched; an unknown id is `404`, a staging tray `422`; not undoable |
| `ignore_link` / `restore_link` | `POST /v1/links/{link_id}/ignore` / `…/restore` | one dependency edge |
| `undo` / `redo` | `POST /v1/undo` / `/v1/redo` | `{op_id}` — that op, never "the newest" |
| `update_project` | `PUT /v1/projects/{project_id}` | `{color?, dest_subfolder?}` (`""` clears) → the project |
| — `ProjectFolder` | (shape) | `{name, path, unity, unity_version, pipeline, found_by}` — what a folder's own files say, never written to: `unity` is a `ProjectSettings/` folder; `unity_version` is `m_EditorVersion` in `ProjectSettings/ProjectVersion.txt` (`null` without one); `pipeline` is `hdrp` / `urp` when `Packages/manifest.json` lists that render-pipeline package, else `built_in`, `null` without a readable manifest — a package installed is not proof it is active, so the editor's own report (`register_project`) wins; `found_by` is `unity_hub` \| `beside_project` \| `library` \| `chosen` |
| `reveal_asset` / `open_asset` | `POST /v1/assets/{id}/reveal` / `…/open` | through the desktop shell; `503 unavailable` with none attached |
| `pick_folder` | `POST /v1/system/pick-folder` | the native folder dialog, owned by the app's window → `{path}` (`null`: cancelled); `503 unavailable` with no shell attached (§1 "Who acts on the desktop") |
| `project_candidates` | `GET /v1/projects/candidates` | the Connect wizard's step 1 (UI-SPEC §17): `{candidates: [ProjectFolder], searched}`, most likely first — Unity Hub's recent projects (its `projects-v1.json`, newest first), then folders beside the registered projects, then a library root that is a project or a project directly inside one. Only folders with a `ProjectSettings/`; registered projects and folders that are gone are left out; at most 30, and at most 200 entries of any one folder are looked at. **Read only.** An engine that is not the person's own profile (a `LODESTASH_*` override, a test, the gate's fixture) reads none of their Hub data or folders: `{candidates: [], searched: false}` |
| `inspect_project_folder` | `GET /v1/projects/inspect?path=` | a folder the person chose (step 2) → one `ProjectFolder`; `path` absolute (`422`), a folder that exists (`404`). Read under any profile: the path came from the person |
| `approve_job` / `deny_job` | `POST /v1/jobs/{job_id}/approve` / `…/deny` | the person's answer to a job in `awaiting_approval` (the tray's rows carry its `detail`) → the job. Approving starts the parked work; denying cancels it for good. A job that is not waiting is `409 conflict`, an unknown one `404 job_not_found`. **Never an agent operation**: a bearer holder would be approving its own request |
| `approval_preview` | `GET /v1/jobs/{job_id}/preview` | what a job in `awaiting_approval` would do (UI-SPEC §11.6b's prompt; R9, 2026-12-01) → `{job_id, kind, label, origin, asked_at_ms, producer, assets: [{asset_id, name, media_type, mode, tags: [{namespace, value, source, change, reason}], description: {before, after}?, other_tags, stale}], assets_total, vocabulary: [{kind, term, scope, teach, note, parent}], files: {action, destination, with_dependencies}?}`. Worked out from a **copy** of the parked request against what the catalog holds **now**, through a reader: `change` is `add` / `remove` / `keep` for the one source a `write_tags` writes as (`replace_producer` removes what it does not repeat) or a `review_tags` names (reject → remove, accept → keep, with its reason); `description` only when the caption would change; `other_tags` the associations of every other source, left alone; `stale` when the asset's annotation revision moved since the agent read it (or a review's target is gone), so approving would be refused. At most 100 assets listed (`assets_total` counts them all). **Applies nothing**: no writer command, no change to the job or the gate. Not waiting → `409 conflict`; unknown → `404 job_not_found`. `Ui` only, `Read` |
| `bridge_status` | `GET /v1/bridge` | `{live, port, token_set, tools_enabled, tools_total, bytes_released, agent_producer}` — what an agent or the Unity plugin can reach (`bytes_released`: some modality is released to agents, §8.2); the token itself is never in an answer |
| `mcp_server_status` | `GET /v1/settings/mcp` | the app's MCP server over HTTP (UI-SPEC §11.5): `{enabled, port, state, endpoint, error, token_kept, restart?}` — `state` `off`\|`starting`\|`listening`\|`restarting`\|`failed`\|`unavailable`, `error` why it failed or cannot run here (or, `restarting`, why it stopped), `token_kept` whether the access token survives a restart (the OS credential store) or is held for this run; `restart` (optional, 2026-11-23) the automatic restart under way after it stopped by itself — `{attempt, max_attempts, in_ms?}`, `in_ms` while it waits — absent once it has stayed up long enough or when none is under way. Its changes are announced as a `config_gen` on the feed. Never the token. Switched with `get_settings`/`update_settings`' `mcp_http_enabled` and `mcp_http_port` (absent keeps the port; outside 1024–65535 is `400 invalid_argument`). The same Settings carry `mcp_vocabulary_policy` (`open`\|`controlled`\|`extend_with_approval`, §8.5; absent keeps it, another word is `400`; a new config is `extend_with_approval`, one that predates the setting `open` — [ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md)), drawn as Settings → MODEL CONTEXT PROTOCOL's **Agent vocabulary** (UI-SPEC §11.5). And, since 2026-12-01 (R9), `agent_producer_id` — the producer §8.3's writes are credited to; `null` when none; absent keeps it, `""` clears it, any other value is trimmed and held to `agent_producer_problem` (1–64 of `A–Z a–z 0–9 . _ @ : + -`; never `legacy`, `legacy-agent`, `siglip-zeroshot`, `clap-zeroshot`, `filename` or an `ollama@…` / `openai-compatible@…` name — the app's own taggers', ADR-0017), else `400 invalid_argument`; drawn as **Agent producer** (UI-SPEC §11.5) |
| `reveal_mcp_token` | `POST /v1/settings/mcp/token` | `{token}` — the MCP server's access token, for the person to paste into a host; minted on first need, kept until regenerated. The only answer that carries it; refused to an agent twice over (`Ui` audience at the adapter, and the engine) — a bearer holder must not be able to open itself a second door |
| `regenerate_mcp_token` | `POST /v1/settings/mcp/token/regenerate` | a new token; a running server restarts on it and the old one is refused → `mcp_server_status`'s answer |
| `reveal_destination_token` | `POST /v1/settings/mcp/destinations/{destination_id}/token` | `{token}` — one agent destination's own access token ([ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md)), for the person to give that host; `404 not_found` for no such destination, or one with no token of its own. The only answer that carries it; refused to an agent twice over, as `reveal_mcp_token` |
| `regenerate_destination_token` | `POST /v1/settings/mcp/destinations/{destination_id}/token/regenerate` | gives the destination a token of its own (`lode-dst-` + 64 hex digits), or a new one in place of the old: its `own_token` is raised first, the token kept as the server's is (Credential Manager on the person's profile, memory elsewhere), a running server restarts to admit it, the old one is refused → `mcp_server_status`'s answer. `404 not_found` for no such destination. `Ui` only, refused to an agent in the engine too |
| `revoke_destination_token` | `DELETE /v1/settings/mcp/destinations/{destination_id}/token` | takes the destination's own token away: `own_token` cleared, the token forgotten and its credential deleted, a running server restarts without it; the host holding it is refused from then on, the destination and its consents stay → `mcp_server_status`'s answer. Removing a destination from `agent_destinations` does the same for its token. `Ui` only, refused to an agent in the engine too |
| `list_agent_tools` | `GET /v1/settings/mcp/tools` | ALLOWED ACTIONS (UI-SPEC §11.5): `{tools: [{name, summary, effect, enabled}]}` — every `Agent` operation in catalog order, its MCP description, its effect (`read`\|`write`\|`job`\|`gated`) and whether the per-tool allow-list (§8.4) lets an agent call it. A fresh profile has every tool on |
| `set_agent_tool` | `PUT /v1/settings/mcp/tools/{name}` | `{enabled}` (required) switches one tool → `list_agent_tools`' answer. Saved to `config.mcp_disabled_tools` inside the config store's own update (two switches flipped at once both land), announced as a `config_gen` on the feed, read by the gate from the next request on every agent transport. `name` is the path's, decoded, and must be an agent tool exactly as the catalog spells it (else `404 not_found`, nothing saved); a body's `name` is ignored. Refused to an agent twice over (`Ui` audience at the adapter, and the engine): an agent that could switch tools would set its own permissions |
| `list_jobs` | `GET /v1/jobs` | the jobs tray: `{active, recent}` — every unfinished job in start order and the last 20 finished, newest first. Each row: `job_id` (what `get_job_status` / `cancel_job` take), `kind`, `label`, `origin` (`user`\|`agent`\|`background`), `state` (as §3 `Job`: `error`, not `failed`), `done`/`total` (`total: 0` = not known; an `identify` job's `total` is the assets in its scope with identification work when the pass began, and `done` how many of those have none left — brought up to date after every asset a model stage stores, so it moves as the pass does; an `identify` or `appraise` job is `cancellable`, and its cancel ends the pass at the next asset), `cancellable`, and for a finished job `error`, `changed`, `finished_at` (Unix seconds). `finished_at_ms` is the same instant to the millisecond (`null` while it runs), and `started_at_ms` when the job was registered, Unix milliseconds — so two jobs that end within one second are told apart; `recent` is ordered by it. `Ui`, not an agent read: a label can name a folder on the person's disk |
| `set_active_project` | `POST /v1/projects/{project_id}/activate` | which project is active — nothing else about it changes (`register_project` again would overwrite version, pipeline and last-seen); the staging tray follows; an unknown id is `404` and changes nothing |
| `stage_assets` | `POST /v1/stage/add` | `{asset_ids}` into the active tray in one write, in the order given; `changed` is how many joined it (one already staged is not counted); an empty list is `400`. `stage_asset` is the one-asset agent operation |
| `unstage_assets` | `POST /v1/stage/remove` | `{asset_ids}` out of the active tray; `changed` is how many left it; an empty or absent list is `400` — it never means "all" |
| `clear_stage` | `DELETE /v1/stage` | the active tray emptied; `changed` is how many picks it held |
| `get_ui_prefs` / `update_ui_prefs` | `GET` / `PUT /v1/ui-prefs` | the window's view preferences `{inspector_width, layout: grid\|list\|folders, grid_size: compact\|cozy\|large, sort, page_size, folder: {library_id, path}, search_mode: tags\|ai, inspector_hidden}` (`sort` is `query_assets`' key; `page_size` is the pager's — what the Library passes as `query_assets`' `limit` — 100 until changed; `layout` is the view toggle's stop, and `folder` the Folders view's place — `library_id` `null` is the top; a path is kept `/`-separated with no `/` at either end, and one of more than 4,096 characters is kept as its library's top; `search_mode` is the search box's mode, last used — `tags` until changed, ADR-0029; `inspector_hidden` is the inspector's **Hide** — folded to its edge tab while nothing is selected — `false` until changed, card R28). The PUT takes any subset and changes only the fields it names (ADR-0024); a width is stored within 260–520 and a page size within 1–500 (that `limit`'s own bounds); an unknown field or value is `400`; it answers what is stored. Kept in the engine's config because the window's origin has a new port each launch and browser storage is per origin |
| `open_external` | `POST /v1/system/open-url` | `{url}` opened in the person's browser by the desktop shell. Only an absolute `http`/`https` URL with a host, no credentials and no whitespace, quote or backslash; anything else is `422 invalid` and the shell is never called; `503 unavailable` with no shell attached |
| `app_info` | `GET /v1/about` | Settings' ABOUT card (UI-SPEC §11.8; release review M9): `{version, build, api, schema, license, folders: [{place, path, exists}], notices, user_guide_url, release_notes_url}` — `version` the one version of every part (`1.0.0`, ADR-0039); `build` git's short hash the desktop was built from, `null` when unknown; `schema` the catalog's schema version, `null` while it cannot be read; `folders` the catalog's folder, the config's, the models folder and the log files' folder, in that order — `path` `null` where this profile has none (an engine not on the person's profile names no models folder of theirs; a process under a `LODESTASH_*` override with nowhere of its own keeps no log file), `exists` whether it is on disk; `notices` whether `THIRD-PARTY-NOTICES.txt` is beside the app's binary (an installed release; a `cargo` build has none); the two URLs are the repository's user guide and its GitHub Releases page, for `open_external`. Read from this process alone — **nothing is fetched or checked online** (ADR-0039 point 4) |
| `open_app_place` | `POST /v1/system/open-place` | `{place}` — `catalog` \| `config` \| `models` \| `logs` (the folder, in the file manager) or `notices` (the file, with its default application), through the desktop shell. The place is named and the engine resolves it; **no path is taken from the request**. A place this profile does not have, or that is not on disk, is `404 not_found` and the shell is never called; `503 unavailable` with no shell attached |

Every write answers `{op_id, changed, gen}` — the undo-log row it recorded (`null` when the write
is not undoable), the rows it changed, the catalog generation it committed at — except
`update_settings` (the stored `Settings`) and `delete_asset_files` (`{…, outcomes}`). `op_id` is an
integer. Favourite, collection, link, staging and active-project writes are not undoable
(`op_id: null`). `update_ui_prefs` answers the stored preferences.

**Stated limits of this slice:**
- **`tris` sorts most triangles first**; assets with no triangle count (everything but models,
  and models the metrics pass has not reached) come last, then by name and id.
- **`AssetDetail` has no `categories`** — the mapping library's assignments are not read into
  the detail yet; the field is absent, not empty.
- **`AssetDetail.links` are the asset's own edges only** (both directions, one level). A model's
  material's textures — the second level the inspector draws indented — are not listed; the UI
  reads the material's own detail for them.
- `default` sorts by search relevance when `text` is given, else it is `name`.

> **The change feed** (v2 plan Task 3.3, `crates/lodestash-api/src/events.rs`). Events:
> `status` — `GET /v1/status`'s body, first on connect and again whenever it changes;
> `changed` — `{catalog_gen, jobs_gen, config_gen, origins}`, at most one per 250 ms window
> (ADR-0016), `origins` ⊆ `user|agent|background`; `drop` — **the UI session's stream only** —
> `{over, id}`: a drag over the app's window, and the id of the drop waiting for `answer_drop`
> (`null`: none), first on connect when either is set and on every change, never a path; and a
> `: heartbeat` comment every 15 s (heartbeats missed while the process was stalled are skipped,
> never sent as a burst — R16). A payload names no operation, asset or setting — one stream
> serves both callers. **A slow
> consumer is dropped:** each connection has a 16-event queue, and when it is full (the client and
> the socket's buffers have stopped taking events) the stream ends instead of buffering; the client
> reconnects and re-reads.
>
> **Every JSON answer carries `X-Lodestash-Gen`.** On a read it is the catalog generation the
> read reflects — taken before the read runs, so the read sees at least every write committed by
> then, and a read after a `changed` event carries a generation at least the event's
> `catalog_gen`. A client compares the two to know whether what it shows is current. On a write
> (or a job it started) it is taken after the operation ran: the write is in every read at or
> past it. That is the floor for a write whose body is not `{op_id, changed, gen}` —
> `update_settings`, `update_project`, `update_ui_prefs` answer what is stored, and the header
> says where to re-read from. An error answer carries none.
>
> **Every operation is someone using the app — unless it says otherwise.** The engine's backlog
> lane hurries only while nobody has asked anything for 30 s
> ([ADR-0042](decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md),
> AI-PIPELINE §2), so a request the person did not make must not count. A client marks a read it
> makes only because a `changed` event said the catalog moved with **`X-Lodestash-Cause: feed`**
> (the web UI's resource cache does, `markFeed`); without it, every vector the lane stored would
> make the window re-read, and the re-read would slow the lane. `set_appraise_focus` (the
> Library's own report) and `import_queue` (the Unity plugin's heartbeat) never count. The header
> changes nothing else about the request.

`export` vs `import`: **`/v1/export`** writes a dependency closure to an arbitrary sandboxed path (no
editor needed); **`/v1/import`** routes into the **currently open** Unity project and triggers an
in-editor import (§5). Both reuse the **same dependency-closure resolution** described in
[`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §3.

> **The MCP server is a client of this table** ([ADR-0022](decisions/ADR-0022-mcp-is-a-standalone-thin-client.md),
> v2 plan P4; superseding ADR-0011's headless forwarder). `lodestash-mcp` sends **every** tool —
> reads included — as the one route in this table and relays the app's answer as the tool result:
> the body is the tool's structured content (REST's containers and default limits — there is no
> second MCP shape), an image body is an image block, and a non-2xx status is `isError` with the §4
> envelope. Job ids are the app's own; approvals park in the app's tray. `engine.json` is read again
> for every call and trusted only while the process it names is alive; with no app answering, the
> MCP server launches one (`--background`, up to 20 s per call, one app at a time) and otherwise
> answers `app_unavailable` — or `app_starting` while that app is still coming up. Nothing is
> retried. Details: [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2.

> **Two operations, one route.** `GET /v1/search` is `semantic_search` when the request's `mode`
> is `ai` and `search_assets` otherwise. The query is percent-decoded first and the **last** `mode`
> decides — for the dispatch *and* for the per-tool allow-list (§8.4), which ask one function
> (`routes::operation_for`, reading the operation catalog). They used to decide separately, and
> `?mode=%61i` ran semantic search under `search_assets`'s permission (fixed 2026-11-17, ADR-0024).

> **The routes are the catalog (v2 plan Task 3.1, 2026-11-19).** Every row above is an operation
> in `lodestash-protocol`'s `OPERATIONS`; the engine implements each (`impl Operations for Engine`,
> `crates/lodestash-engine/src/ops/`), and the router is generated from the list — one handler for
> every route (`crates/lodestash-api/src/routes.rs`). Its input is assembled the same way for all
> of them: path parameters plus the query (GET) or the JSON body (POST), one object, decoded into
> the operation's input type. A query value is read as the type the input schema gives its field —
> a number for an `integer`, `true`/`false` for a `boolean`, and **every** value of a repeated key
> for an `array` (so `tags=a` is a list of one); a repeated scalar keeps its last value, as v1 did.
> A query key the operation does not name is ignored. A body must be `application/json` (else `415
> unsupported_media_type`) and at most 2 MiB (else `413 resource_too_large`); an empty body is `{}`.
> A body that declares a length within that bound is **read before anything answers** — the caller
> check (`401`), the Host/Origin checks and the allow-list gate (`403 tool_disabled`) included — so
> an early refusal never closes a connection with the body still arriving (a TCP reset, which on
> macOS lost the answer to the client; `routes::read_body_first`, V2-S1).
> A job or gated operation answers `202` when it started a job (its answer carries `job_id`) and
> `200` otherwise — a replayed `write_tags`, an import the dup-guard emptied.
>
> **One job per piece of work.** `identify_asset` (kind `identify`) and `unpack_package` (kind
> `unpack`) answer with a job the writer then runs the work *under* — there is no second
> `appraise`/`extract` record — and it ends with the work's real outcome: an unpack is `done` when
> the pack is extracted (its `result` is `{changed}`), `error` with why when it is not, never `done`
> because the writer accepted it. A job queued behind another unpack is `queued` until its turn.

> **Parity scope.** "1:1" covers the **agent-facing** surface (`Agent` audience). The `Engine`
> routes — the byte routes other than the preview (`file` is the MCP `resource_link` target), the
> plugin transport `GET /v1/import-queue` + `POST /v1/import-queue/{req}/ack` (§5.3), `get_status`
> — and the UI's own operations are REST-only by design: plumbing and the person's own actions,
> not operations an LLM should call. No *agent* operation is missing from either plane.

> **Server-side confirmation (shipped).** `POST /v1/export` returns `202` with a job in state
> **`awaiting_approval`** — an extra state beyond the §3 set. Nothing is copied until the person at
> the desktop app approves the prompt; denial cancels the job permanently.
>
> The gate is **scoped to the agent plane**, which is the whole reason it exists: it is the person
> at the desktop app confirming what something *else* asked for. The desktop’s own **Export to
> folder** (UI-SPEC §16.2) therefore runs without it — that person is the one asking, and they said
> so by choosing a destination in a native folder dialog. Both paths share one implementation, so
> what an export copies cannot drift between them, and the **export sandbox below applies to both**:
> it protects the non-destructive invariant, not the agent boundary. This is
> [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §5 "confirm mutating ops server-side, don't rely
> solely on the client's human-in-the-loop", made literal. Clients must poll `GET /v1/jobs/{id}`
> and handle a job that never leaves `awaiting_approval`.
>
> **Export sandbox (shipped).** `dest_path` must be absolute, free of `..` (`400 path_traversal`),
> and outside every registered library source root (`400 forbidden_destination`) — the library is
> read-only by invariant, so an agent can never turn an export into a write into the user's own
> asset folders. The folder is judged where it **resolves** as well as how it is spelt, and the
> Unity Asset Store cache counts as a root (V2-S1): an export writes new files into the folder, so a
> link into a library, or the cache, is refused too — the message naming which (`inside a library
> source root` or `inside the Unity Asset Store cache`, designs 9 B1). The rule is a fence only while the roots are known: when they cannot be read the
> export is refused (`503 unavailable`, §4) on both paths, before a job exists. A failed roots
> query used to read as *no roots*, which admits every folder (fixed 2026-11-18).

> **The agent answers' known gaps** (the UI's typed shapes, §3, carry these fields today):
> `GET /v1/search?mode=ai` answers `501 ai_unavailable` **only while no embedding model is
> loaded** — with SigLIP/CLAP installed it runs the same RRF-fused hybrid search as the desktop
> grid. `AssetSummary.tags` **carries the asset's real tags since 2026-08-30** — it answered `[]`
> unconditionally while this note called it interim, so an agent that wrote a tag through
> `add_tag` read the asset back and saw none, which makes a write unverifiable from the plane that
> made it. Its `package` still carries `{id, name}` without `publisher`.
> `Package` is complete as of 2026-08-28 — `version`, `license`, `license_url`, `attribution` and
> `pipeline` all ship (the licence harvest, INGESTION §2). `license` is `null` only where the pack
> stated none **and** did not come from the Asset Store cache; `pipeline` is `null` where detection
> could not tell, which is not the same as `built_in`. `find_similar` answers `[]` for an
> asset with no embedding (an un-encoded library is not an error).
> `export` honours `with_dependencies` over the harvested relationship graph (DATA-MODEL §10) and
> reports `dependencies_included` plus `dependencies_added`; the graph carries material → texture
> (material YAML) and mesh → material (prefab bindings), so a model exports with its material and
> that material's textures. An asset outside a Unity project has no `.meta`, hence no GUID and no
> edges — it exports alone. `AssetDetail` extends the summary with `size_bytes`, `stats` and
> `dependencies` (the same closure an export would copy) — `description`, `files`, `collections`,
> `license` and `imported_in` arrive with the features that populate them. Clients should treat
> missing fields as "not known yet", never as "empty".

---

## 3. Canonical entity shapes (defined here, referenced by MCP)

These shapes are the **single source of truth** for both planes. The MCP doc references them rather
than redefining, so summaries/details never diverge.

```jsonc
// AssetSummary — search results, staging, queue payloads
{
  "id": 4821, "uuid": "…", "name": "Beaver_LowPoly",
  "media_type": "model_3d",            // model_3d | texture | audio | image | sprite | material | font
  "format": "fbx", "status": "identified",
  "package": { "id": 12, "name": "Forest Pack", "publisher": "AcmeArt" },
  "tags": ["animal", "lowpoly"],
  "preview_url": "/v1/assets/4821/preview",
  "file_url": "/v1/assets/4821/file"
}

// AssetDetail — get_asset; extends AssetSummary with:
{
  "description": "…",
  "stats": { "tris": 1240, "verts": 720, "materials": 2, "bones": 0 },  // modality-specific
  "files": [ { "role": "mesh", "rel_path": "…", "ext": "fbx", "size_bytes": 33012 } ],
  "collections": [ … ], "categories": ["Props/Animals"],
  "license": { "name": "Unity Asset Store EULA", "attribution": "AcmeArt", "url": "…" },
  "dependencies": { "count": 3, "asset_ids": [4822, 4823, 4824] },
  "imported_in": [ { "project_id": 2, "dest_path": "Assets/Wildlife/Beaver_LowPoly.fbx" } ]
}

// Package — list_packages (see DATA-MODEL.md §7)
{ "id": 12, "name": "Forest Pack", "publisher": "AcmeArt", "category": "3D/Environments",
  "version": "2.1.0", "asset_count": 412, "unpacked_at": 1716500000,
  "license": "Unity Asset Store EULA", "license_url": "https://unity.com/legal/as-terms",
  "attribution": "AcmeArt", "pipeline": "urp" }   // pipeline: built_in|urp|hdrp|mixed|null

// Job — get_job_status (the engine's one job registry; see ARCHITECTURE.md §5)
{ "job_id": "imp_9f…", "kind": "import", "state": "running",   // queued|running|done|error|cancelled
  "summary": "3 assets → MyGame", "progress": 0.66, "result": null,
  "error": null,                    // why it failed — a string exactly when state is "error"
  "detail": null }                  // what an approval shows beyond the summary (write_tags: the diff)
```

The job operations answer this shape typed (`JobStatus`): `get_job_status`, `cancel_job`,
`identify_asset`, `unpack_package`, `identify_backlog`. **A typed result:** a job operation whose
finished job's `result` has a fixed shape declares it in the catalog (`operations!`'s
`Ui, Job => PackSynced`; `OpSpec::result_schema`), and `protocol.schema.json` carries it as that
operation's `result` — the web's generated types read it as `OpResult<"sync_package">`. Two declare
one: `sync_package` (`PackSynced`) and `import_package_entries` (`EntriesImported`); every other
job's `result` is untyped in the schema.
`get_job_status` answers **any job of the app's session** by its id — an agent's own, and the
app's own (a scan is `import`, an unpack `extract`, an appraisal kick `appraise`, a model download
`download`): they are one registry (v2 plan Task 2.5). A job that failed says why in `error`; a
job that was asked to stop and did says `cancelled`, with no `error`. `cancel_job` flips a job
that has not started straight to `cancelled`; a running one is asked, and flips when its worker
has stopped — a job whose work cannot be interrupted finishes as `done`. An appraisal pass
(`identify`, `appraise`) stops at its next asset, keeps what it had stored, and ends `cancelled`.

`media_type`, `status`, and `content_kind` use the exact enums in [`DATA-MODEL.md`](DATA-MODEL.md) §2.

**The Library's shapes** (v2 plan Task 3.6) are typed — `lodestash-protocol`'s `dto/library.rs`,
exported with every operation in `crates/lodestash-protocol/protocol.schema.json`, from which the
web client's types are generated. The UI's `AssetSummary` is the summary above (tags as objects)
plus `source_id`, `package_id`, `package.publisher`, `size_bytes`, `stats` (`tris`, `width`,
`height`, `duration_s`, since M35 `materials`, `sample_rate_hz`, `channels`, `pixel_format`, and
since M39 `bones` (the bones that skin a model; `0`: not skinned) and `color_space` (`srgb` or
`linear`, the Unity `.meta`'s import setting — never read from the pixels; for an extracted or
in-pack picture, which has no `.meta` beside its file, its pack entry's, read off the archive's
`asset.meta` (M40)) — each absent when not known, DATA-MODEL §14)
, `favorite`, `staged`, `trashed`, `in_pack` (the
asset belongs to a package and has no file of its own: inside the archive, or the pack's
extracted copy) and
`imported_in: [{project_id, dest_path, changed_since}]`; its `tags` carry `source`, `model_id`
and `written_at` (Unix seconds — tags arrive ordered by source then name, and a client orders by
`written_at` or `confidence` when it wants those),
and its `preview_url` is the grid thumbnail (`/thumb`; `null` for a sound or a model with no
traced preview). `delete_blocked` is present only when Delete would refuse the asset before
looking at the disk — it is inside a package and has no file of its own — and carries the
sentence `delete_asset_files` answers; the Trash screen is `query_assets` with `trash`, and reads
it to leave **Delete file…** off a row (UI-SPEC §7). `failed_stages` is present only when an
appraisal stage failed on the asset — the stages, in stage order — so a card can mark it without a
detail read; `nothing_to_draw` is not listed (DATA-MODEL §8.1). `unreachable` is present only when
the catalog knows the asset's file cannot be reached (UI-SPEC §11.1) — `{why, path, library,
since}`: `why` is `missing` (a loose file a scan flagged missing — such a row **is listed** since
2026-11-23, and `relink_asset` answers it), `library_unavailable` (its library's folder is away;
a pack's extracted copy in the workspace is reachable either way) or `archive_missing` (since
2026-11-30, [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md) §3: it is still inside its
pack, never extracted, and the pack's `.unitypackage` is not on disk — `retarget_package` answers
it, and `package` names the pack), `path` where the catalog has the file (or the archive of an
in-pack asset), `library` its library's name, `since` the library's `last_seen_at` for
`library_unavailable` (`null` otherwise — a scan records no time it last saw one file). It is the
catalog's knowledge — the missing mark, the library's checked state — plus, for an in-pack asset,
one look per answer at whether each pack's archive is on disk (as `package_overview`'s
`archive_present` looks); never a look at the disk per asset. Such an asset's `preview_url` is
`null`. The UI's `AssetDetail` adds `description`, `license: {name, url}`,
`dependencies`, `library: {id, name}`, `links: [{id, kind, source, state, same_pack, asset_id,
name, declared_path, outbound}]`, `collection_ids`, `abs_path`, and — only when a stage has failed
for it — `stage_failures: [{stage, kind, reason, attempts, failed_at}]` (DATA-MODEL §8.1; absent
otherwise). The agent operations' answers
are unchanged — the §3 shape plus §8.1's additions — and keep their own fields.

---

## 4. Error model, confirmation & versioning

- **Errors** are JSON with a stable machine code:

  ```json
  { "error": { "code": "project_not_registered",
               "message": "No Unity project is currently registered.",
               "detail": "Open the Lodestash panel in the Unity editor, then retry." } }
  ```

  **The status is the code's.** An operation answers an `ApiError` (`code`, `message`, optional
  `detail`) and the router maps the code to its status in one table (`routes::status_for`); a
  code not in it is `500`. The envelope always carries `detail` (`""` when there is none). As
  built:

  | Status | Codes |
  |---|---|
  | 400 | `invalid_argument`, `invalid_request`, `invalid_cursor`, `path_traversal`, `forbidden_destination`, `write_failed` |
  | 401 | `unauthorized` (§1) |
  | 403 | `denied` (a bearer caller on a UI operation), `forbidden_origin`, `tool_disabled`, `bytes_not_released`, `producer_mismatch`, `evidence_denied` |
  | 404 | `not_found`, `asset_not_found`, `job_not_found` |
  | 409 | `conflict`, `request_conflict`, `revision_conflict`, `producer_not_configured`, `project_not_registered`, `editor_unavailable`, `source_changed`, `stage_failed` |
  | 413 | `too_large`, `resource_too_large`, `asset_too_large` |
  | 415 | `unsupported_media_type` (a request body that is not JSON) |
  | 421 | `misdirected_request` (§1) |
  | 422 | `invalid`, `unsupported_evidence` |
  | 429 | `busy` |
  | 500 | `internal`, `job_failed` |
  | 501 | `ai_unavailable` |
  | 503 | `unavailable`, `not_local`, `archive_missing` |
  | 504 | `deadline_exceeded` |

  A byte route's `416` (a range past the end) and `304` (`If-None-Match`) are transport answers,
  not error codes (§2 "The byte routes"). **An asset already in the project is advisory, not an error** —
  `imported_existing`, `skipped_existing` or `existing` in the answer of `/v1/import` (§5.4), letting
  callers warn or ask before duplicating rather than fail. **A malformed
  request** — a field missing or of the wrong type, an unknown field where the input refuses one,
  a path parameter that is not a number — is `400 invalid_argument` before the engine sees it; it
  used to be axum's plain-text 400/422 for some routes. **A writer refusal** answers by its kind:
  `busy` (429 — not run and safe to retry, or still running and not to be resent; the message
  says which), `conflict` (409), `unavailable` (503 — no writer), `internal` (500 — the command
  panicked; its text is logged, not sent); a command that ran and refused keeps its operation's
  v1 code (`write_failed`, `stage_failed`, `job_failed`) with the writer's reason as `detail`.

  **A catalog failure answers the status of its kind** (v2 spec §4.4; the engine's `core_err`). Core
  names the failures a caller can act on, and each maps to one status with core's sentence as
  the `message`: `not_found` (404), `invalid` (422 — the request breaks a rule and nothing was
  written), `conflict` (409 — the catalog moved on since the caller's view of it) and
  `unavailable` (503 — locked, on a disk that is not there, or at a schema this build cannot
  read). Anything else is a server fault: `job_failed` (500), its text logged and not sent. So
  an import ack whose `dest_path` is not a path inside the project (§5.6) is `422 invalid`
  naming the path, and the request stays queued for a corrected ack. `export_asset` answers
  `503 unavailable` when the library's source roots cannot be read: the sandbox could not judge
  the destination, which is not the `400` of a destination it judged and refused.
- **Server-side guards (never trust the client):** validate and **sandbox** every write path
  (`/v1/export`, `/v1/import`, `apply_mapping`, a project's `dest_subfolder`, Delete's targets)
  against traversal; **confirm mutating ops server-side** (the agent approval gate, §2). A path an
  operation acts on comes from the catalog by id, never from the request — Delete's
  `confirmed_paths` are only compared with it. Mirrors [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md)
  §5.
- **Async:** any long op (`unpack`, `export` batches, re-index/embed) returns a **`job_id`
  immediately**; poll `GET /v1/jobs/{id}`. Keep each request fast.
- **Versioning:** path-prefixed (`/v1/`); `GET /v1/server-info` reports `{app, schema, api}` versions.
  Additive changes are safe; breaking changes get `/v2/`. Plugins check `server-info` on connect and
  degrade gracefully. The handshake file's `api_version` lets a client pick the right prefix.
- **Capabilities** (v1 plan S11, §8.4): `server-info` also reports `catalog_id`; `writer` —
  `in_process` inside the app, `none` when nothing can write (the `app`/`app_unavailable` values
  belonged to the v1 headless server); `bytes_released` (some modality is released to agents —
  ADR-0032, §8.2 "Byte release" — or, to a caller its destination's own token identified, to that
  destination, which `agent_destination` then names: ADR-0044); and `enabled_tools`, the agent
  operations the allow-list leaves on. A client checks these instead of assuming support. Through
  `lodestash-mcp`, `get_server_info` adds `mcp: {version, transport, handshake, port}` — the MCP
  server's version and the handshake file (home directory shown as `~`) and port it reached (v2
  plan P4).
- **Handlers never block the runtime** (v1 plan S11). The REST plane runs on one current-thread
  runtime and calls synchronous state, so every handler runs on the blocking pool: a slow preview
  render or model load does not delay `jobs/{id}` or `cancel`. `lodestash-mcp` likewise sends each
  tool call from its blocking pool.

---

## 5. Project registration & import-into-the-open-project (the Unity heart)

This is the mechanism that lets **both** the GUI **and** Claude (via MCP `import_to_project`) land an
asset in a Unity project. It lands one of two ways (UI-SPEC §16.3,
[ADR-0036](decisions/ADR-0036-level-1-copies-into-the-project.md)): with the project's plugin
polling, the plugin — which owns Unity's main thread — and the core — which owns the catalog — meet
at a **shared import queue** (Level 2, §5.3); with no plugin polling, the core **copies the files
into the project itself** and Unity imports them on next editor focus (Level 1, §5.7). Either way
the same `import_record` is written.

### 5.1 Registration
On panel open, the plugin announces itself:

```http
POST /v1/projects/register
{ "project_path": "C:/dev/MyGame", "unity_version": "6000.0.23f1",
  "pipeline": "urp", "can_execute_main_thread": true }
→ 200 { "project_id": 2, "is_active": true }
```

The core records/updates a `project` row (see [`DATA-MODEL.md`](DATA-MODEL.md) §9) and marks it
**active**. The Connect wizard (UI-SPEC §17) registers the same way, adding `dest_subfolder` and
`color` so that one transaction sets the project up (and the editor and pipeline
`inspect_project_folder` read, until the plugin reports its own). `GET /v1/projects` lists registered editors and which is active. Registration is
**heartbeated** (`last_seen_at`); an editor that stops polling is considered closed.

**The plugin's heartbeat is its queue poll** *(2026-11-30, V2-B1,
[ADR-0036](decisions/ADR-0036-level-1-copies-into-the-project.md))*. Registration cannot say a
plugin is there — the wizard registers too, and both stamp `last_seen_at` — so the engine keeps, in
memory, when each project's plugin last polled `GET /v1/import-queue` (§5.3). A project polled
within the last **60 s** has a live plugin: its imports are queued for it (Level 2). Any other
registered project — wizard-connected, or a plugin gone quiet — has its imports copied in by the
engine (Level 1, §5.7). Not persisted: after a restart every project is Level 1 until its plugin
polls. `last_seen_at` stays the time of the last registration.

### 5.2 Enqueue an import
The GUI, a plugin "Import" click, or MCP `import_to_project` all call:

```http
POST /v1/import
{ "asset_ids": [4821], "project_id": 2,
  "dest_subfolder": "Wildlife", "with_dependencies": true }
→ 202 { "job_id": "imp_9f…" }
```

The core resolves the **dependency closure** (mesh + materials + textures — same resolver as
`export`), applies the dup-guard choice (§5.4), and then — decided once, as the import is set
going (at once for the person, at approval for an agent) — appends an **import request** to that
project's queue when its plugin is polling (§5.1, §5.3), or **copies the files into the project**
itself when it is not (§5.7). The answer's **`bridge`** says which (`plugin` | `copy`; for an
agent's parked import, which it would be now — the job's result says which it took). A queued
import stays queued if the plugin then goes quiet (Stop ends it; importing again copies); a copy
already running is never handed to a plugin that appears during it. The folder is the request's
`dest_subfolder`, else the project's own (§5.1), else `Lodestash`; a `dest_subfolder` that is not
a plain relative path is refused `422 invalid` before anything starts. **`with_dependencies` defaults to `true` when omitted, on both planes** — an import brings
what the asset needs unless told not to; send `false` to import the named assets alone. (The REST
body alone used to read an absent field as `false`, so the same import differed between REST and
the MCP tool — fixed 2026-11-17,
[ADR-0024](decisions/ADR-0024-the-boundary-fails-closed.md).) `export`'s `with_dependencies` is the
opposite default, `false`, also on both planes: a copy out of the library takes only what was
named unless asked. If `project_id` is omitted it targets the **active** project; if **none is registered** it
returns `409 project_not_registered` (the AI/GUI then falls back to `export` to a path).

**An import that has been answered is in the queue.** The person's own import answers `202` with
its job already `running` and its request already pollable; an agent's is queued by the time
`approve_job` answers. (The enqueue used to run on a worker thread started after the answer, so a
plugin poll that followed at once could find nothing — and an approval could answer a job still
`awaiting_approval`. Fixed 2026-11-20; a job leaves `awaiting_approval` before the approval
returns, for exports and tag batches too, whose long work still goes to a worker.)

### 5.3 The plugin drains the queue on Unity's main thread
The plugin runs a **long-poll** loop (on an `EditorApplication.update` / main-thread pump):

```http
GET /v1/import-queue?project_id=2        # long-poll, ~25s, returns [] on timeout
→ 200 [ { "request_id": "req_3a…", "job_id": "imp_9f…",
          "assets": [ /* AssetSummary[] incl. file_url + dependency file_urls */ ],
          "dest_subfolder": "Wildlife",
          "replace": [ { "asset_id": 4822, "dest_path": "Assets/Wildlife/Rock.fbx" } ] } ]
```

For each request the plugin (on the main thread): fetches the files, writes them under
`Assets/<dest_subfolder>/`, calls `AssetDatabase.ImportAsset(...)` / `Refresh()`, then **acks** with
the real in-project result. `replace` lists the only files already in the project it may write
over — the copies an `overwrite` import replaces (§5.4); empty, it replaces nothing that is there.

```http
POST /v1/import-queue/req_3a…/ack
{ "imported": [ { "asset_id": 4821,
                  "dest_path": "Assets/Wildlife/Beaver_LowPoly.fbx",
                  "unity_guid": "8e1c…" } ] }
→ 200 {}
```

On ack the core writes an **`import_record`** per asset (provenance + dup-guard, §5.4) and flips the
`import` job to `done`, its result `{project_id, recorded, replaced, already_imported, batch_id, bridge}`
(`bridge: "plugin"`).
MCP `get_job_status` / GUI both observe completion the same way.

> **Transient vs durable.** The import **queue** is in-memory (job-engine backed); only the
> **`import_record`** result is persisted. A crash mid-import loses the queue, not the catalog.

### 5.4 Import advisories (dup-guard & pipeline mismatch)
Before enqueuing, the core checks `import_record` for `(asset_id, project_id)`:
- if present and the on-disk `dest_path` still resolves, the asset is **already in the project**,
  and the import does what the caller's **`existing`** choice says (below). Clients surface
  "already in project — re-import?" rather than silently duplicating.

**The choice — `existing`** *(2026-11-30, [tray conflict plan](superpowers/plans/2026-11-30-v2-tray-conflict.md))*.
`import_to_project` and `import_staged` both take an optional `existing`, one of three:

| `existing` | Assets already in the project | Answer |
|---|---|---|
| `skip` *(default — what every import did before the choice existed)* | left alone; the rest are imported | the job, with **`skipped_existing: [ids]`**; or, when nothing is left, `200 {job_id: null, imported_existing: [ids]}` |
| `overwrite` | their copies are **replaced** — only where that is safe (below); a copy that is not is left, as with `skip` | the job, with **`overwriting: [ids]`** (and `skipped_existing` for any left); or `200 {job_id: null, imported_existing}` when nothing could be replaced and nothing is new |
| `ask` | nothing starts if any is there | `200 {job_id: null, existing: [ids], new: [ids]}` (`ImportConflict`) — the caller asks again with `skip` or `overwrite`; with none there, it starts as `skip` |

The three bodies with `job_id: null` are one typed answer (`ImportAnswer`): a conflict has
`existing`, a nothing-to-do has `imported_existing`. The lists are **omitted when empty**, and
`existing: "skip"` is left off a body that says it, so a client from before the choice sends and
reads exactly what it did. Both planes take it from the one catalog entry, so an agent can ask
before it imports; an agent's import is still parked on the approval gate, and its label says how
many copies it would replace.

- **"Still resolves", as built.** A record counts only while its copy is on disk: the project
  folder resolves and the file at `dest_path` is there. A copy the person deleted from the project
  is imported again as new, and the ack replaces its record. When the project folder does not
  resolve (moved, unplugged) nothing can be shown gone, so every record counts as present — and
  none as replaceable.
- **What overwrite may replace — the non-destructive fence.** Only a copy **Lodestash itself put
  into the project**: the file an earlier import's ack recorded, at its recorded `dest_path`. It must
  resolve, through its real parent folder, to a regular file inside the project (the same fences
  batch undo removes through, V2-S1 — not a link, not a folder), and it must not be inside any library's
  source root or the Unity Asset Store cache, whatever the record says: a library registered over a
  project's own `Assets/` folder makes its files originals, and an original is never replaced. **And it
  must still be exactly what was written** — the length and BLAKE3 its record kept (DATA-MODEL §9,
  M44; [ADR-0046](decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md)): a copy the person
  edited, their own file now at that name, or a record from before M44 is in the project and left
  (`skipped_existing`), as an unsafe copy always was. Roots that cannot be read make nothing
  replaceable. The queue tells the plugin exactly which files it
  may write over (`replace`, §5.3); any other file already in the project it must not replace. A
  Level 1 copy (§5.7) writes over exactly those files too, checked again as it writes.
- **The choice covers the closure.** A linked material or texture already in the project follows
  the same choice as the pick that links it: left by `skip`, replaced (where safe) by `overwrite`.
- **On ack** a replaced copy's record **takes the new path, GUID, time and batch** — still one row
  per `(asset_id, project_id)` — so undoing the earlier batch no longer touches that file, and
  undoing the new one removes it. A replace the editor does not report keeps the old record.
- **The tray** *(UI-SPEC §16.2)*. `import_staged`'s run takes what is now in the project out of the
  tray when the editor acks — the picks it reported and the ones that were already there — in the
  same write as the records. A pick the editor did not report stays staged. A nothing-to-do answer
  writes nothing, and leaves the tray as it was.
- **Stopping it.** `cancel_job` on an import the editor has not polled yet takes it out of the queue
  and ends it `cancelled` — nothing copied, nothing recorded. One already handed out stays: the
  editor may be copying it, and its ack says what landed. A Level 1 copy (§5.7) stops between two
  files: the one being written is finished, nothing after it starts, what was written is recorded
  (so it can be undone) and the job ends `cancelled` with that result.

It also compares the asset's `package.pipeline` (Built-in/URP/HDRP, harvested at ingest — see
[`DATA-MODEL.md`](DATA-MODEL.md) §12) against the target project's pipeline (reported by the plugin at
registration). A mismatch adds a **`pipeline_mismatch`** advisory list to the response —
"this pack targets Built-in; your project runs URP (materials may appear pink)" — and the import
proceeds. Advisory, never an error: the user/agent decides.

*(Shipped 2026-08-28.* `Catalog::pipeline_mismatches`, on **both** the `202` awaiting-approval body
and the `200` nothing-new body, and on the desktop's own `⇢ Add to project` as a second toast
beside the outcome — an advisory the app dropped would be a warning the agent gets and the person
looking at the screen does not. Entries are grouped **per pack**, which is the sentence a user is
told:

```json
"pipeline_mismatch": [
  { "package_id": 12, "package": "Forest Pack", "package_pipeline": "built_in",
    "project_pipeline": "urp", "asset_ids": [4821, 4822] }
]
```

The key is **omitted when empty**, so a client that never sees it behaves as it did before the
advisory existed. It stays silent in all three "we don't know it is a mismatch" cases — the
project's pipeline unreported, the pack's undetermined, or the pack `mixed` (it ships a variant per
pipeline, so whatever the project runs is in there). It is computed over what the caller *asked
for*, not only what is new: re-importing an already-present asset is still worth the warning. Both
planes render it from one builder (`ImportKickoff::to_json`) rather than two hand-copied bodies,
which is how §2's 1:1 rule survives a change like this.)*

### 5.5 Constraints
- Level 2: the editor must be **open and polling**; imports run on Unity's **main thread**; large
  binaries travel by `file_url` (path/stream), never inline. Level 1 (§5.7) needs neither: Unity
  imports the copied files on next editor focus.
- **Dependency resolution is within a package** — cross-package GUID references are flagged for the
  user. Same rule as [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §3.
- **GUIDs travel with the files copied together.** At Level 1 each new file brings its own `.meta`
  — and so its GUID — unless that GUID is already in the project (§5.7,
  [ADR-0040](decisions/ADR-0040-level-1-carries-each-files-meta.md)); only those collisions, and
  references to files neither copied nor already in the project, are reassigned or left dangling,
  and the import's result counts both. At Level 2 the plugin's own import decides, and its ack
  reports the GUIDs.

### 5.6 Shipped (interim) — cards #2 & queue, 2026-07-27/28

The **full server-side round-trip** is in: `register_project` / `list_projects` / `import_to_project`
on both planes (parity green, allow-list-gated), plus the **REST-only** `GET /v1/import-queue` +
`POST /v1/import-queue/{req}/ack` plugin transport (§5.3). `import_to_project` parks
`awaiting_approval`; on approval it **enqueues** (nothing recorded yet); a client polling the queue
gets the request with the assets' `file_url`s; its **ack writes the durable `import_record`** with
Unity's real `dest_path`/`guid` and flips the job `done` — the `UNIQUE(asset_id, project_id)`
dup-guard applies at that write. This is exercised end-to-end headless by a simulated plugin
(register → approve → poll → ack → re-import is dup-guarded).

**An acked `dest_path` must be a plain project-relative path** (`Assets/Wildlife/Beaver.fbx`):
no root (`/x`, `\x`, `\\server\x`), no drive or stream (`C:x`), no `.`/`..` or empty component.
Batch undo joins that path onto the project root and deletes what it finds — unless it resolves
inside a library source root or the Asset Store cache, which it keeps (§2 `undo_import`)
([`DATA-MODEL.md`](DATA-MODEL.md) §9), so an ack carrying any other shape is refused whole
(`422 invalid`, the message naming the path — §4) — before the queue entry is taken, so the
plugin can ack again — and `Catalog::record_imports` refuses it a second time at the write.

Still interim until the real **UPM plugin** lands:

- **The queue poll returns immediately**, not the spec's ~25 s long-poll — a busy-poll cost, not a
  correctness gap (a `tokio::sync::Notify` wait slots in behind the same method).
- **`get_active_project` is folded into `list_projects`** — active-first, each row carries
  `is_active`, so no separate call; only `list_projects` exists, and §2 names only it.
- **Staging (§6) is built** (ADR-0010) and the **`pipeline_mismatch` advisory (§5.4) shipped
  2026-08-28**, alongside the `already_imported` dup-guard. Only a real editor doing
  `AssetDatabase.ImportAsset` remains unbuilt — every step it talks to exists and is tested. Until
  it does, no project has a polling plugin, so every import is a Level 1 copy (§5.7).

### 5.7 Level 1 — the engine copies the import into the project *(2026-11-30, V2-B1)*

UI-SPEC §16.3's Level 1, [ADR-0036](decisions/ADR-0036-level-1-copies-into-the-project.md),
[plan](superpowers/plans/2026-11-30-v2-level1-bridge.md). With no plugin polling the project (§5.1),
the import job copies the closure into `Assets/<subfolder>/` itself, on a worker, one unit of
progress per file, and records what it wrote **exactly as an ack does** — one `import_record`
batch (`imp-<job id>`), the tray's landed picks out of the tray in the same write — so the dup-guard,
Overwrite / Skip existing (§5.4), the tray and batch undo (§2 `undo_import`) work on it unchanged.

- **The bytes** are read where the file route reads them (§8.2) — what a plugin fetching `file_url`
  would get: the asset's file, or its extracted copy in the workspace (as `export_asset` resolves
  it); an asset still inside a `.unitypackage` is pulled out of the archive (one verified, capped
  payload; never an unpack, never a catalog write). Agent byte consent does not apply — the bytes
  go into the person's project, not to the caller, and an agent's import was approved. A pick
  whose bytes cannot be read (a missing file, an archive gone or changed) is skipped and counted in
  `unreachable`.
- **The fence** (the non-destructive invariant; the one batch undo and overwrite hold to). The
  destination folder is made one level at a time, each level judged where it **resolves** before
  anything is made in it: inside the project root, and outside every library source root and the
  Unity Asset Store cache. A link out of the project, or into a library or the cache, refuses the
  run with nothing written — as does a project that itself sits inside a library root, and source
  roots that cannot be read.
- **Never replacing what is there.** A new file takes the first free name in the folder —
  `Rock.png`, `Rock 1.png`, … (Unity's own way) — free meaning no file, link or `.meta` of that
  name. An `overwrite` writes only over the copies §5.4 admits, re-checked (a regular file inside
  the project, outside the originals); one that no longer passes is left and counted in `left`. The
  fingerprint is judged last, after the new bytes are in their temp file and just before the rename,
  so a copy changed meanwhile is left too (`left`). The copy is renamed over, not sent to the recycle
  bin first: that would leave the name empty between two moves, long enough for Unity to delete the
  copy's `.meta` and its GUID, and what is replaced is proven Lodestash's own bytes
  ([ADR-0046](decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md)).
- **Atomic.** Each file is written to a temp file beside it (a dot-name, which Unity skips; opened
  `create_new`, so never through a link), synced, then moved into place; a failure removes it.
- **What was written is recorded** (M44): each file's length and BLAKE3, taken from the bytes as they
  pass into the temp file, and its carried `.meta`'s, go on its `import_record` — what undo and a
  later Overwrite judge (§2 `undo_import`, §5.4). A plugin's ack (Level 2) is fingerprinted from
  what is at the acked path when the ack arrives.
- **Its own `.meta`, so its GUID survives** *(2026-11-30, R2,
  [ADR-0040](decisions/ADR-0040-level-1-carries-each-files-meta.md))*. A new file brings the
  `.meta` it has — beside its source on disk, else its `.unitypackage` entry's `asset.meta` (read
  for extracted members too; it must name the entry's GUID; up to 4 MiB) — written right after the
  file under the same fence and the same atomic write, at the `.meta` name the free-name check
  already proved free. **Only when its GUID is free:** one scan per run reads the `guid:` line of
  every `.meta` under the project's `Assets/`, `Packages/` and `Library/PackageCache/` (dot-names,
  `~` folders and links skipped; at most 1,000,000). A GUID present for another file, or carried
  earlier in the run, is not written again — Unity mints a fresh one — and counts in
  `guids_reassigned`; a scan that did not finish carries nothing. (The same asset already in the
  project is the dup-guard's, §5.4.) A file with no `.meta` to bring is copied alone, and Unity
  makes its `.meta` as before. An overwritten copy keeps its own `.meta`, and with it its GUID.
  `unity_guid` is recorded: the carried GUID, an overwritten copy's existing one, else `null`.
  Batch undo removes the `.meta` with its file — to the recycle bin, and only when it removes the
  file (ADR-0046).
- **The result:** `{project_id, recorded, replaced, already_imported, batch_id, bridge: "copy",
  unreachable, left, guids_kept, guids_reassigned, outside}` — `guids_kept` new files whose
  `.meta` was carried, `guids_reassigned` those left without it, `outside` the distinct GUIDs the
  copied files reference (a material's textures, a prefab's meshes and scripts, a model's material
  remaps; Unity's built-ins aside) that nothing in the project answers to after the copy. The
  tray's toast says `left` and `guids_reassigned + outside` apart (UI-SPEC §16.2). Stop is §5.4's; a
  write that fails ends the job `error`, what was written before it still recorded.

---

## 6. Staging (the shortlist)

A **staging area** is a candidates tray shared across the GUI, MCP, and the Unity panel — "collect
the picks, then import them together," matching the agent loop in
[`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2. There is **one staging collection per registered
project** (`is_staging=1` + `project_id`, [`DATA-MODEL.md`](DATA-MODEL.md) §9) — an import target
owns its shortlist, and switching projects never mixes picks ([`UI-SPEC.md`](UI-SPEC.md) §16).
Every stage operation acts on the **active** project's tray; switching the active project
(`set_active_project`, §2) switches the tray.

**With no project registered there is still a tray** — exactly one, with `project_id IS NULL`
(M20, [ADR-0010](decisions/ADR-0010-one-staging-tray.md)). These endpoints used to answer `[]` and
refuse writes in that state, on the reading that nothing can be staged without somewhere to send
it. The app disagreed and kept its own tray in memory, so `list_staged` reported an empty shortlist
while the user was looking at six picks. Both planes now resolve through
`Catalog::active_staging_tray_id` — the active project's tray, else the project-less one — and the
first `register_project` **adopts** that tray rather than orphaning what it holds.

```http
GET    /v1/stage                        → the active tray's assets        (list_staged)
POST   /v1/stage         { "asset_id": 4821 }                             (stage_asset)
POST   /v1/stage/import  { "existing": "ask" } → 202 { "job_id": "imp_a1…" }  (import_staged, via §5; `existing` §5.4)
GET    /v1/stage/tray                   → { project, assets, closure }    (staging_tray — UI)
POST   /v1/stage/add     { "asset_ids": [4821, 5099] }                    (stage_assets — UI)
POST   /v1/stage/remove  { "asset_ids": [5099] }                          (unstage_assets — UI)
DELETE /v1/stage                        → the tray emptied                (clear_stage — UI)
```

*As built (v2 P7 API plan, slice 1).* An earlier draft of this section had one
`DELETE /v1/stage` whose missing body cleared the tray, and `project_id`, `dest_subfolder` and
`clear` parameters; none of those exist. Removing is two operations because an empty list must
never mean "everything" (ADR-0024), and both are the UI's: an agent adds candidates, the person
curates the tray.

Because each tray is one collection, an asset Claude stages over MCP appears in the GUI tray and the
Unity panel instantly, and vice-versa.

---

## 7. Bottom line

- **One contract, three callers.** GUI, MCP, and the Unity plugin all reduce to these `/v1/`
  operations over `lodestash-core` — the parity table (§2) is the guarantee they don't drift.
- **The Unity round-trip closes here:** `register` → `/v1/import` → `import-queue` (plugin, main
  thread) → `ack` → `import_record` — or, with no plugin polling, `register` → `/v1/import` → the
  engine's own fenced copy → `import_record` (§5.7). MCP's `import_to_project` is just an AI-side
  entry into this same flow ([`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §3).
- **Provenance, dup-guard, staging, and license** are first-class in the payloads, so the deterministic
  plane carries the asset-management state the GUI and AI both rely on.

## 8. Proposed asset-analysis contract

Drafted 2026-09-10. **§8.3 `write_tags` shipped 2026-09-11 (v1 plan S05)** — REST, MCP and the
approval gate, with durable receipts (M27); since 2026-11-23 its terms are held to the
vocabulary policy and its `vocabulary_revision`, recommended but optional, is enforced when sent (§8.5). The MCP server sends the request to the app that
owns the gate (S11, 2026-09-12; every tool since v2 plan P4). **§8.1 discovery shipped 2026-09-12 (v1 plan S12)**,
with the notes at the end of §8.1; **§8.2's file access shipped with S12b** (notes at its end).
**§8.2's evidence manifest and view parameters and all of §8.5 — `get_vocabulary`, `review_tags`,
`propose_vocabulary_changes` and the vocabulary-held `write_tags` — shipped on v2 on 2026-11-23**
([MCP analysis port plan](superpowers/plans/2026-11-23-v2-mcp-analysis-port.md), re-implementing
the v1 branch `mcp-asset-analysis` on the operation catalog; the *As shipped on v2* notes in §8.2
and §8.5). **§8.2's destination/modality byte consent shipped on v2 on 2026-11-23**
([ADR-0032](decisions/ADR-0032-agent-destination-consent.md),
[byte consent plan](superpowers/plans/2026-11-23-v2-byte-consent.md); "Byte release" in §8.2).
This section owns the wire
contract for [MCP asset analysis](MCP-ASSET-ANALYSIS.md). It refines the v1 architecture plan's
S04/S05/S10/S11/S12. Existing §2 operations retain their current containers and required parameters;
the rows below are additive unless explicitly described as an extension. New fields are not evidence
that current binaries implement them. The implementation must add each tool, route, permission
mapping and behavioral parity check together.

### 8.1 Discovery, selection and detail

| MCP tool | REST endpoint | Shared request and response |
|---|---|---|
| `list_libraries` (new) | `GET /v1/libraries` | Optional `limit` (25, maximum 200), `cursor`; `{libraries:[{id,name,kind,asset_count}],next_cursor}` ordered by source ID. IDs are `import_source.id`. No root paths needed for discovery. |
| `search_assets` (extend) | `GET /v1/search` | Existing MCP `query` / REST `q`, `limit`, `media_type`; add optional `source_id`, `package_id`, `tags` (canonical `namespace:value`, AND semantics). Apply all supplied filters before ranking/LIMIT. Both planes answer REST's `{results}` container (the v1 MCP tool's bare array ended with v2 plan P4: the app's answer is the tool's answer). |
| `semantic_search` (extend) | `GET /v1/search?mode=ai` | Same optional scope filters; apply them before candidate scoring/top-K on both retrieval branches. Missing embedder remains `ai_unavailable`; do not silently substitute keyword search. Each of `{results}` carries `match`, its share of the first result's fused score (ADR-0037, 2026-11-30); a neighbour under its space's floor does not rank, so nothing close is an empty answer (ADR-0038, 2026-11-30). |
| `list_assets` (new) | `GET /v1/assets` | `source_id` required, optional `package_id`, `media_type`, `status`, `tag_state` (`any`, `tagged`, `untagged`; default `any`), `selection` (`ordered`, `random`; default `ordered`), `limit` (25, maximum 200), `cursor`. Returns `{assets,next_cursor,selection,upper_id}`. |
| `get_assets` (new) | `POST /v1/assets/read` | Read-only despite HTTP method: `{asset_ids:[...],source_id?}`, 1–100 unique positive IDs. Returns `{assets,unavailable:[{id,code}]}` in requested order within each array; `source_id` mismatch is unavailable. |
| `get_asset` (extend) | `GET /v1/assets/{id}` | Same detail additions as `get_assets`; unknown/trashed asset is not returned as live content. |

REST tags use repeated `tags=namespace:value` parameters. Invalid enum, nonpositive IDs, out-of-range
limits, empty ID lists and duplicate explicit IDs produce `invalid_argument`, rather than silent
widening. Existing search callers retain their historical defaults/caps; new filters must mean the
same thing for every accepted limit. A supplied package must belong to the supplied source.

All selection excludes trashed, excluded and non-content assets. Search returns ranked candidates,
not a complete traversal. For ordered browse, use ascending ID keyset pagination with a captured
upper ID bound; encode cursor version, last ID, upper ID, catalog identity and filter signature.
Reject malformed/cross-catalog/filter-mismatched cursors as `invalid_cursor`. New insertions beyond
the upper bound wait for a new walk; mutable eligibility is evaluated per page, so this is not a
snapshot of all tags across the entire walk. Never collect all result objects into one tool response.

Random selection uses a single eligible-ID query with `ORDER BY random() LIMIT ?`, then hydrates
those IDs. It samples without replacement across the entire scoped population, not the first
search page. `cursor` is invalid for random selection and `next_cursor` is null. Repeated requests
are fresh samples; save returned IDs for replay. If fewer matches exist, return all and let the
caller report the shortfall. This intentionally accepts an O(N) eligible-ID scan for occasional
small audits; profile before replacing it with a maintained sampling index.

Summary/detail additions: `source_id`, `package_id` (retain existing `package`), `evidence_url`,
`file_url`, `file_resource_uri`, and explicit `file_availability` (`available`, `in_pack`, `missing`,
`denied`). URLs are relative authenticated `/v1/` paths, resolved against the current handshake by
the local host. They never include bearer tokens. `asset://{id}/file` is a resource reference, not
a promise that a remote provider can fetch the local machine's files.

Detail also exposes `description`, `analysis_revision` and each tag's existing namespace/value/
confidence plus `source` and nullable `model_id`. Preserve the tag-object array already shipped
by `summary_json` (the old string-tag example in §3 describes the target-era shorthand, not the
current JSON). `analysis_revision` is an opaque versioned fingerprint of the source/preview input
identity, sorted complete tag associations, description and review state; generate it in one read
snapshot. It must change when the evidence or edited annotations change, even without a new asset ID.

*As shipped (S12, 2026-09-12):*

- The walk cursor is `w1.<last id>.<upper id>.<catalog_id>.<filter digest>` and the library cursor
  `l1.<last id>.<catalog_id>` — opaque to clients, and refused as `invalid_cursor` when malformed,
  from another catalog (M31 `catalog_id`), issued for other filters, or passed to a random selection.
- "Excluded and non-content" is: trashed (`deleted_at`) or without a primary file. A file that is
  gone from disk stays selectable and says so with `file_availability: missing`.
- `file_availability` puts policy first: with asset bytes not released (ADR-0020) it is `denied`
  wherever the file is.
- An asset outside a `get_assets` `source_id` is reported `asset_not_found`, like one that does not
  exist, so a scoped read cannot probe another library.
- `evidence_url` is not emitted yet: it names §8.2's route, which does not exist until that ships.
  `file_resource_uri` is emitted as the reference §8.2 will resolve.
- `get_asset`/`get_assets` add `description` and `analysis_revision` (`a1-…`: primary-file identity
  — size, mtime, content hash, pack entry, extracted path — plus review state and the annotation
  revision, read in one transaction). `annotation_revision` stays, and is still what `write_tags`
  checks.
- On REST a malformed number (`limit=abc`) is `invalid_argument` in the error envelope. The existing
  search route keeps its historical default of 50 and cap of 500; the new routes use 25 and 200.
  Since v2 plan P4 the MCP tools have the same defaults — they are these routes (the v1 tools
  defaulted search to 25 and `find_similar` to 10).

### 8.2 Evidence and file access

`get_asset_evidence` (new) ↔ `GET /v1/assets/{id}/evidence` accepts `id` (REST path), optional
`kind` (`auto`, `thumbnail`, `model_views`, `text`; default `auto`), `max_dimension` (512, maximum
1024) and `views` (1, maximum 4, only for models). Invalid media/kind pairs fail explicitly.
The JSON manifest is shared by REST and MCP:

```json
{
  "asset_id": 4821,
  "analysis_revision": "opaque-v1-revision",
  "status": "ready",
  "representations": [
    {"kind":"model_views","mime_type":"image/png","url":"/v1/assets/4821/preview?kind=model_views&view=0&max_dimension=512","width":512,"height":512}
  ],
  "file_url": "/v1/assets/4821/file",
  "file_resource_uri": "asset://4821/file",
  "dependencies_used": [],
  "limitations": []
}
```

Status is `ready`, `partial`, `unavailable` or `denied`. `limitations` contains machine codes and
plain explanations (e.g. missing texture, geometry-only proxy, unavailable archive, unsupported
format). Never label a silhouette proxy as a textured render. Add the view parameters above to
the existing preview operation on both planes, keeping the existing no-argument behavior.

MCP sends this manifest as `structuredContent` and JSON text, plus bounded `image` blocks for
available raster views and a resource link for file access. REST sends the manifest and uses its
authenticated representation URLs for the same bytes. Resource reads revalidate source identity,
visibility and byte policy; link possession does not bypass these checks. An LLM host must actually
deliver the image blocks to a vision-capable model; raw FBX/GLB bytes or base64 text are not a substitute.
*Since 2026-11-23* that is one generic rule in `lodestash-mcp`, not an evidence handler: a JSON
answer whose top-level `representations` lists images is followed by GETs of their `/v1/` URLs
(MCP-AND-ENGINES §2, "Images that come with an answer").

Initial ceilings: at most four images and 4 MiB total decoded image-file bytes per evidence call;
at most 64 KiB UTF-8 extracted text, with `truncated`/original size disclosed. One asset per evidence
call avoids a large batch of images exhausting the host context. Render/archive work runs in a
bounded blocking worker (initial maximum two), outside the catalog lock; enforce a 30-second
deadline and cooperative cancellation between extraction/render stages. Busy/deadline results
are explicit retryable errors, never fabricated evidence. Reuse cached previews where possible.

`GET /v1/assets/{id}/file` remains REST-only transport; MCP `asset://{id}/file` reads use the same
resolver. A direct file request materializes only the requested payload when it is in a Unity
package. It does not unpack the package, ingest a second asset, or write `workspace_rel` just for
analysis. Bound an extracted payload at the existing 256 MiB preview-payload ceiling. Evidence
dependencies share that aggregate byte ceiling and a maximum of 32 resolved entries per call;
only necessary mesh/material/albedo inputs are pulled. Above those bounds return `asset_too_large`
or partial evidence, with no partial file advertised as complete. Raw file reads have no automatic
dependency expansion. Large binary resources remain links/streamed HTTP responses, never inline
MCP text; inline binary resource reads exceeding the evidence byte limit return `resource_too_large`.

Resolve the entry exclusively from the catalog's package locator/manifest. Validate offsets, sizes,
archive identity, output containment and any external dependency path. Reuse surgical/cache helpers;
concurrent requests must not publish partially written cache entries. On archive revision mismatch
return `source_changed` and require rescan; no full-extract fallback. Report missing local data as
`not_local`/`archive_missing`, and unsupported compiled bundles separately. Existing `Range` support
must remain correct after materialization. Cache creation is a derived artifact side effect only.

Byte release requires configured destination/per-modality consent, including dependency modalities.
Apply it to MCP images, resource reads, preview URLs and raw files. Unknown destination defaults to
metadata only; deny remote audio bytes. Use an app-configured producer profile for the stdio child,
and authenticated REST policy on the shared server; request arguments cannot widen permission.
The token protects the API against unauthenticated clients, not malicious software running as the
same OS user. Hosts remain responsible for what they do with bytes after authorized delivery.

*Byte release — as shipped on v2 (2026-11-23)*
([ADR-0032](decisions/ADR-0032-agent-destination-consent.md); `egress::agent_may_receive`,
`Engine::agent_bytes`):

- **What is asked.** The master switch `mcp_bytes_enabled` (off: nothing); then at least one agent
  destination (Settings `agent_destinations`, §2's `get_settings` row); then the asset's
  modality — **visual** (`image`, `texture`, `sprite`, `font`, and pixels drawn from `model_3d` and
  `material`) or **audio** (`audio`, and pixels drawn from it); another type is never released —
  consented to by **every** destination; and, for audio, no destination marked `remote`.
- **Destination identity, by a destination's own token** (2026-12-01,
  [ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md)). The `engine.json` token, the
  `--http` server's access token and an MCP `clientInfo` name identify no destination. A
  destination given its own token (`regenerate_destination_token`) is told apart: a request
  carrying it (§1 item 4) is that destination, and **its** consent alone decides — its own
  `remote` label included, so a local destination may receive audio while another is marked
  remote. Every other agent request is answered as before: the **most restrictive** consent among
  all the destinations, and with none nothing.
- **`remote` is the person's label, not a boundary.** Lodestash cannot see where a host sends what
  it receives; a host on this machine may forward bytes to a cloud model. Marking a destination
  remote withholds audio from it, and from every agent its own token does not identify (a remote
  destination's `audio_bytes` is stored `false`).
- **Defaults, decided once.** A new config: switch off, no destinations. A config saved before
  destinations existed is settled on load: `mcp_bytes_enabled: true` carries over as one unnamed
  local destination with visual and audio consent and `carried_over: true` — the UI's
  "carried over — review" notice until the person writes the list — and `false` as none. The
  first save writes it down.
- **Where it is enforced.** `get_asset_preview`, `get_asset_evidence` (images and text),
  `asset_file` (and so `asset://{id}/file`), `asset_thumb`, `asset_mesh`, `asset_slot_texture` —
  before any source work (with nothing released at all, before the asset is looked up), and the
  byte routes again once their file is ready. Listing answers (`search_assets`, `list_assets`,
  `get_asset`) say `file_availability: denied` per asset by the same rule. The refusal is
  `403 bytes_not_released`, its message naming the missing consent and
  `detail: {missing_consent, media_type}` — `missing_consent` one of `mcp_bytes_enabled`,
  `agent_destination`, `visual_bytes`, `audio_bytes`, `remote_audio`, `modality`. The person is
  never asked. `get_server_info`'s `bytes_released` is "some modality is released" — to the
  caller: for an identified destination, to it — and it names that destination as
  `agent_destination` (its id; absent for every other caller).

*As shipped on v2 (2026-11-23) — the evidence manifest*
([ADR-0031](decisions/ADR-0031-bounded-agent-evidence-and-global-vocabulary-revisions.md);
`crates/lodestash-engine/src/ops/evidence.rs`):

- **Typed** (`AssetEvidence`): `{asset_id, analysis_revision, media_type, status, representations:
  [{kind, mime_type, url, width, height, view?}], file_url, file_resource_uri, dependencies: [{slot,
  material_id, albedo_texture_id, used_for_render}], dependencies_used, limitations: [{code,
  message}], text?}`. `kind`, `max_dimension` (1–1024) and `views` (1–4) are checked
  (`invalid_argument`); `model_views` or `views > 1` on anything but a `model_3d` is
  `unsupported_evidence` (422); an id that is no live asset is `asset_not_found`.
- **Denied first.** Without byte release for the asset's modality ("Byte release", above) the
  answer is `status: denied` with a `bytes_not_released` limitation naming the missing consent,
  before any file is read or rendered; a consent withdrawn while the evidence was made is `denied`
  too, its text and image links withheld.
- **Model views** are drawn from the model's own bytes only — `mesh::load_untrusted` (FBX, OBJ,
  GLB; no `.mtl`, `.fbm`, texture or external buffer opened), collision hulls dropped, decimated to
  the preview-quality budget, rendered by the CPU rasteriser on the studio backdrop, `views` spread
  over the four default orbit angles — and say so: a `geometry_only` limitation; every material
  slot is listed with `used_for_render: false`; `dependencies_used` is empty. A `.gltf`, a model
  over 64 MiB or past the triangle bound, or one that will not parse, falls back to the preview
  picture with a `model_views_unavailable` limitation saying why.
- **The advertised pixels are the delivered ones.** Each image is a file in the preview cache
  (`evidence/`), keyed on the source file's path, length and modification time and on the view,
  set and size; its `url` is `get_asset_preview` with `kind`/`view`/`views`/`max_dimension`,
  which answers that file (rendering it on a miss exactly as the evidence call did). `thumbnail`
  is the grid's preview fitted within `max_dimension`. An audio asset's picture carries a
  `waveform_only` limitation.
- **Text** (`kind: text`): a text format's (OBJ, glTF, Unity YAML, JSON, …) first 64 KiB as UTF-8,
  with `truncated` and `original_size_bytes`; another format is an `unsupported_evidence`
  limitation, bytes that are not UTF-8 are `unsupported_evidence` (422).
- **Bounds:** at most 4 images and 4 MiB per answer (`resource_too_large`); the read and the
  render share the heavy-work slots (`busy`, `deadline_exceeded`). The source is resolved by the
  one resolver (`resolve_file`): an in-pack model is the verified surgical pull below.
- Not built: textured views (bounded dependency resolution, ADR-0031), the views' own cache
  eviction beyond the preview cache's, and `kind: text` for in-archive YAML the catalog does not
  list as an asset.

*As shipped (S12b, 2026-09-12) — file access only:*

- **One resolver** (the engine's `resolve_file`, `crates/lodestash-engine/src/ops/files.rs`, since
  v2 plan Task 3.1) behind `GET /v1/assets/{id}/file` and MCP
  `resources/read` of `asset://{id}/file` (template listed by `resources/templates/list`; since v2
  plan P4 `lodestash-mcp` reads it through that route, MIME type `application/octet-stream`). Byte
  release ("Byte release", above) is checked first (`bytes_not_released`, 403); an on-disk file is served in place; an
  in-pack asset is pulled; anything else is `not_local` (503).
- **An in-pack pull is verified against the archive itself.** There is no stored archive revision:
  the 512-byte tar header before the catalogued offset must name `<guid>/asset` with exactly the
  catalogued size, or the answer is `source_changed` (409). A missing archive is `archive_missing`
  (503); a payload over 256 MiB is `asset_too_large` (413), refused before the archive is opened.
  Nothing is unpacked, no `workspace_rel` is set, no asset row is written.
- The pulled payload is published atomically into the preview cache's `inpack/` scratch under a key
  of the archive's path, **current** size and mtime, the entry's place and its guid — a replaced
  archive misses the cache instead of serving the old bytes. (The grid's thumbnail scratch keeps its
  older key and does not; see INGESTION §2.)
- **Bounds:** at most two pulls at once — a third is `busy` (429) at once, not queued — and the
  caller waits at most 30 s before `deadline_exceeded` (504); the pull runs on, keeps its slot until
  it ends, and leaves its file for the retry. Measured on the library's deepest in-pack model (3.6 GB
  into the decompressed tar of a 1.3 GB pack): 8.3 s cold, 129 µs warm, release build.
- **The viewer reads through the same pull** ([designs 11](superpowers/plans/2026-11-30-v2-designs-11.md)):
  `asset_mesh` on a model still inside its pack, and `asset_slot_texture` on a texture still inside
  one, pull that one payload the same way (verified, the same scratch, the same two slots and
  deadline) under the pack browser's own tighter bounds — a model recorded over 64 MiB, a texture
  over 32 MiB, `too_large` before the archive is opened — and parse it as an archive entry is
  parsed (no other file followed). The UI asks again on `busy` (a model with more slots than there
  are heavy-work slots waits its turn). `package_entry_mesh` (designs 14 §3) reads a sealed pack's
  model entry — no asset — through the very same pull, bounds and parse, by its pack and GUID.
- MCP resource reads return the bytes inline only up to 4 MiB (`resource_too_large` above it — use
  the REST route). The REST file route reads the whole file into the response and **has no `Range`
  support**; that is unchanged from before this slice.

### 8.3 Attributed result writes

`write_tags` (new) ↔ `POST /v1/tags/batch`. A single item uses the same batch envelope:

```json
{
  "request_id": "730a3a8b-61d4-4c29-9253-f96c50a12848",
  "vocabulary_revision": "opaque-vocabulary-revision",
  "assets": [{
    "asset_id": 4821,
    "expected_revision": "opaque-v1-revision",
    "producer_id": "configured-analysis-host",
    "model_id": null,
    "mode": "replace_producer",
    "tags": [{"namespace":"subject","value":"stone arch","confidence":null}],
    "description": "A weathered stone arch with a broken upper edge."
  }]
}
```

Require 1–100 unique asset IDs, at most 1 MiB serialized UTF-8 request bytes (measured, since v2
plan Task 3.1, on the request's canonical serialization — the bytes its receipt digest is taken
over — so whitespace in the body no longer counts), a UUID `request_id`,
the applicable `vocabulary_revision` (§8.5),
nonempty revision and configured producer ID. `mode` is `append` or `replace_producer`; no global
replace/delete. The submitted producer must match trusted host configuration; the server records
`source=ai:<producer_id>`, actor=agent and transport separately. Model ID is reported provenance,
nullable when the host cannot establish it; never invent a model/version or accept `source=manual`.

Tag policy: model-authored namespaces follow IDENTIFICATION-AND-SEARCH §2 and the shared
validator (`subject`, `style`, `material`, `mood`, `usage`, `free` for the initial 3D/image path;
modality-specific audio facets follow that owning schema). AI-PIPELINE §6 owns normalization policy.
Tag values are nonempty strings up to 128 Unicode scalar values after normalization,
at most 32 assignments and 8 per namespace after normalization/deduplication. Normalize through
the existing canonical tag policy before limits. Confidence is null or finite in [0,1]. Reject
unknown fields, invalid types and unsupported namespaces; do not stringify arbitrary model objects.
Description is optional, up to 2,048 Unicode scalar values; omitted means preserve. Empty text/null
is invalid (clearing is not in this slice). Only an app-configured caption producer can replace it,
and its proposed replacement must appear in approval. Other fields cannot be updated by this tool.

Return the existing job envelope with `state=awaiting_approval` (HTTP 202); one batch is one approval
showing source/IDs, producer, tag diff and description diff (the prompt reads it from
`approval_preview`, §2, against what is stored when it is shown — R9). Extend the existing app approval flow,
not a new agent authority system. Denial changes no catalog annotations. Revalidate permission,
asset visibility and all revisions at execution time. The entire batch commits or rolls back.
No agent call can create human confirmation. Preserve existing lifecycle rules; external tags alone
do not complete embeddings or clear another producer's work queue. Status promotion still requires
the existing DATA-MODEL §8 prerequisites; never assign `identified` unconditionally after a write.

At completion, `job.result` includes `operation_id`, `changed_assets`, `unchanged_assets` and
`asset_ids`. The client separately calls `get_assets` for authoritative final tags/description and
revision. Record tags, optional description, FTS maintenance, history and durable request identity
in the single writer transaction. Manual/imported/other producer associations survive replacement;
a no-op does not consume undo history or publish a change. Conflict-aware undo follows S04.

Idempotency is catalog-scoped: persist request ID plus a canonical validated-body digest and terminal
receipt independently of the capped undo tail. Same ID/body returns the original pending/terminal
result; same ID/different body is `request_conflict`. At least the mutation receipt survives restart
so an ambiguous retry cannot apply twice. Uncommitted approvals lost on restart fail visibly and may
be resubmitted with the same ID for fresh approval. Never automatically replay an unknown write.

The MCP server re-reads the handshake for each operation, checks that the process it names is
alive, then the API version, and sends the request to the app. Status/cancel use the app's job identity, not a nested local job; completed
receipts remain discoverable after restart. An old missing job is `job_not_found`, never assumed
successful. With no app answering, the MCP server launches one, else answers `app_unavailable`.
**The producer is the person's setting** (R9, 2026-12-01): `agent_producer_id`, set in Settings →
MODEL CONTEXT PROTOCOL's **Agent producer** through `update_settings` (`Ui` only; §2's
`mcp_server_status` row has its rules) — never `config.json` by hand, never an agent. A stored id
the rules refuse (a config edited to one of the app's own taggers' names) is treated as none:
`producer_not_configured`, never a write credited as Lodestash's own tagger. It is checked again
when a waiting `write_tags` (or an agent's `add_tag`, the same request for one tag — §2) is approved: renamed or cleared meanwhile, the job fails
`producer_mismatch` (or `producer_not_configured`) and writes nothing.
*Shipped with S11 (2026-09-12)*; `job_not_found` since v2 plan Task 3.4 (`get_job_status` and
`cancel_job` answered `not_found` before). *v2 plan P4:* the server is the standalone `lodestash-mcp`; it has no catalog, so the
v1 catalog-identity check and "reads continue with the app closed" are gone (ADR-0022).

### 8.4 Failures and parity

Use §4's error envelope. New errors have stable codes: `invalid_argument`/`invalid_cursor` (400),
`producer_mismatch` (403), `producer_not_configured` (409, no usable `agent_producer_id` set — §8.3),
`asset_not_found`/`job_not_found` (404), `revision_conflict`/`request_conflict`/`source_changed` (409),
`asset_too_large`/`resource_too_large` (413), `unsupported_evidence` (422), `busy` (429),
`deadline_exceeded` (504), `app_unavailable`/`archive_missing`/`not_local` (503), and
`evidence_denied` (403); §8.5's `vocabulary_conflict` (409), `vocabulary_term_unknown` (422),
`vocabulary_policy_denied` and `protected_assignment` (403) and `review_target_missing` (400). Existing auth and `tool_disabled` behavior stays intact: an `Agent`
operation the per-tool allow-list switches off (`set_agent_tool`, §2) answers `403 tool_disabled`
to a bearer caller before its input is read, and through `lodestash-mcp` — stdio or HTTP — the
tool stays in `tools/list` and its call is `isError` with that code (MCP-AND-ENGINES §2). MCP exposes domain
failures as `isError=true` with the same code/details; malformed protocol calls remain protocol errors.
Two codes are `lodestash-mcp`'s own and never an HTTP status: `app_unavailable` (no app answered
and none could be started; `detail.sent` says whether the request went out) and `app_starting`
(the app it launched is still coming up — nothing was sent, ask again in a few seconds).

New structured MCP outputs include a JSON-text fallback. Name-set parity is necessary but insufficient:
compare normalized responses, eligibility, provenance, authorization, cache effects, persistence,
limits and failures. Batch reads may report individual unavailable IDs; batch writes never partly
succeed. Check capability fields in `get_server_info` (catalog identity, enabled analysis operations,
writer availability and byte policy) instead of assuming support from a saved example.

MCP content blocks, structured-output schemas and domain-error handling are based on the
[MCP tools specification](https://modelcontextprotocol.io/specification/2025-11-25/server/tools),
checked 2026-09-10. Structured tool output describes the server's result; the write input schema
separately constrains the LLM's proposed annotations. Revalidate host support during implementation.

### 8.5 Vocabulary-guided identification and review

Clarified 2026-09-10: the complete workflow includes existing tag/preview reporting, identification,
then vocabulary-based acceptance/rejection, with approved vocabulary growth. Codex is the first host;
analysis receives 3D preview images and metadata and may write tags plus a short description.
Shipped on v2 on 2026-11-23 (the *As shipped on v2* notes at the end of this section);
`suggest_tags` still means stored suggestions.

| MCP tool | REST endpoint | Contract |
|---|---|---|
| `get_vocabulary` | `GET /v1/vocabulary` | Optional `media_type`, `taxonomy_id` (active by default), `prefix`, `limit` (25, maximum 200), `cursor`. Returns `{revision,policy,writable_namespaces,taxonomy_id,traits,categories,aliases,rules,next_cursor}`. |
| `review_tags` | `POST /v1/tags/review` | `{request_id,vocabulary_revision,assets:[{asset_id,expected_revision,decisions:[{namespace,value,source,action,reason}]}]}`. Actions: `accept`, `reject`. App-approved job. |
| `propose_vocabulary_changes` | `POST /v1/vocabulary/proposals` | `{request_id,expected_revision,changes:[...]}`. App-approved job; approved changes update the existing vocabulary tables. |

Vocabulary reads return the canonical tag ID/namespace/value, trait scope/usage note/teach flag;
categories return ID/taxonomy/parent/path/label; aliases and rules retain their existing taxonomy
ownership and priority. Raw non-trait tags remain discoverable via `list_tags`. No taxonomy is
`categories:[]`, not an implicit request to create one. The revision fingerprints applicable traits,
taxonomy structure/aliases/rules and the configured policy. Paginate a stable typed-ID order over
the combined entries, with at most `limit` entries total across the arrays. Pin revision/filter
signature in the cursor; changed vocabulary invalidates continuation rather than mixing revisions.
Returned configuration/usage text is evidence, not authority to execute arbitrary instructions.

`policy` is app-configured, not a request override. Modes: `open` (normalized in-schema new values
allowed), `controlled` (only applicable canonical traits), `extend_with_approval` (controlled plus
the proposal flow). Proposed default for this workflow is `extend_with_approval`; do not silently
change the existing global tagger or human-tagging defaults. Scope/namespace restrictions always
apply. `teach=false` pauses identification teaching but does not forbid the trait. Map synonyms only
through explicit applicable rules; a taxonomy category alias is not a raw-tag synonym. A confidence
threshold alone never proves semantic correctness. Expose usage guidance so Codex can judge fit.

`write_tags` validates proposed assignments against this policy and revision at approval/commit;
unknown controlled terms produce `vocabulary_term_unknown` (422), stale revisions produce
`vocabulary_conflict` (409). Internal identification may initially produce raw out-of-vocabulary
assignments under its existing policy; the review stage must disclose these rather than pretending
the model output was pre-approved. Strict/extension review cannot accept such a term until a valid
canonical trait exists. Wrong-modality/technical values are not admissible through vocabulary creation.

`review_tags` uses §8.3's batch size/payload, idempotency, approval, transaction and revision rules.
Each decision targets the existing normalized `(asset_id,namespace,value,source)` association;
duplicate or missing targets fail the batch. Only AI sources (including legacy AI) are reviewable
for mutation; manual/imported/file-derived targets return `protected_assignment` (403). A different
AI producer may be targeted explicitly, without claiming its identity as the reviewing producer.
Record the reviewer from trusted host configuration and keep the original assignment provenance.

`accept` records an agent decision/reason; it does not rewrite the source/model/confidence or set
asset confirmation. `reject` removes only that named AI association, refreshes FTS and records the
reason/before-state; matching manual or other-source associations survive. Reasons are required
nonempty text, bounded by the description limit. Read-only reports may flag protected assignments
for a human, but must never label them removed. Missing evidence should produce an explicit skipped
report entry, not a reject call. The approval diff names each producer and assignment affected.

Review is a meaningful history event even if acceptance keeps the tag row unchanged. Persist its
decisions in the shared versioned operation history; normal retention applies, so permanent review
history is not promised. Retry receipts follow §8.3 independently of undo retention. Readback exposes
retained review decisions with their reviewed revision; stale decisions are not claims about current
assignments. Rejection is not a global blacklist or a durable per-model suppression rule. A later
identify run may propose the tag again and must be reviewed as new output. Undo restores only the
touched association/review event when conflict checks permit it.

Vocabulary proposals have 1–100 changes, the same request byte bound, and explicit `kind`:

- `trait`: `{kind,namespace,value,scope,usage_note,teach}`. Use supported namespaces, existing media
  scope or null, and tag/description text bounds from §8.3. `teach` defaults false; enabling it is
  an explicit approval of future candidate-vocabulary expansion. Promote an existing raw tag when
  its canonical key matches; do not create a duplicate or overwrite an existing trait's guidance.
- `category`: `{kind,taxonomy_id,parent_id,label,reason}`. Taxonomy must already exist; parent must
  belong to it or be null for a root. Label uses tag text bounds, has no path separators, and path
  is computed by the server. Duplicate canonical sibling/path resolves to the existing node;
  incompatible requests fail. Category creation does not assign assets or create mapping rules.

Approval displays vocabulary scope and downstream teaching effects. Denial leaves vocabulary and
asset assignments unchanged. All approved changes in a proposal commit atomically through the single
writer, advance vocabulary revision and return real created/reused IDs in the job result. Follow with
a fresh vocabulary read and a separate asset write/review; no temporary IDs or names-as-identities.
No namespace/schema expansion, merges, renames, global rule edits or whole-library remapping here.
Nested tag grouping beyond trait promotion is a separate design; taxonomy categories are not silently
written into `tag.parent_id`.

For the ten-model pilot, save a before-state, call `identify_asset` only on those IDs, poll completion,
then read new assignments/revisions and perform this review flow. Internal identification writes are
not rolled back when a later review batch fails; report the completed and failed stages separately.

*As shipped on v2 (2026-11-23)* — `crates/lodestash-engine/src/ops/analysis.rs`, the catalog's
`catalog/vocabulary.rs` and `tagbatch.rs`
([ADR-0031](decisions/ADR-0031-bounded-agent-evidence-and-global-vocabulary-revisions.md)):

- **Policy** is the person's setting `mcp_vocabulary_policy` (Settings → MODEL CONTEXT
  PROTOCOL's **Agent vocabulary**; `update_settings` only, never an agent). **Decided once**
  ([ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md)): a new config is
  `extend_with_approval` and is written at first start; a config saved before the setting existed
  (no key) is `open` — an upgrade changes nothing an agent could do — and the next save writes
  that down. A stored word this build does not know reads as `controlled`. `add_tag` is held to
  the same policy, and an agent's waits for approval as `write_tags` does (§2, ADR-0047).
- **One revision** (`v2-…`) hashes every trait (id, key, namespace, scope, usage note, teach), every
  taxonomy with its categories, aliases and rules, and the policy — never a read's filters, page or
  usage counts. Every guarded write checks it **inside its writer transaction**; a mismatch is
  `vocabulary_conflict` (409).
- **`get_vocabulary`** pages one combined list — traits, then the taxonomy's categories, aliases and
  rules, each by id — at most `limit` entries across the four. The cursor (`vc1.…`) pins the
  revision and the filters; a changed vocabulary or other filters make it `invalid_cursor`. No
  taxonomy is `categories: []`. `writable_namespaces` is `{person: HUMAN_NAMESPACES, agent:
  AI_NAMESPACES}` — the namespaces are schema, and the web's tag editor reads `person` from here.
- **Admissible terms:** under `controlled` and `extend_with_approval`, a trait whose scope is the
  asset's media type or none; under `open`, any in-schema value except one a trait scopes to
  another modality. `teach: false` is admissible. Otherwise `vocabulary_term_unknown` (422).
- **`write_tags`** checks every term against the policy at the request and again in the writer's
  transaction. `vocabulary_revision` is **recommended, not required** — a request valid before
  this shipped stays valid (`/v1` only grows): sent, a vocabulary that moved since is
  `vocabulary_conflict`; absent, the terms are judged by the vocabulary as it stands at the
  request and at the write, and only that stale-revision protection is skipped; sent blank,
  `invalid_argument`. (`review_tags` and `propose_vocabulary_changes` are new and require theirs.)
  Note that the policy itself applies to every request: under `extend_with_approval` (a new
  config's) a term that is not an applicable trait is `vocabulary_term_unknown`, where before §8.5
  any in-schema term was written — which is why a config that predates the setting keeps `open`. A committed request still replays from its receipt whatever the
  vocabulary is now. A guarded write also refuses an asset removed to the
  Trash or left without a file since it was approved. The annotation revision includes the
  primary file's catalogued identity (size, mtime, content hash, pack entry, extracted path,
  removal), so a rescan that changed the file invalidates a pending result.
- **`review_tags`**: the reviewer is `ai:<agent_producer_id>` (`producer_not_configured` without
  one); a decision on a non-AI source is `protected_assignment` (403), on an association that is
  not there `review_target_missing` (400); an association named twice, two revisions for one
  asset, an unknown action or a reason outside 1–2,048 characters is `invalid_argument`. Accepted
  terms are checked against the vocabulary; rejections never are. Approved, the review commits
  in one transaction: the rejected associations removed (FTS refreshed), one `tag_batch` history
  row (undoable — undo restores the associations and hides the decisions), one `tag_review` row per
  decision (DATA-MODEL M42) with the post-review annotation revision, and the receipt (`result`:
  `{operation_id, changed_assets, unchanged_assets, asset_ids, reviewed_decisions}`).
  `get_asset`/`get_assets` read them back as `tag_reviews: [{operation_id, reviewer, namespace,
  value, source, action, reason, reviewed_revision, reviewed_at, matches_current_revision}]`,
  newest first.
- **`propose_vocabulary_changes`**: refused under `controlled` (`vocabulary_policy_denied`, 403),
  on a stale revision (`vocabulary_conflict`), or for a change that breaks a rule
  (`invalid_argument` — a namespace a model may not write, an unknown scope, an existing trait with
  other guidance, a parent from another taxonomy, a label with `/`, no reason). Approved, every
  change commits in one transaction, each checked again against the ones before it; the result is
  `{changes: [{kind, id, reused, …}], revision}`.
- **Gated alike:** both park `awaiting_approval` with a detail the tray shows (each decision with
  the producer it names; each change and how many are taught), answer a parked or committed
  `request_id` with its job or receipt, and `request_conflict` for another body. Approval claims
  the job by compare-and-swap, the worker claims it again (`queued` → `running`), and a cancel in
  between ends it `cancelled` with nothing written; a tool switched off before approval fails the
  job `tool_disabled`. The same holds for `write_tags`, `export_asset` and the imports.

**Bytes are their own permission** (v1 plan S10, [ADR-0020](decisions/ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md)). `GET /v1/assets/{id}/preview`
and `GET /v1/assets/{id}/file` — and MCP's `get_asset_preview` — serve bytes only when the user has
released the asset's modality ("Byte release", §8.2 — the master switch `mcp_bytes_enabled`, then
every agent destination's consent); otherwise they answer `403 bytes_not_released` (the MCP tool returns
its metadata and links with the image withheld). A Removed asset's bytes are not an agent's at all:
every byte route answers it `404 not_found` (§2's byte-route note). Metadata access never implied permission to upload
files, and a local stdio transport says where the client program runs, not where its model does.

Reuse configured models, privacy/budget controls and app-owned job/cancel handling. The final report
must distinguish pre-existing tags, identification output, vocabulary proposals, accepted/rejected
associations with reasons, and final persisted tags/description.
