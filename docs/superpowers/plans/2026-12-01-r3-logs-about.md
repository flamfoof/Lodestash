# R3 — a log file and a panic record; About and Help in the app

> 2026-12-01 · board card **R3** (Release lane; [release-readiness review](../../reviews/2026-11-30-release-readiness.md)
> §8 Batch 3: M8, M9, S10; scope [ADR-0039](../../decisions/ADR-0039-release-1-0-scope.md)). From
> `main` at `436a024` (R1 merged: the notices beside the exe). The owner was away and asked for the
> recommended option; each choice is under *Choices*.

## M8 — the log file and the panic record

**Found.** `lodestash-desktop/src/lib.rs` installed `tracing_subscriber::fmt()` on stderr with
`lodestash_desktop=info` (so the engine's and the API's `info` lines were dropped), and the release
exe is GUI-subsystem: stderr goes nowhere. No `panic::set_hook` anywhere. `lodestash-mcp` logged to
stderr only.

**Built — `crates/lodestash-log`** (new; linked by both binaries, no catalog, engine or server
code, so `lodestash-mcp/tests/deps.rs` still holds):

- **Where** — `logs_dir_from(var, local_data, platform_handshake)`: `LODESTASH_LOGS_DIR` when set;
  under a profile override, inside it (`<LODESTASH_CONFIG_DIR>/logs`, else
  `<LODESTASH_CACHE_DIR>/logs`) or, with only the catalog or the handshake overridden, **no file**;
  otherwise the person's `%LOCALAPPDATA%\Lodestash\logs` (`dirs::data_local_dir`), which
  uninstall's *Delete the application data* already removes (`nsis/hooks.nsh`; the hook test now
  checks the logs path too). `LODESTASH_ENGINE_JSON` naming the platform handshake is not an
  override, as in `boot::Profile` — an app `lodestash-mcp` launched is still the person's.
