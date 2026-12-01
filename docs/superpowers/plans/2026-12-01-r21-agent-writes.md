# R21 — agent writes behave as the user guide and CHANGELOG say

> 2026-12-01 · board card **R21** (Release lane), from `main` at `20a42515`. The brief is the
> [pre-release review](../../reviews/2026-12-01-pre-release-review.md)'s S2 and S3. The owner was
> away and said to take the recommended option; each choice is under *Choices*, and the decision
> is [ADR-0047](../../decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md).

## Found

- **S2.** `add_tag` was `Agent, Write` (`crates/lodestash-protocol/src/ops.rs`). An agent's call
  wrote at once through `legacy_add_tag`, as `ai:legacy-agent`, with no producer, and under the
  `open` policy an upgraded v1 config loads with, any in-schema term. CHANGELOG ("tag writes wait
  for your approval") and USER-GUIDE §Agents ("until it is set, an agent cannot write or review
  tags") said otherwise; MCP-AND-ENGINES §2 already marked the tool *mutating — confirm*, and
  ENGINE-API §4 has mutating ops confirmed server-side.
- **S3.** An agent's `identify_asset` builds `AppraisePlan::kick` with the agent's origin, and a
  kick's tag stage (`appraise/tag.rs` `tag_stage`) took the cloud tagger whenever one was
  configured. Only the idle lane opted out (`writer/identify.rs`, `Stage::Tags`). USER-GUIDE §AI
  said nothing is sent unless the person clicks; AI-PIPELINE's plan table agreed with the code.
- **How the catalog tells the callers apart:** `Caller::Ui` is the person (the UI session's
  cookie); `Caller::Agent` and `Caller::Destination` are bearer callers (`ops::is_person`,
  `origin_of`). The gate already parks an agent's job and runs the person's at once
  (`Engine::gate`). The UI's own tag edits are `tag_assets` / `untag_assets`, not `add_tag`.

## Built

- **`add_tag` is `Gated`.** `legacy_add_tag` sends a bearer caller to `agent_add_tag`, which reads
  the configured producer (`producer_not_configured` otherwise) and the asset's
  `annotation_revision`, builds the one-asset, one-tag `TagBatchRequest` (`append`, a fresh UUID)
  and hands it to `park_tag_batch` — `request_tag_batch`'s body, now taking the job kind. So the
  agent's `add_tag` is refused or admitted exactly as a `write_tags`, parks as `Parked::TagBatch`
  under kind `add_tag` (its label `Add tag ns:value to asset N as ai:<producer>`), is previewed by
  `approval_preview` unchanged, and runs through `run_tag_batch`, whose allow-list re-check now
  reads the job's kind (`add_tag` switched off while it waited fails it `tool_disabled`). The
  person's call is the old path, untouched. The tool description says it parks.
- **Agent kicks never bill.** `AppraisePlan::may_use_cloud` (origin `User`) is passed to
  `tag_stage`; any other plan returns before building a tagger while `cloud_configured`, leaving
  the queue as the idle lane does. With cloud tagging off, an agent's kick tags locally as before.
  The `identify_asset` description says so.
- **Web.** `approvalTitle("add_tag")` is *An agent is asking to add a tag*; its note is
  `write_tags`'; `jobTone` counts `add_tag` as AI work. Schema and `generated.ts` regenerated.
- **Docs.** ENGINE-API §2 (`add_tag`, `identify_asset`), §8.3 (producer re-check), §8.5;
  MCP-AND-ENGINES §2; MCP-ASSET-ANALYSIS (banner, step 5); AI-PIPELINE (plan table, §1's kick
  list, §5.1 "Nor does an agent"); UI-SPEC §11.6b; USER-GUIDE §AI and §Approvals; CHANGELOG;
  ADR-0033's status (superseded in part); ADR-0047.

## Choices (the owner away: the recommended option each time)

1. **Gate it, rather than correct the docs.** The safer reading, and the one MCP-AND-ENGINES and
   ENGINE-API §4 already gave. Taken on `/v1` though an agent's answer changes (`200 {changed}` →
   `202` job): the old answer was the defect (ADR-0047, *Consequences*).
2. **The person's `add_tag` is unchanged** — at once, `ai:legacy-agent`, held to the policy.
3. **The revision is pinned at the request**, so the person approves against what they are shown;
   an asset that changed is `stale` and refused at approval, as a `write_tags` is.
4. **Job kind `add_tag`**, not `write_tags`: the tray, the prompt and the allow-list name what the
   agent called.
