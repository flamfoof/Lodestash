# ADR-0029 — The Tags/AI toggle stays, with escalation

- **Status:** accepted (2026-11-23, owner decision — [`HANDOFF.md`](../HANDOFF.md) §6); built in
  `web/` on branch `v2/search-toggle`
- **Supersedes:** [ADR-0007](ADR-0007-one-search-box.md) (one search box, the toggle removed)
- **Amends:** [`UI-SPEC.md`](../UI-SPEC.md) §0.1.2–3 and §2 items 2 and 6;
  [`DESIGN-GUIDELINES.md`](../DESIGN-GUIDELINES.md) §7 "Search bar";
  [`IDENTIFICATION-AND-SEARCH.md`](../IDENTIFICATION-AND-SEARCH.md) §5
- **Relates to:** [ADR-0023](ADR-0023-one-visual-authority-and-a-contract-gate.md) (the prototype
  is the visual authority)

## Context

ADR-0007 removed the top bar's `⟡ Tags | ✦ AI` toggle because it asked for a decision before the
person could make it, and both of its failures were silent: a description searched as Tags
answered *"Nothing matches"* with the engine that could answer it one toggle away, and switching
to Tags threw the AI result away.

The removal was never built. The prototype — the visual authority since ADR-0023 — draws the
toggle, the v2 web app builds it (`TopBar.svelte`, anchor `topbar.mode`), and the rewrite plan's
owner decisions (2026-11-19) kept it pending an answer. The owner answered on 2026-11-23: the
toggle stays, and the two failures ADR-0007 named are fixed.

A third silent failure was found while building this: in AI mode with no search model installed,
the engine ranks by name instead (`read_sql::ranks_for` falls back to full-text), so a name search
was shown as an AI result — and an empty one as *"Nothing matches"*.

## Decision

The toggle stays, as drawn. **Tags** filters by substring on every keystroke (IDENTIFICATION-AND-
SEARCH §5A). **AI** searches by meaning (§5B) and **never runs on a keystroke**: it runs on Enter,
with the prototype's pulsing `✦ sieving…` in the box while it is on its way.

1. **Escalation.** An empty Tags result for a non-empty query offers **`✦ Ask AI for »query«`**
   as its empty state's first action. Pressing it — or Enter in the box while that empty state
   shows — switches to AI and runs the search for that text.
2. **Each mode keeps its result.** What AI was last asked for is kept with the box's text, so
   Tags → AI → Tags shows the substring result again and AI shows its result again for the same
   query, without asking the engine twice (both answers are the resource cache's). Editing the
   query invalidates the AI result: AI mode then waits for Enter (*"Press Enter to ask AI"*, with
   the same `✦ Ask AI for »query«` action) and shows no stale ranking.
3. **AI with no model says why.** When `models_status` shows no search model (SigLIP or CLAP), or
   the models but not the ONNX Runtime they run on, AI mode asks the engine nothing and the
   Library says *"AI search needs a model"*, why, and **Open Settings**.

Choosing a tag chip, a trait's ⌕ find tagged, or an asset from Stats / Packages searches by name:
those set Tags mode, as the prototype's do. The model is `web/src/features/library/search.ts`;
its tests are `search.test.ts` and the search-box cases in `App.test.ts`; the app gate's
`search:` behaviour checks the escalation and the no-model answer on the real engine.

## Consequences

- ADR-0007's *"mode is a consequence, not a switch"* is given up: the person sets the mode. What
  it protected — never dead-ending a description, never losing a result — is kept by 1 and 2.
- The prototype's empty state has no action; the escalation, the waiting state and the no-model
  state are recorded in [`design/DEVIATIONS.md`](../design/DEVIATIONS.md).
- Not built here: the result header's `✦ N ranked matches for "q"` label, per-card `✦ NN%`
  badges (`query_assets` answers no score), the sort select disabled while AI ranks (UI-SPEC §2
  item 2), and remembering the last mode across sessions (FEATURES §0.2) — *the last built
  2026-11-30 ([designs 7](../superpowers/plans/2026-11-30-v2-designs-7.md): `UiPrefs.search_mode`,
  kept by the engine as the other view preferences are); the header's label and the `✦ NN%`
  badges built 2026-11-30 too ([designs 13](../superpowers/plans/2026-11-30-v2-designs-13.md):
  the badge is a share of the best result's fused score, [ADR-0037](ADR-0037-an-ai-match-is-a-share-of-the-best.md)).* The engine still falls back to names for `mode=ai` with no model; the app no
  longer asks it to.
- Which page of a result was shown is not kept per mode: switching back opens page 1.
