# R14 — agent safety: ALLOWED ACTIONS' Read-only preset, and a token per agent destination

> 2026-12-01 · board card **R14** (Release lane), from `main` at `3df9008f`. Two features the
> [release review](../../reviews/2026-11-30-release-readiness.md) left for later — L11's preset
> (decided in [ADR-0039](../../decisions/ADR-0039-release-1-0-scope.md) §7) and L7's credential per
> destination (the [byte-consent plan](2026-11-23-v2-byte-consent.md)'s *Not done*). The owner was
> away and asked for the recommended option; each choice is under *Choices*. Method as
> [designs 14](2026-11-30-v2-designs-14.md): drawn in the prototype first, then built to it.

## §1 ALLOWED ACTIONS' Read-only preset

**Found.** One switch per agent tool (`list_agent_tools` / `set_agent_tool`); the allowed-actions
plan's open question 2 asked for a bulk switch, and ADR-0039 §7 decided it as a single "Read-only"
preset beside the rows. Each row's `effect` is already the operation catalog's
(`AgentToolEffect` from `OpSpec.effect`: `read`, `write`, `job`, `gated`).

**The rule for "writes".** A tool writes when its catalog effect is anything but `read` —
*changes the library*, *starts a job*, *waits for your approval*. The card reads it from
`list_agent_tools`' `effect`; nothing lists tools by hand. Read-only switches those off and leaves
every read as the person set it (on or off): a safety preset never switches anything on.

**Drawn first.** The prototype's ALLOWED ACTIONS label shares its line with **◇ Read-only**
(the line-button style, at the line's end). Pressed: the tools whose description does not end
*reads only* go off, the count falls (*· 2 of 5 on*), the button is inert — struck, 35 %, its reason
(*Every tool that changes the library is already off*) its tooltip — and a toast says *Read-only —
switched off 2 tools that change the library; reads stay as they were* with **Undo** (the
prototype's toast gained one optional action, gold, as the app's `Toast` draws it; it stays 6 s).
New contract state `settings+mcp+readonly`; `settings+mcp` gains `settings.mcp.tools.readonly`.

**Built.** UI only, through the existing settings operation: `readOnlyPreset` (`settings.ts`) works
out the new `mcp_disabled_tools` — what is off now (the rows, and any stored name the catalog no
longer has) plus every enabled tool whose effect is not `read` — and `SettingsApp` writes it in one
`update_settings`; the toast's **Undo** writes back the list as it was. `McpCard` draws the button
in the heading's line (`Button` `unavailable` when nothing is left to switch off, busy as `tools`).

## §2 A token per agent destination ([ADR-0044](../../decisions/ADR-0044-a-token-per-agent-destination.md))

**Found.** Every agent presented the `engine.json` bearer to the app, and every `--http` host the
one server token; the engine answered the most restrictive consent among the destinations
(`egress::agent_may_receive`). `secrets.rs` keeps the server's token in Credential Manager
(`mcp_http_token.Lodestash`) through `keyring`; the uninstall hook deletes it by name.

**Design.** The decision and its consequences are the ADR's; in brief —

| Piece | Where |
|---|---|
| A destination's token: `lode-dst-` + 64 hex; held per destination, loaded only for one flagged `own_token`, cleared with it | `mcp_server/destinations.rs` (`DestinationTokens`), in the supervisor's state |
| Kept in Credential Manager, user `mcp_destination_token.<id>`, service `Lodestash` (target `…<id>.Lodestash`); memory on any other profile | `secrets.rs` (`SecretVault`, `OsVault`, `MemoryVault`) |
| `own_token` on `AgentDestination` — the engine's; a Settings write keeps the stored value | `config_store::settled_destinations` |
| Three `Ui` operations: reveal, regenerate (also "make"), revoke | `ops.rs` catalog; `ops/mod.rs` (`person_only` again) |
| The `--http` child admits each, from `LODESTASH_MCP_DESTINATION_TOKENS`, restarts when they change | `mcp_server.rs` (`Key.destinations`); `lodestash-mcp/src/http.rs` (`Door::which`) |
| The child forwards the presented token as `X-Lodestash-Destination-Token`; stdio sends `LODESTASH_DESTINATION_TOKEN` | `lodestash-mcp/src/tools.rs` (`destination_of`), `forward.rs` |
| The app tells the destination apart: `Caller::Destination`; a token it does not hold is `401` | `lodestash-api/src/auth.rs`; `Engine::agent_destination` |
| Its consent alone; everyone else as before | `egress::agent_may_receive_as` and friends; `Engine::agent_bytes*` |
| Never logged | `lodestash_log::redact`: `lode-dst-…` / `lode-mcp-…` named or not |
| The uninstaller enumerates them | `nsis/hooks.nsh` (`LODESTASH_DELETE_CREDENTIALS`: `CredEnumerateW` on the prefix, the suffix checked) |

**Drawn first.** Under each destination's consents, an **Own access token** well (the
*Destination* well's shape): with none, *none — uses the server's token* in dim mono, **+ Own
token**, and the line saying what that means; with one, the token as gold dots, **Show**, **⧉ Copy**,
**↻ Regenerate** and **Revoke** — the last two through the destructive confirm, naming the
destination (`destRegen`, `destRevoke` asks) — and *Only this host holds it, so it gets this
destination's consent alone. Revoke it, or remove the destination, and the host is refused.* New
state `settings+mcp+token`; `settings+mcp+remote` gains the none variant's anchors. The well sits
inside FILE BYTES' dimmed group, as everything there, and stays live with the master switch off.

**Built.** `McpCard` draws the well per stored destination (`Text` gained `secret` /
`secret-none`); `SettingsScreen` asks before Regenerate and Revoke; `SettingsApp` calls the three
operations (busy as `token:<id>`), holds a shown token only while shown and forgets it on Hide, a
regenerate, a revoke and leaving the screen.

## Threat model

| Threat | Defence | Test |
|---|---|---|
| A process with the `engine.json` token claims a destination to widen its bytes | the app takes the destination's **token**, never its id; compared in constant time against every held token | api `a_destinations_own_token_gets_that_destinations_consent`; engine `a_token_is_its_destinations_and_is_cleared_with_it` |
| A revoked or replaced host falls back to the shared consent | a destination header that is not a current token is `401`, not "no token" | api `a_token_taken_away_or_replaced_is_refused_and_leaves_the_store`; mcp `over_http_a_destinations_own_token_gets_its_consent` (revoked while the server still admits it) |
| An agent reads or mints a destination's token | the three operations are `Ui`; the engine refuses an agent again; not tools | api `only_the_person_handles_the_tokens`; engine supervisor test; protocol `catalog.rs` |
| A token reaches a log, the config, Settings or the status | never passed to them; `redact` recognises the prefixes | api `no_secret_in_logs` (revealed, presented, refused after replacement); `lodestash-log` cases; supervisor test reads the config file, settings and status |
| A token reaches the app's own environment, or an app `lodestash-mcp` launches | set on the child's `Command` only (`env_remove` first); `launch::inherited` drops both variables | supervisor test; `launch.rs` |
| A removed destination's token keeps working, or survives in Credential Manager | removal or revoke forgets and clears it at once; a stale entry is never loaded (flag), and cleared when first seen | engine `a_stored_token_is_loaded_only_for_a_destination_flagged_as_having_one`; api test checks the vault; supervisor test |
| A Settings write raises `own_token` to inherit a stored token | `settled_destinations` keeps the stored flag whatever the write says; fresh ids never reuse one in the stored list | config_store `a_written_destination_list_is_settled`; api test (re-added destination) |
| The uninstaller leaves destination tokens behind, or deletes another program's credentials | `CredEnumerateW` on `mcp_destination_token.*`, then the `.Lodestash` suffix checked before `CredDeleteW` | `nsis-hooks.test.mjs`: text rules, and the macro built with NSIS and run on test credentials (two deleted, a wrong suffix and a wrong prefix kept) |
| A malformed destination token in a header or env | `lodestash-mcp` refuses to start (both transports); the app finds no match | `http.rs` `destination_tokens_are_each_held_to_the_rule`; `forward.rs` `a_stdio_destination_token_is_usable_or_refused` |

## Tests

- **Protocol**: `catalog.rs` — the three operations among the UI's own, pinned `Ui`;
  `dto_wire.rs` — `own_token` absent is `false`.
- **Engine**: `egress` `an_identified_destination_gets_its_own_consent`; `mcp_server::destinations`
  four (bound and cleared, a stale entry, constant time, the real store's target name under a test
  service of its own — removed again); `mcp_server::tests`
  `a_destinations_token_restarts_the_server_and_reaches_only_its_environment`; `config_store`
  `a_written_destination_list_is_settled` (extended).
- **API**: `tests/destination_tokens.rs` (three); `no_secret_in_logs` (extended).
- **MCP**: `tests/destinations.rs` — the built binary over `--http` and stdio; `http.rs` two unit
  tests; `forward.rs` one.
- **Log**: redaction cases for both prefixes, named and bare.
- **Web**: `McpCard.test.ts` (the preset's rule and button; the token well's two variants and
  intents), `SettingsScreen.test.ts` (made at once; replaced or revoked only after yes).
- **Scripts**: `nsis-hooks.test.mjs` — two new tests (the rule, and the built macro).

## Choices (the owner away: the recommended option each time)

1. **Read-only never switches a tool on.** "Leaves the read tools on" is read as *leaves them as
   they are*: a preset meant for safety must not widen access the person narrowed.
2. **Undo is the toast's**, writing back the exact list the person saw, rather than a stored
   "before" or a second preset.
3. **One `update_settings` write**, the existing settings operation, not N `set_agent_tool` calls:
   atomic, and no new operation.
4. **Tokens are made on request** (**+ Own token**), not for every destination: a destination
   without one keeps the shared token, so nothing changes until the person acts (backward
   compatible).
5. **The app identifies; the server only admits.** The server forwards the presented token, and
   the app compares it — so a script holding `engine.json`'s token cannot name a destination it
   has no secret for.
6. **A token the app no longer holds is refused, not downgraded**, so revoking cuts a host off.
7. **An identified destination's own `remote` label decides its audio**; other destinations'
   labels no longer withhold its sound.
8. **Stdio too**: `LODESTASH_DESTINATION_TOKEN`. The same header, at the cost of one variable.
9. **Restart the `--http` child on a token change**, as a regenerate does, rather than a live
   token list in the child (which would need a channel or a per-request round trip).
10. **The uninstaller enumerates** with `CredEnumerateW` (a deterministic prefix and suffix, ids held
    to `[A-Za-z0-9_-]{1,32}`), rather than a bounded id range or a single blob credential (a blob
    of 16 tokens nears `CRED_MAX_CREDENTIAL_BLOB_SIZE` in UTF-16 and would serialise every write).
11. **The well stays live with the master switch off**: taking a host's access away must not wait
    on its bytes being on.

## Not done

- **Per-destination tool switches** — ALLOWED ACTIONS stays global.
- **The shared server token cut down to tokenless destinations.** A host still using it gets the
  intersection of all destinations; to cut it off, regenerate the server's token.
- **No live token list in the `--http` child**: a change restarts it (about a second).
- **Leftover credentials from a hand-edited config** (a destination deleted from `config.json`
  while the app was closed) are not swept at start; the uninstaller's enumeration catches them.
- **The real uninstall** on a clean VM stays the owner's (R7); here the macro was built and run.

## DEVIATIONS / provenance

DEVIATIONS: one row — the `Button` primitive's 5 px gap on `settings.mcp.tools.readonly`,
`settings.mcp.dest.token.create`, `settings.mcp.dest.token.regenerate` (as for every MCP card
button). PROVENANCE: one row and the new hash. Screenshots
`docs/design/screenshots/2026-12-01/settings_mcp_readonly.png`, `settings_mcp_token.png`,
`settings_mcp_remote.png`.

## Gates

On `main` at `3df9008f`, in this worktree's own target directory
(`G:/GameDev/lodestash-r14-target`, `CARGO_PROFILE_{DEV,TEST}_DEBUG=0`, removed after). Rust 1.96.0:
`cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --all-features` with
`RUSTFLAGS=-D warnings` clean; `cargo test --workspace` **1170 passed, 0 failed, 26 ignored** (76
result lines). `protocol-schema` and `generated.ts` regenerated. `bun run design:tokens` 365 tokens,
0 problems; `bun run design:check` 128 states, 1398 anchors, prototype `1d87ff2f7e230f8c`; `bun run
web:check` 494 files, 0 errors (styles, imports, icons, generated types clean); vitest 905 passed (80
files); `node web/e2e/gate.mjs --gallery` 1711 checks, 0 failed; `node web/e2e/gate.mjs --app` 1427
checks, 0 failed (the new behaviour: *Read-only: 13 of 31 tools off, reads on; Undo: all on · own
token admitted, named `carried-over`; the shared token named none · revoked (asked first): 401, the
shared token 200*); `bun run scripts:test` 53 passed (the NSIS macro built and run on test
credentials, none left); `check-docs` 0 dead references; `check-board` 0 stale citations.

*Surprising:* three earlier full runs each failed one engine test,
`tests_appraise::the_appraise_focus_puts_what_is_on_screen_first` (its 4 s bound, under the suite's
own parallelism; R13's area). It passes alone and in three standalone runs of the engine's 370
tests. `main` itself, run the same way in a separate checkout and target directory, failed a
different engine test in two of three runs (`tests_level1::skip_and_overwrite_hold_to_what_is_there`,
`tests_integrity::a_restore_moves_the_damaged_file_aside…`): the engine suite is load-flaky on
`main`, not made so here.
