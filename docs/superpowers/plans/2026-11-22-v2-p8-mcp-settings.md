# v2 P8 — Settings → MCP: the app runs its MCP server

> 2026-11-22 — written, then built, on `v2/p8-mcp-settings` off `rewrite/v2` (b8d21aa). Not pushed.
> The app's side of [MCP over HTTP](2026-11-22-v2-p8-mcp-http.md), engine and web in one slice.
> *As built* at the end is the record.

**Goal:** Settings → MODEL CONTEXT PROTOCOL's **Enable MCP server** starts and stops
`lodestash-mcp --http <port>` as a child of the app, on a port and with an access token the app
owns; the card shows what the server is doing and how to point a host at it. Done when the
transport is driven by the app in tests on temp profiles and in the app gate on the fixture
catalog, the gates are green, and the docs say so.

## What the docs intend

- **Who starts it:** the app (ADR-0022: "started by the app's 'Enable MCP server' setting"; v2 spec
  §7: "the app's toggle starts and stops `lodestash-mcp --http 4319` as a child process").
- **What the card shows** (UI-SPEC §11.5, the prototype's MCP card): a status pill
  (`● listening · 127.0.0.1:<port>` / `○ offline`), the toggle, and when on the ENDPOINT (⧉ Copy)
  and the ACCESS TOKEN (↻ Regenerate) — on a **stable configurable port**, default 4319
  (MCP-AND-ENGINES §2).
- **Secrets stay server-side** (v2 spec §4.5: write-only over the API; AI-PIPELINE §5.1: the cloud
  key rests in the OS credential store). The UI-only operations stay off the agent surface: MCP↔REST
  1:1 is for `Agent` operations (ENGINE-API §2).
- **The transport's contract is fixed** (MCP HTTP plan): the token arrives in `LODESTASH_MCP_TOKEN`
  (≥ 32 visible ASCII), the server prints its endpoint as its one stdout line, and leaves when its
  stdin closes.

## Design

**Who owns the child: the engine.** It owns the config the toggle and port live in, the change
feed the status is announced on, and the `/v1` operations that read and rotate the token; the
desktop process hosts the engine, so "the app's child" is the engine's. The desktop owns what the
engine cannot know — where the binary is and what this process's handshake file is called — and
whether this process may run one at all, and hands that over as an `McpLaunch`
(`Engine::attach_mcp_server`), the same seam pattern as the dialogs (`Engine::set_desktop`). An
engine nothing attached to answers `unavailable` and spawns nothing; every test engine is one.
*Tradeoff:* the engine now spawns a process — what it makes harder is an engine with no process
model of its own (a WASM or mobile host); the `McpLaunch` seam is where that would be cut.

**The supervisor** (`crates/lodestash-engine/src/mcp_server.rs`): one thread, started by the
attach, follows the config. On: spawn `lodestash-mcp --http <port>` with the token in the child's
environment only, stdin piped and held open, stdout read for the endpoint line → `listening`.
Off, a new port or a new token: close the child's stdin (it leaves), kill it after 3 s, reap it,
and start again if still wanted. A child that exits on its own, or prints nothing within 10 s, is
`failed` with its last stderr line and is **not restarted** until the person changes something (the
toggle, the port, the token) — a crash loop never runs unattended. *(Superseded 2026-11-23 by the
owner's decision: it is now restarted a few times first — As built, "Automatic restart".)* Every
state change bumps the
change feed's `config_gen`: the feed carries generations only, and the card re-reads
`mcp_server_status` when the config generation moves, which also covers a child that dies with no
config write at all. The app leaving stops the child (`boot::leave` on the window's exit and
`--serve`'s); a process that dies without that takes the child with it, because the stdin pipe
closes.

**The token.** Minted by the app on first need: `lode-mcp-` + 64 hex digits from two v4 UUIDs
(244 bits from the OS RNG, as the API's session cookie — no new dependency). **Kept until
↻ Regenerate** (the MCP HTTP plan's open question 3, answered by default; still the owner's to
flip): a host configured once keeps working across restarts. Where it rests:

| Profile | Store |
|---|---|
| the person's own (no `LODESTASH_*` override, the app's own config), Windows | Windows Credential Manager, entry `Lodestash` / `mcp_http_token` (`secrets::OsCredential::MCP_TOKEN`, beside the cloud key's `api_key`) |
| the person's own, Linux/macOS | memory, for the run (no credential store is wired; the cloud key's plaintext-config fallback is **not** used for this one) |
| any `LODESTASH_*` override (test, gate, fixture) | memory, for the run — the OS store is never read or written |

It is never in `config.json`, a log line, the Settings DTO or `mcp_server_status`; it leaves the
engine through exactly one operation, `reveal_mcp_token` (the person's session only), which the
card calls on **Show** and **⧉ Copy** and never caches. The card's host commands read
`LODESTASH_MCP_TOKEN` rather than carrying the token, so it does not land in shell history.

**Which process may run it** (`boot::mcp_launch`): the person's own app, or a profile whose config
**and** handshake are both overridden (a fixture run, the app gate — everything the child would
use is that profile's). A partial override (another catalog on the person's config, say) is
refused: the port and toggle would be the person's while the child forwarded to another library.
The binary is `lodestash-mcp` beside the app — where `lodestash-mcp` itself looks for the app — and
nothing else is searched. The child is given `LODESTASH_ENGINE_JSON` naming this process's own
handshake (it forwards to this app and no other) and `LODESTASH_APP` naming this binary.

**Operations** (ENGINE-API §2; all `Ui`, so a bearer caller is `403 denied` at the adapter, and
the engine refuses an agent caller again for the two that touch the token):

| Operation | Route | Answers |
|---|---|---|
| `mcp_server_status` | `GET /v1/settings/mcp` | `McpServerStatus {enabled, port, state, endpoint, error, token_kept}` — `state` is `off · starting · listening · failed · unavailable` |
| `reveal_mcp_token` | `POST /v1/settings/mcp/token` | `McpToken {token}` |
| `regenerate_mcp_token` | `POST /v1/settings/mcp/token/regenerate` | `McpServerStatus` |

The toggle and port are two more Settings fields (`agents` section): `mcp_http_enabled` (absent on
a write is off) and `mcp_http_port` (absent keeps the stored port; outside 1024–65535 is
`invalid_argument` before anything is saved).

**The card** (`web/src/features/settings/McpCard.svelte`): the pill and a status line (what it is
doing, or why not), **Enable MCP server**, a **Port** field; when on, ENDPOINT (⧉ Copy), ACCESS
TOKEN as dots until **Show** (**Hide**, **⧉ Copy**, **↻ Regenerate** — which asks first), where the
token rests, and the Claude Code and Codex registration commands from the crate README, each to
copy. Nothing is registered with any host. New primitives: `StatePill`, `CopyField`. Differences
from the prototype are in DEVIATIONS.md (`settings+mcp`).

## Threat model, added to the transport's

| Threat | Defence | Test |
|---|---|---|
| An agent (bearer caller) reads the token and opens itself a second door, or rotates the person's | the three operations are `Ui`: the adapter answers 403; the engine refuses an agent caller again | `the_token_is_the_persons_and_nothing_runs_unattached`; over HTTP in `supervised.rs` |
| The token on disk or in a log | never in `config.json`, the Settings DTO, the status or a log line; in the OS credential store on the person's profile only | `the_switch_starts_and_stops_the_server_with_the_token_in_its_environment_only`; the app gate's read-back |
| A test or fixture touching the person's credential store or port | any `LODESTASH_*` override holds the token in memory; a partial override may not run the server at all | `only_the_persons_own_profile_uses_the_os_credential_store`, `the_mcp_server_runs_only_where_its_config_and_handshake_are_this_profiles` |
| The token reaching the app's own environment, or another child | set on the one `Command` only; `lodestash-mcp` drops it from an app it launches (transport plan) | the fake child reports its environment; this process's has no `LODESTASH_MCP_TOKEN` |
| A child outliving the app | stopped on the way out; otherwise its stdin pipe closes with the process | `leaving_stops_the_server`, `leaving_stops_a_child_that_never_said_it_listens` |
| A crash loop | five tries with a growing wait (31 s in all), then a failed child waits for the person; nothing is tried while it is switched off or the app is leaving (2026-11-23) | `a_server_that_dies_is_restarted_a_few_times_then_waits_for_the_person`, `switching_it_off_or_leaving_cancels_a_pending_restart` |
| A forgotten host still holding an old token after ↻ Regenerate | the running server restarts on the new token; the old one is 401 | `regenerating_restarts_the_server_on_the_new_token`; `supervised.rs` and the app gate, against the real binary |

## Open questions for the owner

1. **Token lifetime** (the transport plan's question 3): built as *kept until ↻ Regenerate*. A
   per-start token is one line in `TokenSlot::get` — but breaks every host on every restart.
2. **Linux and macOS** hold the token in memory (a new one each start), since no credential store
   is wired there; wiring Secret Service / Keychain is a dependency decision (TECH-STACK).
3. ~~**No automatic restart** of a child that died. A restart-with-backoff is easy to add; the
   failure is shown instead so a broken port or binary is not retried behind the person's back.~~
   **Decided 2026-11-23: it restarts by itself** — a few tries with a growing wait, then it stays
   off with the error until the person changes a setting. Built the same day (*As built*,
   "Automatic restart").
4. **ALLOWED ACTIONS** (the per-tool allow-list's toggles, card 178) — built the same day,
   [its own plan](2026-11-22-v2-p8-mcp-allowed.md).

## As built (2026-11-22)

- **Protocol** — `AgentSettings.mcp_http_enabled` / `mcp_http_port`, `McpServerState`,
  `McpServerStatus`, `McpToken`, `MCP_HTTP_PORT_DEFAULT`; the three `Ui` operations. `dto_wire.rs`
  lists the two new optional fields and what their absence means (off; unchanged); `catalog.rs`
  pins the three operations to `Ui`. `protocol.schema.json` and `web/src/api/generated.ts`
  regenerated.
- **Engine** — `mcp_server.rs` (the supervisor and token slot), `secrets.rs` (the `SecretStore`
  trait the config store already used, now shared: `OsCredential::{API_KEY, MCP_TOKEN}`,
  `MemorySecret`), `AppConfig.mcp_http_enabled` / `mcp_http_port`, `Engine::{attach_mcp_server,
  refuse_mcp_server, stop_mcp_server, set_mcp_token_store}`, the port check in `save_settings`.
  `Inner::drop` stops the child before the writer.
- **Desktop** — `boot::mcp_launch` (the profile rule, the binary beside the app, the child's
  environment), `boot::serve` attaches it once the API listens, `boot::leave` on the window's exit
  and in `--serve`/`--background` before the handshake is removed. `Profile.private`.
- **Web** — `McpCard.svelte`, `StatePill`, `CopyField`, the view model in `settings.ts`
  (`mcpPill`, `mcpLine`, `mcpTokenHome`, `mcpHostCommands`, `mcpPort`), SettingsScreen's question
  for ↻ Regenerate, SettingsApp's `mcp_server_status` resource and token handling.
- **Contract** — a new state `settings+mcp` (the prototype with the switch on; 13 anchors, no
  positions), its gallery page `#settings-mcp`, and the app gate's state (the real server, on a
  free loopback port — never 4319). DEVIATIONS: the regenerate button's primitive gap, and a row
  for what the card does beyond the prototype.
- **Tests.** Engine (`mcp_server::tests`, eight): the supervisor against this test binary run again
  as a stand-in server (listen / die / say nothing) — on, listening, the token in the child's
  environment and nowhere else (not this process, `config.json`, the settings or the status), the
  feed announcing each step; ↻ Regenerate restarting on the new token; a dying child `failed` with
  its last stderr line and not restarted until the port changes; dropping the engine stopping a
  silent child; the token kept across a restart on a test credential store and replaced when the
  stored value is unusable; the OS-store rule; agents refused, ports refused, nothing run
  unattached. Desktop: `mcp_launch`'s profile rule and environment. `lodestash-mcp`
  (`tests/supervised.rs`, two): the **built** server driven by the engine against today's `/v1`
  router — the app's token lets a client call `get_server_info` (forwarded to this app), another
  token is 401, the app's own agent token gets 403 from the three operations, ↻ Regenerate locks
  the old token out, a taken port is `failed`, off frees the port, and leaving stops it. Web
  (vitest): the view model, the card (hidden token, Show/Hide/Copy/Regenerate as intents, the port
  field's refusal, commands never carrying the token), and the screen's question before a
  regenerate. App gate: a behaviour check through the UI — port, switch, Show, `tools/list` over
  real HTTP with the shown token (27 tools), 401 without, ↻ Regenerate asked and the old token
  refused, the token in no read and not on the page after Hide, off releasing the port.
- **Dependencies:** none new (`keyring` and `uuid` were already the engine's).

### Automatic restart (2026-11-23, branch `v2/p8-ort-nuget`)

The owner's decision (HANDOFF §6): a crashed server restarts by itself, a few times with a growing
wait, then stays off with its error until the person changes a setting.

- **Policy** (`mcp_server::RESTART_WAITS`, `STEADY`): five tries, waiting **1, 2, 4, 8 and 16 s**
  before each (31 s in all — long enough for a port to be released, short enough that a server
  that will not run is reported within a minute). A server that has **listened for 60 s** has
  recovered: should it stop again, its tries start over. After the fifth try it is `failed` —
  "… it stopped 6 times in a row, so it stays off until a setting changes" — and the toggle, the
  port or the token is the person asking again, with five fresh tries.
- **What counts as stopping by itself:** the child exits, or never prints its endpoint within
  `START_WAIT`. A program that **cannot be started at all** is `failed` at once — another try
  would change nothing.
- **Never** while it is switched off (the pending try is dropped and the state is `off`), nor once
  the app is leaving (`shutdown` wakes the supervisor out of its wait at once; nothing is started).
- **Over `/v1`:** a new state `restarting` (waiting for the next try; `error` says why it
  stopped) and an optional `McpServerStatus.restart` — `{attempt, max_attempts, in_ms?}` —
  present while a restart is under way: waited for (`in_ms`), starting, or listening until it has
  stayed up for `STEADY`. Every step is a `config_gen` on the feed, as before. Additions only:
  `restart` is optional in the schema; the web's union gained `restarting`.
- **The card:** `↻ restarting` (warning) and "Not running: *why*. Starting it again in *n* s (try
  *a* of *m*)…"; while a restarted child starts, "Starting on port *p*… (try *a* of *m*)". The
  wait is as read when the status changed — the card re-reads on each step, not each second.
- **Tests** (`mcp_server::tests`, the stand-in child): the app's policy is five growing waits; a
  dying child is restarted after each wait (gaps measured), shown `restarting` with its try and
  why, announced, then `failed` after the last and left alone — a save of something else does not
  restart it, a new port does; with no tries it is `failed` at once; switching off during a wait
  and leaving during a wait both end it with no try (leaving within 0.5 s); a `flaky` stand-in that
  listens then crashes gets its tries back after `STEADY` (one try allowed, three starts; its
  stand-ins are checked to have exited). Every test stops the engine's server before it ends.
  `lodestash-mcp`'s `supervised.rs` now expects the real server on a taken port to be tried twice
  (short waits) before `failed`. Web (vitest): the pill and the line for `restarting` and for a
  restarted start.
- `Engine::set_mcp_restart_policy` (and `RestartPolicy`, re-exported) is how a test shortens the
  waits; the app never calls it.
