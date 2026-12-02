# R25 — Code quality, the shell side

> 2026-12-01 · board card **R25** (from `main` at `b1b3566a`; `main` at `0f24c521`, with R24, merged
> in before the final gates): Agent B's batch of the
> [code quality review](../../reviews/2026-12-01-code-quality-review.md). R24 is Agent A's, in
> `crates/lodestash-core` and the `src/` of the engine, ingest and AI crates; this card touched
> none of those files. The owner was away and said to take the recommended option; each choice is
> under *Choices*.

**Governing docs:** the review (the brief, with `file:line`s — each was checked against the tree
before anything was changed); TECH-STACK §1, §5, §6; ENGINE-API §1 (the handshake, the UI's
files); the v2 spec §3 (what each crate may link) and §6 (the static UI); the
[R1 plan](2026-11-30-r1-installer.md) and the [R12 plan](2026-12-01-r12-release-smoke.md) (the
notices, `LS_APP_BIN`).

## Done means

- A release exe carries the app's UI and nothing else from `web/dist`: no specimen gallery, no
  source map, and a test and the release gate both say so.
- The root manifest names only dependencies a member crate uses; the lock file moves no version.
- One MSRV, stated once.
- Where `engine.json` is, and what it holds, are each written once, in a crate both the app and
  the MCP server link — and the MCP server links nothing new.
- The web's uncalled exports are gone; TECH-STACK names every direct dependency.

## As built

### F1 — the release embeds the app only

`crates/lodestash-api/build.rs` embedded every file under `web/dist`. Vite builds two entries and
writes a source map beside every script (`web/vite.config.ts`), so the exe served `/gallery.html`
and carried the maps.

- **The rule** has one home, `crates/lodestash-api/src/embed.rs`: `is_shipped(rel)` is false for
  `gallery.html`, `assets/gallery-*` and `*.map`; `shipped_files(dist)` is the walk. `build.rs`
  compiles that file in (`#[path = "src/embed.rs"] mod embed;`) and embeds what it returns; the
  crate compiles it under `cfg(test)` only, to test it. A debug build embeds nothing, as before.
- **Tests.** `embed.rs`: `a_release_embeds_the_app_and_neither_the_gallery_nor_a_source_map` runs
  the build script's own walk over a temp directory laid out like a real build, and
  `only_the_gallery_entry_and_its_bundle_are_dev_only` holds the rule to the gallery's own names
  (`assets/ImageGallery-*.js` would ship). `static_ui.rs`:
  `the_embedded_ui_holds_no_gallery_file_and_no_source_map` reads the list this binary carries —
  empty in a debug build, the shipped list under `cargo test --release`.
- **The release gate** (`web/e2e/lib/app.mjs`, `LS_APP_BIN` only): *the release serves neither the
  specimen gallery nor a source map* — `GET /gallery.html` and the module script's `.map` answer
  404 on the exe.
- **Unaffected:** the gallery gate serves `web/dist` itself (`gate.mjs`, `serveDir`), and a debug
  build or `LODESTASH_WEB_DIST` reads the directory, gallery and maps included.

| | Before (`b1b3566a`) | After | |
|---|---|---|---|
| Files embedded | 21 | 14 | −7 |
| Bytes embedded | 5,557,854 | 2,112,063 | −3,445,791 |
| `lodestash-desktop.exe` | 40,814,592 | 37,369,856 | −3,444,736 |
| `lodestash-mcp.exe` | 8,977,408 | 8,977,408 | 0 |

Both built in this worktree the way `bun run release` builds them (`cargo build --release -p
lodestash-mcp`; `tauri build --ci --no-bundle` for the app — no installer was made or run), Rust
1.96.0, the same `web/dist` content (the dead-code removal below changed no bundle's bytes, only
1,005 bytes of source map).

### F5 — six unused workspace dependencies

