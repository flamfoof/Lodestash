# v2 P8 — Settings → MCP: ALLOWED ACTIONS

> 2026-11-22 — written, then built, on `v2/p8-mcp-allowed` off `rewrite/v2` (2a46f38). Not pushed.
> The card's last part ([MCP settings plan](2026-11-22-v2-p8-mcp-settings.md), *Open questions* 4).
> *As built* at the end is the record.

**Goal:** the MODEL CONTEXT PROTOCOL card's **ALLOWED ACTIONS** — one switch per agent tool — on
the engine's existing allow-list. A switch decides what every agent caller may call (stdio, HTTP,
REST alike); a switched-off tool is refused closed; the change is saved, announced on the change
feed, and cannot be made by an agent. Done when that is proven on both MCP transports against the
built binary and in the app gate, and the gates are green.

## What the docs intend

- **A literal per-tool allow-list** of the real tools, one toggle each (UI-SPEC §11.5, FEATURES
  §6.5, card 178 — superseding the prototype's three group switches; design/README maps the
  placeholder names onto real tools). The list is whatever the catalog declares
  (`agent_tool_names()`).
- **Default: every tool on**; the person switches tools off (UI-SPEC §11.5). Persisted as
  `config.mcp_disabled_tools`, the names switched off.
- **One gate for every plane**: the REST route consults the allow-list on every request
  (`Engine::agent_tool_enabled` via `ServerState::allows`), and the MCP server forwards every tool
  to that route — so the gate is MCP↔REST 1:1 without a second list. A switched-off tool answers
  `tool_disabled` (MCP-AND-ENGINES §2, ENGINE-API §4). The gate's reading of a request is
  `routes::operation_for` — the decoded, last value (ADR-0024, V2-R1c).
- **Refused, or hidden from `tools/list`?** The docs say *refused*: "MCP refuses the tool"
  (UI-SPEC §11.5), "a switched-off tool answers `tool_disabled`" (MCP-AND-ENGINES §2). Hiding is
  also the worse design here: `tools/list` is the catalog's (`tests/stdio.rs` holds it to that),
  `lodestash-mcp` would have to ask the app on every list — and `get_server_info`, the one tool that
  says what is on, can itself be switched off — and the stateless Streamable HTTP transport has no
  session to send `notifications/tools/list_changed` on, so a host that cached the list keeps a
  stale one either way. Built as: **listed, refused at the call** with the detail "Enable it in
  Settings ▸ Model Context Protocol"; `get_server_info.enabled_tools` names what is on.
- **Settings are the person's** (v2 spec §4.5; ENGINE-API §1): a bearer caller is `403 denied` on
  every `Ui` operation.

## Design

