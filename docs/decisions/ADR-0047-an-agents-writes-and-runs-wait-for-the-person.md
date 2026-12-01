# ADR-0047 — An agent's writes wait for the person, and its runs never bill

- **Status:** accepted 2026-12-01 — the owner was away and asked for the recommended option on
  KANBAN R21 (pre-release review S2 and S3); built the same day
- **Supersedes (in part):** [ADR-0033](ADR-0033-the-vocabulary-policy-is-decided-once.md)'s "`add_tag`
  still writes at once and as `ai:legacy-agent`; the approval gate stays `write_tags`'s" — for an
  agent caller. ADR-0033's policy rules (decided once; `add_tag` held to the policy) stand, and so
  does the person's own `add_tag`.
- **Relates to:** [ADR-0017](ADR-0017-producer-scoped-atomic-tag-batches.md) (producer-scoped
  batches), [ADR-0020](ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md) (egress
  consent — unchanged), [ADR-0031](ADR-0031-bounded-agent-evidence-and-global-vocabulary-revisions.md)
  (revisions), [ADR-0044](ADR-0044-a-token-per-agent-destination.md) (destinations)
- **Plan:** [R21](../superpowers/plans/2026-12-01-r21-agent-writes.md). **Contract:**
  [ENGINE-API](../ENGINE-API.md) §2 (`add_tag`, `identify_asset`), §8.3, §8.5;
  [AI-PIPELINE](../AI-PIPELINE.md) §5.1; [MCP-AND-ENGINES](../MCP-AND-ENGINES.md) §2.

## Context

The release documents promise two things the code did not do
([pre-release review](../reviews/2026-12-01-pre-release-review.md) S2, S3):

- CHANGELOG: "tag writes wait for your approval"; USER-GUIDE: until the Agent producer is set "an
  agent cannot write or review tags". But `add_tag` was an `Agent, Write` operation: it wrote at
  once, as `ai:legacy-agent`, with no producer — and on an upgraded v1 config (the `open` policy,
  ADR-0033), any in-schema term on any asset. The Codex pilot runs on exactly that profile.
- USER-GUIDE: "While cloud tagging is on … nothing is sent unless you click a ✦ or **Identify**".
  But an agent's `identify_asset` built the same kick as the person's, and a kick's tag stage used
  the cloud tagger whenever one was configured — billing the person's key and sending their
  pictures on the agent's schedule, with no cost confirmation. Only the idle lane opted out.

The design docs had a reading for each. MCP-AND-ENGINES §2 already marked `add_tag` *mutating —
confirm*, and ENGINE-API §4 says mutating ops are confirmed server-side. AI-PIPELINE's plan table
said an agent's kick runs every stage, which the code honoured and the guide contradicted.

## Decision

**An agent's `add_tag` is a one-tag `write_tags`.** The operation is `Gated`. Called by an agent
(any bearer caller, a destination's token included), it becomes a `write_tags` request for one asset
and one tag — `append`, the configured producer (`producer_not_configured` while none is set,
nothing parked), a fresh request id, the asset's `annotation_revision` read at the request — and
goes through everything a `write_tags` goes through: the vocabulary policy at the request and in
the write's transaction, the gate (a job of kind `add_tag`, `202`), the approval prompt's
`approval_preview`, the allow-list and the producer checked again at approval, the receipt. Written
as `ai:<producer>`, never `ai:legacy-agent`. The input and the route do not change. Called by the
person (the UI session), it writes at once as before.

*Why the revision is pinned:* the person approves the tag against the asset they are shown. An asset
whose annotations or file changed since the agent asked is `stale` in the prompt and refused at
approval (`revision_conflict`), as a `write_tags` is. The cost: a background tag write between the
request and the approval refuses it, and the agent asks again.

**An agent's `identify_asset` never calls the cloud tagger.** Only the person's kick may
(`AppraisePlan::may_use_cloud`: origin `User`). With cloud tagging configured, a kick by anyone else
leaves the generic tag stage — and the assets queued for it — to the person's own run, exactly as
the idle lane does; with it off, it tags locally as before. Every other stage runs. Not the
file-name tagger in the endpoint's place: it would finish, with a name's words, assets the person
means a vision model to see (KANBAN R18). Cloud runs stay the person's act from the Identify
screen, behind `cloud_run_estimate`'s confirmation. Gating an agent's cloud run behind an approval
with a request count was the alternative; it was not taken, because the guide already promises
"nothing is sent unless you click", and an approval prompt that bills is a second way to spend
money with a weaker confirmation than the Identify screen's.

## Consequences

- **An agent-visible change on `/v1`.** An agent's `add_tag` answered `200 {changed}`; it now
  answers `202` with a job `awaiting_approval`. ENGINE-API §4 gives breaking changes a new version;
  this one is taken on `/v1` because the old answer was the defect — a write the documents said the
  person approves — and an agent that polls `get_job_status` (as for every other write) needs
  nothing new. The tool's description says it parks.
- An upgraded v1 profile's agent cannot `add_tag` until the person sets the Agent producer: the
  same rule `write_tags` had.
- With cloud tagging on, an agent's identify leaves its assets' tags queued; the MCP-ASSET-ANALYSIS
  pilot's identification results are the local taggers' (or none) until the person runs Identify.
- The person's `add_tag` keeps writing as `ai:legacy-agent`. The UI does not call it (it uses
  `tag_assets`); it is reachable only from the UI session directly.
- Retrying an agent's `add_tag` parks a second job — the generated request id is new each time —
  and approving both writes the tag once (the second is a no-op).

## Verification

`crates/lodestash-api/tests/analysis.rs`
(`an_agents_add_tag_waits_for_approval_and_writes_as_its_producer`,
`add_tag_is_held_to_the_vocabulary_policy`, `the_persons_add_tag_is_immediate`),
`crates/lodestash-mcp/tests/e2e.rs`
(`add_tag_parks_for_approval_and_a_separate_get_asset_sees_it_once_approved` — MCP and REST give
the same refusal and the same job), `crates/lodestash-engine/src/ops/tests_agent_writes.rs`
(`an_agents_identify_never_calls_the_cloud_and_the_persons_still_does`, a counting loopback
endpoint), `crates/lodestash-engine/src/appraise/tests_cloud.rs`
(`only_the_persons_pass_calls_the_endpoint`), `crates/lodestash-protocol/tests/catalog.rs`
(`effects_name_the_approval_gate_and_the_jobs`), `web/src/features/jobs/ApprovalDialog.test.ts`,
and the app gate's MCP behaviour (`web/e2e/gate.mjs --app`).
