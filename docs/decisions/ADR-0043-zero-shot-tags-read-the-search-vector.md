# ADR-0043 — A picture's and a clip's zero-shot tags are read off its search vector

- **Status:** accepted 2026-12-01 (owner away; the recommended option), card **R13** —
  [plan](../superpowers/plans/2026-12-01-r13-one-encode.md)
- **Amends:** [ADR-0003](ADR-0003-local-zero-shot-tagging.md) (what the zero-shot taggers score);
  [`AI-PIPELINE.md`](../AI-PIPELINE.md) §2, §2.1, §2.2
- **Amended by:** [ADR-0044](ADR-0044-a-model-change-requeues-the-library.md) (2026-12-01: a model
  change, or a first model install, re-queues the library — the last two consequences below no
  longer hold)
- **Relates to:** [ADR-0042](ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md) (the
  paces, unchanged); [`IDENTIFICATION-AND-SEARCH.md`](../IDENTIFICATION-AND-SEARCH.md) §9 (the
  real-model estimate); [`DATA-MODEL.md`](../DATA-MODEL.md) §8 (the flags)

## Context

R10 left one cost no pacing could touch: every picture went through SigLIP twice — once for its
search vector, from the decoded source, then again for its zero-shot tags, from a 384 px preview
the tag stage drew — and every clip was decoded and run through CLAP twice, once per stage, over
the same 10 s log-mel window. With real models on a CPU, inference is the whole first appraisal
(IDENTIFICATION-AND-SEARCH §9), so the second pass was about half of it.

Both zero-shot taggers score **one asset embedding** against label-text embeddings
(`zeroshot::score_facets`). The search vector *is* that embedding — same model, same tower, same
L2 normalisation:

| | the search vector | the zero-shot's own encode, before |
|---|---|---|
| picture | `raster::decode(source)` → RGBA → SigLIP's resize to 256² (squash) → [-1,1] → vision tower | `raster::decode(source)` → `thumb::generate`'s fit into 384 px (Lanczos3, only if larger) → PNG → RGBA → the same 256² resize → the same tower |
| clip | decode → 48 kHz mono → the first 10 s log-mel → audio tower | the same calls, again |

So a clip's two encodes were identical, and a picture's were identical **whenever it fits in
384 px** (the preview is then the picture itself, lossless). A larger picture reached SigLIP
resampled twice instead of once. Measured on the repository's own 140 pictures (screenshots and
icons; no model loaded — a throwaway test compared the two 256×256 input tensors): the 4 that fit
in 384 px gave identical inputs; the 136 larger ones differed by a mean of 0.0051 on the [-1,1]
scale (0.65/255 a channel on average, the worst picture 1.4/255), PSNR ≥ 38.4 dB, correlation
≥ 0.989. Whether that moves a SigLIP label was not measured — no real model runs in tests here —
but the single-resample input is the one SigLIP's own preprocessor makes, and the one the search
vector has always used.

## Decision

**A picture's and a clip's zero-shot tags are scored off its stored search vector** — option (a),
which for pictures is also (b): one input, one encode.

- **Only a current vector of the tagger's own model is scored.** `Catalog::current_vectors(model,
  ids)` returns a vector only when it is stored under the zero-shot's base model id and the asset's
  `embedding_dirty` is clear. A vector its bytes have moved away from, or another model's, is never
  read for tags.
- **The tag stages wait for the vector.** While a zero-shot tagger runs, the tag queues
  (`Catalog::tag_queue_after_vectors`) leave out a picture or clip whose embed stage still owes it a
  vector (`embedding_dirty` raised, that stage not failed on it). Every pass already runs the embed
  stages first; the idle lane's two workers run side by side, so the tag worker now trails the embed
  worker instead of encoding the same assets beside it. With no zero-shot (no SigLIP), nothing waits.
- **No current vector and none coming — another model's vector, or an embed that failed — the tag
  stage encodes once**, from the same input the embed stage uses, scores that, and stores it as the
  asset's vector in the same writer turn as the tags (`FreshVector`). A model change therefore
  re-does both with one encode.
- **A re-embed re-tags.** A vector that replaces a different one in its space — new bytes, or
  another model's — raises the asset's `tags_dirty` in the same transaction
  (`EmbeddingRow::retags`, set for pictures and clips). A first vector, or the same one again,
  leaves the tags alone.
- **The tag preview is drawn only for a tagger that captions** (`Tagger::captions`). The zero-shot
  no longer reads it, and for the filename tagger it was a second decode of every picture.

Unchanged: which assets zero-shot tags (images, textures, sprites and clips — never a model's
multiview render, and a material, whose preview never decoded, still gets none), the label
vocabulary and its calibration, each producer's own source, the content-stamp check before every
write, both paces and the focus order.

## Consequences

- **One pass through its model per picture and per clip.** The stand-in encoders count 2.00 calls
  per picture vector and per clip vector before, 1.00 after, over a whole first appraisal
  (IDENTIFICATION-AND-SEARCH §9). With real SigLIP and CLAP on a CPU that halves the estimate.
- **A picture larger than 384 px is tagged from SigLIP's single resample of its source** instead of
  from the preview — inputs within ~1/255 a channel of the old ones. Re-tagging an existing library
  is not forced: its tags change only when it is identified again.
- **A tag can come a turn later.** A picture's tags wait for its vector; in a kick both run inside
  the same pass when the embed stage finishes in its budget, and what it did not reach is tagged by
  the next pass, as with any stage budget.
- **A model change re-does both only when the asset is asked about again** (re-identify, new bytes):
  nothing re-queues a library because the model id changed. That gap is older than this card —
  search, which looks vectors up by the query model's id, has the same one — and is left for its own.
- **Installing SigLIP after a library was tagged** does not re-tag it: a first vector replaces
  nothing. (The tags it had came from a tagger without the vector; asking again adds the zero-shot.)
