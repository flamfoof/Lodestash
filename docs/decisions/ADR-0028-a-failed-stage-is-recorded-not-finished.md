# ADR-0028 — A failed stage is recorded, not finished

- **Status:** accepted (2026-11-19), implemented on branch `v2/p8-integrity`
- **Amends:** [ADR-0026](ADR-0026-one-appraisal-plan-and-a-stage-owns-its-media.md) ("Not decided
  here": what a stage records when its source is unreachable); [`DATA-MODEL.md`](../DATA-MODEL.md)
  §8 and §14 and [`AI-PIPELINE.md`](../AI-PIPELINE.md) §2.2 (the *forward-progress* rule)
- **Relates to:** [ADR-0013](ADR-0013-inference-off-the-writer.md) (results computed off the
  writer), [ADR-0024](ADR-0024-the-boundary-fails-closed.md) (what cannot be verified is not acted
  on), [ADR-0025](ADR-0025-identity-follows-content.md)
- **Plan:** [v2 P8, the engine half](../superpowers/plans/2026-11-19-v2-p8-integrity.md), Tasks
  1–3 (review R8, B6, B7, B9 and the rest of B3)

## Context

Every appraisal queue is a flag on `asset` (`metrics_dirty`, `deps_dirty`, `embedding_dirty`,
`tags_dirty`). A stage that was handed a row had exactly one way to stop being handed it again:
clear the flag. So every stage followed one rule, written into each of them as *forward progress*:
**whatever happens, clear the flag** — and to clear it, write something.

What was written when the work could not be done (review R8, each verified in the code):

- **Embedding:** a missing or undecodable file became a **zero vector** with `embedding_dirty = 0`.
  The asset was then promotable to `identified`, and the vector scored `0.0` against every query
  — above every real match that scores below zero (B9).
- **Tags:** an unreadable clip or preview became an **empty tag set**, written in the mode that
  replaces the producer's tags. Asking again about an asset that had gone bad deleted what was
  known about it.
- **Dependencies:** a material that could not be read was a material with no references: its
  edges were deleted.
- **Metrics:** a file that could not be measured stored empty facets and cleared its perceptual
  hash.

Unplug a drive during a pass and the library's work was recorded as finished (B6). And where no
flag stood between a stage and a failing row — the preview queue asks "is there a preview?" — the
row was simply tried again on every pass, for ever (the rest of B3).

## Decision

1. **A stage that cannot do its work for an asset records that**, in `asset_stage_failure`
   (M34): the asset, the stage, a kind, one line of reason, the attempt count and the time. It
   writes nothing in the result's place.
2. **The flag stays raised and the asset leaves that stage's queue.** The work is not done, so
   the flag — and with it the status lifecycle — does not say it is. The work is not retried on
   every pass, because every queue leaves out an asset with a failure row for its stage. A
   failure in one stage does not take the asset out of another's.
3. **What the catalog knew stays.** Facets, the perceptual hash, dependency edges, tags and an
   earlier vector are not touched by a failure.
4. **Three kinds**, because what should happen next differs:
   - `unreachable` — the bytes are not where the catalog says: the library folder, the file or
     the package archive is not there.
   - `unreadable` — the bytes are there and could not be used: undecodable, unparseable, too
     large to pull out of their package.
   - `failed` — the stage's own machinery failed: nothing to draw, no vector from the model.
5. **A failure row goes when the question changes or someone asks again:**
   - the stage later succeeds for the asset;
   - a scan records new bytes for the file, or brings a deleted file back;
   - the asset's package is extracted (a payload that could not be pulled is now a file);
   - `unreachable` only: a scan of its library is recorded, or the health check finds a library
     folder that was away;
   - the person identifies that asset again (the per-asset ✦, `identify_asset`), or retries
     (`retry_failed_stages`).

   ✦ Identify **all** does not clear failures: it would re-run every broken file on each press.
6. **A vector with no direction is not a vector.** A stage never stores one; an embedder that
   answers one has failed (`failed`); and the search index does not treat one, or a vector of
   another dimension, as a candidate. M34 deletes the zero vectors already stored and queues
   their assets again — they are then read once more and, this time, say why.
7. **A result is stored only against the content it was computed from** (B7, plan Task 2): a job
   carries its asset's content stamp, and the writer drops a result whose asset has changed or
   left since.

## Consequences

- An asset that cannot be measured stays `discovered`; one that cannot be embedded is never
  `identified`. Both were reported as further along than they were. The Identify backlog is
  therefore larger than before by exactly the assets that were never really processed, and M34
  moves the assets that held a zero vector back into it.
- A model with no geometry — an animation clip in an `.fbx` — measures as "no triangles" (a
  result) but cannot be drawn or embedded: it shows a `preview` and a `visual_embed` failure of
  kind `failed`. That is true, and on a pack of animations it is many rows; the kind and the
  reason are what a screen filters on. *Amended 2026-11-21 (M37):* it was worse than written —
  the FBX loader refused such a file before the "no geometry" check, so metrics, preview and
  visual embed each recorded it `unreadable`. It now measures, and the two drawing stages record a
  kind of its own, `nothing_to_draw`, which is not an error: no count, list, card marker, filter
  or retry-all includes it (DATA-MODEL §8.1).
- A file that was unreadable once stays failed until its bytes change or someone retries. A file
  that was briefly locked is not picked up again on its own. That is the price of "not retried
  for ever"; the retry is one call.
- An `unreachable` failure is retried once per sighting of its library, not once per pass.
- The cloud cost estimate (`count_needing_tags`) leaves out what the tag stage has failed on: it
  counts what a run would take up.

## What this makes harder later

Every new stage needs a `StageKey`, its queue predicate, and a decision about which of its
outcomes are results and which are failures — "nothing recognisable" is a result, "could not
look" is not. The line is drawn per stage in `crates/lodestash-engine/src/appraise/`, and a stage
that draws it wrong fails in the old direction: by recording nothing.
