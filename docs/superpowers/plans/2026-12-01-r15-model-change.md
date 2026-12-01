# R15 — A model change, or a first model install, re-does the library

> 2026-12-01 · board card **R15** (Release lane; found by [R13](2026-12-01-r13-one-encode.md),
> *Choices* 4 and *Not done*). From `main` at `43023f2`. The owner was away and asked for the
> recommended option; each choice is under *Choices*.

**Governing docs:** [`AI-PIPELINE.md`](../../AI-PIPELINE.md) §2, §2.2;
[ADR-0044](../../decisions/ADR-0044-a-model-change-requeues-the-library.md) (amends ADR-0043 and
DATA-MODEL §8); [`DATA-MODEL.md`](../../DATA-MODEL.md) §8; [`IDENTIFICATION-AND-SEARCH.md`](../../IDENTIFICATION-AND-SEARCH.md)
§5B (search in a mixed state) and §9 (the numbers); [ADR-0042](../../decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md)
(the paces).

## §1 The gap

| | before R15 |
|---|---|
| a model id change (an update ships another SigLIP / CLAP) | every vector of the old model invisible to AI search (it looks vectors up by the query model's id), every zero-shot tag stale; re-done only when an asset's bytes changed. A per-card ✦ re-tagged but left the old vector (an Identify kick raises `embedding_dirty` only with no vector at all), and v2 has no whole-library re-run |
| a first SigLIP install over a library tagged by file name | the pictures got vectors (their flag was up), but a first vector replaces nothing, so their tags were not re-queued (ADR-0043): never zero-shot tagged |
| a vector of a new model | stored **beside** the old one (`asset_embedding` is keyed `(asset_id, model_id)`): the old ones were never removed — ~300 MB of dead vectors at 100k after one change |

## §2 What changed

- **The walk** (`crates/lodestash-core/src/catalog/requeue.rs`): `Catalog::requeue_window(now,
  after, through)` raises, in one `IMMEDIATE` transaction over a rowid range,
  `embedding_dirty` on an asset of the space's media (trashed ones too, so a restore is re-done)
  whose flag is down and that has no vector
  of `now.model_id`, and `tags_dirty` on a picture or clip whose flag is down and that has no tag
  row of the zero-shot's source under its current model id. A window that raised anything also sets
  `catalog_meta` `reindex:<space>`. `finish_requeue` sets `requeued:<space>`; `space_owed` counts
  what the space's stages still owe (the Settings number); `end_reindex_if_done` removes the mark
  once that is nothing (an `EXISTS`).
- **Who walks** (`crates/lodestash-engine/src/writer/identify.rs`): the idle lane, one window
  (`REQUEUE_WINDOW`, 5,000 ids) per space per working turn while it identifies, before the pass
  reads the queues (`IdleLane::requeue_for_models` → `requeue_spaces` → `Requeue::step`); a kick,
  the whole walk before its pass (`kick`). The lane asks at most once a second whether a re-index
  is over (`end_reindexes`). Its state is in memory; the catalog keys make it once per model across
  runs.
- **Old vectors are replaced** (`Catalog::upsert_embeddings`): a stored vector deletes the asset's
  vectors of other models in the same space (audio, or not audio) in the same transaction, and moves
  those models' generations, so no resident snapshot keeps serving them.
- **The zero-shot's names in one place** (`lodestash_ai`): `ImageZeroShot::PRODUCER`,
  `AudioZeroShot::PRODUCER` and `model_id_for(base)` — what the walk compares stored tags with.
- **Settings** (`models_status`): `ModelRow.reindexing` — `space_owed` while `reindex:<space>` is
  set, else `null` (`crates/lodestash-protocol/src/dto/system.rs`, `ops/system.rs`). The web's model
  row (`web/src/features/settings/models.ts`, `modelLine`) reads *installed · re-indexing N assets
  for this model · about N MB*; Settings re-reads `models_status` on catalog changes too.
- Paces, slices, the focus order and the stages are untouched.

## §3 Measured (R5 bench, `scale_rehearsal.rs`, release, 100k, phase 9)

| | at 100k |
|---|---|
| the walk, a model change (80,000 vectors raised) | **398 ms** in 20 windows — median **10.8 ms**, max 78 ms a window |
| the walk, nothing of the vectors to raise | 251 ms — median 7.7 ms, max 41 ms (it raised the 69,714 pictures with no zero-shot tag row) |
| Settings' count, 80,000 owed (`space_owed`) | median 76 ms, on a reader, per `models_status` |
| the lane's "is it over?" (`end_reindex_if_done`) | 0.05 ms, at most once a second |

The run shared the machine with `bun run design:check` (a browser extracting the contract): its
scan (18.9 s) and kick rows are slower than R5's and R10's and are not compared. The walk's figures
are each window's own time on the writer's connection. Each window is a rowid range of `asset` with
one primary-key probe per row into `asset_embedding`'s `(asset_id, model_id)` index (or
`asset_tag`'s `(asset_id, …)`): no new index.

## Choices (the owner away: the recommended option each time)

1. **Raise the pipeline's own flags, not a new queue.** The stages, paces, focus order, failure
   rules and progress already work on `embedding_dirty` / `tags_dirty`; a separate "stale model"
   queue would duplicate all of it. Tradeoff: `embedding_dirty` now also means "another model's
   vector" (DATA-MODEL §8 amended), and a re-queued asset is `indexed` until its new vector lands —
   the library visibly cycles back through Unidentified, which DATA-MODEL §8 already described for
   a model upgrade.
2. **Once per model, remembered in `catalog_meta`, not detected on every start.** "No zero-shot tag
   of the current model" cannot tell "never looked" from "looked and found no label" (the zero-shot
   writes no row for an empty result). A per-start rule would re-tag those pictures on every start;
   a once-per-model walk re-tags them once. No migration: `catalog_meta` is a key-value table.
