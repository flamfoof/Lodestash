# v2 byte consent — per destination, per modality (ADR-0032)

> Branch `v2/byte-consent`, off `main` c91cdd1. The owner approved the decisions below after an
> independent review (2026-11-23). No schema migration: consent is config, not catalog.

## Goal

An agent receives asset bytes only as far as the person consented, per **modality** (visual,
audio) and per **destination** (a named agent host), replacing what the one switch
`mcp_bytes_enabled` meant while `/v1` only grows. Done when:

- a new install releases nothing; a config with `mcp_bytes_enabled: true` carries over as visual
  and audio for one unnamed destination, flagged "carried over — review" until the person answers;
  decided once and written down, like ADR-0033's policy;
- "remote" is a label the person sets (not a boundary the engine checks); a destination so marked
  never receives audio;
- the engine enforces it on every agent byte path — previews, evidence images and text, files and
  resource reads, thumbs, meshes, slot textures — fail closed (ADR-0024), the refusal naming the
  missing consent; agents can neither read nor change it; MCP↔REST stays 1:1;
- the destination a request comes from is established without trusting the agent's say-so, or —
  if it cannot be — the most restrictive consent among destinations applies, documented;
- Settings' MCP card has a minimal control and the carried-over notice (DEVIATIONS until drawn).

Owning text: [ADR-0032](../../decisions/ADR-0032-agent-destination-consent.md) (the decision);
[ENGINE-API](../../ENGINE-API.md) §8.2 "Byte release" (the wire), §2's `get_settings` row and
byte-route note; [UI-SPEC](../../UI-SPEC.md) §11.5 AGENT DESTINATIONS (the screen);
[MCP-AND-ENGINES](../../MCP-AND-ENGINES.md) and [MCP-ASSET-ANALYSIS](../../MCP-ASSET-ANALYSIS.md)
(what a host sees).

## As built

### Who is asking: not knowable, so the most restrictive answer

What the engine can know about an agent request, without trusting the agent:

| Signal | What it identifies |
|---|---|
| `Authorization: Bearer <engine.json token>` | *an agent* — the one token every agent caller presents: stdio `lodestash-mcp`, the app's `--http` child, a script (`lodestash-api` `auth.rs`) |
| the `--http` server's access token | every host configured with it — one token, shared |
| MCP `initialize` `clientInfo.name` | the host's own say-so |
| `agent_producer_id` | what writes are credited to — set by the person, one per install, not sent by the caller |

None names a destination. So a modality is released only when **every** destination consents
(`egress::agent_may_receive`); with none, nothing is. Telling them apart would need a credential
per destination — recorded under *Not done*.

### The rule (`crates/lodestash-engine/src/egress.rs`)

`agent_may_receive(cfg, media_type)`: the master switch `mcp_bytes_enabled` →
`AgentBytesOff`; no destination → `NoAgentDestination`; a media type no consent covers →
`AgentNoModality`; audio with any destination `remote` → `AgentAudioToRemote`; a destination
without the modality's consent → `AgentNeedsConsent`. `Modality::for_agent`: `image`, `texture`,
`sprite`, `model_3d`, `material`, `font` → visual; `audio` → audio. `Denied::missing_consent`
names each (`mcp_bytes_enabled`, `agent_destination`, `remote_audio`, `modality`,
`visual_bytes`, `audio_bytes`). `agent_may_receive_any` is asked before an asset is looked up;
`agent_release` is what the UI and `server_info` report.

### Config, decided once (`config.rs`, `config_store.rs`)

- `AppConfig.agent_destinations: Option<Vec<AgentDestination>>` — the wire type from
  `lodestash-protocol` (`{id, name, remote, visual_bytes, audio_bytes, carried_over}`, every field
  `serde(default)` = closed). `AppConfig::default()` is `Some([])`.
