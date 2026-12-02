# R26 — Identifying an asset again clears its stage failures

> 2026-12-02 · board card **R26** (from `main` at `0f24c521`), found by
> [R24](2026-12-01-r24-quality-engine.md) ("Found, not fixed"). Card R25 ran beside this one and
> owns the rest of the tree, so the code here is in `crates/lodestash-core` and
> `crates/lodestash-engine/src` only. The owner was away and said to take the recommended option;
> each choice is recorded below.

**Governing docs:** [ADR-0028](../../decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md)
point 5; DATA-MODEL §8.1; AI-PIPELINE §2 (the kick) and §2.2 (who builds which plan);
[ADR-0047](../../decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md) (an agent's
run never reaches the cloud); [ADR-0045](../../decisions/ADR-0045-a-model-change-requeues-the-library.md)
(the re-queue every kick finishes first).

## The bug

ADR-0028 point 5 and DATA-MODEL §8.1 say a failure row goes when "the person identifies that
asset again (the per-asset ✦, `identify_asset`)". It did not. `identify_asset` reached the writer
as `Op::IdentifyIds`, which flagged each asset through `Catalog::mark_for_identify` and left the
rows; every stage queue leaves out an asset with a row for its stage, so the pass that followed
skipped it. A picture whose file was missing at its first identify and was then put back kept its
four rows (`metrics`, `dependencies`, `visual_embed`, `tags`) and never got a vector, however
often it was re-identified. Only *Retry failed* got it out.

## Done means

- Identify / Re-identify on named assets — the person's, on one asset or a selection, and an
  agent's `identify_asset` — forgets those assets' stage failures, in the transaction that raises
  their flags, and the pass then does the work.
- A whole-library kick clears nothing: ✦ Identify all, and a library's ✦ Appraise.
- *Retry failed* clears as before. An agent's `identify_asset` still makes no cloud request. A
  kick still finishes the model re-queue walk first.

## The seam

A library's ✦ Appraise is also `Op::IdentifyIds` — `identify_backlog {library_id}` reads that
library's unidentified ids and sends them — so "is it a list of ids" cannot be the line. The op
now says who chose them:

```rust
pub enum IdentifySet { Named, Backlog }
Op::IdentifyIds { asset_ids, set: IdentifySet, job }
```

- `Named` flags through `Catalog::flag_identify_assets`: the flags and the `DELETE` of the
  failure rows in one transaction, so an asset is never flagged with its failures standing.
- `Backlog` flags through `Catalog::mark_for_identify`, as before. Nothing else differs: the
  same job handling, the same `Scope::Assets` plan, the same pass.

