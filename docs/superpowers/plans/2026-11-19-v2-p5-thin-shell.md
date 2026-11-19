# v2 P5 — The Thin Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development or
> superpowers:executing-plans. Tasks state interfaces, tests and done criteria (owner's global
> CLAUDE.md §6); they do not script every line.

**Goal:** `lodestash-desktop` becomes a window onto the engine's loopback server and nothing else:
no `#[tauri::command]`, no `lodestash://`, no IPC capability, and the old
`crates/lodestash-desktop/ui/` gone with everything only it used.

**Architecture:** [v2 spec](../specs/2026-11-16-v2-architecture-design.md) §2, §6, §8;
[ADR-0021](../../decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md),
[ADR-0022](../../decisions/ADR-0022-mcp-is-a-standalone-thin-client.md),
[ADR-0024](../../decisions/ADR-0024-the-boundary-fails-closed.md). Parent plan:
[`2026-11-16-v2-rewrite.md`](2026-11-16-v2-rewrite.md) (its global constraints apply; this file
replaces its P5 outline). What P3 left in place: [`2026-11-18-v2-p3-api.md`](2026-11-18-v2-p3-api.md)
Tasks 3.2 and 3.5 *As built* (`--serve`/`--background`, the one-time code, `static_ui.rs`, the
overrides) and [`ENGINE-API.md`](../../ENGINE-API.md) §1.

**Branch:** `v2/p5-thin-shell` off `rewrite/v2`. Not pushed.

**The tradeoff accepted.** The window is a browser of a local server. Anything that needs the
desktop must now be an engine operation backed by a deliberately added shell seam
(`lodestash_engine::ops::Desktop`: reveal, open, the folder dialog) — there is no back door through
IPC. That makes a native capability slower to add (operation + seam, not one command), and it
makes the page's origin `http://127.0.0.1:<ephemeral port>`: browser storage is per origin, so
what `web/` keeps in `localStorage` does not survive a restart of the window until the port is
made sticky or the preference becomes a `/v1` setting (listed under Gaps).

**Order:** 5.1 → 5.2 → 5.3 are sequential (same crate). 5.4 can follow in any order. 5.5 closes.

---

### Task 5.1: The window is a client of the server

**Files:** `crates/lodestash-desktop/src/{lib,window,landing,boot,headless,devserver}.rs`,
`crates/lodestash-desktop/shell/` (new), `tauri.conf.json`, `Cargo.toml`;
`crates/lodestash-api/src/{lib,static_ui}.rs` (one query).

- **Start-up order** (spec §8): tracing → ORT path → `--mcp` refusal → mode → *(window)* single
  instance → the window opens **at once** on the shell's own page → the engine starts on its own
  thread → the server binds → a one-time code is minted in-process → the window goes to
  `<origin>/session?code=…`. The window never waits for the engine before it exists.
- **`landing.rs` (no I/O):** `session_url(origin, code)`, `engine_origin(port)`
  (`http://127.0.0.1:<port>` — never `localhost`, a different origin to the server's rule),
  `loggable(url)` (the code is never logged), `Notice` (what the window says: `starting`,
  `migrating{from,to}`, `failed{code,message}`; `Notice::for_status(&EngineStatus)` is `None` only
  for `Ready`), and `Gate` — the navigation rule.
- **The status path.** The shell's page (`shell/index.html` + one stylesheet + one script, a Tauri
  asset; the words travel in the query and are placed with `textContent`) covers every case the
  server cannot speak for itself: starting, migrating, `catalog_locked` (no server is bound — the
  owner's handshake is not written over, as `--serve` exits 3), any other failed start (served, as
  `--serve` does, so an agent reads the same reason), `no_catalog_location`, the API failing to
  bind (`api_unavailable`), and a build with no UI (`ui_missing`, asked through a new
  `ServerState::has_ui`). After `Ready` the status belongs to the web UI (`/v1/status`, the feed).
