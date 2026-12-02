# Handoff — picking up Lodestash (v2)

> Last updated: **2026-11-30**, on `main` at `5e147a6` (`rewrite/v2` merged 2026-11-23). The state
> of play for a new session — not a design spec. Every fact below has one home elsewhere; this
> page points at it. The v1 handoff (the Tauri-command app, 2026-08) is archived whole in
> [`HANDOFF-V1.md`](HANDOFF-V1.md).

## 1. Read first

1. [`../CLAUDE.md`](../CLAUDE.md) — the rules: the docs win, divergence is written back in the
   same change, the board is tracked, the gates run.
2. The governing design: the
   [v2 architecture spec](superpowers/specs/2026-11-16-v2-architecture-design.md) and its
   decisions, [ADR-0021](decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md)
   through [ADR-0028](decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md).
3. [`ARCHITECTURE.md`](ARCHITECTURE.md) — the system as built: processes, crates, threads, flows.
4. The phase state: [the rewrite plan](superpowers/plans/2026-11-16-v2-rewrite.md) ("P5–P8 —
   outline", "Owner decisions") and the board's V2 lane in [`KANBAN.md`](KANBAN.md). Each phase
   plan's *As built* section is the record of what landed and what it left open.
5. The doc that owns your area (the map is in [`../README.md`](../README.md)). Wire shapes live
   only in [`ENGINE-API.md`](ENGINE-API.md) §2–§4; screen behaviour only in
   [`UI-SPEC.md`](UI-SPEC.md) and [`design/FEATURES.md`](design/FEATURES.md); pixels only in the
   prototype and its contract ([ADR-0023](decisions/ADR-0023-one-visual-authority-and-a-contract-gate.md)).

## 2. What exists

All of it is on `main`: `rewrite/v2` was merged on 2026-11-23 after an independent merge-readiness
review ("ready with conditions"); the tag `v1-final` marks the last v1 commit. Both were pushed
to `origin` on 2026-11-30 at the owner's word; pushes still happen only when the owner asks. Work
branches off `main` and merges back locally.

- **Two deliverables.** `lodestash-desktop` — the app: a thin Tauri 2 window onto the engine's own
  loopback server, or the same with no window — and `lodestash-mcp`, the MCP server (stdio, or
  Streamable HTTP on loopback with `--http`), a thin client of that server that launches the app
  when none answers. ARCHITECTURE §2–§3.
- **Phases P0–P6 are done**; so is **P7 for every navigation destination** (Library, Favorites,
  Identify, Collections, Packages, Unity Assets, Traits, Stats, Duplicates, Trash, Settings — all
  reading and writing through `/v1`, gated on the fixture catalog, every contract state measured);
  and **P8** (per-stage failure state, content stamps, pinned model downloads, the resolved delete
  fence — [P8 plan](superpowers/plans/2026-11-19-v2-p8-integrity.md); the SQL read model; MCP over
  HTTP). What P7 still owes is §5.
- **What the UI honestly cannot do yet** is one list: [`web/src/app/gaps.ts`](../web/src/app/gaps.ts)
  — each disabled control and why.

## 3. How to run it

- **The app's modes** — the window, `--serve` (prints the sign-in URL; ends when stdin closes),
  `--background` (what the MCP server launches; exits after 30 idle minutes), and the removed
  `--mcp` — and the `bun run` scripts:
  [`crates/lodestash-desktop/README.md`](../crates/lodestash-desktop/README.md). The wire side of
  the same (handshake, session, who acts on the desktop): [`ENGINE-API.md`](ENGINE-API.md) §1.
- **A release is one command: `bun run release`** — on Windows, the per-user NSIS installer
  `Lodestash_<version>_x64-setup.exe` and a portable zip under `<target>/release/bundle/`, both
  holding `lodestash-desktop.exe`, `lodestash-mcp.exe` beside it, `LICENSE.txt` and
  `THIRD-PARTY-NOTICES.txt`. Once per machine: `bun run setup` (the pinned Tauri CLI) and
  `cargo install cargo-about --locked --version 0.9.3 --features cli`. The version is Cargo's
  `[workspace.package]` (1.0.0; `web/package.json` must agree). Unsigned unless
  `LODESTASH_SIGN_COMMAND` is set (ADR-0039). A bare `cargo build --release` skips the UI and
  the window says "This build has no interface". **The current build** (2026-12-02, from `6546714b`)
  is kept outside the repo in `G:\GameDev\lodestash-release-artifacts\1.0.0-6546714\`: the
  installer, the portable zip and a `.sha256` of each (R23's `1.0.0-64277d9\`, R19's `1.0.0-86184d2\`, R12's
  `1.0.0-a946a71\` and the older `lodestash-r1-artifacts` are superseded). A release is smoke-tested without installing it by the app gate on the portable
  zip's exe (`LS_APP_BIN`; the desktop README's "Smoke-testing a release"). What it does, what install and uninstall leave
  behind, and where the notices are: the desktop README's "Running it" and "Install and
  uninstall"; why: TECH-STACK §5 "Packaging" and §6.
- **What a 1.0 user reads** (card R6, 2026-12-01): [`USER-GUIDE.md`](USER-GUIDE.md) — install
  and the SmartScreen step, uninstall and what *Delete the application data* removes, first run,
  search, local AI, Unity Level 1, packs, Remove vs Delete, agents, data, troubleshooting —
  README's **Install** section, and [`../CHANGELOG.md`](../CHANGELOG.md) (1.0.0's contents and
  known limits; the release page's notes come from it). Settings → ABOUT's *User guide ↗* opens
  the guide on `main`. A change a user would notice updates the guide and the changelog in the
  same commit.
- **Never on your real library.** The `LODESTASH_CATALOG`, `LODESTASH_CONFIG_DIR`,
  `LODESTASH_CACHE_DIR`, `LODESTASH_ENGINE_JSON`, `LODESTASH_WEB_DIST` and `LODESTASH_MODELS_DIR`
  overrides and what each changes: the desktop README's "Not your real library". Two more that
  are not the app's own: `LODESTASH_NO_PREVIEW_DRAIN=1` switches off the background lane and the
  source watch (`crates/lodestash-engine/src/writer/mod.rs:1312`; the fixture catalog sets it), and
  `LODESTASH_APP` names the binary `lodestash-mcp` launches
  ([`crates/lodestash-mcp/README.md`](../crates/lodestash-mcp/README.md), which also has the host
  registration commands).
- **A fixture catalog** — the prototype's 19 assets — for looking at the app or driving it:
  `cargo run -p lodestash-engine --bin fixture-catalog -- <empty dir>` prints the environment to run
  `--serve` with (`crates/lodestash-engine/fixture/fixture-catalog.rs`).
- **Rolling back to v1.** The first v2 open of a v1 catalog leaves `<catalog>.v31.bak` beside it,
  and that backup is never pruned. To go back to `main`'s v1 build: close the app, move the
  catalog and its `-wal`/`-shm` aside, and copy `<catalog>.v31.bak` to `<catalog>`. Do not just
  run v1 on the migrated file — it opens a newer catalog for writing without complaint.
  DATA-MODEL §13 "Lifecycle".
- **The AI parts** need ONNX Runtime 1.22.x: on win-x64 Settings downloads Microsoft's NuGet
  package (1.22.1, pinned by its SHA-512 and each DLL's SHA-256) into the person's runtime folder;
  elsewhere it is installed by hand ([`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md), "ONNX Runtime —
  from NuGet"). The traps around it are still [`HANDOFF-V1.md`](HANDOFF-V1.md) §4.

