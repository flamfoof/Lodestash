# Identification & Search

> Last reviewed: 2026-12-01 (§9: R13's one encode per picture and clip — the encoder counts and the
> real-model estimate halved; R10's appraisal pace, before and after). 2026-08-11: check-docs
> verified every citation resolves

How Lodestash turns raw assets into richly, *consistently* described records, and the **three ways to
peruse them** — by tags, by plain language, or via an AI/MCP agent. This is the engine the whole tool
is built around; it ties together [`AI-PIPELINE.md`](AI-PIPELINE.md) (models),
[`DATA-MODEL.md`](DATA-MODEL.md) (schema + hybrid search), [`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md)
(local model choice), and [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) (the agent surface).

**Proposed agent search/analysis slice (2026-09-10):** see
[MCP-ASSET-ANALYSIS](MCP-ASSET-ANALYSIS.md) and the exact filters/cursor rules in ENGINE-API §8.1.
Library source, package, media and tag eligibility must be applied before search limits and ranking.
Search returns candidates; ordered browsing covers a library, and random auditing samples the full
eligible source. Tag/structural inspection does not require embeddings; semantic search still does.

> Claude-specific facts below (model IDs, structured outputs, batch, caching) were verified against the
> `claude-api` reference; re-verify in-app before shipping, as they move.

---

## 1. The shape of it

```
                       ┌──────────────── Identification engine (lodestash-ai) ───────────────┐
  raw asset ──────────▶│ technical facets → embeddings → discrete tags → structured facets   │
                       │ → normalize + map → status: discovered→indexed→identified→confirmed  │
                       └───────────────────────────────┬────────────────────────────────────┘
                                                        ▼  (one catalog: facets, tags, embeddings)
                       ┌──────────────── Hybrid search core (lodestash-core) ────────────────┐
                       │ structural pre-filter → BM25 ⊕ vector KNN → RRF → (optional rerank)  │
                       └───────┬───────────────────────┬───────────────────────┬─────────────┘
                       Search by Tags          Search with AI            AI / MCP agent
                       (exact, structural)     (plain language)          (reason + tools)
```

The optimization that makes this work: **identification produces a *structured, faceted* description**
(not a flat bag of words), so all three surfaces can filter precisely *and* match semantically over the
same records.

---

## 2. The faceted identification schema (optimized for AI tagging)

Instead of asking a model for "some tags," Lodestash asks every tagger — local or cloud — to fill the
**same structured schema** of independent **facets**. Faceted classification is the dominant model for
modern asset discovery: multiple independent axes the user combines to narrow results. Consistent
facets are what let "Search by Tags" be precise and "Search with AI" turn language into cheap filters.

| Facet (`tag.namespace`) | Meaning | Example values | Source |
|---|---|---|---|
| `subject` | what it *is* | beaver, sword, crate, footstep | AI (vision/VLM/WD) |
| `style` | visual/aural style | low-poly, stylized, realistic, pixel-art, hand-painted, retro | AI |
| `material` | surface/substance | wood, metal, stone, fabric, brick, ORM-map | AI + filename heuristics |
| `color` | dominant + palette | + `asset.dominant_color` hex | derived + AI |
| `mood` | theme/feel | dark, cheerful, horror, medieval, cyberpunk, fantasy | AI |
| `usage` | role in a game | character, prop, environment, UI, VFX, weapon, vehicle, terrain | AI + mapping |
| `audio` | sound nature | sfx, music, voice, ambient, loopable; event (explosion, wind) | CLAP/PANNs/Whisper |
| `technical` | measurable facts | tris bucket, has-rig, has-animation, 2K, 48kHz, tileable, urp/hdrp/built-in | **file-derived (no model)** |
| `free` | anything else | high-recall catch-all | AI |

- Every **AI** facet value carries a **confidence** (`asset_tag.confidence`) and `model_id`; technical
  facets are exact and unscored.
- **`tag.norm_name` is namespaced**: `'<namespace>:<lowercased value>'`. The column is UNIQUE across
  the whole table, and `metal` is a legitimate `material` *and* a legitimate `mood` — without the
  prefix the second facet would silently attach to the first one's row. `tag.name` stays the plain
  display value.
- **Tags are written per `source`**, and a model's source names its producer: `ai:<producer>`
  ([ADR-0017](decisions/ADR-0017-producer-scoped-atomic-tag-batches.md)). Every write goes through `Catalog::apply_tag_batch`, which replaces only what
  that one source wrote — so re-running one tagger never touches the user's own tags or another
  model's, which is what the `source` column in `asset_tag`'s primary key is for.
- Facets map onto the existing `tag` table via `tag.namespace` and `asset_tag` — **no new tables**. The
  controlled-vocabulary **mapping library** (DATA-MODEL §4) sits on top, normalizing facet values onto
  canonical project categories.
- The schema *is* the contract: the local VLM, the WD tagger (mapped into facets), and the Claude API
  all emit the same shape, so search behaves identically regardless of which backend identified an asset.

### The canonical tagger output (the contract, concretely)

Every tier-3 tagger — local VLM (Ollama), WD-mapped, or Claude — must emit exactly this JSON shape
(via structured output where the backend supports it, §4):

```jsonc
{
  "subject":  [ { "value": "beaver",   "confidence": 0.93 } ],
  "style":    [ { "value": "low-poly", "confidence": 0.88 },
                { "value": "stylized", "confidence": 0.72 } ],
  "material": [ { "value": "wood",     "confidence": 0.41 } ],
  "mood":     [ { "value": "cheerful", "confidence": 0.66 } ],
  "usage":    [ { "value": "prop",     "confidence": 0.81 } ],
  "free":     [ { "value": "cartoon animal", "confidence": 0.70 } ],
  "caption":  "A low-poly cartoon beaver suitable for a stylized forest scene."
}
```

Rules the pipeline enforces (never trust the model):
- **`color`, `technical`, and `audio` facets are never requested from a vision model** — color and
  technical facts are derived deterministically (tier 0) and audio facets come from the local
  CLAP/PANNs/Whisper pre-step; asking a VLM for them only invites hallucination.
- **Validate then write:** unknown facet keys are dropped, values are normalized
  ([`AI-PIPELINE.md`](AI-PIPELINE.md) §6: lowercase, singularize, de-Booru, alias merge), confidence
  clamped to `[0,1]`, and per-facet value counts capped (≤ ~8) before anything lands in the catalog.
- **Storage mapping:** each value becomes one `tag` row (`namespace` = facet) + one `asset_tag` row
  (`source='ai:<producer>'`, `confidence`, `model_id`); `caption` fills `asset.description`
  (FTS-searchable), in the same transaction as the tags.
- **Confidence is the model's self-estimate**, calibrated over time by the accept/reject log; the UI
  threshold (~0.35) *hides* low-confidence tags, it never deletes them.
- Non-schema backends map in: WD's flat scored labels are routed into facets by a static
  label→namespace table; anything unroutable goes to `free`.

---

## 3. The identification pipeline (optimized, tiered)

Per asset, cheapest-first so assets become useful fast and quality upgrades in the background:

| Tier | Step | Cost | Makes it searchable by |
|---|---|---|---|
| **0** | **Technical facets** — poly/verts/materials/bones, dims/channels/colorspace, duration/rate, `dominant_color`, tileability, PBR-map role | trivial, deterministic | tags (technical), color |
| **1** | **Embeddings** (always local) — SigLIP 2 (image / 3D-multiview), CLAP (audio) → `vec_asset` | light | **AI / plain language** |
| **2** | **Discrete tags** — WD v3 (image), YAMNet/PANNs (audio) → scored tags | medium | tags |
| **3** | **Structured facets** — fill the §2 schema via local VLM (Ollama), or Claude vision (API), or derive from tiers 0–2 | heavy / optional | every facet |
| **4** | **Normalize + map** — facet cleanup, alias merge, mapping library → `asset_category`; `status → identified` | light | category |
| **5** | **Confirm** — human accept/reject on confidence chips → `status → confirmed`; log trains thresholds | — | trusted |

**Optimizations baked in:**
- **Idempotent caching** — every result keyed by `content_hash + model_id + model_version`; unchanged
  assets are never recomputed; identical content across packs is computed **once** and shared.
- **Tiers 0–2 alone make an asset fully searchable** (name + technical + tags + embeddings); the
  expensive tier-3 facet pass is queued and optional — quality, not a gate.
- **Batching** — GPU encoders run in batches (32–256); the API path uses the **Message Batches API
  (~50% cost)** + **prompt caching** of the shared schema/instruction prefix (see §4).
- **Local-default, API-optional** — embeddings always local (keeps the index offline & consistent);
  tier-3 tagging is the swappable `local | api` knob, per modality.

---

## 4. The Claude (API) identification path — exact contract

When a user opts tier-3 tagging to the cloud, the default provider is Claude. Verified mechanics:

- **Model choice:** **Haiku 4.5** ($1/$5 per MTok) for high-volume bulk tagging, **Sonnet 4.6**
  ($3/$15) for quality, **Opus 4.8** ($5/$25) reserved for hard/ambiguous assets. Chosen per job.
- **Vision input:** send rendered previews as **image content blocks** — base64 (`{"type":"image",
  "source":{"type":"base64","media_type":"image/png","data":…}}`) or URL. Works for image assets,
  **3D multiview renders**, and an **audio waveform/spectrogram** image.
- **Structured output (not prefill):** request the §2 schema via
  `output_config={"format":{"type":"json_schema","schema":{…,"additionalProperties":false}}}` (or
  `messages.parse()` with a typed model). **Assistant prefills 400 on current models** — do not use them.
- **Bulk:** the **Message Batches API** runs at **~50% cost**, up to 100k requests / 256 MB, results
  keyed by `custom_id` (unordered — never match by position), and supports vision + caching.
- **Prompt caching:** put the long, stable **system + JSON-schema + tagging instructions** first with a
  cache breakpoint; only the per-asset image varies. Across a 10k-asset run this is the dominant saving.
  Verify with `usage.cache_read_input_tokens`.
- **Audio:** no direct audio input — local Whisper/CLAP/PANNs produce the description; Claude only
  enriches/normalizes the resulting **text** facets.
- **Swappable:** all of this sits behind the `ApiTagger` interface ([`AI-PIPELINE.md`](AI-PIPELINE.md)
  §2), so Gemini/GPT are drop-in alternatives.

---

## 5. Three ways to peruse

All three reduce to the one hybrid core (DATA-MODEL §3); they differ in how the query is formed.

Whichever path asks, the vector side answers out of a **resident snapshot** of that model's
embeddings, rebuilt only when the model's generation moves (M30, v1 plan S09), and scores only the
assets eligible right now — trash, media-type and status are a hard filter applied before ranking,
never a sieve over the results.

### A. Search by Tags — exact, structural, explainable
Pure structural retrieval, **no vector step**: FTS5/BM25 over names + tags + description, plus
**faceted filters** (`namespace=value`), media-type (Models/Sounds/Images), mapped category, numeric
ranges (tris, size, duration, resolution), color, status, package. Fast, deterministic, and you can see
*why* each result matched. UI: a faceted sidebar (one group per `namespace`), color-coded chips.
The search box's **Tags** mode is this path's text half, filtering as you type (UI-SPEC §0.1.3).

### B. Search with AI — plain language (the "deeply efficient" path)
Two stages, so the embedding does the semantic lift while constraints stay cheap:

1. **Query understanding (self-query).** A small local LLM (or Claude Haiku) parses the natural-language
   query into `{ semantic_text, filters[] }` against the known facet/field grammar — e.g.
   *"low-poly stylized rock under 5k tris"* → `semantic_text:"stylized rock"`,
   `filters:{ media_type:model_3d, style:low-poly, tris:<5000 }`. This is the established
   *self-query / hybrid-structured* retrieval pattern: pull hard constraints out of the prose and apply
   them as metadata filters; embed only the residual concept. *(Optional — with no LLM available it
   degrades to pure embedding search.)*
2. **Hybrid retrieval.** Apply the parsed filters as a **structural pre-filter** (shrinks the candidate
   set, keeps it fast), then **vector KNN** on `semantic_text` (joint SigLIP/CLAP space) ⊕ **BM25**,
   fused with **RRF**, optional cross-encoder rerank. Returns ranked matches — *or nothing*, when you
   genuinely own nothing close.

   **Nothing close** ([ADR-0038](decisions/ADR-0038-an-ai-search-can-find-nothing-close.md)): each
   space is searched with a **floor** on the raw cosine, and a neighbour under it is not close and
   does not rank — so a space whose best neighbour is under its floor says nothing, and a search
   neither full text nor any space answers is empty. SigLIP's floor is **0.07**
   (`appraise::SIGLIP_NEAR_FLOOR`): under every correct label the one SigLIP measurement on file
   read (0.113, 0.097, 0.079 — `lodestash_ai::zeroshot`) and over its unrelated tail (0.052–0.063);
   its wrong labels reach 0.079 too, so the floor drops what reads as unrelated and certifies nothing.
   CLAP has none — its cosines are unmeasured — so sounds still rank as before. Full text is a
   retriever like the others: words a name or tag holds are found, close or not. The floor is on
   each neighbour, not on the best alone, so the Library's filters (applied after the ranking) and
   the agents' scope give the same answer; one mapping (`appraise::floored_spaces`) serves the
   grid's `query_assets` and `semantic_search`. The Library then shows *"Nothing close in your
   hoard"* (UI-SPEC §2 item 6); an agent gets an empty `results`.

   **A library half re-done for a new model** ([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md),
   KANBAN R15) is searched correctly, not fully: the query is embedded by the installed model and
   scored only against that model's vectors (each space's snapshot is keyed by model id), so an
   asset whose new vector has landed ranks, and one still holding the old model's vector does not
   rank yet — full text still finds it by name and tags. The two models' vectors are never compared:
   an old one is deleted when its replacement is stored, and until then only *More like this* on
   that same asset reads it, in the old model's space among the others not yet re-done. The lane
   re-queues the whole space by itself after a model change (AI-PIPELINE §2.2).

   *As built:* the query is embedded into every installed text space — SigLIP's and CLAP's — by one
   function (`appraise::query_spaces`) that the grid and both agent planes call. Until v1 plan S11 both
   surfaces embedded it in SigLIP's space only, so audio could be found by name and never by
   description.

   The agent planes take a scope with the query — library, pack, media type, tags — and apply it
   before either retriever ranks (ENGINE-API §8.1, v1 plan S12), so ten models in one pack are found
   even when a thousand images outrank them library-wide. Search ranks candidates; visiting a whole
   library is `list_assets`, a keyset walk, not paging through search results.

   *In the app* it is the search box's **✦ AI** mode
   ([ADR-0029](decisions/ADR-0029-the-tags-ai-toggle-stays-with-escalation.md); UI-SPEC §0.1.2–3):
   it runs on Enter, never per keystroke (one vector query per question — the cost this section
   budgets for), and an empty Tags result offers it as the next step. With no embedding model the
   grid's `query_assets` `mode=ai` falls back to full-text ranking (`read_sql::ranks_for`) while
   the agent planes answer `ai_unavailable` (ENGINE-API §2); so the app does not ask for an AI
   search it cannot get, and says why instead.

   **The match** ([ADR-0037](decisions/ADR-0037-an-ai-match-is-a-share-of-the-best.md)) — the
   `✦ NN%` on an AI result's card and row (UI-SPEC §2 item 5), and `match` on each of an agent's
   `semantic_search` results — is a result's **fused RRF score as a share of the best fused score
   in the same result**: `fused / best`, from 0 to 1, the best exactly 1
   (`lodestash_core::fusion::relative_match`). "The same result" is every row `query_assets` keeps
   under its filters, on whichever page the best falls, and the scoped answer of `semantic_search`.
   The order is by fused score, so the match never rises down it. It is **relative**: it ranks
   results against each other and certifies none — the best of a poor result reads 100% too (one
   with nothing close is empty instead, above) — and
   it is said so (*"NN% of the best match"*; Find similar's chip is a cosine, *"NN% match"*). Only
   an AI ranking carries it: a Tags search, AI mode answered by name for want of a model, and an
   asset only its name matched have none. SigLIP's own calibrated reading, `σ(t·cos + b)`, was
   weighed and set aside — it reads correct game-asset matches near 0%, does not follow the fused
   order, and has no counterpart for CLAP or full-text; its verified constants are in the ADR. The
   query is embedded by the engine's one query encoder for both the grid and the agent planes.

   **More like this** — the app's *Find similar* (UI-SPEC §2 item 8; `similar_assets`) and the
   agents' `find_similar` — is this path with an asset in place of a sentence: the asset's own
   stored embedding is the query, scored by cosine against the same resident snapshot in that
   asset's space, over the assets eligible now. Nothing is encoded at query time, so it needs no
   loaded model; it needs only that the asset *was* encoded. An asset with no embedding has no
   neighbours to give, and the app says which of the two reasons holds — no model installed to
   encode it, or not encoded yet — rather than "nothing close".

> Why this is fast at 100k+: the parser converts "under 5k tris" into a cheap indexed filter instead of
> hoping the vector encodes it; pre-filtering means the ANN only scores a small candidate set
> (sqlite-vec partition keys + metadata filter in one query, DATA-MODEL §2). The query parse itself is
> cached by query string.
> *As built (measured in §9):* the vectors are a resident brute-force snapshot per model, scored over
> the eligible set — about a quarter second at 100k assets; sqlite-vec stays the seam behind
> `VectorIndex`.

### C. AI / MCP agent — reason, look, refine, retrieve
An MCP client (Claude, Claude Code, Cursor) drives the same catalog through tools, decomposing the
query *itself* (no separate parser) and iterating with vision over previews:
`semantic_search` → `get_asset_preview ×N` (it can *see* the thumbnails/turntables/waveforms) →
refine → `stage_asset` → `import_to_project`. Identification is also agent-drivable — expose
`identify_asset` / `suggest_tags` so an agent can fill or correct facets. Full tool list and the import
round-trip are in [`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md).

---

## 6. The query grammar (shared by B and the agent)

The filterable surface the parser (and `search_assets`) target — keep it small and validated:

- **Enums (facets):** `subject`, `style`, `material`, `mood`, `usage`, `audio.*` — matched against the
  known vocabulary; unrecognized terms fall back into `semantic_text`.
- **Numeric ranges:** `tris`, `verts`, `materials`, `bones`, `size_bytes`, `duration_ms`, `resolution`,
  `rating` (1–5 stars; [`DATA-MODEL.md`](DATA-MODEL.md) §12).
- **Categorical:** `media_type` (model_3d/texture/audio/image/sprite/material/font), mapped `category`,
  `package`/`publisher`, `status`, `color` (≈ `dominant_color`), `pipeline` (built_in/urp/hdrp).
- The parser emits this as JSON via the **same structured-output mechanism** (§4) — local model or
  Haiku — then Lodestash **validates and clamps** it against the live vocab before querying, so a
  hallucinated facet can never produce a wrong-but-confident filter.

---

## 7. Cohesion with the architecture

| Concern | Where it lives |
|---|---|
| Taggers/embedders, the §2 schema, `local`↔`api` | `lodestash-ai` ([`AI-PIPELINE.md`](AI-PIPELINE.md)) |
| Facets/tags/embeddings storage, hybrid search, mapping | `lodestash-core` + SQLite ([`DATA-MODEL.md`](DATA-MODEL.md)) |
| Query understanding (parser) | `lodestash-core` search service (local LLM or Haiku) |
| Tags / AI / agent surfaces | GUI (`lodestash-desktop`), MCP (`lodestash-mcp`), REST (`lodestash-api`) |
| Which local models per GPU | [`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md) |

**Bottom line:** one identification engine fills one faceted, embedded catalog; three surfaces read it.
Tags give exactness, embeddings give plain-language recall, the query parser fuses the two cheaply, and
MCP lets an agent do all of it with vision in the loop — local-first, with the cloud as an opt-in
quality lever.

---

## 8. Near-duplicate similarity (the Duplicates queue)

The Duplicates queue ([`UI-SPEC.md`](UI-SPEC.md) §5) groups **near-identical** pictures by their
64-bit perceptual hash (§1's near-dup row; [`DATA-MODEL.md`](DATA-MODEL.md) §5): two assets whose
hashes differ in at most 6 bits (`read_sql::NEAR_HAMMING`) are linked, and a group is a connected
set of links. Embeddings play no part in it — they rank *Find similar* and AI search (§5B), which
answer another question ("like this"), not "the same picture in other bytes".

A near group's percentage — the row's `near-identical · 96%` and the reason's
`perceptual hash · 96% similar` — is defined on that same measure, so it says why the group exists:

- **One pair:** `100 × (64 − d) / 64`, `d` the differing bits of the two hashes, **rounded down**
  (2 bits is 96.875 → **96 %**; the same hash in other bytes is 100 %). Within the 6 bits that link
  two members it is never under 90 %.
- **A group:** each member listed is measured **against the keeper** — the pane always compares one
  member with the keeper — and the group shows the **least alike** of them. The figure is a floor:
  every member shown is at least that close to the keeper. A member linked through another can be
  more than 6 bits from the keeper, and then reads under 90 %, which is true.
- **As listed:** a member kept apart from the keeper (*Keep both* on it) leaves the group and the
  figure; an exact group has none (`DuplicateGroup.similarity` is `null`).

`duplicate_groups` answers it as `DuplicateGroup.similarity` (whole percent) beside the `reason`
line that spells it out (`read_sql::near_similarity`). Decided in
[designs 12](superpowers/plans/2026-11-30-v2-designs-12.md) §1.

---

## 9. Scale budgets — the 100k rehearsal

Measured, not promised (release-readiness review M12; card R5,
[plan](superpowers/plans/2026-12-01-r5-scale-safety.md)). The rehearsal is
`crates/lodestash-engine/tests/scale_rehearsal.rs` (`#[ignore]`d; its header says how to run it):
it writes **100,000 files** into one temp dir — 70k 64×64 PNGs, 20k quarter-second WAVs, 10k
12-triangle OBJs, 0.9 GB — and drives the engine through its public operations with stand-in
embedders (768-wide visual, 512-wide audio, microseconds a call), so every appraisal figure is the
work **around** inference; a real model adds its own time per asset. The Library's reads are
`read_model_bench.rs` (the read-model plan's tables).

**Machine:** AMD Ryzen 9 7950X3D, 31 GB, Windows 11 Pro (26200), the catalog and files on an NVMe
SSD (SK hynix Platinum P41); release build, Rust 1.96.0; 2026-12-01. Two full runs, with other
work on the machine during the second — where they differ, both are given. R10's rows (2026-12-01)
are the same machine reporting 8 logical processors to Windows, one run before the change and two
after; the before run reproduced R5's idle-lane row exactly.

| Path, at 100k | Measured | Budget |
|---|---|---|
| Scan + index (`add_source`) | 13.8–14.4 s (≈7,000 files/s) | — |
| One ✦ Identify kick (each stage its 20 s) | measured 180/s · perceptual hashes 128/s · previews 55/s · **vectors 3/s visual, 2/s audio** — R10: **181–209/s visual, 6.7/s audio** (a clip's decode and mel, below) | — |
| The idle lane, auto-identify on (5 min) | measured 225–228/s · hashes 158–160/s · previews 11/s · **vectors 1.5/s per space** — the whole backlog at that rate: **≈19.5 h** — R10: this is now the pace **while someone uses the app**, measured unchanged (1.5 vectors/s, 0.7 tag sets/s per modality) | — |
| The idle lane **while nobody uses the app** (R10, ADR-0042; brisk after 30 s quiet) | the remaining backlog (99,712 assets queued) **finished in 14.8 min**: visual vectors ~113/s, tag sets ~115/s, audio vectors and tags ~25/s each (the tail) — a fresh 100k ≈ 16 min | 100k under 3 h |
| A write while the lane hurries, nobody asking | median 47 ms, p95 173 ms, max 915 ms (the idle pass's 1 s budget); a page of 100: 6.8 ms (at rest 0.6 ms and 6.6 ms) | — |
| **R13** ([ADR-0043](decisions/ADR-0043-zero-shot-tags-read-the-search-vector.md)): encoder calls over the whole first appraisal (kick, then the lane to empty) | **1.00** per picture vector (69,550 for 70,050; the 500 short are the per-unit probe's, stored without an encoder) and **1.00** per clip vector (20,000 for 20,000); model views 39,800 (four a model, unchanged). Before the change, 20k files: 2.00 and 2.00 | one each |
| …the same run's timings (other agents' work on the machine; slower writes than R10's run say so) | the remaining 99,712 queued **in 17.0 min** (R10: 14.8); a write while the lane hurries median 77 ms, max 935 ms; the tag queues that wait for vectors, and a slice's stored vectors, read in 0.05–0.06 ms | 100k under 3 h |
| **R15** ([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md)): a model change's re-queue walk, every vector the old stand-in's (80k visual), every tag stage marked finished | **398 ms** for the whole walk: 20 windows of 5,000 ids, each its own transaction — median **10.8 ms**, max 78 ms of the writer a window (one window a working turn in the lane); raised 80,000 vectors | under the 1 s idle pass |
| …the same walk with nothing of the vectors to raise (the first start after R15 on a current library) | 251 ms: window median 7.7 ms, max 41 ms; it raised the 69,714 pictures with no zero-shot tag row of the model (the bench's never had any; on a real library, those the zero-shot found no label for) | — |
| …while the re-index lasts | Settings' count (`space_owed`, 80,000 owed) median **76 ms** on a reader, per `models_status`; the lane's "is it over?" (`end_reindex_if_done`, an `EXISTS`) 0.05 ms, at most once a second | — |
| First thumbnail of a picture | median 0.7–1.0 ms (570–1,350/s) | — |
| First AI search after start (both snapshots built: 77k × 768 + 19k × 512) | 0.87–1.0 s; **274 MB** resident | — |
| AI search, steady (nothing writing) | median **223–272 ms** | 300 ms |
| AI search while a kick writes vectors, **no rebuild bound** | median 368–496 ms, p95 720–984 ms; **42–49 snapshot builds a minute**; heap high-water ~500 MB | — |
| …**with S9's bound** (`SNAPSHOT_REBUILD_EVERY`, 10 s) | median 250–260 ms, p95 581–828 ms; **6 builds**, the other ~75 queries served the last snapshot; high-water ~500 MB | 300 ms median |
| Engine start on the 100k catalog (integrity check included) | 634–653 ms | — |
| `PRAGMA quick_check` alone (518 MB catalog) | 1.37 s (217 ms at 90 MB, before vectors) | — |
| Daily backup, `VACUUM INTO` (518 MB) | 1.34 s (236 ms at 90 MB) | — |

What the numbers say:

- **The review's hypothesis held.** Every vector an appraisal stores moves the model's generation,
  and every AI search after it rebuilt the snapshot — a read of every vector (~0.3 s at 100k) per
  query. S9 bounds it ([`catalog/snapshots.rs`](../crates/lodestash-core/src/catalog/snapshots.rs)):
  the engine's reading connections rebuild a model's snapshot **at most every 10 s**, serving the
  last one in between. What can be stale is only the vectors — an asset embedded in the last ten
  seconds is not ranked yet, or is ranked by the vector it had — never **which assets may be
  returned**: eligibility (trash, facets, sources) is read fresh on every query (§5B "More like
  this"; the same rule). A catalog nothing writes has nothing stale.
- **The high-water is a rebuild's, not the bound's.** A query holding the old snapshot while the
  new one loads holds both (~500 MB at 100k, the review's "doubles for a moment"); S9 makes that
  six times a minute instead of every query, not smaller. Smaller is the ANN seam's
  (`vector::VectorIndex`), past 1.0.
- **A steady AI search is ~0.25 s at 100k** — brute force over 96k vectors and a fresh eligibility
  set per query (§5B's resident snapshot; `vector.rs`). Within its budget; the "Why this is fast"
  note above describes the sqlite-vec design, which is not what ships.
- **A first appraisal at 100k is slow by design, not by model.** The idle lane takes 8 assets per
  model stage every fourth quiet second (ADR-0014's duty cycle; `EMBED_SLICE`), so with any model
  it embeds ~1.5 assets a second per space — about 19 hours for 100k. A kick embeds faster but
  spends most of each unit re-counting the backlog for its progress bar (`unit_done` →
  `identify_pending_within`, **58 ms** per unit at 100k, against 0.1 ms to read the next job). No
  budget names these yet; they are recorded for the next card rather than changed here.
- **R10 changed both** ([plan](superpowers/plans/2026-12-01-r10-appraisal-pace.md),
  [ADR-0042](decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md)). Measured per
  unit on the full backlog: a queue read 0.04–0.2 ms, a material's albedo lookup 0.02 ms, a vector
  stored in its own transaction 0.11–0.13 ms — none of them a cost — and the backlog count
  **66–222 ms** (58 ms in R5's runs; it varies with what else the machine does). The kick now
  counts each unit's own assets by primary key and squares the total once per stage; the idle lane
  keeps ADR-0014's pace while someone uses the app and hurries while nobody does. **Budget:** a
  first appraisal of 100k assets in **under 3 h** on this machine with the stand-in embedders —
  so that the work around inference is never what a person waits for. It takes ~16 min.
- **With real models the time is inference's.** The repo has no CPU timing for SigLIP 2 base (1.0's model) or
  CLAP on this machine; AI-PIPELINE §7 puts SigLIP-B at a few ms an image and CLAP at tens of ms a
  clip on a GPU, CPU 10–20× slower, and a 3D model at ~17 s for four views (`appraise/embed.rs`).
  Until R13 each picture was encoded twice (its vector, then the zero-shot tags on a 384 px
  preview) and each clip decoded and encoded twice: at 30–100 ms an image on a CPU, 77k pictures
  were ~1.3–4.3 h of inference, and at 0.2–0.6 s a clip, 20k clips ~2.2–6.7 h — against the ~16
  minutes the rest takes. **R13** ([plan](superpowers/plans/2026-12-01-r13-one-encode.md),
  [ADR-0043](decisions/ADR-0043-zero-shot-tags-read-the-search-vector.md)) scores the zero-shot
  tags off the stored vector, so each goes through its model once — the stand-ins count **1.00**
  encoder calls per picture vector and per clip vector over a whole first appraisal at 100k, where
  a 20k run before the change counted **2.00** of each. The estimate halves: **~0.6–2.1 h** of
  pictures on the visual embed worker and **~1.1–3.3 h** of clips on the audio one, beside each
  other; the tag workers only score vectors. That is inference work, not a measured wall clock:
  ONNX Runtime gives each session a thread pool over the cores, so how far two concurrent towers
  overlap is a real model's to say. The brisk lane keeps one worker per model stage busy back to
  back; it does not add threads.
- **A clip's own cost is ~40 ms around inference** (a 0.25 s WAV: decode, resample, a 10 s log-mel
  window CLAP reads whole) — once since R13, by the audio embed stage; the audio tag stage reads
  the stored vector. Measured before R16, which made the log-mel sum each mel band over its own
  bins only (the same output to the bit; 0.62 → 0.14 s a clip in a debug build, the release
  build not re-measured), so it is an upper bound now. The audio stages are still the tail of a stand-in run: one worker decodes
  every clip, where two used to decode each one beside each other.
- **Not measured:** the Asset Store cache's first sync, and the thumbnail cache's churn at its
  2 GB cap (the review's other two rows).