`rayon`, `eframe`, `egui`, `rfd` 0.15, `three-d` and `egui_extras` left `[workspace.dependencies]`
with their comments (the Glow renderer, the shared GL context, the nav icons). No member names
any of them: `lodestash-desktop` has its own `rfd` 0.16, and the `rayon` in the lock file is a
dependency's. `rodio`'s comment now says decode only (as does the engine manifest's), `dirs` and
`three-d-asset` say what they are for today.

`Cargo.lock`: no package added, removed or moved, and the format version is unchanged (3). F5
changed nothing in it — none of the six was in a member's tree. The four lines that did change
are edges between crates already there: `lodestash-ai` no longer lists `serde`; `lodestash-api`
no longer lists `dirs` or `serde`; `lodestash-protocol` lists `dirs` (the handshake's home,
below — the one line added).
`cargo about generate --workspace --locked --fail` with `scripts/notices/about.toml`: exit 0, 448
third-party crate versions, as at R23.

### F4 — root strays

`.gitignore`: the repeated `node_modules/` block is one block, and a line a local hook had
appended in September (`[INFO] Recording command outcome: printf`) is gone. The untracked `$null`,
`Main.dc.html` and `AGENTS.md` in the owner's checkout are the owner's: not deleted, not ignored.

### Manifests

- **`serde` out of `lodestash-ai`** (only `serde_json` is named in its `src/` and tests).
- **One MSRV: 1.89**, `[workspace.package] rust-version`, inherited by every crate — the engine
  included, which said 1.89 by itself while the workspace said 1.80. See *Choices* 1.
- **The engine crate's own `clippy.toml` deleted.** It was empty, and it was not unused: clippy
  takes the first config it finds from a crate's directory upward, so the empty file hid the
  root's `msrv = "1.80"` from the engine, which would otherwise have failed `incompatible_msrv`
  on `File::try_lock`. With one floor there is nothing to hide.
- **The root `.clippy.toml` sets nothing now**, and says why it stays (*Surprises* 1).
- **The engine manifest** has `authors` and a `description`, like the other eight.
- **A temporary `[lints.clippy]` table** in the core, ingest and AI manifests (*Left* 1).

### The handshake — one home

`lodestash-protocol/src/handshake.rs` now holds `Handshake` (it did), `HANDSHAKE_ENV`,
`platform_handshake_path()` and `handshake_file()` (the variable when set and not empty, else the
platform path). Removed: `lodestash-api`'s second `Handshake` struct and its `handshake_path` /
`handshake_file` / `HANDSHAKE_ENV`; `lodestash-mcp`'s `handshake_path` /
`platform_handshake_path` / `HANDSHAKE_ENV`. The two crates had the same function under one name
with two meanings (`handshake_path` was the platform path in the API and the chosen file in the
MCP server); there is one name for each now.

- `lodestash-api` re-exports `Handshake`, `handshake_file` and `platform_handshake_path`, keeps
  writing and removing the file (`handshake.rs`), and builds this process's handshake with
  `for_this_process` (was `Handshake::new`; a foreign type takes no inherent method). It no longer
  depends on `dirs`, nor on `serde`: the struct's derive was its only use.
- `lodestash-protocol` gains `dirs`, which both binaries already linked. It still opens no file.
- **`lodestash-mcp/tests/deps.rs`: passes**, as does the protocol's own. The MCP binary's normal
  tree gained no crate: `cargo tree -e normal -p lodestash-mcp` lists the same 149 packages before
  and after, and `lodestash-mcp.exe` is the same size to the byte. The protocol's own tree went
  from 19 packages to 25 (`dirs`, `dirs-sys`, `option-ext`, `windows-sys` 0.48 and its two
  target crates) — all of them already in both binaries.
- **Tests.** The protocol tests the path's shape and the variable's rule (on a value, not the
  process environment). `scripts/nsis-hooks.test.mjs`, which holds the uninstaller's folders to
  the ones the code writes, now reads the rule from the protocol and fails if the API or the MCP
  server names a data directory again. `lodestash-mcp`'s
  `the_app_writes_the_handshake_where_this_server_reads_it` compares the two crates' answers.
- Also removed, uncalled: `Handshake::with_catalog` (the API sets the field) and
  `ApiError::into_envelope` (`lodestash-protocol/src/error.rs`).

### Web dead code

Each searched for across `web/`, `scripts/` and `docs/` before it went.

| Removed | Was | Why |
|---|---|---|
| `web/src/ui/ReviewCard.svelte` and its `ui/index.ts` export | 105 lines | imported nowhere, the gallery included |
| `isTopModal` (`app/overlay.ts`) | 3 lines | no caller |
| `kbToMb` (`features/settings/settings.ts`) | 1 line | no caller |
| `mbToKb` (same file) and its assertion in `SettingsScreen.test.ts` | 4 lines | only that test called it; the size fields take their tiers from a component of their own |
| `jobTone` (`features/jobs/jobs.ts`) and its assertion in `JobsTray.test.ts` | 1 line | only that test called it; its own comment said the tray does not use it |

### Docs

- **TECH-STACK:** `walkdir` (ingest row); `typescript`, `@sveltejs/vite-plugin-svelte` and
  `svelte-check` with versions and licences, and `vite`, `playwright-core` and `svelte` pinned
  beside them (§5); `rayon` out of the core row, the shared row and the Concurrency row, which now
  says what runs (threads in the engine, `tokio` in the adapters); the protocol, MCP and API rows
  for the handshake and the embedding; the Toolchain row for the floor; §5.2 now comes before
  §5.3.
- **ENGINE-API §1:** where the handshake's rule lives; a release serves `404` for the gallery and
  the maps. **v2 spec §3, §6:** as-built notes for the same two. **Desktop README:** what a
  release embeds.
- **The undo-fence plan's table** said `storage::execute_reclaim` has no caller in v2. It is the
  writer's half of `reclaim_workspace`; the row says so (the review's one correction).
