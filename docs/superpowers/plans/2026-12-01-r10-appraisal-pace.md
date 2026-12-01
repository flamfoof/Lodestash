# R10 — A first appraisal of a large library in a reasonable time

> 2026-12-01 · board card **R10** (Release lane; found by [R5](2026-12-01-r5-scale-safety.md)'s
> 100k rehearsal). From `main` at `02a4018`. The owner was away and asked for the recommended
> option; each choice is under *Choices*.

**Governing docs:** [`AI-PIPELINE.md`](../../AI-PIPELINE.md) §2, §2.2 (the two paces);
[ADR-0042](../../decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md) (amends
ADR-0014); [`ENGINE-API.md`](../../ENGINE-API.md) §1 (`X-Lodestash-Cause: feed`);
[`IDENTIFICATION-AND-SEARCH.md`](../../IDENTIFICATION-AND-SEARCH.md) §9 (the numbers).

## §1 Where the time went

Measured with R5's rehearsal (`crates/lodestash-engine/tests/scale_rehearsal.rs`, release build,
stand-in embedders, 100k synthetic files under `G:/GameDev/lodestash-r10-bench`, deleted after),
which gained a per-unit probe on the full backlog, tag counts, a polite and a brisk window, and the
app's answer times while the lane hurries.

| Cost, per unit at 100k | Measured | Real cost or pacing? |
|---|---|---|
| a queue read (visual 1/8/64 rows, audio, tags, metrics) | 0.04–0.2 ms (1.3–3 ms once 17k vectors are in) | neither — cheap |
| a material's albedo lookup, every visual batch | 0.02 ms | neither (no materials here; a whole-library query, noted) |
| a vector stored in its own transaction | 0.11–0.13 ms | neither — cheap; batched anyway (§2) |
| a kick's backlog count after each unit | **91–222 ms** (R5: 58) | **real**: most of a kick's time per vector |
| the idle lane: 8 vectors and 4 tag sets per model stage, one turn in four quiet seconds | 1.5 vectors/s per space, 0.7 tag sets/s per modality | **pacing**: the slice takes ~1 ms of the 5 s turn |
| a clip around inference (decode, resample, a 10 s log-mel window), per stage | ~40 ms | real, and needed: CLAP reads a 10 s window |
| a picture's zero-shot labels (~70 text passes) built for every tag slice | µs with the stand-in; with SigLIP's text tower, seconds a slice | **real** with a model: per slice of 4 |

Per stage, before: metrics 205–228/s and hashes 143–160/s (fine — the 1 s inline pass); previews
10/s (fine — 10k models); **vectors 1.5/s and tags 0.7/s** — the whole backlog 19.5 h, all of it
the duty cycle. A kick: vectors 2.6/s visual, 1.8/s audio, all of it the count.

## §2 What changed

- **The kick counts its job by each unit's own assets.** `PassCtl::unit_done(cat, ids)` asks
  `Catalog::identify_pending_among(ids)` (by primary key) which of the unit's assets still have
  work, counts the rest into `done` once each (a per-pass set), and feeds the meter;
  `PassCtl::stage_done` squares `done` with the whole backlog once per stage. Kick vectors:
  2.6 → 181–209/s visual, 1.8 → 6.7/s audio.
- **A slice's vectors in one transaction.** `Catalog::upsert_embeddings` (all or nothing, one
  generation move); `store_embeddings` checks every stamp first in the same writer turn.
- **The picture zero-shot is kept between tag slices** (`IdleLane::image_zero_shot`), rebuilt
  only when the model or the taught traits change — as the audio one already was.
- **Two paces** (`crate::pace`, ADR-0042). `Activity` — when someone last asked the engine
  anything — lives in `IdentifyShared`; the router calls `Engine::note_request(op, feed)` before
  every dispatch. *Polite* (asked in the last 30 s): ADR-0014 unchanged. *Brisk*: the writer waits
  50 ms instead of a second, the lane works every tick, slices are 32, and each brisk slice asks
  `Go::next` before every asset — someone asked since it began, or the lane is no longer brisk, or
  the person paused, or the engine is stopping — and stops there. Polite slices also stop for the
  pause now. M41's name-key catch-up stays once a second.
