# v2 policy and handoff — three owner decisions, built

> Branch `v2/policy-handoff`, off `rewrite/v2` a966338. The owner approved these after an
> independent review (HANDOFF §6, 2026-11-23); each is built with tests that failed first. No
> schema migration. One commit per decision, then this plan and the board.

## Goal

1. **The vocabulary policy, upgrade-safe** — `mcp_vocabulary_policy` must not change what an
   upgraded install's agents can do; a new install starts on `extend_with_approval`; the answer is
   decided once; `add_tag` is no way around it; the person can read and set it in Settings.
2. **A normal launch while a `--background` instance runs** — the person must reach their library,
   and a job waiting for their approval must be approvable, without anything an agent can call
   minting a session.
3. **Hardening** — the app `lodestash-mcp` launches inherits an allow-listed environment only; the
   web's Approve cannot be clicked into as the window appears.

Owning text: ENGINE-API §2, §8.5 and §1; v2 spec §2, §7 and §8; UI-SPEC §11.5, §11.6b and the
launch paragraph; [ADR-0033](../../decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md),
[ADR-0034](../../decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md).

## As built

### 1. The vocabulary policy is decided once (ADR-0033)

- **Upgrade vs new.** `AppConfig`'s serde default for an absent `mcp_vocabulary_policy` is now
  `open` (`legacy_mcp_vocabulary_policy`); `AppConfig::default()` stays `extend_with_approval`.
  `ConfigStore::open` writes the defaults **at once when there is no file** (`Loaded::Missing`; a
  read-only store writes nothing), so a fresh install that never saves a setting cannot be read as
  an old config on its next start. Every save writes the field, so an upgraded config's `open` is
  written down the first time anything is saved. A config that cannot be read, or one quarantined
  as corrupt, keeps today's handling (the fallback; the new defaults).
- **`add_tag`** (`Engine::legacy_add_tag`, `crates/lodestash-engine/src/ops/tags.rs`): under `open`
  unchanged (`Op::TagBatch`); under `controlled` / `extend_with_approval` the term is checked at
  the request (`validate_vocabulary_assignments` → `vocabulary_term_unknown`, 422) and the write is
  `Op::GuardedTagBatch`, so it is checked again inside its transaction. Still immediate, still
  `ai:legacy-agent`; approval stays `write_tags`'s. Its tool description says so (`lodestash-protocol` `ops.rs`;
  `protocol.schema.json` and `generated.ts` regenerated).
- **Settings.** `update_settings` already refused a word that is not one of the three (`400`); the
  engine side needed nothing else. The web: **Agent vocabulary** in the MCP card
  (`web/src/features/settings/McpCard.svelte`, a `SegmentedControl` in a `SettingRow`, above
  ALLOWED ACTIONS; `vocabularyLine`, `vocabularyPolicy` in `settings.ts`), saved through
  `onsettings({mcp_vocabulary_policy})`. Not drawn in the prototype yet: one DEVIATIONS row
  (`settings+mcp`) until the designer draws it.
- **Tests (failed first).** `config_store.rs`
  `a_config_that_predates_the_vocabulary_policy_keeps_the_open_policy`,
  `a_new_config_is_written_with_extend_with_approval_and_keeps_it`; `lodestash-api/tests/analysis.rs`
  `add_tag_is_held_to_the_vocabulary_policy`; `McpCard.test.ts` "the vocabulary policy is one of
  three…". Coverage of what already held: `lodestash-api/tests/library.rs`
  `the_vocabulary_policy_is_the_persons_setting` (default read, set, `400`, absent keeps it, a
  bearer refused). Four tests of other things tagged through `add_tag` on a fresh engine now say
  `open` explicitly (`Fixture::open_vocabulary`, the MCP `e2e` test), as an upgraded config would.

### 2. A normal launch wakes the background instance — option (c) (ADR-0034)

**Built: the review's option (c).** It cost one module (`crates/lodestash-desktop/src/background.rs`)
and no new dependency, and — unlike the fallback (drain, exit, take over, resubmit on
`job_not_found`) — loses no in-memory job, so the fallback was not built.

- **Who holds the lock.** `--background` on the person's own profile (and where a window can open:
  Linux needs `DISPLAY`/`WAYLAND_DISPLAY`) runs `background::run`: the same start as headless under
  a windowless Tauri event loop with `tauri-plugin-single-instance` and the window-state plugin
  (`window::builder(lock, geometry, on_second)`). Anything else — any `LODESTASH_*` location
  override, a display-less Linux session — runs `headless::run` exactly as before
  (`background::holds_the_instance`).
- **The wake.** A normal launch is the lock's second instance; the plugin hands its arguments over
  the OS's channel and exits it. `window::on_second_launch(Launch::of(args), has_window)`: a
  headless launch (`--background`, `--serve`) is **ignored** — in the window app too, which used to
  focus for any second launch; the person's launch **focuses** an open window or **opens** one. On
  open (`background::wake`, once — `Held::wake`): the window is built off the event loop's thread on
  the starting notice, follows the engine's status (`window::settle`), gets the desktop with itself
  as the dialogs' parent (`boot::attach_desktop`), and signs in with a code minted in this process
  (`window::sign_in`, shared with the window mode). The boot thread's idle loop stops at the next
  poll (`Held::idle_exit_due` is false once woken); closing the window then ends the process.
