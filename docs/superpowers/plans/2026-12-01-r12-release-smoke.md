# R12 — A current release build, smoke-tested without installing it

> 2026-12-01 · board card **R12** (Release lane), from `main` at `a946a71` (R2–R11 in). The owner
> was away and asked for the recommended option; each choice is under *Choices*.

**Governing docs:** the [R1 plan](2026-11-30-r1-installer.md) (what `bun run release` does);
the desktop README ("Running it", "Not your real library", "Logs"); HANDOFF §3–§4; TECH-STACK §6
(the notices). The as-built description lives there; this file records what was found and decided.

## As built

- **The release.** `bun run release` (unsigned, Rust 1.96.0, its own `CARGO_TARGET_DIR`): exit 0.
  `cargo about --fail` passed the allow-list unchanged. Copied, with a `sha256sum`-format
  `.sha256` beside each, to `G:\GameDev\lodestash-release-artifacts\1.0.0-a946a71\` (HANDOFF §3);
  `G:\GameDev\lodestash-r1-artifacts\` is left as it was and superseded.

  | File | Bytes | SHA-256 | R1 |
  |---|---|---|---|
  | `Lodestash_1.0.0_x64-setup.exe` | 12,846,243 | `dd644e0f5a48fb87e2b6342b6775ad0ac5f8239dbe164c59b60c787711f5b43c` | 12,348,638 |
  | `Lodestash_1.0.0_x64_portable.zip` | 17,740,695 | `c415fe8e80dff792d8adfa6a84fdcbfdab442349f2ef469cf602601163851766` | 16,977,242 |
  | `lodestash-desktop.exe` (in the zip) | 40,550,912 | | 38,553,088 |
  | `lodestash-mcp.exe` | 8,951,296 | | 8,655,872 |
  | `THIRD-PARTY-NOTICES.txt` | 467,757 | | 460,716 |

- **The notices' delta** (448 crate versions, was 439; none removed, no version moved): R3's
  `tracing-appender` 0.2.5 and its `symlink` 0.1.0; R4's `exr` 1.74.3 with `bit_field` 0.10.4,
  `lebe` 0.5.3, `multiversion` 0.8.1, `multiversion-macros` 0.8.1, `target-features` 0.1.6 and
  `zune-inflate` 0.2.54.
- **The app gate on a release binary.** `LS_APP_BIN=<lodestash-desktop.exe>` makes
  `web/e2e/lib/app.mjs` run that exe (every instance the gate starts) with no
  `LODESTASH_WEB_DIST`, so the UI is the one compiled in, and the `lodestash-mcp.exe` beside it;
  it builds neither `web/` nor the app, only the debug `fixture-catalog`. The profile overrides,
  and the refusal to start without them inside the temp directory, are the debug run's.
- **A new part of the gate, `binary`**, on either build: ABOUT's `version` is Cargo's, `build` a
  short hash, `notices` true exactly when the file is beside the exe (and opening them goes as
  far as the refused desktop, 503, rather than 404), and the card says the same — title, build
  line, the notices button offered or struck; the app's log file is in the profile's
  `config/logs`; `lodestash-mcp` over stdio on the same profile (`LODESTASH_APP` the same exe):
  initialize, `tools/list`, `get_server_info` (the app's version, `stdio`), `search_assets`
  "beaver", exit 0 within 3 s of stdin closing, and its own log in the profile. On a release
  only: the exe's PE subsystem is windows (2), `lodestash-mcp`'s console (3); `/` serves the
  embedded UI's module script.

## Findings

1. **The relink-folder check raced its own file moves** — failed on both the debug and the
   release build, the same way: `404 /v1/assets/22…24/thumb`. The check starts on the Library,
   rescans to add three frames, then moves them away; the Library, told by the feed, asked for the
   new cards' thumbnails just as the files went. A real 404 for a vanished file, counted by the
   gate as a page error. Fixed in the gate: the check goes to Settings before it touches files
   (where the rest of it happens anyway). Not an app bug.
2. **Log files are dated in UTC.** At 22:58 local (UTC−5) on 2026-11-30 the app wrote
   `lodestash-app.2026-12-01.log`: `tracing-appender` rotates on UTC dates, and the line
   timestamps are UTC too. The docs said "a file a day" and "each midnight" without saying whose.
   Documented (desktop README "Logs", USER-GUIDE's bug-report step, `lodestash-log`'s module doc)
   and pinned by `lodestash-log`'s `the_files_date_is_utcs`.
3. **The installed exe and the portable exe differ by three bytes.** Tauri's bundler marks the
   copy it puts in the installer with its bundle type (`__TAURI_BUNDLE_TYPE_VAR_NSS`); the exe in
   `target/release`, which the portable zip takes, keeps `…_UNK`. Nothing in Lodestash reads it
   (no updater, ADR-0039). The gate ran the zip's exe; the installer's is that exe with the
   marker changed. `lodestash-mcp.exe` is byte-identical in both. Left as is.
4. **`LICENSE.txt` is CRLF now** (1,086 bytes; R1's was 1,065, LF): the release copies the
   checkout's `LICENSE`, which `core.autocrlf` turns to CRLF on Windows. Same text; harmless.
5. Everything else the card listed held on the release build: the embedded UI, the log in the
   overridden profile's `logs/`, ABOUT at `Lodestash 1.0.0 · build a946a71 · API v1 · catalog
   schema 43` with the notices button active, no console (PE subsystem), and the MCP session.

## Choices (the owner away: the recommended option, each recorded)

1. **`LS_APP_BIN`, not `LODESTASH_APP_BIN`.** The gate's own knobs are `LS_*` (`LS_APP_ONLY`,
   `LS_BROWSER_CHANNEL`), and it strips every `LODESTASH_*` from the app's environment: a
   `LODESTASH_` name would read as one of the app's own overrides.
2. **The new checks run on both builds** where they mean something (ABOUT, the log file, the MCP
   session), so the debug gate keeps them honest between releases; the subsystem and the embedded
   UI only on `LS_APP_BIN`.
3. **The portable zip's exe is what was smoke-tested**, extracted into a scratch folder — the
   installer is never run here (hard rule). The installer's contents were listed and its two exes
   extracted (`7z`) to compare hashes (finding 3).
4. **UTC documented, not changed.** `tracing-appender` has no local-time rotation; a custom
   appender would be more code to keep than the surprise is worth. Revisit if a user is confused.
5. **The artifacts folder is named by version and the build's short hash** (`1.0.0-a946a71`) —
   the hash ABOUT shows, so a report can be matched to its build.

## Not done

- **Install, launch from the Start menu, the window, uninstall** — R7's clean-VM run. The window
  mode (WebView2, the remembered geometry, single instance, ADR-0034's wake) was not run on the
  release binary: no window on this machine.
- **`--background` launched by `lodestash-mcp`** on the release build: in the smoke the app was
  already running, so the MCP server forwarded to it and launched nothing.
- **Signing** — no certificate (ADR-0039).
- **"No console" is proven statically** (the PE subsystem), not by watching a launch.

## Gates

Run 2026-11-30/12-01 in the R12 worktree, `CARGO_TARGET_DIR=G:/GameDev/lodestash-r12-target`
(deleted after), Rust 1.96.0:

- `bun run release`: exit 0 (above).
- `node web/e2e/gate.mjs --app` **on the release** (`LS_APP_BIN`, the zip's exe): 1,413 checks,
  0 failed; 104 states, 1,225 of 1,225 anchors match the contract (180 differ where real data
  does, each with its reason). Before the relink fix: 1,413, 1 failed (finding 1).
- `node web/e2e/gate.mjs --app` **on the debug build**: 1,411 checks, 0 failed; 104 states,
  1,225 of 1,225 anchors. Before the fix: 1,411, 1 failed (the same).
- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets --all-features`, `RUSTFLAGS=-D warnings`: 0 warnings.
- `cargo test --workspace`: 1,156 passed, 0 failed, 26 ignored, in 66 test binaries and 8 doc-test runs.
- `bun run scripts:test`: 51 of 51.
- `bun run web:check`: svelte-check 494 files, 0 errors, 0 warnings; styles, imports, icons and
  API types clean.
- `node scripts/check-docs.mjs`: 0 dead references (164 warnings, none in a doc this card touched).
  `node scripts/check-board.mjs`: 0 stale citations.