**Why a field and not a second op.** The two are one pass that differs in one statement, and
`Op::IdentifyIds` is matched in two places (the run arm with its job adoption, and "the pump is
running"); a second variant would copy both. The field has **no default**, so each place
that builds the op has to say which side it is on, and a new sender cannot get one by accident.
A `bool` would do the same work and read as `true` at the call site.

*What it makes harder later:* a third kind of id-list kick needs a third `IdentifySet` variant
and a decision about its failures — which is the point of having no default.

## Every sender of `Op::IdentifyIds`

| Sender | Is | Side |
|---|---|---|
| `ops/mod.rs` `Engine::identify` — `identify_asset`: the person's Identify / Re-identify on one asset or the picks, and an agent's | named | `Named` |
| `ops/identify.rs` `start_backlog`, `library_id: Some` — a library's ✦ Appraise, and `resume_identify` restarting one a pause cut short | a library's backlog | `Backlog` |
| `testkit::identify` (tests: "Identify on picked assets, as `identify_asset` sends it") | named | `Named` |
| `tests_pause.rs`, two tests of an `identify_asset` job's Stop and counts | named | `Named` |

`Op::IdentifyBacklog` (✦ Identify all, `start_backlog` with no library) flags nothing and clears
nothing; it was not touched.

## As built

- `lodestash-core`, `Catalog::flag_identify_assets`: one transaction over the 500-id chunks (it
  was two autocommit statements a chunk); it sets `updated_at` as `mark_for_identify` does; it
  clears only live assets' rows (it flagged only live assets already). Every kind goes,
  `nothing_to_draw` included — DATA-MODEL §8.1 says "every kind", and a retry that names the asset
  does the same.
- `lodestash-engine`, `writer/mod.rs`: `IdentifySet`, the field, and the `match` in the
  `Op::IdentifyIds` arm. Exported beside `Op` (`lodestash_engine::IdentifySet`).
- No wire change: `identify_asset` and `identify_backlog` take and answer what they did, on both
  planes. ENGINE-API §2's `identify_asset` row says what the call now does to failures.

### Checked, unchanged

- **R15's re-queue.** `identify::kick` finishes the walk before any pass, whichever `IdentifySet`
  the op carries; the flagging happens before `kick_under` in both. `tests_requeue` passes
  unchanged.
- **R21, an agent never reaches the cloud.** The plan is still `AppraisePlan::kick(scope, origin)`
  and the origin is still the caller's; forgetting a `tags` failure does not send anything. The
  new agent test runs with cloud tagging configured and counts zero requests across both passes.
- **Pause.** `identify_asset` and `identify_backlog` are refused while paused before any op is
  sent, so a refused call clears nothing.

## Choices, and one question

1. **A selection is named, however large.** ADR-0028 gives its reason for sparing Identify all:
   "it would re-run every broken file on each press." Select-all in a library followed by
   Re-identify does exactly that. It still clears: the person chose those assets, the ADR lists
   "identifies that asset again" without a size limit, and the alternative — a threshold above
   which a selection silently stops clearing — would be a rule nobody could see. **Question for
   the owner:** is that the wanted behaviour for a selection of thousands, or should the bulk
   bar's Re-identify keep failures as a library's Appraise does?
2. **An agent's `identify_asset` clears.** ADR-0028 says "the person identifies that asset
   again (the per-asset ✦, `identify_asset`)". `identify_asset` is the operation, and an agent
   calling it names its assets as the person does; the brief says the same. What an agent may not
   do — reach the cloud — is unchanged, so a cloud `tags` failure it forgets is retried by the
   person's next run and not by the agent's own.
3. **A library's Appraise still flags.** It raises `tags_dirty` on each asset of the library's
   backlog, as before; only whether it forgets failures was in question, and it does not.
4. **ADR-0028 is not edited.** Its point 5 now describes the code. Its "✦ Identify **all** does
   not clear failures" does not mention a library's Appraise; DATA-MODEL §8.1 now does, in a
   table of the three kicks.

## Tests

Through the real writer, stand-in models, each engine in its own temp dir. The first and the
agent's were run against the old flagging and failed (four rows left, no vector).

- `tests_failures::identifying_a_named_asset_again_clears_its_failures_and_does_the_work` — a
  picture missing at its first identify, put back, identified again: no failure rows, a non-zero
  vector, the zero-shot tag read off it, measured, `identified`.
- `tests_failures::a_whole_library_kick_keeps_the_failures_and_retry_failed_still_clears_them` —
  the same picture: a library's ✦ Appraise (through `identify_backlog {library_id}`) leaves every
  row and its attempt count, and no vector; ✦ Identify all the same; *Retry failed* forgets them
  and the next Appraise does the work.
- `ops::tests_agent_writes::an_agents_identify_of_a_named_asset_clears_its_failures_and_never_calls_the_cloud`
  — an agent's `identify_asset` on the same case, cloud tagging configured at a counting loopback
  endpoint: failures gone, a vector, zero requests.
- `lodestash-core`, `tests_failures::the_named_flag_forgets_every_kind_and_the_backlog_flag_forgets_none`
  — the two catalog flags side by side, `nothing_to_draw` included.
- Unchanged and still passing: `a_file_that_cannot_be_read_is_recorded_as_failed_not_embedded_as_nothing`
  (Retry failed on a named asset), `identifying_an_asset_again_clears_its_failures_and_no_other_assets`,
  `an_agents_identify_never_calls_the_cloud_and_the_persons_still_does`, `tests_requeue`.

## Gates

On the final tree, Rust 1.96.0, `CARGO_TARGET_DIR` of this card's own:

- `cargo fmt --all --check` — clean.
- `cargo clippy --workspace --all-targets --all-features`, `RUSTFLAGS=-D warnings` — 0 warnings.
- `cargo test --workspace` — 1,219 passed, 0 failed, 26 ignored (76 suites): R24's 1,215 and
  the four new tests.
- `node scripts/check-docs.mjs` — 167 docs, 0 dead references. `node scripts/check-board.mjs` —
  767 cited symbols, 0 stale citations.
- `node web/e2e/gate.mjs --app` — **1,428 checks, 2 failed**, both from the gate's own order, not
  from the app. See below.

### The app gate: one line of it is left to R25's side

The fixture catalog records one stage failure with no pass run — SM_Asset_0117's `visual_embed`
— and three later things read it: ⚑'s failed filter, Identify's amber band, that asset's
inspector. The gate's check *"jobs: Identify on an asset starts a job, the tray shows it, and it
ends there"* runs before them and right-clicks **Identify on SM_Asset_0117**. Until this card
that kept the row; now it forgets it, as the spec says a named Identify does, and the gate's
profile has no model to fail on it again. So the two checks after it find no failure to read:

- *the failed filter…* — "query_assets?failed=true answers nothing — the fixture's failed stage
  is missing";
- *identify: stages that failed are counted by stage…* — "the pass recorded no failed stage on
  the fixture".

The fix is in `web/e2e/lib/app.mjs`, which is R25's this session, so it was **not made here**:
in that jobs check, `card("SM_Asset_0117")` → `card("mesh_export_final2")` (another unidentified
model of the fixture, so its menu still reads **Identify**). The other 1,426 checks pass,
that jobs check among them ("✓ Identify 1 asset done · 1 changed").

*Made 2026-12-02 on the owner's word, with `main` merged in.*