- **The web marks a refetch the change feed caused** (`markFeed`, `x-lodestash-cause: feed`, from
  `applyChanged` and `revalidateActive`); `set_appraise_focus` and `import_queue` never count.

## §3 Before → after (IDENTIFICATION-AND-SEARCH §9)

| | Before | After |
|---|---|---|
| idle lane, someone using the app | 1.5 vectors/s, 0.7 tag sets/s; 19.5 h | the same (1.5, 0.7; 20.5 h) — by design |
| idle lane, nobody using the app | the same 19.5 h | the 99,712 queued **in 14.8 min** (visual ~113/s, tags ~115/s, audio ~25/s); a fresh 100k ≈ 16 min |
| one kick | 2.6 visual / 1.8 audio vectors/s | 181–209 / 6.7 |
| a write while the lane hurries (not counted as anyone) | — | median 47 ms, p95 173 ms, max 915 ms; at rest 0.6 ms |
| a page of 100 while the lane hurries | — | 6.8 ms (at rest 6.6 ms) |

**Target:** 100k under 3 h with the stand-in — met at ~16 min. With real SigLIP and CLAP on the
CPU, inference is the time (estimate in §9: ~1.3–4.3 h of pictures and ~2–7 h of clips on parallel
workers, against ~16 min of everything else).

## Choices (the owner away: the recommended option each time)

1. **App-level quiet, not OS idle.** The engine already sees every request; OS input idleness
   needs a platform API per OS. Tradeoff: a person in another program with Lodestash open and
   untouched gets the brisk lane (ADR-0042, *Consequences*).
2. **30 s of quiet** (`QUIET_AFTER`): reading an inspector or hearing a clip out is not "gone"; a
   library left open overnight works nearly all night.
3. **Back off by stopping the slice at its next asset**, not by waiting for it: a brisk slice of
   32 would otherwise hold a core for up to 32 units of real inference after the person came back.
4. **Mark the feed's refetches in the client** rather than guess on the server: only the client
   knows why it asked. Without it the lane slowed itself (it writes → the window re-reads → the
   re-read counts).
5. **Slices of 32 and a 50 ms tick**, the writer's inline pass still bounded at 1 s: the first
   write after a quiet spell waits at most what it always could.
6. **Constants, not settings**, as ADR-0014 kept `IDLE_DUTY_PERIOD`.
7. **Pictures still encoded twice** (vector, then zero-shot on the 384 px preview) and clips
   decoded twice: reusing the stored vector for zero-shot would roughly halve real-model time but
   changes what the tagger sees — a decision for its own card, not a pacing change.

## Tests

- **Engine** `tests_appraise::the_idle_lane_hurries_while_nobody_asks_and_backs_off_when_someone_does`
  — 300 pictures, a 10 ms stand-in: quiet, ≥40 vectors within 4 s (polite would store 8); then a
  request, and within 0.5 s at most one slice's remainder (≤32) lands, and in the 2 s after at most
  one polite slice (≤8). Seen failing with the pace pinned brisk.
  `writer::identify::tests::a_brisk_slice_stops_at_its_next_asset_when_someone_asks` — a brisk
  slice stops after the asset during which someone asked; a polite one runs to its end; a brisk one
  sent after the request takes nothing; a paused one takes nothing. `pace::tests` — the paces and
  what counts. The focus test pins the polite pace (its bound is the polite slice).
- **API** `tests/identify.rs::a_request_is_someone_using_the_app_but_a_refetch_the_feed_caused_is_not`.
- **Web** `query.svelte.test.ts` — a refetch the feed caused carries the header; the person's
  refetch and a write's invalidation do not.

## Not done

- No budget for real-model time: there is no CPU measurement of SigLIP 2 So400m or CLAP here.
- The zero-shot re-encode and the second clip decode (*Choices* 7).
- `material_albedo_paths` reads every material per visual batch; cheap here (no materials), not
  measured on a material-heavy library.
- A model whose preview lands on screen makes the window fetch its thumbnail, which counts as
  activity (one polite turn per landing).
