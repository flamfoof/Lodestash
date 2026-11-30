# ADR-0038 — An AI search can find nothing close

- **Status:** accepted (2026-11-30; the owner away, the recommended option taken —
  [designs 14](../superpowers/plans/2026-11-30-v2-designs-14.md) *Choices*); built on the branch of
  board card V2-D14
- **Amends:** [`IDENTIFICATION-AND-SEARCH.md`](../IDENTIFICATION-AND-SEARCH.md) §5B (*"or nothing"*
  is defined there); [`ENGINE-API.md`](../ENGINE-API.md) `query_assets` and `semantic_search`;
  [ADR-0037](ADR-0037-an-ai-match-is-a-share-of-the-best.md)'s first consequence (a poor result's
  best still reads 100 %)

## Context

§5B promises AI search returns ranked matches *"or nothing, when you genuinely own nothing close"*.
It never could: each vector space answered its nearest neighbours whatever their distance — the
Library asked for up to 100,000 of them — so any query over an embedded library ranked the whole
library, and by ADR-0037 the least far asset read 100 %. Whether anything is *close* is a fact about
the raw similarity in one space, which the rank fusion discards.

The one SigLIP measurement on file (`crates/lodestash-ai/src/zeroshot.rs`, 2026-08-30) scored a
real Synty atlas against the tagger's label vocabulary, each label embedded bare — as a search's
text is. Its correct labels read cosines of **0.113** (*tileable texture*), **0.097** (*brick*) and
**0.079** (*floor*); its eleven wrong ones **0.052–0.079** (*fabric* 0.079, *user interface* 0.078,
*building* 0.074, *leather* 0.071, then *prop* 0.063 and a tail to 0.052). CLAP's cosines have
never been measured here.

## Decision

**A neighbour under its space's floor is not close, and does not rank.** Each space an AI search
asks carries a floor (`lodestash_core::catalog::QuerySpace::floor`); the vector retriever keeps only
the neighbours at or over it before the fusion. So a space whose best neighbour is under its floor
says nothing, and a search that neither full text nor any space answers is **empty** — *nothing
close*.

- **SigLIP's floor is 0.07** (`lodestash_engine::appraise::SIGLIP_NEAR_FLOOR`). No absolute floor
  separates the measurement's right and wrong readings — 0.079 is both — so the floor is set to cut
  no correct reading: under the lowest (0.079) by 0.009, more than the 0.005 its closest facet's top
  three spanned, and over the unrelated tail (six of the eleven wrong readings, 0.052–0.063). It
  drops what reads as unrelated; it does not certify what remains.
- **CLAP has no floor** (`near_floor` answers `None`): nothing measured, so every sound neighbour
  still ranks. Any other space likewise.
- **Per neighbour, not on the best alone.** The Library ranks library-wide and applies its filters
  after; a rule on the best neighbour would be judged on assets the person filtered out. A floor on
  each neighbour gives the same answer filtered either way, and on the best it is the same rule.
- **Words still count.** Full text is a retriever like any other: a name or tag that holds the
  words is found, close or not, and ranks.
- **One mapping for both planes.** `floored_spaces` gives the Library's `query_assets` (AI mode)
  and the agents' `semantic_search` the same floors; the MCP transports forward the app's answer.
- **What the person sees:** the Library's existing empty state for an AI search, *"Nothing close in
  your hoard"* (UI-SPEC §2 item 6). An agent gets `{results: []}`; the tool's description says an
  empty answer means nothing close. When nothing a result keeps was placed by the ranking, the page
  claims no ranking (`matches` absent), so its head counts assets rather than *ranked matches*.

## Consequences

- AI mode no longer lists the whole embedded library for every query: a SigLIP neighbour under 0.07
  is gone from the result, which is the point. A correct match weaker than anything measured would
  be lost too — the floor's margin is the guard, and one atlas is thin evidence.
- The best of a result that *is* close still reads 100 % (ADR-0037 unchanged); only a result with
  nothing close stops claiming one.
- A measured floor for CLAP, and more SigLIP readings to move 0.07 on, are open (designs 14 *Not
  done*). The floor lives beside the model id it belongs to; a model change re-measures it.
