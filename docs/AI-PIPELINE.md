# AI Tagging & Embeddings

> Last reviewed: 2026-12-01 (§2.1, §2.2: a picture's and a clip's zero-shot tags are scored off its
> stored search vector — one pass through its model, not two — KANBAN R13,
> [ADR-0043](decisions/ADR-0043-zero-shot-tags-read-the-search-vector.md); §2, §2.2: the background
> lane's two paces — polite while someone
> uses the app, brisk while nobody does — KANBAN R10,
> [ADR-0042](decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md)). 2026-11-19:
> §2.2 added: the appraisal plan, its stage order and what the idle lane runs — v2 plan Task 2.5,
> [ADR-0026](decisions/ADR-0026-one-appraisal-plan-and-a-stage-owns-its-media.md)

How assets are auto-identified (tags) and made semantically searchable (embeddings), with a clean
**local ↔ online-API** switch. Embeddings power the "search by description" that makes retrieval fast,
so this subsystem exists to serve search.

---

## 1. Shape of the pipeline

**External LLM authoring (proposed 2026-09-10):** the connected MCP host can analyze selected
asset evidence and submit tags plus an optional scalar description. This complements the app's
internal `identify_asset` pipeline; it does not run embeddings or require Lodestash to call a second
LLM. [MCP-ASSET-ANALYSIS](MCP-ASSET-ANALYSIS.md) owns the workflow and ENGINE-API §8 owns validation,
producer attribution and byte consent. Stored `suggest_tags` results are not newly inferred labels.
External annotations must not clear internal model work or manufacture human confirmation. Model
confidence may be unknown/null; provenance, rather than a confidence value, determines AI authorship.
Remote audio-byte exclusion and destination-based consent follow S10 of the existing v1 plan;
these proposed checks must cover resource/file delivery as well as preview images.

Every asset yields two AI outputs, regardless of modality or backend:

1. **Tags** — discrete labels (free-form and/or controlled), each with a confidence score.
2. **Embedding** — an L2-normalized float vector for semantic search.

```
asset → [normalize/decode] → [embedding model] → vector  (→ vec_asset)
                            ↘ [tagger / caption] → tags + scores  (→ asset_tag)
text query → [SAME model's text encoder] → query vector → ANN search
```

**Load-bearing rule:** use **contrastive joint models** (CLIP/SigLIP for images, CLAP for audio) so a
text query and an asset land in the *same* vector space. That is what enables "search by text" without
a separate query-understanding stage — and it means `embed_text` and `embed_asset` for a modality must
come from the **same model**.

---

## 2. The local-vs-API abstraction

**Identification is a switch; measuring is not.** Both embeddings (SigLIP/CLAP) and local-LLM
tagging run on the CPU here, so they run in the background only while `config.auto_identify`
(Settings → IDENTIFY PROFILE, *Auto-identify new files*) is on — it is on for a fresh install,
because appraisal is a background job ([ADR-0008](decisions/ADR-0008-appraisal-is-a-background-job.md)).
With it off, the background lane runs only the stages that need no model (technical facets,
dependency graph, vector previews, status promotion); embeddings and tags run when someone kicks a
pass (below), which runs every stage in one pass (§2.2). With it on, new unidentified assets are
also identified in the background as they appear. **The lane reads the switch at every working
turn** (`IdleLane::follow_settings`, KANBAN R18): switched off, it lets its embedders go and only
measures from that turn (a slice already out with a worker finishes and is stored); switched on, it
resolves the models at that turn — once per switch, or per install while it is on, never every turn,
since a load costs seconds. No restart. A `config.json` saved before the key existed loads it **on**,
the documented default (`#[serde(default = "default_true")]`; before R18 a missing key read as off).

This matters most for in-pack libraries (DATA-MODEL §7 / M14): importing a pack
mints thousands of dirty assets at once, and embedding them all at full speed would peg a core for
minutes — so **while someone is using the app** the background lane takes one second in four
([ADR-0014](decisions/ADR-0014-the-backlog-lane-is-duty-cycled.md)). **While nobody is** — no
request from the window or an agent for 30 s — it hurries: a turn every 50 ms and slices of 32,
each of which gives up at its next asset the moment anyone asks anything
([ADR-0042](decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md); §2.2). A first
appraisal of 100k assets went from ~19.5 h to the time IDENTIFICATION-AND-SEARCH §9 records.

