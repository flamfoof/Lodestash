# R9 — agent approvals as the spec describes them

> 2026-12-01 · board card **R9** (Release lane), from `main` at `0b844d1b` (R5 merged), with `main`
> at `02a4018d` (R8) merged in before the gates. R6 found the approval surface smaller than
> UI-SPEC §11.6b
> says, and `agent_producer_id` settable only by editing `config.json`. Drawn and built together,
> as in [designs 14](2026-11-30-v2-designs-14.md). The owner was away and said to take the
> recommended option: each choice is under *Choices*.

## Found

- v2 had no approval modal. A waiting job was a jobs-dock line (*waiting for your approval*, with
  Stop) and a row in Settings → AGENT REQUESTS (label, *asked by agent*, Deny, Approve). The engine
  did compute a tag diff when `write_tags` parked (`Job::detail`: the producer's tags then and the
  proposal), but nothing drew it, and it was frozen at request time.
- `agent_producer_id` was in `AppConfig` and read by `write_tags`, `review_tags` and
  `propose_vocabulary_changes`, but not in the Settings DTO. Nothing stopped a hand-edited id from
  being one of the app's own taggers' producers (`siglip-zeroshot`, …), under which a
  `replace_producer` write would replace that tagger's tags. A request parked under one producer
  was written under it even if the person renamed the producer before approving.

## Built — the engine

