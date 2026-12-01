# R19 — The release rebuilt from current `main` and re-proven

> 2026-12-01 · board card **R19** (Release lane), from `main` at `86184d2` (R13–R18 and the
> config fix `0281130` in since R12's `a946a71`). The method is R12's, unchanged.

**Governing docs:** the [R12 plan](2026-12-01-r12-release-smoke.md) (how a release is built and
smoke-tested without installing it, and what its gate checks mean); the desktop README
("Smoke-testing a release without installing it"); HANDOFF §3–§4; TECH-STACK §6 (the notices).

## As built

- **The release.** `bun run release` (unsigned, Rust 1.96.0,
  `CARGO_TARGET_DIR=G:/GameDev/lodestash-r19-target`): exit 0. `cargo about --fail` passed the
  allow-list unchanged. Copied, with a `sha256sum`-format `.sha256` beside each, to
  `G:\GameDev\lodestash-release-artifacts\1.0.0-86184d2\` (HANDOFF §3); `1.0.0-a946a71\` (R12) is
  left as it was and superseded.

  | File | Bytes | SHA-256 | R12 |
  |---|---|---|---|
  | `Lodestash_1.0.0_x64-setup.exe` | 12,907,755 | `6083b532311c19fb58c314eff8b95f5146121835837b303bff0b9a2dbd43fcb9` | 12,846,243 |
  | `Lodestash_1.0.0_x64_portable.zip` | 17,821,732 | `1c3f4e78f36133c3d8bda61e15142421de81a37c415efc4449e54ba95eecd1f1` | 17,740,695 |
  | `lodestash-desktop.exe` (in the zip) | 40,752,128 | `150c4ef519addf15c1b0f156adeeada8dfff3dc9ed50503c2bc0cbbccc659124` | 40,550,912 |
  | `lodestash-mcp.exe` (both) | 8,974,848 | `5e013009a585cc79b3458baa4fac25d49c92cd54c901f9e8f7256fa196821aca` | 8,951,296 |
  | `THIRD-PARTY-NOTICES.txt` (both) | 467,757 | `bf2f46e252dfe525f9393daff374ec30008c8f9c154b555f31281f0d3e86b331` | 467,757 |

- **The notices' delta: none.** 448 crate versions, as R12; the file is byte-identical to R12's.
  `Cargo.lock` has not changed since `a946a71`; the one manifest change, R16's
  `tokio = { features = ["test-util"] }` in `lodestash-api`'s dev-dependencies, adds a feature to
  a crate already listed and is not linked into either exe.
- **The installer against the zip** (`7z` listing and extraction; the installer was not run):
  the same four files. `lodestash-mcp.exe`, the notices and `LICENSE.txt` are byte-identical;
  `lodestash-desktop.exe` differs in the three bytes of Tauri's bundle-type marker, as R12's
  finding 3 recorded.
- **The smoke**, as R12: the zip extracted into a scratch folder, `LS_APP_BIN` at its
  `lodestash-desktop.exe`, `node web/e2e/gate.mjs --app`. The harness's refusal to start the app
  (and `lodestash-mcp`) unless catalog, config, cache and `engine.json` are inside its temp
  directory held; no `LODESTASH_*` was set in the shell that ran it.

## Findings

Nothing failed. The release gate passed on its first run, the debug gate too; no fix was needed.

1. **ABOUT** on the release reads `Lodestash 1.0.0 · build 86184d2 · API v1 · catalog schema 43`,
   the notices beside the exe and offered; the log file is in the profile's `config/logs`; the
   exe's PE subsystem is windows (2), `lodestash-mcp`'s console (3); `/` serves the embedded UI's
   `main-CuT1Oyhs.js`.
2. **The stdio MCP session** with the release `lodestash-mcp.exe` (`LODESTASH_APP` the release
   app, the gate's profile): `lodestash 1.0.0`, protocol `2025-06-18`, 31 tools, `get_server_info`
   app 1.0.0 over stdio, `search_assets` "beaver" → `Beaver_LowPoly`, exit 0 within 3 s of stdin
   closing, its own `lodestash-mcp.<date>.log` in the profile.
3. **R14 on the release — covered by the gate, over HTTP.** The states `settings+mcp+readonly`
   (3/3 anchors) and `settings+mcp+token` (5/5), and the behaviour check that runs the release's
   own `lodestash-mcp --http` on loopback: ◇ Read-only switched 13 of 31 tools off and Undo put
   them back; a destination's own token made in the card was admitted and named
   (`agent_destination` `carried-over`) by `get_server_info`, the shared token named none, and
   Revoke (asked first) answered 401 while the shared token stayed 200. Under the gate's profile
   the token lives in memory (`MemoryVault`), never Credential Manager (`engine.rs`
   `mcp_server_for`), so the Credential Manager entry itself is not exercised here — that is
   R7's install on the owner's profile. **Not covered:** the stdio side of the same
   (`LODESTASH_DESTINATION_TOKEN` set by a host on `lodestash-mcp`); the gate's stdio session
   carries no destination token. The debug `lodestash-mcp` binary is proven on it by
   `lodestash-mcp/tests/destinations.rs`
   (`over_stdio_the_hosts_destination_token_goes_with_every_request`, in the workspace tests);
   the release binary is not.
4. **R18 on the release — the switch only.** The onboarding states `onboarding+typed`,
   `onboarding+done` and `onboarding+done+off` set **Appraise new assets on this machine** and read
   `auto_identify` back from the engine, both ways. That the background lane *follows* the switch
   without a restart (`IdleLane::follow_settings`) needs embedders, which the gate's profile has
   none of; it is proven by `tests_auto_identify.rs` in the workspace tests, not on the release
   binary. The cloud fallback (a failed asset left queued) is likewise the Rust tests'
   (`appraise/tests_cloud.rs`).

## Choices

1. **Same method as R12**, including the folder name by version and the 7-character hash ABOUT
   shows (`1.0.0-86184d2`).
2. **No new gate checks for the uncovered parts** (findings 3 and 4): the card asked to say
   whether the gate covers them, and a stdio destination-token check or a models-backed
   auto-identify run would be new gate scope. Recorded here for whoever extends the gate.

## Not done

- R12's *Not done* stands unchanged: install, Start menu, the window and uninstall (R7's clean-VM
  run); `--background` launched by `lodestash-mcp` on a release (the app was already running);
  signing; "no console" proven statically.
- Findings 3 and 4's uncovered halves above.

## Gates

Run 2026-12-01 in the R19 worktree, `CARGO_TARGET_DIR=G:/GameDev/lodestash-r19-target` (deleted
after), Rust 1.96.0:

- `bun run release`: exit 0 (above).
- `node web/e2e/gate.mjs --app` **on the release** (`LS_APP_BIN`, the zip's exe): 1,429 checks,
  0 failed; 106 states, 1,238 of 1,238 anchors match the contract (180 differ where real data
  does, each with its reason).
- `node web/e2e/gate.mjs --app` **on the debug build**: 1,427 checks, 0 failed; 106 states,
  1,238 of 1,238 anchors (180 differ, each with its reason).
- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets --all-features`, `RUSTFLAGS=-D warnings`: 0 warnings.
- `cargo test --workspace`: 1,200 passed, 0 failed, 26 ignored, in 68 test binaries and 8
  doc-test runs.
- `bun run scripts:test`: 53 of 53.
- `bun run web:check`: svelte-check 496 files, 0 errors, 0 warnings; styles, imports, icons and
  API types clean.
- `node scripts/check-docs.mjs`: 0 dead references (164 warnings, none in a doc this card
  touched). `node scripts/check-board.mjs`: 0 stale citations.
