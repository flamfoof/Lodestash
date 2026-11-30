# ADR-0037 — An AI result's match is its share of the best result's score

- **Status:** accepted (2026-11-30; the owner away, the recommended option taken —
  [designs 13](../superpowers/plans/2026-11-30-v2-designs-13.md) *Choices*); built on the branch of
  board card V2-D13
- **Amends:** [`IDENTIFICATION-AND-SEARCH.md`](../IDENTIFICATION-AND-SEARCH.md) §5B (the match is
  defined there); [`ENGINE-API.md`](../ENGINE-API.md) `query_assets` and `semantic_search`;
  [`UI-SPEC.md`](../UI-SPEC.md) §0.1 item 3 and §2 items 2 and 5
- **Relates to:** [ADR-0029](ADR-0029-the-tags-ai-toggle-stays-with-escalation.md) (it left the
  AI result header and the `✦ NN%` chip unbuilt for want of a score)
- **Amended by:** [ADR-0038](ADR-0038-an-ai-search-can-find-nothing-close.md) (2026-11-30) — a
  search with nothing close is empty, so its best no longer reads 100 % (the first consequence below)

## Context

The prototype draws `✦ NN%` on each card of an AI result and the head `✦ N ranked matches for "q"`.
The engine had no number to put there. AI search orders by **Reciprocal Rank Fusion** (§5B): the
full-text ranking and each installed model's nearest neighbours (SigLIP for pictures and models,
CLAP for sounds), fused on rank. A rank fusion has no percentage.

The other candidate was SigLIP's own reading of a cosine: SigLIP is trained with a sigmoid, so
`σ(t·cos + b)` with its learned scale and bias is a calibrated probability that a text and a picture
belong together. The shipped towers (`onnx-community/siglip2-base-patch16-256-ONNX`, pinned in
`crates/lodestash-engine/src/models.rs`) export only `pooler_output`, so neither constant is in
the files the app downloads. They were read on 2026-11-30 from the checkpoint that conversion names
as its base (`google/siglip2-base-patch16-256` at revision
`3f9f96cb90da5dbc758b01813f2f6f1aee24c1ab`, `model.safetensors`, by HTTP range reads of its
header and the two tensors): `logit_scale` = 4.7265129 (F32; `t = exp(scale)` = 112.901178) and
`logit_bias` = −16.7718029 (F32). The curve's midpoint is a cosine of 0.1486, and it is steep:
0.10 reads 0.4 %, 0.15 reads 54 %, 0.20 reads 99.7 %.

Read that way, it fails three ways here:

1. **It calls good matches poor.** The one real measurement on file
   (`crates/lodestash-ai/src/zeroshot.rs`, 2026-08-30) found a dungeon atlas's correct label,
   *tileable texture*, at a cosine of 0.113 — **1.8 %** by the calibrated sigmoid. Game-asset
   previews against short descriptions sit below the photo-and-caption pairs SigLIP was calibrated
   on, so most correct results would read near 0 %.
2. **It does not follow the order.** The order is the fusion; a name hit lifts a result past one
   SigLIP liked more. Chips reading 2 %, 61 %, 4 % down a ranked list say the ranking is broken.
3. **It covers pictures only.** CLAP is trained with a softmax and has no bias — no calibrated
   probability for a sound — and a full-text hit has none either.

## Decision

An AI result's **match** is its fused (RRF) score as a share of the best fused score in the same
result: `match = fused / best`, from 0 to 1, the best result exactly 1
(`lodestash_core::fusion::relative_match`).

- **The same result:** in the Library, every row `query_assets` keeps under its filters — so the
  best is the best the person can see, on whichever page — not the page alone. For an agent,
  `semantic_search`'s answer, already scoped before it ranks.
- **Monotone by construction:** the order is by fused score, so the match never rises down it.
- **Only an AI ranking has one.** A Tags search, and AI mode answered by name because no model
  could encode the text, carry none. An asset that only its name matched — kept by the substring
  rule, not placed by the ranking — has none (`null`); it shows no chip.
- **Said as what it is.** The chip's words are *"NN% of the best match"* (Find similar's stay
  *"NN% match"*, a cosine). The agent tool's description says *relative to this answer, not a
  probability*.

## Consequences

- The best result always reads 100 %, even when nothing in the library is close: the number ranks
  results against each other and does not certify any of them. A calibrated floor ("nothing close")
  would need the per-space evidence the fusion drops — §5B still promises *"or nothing"*, which is
  not built. *(Built since: [ADR-0038](ADR-0038-an-ai-search-can-find-nothing-close.md) holds each
  space to a floor on the raw cosine before the fusion, so nothing close is an empty result.)*
- RRF's constant (k = 60) makes the share fall slowly with one retriever answering: the 2nd reads
  98 %, the 10th 87 %, the 50th 56 %, the 100th 38 %. A result two retrievers agree on stands well
  above one only one found — which is what the share is good for.
- Cheap: the fusion already computes the score; nothing more is stored, and the read model's query
  keeps its shape (`read_sql::Ranking`).
- The constants above stay recorded here for the day a calibrated, per-space reading is wanted
  (a SigLIP-only floor, for instance); nothing reads them today.
- The Library's AI mode now embeds its text through the engine's query encoder, the one
  `semantic_search` uses, instead of a second process-wide one — so a test's stand-in encoder
  drives both, and no test can load a model from the profile.