## 4. The gates

Green before a phase or a slice is called done (spec §1 item 7; CLAUDE.md):

| Gate | Command |
|---|---|
| Rust | `cargo test --workspace`; `cargo clippy --workspace --tests -- -D warnings`; `cargo fmt --all --check` |
| Web | `bun run web:check` (svelte-check, styles, imports, icons, generated API types); `bun run web:test`; `bun run scripts:test` |
| Design | `bun run design:tokens`; `bun run design:check` |
| Contract gate | `bun run web:gate -- --gallery` (specimens); `node web/e2e/gate.mjs --app` (the app on a fixture catalog; with `LS_APP_BIN=<lodestash-desktop.exe>`, on a release build) |
| Docs and board | `node scripts/check-docs.mjs` (0 dead); `node scripts/check-board.mjs` (0 stale) |

A run writes `test-reports/MM-DD-HH-MM.csv`; a check over 5 s without a declared budget is a
failure.

**CI is on again (2026-12-02, the owner's word).** It was paused from 2026-12-01 until a full
local check of every gate and a code quality review
([`reviews/2026-12-01-code-quality-review.md`](reviews/2026-12-01-code-quality-review.md)) were
done; all five legs are green at `6546714b` (run 46915730643). A commit message ending in the
skip marker still starts no run.

**CI** ([`.github/workflows/ci.yml`](../.github/workflows/ci.yml); runs on pushes and pull
requests to `main`) runs the Rust row on Windows,
Ubuntu (with Tauri 2's apt libraries) and macOS — **macOS is advisory** (`continue-on-error`):
v2 has never been built on a Mac — and the Web, Design, gallery and Docs rows on a Windows
runner, where the headless Edge the design contract was measured in is preinstalled. The app gate
runs on the Windows Rust leg (it reuses that leg's debug binaries) as an **advisory** step: its
per-check time budgets were set on a workstation and have not met a shared runner. Its first run
on GitHub, after the 2026-11-30 push (`5e147a6`), failed on every job — §5 has the causes and
the fixes. The environment traps that cost real time — one `CARGO_TARGET_DIR` per worktree, never
two — are in CLAUDE.md; the v1 traps that still bite (`git add -A`, `cargo fmt`, a running app
holding the binary) are [`HANDOFF-V1.md`](HANDOFF-V1.md) §6. Before starting from a board card,
confirm its claim against the code (CLAUDE.md rule 9).

## 5. What is pending

*Checked against the code and the commit history on 2026-11-30.*

**Done since the v2 merge, all on `main`** — the board's "Done — v2, on `main`" lane has a card
each, and each plan's *Not done* / *What remains* is the record of what it left:
designs [1](superpowers/plans/2026-11-23-v2-designs-1.md),
[2](superpowers/plans/2026-11-25-v2-designs-2.md),
[3](superpowers/plans/2026-11-26-v2-designs-3.md),
[4](superpowers/plans/2026-11-29-v2-designs-4.md) (STORAGE as two cards) and
[5](superpowers/plans/2026-11-29-v2-designs-5.md); conform
[1](superpowers/plans/2026-11-23-v2-conform-1.md) to
[6](superpowers/plans/2026-11-25-v2-conform-6.md) (`DEFERRED` in `web/e2e/gate.mjs` is empty);
the 2026-11-23 slices — byte consent, policy and handoff, MCP asset analysis, bug sweep 1,
onboarding and relink, unreachable files and pack audio, the tag editor / collection picker / Find
similar, the Folders view, the orbit viewport, pack previews, the palette and drag-in; and P8 —
the [integrity plan](superpowers/plans/2026-11-19-v2-p8-integrity.md) (the ONNX Runtime from NuGet
included), the [SQL read model](superpowers/plans/2026-11-22-v2-p8-read-model.md) through step 8,
and MCP over HTTP ([transport](superpowers/plans/2026-11-22-v2-p8-mcp-http.md),
[the app's side](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md),
[ALLOWED ACTIONS](superpowers/plans/2026-11-22-v2-p8-mcp-allowed.md)).

**Pending:**

- **CI's first runs** (2026-11-30) and what they needed — fixed in `15bf62c` and the commit after
  it; read a red run with `gh run view <id> --log-failed`:
  - a floating `stable` brought newer clippy deprecations (`fetch_update`) and lints: Rust is now
    pinned to 1.96.0 in `rust-toolchain.toml` and the CI action ([TECH-STACK](TECH-STACK.md));
    the nightly leg overrides the pin to keep looking ahead;
  - `lodestash-mcp`'s testkit `#[path]` resolved through `src/testkit/`, which exists only
    lexically — Linux refused it; declared at the crate root now;
  - Linux needs `libasound2-dev` and `pkg-config` (rodio's `alsa-sys`);
  - CI runs Node 24, as the workstation does; the Blob test checks the value's tag;
  - two tests were Windows- or workstation-shaped: the export sandbox's `G:/…` paths (a Unix
    twin added) and the change feed's publication count (the bound is now "more than one", the
    line between a fixed window and a starving debounce).
  - Event tests that read the first `changed` event now wait out the app's own start-up change
    (`718c635`). The nightly leg's `fetch_update` deprecation is allowed at its two call sites
    until the pin passes the rename.
- **V2-S1, merged** ([plan](superpowers/plans/2026-11-30-v2-undo-fence.md)):
  - **Fixed — batch undo could delete a library original.** V2-T1's finding: `undo_import`
    deleted a recorded file even inside a library root registered over the project's `Assets/`.
    Undo (import and export) now keeps any file that resolves inside a library root or the Asset
    Store cache, with its record, and says so in `kept`.
  - **Fixed — macOS's intermittent `app_unavailable`** in `an_agent_cannot_switch_a_tool_over_either_transport`:
    the app refused a switched-off tool before reading the request body, so hyper closed the
    connection with the body still arriving and the kernel reset it; on macOS ureq's per-read
    `setsockopt` then failed (`EINVAL`) before it read the answer in its buffer. The app now reads
    a body first (`read_body_first`). Proven on Windows by `crates/lodestash-api/tests/early_refusal.rs`;
    only the macOS CI leg can show the flake is gone.
- **P7, what is still open** — the V2-P7 card in [`KANBAN.md`](KANBAN.md) lists each with its
  pointer: ~~a prefab's hierarchy and a script's code inside a pack~~ (built 2026-11-30:
  [designs 9](superpowers/plans/2026-11-30-v2-designs-9.md), V2-D9 — `package_entry_hierarchy`,
  `package_entry_text`, UI-only). Built 2026-11-30: the staging tray's conflict and running states
  ([V2-T1](superpowers/plans/2026-11-30-v2-tray-conflict.md)); Stats' triangle-share insight and a
  heaviest asset's description, an entry's size before any appraisal, `not_importable` by GUID
  ([designs 8](superpowers/plans/2026-11-30-v2-designs-8.md), V2-D8); UI-SPEC §16.3 Level 1, the
  file-copy bridge (V2-B1, below).
- **Known flakes (2026-11-30):** all three causes found and fixed. The design check's
  `collections+refused` (V2-D9: every state waits for the prototype's first screen, `booted`);
  **V2-Q1** ([plan](superpowers/plans/2026-11-30-v2-flakes.md)): `tests_watch`'s engine still
  `Starting` after 5 s on Windows CI — a new catalog is built in one transaction, and every test's
  start-up wait is the declared `START_UP_BOUND` (15 s); and the app gate's later-reload failure
  after `staging+running` — `fresh()`'s `page.clock.resume()` had put every page of the gate on
  Playwright's fake clock from the first state; `staging+running` has a browser context of its own
  now. Seven full app-gate runs passed after it; that failure's own cause is not proven (the plan's
  *Not done*). Only CI can show the Windows and macOS legs stay green.
  **V2-Q2** ([plan](superpowers/plans/2026-11-30-v2-robustness.md)), the design check's next
  three: a bundled face "failed to load" (a failed fetch from the second loopback server — the
  faces are inline `data:` URLs now, checked on each state's screen); `vocabulary.json`'s counts
  moving between runs (13 states measured within 1.5 s of one of the prototype's own timers — the
  page runs on Playwright's clock, stopped once booted, moved only by `settle`); a value caught
  mid-animation (finished in the measuring task). Two extractions now write identical files.
  Also: `--background` on Linux without a reachable session bus runs headless (it panicked or
  held no lock), and the operation summaries carry no run of spaces.
- **V2-B1, Level 1 — merged** ([plan](superpowers/plans/2026-11-30-v2-level1-bridge.md),
  [ADR-0036](decisions/ADR-0036-level-1-copies-into-the-project.md)): the engine now writes into a
  Unity project. With no plugin polling the project (the queue poll is the heartbeat; 60 s), an
  import is copied into `Assets/<subfolder>/` by the engine — fenced away from libraries and the
  Asset Store cache, atomically, never over a file it did not put there, no `.meta` — and recorded
  as an ack is. Until the Unity plugin exists, every import is Level 1. Left: the plan's *Not
  done* (no GUIDs at Level 1, so a copied material's texture references are Unity's to re-find;
  the plugin itself).
- **Left by the merged slices**, worth a card each when picked up: ~~a near duplicate group's
  percentage~~ (built, [designs 12](superpowers/plans/2026-11-30-v2-designs-12.md) §1) and ~~Compare beyond the Library~~ (conform 1; built on Favorites and Identify, [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md)); ~~the match chip on AI results — no score on
  the wire~~ ([designs 7](superpowers/plans/2026-11-30-v2-designs-7.md) *Not done*; built, [designs 13](superpowers/plans/2026-11-30-v2-designs-13.md) — the match defined as a share of the best result's fused score, [ADR-0037](decisions/ADR-0037-an-ai-match-is-a-share-of-the-best.md)); ~~the palette's
  tags as `namespace:value`~~ (conform 2; built, [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md)); ~~a credential per
  agent destination (byte consent)~~ (built, [R14](superpowers/plans/2026-12-01-r14-agent-safety.md), [ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md)); ~~a material's shader ball and an archive's model in the orbit
  viewport~~ (orbit viewport; built, [designs 11](superpowers/plans/2026-11-30-v2-designs-11.md) — and a sealed pack's entry with no asset, orbited untextured from `package_entry_mesh` in [designs 14](superpowers/plans/2026-11-30-v2-designs-14.md) §3); textured evidence views (MCP asset analysis); ~~the AI result header
  and `✦ NN%`~~ (V2-ST, ADR-0029; built, designs 13 — and its *Not done*, ~~sort while AI ranks~~ and ~~§5B's "or nothing"~~, built in designs 14, [ADR-0038](decisions/ADR-0038-an-ai-search-can-find-nothing-close.md)); ~~a missing file's last-seen time~~ (closed: the owner's drawing states none, [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md) §4) and
  ~~Retarget… from Quick Look~~ (built, [designs 10](superpowers/plans/2026-11-30-v2-designs-10.md); unreachable files); ~~a hand bulk relink of a sub-folder~~ (onboarding
  and relink; built, [designs 12](superpowers/plans/2026-11-30-v2-designs-12.md) §2); ~~a test that drives the background wake~~ (at its seam, designs 12 §3), and ~~the lock test off Windows~~ (policy and
  handoff; designs 12 §4 — runs on Linux under a display and a session bus, CI's advisory step).
- **The contract gate's steps 2 and 3** — a screenshot baseline and a side-by-side report — are
  not built (spec §10.4 *As built*).
- **Release 1.0** — the board's Release lane in [`KANBAN.md`](KANBAN.md). Every agent card is
  done (R1–R6, R8–R27, 2026-11-30 → 2026-12-02): the installer and notices, Level 1 with GUIDs,
  logs and ABOUT, the runtime after download, scale and daily backups, the user words, the spec
  gaps, approvals, appraisal pace, one encode, agent safety, the model-change re-index, the load
  flakes, the model docs, the AI bugs, and the pre-release review's fixes — undo and Overwrite
  keep changed files (R20, M44), an agent's `add_tag` gated and its identify never billed (R21),
  export never replaces a file (R22) — then code quality (R24, R25), a named re-identify that clears
  failures (R26) and an overwrite that outwaits a held file (R27). The current build is §3's
  `1.0.0-6546714`, its release exe through the app gate (1,431 checks, 0 failed). R23's exe was proven to upgrade a catalog v1-final wrote (v31 → v44, the
  `.v31.bak` beside it, tags, collections and favourites read back unchanged). **Left: R7, the owner's** — install, launch and uninstall on a clean
  Windows VM; the first launch on the real profile after the backups in §6; confirm the MIT
  licence (ADR-0039); then publish.
- **The owner's**: Codex registration and the ten-model pilot
  ([MCP-ASSET-ANALYSIS](MCP-ASSET-ANALYSIS.md)); the first launch on the real profile (§6); the
  open questions in §6.
- **Out of scope for v2** (spec §14): the Unity UPM plugin, Godot and Unreal.

## 6. Open owner decisions

| Question | Where it is written up |
|---|---|
| An Identify tier setting and GPU model sets | P7 API gaps plan |
| MCP over HTTP: browser origins; when to claim MCP 2026-07-28 | MCP HTTP plan, *Open questions* |
| MCP HTTP: a credential store on Linux/macOS | MCP settings plan, *Open questions* |
| ALLOWED ACTIONS: a bulk switch ("all read-only", "none") | MCP allowed-actions plan, *Open questions* |

**All four decided 2026-11-30, with the 1.0 release scope** — the owner said to take the
recommended option while away ([ADR-0039](decisions/ADR-0039-release-1-0-scope.md) §7; the
[release-readiness review](reviews/2026-11-30-release-readiness.md) §5): one CPU model set for 1.0;
no browser-origin allow-list for MCP over HTTP; claim MCP 2026-07-28 once `rmcp` validates its
headers; no non-Windows credential store in 1.0 (Windows-only release); ALLOWED ACTIONS'
read-only preset later (built after all, R14, 2026-12-01). The release itself: Windows x64, MIT, 1.0.0, GitHub Releases, unsigned
until a certificate exists, Level 1 ships and the Unity plugin is 1.1. The release work is the
**Release 1.0** lane in [`KANBAN.md`](KANBAN.md). Publishing stays the owner's act.

**Decided by the owner (2026-11-23):**

- **Byte consent is per modality and per destination**, `/v1` only growing: a new install
  releases nothing; an existing `mcp_bytes_enabled: true` carries over as visual + audio for one
  unnamed destination, flagged "carried over — review"; "remote" is the person's label, not a
  security boundary, and a destination so marked never gets audio; enforced by the engine on every
  agent byte path, fail closed; agents can neither read nor change it. *Built 2026-11-23*
  ([ADR-0032](decisions/ADR-0032-agent-destination-consent.md); the destination a request comes
  from cannot be established, so the most restrictive consent applies — until a destination holds
  its own token, [ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md), 2026-12-01; the card section's drawing
  is the designer's, DEVIATIONS until then). Before the pilot, the person adds a destination for
  the host with Pictures consent — the switch alone no longer releases anything.

- **`rewrite/v2` merged into `main`** (2026-11-23), after the readiness review and a second
  opinion on the decisions above. **Before the first launch of the v2 build on the real profile**
  (the owner's steps — agents never touch the real profile): close Lodestash; copy the catalog
  folder (`%APPDATA%/Lodestash`: the catalog with its `-wal`/`-shm`) and `config.json` somewhere
  outside the app's backup rotation; keep the current v1 release exe aside; build with
  `bun run release`; make the first launch the window, so the one-way upgrade (v31 → v44 since R20, its
  `.v31.bak` kept permanently — DATA-MODEL §13) happens in view. Any MCP host registered as
  `lodestash-desktop --mcp` must be re-registered as `lodestash-mcp`. **Do that before the first
  v2 launch, not after** ([pre-release review](reviews/2026-12-01-pre-release-review.md) S4): v1
  does not refuse a newer catalog, and v1's `--mcp` opens it headless — a host or shortcut still
  pointing at the v1 exe would write v1 code into the upgraded v44 catalog. So: remove or
  re-point every MCP host registration and shortcut that names the v1 exe, and rename the
  kept-aside v1 exe (e.g. `lodestash-desktop.v1.exe.bak`) so nothing launches it by accident.
- **A normal launch takes over a `--background` instance** — the review's option (c): on the
  person's own profile `--background` holds the single-instance lock under a windowless event
  loop; a normal launch wakes it through the OS's single-instance channel (never the API, a token
  or an MCP tool), and it opens its window, signs it in with a code it mints itself and stops its
  idle exit. *Built 2026-11-23* ([ADR-0034](decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md),
  [plan](superpowers/plans/2026-11-23-v2-policy-handoff.md); the fallback — drain, exit and resubmit — was not needed).
- **The vocabulary policy is upgrade-safe**: a config that predates `mcp_vocabulary_policy` is
  `open`, a new one `extend_with_approval`, decided once and written down; `add_tag` is held to
  it; Settings reads and sets it. *Built 2026-11-23*
  ([ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md); the control's drawing
  is the designer's, DEVIATIONS until then).
- **Hardening**: the app `lodestash-mcp` launches gets a cleared environment and a short
  allow-list (no inherited `ORT_DYLIB_PATH`, proxy, certificate or `PATH`), and the web's Approve
  ignores activation for a second after the window gains focus or becomes visible. *Built
  2026-11-23* ([plan](superpowers/plans/2026-11-23-v2-policy-handoff.md)).

- **Approximate totals are fine.** A Library page past some size may answer an approximate total
  ("1–100 of 100,000+"), so read-model step 8 (a stored name key) can make a page cost its own
  size ([read-model plan](superpowers/plans/2026-11-22-v2-p8-read-model.md)). *Built
  2026-11-23:* past 10,000 matches a page's total is a lower bound, drawn `10000+`.
- **MCP over HTTP stays on this machine (loopback only) for now.** Listening on a LAN — for a home
  lab or a local server — may become an option later; it would need TLS and stronger auth and is
  a future decision, not a flag.
- **An animation-only clip stays open** (it still cannot count as Identified). Direction for later:
  play the clip on an existing low-poly proxy model in the preview frame, so the clip can be
  seen and identified like a model.
- **A switched-off agent tool stays listed** in `tools/list` and is refused at the call with
  `tool_disabled` (as built), so an agent can say why it can't do something.
- **The Tags / AI toggle stays** (as the prototype draws it), with ADR-0007's failure fixes: an
  empty Tags result offers "✦ Ask AI for »query«" as its main action, and switching modes keeps
  each mode's results. [ADR-0029](decisions/ADR-0029-the-tags-ai-toggle-stays-with-escalation.md)
  supersedes ADR-0007.
- **The ONNX Runtime comes from NuGet** ([ADR-0030](decisions/ADR-0030-the-onnx-runtime-comes-from-nuget.md)) — Microsoft's `Microsoft.ML.OnnxRuntime` 1.22.x package
  from `api.nuget.org`, pinned by the registry's SHA-512 and each DLL's own digest, then
  extracted by the existing verify-and-install path (P8 plan, Task 4). Cost accepted: a ~121 MB
  download for a ~12 MB DLL. *Built 2026-11-23* (1.22.1, win-x64; other platforms stay manual —
  P8 plan, *As built*, "The ONNX Runtime from NuGet").
- **The MCP token is kept until ↻ Regenerate** (as built). Revisit only if MCP over HTTP ever
  listens beyond this machine (a home lab or local server), where per-start or shorter-lived
  tokens would matter more.
- **A crashed MCP HTTP server restarts by itself**: a few tries with a growing wait, then it stays
  off and the card shows the error until the person changes a setting. *Built 2026-11-23*: waits
  of 1, 2, 4, 8 and 16 s, tries back after 60 s up, `restarting` over `/v1`
  ([MCP settings plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md), *As built*,
  "Automatic restart").

**Decided by the owner (2026-11-29/30):**

- **STORAGE is two cards** — UI-SPEC §11.6's PREVIEW CACHE and EXTRACTED PACKS — WORKSPACE. A
  "stays one card" decision was written the same day and reverted (`3aa72d5`) when the owner chose
  two. *Built 2026-11-29* ([designs 4](superpowers/plans/2026-11-29-v2-designs-4.md), `5cb33cb`;
  layout only, no stored value changed).
- **A new install caps the preview cache at 2 GB** (was 8), for a small footprint — the cache is
  all regenerable. Only a config that never stored a cap takes the default; an existing profile
  keeps the cap it has. *Built 2026-11-29* (`8288087`; UI-SPEC §11.6 states the default; [ADR-0035](decisions/ADR-0035-the-preview-cache-starts-at-2-gb.md)).
- **`main` and the tag `v1-final` were pushed to `origin`** on 2026-11-30, at the owner's word
  (`db82d98`); pushes still happen only when the owner asks. The push started CI's first run on
  the v2 tree (§4, §5).

