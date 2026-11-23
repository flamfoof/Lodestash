# ADR-0032 — Agent destination and modality consent (deferred on v2)

- **Status:** proposed — **deferred** on v2 (2026-11-23); not implemented
- **Origin:** brought over from the v1 branch `mcp-asset-analysis`, where it was numbered
  **ADR-0022** and accepted (2026-09-16, commit `67b8519`). That number is v2's
  [ADR-0022](ADR-0022-mcp-is-a-standalone-thin-client.md); the v1 file is unchanged on its branch.
- **Would supersede:** the agent-switch-only permission in
  [ADR-0020](ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md) (its cloud-tagger
  policy unchanged).
- **Contract:** [ENGINE-API §8.2](../ENGINE-API.md#82-evidence-and-file-access) ("Byte release
  requires configured destination/per-modality consent").
- **Plan:** [MCP analysis port](../superpowers/plans/2026-11-23-v2-mcp-analysis-port.md), verdict
  on `67b8519`.

## The decision as v1 took it

Keep the agent byte switch as a master deny, and require a named, app-configured destination
(`host` label; `local` or `remote`) with explicit per-modality consent (`visual_bytes`,
`audio_bytes` — remote audio never) before an agent receives any bytes: MCP images, resource
reads, REST previews and files, checked before source work and again before delivery. Old
switch-only configurations become metadata-only. Settings clears modality consent when the
destination changes. One active profile serves the shared MCP/REST surface; separate concurrent
host permissions would need separate credentials later.

## Why it is not built on v2 yet

It needs a Settings surface — the destination label, local/remote, two consents — and v2's UI is
measured against the design prototype first
([ADR-0023](ADR-0023-one-visual-authority-and-a-contract-gate.md)); the MCP card (UI-SPEC §11.5)
does not draw it. It also flips a default (switch-only configs lose bytes), which is the owner's
call. Until then v2 keeps ADR-0020's one switch, `mcp_bytes_enabled`, applied alike to evidence,
previews, files and resource reads; `get_asset_evidence` answers `denied` before reading anything
without it.

## To decide

Whether to adopt it as v1 did (and with which defaults for an existing `mcp_bytes_enabled: true`
profile), and the MCP card's design for it.

**Card design and defaults drawn, 2026-11-23** (owner-approved defaults, relayed for the drawing;
the decision to build stays open). The MCP card's FILE BYTES TO AGENTS section in the prototype
([UI-SPEC §11.5](../UI-SPEC.md), plan
[designs 1](../superpowers/plans/2026-11-23-v2-designs-1.md) §3): a **new install has everything
off**; an existing `mcp_bytes_enabled: true` **carries over** as images and audio on for an
**unnamed** destination, under a *carried over — review* notice; **remote is a label the person
sets, not a security boundary**, and remote-audio-never applies only once they mark a destination
remote; naming or re-marking the destination clears both consents, as above.