3. **Walk by id window, one a turn.** A `LIMIT` on matching rows would rescan the done part of the
   table every window; a rowid range costs each row once and bounds each transaction (max 78 ms at
   100k). One window a working turn puts the walk on the lane's pace (ADR-0042); a kick takes them
   back to back because someone asked.
4. **Only while the lane identifies; else at the next kick.** With auto-identify off, or no model
   loaded, a re-queue would demote the library with nothing to work it off. The kick walks first, so
   the next ✦ — any scope — picks a model change up.
5. **The zero-shot's tags only, not the person's tagger.** A change of the configured Ollama model or
   endpoint re-queues nothing: that is the person's choice and, for a captioning model, a caption a
   picture. The local tagger does re-run beside the zero-shot on the pictures the walk re-queues (the
   tag stage is one unit; it replaces only its own producer's tags).
6. **Replace old vectors, don't keep them.** Kept, they are dead weight (~300 MB at 100k) and make
   *More like this* pick between two spaces. Deleted when the new vector lands, not before, so an
   asset not yet re-done still has *More like this* in its old space.
7. **The words in the drawn line.** The model row's line is drawn (type and colour measured, words
   not); *re-indexing N assets for this model* joins it, recorded in DEVIATIONS' `settings` row,
   rather than a new element in the prototype — which R14 is editing at the same time.
8. **An ADR** (0044): it changes AI-PIPELINE's model-change policy, ADR-0043's consequences and the
   DATA-MODEL §8 invariant on `embedding_dirty`.

## Tests

- **Core** `catalog::tests_requeue`: a model change re-queues every vector of its space and no other
  (missing vectors and trashed assets too); a first zero-shot re-queues pictures tagged by name alone (not models, not
  clips); the walk writes two flags and no tag, vector, status or `updated_at`; one window takes
  only its ids; a new model's vector replaces the old one's in its space only and moves the old
  model's generation; the re-index mark lasts while the space owes something.
- **Engine** `writer::identify::tests::a_requeue_walks_the_library_one_window_a_turn_and_once_per_model`
  (window of 1 id: three turns raise one each; done, a new turn or a new run walks nothing).
- **Engine** `tests_requeue` (through the real writer, stand-in encoders):
  `a_model_id_change_redoes_every_asset_of_its_space_and_keeps_human_and_agent_tags` (3 pictures, a
  model, a clip: new vectors and zero-shot tags for the visual space, old vectors gone, the clip's
  vector untouched and not re-encoded, `manual` and `ai:codex` tags kept, Settings' count while it
  lasts and gone after); `a_first_siglip_install_retags_pictures_tagged_by_name` (the install
  finishes while the app runs); `with_auto_identify_off_the_next_kick_requeues_for_the_new_model`;
  `a_reindex_hurries_while_nobody_asks_and_backs_off_when_someone_does` (R10's assertions on a
  re-queued library of 300). The three lane tests fail with the walk switched off (checked).
- **Web** `features/settings/models.test.ts` (`modelLine`).

## Not done

- **No real-model measurement** of a re-index: with stand-ins the work is the same as a first
  appraisal's (§9's ~16 min at 100k around inference); with real models it is inference's.
- **Settings' count is a full count** (76 ms at 80,000 owed), read on every `models_status` while a
  re-index lasts; a bounded count ("10,000+") would make it cheap if it ever matters.
- **AI-PIPELINE §2's "three scopes" list** (Run on New / Unidentified / Full Run) describes v1:
  `flag_identify_all` and `flag_identify_untagged` have no caller in v2. Left as it was; a card for
  the doc, not this one.
- **No Settings control** to start or stop a re-index by hand: Pause (Identify) pauses it like any
  appraisal.