**How v2 decides what is appraised, and in what order.** The stages always work over what is
queued — `embedding_dirty` / `tags_dirty` and the model-free stages' own queues — so the question
is what raises a flag, which pass reads the queues, and what it reads first. Four things answer it
(KANBAN R17 rewrote this list from v1's three manual scopes):

- **The kick** — a pass someone asked for, run inline on the writer under a job
  (`writer::identify::kick`, `AppraisePlan::kick`, every stage). Three ways in:
  - **✦ Identify all (N)** on the Identify screen: `identify_backlog {}` → `Op::IdentifyBacklog`,
    `Scope::All`. It raises nothing; it drains what is queued.
  - A library's **✦ Appraise** there: `identify_backlog {library_id}` reads that library's
    unidentified ids (`backlog` in `ops/identify.rs`) and runs `Op::IdentifyIds` over them
    (`IdentifySet::Backlog`), `Scope::Assets`. It flags each (`Catalog::mark_for_identify`) and
    **keeps their stage failures**: it is a whole-library kick that happens to arrive as ids.
  - **Identify** / **Re-identify** on picked assets (`features/asset/actions.ts`), and an agent's
    `identify_asset(ids)`: `Op::IdentifyIds` with `IdentifySet::Named` flags the assets and
    **forgets their stage failures** in one transaction (`Catalog::flag_identify_assets`), and
    confines every stage to `Scope::Assets(ids)`. This is the only way a person re-does an asset
    that is already identified, and — with *Retry failed* — how a stage that failed on an asset
    is asked again (ADR-0028 point 5; DATA-MODEL §8.1; KANBAN R26).

  An Identify-screen kick on an endpoint that may bill asks first (`cloud_run_estimate`, §5.1); an
  agent's kick never reaches the endpoint at all (§5.1, ADR-0047).
  Every kick first finishes any model re-queue walk (below): the walk is the library's, the pass
  the scope's. While the person has paused identification, a kick is refused.
- **The idle lane** — the writer's quiet ticks (`IdleLane::tick` → `IdleLane::work`,
  `AppraisePlan::idle`, `Scope::All`): the model-free stages always, and every stage when the lane
  identifies (auto-identify on at that turn and a model resolved, above), at the polite or brisk pace
  (§2.2, ADR-0042). It never tags through an endpoint: with cloud tagging configured its generic
  tag stage does not run at all (`appraise::cloud_configured` in the lane's `offload`), so pictures
  and models wait for a kick; CLAP's audio tags go on.
- **The focus** (KANBAN R8; UI-SPEC §3) — order, never scope. The Library reports the cards in view,
  then the rest of the page, 400 ms after it settles (`features/library/focus.ts`) through
  `set_appraise_focus`, each tier cut to `FOCUS_CAP` (500). Every pass — kick or lane — re-reads it
  first (`Catalog::set_appraise_focus` in `writer::identify::appraise`), and the queue reads take
  the focused assets first. It is not activity: reporting it does not slow the lane (`pace::NOT_ACTIVITY`).
- **The re-queue** (KANBAN R15; [ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md))
  — the one library-wide re-flag. When a space's model is one the library was not walked for, the
  writer raises `embedding_dirty` / `tags_dirty` on what that model must re-do
  (`requeue_spaces`, `Catalog::requeue_window`, 5,000 ids a transaction): the lane one window a
  working turn while it identifies, a kick the whole walk first (§2.2).

**What v1 had and v2 does not.** *Run on New*, *Run on Unidentified*, *Full Run* and right-click
*Identify selected* re-flagged a subset before a manual pass. The library-wide flags
(`flag_identify_untagged`, `flag_identify_all`) and the writer commands only tests sent
(`Op::IdentifyAll`, `Op::IdentifyOne`) were deleted in KANBAN R24; `Catalog::flag_identify_assets`
stayed, and since KANBAN R26 it is what a kick on named assets flags through — the function that
forgets an asset's stage failures when the asset is asked for again. Nothing in v2 re-flags the
whole library on request: a model change re-queues by itself, and an asset is re-done by picking it and choosing
**Re-identify**.

AI tags are written `source='ai:<producer>'` ([ADR-0017](decisions/ADR-0017-producer-scoped-atomic-tag-batches.md)),
so any re-run replaces only that producer's tags and never the user's own.

```rust
trait Tagger {
    fn model_id(&self) -> &str;                       // recorded on every tag (asset_tag.model_id)
    fn supports(&self, media_code: &str) -> bool;     // a vision tagger refuses audio
    fn tag(&self, input: &TagInput) -> Vec<TagAssignment>;   // { namespace, value, confidence }
}
trait Embedder {
    fn embed_asset(&self, asset: &Media) -> Vec<f32>; // unit-normalized
    fn embed_text(&self, query: &str) -> Vec<f32>;    // SAME space as embed_asset
}
```

**Run the stages in batches, not per asset.** Measured on this box: alternating the vision and
text models per asset costs **~50 s/asset**, because Ollama evicts and reloads multi-GB weights on
every call. Captioning a whole batch, then facet-passing that batch, keeps each model resident and
brings a facet call to **~7-8 s**. Requests also send `keep_alive` so the weights survive between
batches. This is why the drain is staged rather than a single loop, and it is the number to
re-measure before assuming a bigger model is affordable.

**Why the local tagger is two models.** Measured, not assumed: asked for facet JSON directly,
`moondream` degenerates into arrays of numbers (its JSON mode is trained for grounding boxes, not
objects) — while the *same* model captions the *same* preview accurately in prose. So the vision
model does what it is good at (one sentence of description), and a text model turns that caption
plus the filename into the schema. The caption is not thrown away: it becomes `asset.description`,
which FTS indexes, so a word the model saw but the filename never contained still finds the asset.
A machine with no vision model installed still tags from names alone, at a lower confidence (0.4 vs
0.7) because a name is a weaker claim than pixels.

**Zero-shot rides on authored pixels, never on our own render.** The SigLIP label pass
(`zero_shot_reads_vector`) runs for images, textures and sprites — not `model_3d`, and not a
material, whose vector is our shader ball (its tag preview never decoded either, so it never had
zero-shot tags). It scores the picture's stored search vector (§2.2,
[ADR-0043](decisions/ADR-0043-zero-shot-tags-read-the-search-vector.md)). A model's
stored vector is a mean-pooled multiview of an untextured, flat-shaded orthographic render (the
proxy loader returns geometry only, cache hit or miss, so the same bytes always encode the same
picture — v1 plan S08), far
outside SigLIP's training distribution: over 20 models (2026-08-30) only ~20% produced any label
and half of those were wrong, against 4/4 correct and confident on real texture pixels. Models are
tagged by the captioning path instead, which reads the same preview as prose and does well with it.

**Calibration is not a detail — it was the difference between working and silent.** `LOGIT_SCALE`
is 100, the temperature CLIP-family models are trained at. At the earlier 30 the tagger wrote
**zero** tags in the entire reference catalog: SigLIP's cosines sit in a narrow band (a real facet
topped out at 0.113 against 0.078 and 0.063), and at that scale the per-facet softmax came out
near-uniform, so nothing ever cleared `MIN_PROB`. If a future model changes the spread, re-measure
before assuming the gate is wrong.