- `lodestash-protocol/tests/dto_wire.rs:48` cited tests in a `lib.rs` that crate has not had since
  ADR-0022.

## Choices (the owner away: the recommended option, each recorded)

1. **The MSRV is 1.89, not 1.80 and not the pin.** TECH-STACK's policy is that the *toolchain* is
   pinned (1.96.0) and bumped deliberately; `rust-version` answers a different question — what
   the code needs. 1.80 was false twice over: the engine uses `File::try_lock` (1.89), and
   `image` 0.25.10 in the lock file asks for 1.88. 1.96 would be true but would only repeat the
   pin in a second file to be bumped with it, and would refuse a build on 1.89–1.95 that works.
   So: one floor, 1.89, derived (the highest of what the code and `Cargo.lock` ask for), and
   TECH-STACK says the pin is what is tested.
2. **The embed rule is shared source, not a second list.** `build.rs` cannot depend on its own
   crate, so it compiles `src/embed.rs` in. A test of a copy of the rule would not have tested
   what the release runs.
3. **The path lives in the protocol even though that crate "does no I/O".** It names a path and
   opens nothing; the alternative was a fourth crate, or the two copies. The spec's row and the
   crate's own docs say what changed.
4. **`mbToKb` and `jobTone` went with their assertions.** A function only its test calls is dead
   code with a guard on it. `traitCounts` stays: the gallery draws with it, and the gallery is
   gated.
5. **The lock file stays at format 3, by hand.** Under a 1.89 floor cargo writes format 4
   whenever it has to rewrite the lock (under 1.80 it kept 3), so the edge changes above came
   with `version = 3` → `4`. The card asked for a lock diff that upgrades nothing, so that one
   line was put back: cargo accepts the file as it is (`--locked` builds, tests and `cargo about`
   pass) and does not rewrite it. The next lock change anyone makes will move it to 4; that is
   the format, not a dependency.

## Left, and why

1. **Nine one-line changes in R24's files, allowed for now instead of made.** At 1.89 clippy asks
   for `is_none_or` (`lodestash-core/src/catalog/mod.rs:7789`,
   `lodestash-ingest/src/unitypackage.rs:319`, `lodestash-ai/src/tagger.rs:36`), `is_multiple_of`
   (`lodestash-ai/src/clap.rs:89`; `lodestash-ingest/src/mesh.rs:1397`, `:1409`, `:1468`, `:1498`,
   tests) and `repeat_n` (`lodestash-ai/src/zeroshot.rs:167`, a test) — line numbers on `main`
   with R24 merged. Those files were R24's while this card ran, and the card's rule was not to
   edit them, so each of the three manifests carries a `[lints.clippy]` table allowing exactly its
   lints, with the sites and the removal step written in it. R24 has since merged, so nothing
   blocks the follow-up: `cargo clippy --fix --all-targets -p lodestash-core -p lodestash-ingest
   -p lodestash-ai`, delete the three tables, and drop the `ponytail:` note at
   `unitypackage.rs:318` (it cites the 1.80 floor).