- `load` settles a parsed file (`settle_agent_destinations`): an absent key with
  `mcp_bytes_enabled: true` → one destination `carried-over`, unnamed, local, visual + audio,
  `carried_over: true`; with `false` → none. Loading never writes; the first save does. A missing
  file is still written at once (ADR-0033's `Loaded::Missing`), now with `agent_destinations: []`.
  Quarantined and blocked configs run on defaults (nothing released).
- `settled_destinations` makes a written list consistent: unique ids (`d1`, `d2`, … for an empty
  or repeated one), names trimmed, `audio_bytes` false on a remote destination, `carried_over`
  kept only where the stored destination had it — a write clears the notice, never raises it.

### Settings over `/v1` (`lodestash-protocol` `dto/settings.rs`)

`AgentSettings` grew `agent_destinations` (always on a read; absent on a write keeps the list) and
the read-only `agent_bytes_released` (`visual`/`audio`, omitted when empty). `get_settings` and
`update_settings` are `Ui` operations, so an agent's bearer is `403 denied` on both — proven, not
assumed. `save_settings` refuses more than 16 destinations or a name over 80 characters
(`invalid_argument`). `server_info.bytes_released` and `bridge_status.bytes_released` mean "some
modality is released". Schema and `generated.ts` regenerated; `dto_wire.rs` lists the two new
optional fields and what their absence means.

### Enforcement (`ops/mod.rs`, `ops/files.rs`, `ops/evidence.rs`, `ops/discovery.rs`)

`Engine::agent_bytes(caller, media_type)` and `agent_bytes_for(caller, id)` replace
`bytes_released_to`. The person is never asked. For an agent, `agent_bytes_for` refuses before the
lookup when nothing at all is released (so an unknown id learns nothing), then reads the asset's
media type (metadata) and asks for its modality. Asked at the head of `preview_answer`,
`resolve_file` (files, `asset://` reads, evidence's model views and text), `thumb_answer` (a
sound's waveform is audio), `mesh_answer`, `slot_texture_answer`; asked **again** by the byte
operations once their file is ready (`asset_file`, `asset_thumb`, `asset_mesh`,
`asset_slot_texture`, `get_asset_preview`) and by `get_asset_evidence` before it returns (a consent
withdrawn meanwhile is `denied`, text and image links withheld). Listings' `file_availability` is
per asset by the same rule. The refusal is `bytes_not_released` (403) with the sentence and
`detail: {missing_consent, media_type}`. `lodestash-mcp` is unchanged: it forwards to these routes,
so tools, attached images and resource reads follow the same answer; no tool was added.

### Web (`McpCard.svelte`, `settings.ts`, `SettingsScreen.svelte`)

AGENT DESTINATIONS above ALLOWED ACTIONS: a note (most restrictive; Remote is a label; a host on
this machine may forward to a cloud model; remote never gets sound), the engine's
`agent_bytes_released` as a line (`releasedLine`), the *Carried over — review* warning with
**Reviewed**, a row per destination (name field, Remote / Pictures / Sound checkboxes — Sound
disabled while Remote — and Remove), **+ Add destination**. Each change sends the whole list
(`destinationEdit` clears `carried_over` and a remote destination's sound). ENGINE BRIDGE's
"Agents may receive asset bytes" stays as the master switch, its line saying so. Recorded in
`docs/design/DEVIATIONS.md` (`settings+mcp`, AGENT DESTINATIONS).

### Tests

- `egress.rs`: a new config releases nothing; per modality, most restrictive across two
  destinations; master off wins; uncovered types never; remote never gets audio (even with stored
  consent); the one switch carries over and is decided once.
- `config_store.rs`: a new config is written with `[]`; a one-switch file carries over, is not
  rewritten by loading, is written by the first save, keeps the flag through an unrelated Settings
  write and loses it only when the person clears it; an old `false` carries over as none; a written
  list is settled; the consent round trip through the DTO's JSON.
- `lodestash-api/tests/consent.rs` (REST, temp catalog): a new install refuses all nine byte paths
  (file, thumb, preview, sized preview, mesh, slot texture; a sound's file, thumb, preview) naming
  `mcp_bytes_enabled`, then `agent_destination` with the switch alone, evidence and detail say
  `denied`, `server_info.bytes_released` false, the person served throughout; a carried-over config
  serves a picture and a sound byte for byte and reports `carried_over` and `["visual","audio"]`,
  then stays reviewed; visual-only refuses every sound path naming `audio_bytes`, and a second
  destination without visual withholds pictures; a remote destination refuses sound naming
  `remote_audio`, and a Settings write storing it remote stores no audio; an agent's bearer is
  `403 denied` on `GET`/`PUT /v1/settings` and nothing changes; out-of-bounds lists are `400`.
- `lodestash-mcp/tests/consent.rs` (the built binary, real `/v1` router, temp catalog, stdio and
  `--http`): `get_asset_preview`, `get_asset_evidence` (images) and `resources/read asset://…`
  follow the consent through all four states — nothing, visual only, remote, local audio — each
  refusal naming its consent; `get_settings`/`update_settings` are not tools and a call to one
  changes nothing.
- `McpCard.test.ts`: the line is the engine's answer, each change sends the whole list, Sound is
  disabled while Remote, the notice and Reviewed, nothing shown before the settings are read.

### Gates (2026-11-23, this worktree, its own `CARGO_TARGET_DIR`)

`cargo test --workspace` 1014 passed, 0 failed (baseline 999); `cargo clippy --workspace --tests
-- -D warnings` clean; `cargo fmt --all --check` clean; `protocol-schema --check` and
`gen-api-types --check` current; `bun run web:check` 0 errors; `bun run web:test` 777 passed;
`node web/e2e/gate.mjs --app` 526 checks, 0 failed (`settings+mcp` 19/19 — the new section has no
contract anchor, DEVIATIONS); `check-docs` 0 dead, `check-board` 0 stale.

## Not done

- ~~**A credential per destination.** With one bearer token for every agent, destinations cannot be
  told apart, so two hosts get the intersection of their consents. Lifting that means a token per
  destination (and the `--http` server presenting the host's) — a design of its own.~~ Built
  2026-12-01 ([R14](2026-12-01-r14-agent-safety.md),
  [ADR-0044](../../decisions/ADR-0044-a-token-per-agent-destination.md)).
- ~~**The designer's drawing** of the section~~ — drawn (`v2/designs-1`) and built to it, the
  master switch moved into it (`v2/conform-2`, plan
  [conform 2](2026-11-23-v2-conform-2.md) §1); the DEVIATIONS row is retired.
- v1 cleared a destination's consents whenever it changed; v2 clears only what a change makes
  impossible (sound, when marked remote). The drawing had followed v1; it was corrected to this
  rule (PROVENANCE, 2026-11-23). Revisit only if the owner wants v1's rule.