**For flat art, the name outranks the picture — for a 3D model it does not.** Measured on the
Artificer pack (2026-08-30): `round crates.png` is a texture **atlas** — wood planks and two rope
strips laid out for UVs, with no crate in the image at all. `qwen2.5vl:7b` describes it accurately
as *"a rustic wooden door with horizontal planks and rope accents"*, and the facet model then wrote
`subject:wooden door` onto an asset the artist named *round crates*. Four of five samples failed
that way (`sacks` → seed packet, `wheelbarow` and `bucket` → wooden crate); the one **3D model** in
the set, whose preview is a render of the object itself, came out right. So the facet prompt now
carries one extra clause for `texture`/`image`/`sprite`: the pixels are evidence about the surface,
the filename is the evidence about the subject. A/B against the live model, same caption, prompt
the only variable:

| asset | without the clause | with it |
|---|---|---|
| `round crates` | `subject: door` | `subject: crates` |
| `bucket` | `subject: crate` | `subject: bucket` |

This is **not** a model-size problem and a bigger VLM does not fix it — the information is not in
the image. It is also why upgrading moondream → `qwen2.5vl:7b` improved the 3D case (a labelled
beer crate went from *urn* to *wooden crate*) while leaving the texture cases wrong.

The tagger returns **proposals**, never writes: `lodestash_ai::tagger::validate` drops facets a
model may not fill (`color`/`technical`/`audio` — §2 of IDENTIFICATION-AND-SEARCH) and caps values
per facet, then `Catalog::set_tags` normalizes and persists. Same "validate then write" seam the
query parser uses, so a hallucinated facet can never reach the catalog. `TagInput` carries decoded
pixels and the asset name, not a path — ingest stays in `lodestash-ingest`, this crate stays
models-only. **Caption** (→ `asset.description`) is not in the trait yet; it arrives with the VLM
that can actually produce one.

| Impl | Backend |
|---|---|
| `LocalTagger` | **Ollama, two stages: VLM captions the preview → text model writes the facet JSON** (shipped) · WD v3 (image, ONNX) · YAMNet/PANNs + CLAP (audio) · multiview→WD (3D) |
| `ApiTagger` | Cloud/remote vision LLM over the **OpenAI-compatible wire format** (vendor-neutral — **no OpenAI account required**; reaches Gemini/Groq/OpenRouter free tiers and any local OpenAI-API server, paid vendors only if opted in); Claude-native is a later drop-in. JSON facet response. |
| `LocalEmbedder` | SigLIP 2 (image) · CLAP (audio) · multiview-SigLIP (3D) — via `ort`/candle |
| `ApiEmbedder` | provider embeddings *(optional — see policy)* |

**Policy:**
- **Embeddings always run locally** (cheap, private, keeps one consistent offline-searchable index).
- **Tagging** is the user-switchable knob (`local` | `api`), configurable **per modality**.
- The embedder is chosen **per modality as a unit** (text+asset towers must match); you cannot mix a
  local image embedder with an API text embedder.

### 2.1 Local tagging strategies (why more than one)

The local tagger is not a single model but a small set of **complementary strategies**, because each
covers a different weakness — and the two highest-leverage ones reuse infrastructure already in the
box, so they cost a label list, not a new dependency:

- **Discrete multi-label (WD / RAM).** `WD-EVA02-Large-v3` (ONNX, via `ort`) emits hundreds of
  Booru-style tags with native probabilities — dense recall, no LLM, no two-model caption dance.
  Strong on stylized/anime game art; RAM++ is the broader open-set option for realistic props. This
  is a **primary local image/3D tagger**, not a fallback: for many libraries it out-tags the VLM
  caption path and is faster.
- **Zero-shot vs a controlled vocabulary (CLIP/SigLIP for image/3D, CLAP for audio).** Score the
  asset embedding against label-prompt embeddings and keep the closest per facet — the exact
  temperature-scaled-softmax method already **shipped for audio** (`clap_tags`, §6). The image/3D
  version reuses the **SigLIP embedder already loaded for search** — zero new model, zero download —
  and is the natural home for **teaching vocabulary** (§6): a user's own trait becomes a candidate
  label, so their words win without prompt-engineering a VLM. Both score the asset's **stored
  search vector**, not a second encode of it (§2.2,
  [ADR-0043](decisions/ADR-0043-zero-shot-tags-read-the-search-vector.md)).
- **VLM caption → text-facet (Ollama two-stage, shipped).** The rich free-form path (§2 above): one
  sentence of description (→ `asset.description`, FTS-indexed) plus a text model mapping it to the
  schema. Best when you want prose/novel concepts the fixed vocabularies above can't name.

These are **union, not exclusive** — WD gives recall, zero-shot enforces the controlled/teaching
vocabulary, the VLM adds description; `validate` + `set_tags` dedupe and cap across all of them. The
API path (§5) is a fourth strategy the user can switch *in* per modality, never a prerequisite.

### 2.2 One pass, one plan

Every appraisal pass — a kick or a slice of the background lane — is one **plan**
(`AppraisePlan { scope, stages, budget, origin }`, `crates/lodestash-engine/src/appraise/plan.rs`;
[ADR-0026](decisions/ADR-0026-one-appraisal-plan-and-a-stage-owns-its-media.md)). The caller says
*what*; one function decides the order.

**The stages, in the order every pass runs them:**

