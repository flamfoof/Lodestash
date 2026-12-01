# R23 — The final 1.0.0 build from `main`, re-proven, and the v31 upgrade on the release exe

> 2026-12-01 · board card **R23** (Release lane), from `main` at `64277d9` (R20, R21 and R22 in
> since R19's `86184d2`: catalog migration M44, undo and Overwrite keep changed files, an agent's
> `add_tag` gated and its identify never billed, export never replaces a file). The method is
> R19's (and R12's), unchanged; the upgrade check is new.

**Governing docs:** the [R19 plan](2026-12-01-r19-release-rebuild.md) and the
[R12 plan](2026-12-01-r12-release-smoke.md) (how a release is built and smoke-tested without
installing it, and what the gate's release checks mean); the desktop README ("Smoke-testing a
release without installing it", "Not your real library"); HANDOFF §3–§5; DATA-MODEL §13
"Lifecycle" (the v1-era backup); TECH-STACK §6 (the notices).

## As built

- **The release.** `bun run release` (unsigned, Rust 1.96.0,
  `CARGO_TARGET_DIR=G:/GameDev/lodestash-r23-target`): exit 0. `cargo about --fail` passed the
  allow-list unchanged. Copied, with a `sha256sum`-format `.sha256` beside each, to
  `G:\GameDev\lodestash-release-artifacts\1.0.0-64277d9\` (HANDOFF §3); `1.0.0-86184d2\` (R19) and
  `1.0.0-a946a71\` (R12) are left as they were and superseded.

  | File | Bytes | SHA-256 | R19 |
  |---|---|---|---|
  | `Lodestash_1.0.0_x64-setup.exe` | 12,917,898 | `6ba3423994551c46a301038d0ee8b3480c148df4d28e69217aa12f4a7f09783b` | 12,907,755 |
  | `Lodestash_1.0.0_x64_portable.zip` | 17,843,510 | `2ed9ea499e859cd82f74f89918c7e2f01a32a22eba7edfabdb7f2c0a1ad49d26` | 17,821,732 |
  | `lodestash-desktop.exe` (in the zip) | 40,816,128 | `41cc3a0780aecd1953de68102307435a7eb0acb40b08f726b4367f8a3d4ecdbd` | 40,752,128 |
  | `lodestash-mcp.exe` (both) | 8,977,408 | `b2f6536505876a22620109e287aa22518129a66391caf11c302e5dd0a85e700a` | 8,974,848 |
  | `THIRD-PARTY-NOTICES.txt` (both) | 467,757 | `bf2f46e252dfe525f9393daff374ec30008c8f9c154b555f31281f0d3e86b331` | 467,757 |

- **The notices' delta: none.** The file is byte-identical to R19's (and so to R12's): 448 crate
  versions. Neither `Cargo.lock` nor any `Cargo.toml` changed between `86184d2` and `64277d9`.
- **The installer against the zip** (`7z` listing and extraction; the installer was not run):
  the same four files. `lodestash-mcp.exe`, the notices and `LICENSE.txt` are byte-identical;
  `lodestash-desktop.exe` differs in the three bytes of Tauri's bundle-type marker
  (`…_NSS` in the installer, `…_UNK` in the zip), as R12's finding 3 recorded.
- **The smoke**, as R19: the zip extracted into a scratch folder, `LS_APP_BIN` at its
  `lodestash-desktop.exe`, `node web/e2e/gate.mjs --app`. No `LODESTASH_*` was set in the shell
  that ran it; the gate's own refusal to start the app outside its temp profile held.
- **The upgrade check (new): the release exe on a catalog v1 wrote.** The repo has no v31 catalog
  file — the lifecycle tests (`tests_lifecycle.rs`) build a v31 schema with today's migrations 1–31
  (`apply_migrations_up_to(31)`), which is v1's DDL but not v1's own writes. So a catalog was
  written by **`v1-final`'s own code**: its tree exported (`git archive v1-final`) into a
  throwaway folder, built with its own `CARGO_TARGET_DIR` (`G:/GameDev/lodestash-r23-v1-target`;
  both deleted after), and a short example program against v1's `lodestash-core` — `Catalog::open`
  (schema 31), one folder source of three 16×16 PNGs, `record_crawl`, `add_asset_tag` as the v1 UI
  wrote tags (`manual`: `stone` and `style:lowpoly` on `a`, `wood` on `b`, `stone` on `c`), two
  collections (`Props` = a, b; `Keepers` = c), `set_favorite` on a and c, a rating of 4 on b,
  `set_confirmed` on a. All of it in the session's scratch folder. Then the release
  `lodestash-desktop.exe --serve` on it, from a Node launcher that strips every inherited
  `LODESTASH_*`/`SIGLIP_*`, sets `LODESTASH_CATALOG`, `_CONFIG_DIR`, `_CACHE_DIR`,
  `_ENGINE_JSON`, `_MODELS_DIR` and `_LOGS_DIR` all under that folder, and refuses to launch
  unless each is set and inside it; signed in with the printed URL and read through `/v1` as the
  person.

## Findings

Nothing failed. The release gate passed on its first run, the debug gate too, and the upgrade
check on its first run; no fix was needed.

1. **ABOUT** on the release reads `Lodestash 1.0.0 · build 64277d9 · API v1 · catalog schema 44`,
   the notices beside the exe and offered; the log file is in the profile's `config/logs`; the
   exe's PE subsystem is windows (2), `lodestash-mcp`'s console (3); `/` serves the embedded UI's
   `main-BrRzdZwe.js`.
2. **The stdio MCP session** with the release `lodestash-mcp.exe` (`LODESTASH_APP` the release
   app, the gate's profile): `lodestash 1.0.0`, protocol `2025-06-18`, 31 tools, `get_server_info`
   app 1.0.0 over stdio, `search_assets` "beaver" → `Beaver_LowPoly`, exit 0 within 3 s of stdin
   closing, its own `lodestash-mcp.2026-12-01.log` in the profile.
3. **R21 on the release:** the gate's agent check parks an `add_tag` sent through the real
   `lodestash-mcp` (kind `add_tag`, `awaiting_approval`, nothing written), Deny writes nothing,
   approval writes it as `ai:codex@gate`. R14's Read-only (13 of 31 tools off) and own-token path
   ran over `--http` as in R19. R20's undo/Overwrite and R22's export naming are the Rust tests'
   (`cargo test` below), not the release gate's — as R19 said of R18's lane.
4. **v31 → v44 on the release exe.** `/v1/status` answered `ready` on the first poll (the
   migration took 15 ms, inside the start-up before the API listened; `migrating` was not seen);
   the log shows `backing up the catalog before migrating it from=31`, then migrations 32–44 one
   by one. `/v1/about` `schema: 44`. `catalog.db.v31.bak` was written beside the catalog: not a
   byte copy (SQLite's backup, 405,504 bytes against 409,600, its header's journal-mode bytes differ), but every
   one of its 34 tables is row-for-row identical to the v1-written file, `user_version` 31.
   Through `/v1`: assets 1–3 carry exactly their tags, each `source: manual` (`stone` +
   `style:lowpoly`; `wood`; `stone`); `/v1/collections` lists `Keepers` (1: c) and `Props`
   (2: a, b) with `collection_ids` on each detail to match; `/v1/library/assets?favorites=true`
   returns a and c, total 2; a reads `confirmed`. In the file, every v31 column of `asset` is
   unchanged (rating 4 on b kept; the UI shows no rating), `tag`/`asset_tag`/`collection`/
   `collection_asset` counts as written, the catalog id (`catalog_meta`) the same. `--serve` exited
   0 when stdin closed. A second run on the upgraded file: `ready` at 44, no new backup, the
   `.v31.bak` unchanged (same SHA-256).
5. **The upgrade lives in `-wal` after a `--serve` exit.** After exit 0 the main file still held
   v31's bytes and `catalog.db-wal`/`-shm` held the migration; the next open replays it (the
   second run read 44). This is SQLite's WAL at work, and HANDOFF §3 and DATA-MODEL §13 already
   tell a person moving a catalog to take its `-wal`/`-shm` with it. Left as is.

## Choices

1. **Same method as R19**, the folder named by version and the 7-character hash ABOUT shows
   (`1.0.0-64277d9`).
2. **A v31 catalog from `v1-final`'s own code**, not today's migrations 1–31: the owner's catalog
   was written by v1, so what the release must read is v1's writes (its `normalize_tag` display
   names, its FTS rows, its collection uuids), not only v1's schema.
3. **No repo fixture or test added for it.** The lifecycle tests already pin each migration and
   the `.v31.bak` rule (`the_v1_era_backup_survives_every_later_rotation`,
   `migrating_a_v31_catalog_to_v32_keeps_its_rows`, `m44_adds_written_fingerprints_after_a_backup_and_keeps_every_row`); a
   committed binary catalog or a `v1-final` build in the gates would be new scope. The example
   program is recorded above so the check can be repeated.

## Not done

- R12's and R19's *Not done* stand unchanged: install, Start menu, the window and uninstall
  (R7's clean-VM run); `--background` launched by `lodestash-mcp` on a release; signing; "no
  console" proven statically; R14's stdio destination token and R18's lane on the release binary.
- **The window's first launch on an upgraded catalog** — the upgrade ran under `--serve`; the
  window is R7's (HANDOFF §5: the first launch on the real profile is the window, in view).
- **The owner's real catalog** is untouched: only a synthetic v31 catalog was upgraded. A catalog
  with packs, in-pack assets, embeddings or Unity projects was not; M32–M44's own tests cover
  those columns.

## Gates

Run 2026-12-01 in the R23 worktree, `CARGO_TARGET_DIR=G:/GameDev/lodestash-r23-target` (deleted
after), Rust 1.96.0:

- `bun run release`: exit 0 (above).
- `node web/e2e/gate.mjs --app` **on the release** (`LS_APP_BIN`, the zip's exe): 1,430 checks,
  0 failed; 106 states, 1,238 of 1,238 anchors match the contract (180 differ where real data
  does, each with its reason).
- `node web/e2e/gate.mjs --app` **on the debug build**: 1,428 checks, 0 failed; 106 states,
  1,238 of 1,238 anchors (180 differ, each with its reason).
- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets --all-features`, `RUSTFLAGS=-D warnings`: 0 warnings.
- `cargo test --workspace`: 1,218 passed, 0 failed, 26 ignored, in 68 test binaries and 8
  doc-test runs.
- `bun run scripts:test`: 53 of 53.
- `bun run web:check`: svelte-check 496 files, 0 errors, 0 warnings; styles, imports, icons and
  API types clean.
- `node scripts/check-docs.mjs`: 0 dead references (164 warnings, none in a doc this card
  touched). `node scripts/check-board.mjs`: 0 stale citations.
