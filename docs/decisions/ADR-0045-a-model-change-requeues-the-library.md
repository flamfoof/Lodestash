# ADR-0044 — A model change, or a first model install, re-queues the library

- **Status:** accepted 2026-12-01 (owner away; the recommended option), card **R15** —
  [plan](../superpowers/plans/2026-12-01-r15-model-change.md)
- **Amends:** [ADR-0043](ADR-0043-zero-shot-tags-read-the-search-vector.md) (its consequences "a
  model change re-does both only when the asset is asked about again" and "installing SigLIP after
  a library was tagged does not re-tag it"); [`DATA-MODEL.md`](../DATA-MODEL.md) §8 (who may raise
  `embedding_dirty`); [`AI-PIPELINE.md`](../AI-PIPELINE.md) §2, §2.2
- **Relates to:** [ADR-0042](ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md) (the paces
  the re-index runs at, unchanged); [`IDENTIFICATION-AND-SEARCH.md`](../IDENTIFICATION-AND-SEARCH.md)
  §5B (search in a mixed state) and §9 (the numbers); [ADR-0017](ADR-0017-producer-scoped-atomic-tag-batches.md)
  (each producer replaces only its own tags)

## Context

A vector is searchable only by the model that wrote it: an AI search embeds its query with the
installed model and looks vectors up by that model's id (§5B). A zero-shot tag is that model's
reading of the vector (ADR-0043). So:

- **After a model update** (a build that ships another SigLIP or CLAP, so another model id), every
  vector of the old model is invisible to AI search, and every zero-shot tag of the old one is
  stale — yet nothing re-queued them. An asset was re-done only when its bytes changed, or a per-card
  ✦ re-tagged it (which left its old vector alone: an Identify kick raises `embedding_dirty` only on
  an asset with no vector at all). v2 has no "Full Run"; nothing in the app could re-do the vectors.
- **After a first SigLIP install** over a library tagged by file name, the pictures got their
  vectors (their flag was still up), but a first vector replaces nothing, so it did not re-queue
  their tags (ADR-0043), and they never got the zero-shot's tags.

DATA-MODEL §8 also said `embedding_dirty` "means the bytes changed — nothing else may raise it",
because an Identify kick that raised it on a good vector, on a machine with no working embedder,
demoted the asset with nothing ever to lower it again.

## Decision

**When a space's model is loaded and the library was not yet re-queued for it, the writer walks the
library once and re-queues what that model must re-do.**

- **When.** In the idle lane's working turns, while it identifies (auto-identify on, the space's
  model loaded, not paused): so at engine start, and after an install brings a space its model
  (R4's `models::installs`). And at the start of every kick (✦ Identify all, a per-card ✦, an
  agent's `identify_asset`), whole, before its pass — the only place it runs with auto-identify
  off. `catalog_meta` records, per space, the model the walk was last done for
  (`requeued:visual`, `requeued:audio`); a space whose model is that one costs one key read. No
  schema change.
- **What it raises**, and nothing else (`Catalog::requeue_window`):
  - `embedding_dirty` on an asset of the space's media (visual: images, textures, sprites,
    models, materials; audio: clips) whose flag is down and that has **no vector of the loaded
    model** — another model's, or none. Trashed assets too: no queue reads them while they are
    out of the library, and one restored later is re-done like the rest;
  - `tags_dirty` on a picture or clip (the media whose zero-shot tags are read off the vector) whose
    flag is down and that has **no tag row of the zero-shot's source under its current model id**
    (`ai:siglip-zeroshot` / `siglip…-zeroshot`) — another model's zero-shot tags, or none (tagged by
    file name before the model was there, or the zero-shot found no label — which is why the walk is
    once per model, not once per start).
- **Batched.** A walk takes `REQUEUE_WINDOW` (5,000) asset ids a transaction. The lane takes one
  window a working turn — so one turn in four quiet seconds while someone uses the app, a turn
  every 50 ms while nobody does (ADR-0042); a kick takes its windows back to back, each still its
  own transaction. The walk is resumable (a restart walks again from the start; what is already
  queued is not raised twice) and ends at the largest id when it began.
- **The work** is the ordinary stages', at the lane's pace and in the focus order (UI-SPEC §3):
  nothing about slices, paces or order changes. A picture waits for its new vector and is tagged
  off it (ADR-0043).
- **Provenance.** The walk writes two flags. The tag stage replaces only its own producers' tags
  (ADR-0017): the zero-shot's and the local tagger's (the file-name tagger, or a configured
  captioning model). A person's tags (`manual`, `imported`), an agent's (`ai:<host>`), `ai:legacy`
  and an endpoint's are never read or written by any of it.
- **Old vectors** stay until the new model's vector for the asset lands, and are then **replaced**:
  deleted in the same transaction, in that space only, the old model's generation moved
  (`Catalog::upsert_embeddings`). An AI search reads only its query model's vectors, so a
  half-done library is searched correctly: what has its new vector ranks; what does not is found by
  name and tags only. *More like this* on an asset not yet re-done runs in its old model's space
  among the others not yet re-done — never across spaces.
- **Said in Settings.** While a re-index is under way, the model's row reads *re-indexing N assets
  for this model* (`models_status` `ModelRow.reindexing`: what the space's stages still owe — a
  vector, or a picture's or clip's tags, queued and not failed). A window that raised anything
  marks it (`reindex:<space>`); the lane removes the mark once the space owes nothing.

`embedding_dirty` now means **the asset has no current vector for the installed model**: its bytes
changed, or (this ADR) its vector is another model's and that model's replacement is loaded. An
Identify kick still never raises it on a vector it has.

## Consequences

- **A model update re-does the whole space without anyone asking.** The cost is the space's first
  appraisal again, at the lane's pace — the stand-in rehearsal's ~16 min at 100k is the work around
  inference; with real models it is inference's (IDENTIFICATION-AND-SEARCH §9). The walk itself is
  measured there (R15's rows).
- **The library cycles back through Unidentified.** An asset re-queued for a vector is `indexed`
  until its new vector lands (DATA-MODEL §8 already said a model upgrade "cycles an asset back
  through `identified`"). The Identify backlog shows it, and Settings says why.
- **A first SigLIP install re-tags pictures** that were tagged by name: the zero-shot's tags join
  the file name's.
- **Auto-identify off: the next ✦ re-queues.** The lane does not walk — a re-queue nothing works
  through would only demote the library — so with auto-identify off the walk waits for the person's
  (or an agent's) next identify, of any scope: the walk is the library's, the pass the scope's, and
  ✦ Identify all then shows the rest as backlog. Until then the old vectors stand and AI search
  does not rank those assets.
- **A configured captioning model re-runs on the re-queued pictures.** The tag stage is one unit:
  re-queuing a picture's zero-shot tags re-runs the local tagger beside it (as a re-embed has done
  since ADR-0043). With the file-name tagger that is free; with an Ollama vision model it is a
  caption per picture. A change of the *person's* tagger (Ollama model, endpoint) re-queues
  nothing — that is theirs to ask for, asset by asset (v2 has no whole-library re-run).
- **A library whose vectors are current pays one walk on its first start after this build** (no
  `requeued:` key yet): pictures whose zero-shot found no label are tagged again off their stored
  vectors, without an encode. Measured in §9.