- **Security properties.** Nothing over HTTP, no bearer-callable operation and no MCP tool can wake
  the instance or mint a code; the code never leaves the process and goes only into its own
  webview's navigation. The channel is the OS single-instance one, which anyone able to start the
  app as the person could already use. A headless second launch cannot raise a window.
- **The MCP-launched app is the person's again.** `lodestash-mcp` always passes
  `LODESTASH_ENGINE_JSON`, which made every app it launched an "override" profile — no lock, no
  desktop, no MCP child. `Profile::from_with` no longer counts it when it names the platform's own
  `engine.json` (`lodestash_api::handshake_path`).
- **Testing without the person's profile.** The decisions are pure and unit-tested
  (`Launch::of`, `on_second_launch`, `holds_the_instance`, `Held`, `Profile::from_with`).
  `LODESTASH_INSTANCE_ID` — read only on a fully private profile, letters/digits/`-` — suffixes the
  context's identifier, so the real binary can run the loop on a sandbox lock:
  `tests/serve.rs` `a_background_instance_holds_its_lock_and_a_second_background_launch_leaves_it_alone`
  (Windows) starts `--background`, reads `/v1/status`, starts a second `--background` that leaves
  at once (exit 0, nothing published) while the first serves on and logs that it ignored it. The
  wake itself opens a window, so no suite runs it; no test takes the real lock or touches the real
  profile.
- **The `catalog_locked` notice** now names what is left holding a catalog with no window: a
  `--serve`, or a background instance where no window can open (`landing.rs`).

### 3. Hardening

- **(a) The launched app's environment** (`crates/lodestash-mcp/src/launch.rs`):
  `background_command_from` calls `env_clear()` and passes only what `inherited` admits — on
  Windows the system and user folder variables (`SystemRoot`, `windir`, `SystemDrive`, `ComSpec`,
  `PATHEXT`, `TEMP`/`TMP`, `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `ProgramData`, the Program
  Files set, …), elsewhere `HOME`, `TMPDIR`, the XDG folders, the locale, `DISPLAY`,
  `WAYLAND_DISPLAY`, `DBUS_SESSION_BUS_ADDRESS`; Unity's `ASSETSTORE_CACHE_PATH`; `LODESTASH_*`
  except `LODESTASH_MCP_TOKEN` — then the handshake path. No `PATH`: the app runs its few
  commands by name from the system folders (Windows) or the libc default path. Tests (failed
  first, against the same code with the clear removed): the `Command`'s environment from an
  injected hostile one, and a real launch of a fake app that writes down its whole environment
  (`FakeApp::record_env`). The fake app's `ping` is now named by its full path, since it no
  longer gets a `PATH`. The real binary still launches through it
  (`tests/serve.rs` `the_mcp_server_launches_the_real_app_in_the_background`).
- **(b) Approve's clickjacking guard** (`web/src/features/settings/focusGuard.ts`): Settings'
  AGENT REQUESTS **Approve** ignores activation for 1 s after the window's `focus` or the
  document becoming `visible`; Deny is never held back. Tests: `focusGuard.test.ts` (injected clock
  and targets) and `SettingsScreen.test.ts` "Approve ignores a click in the first second…" (failed
  first).

## Gates

2026-11-23, on this branch (`CARGO_TARGET_DIR` of its own): `cargo test --workspace` 999 passed,
0 failed (986 before); clippy `--workspace --tests -D warnings` clean; `cargo fmt --all --check`;
`protocol-schema --check`; `web:check` (svelte-check 0 errors, 0 warnings; generated types match);
vitest 774 passed (`AssetGrid.virtual`'s frame-time check failed twice while other worktrees were
building, passed alone and on the next full run — untouched code); `scripts:test` 33;
`design:tokens` 335, `design:check` 27 states; app gate 526 checks, 0 failed; `check-docs` 0 dead,
`check-board` 0 stale. No `lodestash-*` process left running.

## Not done

- **The wake is not driven by a test** of the real binary: it opens a window, which no suite may
  do on the owner's screen. Its pieces are tested (the decision, the shared sign-in path the window
  mode's ignored `tests/window.rs` drives, the lock on a sandbox identifier); the owner can check it
  by hand: start `lodestash-mcp` with no app running, make a call, then open Lodestash normally.
  *Since 2026-11-30 the wake's sequence is driven at its seam ([designs 12](2026-11-30-v2-designs-12.md)
  §3: `background::Shell`, `second_launch`, three tests); the OS channel delivering it and the real
  window remain the hand check above.*
- ~~The lock test runs on **Windows only**: the plugin uses D-Bus on Linux and the CI legs have no
  session bus or display; macOS was never built (HANDOFF §4).~~ *Runs on every platform since
  2026-11-30 ([designs 12](2026-11-30-v2-designs-12.md) §4): a Linux session without a display or a
  session bus skips it, saying why; CI's Linux leg runs it under `xvfb-run dbus-run-session`
  (advisory).*
- **A `--serve` of the person's own profile** takes no lock, so a normal launch beside it still
  meets `catalog_locked` (the notice says why).
- **Closing the woken window** ends the process, as any window does; it does not fall back to
  background mode for the agent. An agent's next call launches a new background app.
- The **Agent vocabulary** control is the engineer's drawing until the designer's lands
  (DEVIATIONS); the contract gate does not measure it.
- `add_tag` under the strict policies still writes **without approval** — the owner's decision
  covered the vocabulary, not the gate.