| # | Stage | Writes | Needs a model |
|---|---|---|---|
| 1 | metrics | technical facets, perceptual hash — and a model's vector preview while its mesh is parsed | no |
| 2 | dependencies | GUIDs, declared references; then the graph reconcile (DATA-MODEL §10) | no |
| 3 | previews | vector previews for models the metrics stage will not revisit | no |
| 4 | audio embed | CLAP vectors | CLAP |
| 5 | audio tags | CLAP zero-shot tags, scored off the clip's stored vector — **the only stage that tags audio** | CLAP |
| 6 | image / 3D embed | SigLIP vectors: pictures, models, materials | SigLIP |
| 7 | tags | the generic tag stage: the local tagger, or the endpoint (§5); a picture's SigLIP zero-shot tags off its stored vector | the tagger |
| 8 | promote | `status` (DATA-MODEL §8) | no |

Measurements come first because they need nothing and metrics is what moves an asset to `indexed`;
dependencies before anything paints with a material's textures; promotion last because it reads
what the others wrote. A stage whose model is not installed does nothing and **leaves its assets
queued**.

**Each picture and clip goes through its model once**
([ADR-0043](decisions/ADR-0043-zero-shot-tags-read-the-search-vector.md)). Its zero-shot tags are
scored off the vector its embed stage stored — the same model and tower, and for a clip the same
10 s log-mel window; a picture's vector is SigLIP's one resample of its source, where the tags used
to read a second encode of a 384 px preview. So the tag stages read only a **current** vector of
the zero-shot's own model (`Catalog::current_vectors`: `embedding_dirty` clear), and while a
zero-shot runs, a picture or clip its embed stage still owes a vector waits for it
(`Catalog::tag_queue_after_vectors`) — the idle lane's tag worker trails its embed worker rather
than encoding the same assets beside it. An asset with no current vector and none coming (only
another model's, or an embed that failed) is encoded once by the tag stage, which stores that
vector with the tags. A vector that replaces a different one — new bytes, another model — re-queues
the asset's tags in the same transaction (`EmbeddingRow::retags`). The tag preview is drawn only
for a tagger that captions it (`Tagger::captions`).

**A model change, or a first model install, re-does the library**
([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md), KANBAN R15). A vector is
searchable only by its own model (IDENTIFICATION-AND-SEARCH §5B), and a zero-shot tag is its
model's reading of the vector — so when the idle lane identifies with a space's model the library
was not yet re-queued for (`catalog_meta` `requeued:visual` / `requeued:audio`; at engine start,
or after an install brings the model), or a kick starts with one, the library is walked once: `embedding_dirty` on every
asset of that space with no vector of the loaded model (another model's, or none), `tags_dirty` on
every picture or clip with no zero-shot tag of the current zero-shot model (another model's, or
none — a library tagged by file name before SigLIP was installed). That is all it writes. It walks
5,000 asset ids a transaction (`Catalog::requeue_window`) — the lane one window a working turn, so
the paces above set how fast it goes; a kick all of them before its pass. The stages then do the
work in the focus order, and the tag stage
replaces only its own producers' tags — a person's and an agent's are never touched. A vector of
the new model **replaces** the old model's in its space (`upsert_embeddings`); until it lands, the
old one stays and AI search, which reads only the query model's vectors, simply does not rank that
asset yet. Settings' model row says *re-indexing N assets for this model* while it lasts
(`ModelRow.reindexing`). With auto-identify off the lane walks nothing; the next ✦ of any scope
does. A change of the person's own tagger (an Ollama model, an endpoint) re-queues nothing; a
configured captioning tagger does re-run on the pictures the walk re-queues, since the tag stage is
one unit.

**A stage that fails says so, and writes nothing else**
([ADR-0028](decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md); DATA-MODEL §8.1). An
asset whose bytes cannot be reached, decoded or drawn gets a failure row for that stage — kind
(`unreachable`, `unreadable`, `failed`), a reason, the time — its queue flag stays raised, and the
stage's queue leaves it out until its bytes change, its library is seen again, or the person
retries. No stage stores a zero vector or an empty tag set to get a row off its hands: that is how
a file nobody read came to be `identified`, and how asking again about a clip that had gone bad
deleted its tags. A model with no mesh (an animation clip) is not a failure: the drawing stages
record `nothing_to_draw`, which nothing counts as one (M37). "Looked and found nothing" is still a result — a clip no label fits, an asset the
tagger does not support — and finishes the asset.

**A result is stored only against the content it was computed from.** Every queued job carries its
asset's *content stamp* — the content hash, size and mtime of its primary file — and every
computed vector, tag set and fault carries it back. Before the store phase writes, it asks whether
the asset is still live with that stamp (`Catalog::stamp_is_current`); if a scan has recorded other
bytes meanwhile, or the asset was removed, the result is dropped: nothing is written, the flag the
scan raised stands, and the asset is read again. A slice computed off the writer used to be stored
by asset id alone, which filed the old bytes' vector against the new bytes and cleared the flag
that would have had them embedded (review B7). The check and the write are one turn of the one
writer.

**Scope.** `All`, `Assets(ids)`, `Source(id)` or `Package(id)`. A scope confines *every* stage,
promotion included: a pass asked about three assets measures, embeds, tags and promotes those
three and reports only those as promoted. An explicit empty set is no assets — such a pass reads
and writes nothing. One thing is the library's and not a scope's: the dependency **graph** reconcile
(prefab evidence, the naming heuristic, late binding) reads every source, so a scoped pass harvests
its assets' GUIDs and references and leaves the reconcile to the next library-wide pass whose
dependency queue has run dry.

**Who builds which plan.**

| Caller | Scope | Stages | Budget |
|---|---|---|---|
| ✦ Identify all (`identify_backlog`) | `All` (the focus order — UI-SPEC §3 — puts what is on screen first) | all | 20 s per stage; 64 assets through the tag stage, 48 clips through the audio tag stage; a cloud tag stage by `api_max_per_run` |
| a library's ✦ Appraise (`identify_backlog {library_id}`) | `Assets` — that library's unidentified ids, each flagged first, stage failures kept | all | the same |
| Identify / Re-identify on picked assets, an agent's `identify_asset(ids)` (ENGINE-API §2) | `Assets(ids)`, each flagged first and its stage failures forgotten (§2) | all — an agent's on local models only: never the cloud tagger (§5.1, ADR-0047) | the same |
| the background lane, `auto_identify` off or no model installed | `All` | metrics, dependencies, previews, promote | one second for the whole pass |
| the background lane, `auto_identify` on and a model installed | `All` | all | one second for the inline stages; the model stages are sliced off the writer — 8 and 4 a slice while someone uses the app, 32 while nobody does (below) |

Budgets are tested **before every unit of work**, never per batch
([ADR-0013](decisions/ADR-0013-inference-off-the-writer.md)). A kick's clock is per stage, so one
slow stage cannot take the others' turn. The background slice's clock is for the whole pass: the
stages take it in order, and what is left waits for the next slice. The generic tag stage is bounded
by a count rather than a clock — one unit is a whole model call — and a cloud pass by the user's own
`api_max_per_run` (§5.1).

**Stop and Pause are asked before every asset** (v2 P8 Task 7). A pass run under a job — every
kick is — answers to that job's cancel (Stop) and to the person's pause (`pause_identify`,
ENGINE-API §2): each model stage asks before its next unit and takes one asset at a time, so either
takes effect at the next asset and nothing already stored is lost. A stage the stop reaches before
it starts does not start; the model-free stages are not identification and still run. While paused,
the background lane measures and identifies nothing, and a new kick is refused. The pause is the
session's, in memory: a restart is not paused. The same per-asset step keeps the job's `done` —
the assets of its scope that have no identification work left — moving as the pass does, and feeds
the rate `identify_progress` reports (unknown until there is a basis; ENGINE-API §2).

**Audio belongs to the audio stage.** `tags_dirty` is one flag, and the generic tag queue used to
hold every flagged asset: whichever tagger ran first — one that reads file names, or a vision model
answering "nothing" for a sound — finished the clip, and the audio stage then found nothing queued
(review B5). The generic queue, and the count behind the cloud cost estimate (§5.1), no longer hold
audio at all. A clip stays queued until an audio model tags it; it is not tagged from its file name
in the meantime (its name is still searchable as text).

**The background lane keeps the writer for the cheap ends only.** In one working turn it runs the
model-free stages inline for at most a second, and for each model stage it reads one small slice of
the queue, hands the compute to a worker thread, and stores the result when it comes back — one
slice of each stage in flight at a time (ADR-0013; the audio stages too, since ADR-0026). A kick
runs every stage inline: there the user asked and is watching a bar. The lane never tags through an
endpoint (§5.1).

**The lane has two paces** ([ADR-0042](decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md),
`crate::pace`). *Polite* while someone has asked the app anything in the last 30 s
(`pace::QUIET_AFTER`): one working turn in four quiet seconds, slices of 8 vectors and 4 tag
sets, each run to its end — ADR-0014 as it was. *Brisk* while nobody has: a working turn whenever
the writer has been asked nothing for 50 ms (`pace::BRISK_TICK`), slices of 32, and every brisk
slice asks before each asset whether anyone has asked anything since it began; the first request
stops it there (what it finished is stored, the rest stays queued), and the lane is polite again
from that turn. *Asked anything* is a `/v1` operation the adapter dispatched for the window or an
agent — not a read the window makes only because the change feed said the catalog moved (it says
so, ENGINE-API §1), not the Library's focus report, not the Unity plugin's poll; otherwise the
lane's own writes would slow it. The order is the focus order either way (UI-SPEC §3): the pace
changes how much is done, never what comes first. Every slice, of either pace, also stops for the
person's pause.

**A kick counts its job by the assets each unit finished**, read by primary key
(`Catalog::identify_pending_among`), and squares the count with the backlog once per stage — it
used to count the whole backlog after every unit, 58–103 ms at 100k assets, most of a kick's time
per vector. A slice's vectors are stored in one transaction (`Catalog::upsert_embeddings`).

**A model still inside its package gets no vector preview, and is not asked for one.** Its bytes
have no stable path to key a preview on, so it joins the preview queue when its pack is extracted.
It used to sit in the queue for ever, and every background pass pulled its payload out of the
archive only to skip it (review B3). The stages that *can* work in place — metrics, embeddings,
tags — still pull it, once each.

---

## 3. Per-modality defaults

> **In 1.0** ([ADR-0039](decisions/ADR-0039-release-1-0-scope.md) §7) the table below is the
> target, not the build: one CPU model set — SigLIP 2 **base** (768-d, uint8) and CLAP, through the
> ONNX Runtime with no GPU execution provider (§4) — and tags from SigLIP / CLAP zero-shot, file
> names, and an opt-in endpoint (§5). No WD tagger, YAMNet/PANNs or Whisper; the Ollama tagger
> exists in the engine with no control in Settings. What a user reads about it:
> [MODEL-GUIDE](MODEL-GUIDE.md) and [AI-MODELS-BY-GPU](AI-MODELS-BY-GPU.md), each with an "In 1.0"
> box (KANBAN R17).

| Modality | Embedding (local, always) | Tags (local default / API option) |
|---|---|---|
| **Image / texture** | **SigLIP 2 So400m** (768-d; ViT-B fallback on weak CPUs) | **WD-EVA02-Large-v3** (ONNX, dense multi-label) **+ SigLIP zero-shot** over the controlled/teaching vocab (§2.1) / Ollama VLM caption / OpenAI-compatible vision JSON (opt-in). Textures: embed the **albedo** channel; detect other maps by filename and merge as one material. |
| **Audio** | **LAION-CLAP** (512-d) | **YAMNet/PANNs** event tags + CLAP zero-shot description; **Whisper** only when VAD detects speech / API enriches text tags |
| **3D model** | **multiview render (4–8 views) → SigLIP 2**, mean-pooled & renormalized | **WD tagger + SigLIP zero-shot** on the rendered views (vote/union) + **file-derived structured tags** (poly count, material slots, bone count) / OpenAI-compatible vision on the views (opt-in) |
| **Sprite (animated 2D)** | SigLIP 2 on the composited hero frame (image path) | WD v3 on sampled frames (union) + file-derived technical tags (frame count, fps, dimensions) |
| **Material** | SigLIP 2 on the **albedo** map (upgrade: the lit sphere render once available) | filename/hue map-role heuristics + WD/Claude vision on albedo — same PBR-map caveat as textures |
| **Font** | SigLIP 2 on the rendered **glyph specimen sheet** ([`INGESTION.md`](INGESTION.md) §5) | file-derived metrics (style, weight, glyph coverage) + VLM/Claude on the specimen (e.g. "handwritten", "pixel", "serif") |

### Notes & known limits
- **PBR map channels are invisible to vision models.** Normal/roughness/metallic/ORM maps look like
  noise to CLIP/VLMs → tag the **albedo** only; classify the rest by filename/hue heuristics.
  Tileability is best detected procedurally (edge continuity / FFT), not by a model.
- **3D multiview captures category, not material/topology.** It reliably gives "chair / sword / tree /
  vehicle"; it does **not** capture PBR detail, topology, rig, or interior geometry — read those from
  the file as structured tags.
- **Audio has no direct cloud-audio path in the default provider** — local CLAP/PANNs/Whisper produce
  the description; the API (if enabled) only normalizes/enriches the resulting **text** tags. *In
  1.0 not even that: nothing about a clip reaches the endpoint (§5).*
- **Native-3D similarity upgrade path**: OpenShape (CLIP-aligned 3D embeddings) can later supplement
  multiview for shape-similarity that survives render/texture differences — it drops into the same
  vector space. Served by the optional Python sidecar if added.

---

## 4. Runtimes

| Path | Runtime | Use |
|---|---|---|
| Discrete encoders/taggers (SigLIP 2, WD, CLAP, YAMNet) | **ONNX Runtime via `ort`** (CUDA / DirectML / CPU EPs; **1.0: CPU only**, no EP configured) | Primary local inference; fast, small footprint, no Python |
| Rust-native embeddings | **candle** / `FastEmbed` / `EmbedAnything` | Alternative to ort; pure-Rust single binary |
| Vision-LLM captions | **Ollama** (HTTP): moondream2 (low-VRAM), Llama 3.2-Vision, Qwen-VL | Rich free-form descriptions, offline |
| Speech | **`whisper-rs`** / whisper.cpp | Transcribe detected speech → searchable text + "voice" tag |
| PyTorch-only models (OpenShape, BLIP-2) | optional **Python sidecar** | Only if/when added; off the critical path |
| Online API | HTTPS | Opt-in cloud tagging |

---

## 5. Online API option (opt-in; OpenAI-compatible wire format)

API tagging is **opt-in enrichment, never required** — the local path already tags offline for
free (in 1.0: SigLIP zero-shot on pictures and file names on everything else; the Ollama VLM path
has no control in Settings, §3), so the cloud path exists only to buy better tags when a user wants
to spend for them.

**"OpenAI-compatible" names a wire format, not a vendor account.** The `ApiTagger` speaks the
`POST /chat/completions` + base64 `image_url` shape, so it is provider-agnostic by construction: an
OpenAI account is **never** required, and none of the reachable endpoints are OpenAI's own. One impl
(`base_url` + `api_key` + `model`) talks to whatever server answers that shape — the practical set is
**free tiers** (Google **Gemini Flash**, **Groq**, **OpenRouter** free models), a **local
OpenAI-API server** (LM Studio / llama.cpp / vLLM — zero cost, fully private), and paid vendors only
if the user opts in. The default `base_url` points at Gemini's OpenAI-compatible endpoint (free tier,
no card); a local server URL is a first-class alternative. Claude's native Messages API is a
different request shape and lands later as a second impl behind the same `ApiTagger` trait for users
who specifically want Anthropic.

**Endpoint presets.** Because the raw base_url reads as "insert OpenAI key" to a new user — the
exact opposite of the truth — Settings → CLOUD TAGGING puts a row of **presets** over the ENDPOINT
field: `Local server · Gemini (free) · Groq (free) · OpenRouter` (`openai::PRESETS`, served by
`api_presets`). A click fills the field, and the MODEL field's hint names a sensible kind of vision
model; the field stays editable for any other OpenAI-compatible URL. This is pure client wiring over the same `base_url` the tagger already accepts — no backend or
trait change — and it is the primary lever that makes the free/local paths discoverable. See
[`MODEL-GUIDE.md`](MODEL-GUIDE.md).

> Verify model IDs / pricing / free-tier limits / vision request shape against each provider's
> current docs before relying on them — do not hard-code from memory. The request is a standard
> `POST {base_url}/chat/completions` with the image as a base64 `image_url` content block and the
> shared instruction prefix reused across the batch (prompt-cacheable where the provider supports it).
> For Anthropic specifically, the bundled **`claude-api`** skill is the reference. Cost-sensible
> defaults: a small/flash model for bulk; **scoped runs** (one library, or picked assets — §2) and a
> per-run asset cap keep spend bounded; a Batches path (~50% cost) is a later add.

The provider is abstracted (`ApiTagger`), so Claude-native / others are drop-in alternatives. Audio
has **no cloud path** in any provider (§5, above): it goes through the local CLAP/Whisper
description pre-step regardless, and the API only ever enriches text — in 1.0 not even that: the
generic tag queue the endpoint drains never holds a clip (§2.2), so nothing about one reaches it.

### 5.0 What may leave this machine (v1 plan S10, [ADR-0020](decisions/ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md))

Three separate questions, answered separately:

1. **Where is the endpoint?** The host is parsed out of the URL (`lodestash_ai::endpoint`). Loopback
   literals and the reserved `localhost` name are this machine; everything else is a network someone
   else runs. `https://localhost.example.com/v1` is remote, and the old substring test called it
   local.
2. **Does it bill?** A separate answer (`openai::is_free_endpoint`). A free remote endpoint is still
   remote; a self-hosted server that costs nothing is still the one place bytes go without asking.
3. **May these bytes go there?** `lodestash_app::egress::may_send`, per modality, default off.
   Images — and the pixels derived from models, materials and sprites — need explicit consent
   (`remote_image_bytes`). **Audio bytes never leave**, consent or not, and neither do pixels derived
   from audio: a spectrogram is evidence about the clip, so routing it to a remote model would be the
   prohibition with an extra step. A remote model may receive text about audio, nothing more.

A refusal happens **before any request is built**: the cloud pass stops before it renders a preview,
so a denied modality produces no outbound traffic to observe. Redirects are refused outright — the
request carries the key and the picture, and a `3xx` would hand both to whatever origin the response
names.

### 5.1 Reliability & cost controls

The cloud path is designed for the **free tiers first** (Gemini/Groq/OpenRouter), and free tiers
throttle hard — Gemini free is on the order of ~15 requests/minute. A naive tight-loop drain sprays
429s and silently loses those assets, so the design mandates:

- **Rate-limit backoff + resume.** On `429`/`503` (honour `Retry-After` when present), back off
  exponentially with jitter and retry a bounded number of times; a call that still fails leaves the
  asset **`tags_dirty` = 1** so the next run picks it up. An asset is only cleared once it is actually
  tagged — a drain must never mark a rate-limited asset "done, no tags." (Contrast a media type the
  endpoint cannot look at, which is cleared deliberately to avoid a spin loop. Audio is not such a
  case: it is never in this queue — §2.2.)
- **Attribution survives the fallback.** When the endpoint fails and a local model substitutes, its
  tags are stored under the *local* producer and model, never the failed endpoint's; the SigLIP
  zero-shot proposals always go under their own producer (`ai:siglip-zeroshot`). Before M26 both
  were merged under the endpoint's model id, which is why those rows are now `ai:legacy`.
- **Local fallback on failure.** A hard API error (bad key, exhausted quota, network) falls back to
  the **local Ollama VLM** for that asset when a local model is available; if none is, the asset stays
  dirty and a per-run **failure count** surfaces in the job tray. Either way the asset is never left
  looking complete-with-no-tags — the whole point of `confirmed` vs `identified` (DATA-MODEL §8)
  depends on "untagged" meaning "not yet done," not "silently failed."
  The fallback is the Ollama VLM and nothing else (`local_fallback`, KANBAN R18): **not the file-name
  tagger**, which reads no pixels — before R18 it was the fallback whenever no Ollama model was
  set, so a failed asset was finished with its name's words and, after a hard error (`api_dead`),
  so was the rest of the run, without the endpoint and outside the cap. **Not SigLIP's zero-shot
  either:** its proposals ride with a tagger's result under their own producer, and on their own
  they do not finish an asset the person asked a cloud model about. With no VLM:
  - a **hard error** records a `tags` failure of kind `failed` against that asset (ADR-0028; the
    endpoint's words, the key cut out should the provider echo it) and **ends the run** there — a
    dead key costs one request, not the queue. The asset keeps `tags_dirty`; it leaves the queue
    until the person retries it or re-identifies it, and the Identify screen and the asset's
    APPRAISAL PROBLEMS show why;
  - a **throttle that outlasts its retries** records nothing (it is not the asset's fault): the
    asset stays queued, the run ends, and the next run starts with it.

  In 1.0 Settings offers no Ollama model, so this is every cloud run's behaviour.
- **Connection test + vision preflight.** The CLOUD card exposes a **Test** action that runs the
  tagger against one generated sample image (a 256 px red disc on white, `probe_image` — never one
  of the person's assets) with the tagging prompt, and shows the raw result or the raw error. The
  picture is not the person's bytes, so `remote_image_bytes` is not asked (ADR-0020); its tooltip
  says what goes (`testTitle`). This is the
  single cheapest fix for the #1 failure mode — a wrong base_url, a non-vision model id, or a dead key
  produces *nothing* from a bulk run with no signal. Test surfaces it in one click before any spend or
  any large pass.
- **Budget guard.** Scoped runs (a library, picked assets — §2) already bound *what* is tagged; on top of
  that a **hard per-run asset cap** and, for any **non-free preset**, a pre-run confirm showing
  *N assets ≈ M API calls* (and an est. cost line when the provider's pricing is known) prevent a
  mis-clicked **✦ Identify all** on a paid endpoint from becoming a surprise bill. Free/local presets skip
  the confirm. *N* is the generic tag queue the drain walks — audio is not in it (§2.2) — and when
  it cannot be counted the estimate is an **error**, never `0`: a zero reads as "this run costs
  nothing".
- **Key at rest.** `api_key` is the one secret this local-first app holds; store it in the **OS
  credential store** (Windows Credential Manager) when available, with a plaintext-config fallback so
  the app still works headless. Never logged, never sent anywhere but the chosen endpoint — not to
  the UI either: a Settings read reports only `api_key_configured` (v2 spec §4.5). A Settings write
  replaces the key only when it carries one; an empty key field means *unchanged*, and removing the
  key is the explicit `clear_api_key` ([ADR-0024](decisions/ADR-0024-the-boundary-fails-closed.md)).
  A save and its key change succeed or fail together: a save that fails puts the credential store
  back as it was. Where the key does rest in `config.json` (Linux, macOS, or an unavailable
  credential store) the file is the owner's alone (`0600`; on Windows, the profile's ACL).
- **The cap and the endpoint do not change by omission.** A Settings write that leaves out
  `api_max_per_run` or `api_base_url` keeps the stored value — it never uncaps a run, and never
  points the stored key at a different endpoint. `0` (uncapped) has to be said (ADR-0024).
- **The idle lane never spends money.** A cloud pass is always an explicit, scoped, capped kick —
  the background auto-identify slice does not tag when an API model is configured. Two reasons, and
  either alone is sufficient: a lane that bills an endpoint while the user is not looking is not
  something a budget guard can bound, and the off-writer slice can only reach the generic batch path,
  which cannot drive an image-reading tagger (below).
- **Nor does an agent.** A cloud pass is the person's own kick (`AppraisePlan::may_use_cloud`: the
  plan's origin is the person). An agent's `identify_asset` runs every stage on local models; with
  an API model configured its generic tag stage does nothing and the assets stay queued for the
  person's run, as the idle lane leaves them — an agent never bills the key or sends a picture
  ([ADR-0047](decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md)).
- **A tagger that reads the pixels itself cannot run on the generic batch path.** The two-phase shape
  above means that path never fills `TagInput::image` — the caption carries the picture — so
  `Tagger::needs_image()` marks the taggers that must go through `drain_api_tags` instead, and the
  batch path refuses them rather than storing their emptiness as an answer.

> **The defect this section was written against, made real (2026-09-06).** `OpenAiTagger` never
> overrode `caption()`, and the live drain was the generic one, so the cloud path short-circuited on
> the missing image and returned an empty result **without making a single HTTP request** — which the
> caller then wrote as a finished tagging, clearing `tags_dirty`. Switching on cloud tagging marked
> every asset *done, no tags* and drained the Identify backlog for good. Every mandate above already
> existed; `drain_api_tags` implemented backoff, resume, fallback and the cap, and had **no callers**.
> The fix routes the kick path to that drain, marks the tagger `needs_image()`, and M24 re-queues
> what was swallowed (`DATA-MODEL.md` §13).

---

## 6. Tag taxonomy & human-in-the-loop

**Proposed MCP review (2026-09-10 clarification):** Codex reads current assignments/previews and
vocabulary, runs identification for selected IDs, then assesses assigned tags using trait scope and
usage guidance. Acceptance/rejection is an agent review, not human-confirmed status. Unknown concepts
can become approved traits or taxonomy categories through ENGINE-API §8.5; they cannot silently
create new namespaces. `teach` governs future model candidates, not whether a trait is permitted.
Open, controlled and approved-extension policies are app-selected; rejection of one AI association
does not blacklist a term or suppress future model output. See [MCP-ASSET-ANALYSIS](MCP-ASSET-ANALYSIS.md).

- **Two tiers**: free-form tags (high recall, messy) from WD/VLM/Claude, and a **controlled
  vocabulary** mapped onto them for clean faceting (the "mapping library" — see
  [`DATA-MODEL.md`](DATA-MODEL.md)).
- **Normalize**: lowercase, singularize, strip Booru underscores, apply a synonym/alias map, and
  embed tag strings to auto-cluster near-duplicates.
- **Confidence**: WD/PANNs/YAMNet emit native per-tag probabilities — store the raw score and apply an
  adjustable threshold (~0.35 default). For VLM/Claude, request a confidence per tag in the schema.
- **Corrections**: tags shown as editable confidence chips with accept/reject. Two payoffs —
  corrected tags improve search immediately, and the accept/reject log becomes training data to tune
  thresholds or fine-tune a small local tagger over time.
- **User traits teach the identifier**: traits from the Trait Library
  ([`UI-SPEC.md`](UI-SPEC.md) §9; `tag.is_trait/scope/usage_note/teach`, [`DATA-MODEL.md`](DATA-MODEL.md))
  with `teach=1` are injected into the tagger's candidate vocabulary (and, for VLM/Claude paths, the
  prompt — the `usage_note` is the when-to-apply guidance), scoped per modality — so future scans tag
  with the user's words, not just the model's. Paused traits are excluded but keep existing tags.

---

## 7. Performance (10k–100k assets)

- **GPU is 10–20×** faster than CPU for all these models. Rough GPU budgets: SigLIP-B a few ms/img;
  WD-SwinV2 ~100–150 ms, WD-EVA02-L ~200–300 ms; CLAP tens of ms/clip; 3D dominated by **render time**
  (keep view count small, cache renders).
- **Batch** encoders (32–256/batch) on GPU; decode/resize on worker threads to keep the GPU fed.
- **Idempotent caching**: key every result by `content_hash + model_id + model_version`. Never
  recompute unchanged assets; recompute only on model-version change — which the lane does by
  itself, once per model ([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md),
  §2.2). Persist the ANN index to disk and rebuild incrementally.
- **API bulk**: use the Batches API (~50% off) + prompt caching of the shared instruction prefix.
- 10k images finish in minutes (embeddings) to ~1 hr (heavy tagger + VLM captions) on a single
  consumer GPU; audio is fast; 3D is gated by render time → cache the renders.

---

## 8. Why this serves retrieval

Joint-space embeddings turn natural-language queries ("low-poly stylized rock", "metallic footstep
sfx", "stylized fantasy sword") directly into vector searches over the asset library, and the
controlled-vocabulary mapping makes tag/category filters precise. Together with FTS keyword search and
RRF fusion (see [`DATA-MODEL.md`](DATA-MODEL.md)), this is the identification engine the whole tool is
built around.
