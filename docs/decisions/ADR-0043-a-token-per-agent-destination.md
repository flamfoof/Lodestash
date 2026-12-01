# ADR-0043 — A token per agent destination

- **Status:** accepted 2026-12-01 — the owner asked for the release review's L7 and to take the
  recommended option on any open question while away (KANBAN R14); built the same day
- **Supersedes (in part):** [ADR-0032](ADR-0032-agent-destination-consent.md)'s "which destination
  is asking cannot be established, so the most restrictive consent applies" — now true only of an
  agent that presents no destination token. Its consent model (master switch, per destination,
  per modality, remote is a label, decided once, enforced fail closed, agents can neither read nor
  change it) stands.
- **Relates to:** [ADR-0022](ADR-0022-mcp-is-a-standalone-thin-client.md) (the MCP server is a
  thin client of the app), [ADR-0024](ADR-0024-the-boundary-fails-closed.md) (fail closed),
  [ADR-0039](ADR-0039-release-1-0-scope.md) (Windows-only credential store for 1.0)
- **Plan:** [R14](../superpowers/plans/2026-12-01-r14-agent-safety.md). **Contract:**
  [ENGINE-API](../ENGINE-API.md) §1 item 4, §2 (the three operations), §8.2 "Byte release";
  [MCP-AND-ENGINES](../MCP-AND-ENGINES.md) §2; [UI-SPEC](../UI-SPEC.md) §11.5.

## Context

ADR-0032 let the person name agent destinations — the hosts they connect — each with its own byte
consent. But every agent presented the same credentials: the `engine.json` bearer token to the
app, and the one `--http` access token to the MCP server. The engine could not tell destinations
apart, so it applied the intersection of their consents to every request: two hosts got the
narrower of the two, a remote-labelled host withheld audio from a local one, and a host's access
could not be taken away without cutting off every other host using the shared token.

## Decision

**A destination may hold an access token of its own**, which the person makes, shows, replaces
and takes away in Settings → MCP (`regenerate_destination_token`, `reveal_destination_token`,
`revoke_destination_token` — `Ui` operations, refused to an agent at the adapter and again in
the engine). It is `lode-dst-` and 64 hex digits from the OS RNG, as the server's token is.

**The app identifies the destination; nothing else does.** A request that carries, beside a valid
bearer token, `X-Lodestash-Destination-Token` naming a destination's current token is that
destination (`Caller::Destination`), compared in constant time against every destination's token.
The token is forwarded, never a destination id, so a process that holds the `engine.json` token
cannot claim a destination without that destination's secret. A value that is not a current token
— replaced, revoked, its destination removed — is `401 unauthorized`, **never** read as an agent
with no token: a revoked host must not fall back to the shared consent.

**Its consent is its own.** An identified destination's byte consent alone decides what it
receives, its own `remote` label included — a local host may receive audio while another
destination is marked remote. Every other agent (the `engine.json` token alone, the server's shared
token, a script) is answered exactly as ADR-0032 says: the most restrictive consent among all the
destinations. Tool switches (ALLOWED ACTIONS) and approval gates are unchanged and apply to every
agent alike.

**How a host presents it.** Over HTTP the host uses its destination's token as its bearer token:
`lodestash-mcp --http` admits it beside its own (both compared in full on every request) and
forwards it to the app. The app hands the current tokens to the child it runs
(`LODESTASH_MCP_DESTINATION_TOKENS`, the child's environment only) and restarts it when one is
made, replaced or taken away. Over stdio the host sets `LODESTASH_DESTINATION_TOKEN` in its server
entry. `lodestash-mcp` never passes either variable to an app it launches.

**Backward compatible.** A destination without a token, and every host configured before this,
works as before with the server's token and gets the intersection. Nothing is cut off by the
upgrade.

**Where it rests.** As the server's token: on the person's own profile, Windows Credential
Manager, one generic credential per destination, target `mcp_destination_token.<id>.Lodestash`
(`keyring`'s `<user>.<service>`); on any other profile, memory for the run — the OS store is never
read or written. Never in `config.json`, the Settings answer, the server status, or a log line
(`lodestash_log::redact` recognises the `lode-dst-` and `lode-mcp-` prefixes named or not). The
config keeps only a flag per destination, `own_token`, which the token operations alone raise or
clear (a Settings write keeps the stored value): a stored token is loaded only for a destination
flagged as having one, and an unflagged destination's leftover entry is cleared the first time it
is seen — an id used again after its destination was removed never inherits the old token, even if
clearing it then had failed.

**Removed with its destination.** A destination taken out of the list, or its token revoked, has
its token forgotten and its credential deleted at once (the config observer), and the server
restarts without it. A destination id is held to 1–32 of `A–Z a–z 0–9 - _` (`DestinationId`;
anything else written is given a fresh `dN`), so every such credential's target starts with
`mcp_destination_token.` and ends with `.Lodestash`.

**The uninstaller enumerates them.** NSIS cannot name the ids, so the hook's *Delete the
application data* step calls `CredEnumerateW` with the filter `mcp_destination_token.*` (its one
trailing wildcard) and deletes each generic credential whose target also ends with `.Lodestash`
(`crates/lodestash-desktop/nsis/hooks.nsh`). `scripts/nsis-hooks.test.mjs` builds that macro with
the release's NSIS and runs it against credentials of its own.

## Consequences

- Two hosts can have different consents, and one can be cut off without touching the other —
  provided each was given its own token. A host still configured with the server's token gets the
  intersection, and keeps working after its destination's own token is revoked; to cut such a host
  off, regenerate the server's token too. The card says which hosts use which.
- Making, replacing or revoking a destination's token restarts the `--http` server (about a
  second during which every host is refused), as regenerating the server's token already did.
- The `engine.json` token still opens the app to anything running as this user; that standing
  (ENGINE-API §1) is unchanged. A destination's token narrows what a request receives; it is not a
  boundary against local malware, which can read Credential Manager entries of the same user.
- `get_server_info` names the destination a caller was identified as (`agent_destination`), and
  its `bytes_released` is answered for that destination: `/v1` grows only.
- Settings' `AgentDestination` gains the engine-kept `own_token`; three `Ui` routes are added. No
  agent tool changes: MCP ↔ REST stays 1:1.
- Linux and macOS (not in 1.0) hold the tokens in memory, as the server's token, until a
  credential store is wired there (ADR-0039).
- Not done: a destination's own allow-list (tool switches stay global), and binding the shared
  server token to the tokenless destinations only.

## Verification

`crates/lodestash-engine/src/egress.rs` (`an_identified_destination_gets_its_own_consent`),
`crates/lodestash-engine/src/mcp_server/destinations.rs` (bound to its destination, cleared with it,
a stale entry never loaded, constant-time comparison, the OS entry's target name — under a test
service of its own, removed), `crates/lodestash-engine/src/mcp_server/tests.rs`
(`a_destinations_token_restarts_the_server_and_reaches_only_its_environment`),
`crates/lodestash-engine/src/config_store.rs` (a write cannot raise or clear `own_token`; an id a
credential could not be named by is a new destination), `crates/lodestash-api/tests/destination_tokens.rs`
(per-destination consent over REST, revoked and replaced tokens `401`, removal clears the store,
agents refused the operations), `crates/lodestash-api/tests/no_secret_in_logs.rs` (no destination
token in a log line or the log file), `crates/lodestash-mcp/tests/destinations.rs` (the built binary,
`--http` and stdio), `crates/lodestash-mcp/src/http.rs` unit tests, `scripts/nsis-hooks.test.mjs`.
