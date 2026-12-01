# MCP Server & Engine Integration

> **v2 (2026-11-16).** The MCP server is a standalone binary, `lodestash-mcp`, that talks to the
> running app over `/v1` and never opens the catalog
> ([ADR-0022](decisions/ADR-0022-mcp-is-a-standalone-thin-client.md), superseding ADR-0011).
> §2 describes it as built in v2 plan P4; the in-process server and `lodestash-desktop --mcp` are
> gone.

How AI clients (Claude, Claude Code, IDEs) and the **Unity editor** find and retrieve assets from the
catalog. This is where "identify and retrieve into the engine" is delivered. **Unity is the primary
integration target;** Unreal editor integration is planned for a later phase (§4).

> Reviewed for the analysis workflow 2026-09-10. The proposed
> [asset-analysis design](MCP-ASSET-ANALYSIS.md) extends the existing server; its exact tool/REST
> contracts live in [ENGINE-API §8](ENGINE-API.md#8-proposed-asset-analysis-contract).
> *Shipped on v2 2026-11-23:* `get_asset_evidence`, `get_vocabulary`, `review_tags` and
> `propose_vocabulary_changes` are catalog operations — tools and routes together, ENGINE-API
> §8.2 and §8.5 ([MCP analysis port plan](superpowers/plans/2026-11-23-v2-mcp-analysis-port.md)).
> *Shipped on v2 2026-11-23:* the destination/modality byte consent
> ([ADR-0032](decisions/ADR-0032-agent-destination-consent.md); ENGINE-API §8.2 "Byte release") —
> enforced by the app on every byte path, so this server needs no policy of its own: an image it
> fetches for an answer, a preview and a resource read are each refused `bytes_not_released`
> without the asset's modality consented to. No tool reads or changes the consent. A host's
> `clientInfo` is its own say-so and the server's access token is shared, so a host with nothing
> else gets the most restrictive consent among the person's destinations; and a host the person
> labels **remote** — a label, not something Lodestash can check, since a host on this machine may
> still forward bytes to a cloud model — never receives audio.
> *Built 2026-12-01 (R14):* a destination can hold **its own access token**
> ([ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md)); a host configured with it is
> told apart and gets that destination's consent alone, and loses its access when the token is
> revoked or the destination removed. Below, "Streamable HTTP" and "Registration".

Verify MCP protocol specifics against the current spec (revision **2025-11-25**) and Claude specifics
against the `claude-api` skill before implementing.

---

## 1. Two control planes, one backend

```
                         ┌──────────── Lodestash app: /v1 over the core ────────┐
                         │   catalog · search · preview-render · export      │
                         └───▲───────────────────────────────▲───────────────┘
        HTTP (127.0.0.1 + token)                               │   HTTP (127.0.0.1 + token)
          ┌──────────────────┴─────┐                  ┌────────┴──────────────────────┐
          │ lodestash-mcp (stdio)  │                  │ Unity editor plugin (primary)  │
          │  ▲ AI clients: Codex,  │                  │ (Unreal: planned, later phase) │
          │    Claude Code, IDEs   │                  └────────────────────────────────┘
          └────────────────────────┘
```

- **MCP** is the **AI control plane** — for LLM clients that reason and decide which assets to pull.
- **Local HTTP/JSON API** is the **deterministic integration plane** — for the Unity plugin and any
  scripting. Plugins do **not** speak MCP; they speak REST. (Unreal plugin will use the same API when
  added.) Its full contract — endpoints, the token handshake, entity shapes, project registration and
  the import queue — lives in [`ENGINE-API.md`](ENGINE-API.md).
- Both are thin frontends over the same `lodestash-core` operations — implemented once. **Every MCP
  tool maps 1:1 onto a REST endpoint** ([`ENGINE-API.md`](ENGINE-API.md) §2), so the two planes can't
  drift. The canonical request/response **entity shapes** (asset summary/detail, package, job) are
  defined once in [`ENGINE-API.md`](ENGINE-API.md) §3 and referenced from here.

---

## 2. MCP server

*Rewritten 2026-11-16 for v2 plan P4 ([ADR-0022](decisions/ADR-0022-mcp-is-a-standalone-thin-client.md)).*

- **A standalone thin client.** `lodestash-mcp` is its own binary. It links the protocol catalog
  (`lodestash-protocol`), **`rmcp`** (the official Rust SDK) and a blocking HTTP client — never the
  catalog, SQLite, the engine or the server; `crates/lodestash-mcp/tests/deps.rs` fails the build if
  one enters its tree. Every tool is answered by the running app's `/v1` API.
- **Tools are the catalog.** The tool list is the catalog's `Agent` operations: name, description
  (the operation's summary) and input schema come from `lodestash-protocol`, and MCP behaviour hints
  from the operation's effect (`Read` → read-only; `Gated` → destructive; none open-world). One
  generic path serves every tool: input → the operation's HTTP request (`OpSpec::request`) → the app
  with the bearer token from `engine.json` → the answer. There is no per-tool code, so the MCP↔REST
  1:1 rule holds by construction.
- **The app's REST answer is the tool's answer** — the shapes in [`ENGINE-API.md`](ENGINE-API.md)
  §2–§8, unchanged. A JSON body is the tool's structured content and the same JSON as text,
  including REST's containers (`{results}`, `{tags}`, `{packages}`, `{projects}`, `{collections}`,
  `{assets}`) and REST's default limits (search 50, `find_similar` 20) — the v1 MCP tools' bare
  arrays and their own defaults are gone. An `image/*` body (`get_asset_preview`) is an MCP image
  block. A non-2xx answer is `isError: true` carrying the app's error envelope (§4 of ENGINE-API).
  Input the operation's type refuses is `isError` with code `invalid`, and nothing is sent; an
  unknown tool name is a JSON-RPC error. `get_server_info` adds `mcp: {version, transport,
  handshake, port}` — this server's version and the handshake file and port it used.
- **Images that come with an answer** (2026-11-23, `src/tools.rs` `attach_images`). A JSON answer
  whose top-level `representations` lists images — `{mime_type: "image/…", url: "/v1/…"}`, as
  `get_asset_evidence` answers (ENGINE-API §8.2) — is followed by a GET of each URL from the same
  app with the same token, and each image is appended to the result as an image block after the
  JSON text, so the host's model sees the pixels the manifest names. A rule on the answer's shape,
  not code per tool: REST clients fetch the same URLs themselves. At most 4 images and 4 MiB; only
  the app's own `/v1/` paths (no other host, no `..`); an image the app refuses — bytes not
  released, a render past its deadline — is a text block saying so, never dropped silently.
- **Finding the app.** `engine.json` is read on **every** call (`LODESTASH_ENGINE_JSON` overrides
  the platform path), so an app started or restarted onto a new port is found. **The file is an
  address only while the process it names is running**
  ([ADR-0024](decisions/ADR-0024-the-boundary-fails-closed.md)): the request carries the session
  token, so `pid` is checked before the version and before anything is sent, and a file left by a
  dead app is never a place to send to — whoever holds its port now. A *running* app whose
  `api_version` is not `v1` is refused. When the file is missing, stale, or its port refuses, the
  server launches the app with `--background` — `LODESTASH_APP`, else `lodestash-desktop` beside
  the MCP binary, else the handshake's `exe` (only as an absolute local path to a file named
  `lodestash-desktop`), with a cleared environment refilled from a short allow-list (v2 spec §7) —
  and each call waits up to 20 s for a handshake that answers. **One app is
  launched at a time**: while the one this server started is still coming up, later calls wait for
  it and answer `app_starting` (ask again) instead of starting another; otherwise the tool answers
  `app_unavailable`. Both are `isError` results, not protocol errors, and their `detail` names the
  handshake file with the home directory as `~`. A launched app is detached, starts in its own
  directory, gets no stdio, and on Windows inherits none of the host's pipes.
  **Nothing is retried**: a request that reached the app and got no answer may still have been
  applied (ADR-0011's rule, kept).
- **Transport**: **stdio** (zero network surface of its own, exactly what Codex and Claude Code
  expect). stdout carries only JSON-RPC — logs go to stderr — and the process exits within about a
  second of stdin EOF, even with a call still waiting on the app.
  Optional **Streamable HTTP** for several clients on this machine (v2 spec §7: the app's "Enable
  MCP server" toggle runs `lodestash-mcp --http 4319`; same loopback + token + origin rules), on a
  **stable configurable port (default 4319)** — unlike the engine API's ephemeral port — since MCP
  clients configure a URL by hand. **Built 2026-11-22** ([plan](superpowers/plans/2026-11-22-v2-p8-mcp-http.md),
  MCP revision **2025-11-25**): `lodestash-mcp --http [port]` serves `POST /mcp` on `127.0.0.1`
  only — stateless (no `MCP-Session-Id`; GET and DELETE answer 405), one JSON object per request,
  the same tools and forwarding as stdio. Every request passes `Host` (`127.0.0.1:<port>` or
  `localhost:<port>`, else **421**), `Origin` (absent, or `http://<that Host>`, else **403**) and
  `Authorization: Bearer <token>` (constant-time, else **401**), in that order, before rmcp reads
  it; then `MCP-Protocol-Version` (2025-03-26 / 06-18 / 11-25 or absent, else 400 — a 2026-07-28
  client is told to fall back to `initialize`), a 4 MiB body cap (413) and 32 requests in flight
  (503). The token is `LODESTASH_MCP_TOKEN` (≥ 32 visible ASCII characters, or the process exits
  before binding; never minted, written or printed by the server, and not passed to an app it
  launches). Beside it the server admits each **agent destination's own token** (2026-12-01,
  [ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md)), from
  `LODESTASH_MCP_DESTINATION_TOKENS` (comma-separated, each held to the same rule): every token is
  compared in full on every request, and a request admitted with a destination's token carries it
  to the app as `X-Lodestash-Destination-Token`, so the app — not the server, and not the host's
  word — tells that destination apart and answers its consent alone. The app hands the tokens to
  the child it runs and restarts it when one is made, replaced or taken away. It prints its endpoint and leaves when stdin closes. **The app runs it** (2026-11-22,
  [plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md)): Settings → MCP's switch makes the
  engine start `lodestash-mcp --http <port>` from beside the app as its child, on the configured
  port (`mcp_http_port`, 1024–65535), with the app's own token in the child's environment only —
  forwarding to this app's handshake — and stop it when switched off, when the port or token
  changes, and when the app leaves. The token is kept until ↻ Regenerate (in the OS credential
  store on the person's own profile; held for the run on any other); a child that dies is reported
  and restarted after a growing wait (1, 2, 4, 8, 16 s; the count starts over once it has stayed
  up 60 s), then left off with its error until the person changes a setting — never while it is
  switched off or the app is leaving (2026-11-23). Only the person's own profile, or one whose config and handshake are both its
  own, runs it. The Settings → MCP card ([`UI-SPEC.md`](UI-SPEC.md) §11.5) shows
  endpoint + rotating token and gates tools by **literal per-tool allow-list** — enforced by the app
  on every call, so a switched-off tool answers `tool_disabled`; side-effecting import/export and tag-writing tools
  (`add_tag` too, ADR-0047) stay confirm-gated per call regardless. The old HTTP+SSE transport is deprecated — do not build
  on it.
- **The per-tool allow-list** (ALLOWED ACTIONS, built 2026-11-22 —
  [plan](superpowers/plans/2026-11-22-v2-p8-mcp-allowed.md)): one switch per tool, every one on by
  default; the person flips them in the card (`list_agent_tools` / `set_agent_tool`, `Ui` only —
  no tool, and a bearer caller is `403 denied`). The app's REST route consults the switch on every
  request, so one decision covers stdio, Streamable HTTP and a direct REST caller alike. **A
  switched-off tool stays in `tools/list`**: the list is the operation catalog's (`stdio.rs`
  checks it against the catalog), the server cannot know a switch without asking the app, and the
  stateless HTTP transport has no session to send `notifications/tools/list_changed` on — so a
  host that cached the list would be left with a stale one. Instead the call answers `isError`
  with `tool_disabled` and the detail "Enable it in Settings ▸ Model Context Protocol", and
  `get_server_info`'s `enabled_tools` names the tools that are on. **◇ Read-only** beside the
  rows (R14, 2026-12-01; ADR-0039 §7) switches off in one Settings write every tool whose catalog
  effect is not `read` — `write`, `job` and `gated` alike, read from the operation catalog through
  `list_agent_tools`' `effect`, never a hand list — and leaves the reads as they are; the toast's
  **Undo** writes back the list as it was.
- **Registration**: build `lodestash-mcp`, install it beside `lodestash-desktop`, and register it
  with the host — `codex mcp add …` / `claude mcp add …` and a generic stdio config are in
  [`crates/lodestash-mcp/README.md`](../crates/lodestash-mcp/README.md); see also
  [USER-GUIDE](USER-GUIDE.md#using-an-llm-through-mcp). Do not configure Vite's port as an MCP
  endpoint. A host given its destination's own token (ADR-0044) sends it as its bearer token over
  HTTP, or — over stdio — is started with `LODESTASH_DESTINATION_TOKEN` set to it; `get_server_info`
  then names the destination (`agent_destination`). A token that is not a usable one stops a stdio
  server before it starts; one the app no longer holds is `unauthorized` on every call. The app the server launches runs `--background`; on the person's own profile,
  opening Lodestash normally while it runs opens its window (ADR-0034), so a request waiting for
  approval can be approved.

> **Implementation status (v2 plan P4, 2026-11-16).** The 27 tools are the catalog's `Agent`
> operations, listed over stdio by the built binary and compared with the catalog in
> `crates/lodestash-mcp/tests/stdio.rs`. `suggest_tags` returns stored tags/confidences; it does
> not generate new proposals. The table below mixes shipped operations with broader target
> aliases (such as `retag` and `get_active_project`), which are not separate registered tools, and
> its *Output* column describes content — the containers are REST's (above). Bounded evidence
> manifests are still a proposed addition in ENGINE-API §8.2.

### Proposed MCP surface

**Tools (model-controlled):**

| Tool | Input | Output |
|---|---|---|
| `search_assets` | `query`, filters (`type`, `tags[]`, `category`, `format`, `min/max` size…), `limit`, `cursor` | paginated asset summaries (id, name, type, format, tags, thumbnail URI) |
| `semantic_search` | `query` (natural language), `type?`, `limit` | ranked summaries (embedding index), each with `match` — its share of the first result's score, relative ([ADR-0037](decisions/ADR-0037-an-ai-match-is-a-share-of-the-best.md)); empty when nothing is close ([ADR-0038](decisions/ADR-0038-an-ai-search-can-find-nothing-close.md)) |
| `list_libraries` | `limit?`, `cursor?` | libraries (id, name, kind, asset_count), cursor-paged ([ENGINE-API §8.1](ENGINE-API.md#81-discovery-selection-and-detail)) |
| `list_assets` | `source_id`, `package_id?`, `media_type?`, `status?`, `tag_state?`, `selection?` (ordered/random), `limit?`, `cursor?` | one library walked completely, or sampled — search ranks, this visits (§8.1) |
| `get_assets` | `asset_ids` (1–100), `source_id?` | full detail in the order asked, plus the ids that could not be returned (§8.1) |
| `find_similar` | `id`, `limit?` | ranked summaries most similar to the given asset (cosine over `vec_asset`) — "more like this" for agents |
| `get_asset` | `id` | full metadata (paths, dims/poly-count/duration, formats, tags, collections, category, license) |
| `get_asset_preview` | `id`, `kind?` (thumbnail/model_views), `view?`, `views?`, `max_dimension?` | **image content block** (base64+mimeType); audio → waveform image |
| `get_asset_evidence` | `id`, `kind?` (auto/thumbnail/model_views/text), `max_dimension?`, `views?` | the evidence manifest ([ENGINE-API §8.2](ENGINE-API.md#82-evidence-and-file-access)) **plus its images as image blocks** (up to 4 geometry views of a model, or the preview picture), and a file link; `denied` without byte release |
| `get_vocabulary` | `media_type?`, `taxonomy_id?`, `prefix?`, `limit?`, `cursor?` | traits, categories, aliases, rules; one revision; the policy; the namespaces each author may write ([ENGINE-API §8.5](ENGINE-API.md#85-vocabulary-guided-identification-and-review)) |
| `review_tags` | `request_id`, `vocabulary_revision`, `assets[]` (revision, decisions: namespace/value/source/action/reason) | job `awaiting_approval` → receipt; accept keeps, reject removes that one AI association (§8.5) |
| `propose_vocabulary_changes` | `request_id`, `expected_revision`, `changes[]` (trait / category) | job `awaiting_approval` → receipt with the real ids (§8.5) |
| `list_tags` | `prefix?` | tags with counts |
| `add_tag` / `retag` | `id`, `tags[]` | *(mutating — confirm)*: job `add_tag` `awaiting_approval` → receipt — one tag on one asset as the configured producer, the `write_tags` contract for a single tag ([ENGINE-API §2](ENGINE-API.md#2-endpoint-catalog--the-operation-catalog-as-routes), [ADR-0047](decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md)); held to the vocabulary policy like `write_tags` ([ENGINE-API §8.5](ENGINE-API.md#85-vocabulary-guided-identification-and-review)) |
| `write_tags` | `request_id`, `assets[]` (revision, producer, mode, tags, description) | job `awaiting_approval` → receipt; same contract as `POST /v1/tags/batch` ([ENGINE-API §8.3](ENGINE-API.md#83-attributed-result-writes)) |
| `list_collections` | — | collections (id, name, count) |
| `apply_mapping` | `taxonomy_id` | what the run did: assets assigned, pinned assignments kept, assets unmatched, rules run / skipped ([ENGINE-API §2](ENGINE-API.md)) |
| `identify_asset` | `id`(s), `tiers?` | runs/refreshes identification (tiers 0–4, [`IDENTIFICATION-AND-SEARCH.md`](IDENTIFICATION-AND-SEARCH.md) §3) for the asset(s) → `job_id` *(long-running)*; local models only — never the cloud tagger, whose runs are the person's ([ADR-0047](decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md)) |
| `suggest_tags` | `id` | proposed facet tags + confidences for review — read-only; nothing is written until accepted via `add_tag` |
| `list_packages` | filters (`publisher`, `category`), `cursor` | downloaded Asset Store packages (publisher, category, name, version, asset count) |
| `unpack_package` | `package_id`(s) | job id — unpacks + ingests one or many Asset Store packages *(long-running)* |
| `export_asset` | `id`(s), `dest_path`, `format?`, `with_dependencies?` | writes the selected asset(s) **+ their dependency closure** (a mesh plus its materials/textures) to an arbitrary **sandboxed** path, never the whole pack — **no editor required** *(side-effecting — confirm + sandbox path)* |
| `import_to_project` | `id`(s), `dest_subfolder?`, `with_dependencies?`, `project_id?`, `existing?` | imports the asset(s) + dependency closure **into a registered Unity project** (vs. `export_asset`'s arbitrary path). With the project's plugin polling, enqueues onto the shared import queue it drains on Unity's main thread; with none, Lodestash copies the files into the project itself and Unity imports them on next editor focus (§3; the answer's `bridge` says which). Returns a `job_id`; `409 project_not_registered` if no project is registered *(side-effecting — confirm)* |
| `register_project` | `project_path`, `unity_version`, `can_execute_main_thread` | registers the open editor so the model knows where "into Unity" means *(usually called by the plugin, exposed for completeness)* |
| `list_projects` / `get_active_project` | — | registered editors + which is active |
| `stage_asset` / `list_staged` | `id`(s), `project_id?` / `project_id?` | add to / read a **project's staging tray** (one `is_staging` collection per project, default: active — §2 agent loop) |
| `import_staged` | `existing?` (`skip` · `overwrite` · `ask`, ENGINE-API §5.4) | import the whole staged shortlist into the active project, as `import_to_project` does (copied in, or queued for a polling plugin); what lands in the project leaves the tray |
| `get_job_status` | `job_id` | progress/result for long ops |
| `cancel_job` | `job_id` | requests cancellation of a running job (idempotent; job flips to `cancelled`) |
| `get_server_info` | — | app + schema + API version |

**Resources (application-controlled), via URI templates:**
- `asset://{id}` → metadata (JSON).
- `asset://{id}/preview` / `thumbnail://{id}` → image blob.
- `asset://{id}/file` → **`resource_link`** to the on-disk file (never inline large binaries).
  *As built (v1 plan S12b; v2 plan P4):* `resources/read` of it answers with the bytes inline up to
  4 MiB. `lodestash-mcp` reads them from the app's `GET /v1/assets/{id}/file` — the same resolver
  and byte policy, an in-pack asset included, pulled and verified without unpacking
  ([`ENGINE-API.md`](ENGINE-API.md) §8.2) — and gives them the route's MIME type
  (`application/octet-stream`). A refusal is a JSON-RPC error carrying the app's envelope. It is
  the only template served; `asset://{id}` and the preview URIs above are not.

**Prompts:** a few canned workflows ("find and stage assets matching a brief"; "audit a collection for
missing tags/licenses").

### Returning previews — the rule
MCP content blocks: `text`, `image` (base64 `data`+`mimeType`), `audio`, `resource_link` (URI only),
embedded `resource`.
- **Images / 3D**: return an **`image` block** (server-rendered thumbnail/turntable frame, PNG/JPEG,
  ≤~1–2 MP) so Claude can *see* the asset — plus a `resource_link` to the real file.
- **3D models**: never inline `.glb`/`.fbx`; preview image + `resource_link`.
- **Audio**: a generated **waveform image** (directly viewable by Claude) + `resource_link` to the file
  (or an `audio` block where the client supports it).
- **Always pair a viewable preview with a `resource_link`** — the agent reasons over the preview; the
  consumer (engine plugin/export) fetches bytes by path/URI. *v2 (P4):* the pair spans two calls —
  `get_asset_preview` answers the image, and the asset's summary/detail carries the link
  (`file_resource_uri`, `file_url`); ENGINE-API §8.2's evidence manifest is where both meet in one
  answer.
- **A missing preview is a readable answer, never no content.** *v2 (P4):* `get_asset_preview` is
  the app's preview route — the image block when there is a preview; otherwise an `isError` result
  carrying the route's code (`not_found` when nothing could be rendered, `bytes_not_released` while
  the asset's modality is withheld — `detail.missing_consent` says which consent; `not_found` too for a Removed asset, whose bytes no agent route serves —
  ENGINE-API §2's byte-route note). It no longer adds a `resource_link` or a metadata block of its own:
  `get_asset` carries `file_url` and `file_resource_uri` (`asset://{id}/file`) for the bytes and the
  metadata to reason from. *(The v1 tool returned what it had — image, link and a JSON block naming
  the asset; before that it answered `Err` with no content at all.)* The route's `not_found` says
  "No such asset" for an asset that exists without a preview — a message P3's derived preview
  route should make precise.

*(Fixed 2026-08-29, and it was total: previews resolved for **0 of 60** sampled assets of every
type, so the agent plane could not see a single asset in the library. Two causes. The resolver was
handed only a **source path**, and the summary query fabricates `root_path/rel_path` for an in-pack
asset — a file that is not there — so every one of the 5,963 in-pack assets failed; and a
**material** has no pixels of its own, so decoding its `.mat` was never going to produce an image.
`preview_subject` (the engine's since v2 plan Task 3.1, `Engine::preview_subject`) now resolves
the whole subject from the catalog — verified on-disk path, in-pack locator for a surgical pull,
albedo texture for a shader ball — and the renderer (the engine's own since Task 3.1) uses the same
in-pack scratch the grid's own thumbnail route uses, so the two cannot
disagree. Same sample afterwards: **57 of 60**, the remainder being assets whose render genuinely
fails, which now answer with metadata instead of an error.)*

> **Desktop MCP settings** (UI-SPEC §16, FEATURES.md §6.5): the app's MCP card exposes a **literal
> per-tool allow-list** — one toggle per tool in the table above — plus the enable flag, port
> (default **4319**), and rotating token. Toggling a tool gates it on **both** planes (MCP↔REST 1:1);
> import/export tools stay per-call confirm regardless. Names in the UI must match this canonical
> inventory exactly. *Built 2026-11-22:* the card lists the catalog's `Agent` operations as the
> engine answers them (`list_agent_tools`), so the names cannot differ; a switched-off tool stays
> listed and is refused at the call (§2, "The per-tool allow-list").

Realistic agent loop (into the open editor): *"find low-poly stylized rocks under 5k tris, show the
top 6, stage the 3 I pick and tag them `level-3`, then import them into my project under `Rocks/`"* →
`semantic_search` → `get_asset_preview×N` → `stage_asset` → `add_tag` → `import_to_project` →
`get_job_status` (the tag and the import each wait for the person's approval). The same loop ending in `export_asset` writes to an arbitrary path instead (no
editor needed). The whole entity/endpoint contract for these is in [`ENGINE-API.md`](ENGINE-API.md).

---

## 3. Unity integration (primary)

> **Two directions.** (1) Lodestash reads the Unity **Asset Store download cache directly off disk — no
> Editor required** — to browse, unpack, and ingest your owned library ([`INGESTION.md`](INGESTION.md)
> §2). (2) The editor plugin handles the *other* direction: importing a chosen catalog asset into the
> open project.

- **Plugin**: UPM C# package (`Editor/` assembly), `EditorWindow` UI, installed via Package Manager git
  URL.
- **How it talks**: a **thin client over the loopback HTTP API** ([`ENGINE-API.md`](ENGINE-API.md)) —
  it reads the handshake file for port+token, queries search (by tag or AI), fetches thumbnails from
  the preview endpoint, **registers the open project**, and imports **only the selected asset(s) plus
  their dependency closure** (Lodestash resolves `.meta`/prefab GUID references → the mesh + its
  materials + textures) into `Assets/<subfolder>/` — **never the entire package**. Select one or many
  across different libraries in a single import. Drag-and-drop into Project/Hierarchy via the
  `DragAndDrop` API is a nice-to-have.

### The closed round-trip — GUI **and** Claude land assets in the *open* editor

The plugin still does **not** speak MCP. Instead, **MCP and the plugin meet at one shared place: the
import queue** in [`ENGINE-API.md`](ENGINE-API.md) §5. That single rendezvous is what lets an AI agent
(MCP) and the desktop GUI both drop an asset into the same open project:

```
  Claude (MCP import_to_project)  ─┐
  Desktop GUI "Import"            ─┼──▶  lodestash-core  ──▶  per-project import queue
  Unity panel "Import"           ─┘        (resolves dep closure, stages bytes,
                                            checks dup-guard, returns job_id)
                                                          │
                          long-poll GET /v1/import-queue  ▼
                                   Unity plugin  ──▶  main-thread import
                                   (AssetDatabase.ImportAsset / Refresh)
                                                          │  POST …/ack {dest_path, guid}
                                                          ▼
                                   core writes import_record  ──▶  job = done
                                   (MCP get_job_status / GUI both observe it)
```

Step by step:
1. On panel open, the plugin **`register_project`** (project path, Unity version) → core marks it
   active.
2. A request from **any** caller (`import_to_project` over MCP, or `POST /v1/import` from the GUI/panel)
   resolves the **dependency closure**, stages the bytes, runs the **dup-guard** check
   (`import_record` on `(asset, project)`), and appends an import request to that project's queue —
   returning a `job_id` immediately.
3. The plugin's **long-poll loop** drains the queue on Unity's **main thread**, writes files under
   `Assets/<subfolder>/`, calls `AssetDatabase.ImportAsset` / `Refresh`, and **acks** the real
   in-project path + GUID.
4. The core persists an **`import_record`** (provenance) and flips the job to `done`; MCP
   `get_job_status` and the GUI both see completion identically.

**With no plugin polling — Level 1** *(2026-11-30, V2-B1,
[ADR-0036](decisions/ADR-0036-level-1-copies-into-the-project.md))*. A project connected by the
wizard, or whose plugin has not polled its queue in the last minute (the plugin's heartbeat,
[`ENGINE-API.md`](ENGINE-API.md) §5.1), is not sent to the queue: steps 3–4 are done by Lodestash
itself — it copies the closure into `Assets/<subfolder>/` (fenced away from every library and the
Asset Store cache, atomically, never over a file it did not put there) and writes the same
`import_record`, and Unity imports the files on next editor focus (ENGINE-API §5.7). Each new
file brings its own `.meta`, so its GUID — and the references between the files copied together —
survive, unless the project already has that GUID; the job's result counts the GUIDs kept, those
reassigned, and the references nothing in the project answers to (`guids_kept`,
`guids_reassigned`, `outside`; [ADR-0040](decisions/ADR-0040-level-1-carries-each-files-meta.md)),
so an agent can say what may need re-pointing. The answer's
`bridge` (`copy` | `plugin`) tells the agent which happened; the approval gate is the same either
way. Until the plugin exists — it is 1.1
([ADR-0039](decisions/ADR-0039-release-1-0-scope.md)) — every import is Level 1.

**If no project is registered**, `import_to_project` returns `409 project_not_registered` with a
clear "open the Lodestash panel in Unity" message — and the agent **falls back to `export_asset`**
to a path. This is exactly how "do it from Claude" in [`USER-GUIDE.md`](USER-GUIDE.md) Step 6 works.

- **Reference patterns** (community, unofficial): CoplayDev/unity-mcp (C# UPM package + bridge over a
  local socket), IvanMurzak/unity-mcp, CoderGamester/mcp-unity. They confirm the "C# editor agent
  executes operations on external commands" pattern — the import-queue here is the same idea with
  Lodestash core as the broker.
- **Constraints**: editor must be open/listening; asset import must run on Unity's main thread; large
  binaries travel by path/URL, not inline; **dependency resolution is within a package** (cross-package
  references are flagged for the user; a Level 1 copy keeps each file's GUID unless the project
  already has it, and counts what it could not keep — ENGINE-API §5.5, §5.7). A **render-pipeline
  mismatch** (pack targets Built-in, project runs URP/HDRP) is surfaced as an import advisory, not an
  error — see [`ENGINE-API.md`](ENGINE-API.md) §5.4 and [`DATA-MODEL.md`](DATA-MODEL.md) §12.

### 3b. Two MCP topologies (both supported)

`import_to_project` works the same regardless of **where the MCP client runs**:

1. **Claude Desktop / a remote IDE drives a separate editor.** The user has the Unity panel open
   (registered); Claude reasons over previews and calls `import_to_project`; the asset lands in that
   editor via the queue above. The MCP server is `lodestash-mcp` (stdio), answered by the local
   Lodestash app.
2. **Claude Code / Cursor running *in the Unity project folder* (Unity-side MCP client).** A developer
   working alongside the editor registers the Lodestash MCP server in their project
   (`claude mcp add lodestash -- <path to lodestash-mcp>`) and asks it to find + import
   assets into the very project they're in. **No new surface** — it's the same `import_to_project`
   flow against the already-open editor; only the client's *placement* differs. Use **stdio** for this
   single-developer case; reserve **Streamable HTTP** for when multiple/remote clients must reach one
   running instance (same loopback + token + origin rules — §5).

In both, the plugin remains a pure REST client; MCP only ever enters through the shared import queue.

---

## 4. Unreal integration (planned, later phase)

- **Plugin**: `.uplugin` with a C++ editor module (Slate tab) and/or **Python Editor Scripting**;
  import into `/Content` via `UAssetImportTask` / `FAssetToolsModule` / `EditorAssetLibrary`.
- **How it talks**: same shape — a Slate tab as a **thin client over the HTTP API**.
- **Reference**: Epic now ships an **official, experimental "Unreal MCP" inside the editor** (UE 5.8) —
  an in-editor MCP server any client can drive over local HTTP (toolsets from `UToolsetDefinition` C++
  / `unreal.ToolsetDefinition` Python). Treat as a moving target. Community: kvick-games/UnrealMCP,
  flopperam/unreal-engine-mcp.
- **Constraints**: experimental APIs; imports run on the editor/game thread; scope to browse+import.

---

## 5. Security, async, versioning

**Loopback security:**
- Bind the HTTP API to **`127.0.0.1` only** (never `0.0.0.0`).
- Require a **per-session bearer token** the GUI generates and hands to plugins (written to a
  user-readable file the plugin reads, or shown in the UI to paste); validate `Origin`/host headers —
  blocks other local processes and DNS-rebinding-style attacks.
- **stdio MCP opens no network surface of its own** (child process over pipes; `lodestash-mcp` is a
  loopback client of the token-gated API, like the plugin) — a security argument for stdio as the
  default. Streamable HTTP MCP (`lodestash-mcp --http`, §2) applies the same loopback + token +
  origin rules, and refuses a rebinding `Host` before it looks at the token.
- Treat all tool inputs as untrusted: validate and **sandbox `export_asset`/`apply_mapping` paths**
  (no traversal), rate-limit, and **confirm mutating/destructive ops server-side** (don't rely solely
  on the client's human-in-the-loop).

**Async / long-running ops** (export batches, re-indexing, embedding): return a **job id immediately**
and expose `get_job_status`; emit MCP progress + `list_changed`/resource-update notifications. Keep each
`tools/call` response fast. (The spec's task-augmented execution is an alternative once stable.)

**Versioning:** pin the negotiated MCP protocol version (support 2025-11-25 with graceful fallback);
version your own surface (`catalog.v1.*` tools / `/v1/` REST) so plugins/clients detect compatibility.
Additive changes are safe; breaking changes get a new version. `get_server_info` reports app + schema
version; plugins check on connect and degrade gracefully.

---

## 6. Bottom line

- **MCP server**: `lodestash-mcp`, a standalone `rmcp` stdio binary that answers every tool through
  the app's `/v1` API — the surface in §2, previews as `image` blocks, file bytes behind
  `asset://{id}/file`, never inline large binaries.
- **Engine plugins**: **Unity** is primary — a thin client over the loopback HTTP API
  ([`ENGINE-API.md`](ENGINE-API.md)), importing into `Assets/`; Unreal plugin is planned for a later
  phase. Both reuse the same core operations as MCP.
- **One backend, two planes**: MCP for the AI, REST for deterministic tooling — **1:1 operations**, so
  they never drift.
- **The Unity round-trip closes at the import queue** (§3): GUI and Claude (`import_to_project`) both
  land assets in the *open* editor; the plugin executes on the main thread and acks back an
  `import_record` (provenance + dup-guard). With no plugin polling, Lodestash copies the files in
  itself and records the same `import_record` (Level 1, §3). Falls back to `export_asset` when no
  project is registered.

**Top risks**: editors must be open/listening; main-thread import constraints; community Unity
servers are unofficial; Epic's Unreal MCP is experimental and shifting (and Unreal support is a
later-phase addition anyway). Mitigate by keeping MCP as the AI-control plane and REST as the
reliable engine plane over one shared backend.