**Two `Ui` operations, not a whole-Settings write.** The card could send `update_settings` with a
new `mcp_disabled_tools` — but that write carries the whole object read earlier, so two switches
flipped quickly race (the second write's list predates the first), and the card would need each
tool's description, which no answer carries. So:

| Operation | Route | Answers |
|---|---|---|
| `list_agent_tools` | `GET /v1/settings/mcp/tools` | `AgentTools {tools: [{name, summary, effect, enabled}]}` — the catalog's `Agent` operations in order, each with its MCP description and effect |
| `set_agent_tool` | `PUT /v1/settings/mcp/tools/{name}` | `{enabled}` required → `AgentTools`; one switch, changed inside `ConfigStore::update` (so concurrent switches both land) |

`set_agent_tool` takes its tool from the path (decoded once by the router, which already lets the
path win over a body field of the same name); only an agent tool exactly as the catalog spells it
is a switch — another case, a space, a UI operation is `404 not_found` and nothing is saved.
`enabled` is required and the args type denies unknown fields (ADR-0024: an absent field never
decides). The engine refuses an agent caller again (`person_only`), as for the MCP token: an agent
that could switch tools would set its own permissions. `update_settings` still writes the list
(ADR-0024 made it a required field), and stays `Ui`.

*Tradeoff:* two more `Ui` routes beside `update_settings`' field — what it makes harder is keeping
one write path for the list; the Settings DTO still carries it, so a whole-Settings write that
read a stale list can undo a switch flipped in between (the card re-reads Settings on the feed's
config generation, which every switch moves).

**The card** (`McpCard.svelte`): ALLOWED ACTIONS · *N of M on*, a sentence on what the switches
govern, then one `SettingRow` per tool — the name in mono (`SettingRow`'s new `code` title), the
description followed by what it does to the library (reads only · changes the library · starts a
job · waits for your approval), its `Switch` (disabled while its own write is saved). Shown
**whether or not the HTTP server is on**: the switches govern stdio and REST too, which need no
server.

## Threat model

| Threat | Defence | Test |
|---|---|---|
| An agent switches a tool on (or another off) | both operations `Ui`: the adapter answers `403 denied`; `set_agent_tool` refuses `Caller::Agent` in the engine; neither is an MCP tool; `update_settings` is `Ui` too | `allowed.rs` (api): `an_agent_cannot_switch_a_tool`; engine: `an_agent_cannot_switch_a_tool_and_only_real_tool_names_are_switches`; mcp: `an_agent_cannot_switch_a_tool_over_either_transport` (protocol error on stdio and HTTP; the forwarded token gets 403) |
| A switched-off tool reached over one transport but not another | one gate, on the REST route both MCP transports forward to | mcp: `a_switched_off_tool_is_refused_over_stdio_and_http_and_answers_when_on`; the app gate over the real HTTP server |
| A switched-off tool reached by another spelling of its route | the router matches the literal path; anything else is 404/405 | api: `a_disabled_tool_has_no_other_spelling` (trailing and doubled slashes, encoded and upper-case segments, dot segments, `;`, `%00`, a query naming another tool, method-override headers) |
| `semantic_search` reached under `search_assets`' switch, or the reverse | `operation_for` (V2-R1c); `lodestash-mcp` drops input the type does not declare and a fixed query cannot be overridden | api: `the_search_gate_and_the_handler_agree…` (extended: encoded key and value, repeats, `;`, `+`, `%26`, double encoding, `MODE`); mcp: `a_disabled_tool_is_not_reached_by_duplicated_or_encoded_arguments` (`mode` in arguments, a repeated `name` or `params` in the JSON-RPC call, a JSON-escaped name) |
| A switch that names one tool switches another | the path's name wins over the body's; a repeated JSON key is read once (the last); an encoded name is the name it decodes to and nothing else | api: `a_switch_names_one_tool_however_the_request_is_spelled` |
| A lost switch when two are flipped at once | the change runs inside the config store's update | engine: `the_person_switches…` saves exactly one name, twice off is once |

## Open questions for the owner

1. **Listed or hidden?** Built as listed-and-refused (above). Hiding would need `lodestash-mcp` to
   ask the app on every `tools/list` and would still leave a stale list in a host that cached it.
2. ~~**A bulk switch** ("all read-only", "none"): not in the spec; one row per tool is what card 178
   asks for. Easy to add as a third `Ui` operation if 27 rows prove tedious.~~ **Decided
   2026-11-30** ([ADR-0039](../../decisions/ADR-0039-release-1-0-scope.md) §7) as one "Read-only"
   preset beside the rows; **built 2026-12-01** ([R14](2026-12-01-r14-agent-safety.md) §1) — UI
   only, one `update_settings` write, no new operation, the toast's Undo.

## As built (2026-11-22)

- **Protocol** — `AgentTool`, `AgentToolEffect`, `AgentTools`, `SetAgentToolArgs`; the two `Ui`
  operations; `tests/catalog.rs` pins them to `Ui`. `protocol.schema.json` and
  `web/src/api/generated.ts` regenerated.
- **Engine** — `Engine::agent_tools` / `switch_agent_tool` (`ops/bridge.rs`), the two trait
  methods (`ops/mod.rs`, `person_only` on the switch). No change to the gate itself: it already
  read the config on every request.
- **Web** — ALLOWED ACTIONS in `McpCard.svelte`; `agentToolLine`, `agentToolsCount` in
  `settings.ts`; `SettingRow`'s `code` title; SettingsScreen and SettingsApp carry the list and
  the switch (`list_agent_tools` on the `config` key, `set_agent_tool` one write per tool, busy per
  tool); the gallery's `#settings-mcp` lists five real tools, one off.
- **Contract** — `settings+mcp` gains six anchors (the label, the first row's box, padding, name,
  line and switch; no positions). DEVIATIONS: a row for ALLOWED ACTIONS (real tools, not three
  groups; shown with the server off). The app gate's MCP behaviour switches `get_server_info` off
  in the card and calls it over the real HTTP server: `tool_disabled`, still listed, a neighbour
  answers; on again, it answers. Its teardown switches every tool back on.
- **Tests** — engine 2, api 4 (+ the V2-R1c search test extended), mcp 3 (`tests/allowed.rs`;
  `HttpMcp` moved to `tests/common/http_mcp.rs`, stdio gained `send_raw`), vitest 2.
- **Dependencies:** none new.
- **Gates (2026-11-22):** `cargo test --workspace` 882 passed (873 + 9); clippy `--tests -D
  warnings` and `cargo fmt --check` clean; schema and generated types `--check` clean;
  `web:check` 0 errors; vitest green; `design:tokens` 0 problems, `design:check` 438 anchors;
  gallery gate 545 checks and app gate 495 checks, 0 failed; `check-docs` 0 dead,
  `check-board` 0 stale. No `lodestash-mcp` left running.
- **Found on the way:** a debug build of this workspace with debuginfo and incremental caches is
  ~27 GB per target dir; with G: full, this slice built on C: with `CARGO_PROFILE_DEV_DEBUG=0`
  and `CARGO_INCREMENTAL=0` (5 GB). `a_disabled_tool_has_no_other_spelling` allows a `200` outside
  `/v1/` only when it is not JSON — the static UI's fallback answers `/V1/…` once a web build
  exists.