- **Navigation.** `Gate::may_navigate` allows the shell's own page (`tauri://localhost`,
  `http(s)://tauri.localhost`) and the origins the shell itself opened (`Gate::open`: loopback
  `http` only) — compared by scheme, host and port, user-info refused. `on_new_window` always
  denies. Capabilities: none (`capabilities/` is deleted; a page of another origin gets no IPC in
  Tauri 2 without one, and there is no command to call).
- **One window.** `tauri-plugin-single-instance` (new dependency → TECH-STACK), registered first:
  a second launch focuses the window (`unminimize`, `show`, `set_focus`) and exits before any
  engine starts. **Profiles** (`boot::Profile`): a process pointed elsewhere by `LODESTASH_CATALOG`
  / `_CONFIG_DIR` / `_CACHE_DIR` / `_ENGINE_JSON` is another app — no single-instance (it must not
  focus the person's real window instead of opening), no remembered geometry, and its webview
  store under its own cache/config dir. Two launches on one overridden catalog meet at the catalog
  lock instead, and the second shows `catalog_locked`.
- **Debug: Vite of `web/`.** `devserver::start(engine_origin)` spawns `bun run dev` in `web/` with
  `LODESTASH_ENGINE=<engine origin>` and answers `http://localhost:5180`. **The server's origin
  check is not weakened.** The proxy (`scripts/dev-proxy.mjs`, wired in `web/vite.config.ts`)
  applies the same rule one hop out: an `Origin` equal to `http://<the Host the request
  addressed>` is the UI's and is presented as the engine's origin; any other `Origin` is forwarded
  unchanged and the engine refuses it. Only a Vite **this process started** is used — a server
  already on the port is not handed the sign-in code (its target is unknown, and it may not be
  Vite); then, and with `LODESTASH_WEB_DIST` set, the window uses the UI the engine serves.
- `--serve` / `--background` keep their behaviour and share `boot::{start_engine, serve}` with the
  window. ADR-0024's handshake rules are untouched: written by `lodestash_api::serve`, removed on
  a clean exit only while it names this pid.
- Window: 1440×900, floor 900×600 (ADR-0009), created in code (`tauri.conf.json` lists none).

- [ ] Unit tests: the session URL (engine and dev origin); a logged URL never carries the code;
  the gate (own page on each platform's asset origin; nothing before `open`; the opened origin;
  other port / `localhost` vs `127.0.0.1` / https / user-info / look-alike hosts / `file:` /
  `data:` / `javascript:` refused; only a loopback `http` origin can be opened); every non-ready
  status has a notice and `Ready` has none; a notice round-trips through the query; the profile
  rule; the flags; `has_ui`; the dev port and the env name match `web/vite.config.ts`;
  `scripts/dev-proxy.test.mjs` for the origin translation
- [ ] `crates/lodestash-desktop/tests/serve.rs` and the MCP launch/e2e tests pass unchanged
- [ ] Spawned-window smoke tests (`tests/window.rs`, `#[ignore]` — they open a real window, on
  temp dirs under every override, and the test ends the process): a ready start lands on the UI
  through `/session`; a held catalog shows the notice and leaves the owner's handshake alone; a
  page that tries to leave the origin is refused
- [ ] Commit `feat(desktop): the window is a client of the engine's own server`

### Task 5.2: Delete the commands, the scheme and the old UI

**Files:** `crates/lodestash-desktop/src/{lib.rs,protocol.rs}`, `capabilities/`, `ui/` (deleted);
`crates/lodestash-engine/src/tests_engine.rs`; `docs/design/tokens.css`,
`scripts/design/check-tokens.{mjs,test.mjs}`; `.gitignore`.

- `lib.rs` keeps `run()` and the module list. The 108 commands, `AppState`, the `ls:changed`
  bridge and `generate_handler!` go; `protocol.rs` (five `lodestash://` routes) goes;
  `tauri-plugin-dialog`, `lodestash-core`, `-ingest`, `-ai`, `serde` leave the crate's
  dependencies (`rfd` keeps the dialog backends the plugin selected).
- Everything only the old UI used goes with it: the `legacy` block and the `.frame[data-density]`
  rules in `tokens.css` (and the checker's `legacy` exemption), the assertion in the engine's
  `config_unreadable` test that read `ui/src/App.svelte`.
- Tests that covered only deleted code are deleted and listed in the report; no gate is weakened.

- [ ] `grep -rn "tauri::command" crates` is empty; no `register_uri_scheme_protocol`; no
  `invoke_handler`
- [ ] `cargo test --workspace`, clippy, fmt; `bun run design:tokens`, `design:check`, `design:test`
- [ ] Commit `refactor(desktop)!: no commands, no lodestash://, no ui/ — the shell is a window`

### Task 5.3: Root scripts and the run guide

**Files:** root `package.json`, `scripts/dev.mjs`, `crates/lodestash-desktop/README.md`,
`README.md`.

- `setup` installs `web/`; `build` builds `web/`; `check` is `web:check`; `e2e` is the web gate.
  `dev` runs the debug app (which starts Vite itself — only the app knows the engine's port);
  `dev:release` builds `web/` then runs the release app, which embeds it.
- [ ] Each script runs and means what its name says; the README describes the three modes, the
  overrides and how to run the window on a fixture profile
- [ ] Commit `chore: root scripts and the run guide point at web/`

### Task 5.4: Docs agree

`TECH-STACK.md` (the crate row, the frontend build, the new plugin, §5.1/§5.2 where they describe
the old viewer and e2e as current), `ARCHITECTURE.md` where it names the shell, `ENGINE-API.md` §1
(the window's start-up, profiles, the debug origin), the v2 spec §8 (*As built*), `KANBAN.md`
(V2-P5, and cards this makes false), `docs/design` notes that say the legacy tokens still exist.
`node scripts/check-docs.mjs`, `node scripts/check-board.mjs`.

- [ ] Commit `docs: the shell as built`

### Task 5.5: Gates and the rewrite plan's P5 entry

All of: `cargo test --workspace`; `cargo clippy --workspace --tests -- -D warnings`;
`cargo fmt --all --check`; `grep -rn "tauri::command" crates`; the MCP e2e + launch tests against
the real binary with `--background`; `bun run web:check`; `bun run web:test`;
`node web/e2e/gate.mjs --gallery`; `node scripts/check-docs.mjs`; `node scripts/check-board.mjs`.
The rewrite plan's P5 entry is ticked with an *As built* note.

---

## Gaps — what the old commands did that no `/v1` operation does yet

Nothing here is dropped silently: the engine still has the behaviour (the writer's `Op`s, the read
model's queries); what is missing is the **operation** the web UI would call. Each belongs to the
P7 screen that needs it — a screen's plan adds its operations, as P3 Task 3.6 did for the Library —
unless it says P8. Counted against the 108 commands and five scheme routes: 29 covered, 11
partial, 68 with no operation; the five byte routes are all `/v1` routes.

| Area | Old capability with no operation (or only part of one) | Owner |
|---|---|---|
| Engine status in the UI | a blocking screen while not `ready` after start, the `config_recovered` line (dismissible) and the standing `config_unreadable` line — the operations exist (`get_status`, `dismiss_config_recovered`, the feed's `status`); `web/` draws none of it | P7 (frame) |
| Sources and scanning | `add_source` (+ dialog), `sync_unity_cache`, `unity_cache_candidates`, `refresh_source_health`, `set_source_watch`, `source_excludes` / add / remove, `reload_library`; per-source `root_path`, `watch_enabled`, `last_seen_at`, `last_scanned_at` and `catalog_path` in `library_status` | P7 Unity Assets (+import, add source), Settings |
| Relink / retarget | `relink_preview`, `relink_source`, `retarget_preview`, `retarget_package` | P7 Library (inspector relink), Packages |
| Pickers | `pick_package_file` (a file dialog — `Desktop` has only `pick_folder`) | P7 Packages |
| Packages and the import dialog | `discover_package_folder`, `import_packages` (and the per-session discovery cache between them), `set_package_pinned`, `pack_dir_tree`, `set_pack_keep_cached`; `packages` rows lack indexed/unidentified counts, bytes, tris, by-type, pinned, keep-cached, archive path and presence | P7 Packages, Unity Assets |
| Browse | `folder_page` (Folders view), `set_appraise_focus`; `grid_page` extras — an id set, the links filter, sorts beyond the five, page numbers, `rel_path`, `size_tier`, `has_preview`; the tri-bucket and size-tier facet lists; `asset_detail` lacks `rel_path`, pack entry/archive path, `texture_asset_id`, `has_preview`; `related_assets` lacks the far end's media type | P7 Library (Folders view, pager) |
| Removal | `remove_from_library` retires the row and blacklists it in its source; `trash_assets` only soft-deletes | P7 Trash (ADR-0027) |
| Collections | `create_collection`, `delete_collection` | P7 Collections |
| Staging | `unstage`, `clear_staged` (ENGINE-API §2 names `DELETE /v1/stage`; the catalog has no such operation) | P7 Library (staging tray) |
| Taxonomy and mapping | `taxonomies`, `set_active_taxonomy`, `delete_taxonomy`, `add_category`, `rename_category`, `delete_category`, `list_rules`, `add_rule`, `delete_rule` | P7 Traits / Mapping |
| Trait vocabulary | `upsert_trait`, `unpromote_trait`, `set_trait_teach`, `set_trait_style`; `vocabulary`'s plain-tag rows, `teach`, manual/AI counts | P7 Traits / Mapping |
| Identify | `identify_all`, `pump_active`, `pump_progress`, `set_confirmed` (the one status a person sets — deliberately never an agent operation), `cloud_run_estimate` (the cap arithmetic lived only in the command) | P7 Identify |
| Jobs tray | `jobs` (the tray list; `cancel_job` needs an id only it supplied) | P7 (frame) |
| Models | `models_status`, `model_download`, `model_remove` | P7 Settings |
| Projects, import and export history | `recent_exports`, `undo_import_batch`, `recent_folder_exports`, `undo_export_batch`; `set_active_project` (registering again overwrites version, pipeline and last-seen) | P7 project switcher, Library (staging) |
| Agent approvals and Connect | `engine_approvals`, `engine_approve`, `engine_deny` (the engine has `approve_job` / `deny_job`; no operation), `engine_bridge` (port, whether a token is set) | P7 Connect wizard, Settings → MCP |
| Storage | `workspace_usage`, `reclaim_workspace`, `workspace_packs`, `preview_cache_usage`, `clear_preview_cache` | P7 Settings |
| Stats and duplicates | `duplicate_groups`, `near_duplicate_groups`, `tag_graph`, `asset_edges`; `library_stats` totals (bytes, tris, duration), by-pack, heaviest | P7 Stats, Duplicates |
| Settings extras | `api_presets`, `test_api_tagger`, `get_web_prefs` / `set_web_prefs` | P7 Settings |
| View preferences across restarts | the old shell kept them in `config.json` (`web_prefs`); `web/` keeps the inspector width in browser storage, which is per origin and the port is ephemeral — it resets with each launch of the window | P7 Settings (a prefs operation) or P8 (a sticky port) |
| Byte-route details | an unpainted material slot was `204`, `/v1` answers `404`; an unsupported medium was `415`, `/v1` answers `404`; a large file with no `Range` was a first-chunk `206`, `/v1` streams it whole (the intended fix, U11) | none — recorded |
| A window onto a background instance | spec §2: "a normal launch while a background instance runs focuses or opens its window instead". `--background` has no window to focus and a sign-in code can only be minted in its process, so a normal launch then shows `catalog_locked` with the reason and the 30-minute rule. Letting a bearer holder mint a UI session would make an agent the person | P8 — owner decision (e.g. `--background` runs the windowless Tauri loop so the single-instance callback can open a window) |
| External links | the navigation rule refuses every other origin and no operation opens a URL in the browser (spec §6 lists "open external URL") | P7, with the first screen that links out |
