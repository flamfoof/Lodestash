# ADR-0032 — Agent destination and modality consent

- **Status:** accepted, implemented on v2 (branch `v2/byte-consent`, 2026-11-23); was proposed and
  deferred earlier the same day
- **Decided by:** the owner, 2026-11-23, after an independent review (the decisions below)
- **Origin:** brought over from the v1 branch `mcp-asset-analysis`, where it was numbered
  **ADR-0022** and accepted (2026-09-16, commit `67b8519`). That number is v2's
  [ADR-0022](ADR-0022-mcp-is-a-standalone-thin-client.md); the v1 file is unchanged on its branch.
- **Supersedes:** the agent-switch-only permission in
  [ADR-0020](ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md) (its cloud-tagger
  policy unchanged). Follows [ADR-0033](ADR-0033-the-vocabulary-policy-is-decided-once.md)'s
  decide-once rule; enforced fail-closed per [ADR-0024](ADR-0024-the-boundary-fails-closed.md).
- **Contract:** [ENGINE-API §8.2](../ENGINE-API.md#82-evidence-and-file-access) ("Byte release").
- **Plan:** [byte consent](../superpowers/plans/2026-11-23-v2-byte-consent.md).
- **Superseded in part by** [ADR-0044](ADR-0044-a-token-per-agent-destination.md) (2026-12-01): a
  destination may hold its own access token, and an agent presenting it gets that destination's
  consent alone. "Which destination is asking cannot be established" below now holds only for an
  agent with no such token, which is still answered most restrictively.

## Context

v2 shipped ADR-0020's one switch, `mcp_bytes_enabled`: on, every agent received every byte path
(previews, evidence images, files, resource reads) for every kind of asset. Nothing said which
host the bytes went to or whether sound was meant to go at all. v1 had accepted a per-destination,
per-modality consent; it was held back on v2 for want of a Settings surface and the owner's call
on what an upgraded config keeps.

## Decision

**Consent is per modality and per destination.** The person names agent destinations — the hosts
they connect — each with **visual** consent (pictures: images, textures, sprites, fonts, and the
pixels drawn from models and materials) and **audio** consent (sound, and pixels drawn from it —
a waveform). `mcp_bytes_enabled` stays as the **master switch**: off, nothing is released whatever
the destinations say; on, it alone releases nothing. A media type no consent covers is never
released.

**Which destination is asking cannot be established, so the most restrictive consent applies.**
Every agent caller — `lodestash-mcp` over stdio or `--http`, a script — presents the one bearer
token from `engine.json`; the HTTP server's own access token is shared by every host configured
with it; and a host's name in the MCP `initialize` handshake is its own say-so. None of these
identifies a destination without trusting the agent. A modality is therefore released only when
**every** destination consents to it; with no destination, nothing is. Telling destinations apart
would need a credential per destination (a token each host is configured with) — not built.

**"Remote" is a label the person sets, not a security boundary.** Lodestash cannot see where a
host sends what it receives: a host on this machine may forward bytes to a cloud model. Marking a
destination remote is the person saying it does; only then does v1's **remote audio never** apply
— audio is withheld from every agent while any destination is marked remote, and a remote
destination's audio consent is stored as no.

**Defaults, decided once.** A new install has the master switch off and no destinations:
nothing is released. A config saved before destinations existed is settled when it is loaded:
with `mcp_bytes_enabled: true` it carries over as **one unnamed local destination with visual and
audio consent, flagged `carried_over`** — what the one switch released before — and the UI shows a
"carried over — review" notice until the person answers it (keeps it as it is, changes it or
removes it); with the switch off it carries over as none. The key's absence is the evidence, as
for ADR-0033's policy; loading never writes, the first save writes the answer down, and a write
can clear `carried_over` but never raise it.

**Enforced by the engine on every agent byte path, fail closed.** `get_asset_preview`,
`get_asset_evidence` (its images and its text), `asset_file` (and MCP's `asset://{id}/file`
resource read, which is that route), `asset_thumb`, `asset_mesh` and `asset_slot_texture` ask
before any source work — with nothing released at all, before the asset is even looked up — and
the byte routes ask again once their file is ready, so a revocation during a render or an archive
pull is answered before any byte goes. A refusal is `403 bytes_not_released`, its message naming
the missing consent and `detail.missing_consent` one of `mcp_bytes_enabled`, `agent_destination`,
`visual_bytes`, `audio_bytes`, `remote_audio`, `modality`. The person (the UI's session) is never
asked.

**Agents can neither read nor change it.** The destinations live in Settings (`get_settings`,
`update_settings`), which are `Ui` operations: a bearer caller is `403 denied`, and no MCP tool
carries them. MCP↔REST stays 1:1 for the agent tools — no tool was added or removed.

**Card drawn, 2026-11-23** — the MCP card's FILE BYTES TO AGENTS section in the prototype
([UI-SPEC §11.5](../UI-SPEC.md), plan [designs 1](../superpowers/plans/2026-11-23-v2-designs-1.md)
§3), drawn in parallel with the build from the same owner-approved defaults (a new install has
everything off; an existing `mcp_bytes_enabled: true` carries over as images and audio for an
unnamed destination under a *carried over — review* notice; remote is a label, not a security
boundary). Where the drawing followed v1 instead of this decision — naming or re-marking the
destination cleared both consents — this decision governs: the prototype was corrected (marked
remote, only audio goes; [PROVENANCE](../design/PROVENANCE.md)), and the app's card is built to the
corrected drawing (plan [conform 2](../superpowers/plans/2026-11-23-v2-conform-2.md) §1). The
master switch moved there from ENGINE BRIDGE.

## How this differs from v1's

v1 kept **one active profile** (a single destination) and turned **switch-only configs
metadata-only** on upgrade. v2 keeps a list of destinations applied most-restrictively (one
destination is the common case, and behaves as v1's profile), and carries an old `true` over with
a review notice rather than silently withdrawing what an upgraded agent could do — the owner's
call, in the spirit of "`/v1` only grows". v1 also cleared a destination's consents whenever the
destination changed; v2 clears only what a change makes impossible (audio, when marked remote).

## Consequences

- An install with two hosts gets the intersection of their consents for both, until per-
  destination credentials exist. *(They do since 2026-12-01, ADR-0044: a host given its
  destination's own token gets that destination's consent alone.)*
- `server_info.bytes_released` and the bridge status's `bytes_released` now mean "some modality is
  released"; Settings adds `agent_destinations` and the read-only `agent_bytes_released`
  (`/v1` grows only).
- A config edited by an older build that does not know the key loses it, and is settled again from
  `mcp_bytes_enabled` on the next load — carried over, flagged again.
- The MCP card's FILE BYTES TO AGENTS is drawn in the prototype and measured by the contract gate
  (since 2026-11-23); what the app adds to the one-destination drawing (several destinations) is a
  `docs/design/DEVIATIONS.md` row.

## Verification

`crates/lodestash-engine/src/egress.rs` (the rule: new config, per modality, most restrictive,
remote audio, carry-over), `crates/lodestash-engine/src/config_store.rs` (decided once on disk,
the notice cleared only by a write, a written list settled), `crates/lodestash-api/tests/consent.rs`
(every byte route over REST: new install, carried over, per modality, remote, agents refused
Settings), `crates/lodestash-mcp/tests/consent.rs` (the real binary, stdio and `--http`: previews,
evidence images and resource reads follow the consent; no tool reads or changes it),
`web/src/features/settings/McpCard.test.ts`.