- **`approval_preview`** (`Ui`, `Read`; `GET /v1/jobs/{job_id}/preview` → `ApprovalPreview`;
  `crates/lodestash-engine/src/ops/approval.rs`). The parked request is **cloned out of the gate
  under its lock and the lock released**; the rest is reads through `with_reader`. No writer
  command, no `Job` state change, no gate change — so it cannot apply, claim or decide anything.
  Per asset: the tags of the one source the request writes as (`write_tags`) or names
  (`review_tags`), each `add` / `remove` / `keep` against what is stored **now** (normalised as the
  writer normalises, so two spellings of one label are one; `replace_producer` removes what it does
  not repeat); the caption, only when it would change; `other_tags` left alone; `stale` when the
  annotation revision moved since the agent read it (approval would be refused). A proposal's
  changes (a category's parent named by taxonomy and path); an export's folder or an import's
  project and folder. At most 100 assets listed, `assets_total` counting all. Not waiting → `409`,
  unknown → `404 job_not_found`.
- **`agent_producer_id` in Settings** (`AgentSettings`): read as stored (`null` when none); a write
  that leaves it out keeps it, `""` clears it, anything else is trimmed and held to core's
  `agent_producer_problem` — 1–64 of `A–Z a–z 0–9 . _ @ : + -` and none of the names the app's
  taggers write as (`RESERVED_PRODUCERS`, `RESERVED_PRODUCER_PREFIXES`; ADR-0017's list) — else
  `400 invalid_argument`. `configured_producer` (shared by the three agent writes) treats a stored
  id the rule refuses as none: `producer_not_configured`. `run_tag_batch` checks the producer again
  at approval: renamed or cleared, the job fails `producer_mismatch` / `producer_not_configured`
  and writes nothing.

## Drawn, then built — the web

- **Drawn** (PROVENANCE row 2026-12-01; screenshots in `docs/design/screenshots/2026-12-01/`):
  the prompt (`Agent approval`, state `approval`, stepped in by the window event
  `ls-agent-request`), the jobs dock's waiting row with Review… (`jobs+waiting`), Review… in AGENT
  REQUESTS (`settings+requests` gains `requests.review`), and **Agent producer** in the MCP card's
  AGENT VOCABULARY (`settings+mcp+review`, `+remote`, `+nobytes` gain `settings.mcp.producer*`).
- **Built**: `ApprovalDialog` (features/jobs) on `Dialog` (new `scrimCloses={false}`,
  `tone="warning"`), `DiffWell` (ui) and `TagKey`'s new `add` / `remove` / `keep` tones;
  `ApprovalFlow` (app), mounted beside the screens in `App.svelte`, with the `approvals` store the
  dock's and AGENT REQUESTS' Review… open it through. The preview is a resource re-read on `catalog`
  and `jobs`. `FocusGuard.arm()` — the prompt arms the one-second guard when it opens, as well as
  on window focus and visibility. McpCard's producer well validates as the engine does
  (`producerProblem`) and saves through `update_settings`.

## Choices (the owner away: the recommended option each time)

1. **The prompt opens by itself**, oldest first, one at a time — §11.6b's "the window repaints
   itself when a request arrives". Shown and put-off requests are remembered for the window's life,
   so a request opens it by itself once; a newer arrival opens it again.
2. **Later, and Escape, close it unanswered; the scrim does not.** §11.6b's "no click-to-dismiss"
   is kept for the pointer — a click that misses the panel is not an answer — but a prompt that
   opens on its own needs a way to finish what the person was doing without being forced to decide.
   The request stays waiting (dock, AGENT REQUESTS). Focus starts on Later, so a key pressed as it
   opens decides nothing.
3. **Arm the guard on open**, not only on window focus: the self-opening prompt is the same
   clickjack the guard exists for. Approve also waits for the preview — nothing approved unseen.
4. **The diff is computed when shown, not when parked** (`approval_preview`, not `Job::detail`):
   the person approves against what is stored now; a tag added since reads *kept*, and a moved
   revision is said. `Job::detail` stays for `list_jobs` (unchanged wire).
5. **Review… replaces Stop on a waiting dock row**: stopping a request is denying it, and Deny is
   in the prompt beside what it denies.
6. **The producer lives in AGENT VOCABULARY**, above the policy: both decide what an agent's tags
   are; it is drawn whether or not the HTTP server is on, as the policy is (stdio agents write tags
   too). Reserved names are refused rather than silently renamed; case-insensitively, since
   `SigLIP-ZeroShot` reads as the same tagger.
7. **Producer re-checked at approval** for `write_tags` (ENGINE-API §8.3 "revalidate at execution
   time"); review and proposal already re-read it.

## Tests

- **Core**: `an_agent_producer_is_a_plain_name_no_tagger_of_ours_writes_as`.
- **Engine** (`config_store`): `the_agent_producer_is_a_setting_kept_trimmed_and_cleared_by_a_blank`.
- **API** (`lodestash-api/tests/analysis.rs`, the real router on a temp catalog):
  `a_waiting_writes_preview_is_its_diff_against_what_is_stored_and_applies_nothing` (keep / add /
  remove, two spellings as one, `other_tags`, caption; tags, revisions and description unchanged
  and the job still waiting after the read; an agent's bearer refused `403`; approved, exactly that
  written and nothing confirmed; decided `409`, unknown `404`; a later write against what is stored
  now and `stale`, then denied); `a_waiting_review_and_proposal_preview_their_decisions_and_changes`;
  `the_agent_producer_is_set_in_settings_and_checked_again_at_approval` (reserved names `400`,
  trimmed, `bridge_status`, `producer_mismatch` on request, renamed before approval → the job fails
  with nothing written, cleared → `producer_not_configured`).
- **Protocol**: `approval_preview` among the UI's own operations, `Read`.
- **Web**: `ApprovalDialog.test.ts` (wording; the diff drawn; Approve ignores its first second and
  a refocus, Deny never waits; Approve waits for the preview; scrim not an answer, Escape and Later
  are, focus on Later; an export's destination and a stale asset); `approvalEntry.test.ts` (the
  dock's Review… in Stop's place; AGENT REQUESTS' Review…; the producer well — validation, trim,
  clear); `focusGuard.test.ts` (`arm`); `App.test.ts` (a waiting request opens the prompt by itself
  on the fake engine; a click in its first second is ignored, then Approve; Later, the dock's
  Review…, Deny).
- **Gates**: the gallery measures `#approval` and `#jobs-waiting`; the app gate reaches both through
  a real `write_tags` over the app's MCP server (the producer set through Settings, the first write
  approved, the second left waiting), and `settings+requests` now puts the self-opened prompt off
  with Later.

## Not done

- The prompt is not drawn for a review, a proposal or an export: one state (`write_tags`) is drawn;
  the other kinds reuse its wells and are held by vitest.
- No test in `lodestash-ai` ties its producer names to `RESERVED_PRODUCERS`; the list follows
  ADR-0017's and the four `producer_id()`s by hand.
- `Job::detail`'s frozen diff is still computed at park time and sent in `list_jobs`; nothing in
  the web reads it now.

## Found while checking (not fixed: outside the card)

- **The Mapping tab's raw-tag list can key two rows alike.** The app gate's first runs left the
  approval states' agent tags in the profile (the reset now undoes them); the Mapping behaviour then
  failed on Svelte's `each_key_duplicate`. A catalog where one word is a tag in two namespaces can
  meet it too.
- **Timing-sensitive tests under a loaded machine**: `tests_snapshots::concurrent_misses_load_one_snapshot`
  (core) and `events::a_client_that_stops_reading_is_disconnected` (api) each failed once in a full
  workspace run while a contract extraction or another run was busy, and passed alone three times
  and in the final full run. The app gate's *a folder of missing files* behaviour failed once (404
  thumbs on the moved frames) and passed in the three other runs.

## Gates

On the tree with `main` at `02a4018d` (R8) merged in. Rust 1.96.0, `CARGO_TARGET_DIR` the task's
own: `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --all-features` with
`RUSTFLAGS=-D warnings` clean (0 warnings); `cargo test --workspace` 1150 passed, 0 failed, 26
ignored (74 result lines). `bun run design:tokens` 365 tokens, 0 problems; `bun run design:contract`
126 states, 1385 anchors; `bun run design:check` the same, matching; `bun run web:check` 494 files,
0 errors, 0 warnings, check-styles 0, check-imports 0, generated.ts current. Vitest 80 files, 900
tests passed. `node web/e2e/gate.mjs --gallery` 1694 checks, 0 failed; `node web/e2e/gate.mjs
--app` 1408 checks, 0 failed. `node scripts/check-docs.mjs` 144 docs, 0 dead references (164
warnings, as before); `node scripts/check-board.mjs` 765 citations, 0 stale. No conflict markers.