- **Files** — `lodestash-app.<YYYY-MM-DD>.log` and `lodestash-mcp.<YYYY-MM-DD>.log` (neither
  prefix is the other's, so each binary prunes only its own), `tracing-appender` 0.2.5's daily
  `RollingFileAppender`, `max_log_files(7)` — it prunes when it opens (every start) and at each
  rollover. Used **blocking**: each event is one unbuffered write, so nothing logged before a crash
  waits in a buffer or a background thread.
- **Never in it** — `redact`: the value after a secret's name (`token`, `api_key`, `apikey`,
  `secret`, `password`, `lodestash_session`, `authorization`, `cookie`; `=` or `:`, quoted or not,
  Rust's Debug and JSON forms), `Bearer <x>` / `Basic <x>`, `?code=` / `&code=` in a URL, and a
  bare `sk-…` key. `Redact<M>` wraps both writers (file and stderr). The code still must not log a
  secret: the scrubber reads names, not values.
- **The panic record** — `install_panic_hook` (once per process): `error` on target
  `lodestash::panic` with the message, the thread, `file:line:column` and
  `Backtrace::force_capture()`, then the previous hook. The release profile strips symbols, so a
  release backtrace is frame addresses.
- **`init(process, default_filter, dir)`** — stderr and the file, one `EnvFilter` (`RUST_LOG` or
  the default), the hook, and a first line naming the folder. Never stdout.

**Wired.** The desktop: `run()` calls it first, with `lodestash_api::handshake_path()` as the
platform handshake and `warn,lodestash=info` (every Lodestash crate at `info`); `boot::set_logging`
keeps the answer for ABOUT. `lodestash-mcp`: `main()` with `warn,lodestash_mcp=info` and its own
`launch::platform_handshake_path()` (now `pub`). Both crates lose their direct
`tracing-subscriber` dependency.

## M9 + S10 — ABOUT

**Drawn first** (PROVENANCE 2026-12-01 row; contract state `settings+about`; screenshot
[`settings_about.png`](../../design/screenshots/2026-12-01/settings_about.png)): a last card after
RECENT IMPORTS AND EXPORTS, wells in the *Auto-identify* row's shape — **Lodestash 1.0.0** over
`build · API · catalog schema`; Catalog, Config, Models, *Logs · the last 7 days*, each a mono path
and **Open folder**; **MIT licence** with **View third-party notices**; **Help** with **User guide
↗** and **Release notes ↗**. Prototype `3462d6432c873c11`; 121 states, 1321 anchors (+13).

**Built — the operations** (`Ui` only, so MCP ↔ REST is unchanged):

- **`app_info`** `GET /v1/about` → `AppInfo {version, build, api, schema, license, folders:
  [{place, path, exists}], notices, user_guide_url, release_notes_url}` (`ops/system.rs`). Version
  `CARGO_PKG_VERSION`; licence and repository from `Cargo.toml` (`about.rs`: `LICENSE`,
  `REPOSITORY`, `user_guide_url()` = `<repo>/blob/main/docs/USER-GUIDE.md`, `release_notes_url()` =
  `<repo>/releases`); schema from the reader, `null` while not ready; models from `models_dir()`
  (none for an engine not on the person's profile).
- **`open_app_place`** `POST /v1/system/open-place` `{place}` — `catalog | config | models | logs`
  opened as a folder, `notices` as the file, through the existing `Desktop::open`. The place is
  named; the engine resolves it; no path is accepted. Missing place or not on disk → `404`; no shell
  → `503`.
- **What only the shell knows** — `AppShell {build, logs_dir, install_dir}`, set by
  `boot::serve` (`Engine::set_app_shell`) in every mode: the build is `LODESTASH_BUILD` from the
  desktop's `build.rs` (the environment's when a pipeline sets one, else `git rev-parse --short=7
  HEAD`, rerun when `HEAD` or its ref moves; none without git); the logs folder is what `init`
  opened; the install folder is the exe's, where R1 puts `THIRD-PARTY-NOTICES.txt`.

**Built — web.** `features/settings/AboutCard.svelte` (+ `about.ts`: `versionLine`,
`aboutFolders`, `LOG_DAYS`), last in `SettingsScreen`; `SettingsApp` reads `app_info` (re-read with
`config` and `jobs`, as `models_status` — a download makes the models folder) and calls
`open_app_place` / `open_external`. A place with no path says why in its line; a folder not on
disk, and the notices on a build without them, keep their buttons inert with the reason as tooltip
(`Button`'s `unavailable`). Gallery `#settings-about`; app-gate state `settings+about`.

## Choices (the owner away: the recommended option each time)

1. **`tracing-appender`, not a hand-written writer.** The review suggested "no new crate"; the
   lead's brief said to use `tracing-appender`. It is Tokio's, MIT, and brought one new crate
   (`symlink`, MIT/Apache); its daily rotation and start-up pruning are what a hand-written writer
   would re-implement. Tradeoff: no size cap — a day's file is as big as that day's logging.
2. **A crate of its own (`lodestash-log`)** rather than a copy in each binary: one home for the
   location rule and the scrubber, which the API's secret test also uses. Tradeoff: a ninth
   workspace member.
3. **Blocking writes.** One syscall per event at `info` is cheap; a non-blocking writer would lose
   its queue on a crash — the case this card is for.
4. **Scrub every line as well as not logging secrets.** Defence in depth: a name-based scrubber
   cannot catch a bare token, so the existing rule (nothing logs one) stays primary and tested.
5. **Seven files per binary**, no size cap (Choice 1).
6. **The default filter widened** from `lodestash_desktop=info` to `warn,lodestash=info`: the
   engine's and the API's `info` lines (scans, passes, the MCP child's lines) are what support
   needs; other crates stay at `warn`.
7. **An override with nowhere of its own keeps no file** rather than writing beside the catalog —
   a test must never write into the person's folder, and a stray `<catalog>.logs` beside a fixture
   would be clutter.
8. **`open_app_place` with a named place**, not a path: the page cannot make the shell open
   anything else. A new operation rather than widening `reveal_asset` (which takes an asset id).
   It lives under `/v1/system/`, the desktop seam; **`app_info` does not** (`/v1/about`): it is a
   read of the engine, and the app gate fences every `/v1/system/` request as a desktop action
   (`DESKTOP_SEAM`) — the first app-gate run, with it at `/v1/system/about`, failed that fence.
9. **The build hash from the desktop's `build.rs`**, not the engine's: a commit rebuilds only the
   leaf crate; `LODESTASH_BUILD` from the environment wins, so a release pipeline can pin it.
10. **No update check of any kind** (ADR-0039 point 4): *Release notes ↗* opens the GitHub
    Releases page; nothing is fetched.
11. **Schema and API version shown** (the review's M9 list) in the version line.

## Tests

- `lodestash-log`: the location rule (own, overrides, `LODESTASH_LOGS_DIR`, the platform
  handshake, empty variables); `redact` (14 forms scrubbed, 6 left alone); file names; a start
  prunes to seven and leaves the other binary's files and anything else; the file gets each event
  unbuffered and scrubbed; `tests/panic_record.rs` — a panic on a named thread is in the file with
  its message (scrubbed), thread, `panic_record.rs:<line>:` and `backtrace:`.
- `lodestash-api/tests/no_secret_in_logs.rs` — now also writes the real log file
  (`lodestash_log::file_writer`) beside the capture, and checks both for the session cookie, the
  sign-in code, the handshake's bearer token, the MCP access token (revealed to the session) and a
  cloud API key (saved through Settings).
- `lodestash-engine/tests/about.rs` — `app_info` with no shell and with one; `open_app_place` opens
  only the app's own places that exist, `503` with no shell, `404` otherwise.
- `lodestash-desktop/tests/serve.rs` — the spawned `--serve` writes `lodestash-app.*.log` into
  `<LODESTASH_CONFIG_DIR>/logs`, and `/v1/about` names that folder.
- `lodestash-mcp/tests/log_file.rs` — the binary logs to its file and stderr, nothing on stdout.
- `lodestash-protocol/tests/catalog.rs` — `app_info`, `open_app_place` among the UI's operations.
- `web/src/features/settings/AboutCard.test.ts` — the version line, the folder rows, Open folder by
  place (inert where nothing is there), the notices, the two links, loading and failure.
- `scripts/nsis-hooks.test.mjs` — the logs folder is under `%LOCALAPPDATA%\Lodestash`.

## Not done

- **A size cap** on a day's file (Choice 1).
- **The installed exe's backtrace has no symbol names** (`strip = "symbols"`); shipping PDBs or a
  symbol server is not in 1.0.
- **`THIRD-PARTY-NOTICES.txt` gains `symlink`** (MIT/Apache-2.0, allow-listed) at the next
  `bun run release`; not regenerated here (cargo-about is the release's tool).
- **The app gate's ABOUT shows the sandbox's folders and an inert notices button** (a debug build
  has none beside it); the real install's card is R7's rehearsal.

## Gates

On `main` at `436a024`, Rust 1.96.0, a target directory of this worktree's own
(`G:/GameDev/lodestash-r3-target`, removed after). `cargo fmt --all --check` clean; `cargo clippy
--workspace --all-targets --all-features` with `RUSTFLAGS=-D warnings` clean; `cargo test
--workspace` 1109 passed, 0 failed, 25 ignored (72 result lines). `protocol-schema`
regenerated (two operations, four types). `bun run design:tokens` — 365 tokens, 0 problems (none
added). `bun run design:contract` / `design:check` — 121 states, 1321 anchors, prototype
`3462d6432c873c11`. `bun run web:check` clean (482 files; generated types match the schema).
vitest 867 passed (77 files). `bun run scripts:test` 51 passed. `node web/e2e/gate.mjs --gallery`
— 1620 checks, 0 failed (`settings-about` 13/13). `node web/e2e/gate.mjs --app` — 1350 checks, 0
failed (`settings+about` 13/13 on real data). `check-docs` 0 dead references; `check-board` 0 stale
citations.

*Surprising:* the first app-gate run failed two checks with nothing wrong on screen — `app_info`
was at `/v1/system/about`, and the gate fences every `/v1/system/` request as a desktop action
(*Choices* 8). The first gallery run measured the wrong box for `about.folder`: a list's titles
are bound text, a span of their own, so the well is three up, not two. One contract extraction
timed out booting `unity+pack+sound` under the machine's load; the rerun was clean.