2. **The second `Range` parser.** `lodestash-engine/src/media.rs:555 parse_range` is tested and
   uncalled; the live one is `ByteRange::parse` in `lodestash-api/src/routes.rs`. R24 merged
   with the engine's copy still there. It is the engine's to delete; its 13 test cases are worth
   moving onto the live parser when it goes (the review's cross-boundary item).
3. **`rodio` as a decoder that links an audio-output stack** (the review, §6): a dependency
   change inside the engine and its `src/`, size M. Not in this card.
4. **`tests/corpus/README.md`** lists planned samples that never arrived; ARCHITECTURE and
   TECH-STACK §5.1 describe the corpus as if it existed. Deleting it is a doc decision across
   three files that the card did not ask for.
5. **TECH-STACK still names `anyhow` (Errors/logging) and `criterion` (Tests, the performance
   gate)**; neither is in any manifest. Only the cells this card edited were corrected.
6. **`LODESTASH_ENGINE_JSON` as a string literal** in `lodestash-desktop` (`boot.rs`,
   `background.rs`) and `lodestash-log`, where it sits in lists of override names;
   `lodestash-log` links no Lodestash crate on purpose. `API_VERSION` (`lodestash-mcp`) and the
   `"v1"` the API writes are also two spellings of one fact.
7. **Other review items in B's files not on the card's list:** the poison-tolerant lock helper in
   `lodestash-api/src/session.rs`, `STATUS_POLL` / `POLL` declared twice, `#[doc(hidden)]` on the
   API's test seams, the uncommented `clippy::result_large_err` at `lodestash-mcp/src/http.rs:325`.

## Surprises

1. **A nested worktree is linted by the outer checkout's `.clippy.toml`.** With the root file
   deleted, clippy in this worktree (`.claude/worktrees/…`, inside the main checkout) walked up,
   found `main`'s `msrv = "1.80"`, warned that it differed from `Cargo.toml` on every crate, and
   failed the engine on 13 `incompatible_msrv` errors. So the root file stays, with no settings
   and a comment saying it is there to end that search.
2. **A committed line of hook output in `.gitignore`** (F4 above), since 2026-09-12.
3. **`scripts/nsis-hooks.test.mjs` read `lodestash-api/src/handshake.rs`** to hold the
   uninstaller to the code's folders, so moving the rule failed a script test, not a Rust one.
4. **The scratchpad directory is shared between sessions** and already held a `sub.py`; this run
   kept its own files in a subfolder.

## Gates

Run 2026-12-02 in the R25 worktree **with `main` at `0f24c521` (R24) merged in**,
`CARGO_TARGET_DIR=G:/GameDev/lodestash-r25-target` (deleted after), Rust 1.96.0. Every gate was
also green before the merge, on R25 alone.

- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets --all-features`, `RUSTFLAGS=-D warnings`: 0 warnings
  (with the three temporary tables of *Left* 1; without them, the nine sites listed there).
- `cargo test --workspace`: 1,220 passed, 0 failed, 26 ignored, in 68 test binaries and 8 doc-test
  runs (R24's 1,215 and five new; before the merge, 1,223). `lodestash-mcp/tests/deps.rs` and the
  protocol's `tests/deps.rs` pass. `cargo test --release -p lodestash-api --lib` on the embed and
  static-UI tests, where the embedded list is the shipped one: 5 passed (before the merge).
- `bun run web:check`: svelte-check 495 files, 0 errors, 0 warnings; styles, imports, icons and
  API types clean. vitest: 910 of 910 in 81 files. `bun run scripts:test`: 57 of 57.
- `node web/e2e/gate.mjs --gallery`: 1,711 checks, 0 failed.
- `node web/e2e/gate.mjs --app` on the debug build: 1,428 checks, 0 failed.
- `node web/e2e/gate.mjs --app` on the release exe (`LS_APP_BIN`, built as above, the notices
  assembled beside it by `scripts/notices.mjs`'s `writeNotices`): 1,431 checks, 0 failed — the
  new check among them: `/gallery.html 404 · /assets/main-BrRzdZwe.js.map 404`. The merged
  tree's exe is 37,383,168 bytes (R24's code changes; the table above compares like with like).
- `cargo about generate --workspace --locked --fail`: exit 0, 448 third-party crate versions.
- `node scripts/check-docs.mjs`: 0 dead references (206 warnings, none new).
  `node scripts/check-board.mjs`: 0 stale citations.
- `git grep -n "^<<<<<<< "`: empty.

One run to discount: the first release gate failed its ABOUT check (1,431 checks, 1 failed)
because a bare `target/release` has no `THIRD-PARTY-NOTICES.txt` beside the exe, which
`bun run release` puts there. With the file assembled the same way, it passes.
