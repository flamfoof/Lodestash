# ADR-0033 — The vocabulary policy is decided once, and `add_tag` is held to it

- **Status:** accepted, implemented on v2 (branch `v2/policy-handoff`, 2026-11-23); its "`add_tag`
  still writes at once and as `ai:legacy-agent`" is **superseded for an agent caller** by
  [ADR-0047](ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md) (2026-12-01): an agent's
  `add_tag` waits for approval and writes as the Agent producer; the person's is unchanged
- **Decided by:** the owner, 2026-11-23, after an independent review (HANDOFF §6)
- **Amends:** [ENGINE-API](../ENGINE-API.md) §2 (`add_tag`, Settings) and §8.5 ("Policy");
  complements [ADR-0031](ADR-0031-bounded-agent-evidence-and-global-vocabulary-revisions.md)
- **Plan:** [policy and handoff](../superpowers/plans/2026-11-23-v2-policy-handoff.md)

## Context

§8.5 shipped `mcp_vocabulary_policy` with `extend_with_approval` as its default — for every config,
including one saved before the setting existed. An upgraded install therefore changed what its
agents could do without anyone choosing it: a `write_tags` with a term that was not a trait, valid
the day before, became `vocabulary_term_unknown`. That contradicts "the engine surface is
versioned; `/v1` only grows". Meanwhile the legacy one-tag `add_tag` wrote `ai:legacy-agent`
at once with no vocabulary check at all, so under the strict policies it was the way around
them.

## Decision

**A config that predates the setting keeps `open`; a new one is `extend_with_approval`.** The
key's absence is the evidence: serde fills an absent `mcp_vocabulary_policy` with `open`
(`legacy_mcp_vocabulary_policy`), while `AppConfig::default()` — a config with no file — is
`extend_with_approval`.

**Decided once.** A store that opens with **no file** writes the new config at once
(`ConfigStore::open`; a read-only store writes nothing), so a fresh install that never saves a
setting is not read as an old config on its next start. Every save writes the field, so an
upgraded config's `open` is written down the first time anything is saved. Neither answer is made
again; the person changes it in Settings (MODEL CONTEXT PROTOCOL → **Agent vocabulary**, UI-SPEC
§11.5), which only `update_settings` (a `Ui` operation) can do — an agent's bearer cannot.

**`add_tag` follows the policy.** Under `open` it writes exactly as before. Under `controlled` and
`extend_with_approval` its one term must be a trait that applies to the asset — checked at the
request (`vocabulary_term_unknown`, 422) and again inside the write's transaction
(`Op::GuardedTagBatch`) — so it is no bypass of `write_tags`. It still writes at once and as
`ai:legacy-agent`; the approval gate stays `write_tags`'s.

## Consequences

- A config that was quarantined as corrupt runs on the new defaults, `extend_with_approval`
  included — the stricter answer, for a file whose history is unknown.
- A config edited by a build that does not know the key (an older v1 build saving over it) loses
  the key and reads as `open` again: what that build would have done.
- Tests of something else that tag through `add_tag` on a fresh engine say `open` explicitly
  (`Fixture::open_vocabulary`), as an upgraded config would.

## Verification

`crates/lodestash-engine/src/config_store.rs` (`a_config_that_predates_the_vocabulary_policy_keeps_the_open_policy`,
`a_new_config_is_written_with_extend_with_approval_and_keeps_it`),
`crates/lodestash-api/tests/analysis.rs` (`add_tag_is_held_to_the_vocabulary_policy`),
`crates/lodestash-api/tests/library.rs` (`the_vocabulary_policy_is_the_persons_setting`),
`web/src/features/settings/McpCard.test.ts`.