5. **An agent's identify skips the generic tag stage while cloud tagging is on** rather than
   tagging with the file-name tagger in the endpoint's place (KANBAN R18's rule), and rather than
   gating a billed run behind an approval (the guide promises nothing is sent without a click).

## Tests

- **Engine:** `ops/tests_agent_writes.rs`
  `an_agents_identify_never_calls_the_cloud_and_the_persons_still_does` — a counting loopback
  endpoint; `Caller::Agent` and `Caller::Destination` make 0 requests and write no tag;
  `Caller::Ui` makes one an asset and writes the endpoint's tags. Confirmed to fail (2 requests)
  with `may_use_cloud` forced true. `appraise/tests_cloud.rs` `only_the_persons_pass_calls_the_endpoint`.
- **API** (`lodestash-api/tests/analysis.rs`, the real router):
  `an_agents_add_tag_waits_for_approval_and_writes_as_its_producer` (no producer → `409`, nothing
  parked; `202` job `add_tag` `awaiting_approval`, nothing written, revision unchanged; preview —
  one `add`, `ai:codex@test`, `append`, not stale; denied → `cancelled`, nothing; approved → that
  tag as `ai:codex@test`, no `ai:legacy-agent`, status unchanged; changed meanwhile → `stale`,
  refused at approval; switched off meanwhile → `tool_disabled`, nothing; switched off → `403`),
  `add_tag_is_held_to_the_vocabulary_policy` (422 and no job under the strict policies; a trait
  parks, approved as the producer's), `the_persons_add_tag_is_immediate`. `events.rs`,
  `library.rs` and `typed.rs` tagged through the agent's `add_tag` as set-up; they use `stage_asset`
  or `Fixture::agent_add_tag` (park, approve, settle) now.
- **MCP** (`lodestash-mcp/tests/e2e.rs`, the real binary over stdio):
  `add_tag_parks_for_approval_and_a_separate_get_asset_sees_it_once_approved` — the same
  `producer_not_configured` envelope over MCP and REST (409); the same kind, state and label for
  a parked job on both planes; the same job read back on both; seen by `get_asset` only once
  approved, as `ai:codex@test`.
- **Protocol:** `add_tag` among the `Gated` operations. **Web:** `ApprovalDialog.test.ts`.
- **App gate:** the behaviour *agents: an add_tag through the real lodestash-mcp waits for
  approval…* — over the app's own `lodestash-mcp --http`: parked, nothing written; the prompt opens
  by itself titled *An agent is asking to add a tag* with `+ subject:gate-parked`; Deny there →
  cancelled, nothing; asked again and approved → held by `ai:codex@gate` alone.

## Not done

- The design prototype's sample ALLOWED ACTIONS row still describes the old `add_tag` (*changes
  the library*), and so does the gallery's specimen copied from it; the live card reads the
  catalog, so it says *waits for your approval*. Redrawing the sample is a prototype change.
- An agent's retried `add_tag` parks a second job (a fresh request id each time); approving both
  writes the tag once.
- No prompt state is drawn for `add_tag`; it reuses `write_tags`' wells (vitest and the app gate
  hold the wording).

## Found while checking (not fixed: outside the card)

- `typed.rs`' `the_library_reads_carry_the_tag_facet_tag_times_and_the_editor_version` set up a
  `subject:needle` tag through an agent's `add_tag` whose answer it never checked. Since ADR-0033
  (a new config is `extend_with_approval`) that write had been refused unseen. The test now opens
  the vocabulary and checks the write; its assertions held unchanged.

## Gates

On the tree with `main` at `9dce6283` (R20, the R22 card) merged in. Rust 1.96.0,
`CARGO_TARGET_DIR` the task's own: `cargo fmt --all --check` clean; `cargo clippy --workspace
--all-targets --all-features` with `RUSTFLAGS=-D warnings` clean (0 warnings); `cargo test
--workspace` 1213 passed, 0 failed, 26 ignored (76 result lines). `bun run web:check` 496 files,
0 errors, 0 warnings, check-styles 0, check-imports 0, generated.ts current. Vitest 81 files, 909
tests passed. `node web/e2e/gate.mjs --app` 1428 checks, 0 failed (the first run after the merge
failed one unrelated check once — *Stone Cliffs' preview pane*, its waveform read answered `429
busy` while two heavy reads ran — and passed on the rerun; before the merge, 1428 of 1428).
`node scripts/check-docs.mjs` 162 docs, 0 dead references (164 warnings, as before);
`node scripts/check-board.mjs` 767 citations, 0 stale. No conflict markers.
