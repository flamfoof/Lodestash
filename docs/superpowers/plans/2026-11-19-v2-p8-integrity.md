# v2 P8 — Integrity and Reconciliation, the Engine Half

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development or
> superpowers:executing-plans. Tasks state interfaces, tests and done criteria (owner's global
> CLAUDE.md §6); they do not script every line.

**Goal:** work that failed is recorded as failed — per asset and stage, with a reason and a time —
is neither retried for ever nor counted as done, can be seen and retried by the person, and
survives a restart. With it: pinned model downloads, a canonical delete fence, three decisions the
P7 API plan left open, and three small defects.

**Architecture:** [v2 spec](../specs/2026-11-16-v2-architecture-design.md) §4.1, §4.6, §12;
[review](../../reviews/2026-11-16-architecture-review.md) R8, B3, B6, B7, B9, B14, B15;
[ADR-0026](../../decisions/ADR-0026-one-appraisal-plan-and-a-stage-owns-its-media.md) ("Not decided
here"), [ADR-0027](../../decisions/ADR-0027-remove-and-delete.md),
[ADR-0024](../../decisions/ADR-0024-the-boundary-fails-closed.md). The three open items are the
closing section of [`2026-11-19-v2-p7-api-ops.md`](2026-11-19-v2-p7-api-ops.md).

**Branch:** `v2/p8-integrity` off `rewrite/v2` at `4ccce0c`. Not pushed. Rust and docs only: no
edit under `web/src/**` or `web/e2e/**` except the regenerated `web/src/api/generated.ts`.

**Out of scope:** the SQL-backed read model, MCP streamable HTTP, and the prose rewrites of
`ARCHITECTURE.md`, `UI-SPEC.md` and `HANDOFF.md`.

## Rules every task follows

- One commit per task, gates green after each: `cargo test --workspace`;
  `cargo clippy --workspace --tests -- -D warnings`; `cargo fmt --all --check`;
  `cargo run -p lodestash-protocol --bin protocol-schema -- --check`; `bun run web:check`;
  `bun run web:test`; `node scripts/check-docs.mjs`; `node scripts/check-board.mjs`.
- **Additions only on the wire.** No field or operation is renamed or removed; a new field on a
  shape the web already builds is optional in the schema. New operations are `Ui` — the agent
  surface, its allow-list and MCP ↔ REST 1:1 do not change.
- A bug's test reproduces the **original symptom** against the old code before the fix lands.
- Tests use temp catalogs and stand-in embedders; none touches the owner's catalog, config,
  keychain, recycle bin, models, network or `engine.json`; a test that could reach out shuts
  `lodestash_ai::outbound` first; none waits over 5 s.
- Each worktree has its own `CARGO_TARGET_DIR` (`CLAUDE.md`, "Trap").

## Review ids — still true at `4ccce0c`?

Checked against the code, not the board (`CLAUDE.md` rule 9).

| Id | Claim | Still true? | Evidence at `4ccce0c` |
|---|---|---|---|
| R8 / B6 | A stage that cannot read its source records the work as finished | **Yes** | A missing file becomes a zero vector with the queue flag cleared (`crates/lodestash-engine/src/appraise/embed.rs`, `compute_visual_embeddings`: "zero vec clears the flag"; `audio.rs`, `compute_audio_embeddings`). An unreadable clip or preview becomes an empty tag set written `ReplaceSource` with `completes_queue` — the producer's earlier tags are deleted (`audio.rs` `compute_audio_tags`, `tag.rs` `compute_tags`, `cloud.rs` "No preview to send"). An unreadable material is `unwrap_or_default()` → no refs → `record_dependencies_with_roles` deletes its edges and clears `deps_dirty` (`deps.rs`). A file that cannot be measured stores empty metrics, clears `metrics_dirty` **and its perceptual hash** (`metrics.rs`) |
| B7 | A result computed off the writer is stored against content that changed meanwhile | **Yes** | `WriterMsg::EmbeddingsDone` / `TagsDone` store by asset id alone; `upsert_embedding` clears `embedding_dirty` and `apply_tag_batch` clears `tags_dirty` whatever a rescan raised in between (`crates/lodestash-core/src/catalog/mod.rs` `upsert_embedding`; `tagbatch.rs` `completes_queue`) |
| B9 | Zero vectors outrank real, negatively scoring matches | **Yes** | `cosine_similarity` answers `0.0` for a zero vector and `knn` / `knn_eligible` keep it as a candidate (`crates/lodestash-core/src/vector.rs`); the stages still write them |
| B3 | The preview queue never drains in-pack models and re-inflates archives | **No — fixed in Task 2.5** | `assets_needing_preview_within` leaves out a model still in its pack; `drain_previews` resolves without pulling; `tests_appraise::an_in_pack_model_is_not_pulled_again_on_every_idle_turn`. **Residual, same shape:** a model whose render *fails* writes no preview row, so it is tried again on every pass — closed here by the preview stage's failure record |
| B14 | The ONNX Runtime and the models download without a checksum from mutable URLs | **Yes** | `crates/lodestash-engine/src/models.rs`: `resolve/main` URLs, a release zip, a `Content-Length` check and nothing else; no read timeout |
| B15 | The delete fence is lexical | **Partly** | The cited file's fence now refuses `..` and an empty root (R.2), and the Delete path refuses an in-pack or workspace file and re-resolves the path on the writer (R.4, ADR-0027). It still compares **spellings**: `under_known_root` is `Path::starts_with` on the path as composed, so a junction or symlink under a library folder that leads out of it passes (`crates/lodestash-engine/src/thumbs.rs`, `writer/mod.rs` `deletable`) |

## Task 1 — A failed stage is recorded, not finished (R8, B6, B9; the B3 residual)

**Decision record:**
[ADR-0028](../../decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md). It retires the *forward-progress* rule — "every stage clears every row it
is handed" — which is how unread work came to be recorded as done.

**Schema — M34** (`DATA-MODEL.md` §2, §8, §13):

```sql
CREATE TABLE asset_stage_failure (
    asset_id  INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    stage     TEXT NOT NULL,   -- metrics | dependencies | preview | audio_embed | audio_tags | visual_embed | tags
    kind      TEXT NOT NULL,   -- unreachable | unreadable | failed
    reason    TEXT NOT NULL,
    attempts  INTEGER NOT NULL DEFAULT 1,
    failed_at INTEGER NOT NULL,
    PRIMARY KEY (asset_id, stage)
) WITHOUT ROWID;
```

and a data step for B9: every all-zero `asset_embedding` row is deleted and its asset's
`embedding_dirty` raised, so the stage looks at it again and this time records why.

**Core** (`crates/lodestash-core/src/catalog/failures.rs`, new): `StageKey`, `FailureKind`,
`StageFailure`; `record_stage_failure`, `clear_stage_failure`, `stage_failures_of`,
`stage_failure_counts`, `list_stage_failures`, `retry_stage_failures(ids, stage)`,
`clear_unreachable_failures(source_id)`. Every appraisal queue leaves out an asset with a failure
row for its stage; the dirty flag **stays raised**, so the work is neither done nor in the queue.

**A failure row goes when** the stage later succeeds; the file's content changes (`record_crawl`);
its pack is extracted (`materialize_in_pack_assets`); the person asks again for that asset
(`flag_identify_assets`) or retries (`retry_stage_failures`); and, for `unreachable` only, when its
library is seen reachable again (`refresh_source_health`, a completed scan). ✦ Identify all does
**not** clear failures — pressing it would otherwise re-run every broken file each time.

**Engine** (`crates/lodestash-engine/src/appraise/`): a `StageFault { kind, reason }`; a job's bytes
are located by a function that says *why not* (`fault.rs`, `resolve.rs`): the library folder, the
file or the package archive is not there → `unreachable`; it is there and cannot be opened,
decoded, or is too large to pull from its pack → `unreadable`; the stage's own machinery produced
nothing → `failed`. `ComputedEmbedding` carries `Result<Vec<f32>, StageFault>`,
`ComputedTags` an optional fault; the store phases record faults instead of writing a zero vector
or an empty set. Metrics, dependencies and previews record the same way and leave what was stored
(facets, perceptual hash, edges, preview) untouched.

**Search** (`crates/lodestash-core/src/vector.rs`): a zero-magnitude or wrong-dimension vector is
not a candidate.

- [x] Tests first, each failing on the old code (`crates/lodestash-engine/src/tests_failures.rs`,
  through the real writer, read back through a `CatalogReader`):
  - *B6, embed:* a picture whose file vanished after the scan is **not** embedded as a zero vector
    with its flag cleared; it has a `visual_embed` failure, `kind: unreachable`, and is still dirty
  - *B6, unreachable:* with the whole library folder gone, the failure is `unreachable`; when the
    folder is back and health is refreshed, the failure is gone and the next pass embeds it
  - *R8, tags:* a clip CLAP tagged, then made unreadable and re-queued, **keeps** its tags
  - *R8, deps:* a material whose file becomes unreadable **keeps** its texture edges
  - *R8, metrics:* an image that becomes unreadable keeps its dimensions and perceptual hash
  - *not retried for ever:* a second and third pass make no further attempt (`attempts` stays 1)
  - *retry:* `retry_stage_failures` clears the row; with the file restored the next pass succeeds
  - *a restart loses nothing:* stop the engine, start another on the same catalog — the failure
    is still there and still out of the queue
  - *B9:* `vector.rs` — a zero vector is not returned ahead of (or at all with) a real match that
    scores below zero; M34 on a catalog holding a zero vector deletes it and re-queues its asset
  - *B3 residual:* a model that cannot be rendered is attempted once, not once per pass
- [x] Core tests for the table, the queue exclusion per stage, and each way a row is cleared
  (`crates/lodestash-core/src/catalog/tests_failures.rs`)
- [x] Docs: ADR-0028; `DATA-MODEL.md` §2, §8.1, §13 (M34), §14; `AI-PIPELINE.md` §2.2; spec §4.6
- [x] Commit `fix(engine): a failed stage is recorded, not finished (R8, B6, B9)`

## Task 2 — A result is stored only against the content it was computed from (B7)

Every queued job carries its asset's **content stamp** — the content hash, size and mtime of its
primary file as one string (`VisualEmbedJob::stamp`), and every computed result carries it back.
The store phase asks the catalog whether the asset is still live with that stamp
(`Catalog::stamp_is_current`) and drops a result that is not: nothing is written, the flag stays
raised, the asset is read again. On the writer thread the check and the write are one turn.

- [x] Tests first (`crates/lodestash-engine/src/appraise/tests.rs`, the three phases driven as
  the idle lane drives them): a slice read before a rescan and landing after it — the file
  changed in between — writes no vector and no tags and leaves the asset queued; the same for an
  asset trashed in between; an unchanged asset's result is stored
- [x] Docs: `AI-PIPELINE.md` §2.2; spec §4.1 "As built"
- [x] Commit `fix(engine): a result is stored only against the content it was read from (B7)`

## Task 3 — The person can see a failure and retry it

**Wire (additive):**

- `AssetDetail.stage_failures: [{stage, kind, reason, attempts, failed_at}]` — absent when none
- `IdentifyProgress.failed_assets` (live assets with any failure) and `.stage_failures:
  [{stage, kind, count}]` — both optional in the schema, always sent
- `stage_failures` — `GET /v1/identify/failures` (`Ui`, read): the rows, newest first, with the
  asset's name; `stage`, `limit` filters
- `retry_failed_stages` — `POST /v1/identify/retry-failed` (`Ui`, write): `{asset_ids}` **or**
  `{all: true}`, optionally one `stage`; neither is `400` (an absent field never widens a write,
  ADR-0024). Answers `WriteAnswer`; the work itself is the next pass's

- [x] Tests through HTTP as the person (`crates/lodestash-api/tests/failures.rs`): a failure shows
  in `asset_detail`, in `identify_progress` and in `stage_failures`; a retry clears it and is read
  back; `{}` is `400`; a bearer caller is refused both operations (the catalog-wide test)
- [x] Docs: `ENGINE-API.md` §2, §3; schema export and `generated.ts` regenerated
- [x] Commit `feat(api): stage failures are visible and retryable`

## Task 4 — Pinned downloads (B14)

Every downloaded file is named by an **immutable** URL (a Hugging Face revision, a release tag) and
pinned by SHA-256 and size (`models.rs` `Pin`). The bytes are hashed as they stream to `.part`; a
file that is not the pinned one is deleted and never renamed into place. A file already present is
checked against its pin before it counts as installed by a download. The ONNX Runtime — code that
is loaded in-process — is pinned twice: the archive, and each DLL taken from it; `ORT_DYLIB_PATH` is
pointed at the managed DLL only when its hash is the pinned one. Requests get connect and read
timeouts. New dependency: `sha2` (`TECH-STACK.md`) — the publishers' digests are SHA-256.

- [x] Tests first, against a listener the test opens on loopback: bytes that are not the pinned
  ones are refused and nothing is installed (today they are installed); the pinned bytes install;
  a present file that is not the pinned one is reported, not trusted and not deleted; a stalled
  server ends in an error within the read timeout
- [x] The pins' provenance (repository revision, where each digest came from) in
  `AI-MODELS-BY-GPU.md` and the commit body
- [x] Commit `fix(engine): model downloads are pinned by digest; the runtime's is off (B14)`

## Task 5 — The delete fence compares real paths (B15)

`deletable` resolves the file and every library folder (`std::fs::canonicalize`) and requires the
resolved file to be under a resolved folder; a path that cannot be resolved is refused. The lexical
test stays as the first gate. Against the Delete path as it is now: the recycle bin (`recycle.rs`),
`confirm_unmoved`, the in-pack and workspace refusals are unchanged.

- [x] Test first: a library folder holding a junction (Windows) or symlink (Unix) to a folder
  outside it — Delete of a file reached through the link is refused, nothing is in the bin, the
  file is where it was; a file really under the folder is still deleted
- [x] Docs: `DATA-MODEL.md` §9
- [x] Commit `fix(engine): the delete fence compares resolved paths (B15)`

## Task 6 — `AssetStats`: materials, sample rate, channels, pixel format

**Schema — M35:** `asset.material_count`, `sample_rate_hz`, `channels` (INTEGER), `pixel_format`
(TEXT), and `metrics_version INTEGER NOT NULL DEFAULT 0`. Typed columns: they can be filtered and
sorted in SQL. `set_metrics` stamps the current version.

**Read where the file is already open:** sample rate and channels from the decoder that reads the
clip's length (`appraise/audio.rs`); pixel format from the image header beside the dimensions
(`lodestash-ingest` `metrics.rs`; a DDS's own format name); material slots from the mesh the
metrics stage already parses.

**Already-indexed assets** are re-measured **by the idle lane only** — a second, lower-priority
queue (`metrics_version` behind, flag clear) the idle plan drains after the dirty one, in the same
second. Not a blocking migration, and not on a kick. A re-measure that fails is a `metrics`
failure like any other.

~~**Not built — what each needs:** `bones` needs a skin read: FBX through `ufbx` (the scene is
parsed, but the parse-once mesh cache keeps geometry only, so the count would cost a second full
parse or a cache format change) and glTF skins, which `three-d-asset` does not surface.
`color_space` needs a per-format reader (PNG `sRGB`/`gAMA`/`iCCP`, JPEG ICC, DDS format suffix) —
`image` exposes the ICC profile bytes but not what they say — and a decision on whether the file's
tag or Unity's `sRGBTexture` import setting is the answer.~~ *Built 2026-11-22 (M39,
[its plan](2026-11-22-v2-p8-bones-colorspace.md)): bones from the FBX skin's clusters and the glTF's own
`skins` JSON, kept beside the cached geometry (`<key>.bones`); the colour space from the `.meta`'s
import setting, never from the pixels.*

- [x] Tests: each metric from a real small file; M35 on a catalog at M34 keeps every row and leaves
  the four null; an idle turn fills them for an asset indexed before; a kick does not re-measure;
  `asset_detail.stats` carries them
- [x] Docs: `DATA-MODEL.md` §2, §13, §14; `ENGINE-API.md` §3; the P7 API plan's item struck
- [x] Commit `feat(engine): four more measured facets, re-measured lazily`

## Task 7 — Identify: pause, resume, throughput, estimate

Pause is the person's, per session, in memory: a restart is *not paused*. While paused no model
stage starts — a running pass stops at its next asset, a new one is refused (`409`), the idle lane
measures but does not identify. An interrupted backlog pass is started again by Resume.

- `pause_identify` — `POST /v1/identify/pause`; `resume_identify` — `POST /v1/identify/resume`
  (`Ui`); both answer `IdentifyProgress`
- `IdentifyProgress.paused`, `.throughput_per_min`, `.eta_seconds` — the last two `null` until
  there is a basis: at least three assets identified over at least ten seconds of unpaused work in
  the last five minutes. `null` is "unknown"; nothing is guessed

- *Added by the lead (2026-11-20) — the web already switches on these names by presence, so
  they are fixed:* `pause_identify`, `resume_identify`, boolean `paused` on `identify_progress`.
  Also in this task: **an identify job is `cancellable: true` and its cancel is real** (Stop —
  the pass ends at its next asset, the job ends `cancelled`), and the job's `total` / `done` move
  **while the pass runs**, per asset rather than per stage
- [x] Tests: the rate meter as a pure function of a clock; a paused engine's idle turn measures
  and embeds nothing; a kick while paused is `409`; resume clears it; a new engine on the same
  catalog is not paused; no estimate before the basis, one after
- [x] Docs: `ENGINE-API.md` §2, §3; `AI-PIPELINE.md` §2.2; the P7 API plan's item struck
- [x] Commit `feat(api): Identify can be paused and resumed, and says how fast it is going`

## Task 8 — Duplicates: *Keep both*

**Schema — M36:** `duplicate_dismissal (kind, member_key, dismissed_at)`, unique on
`(kind, member_key)`; `member_key` is the group's member asset ids, sorted. A new copy joining —
or a member leaving — is a different set, so a different group, shown again.

- *(The web switches on `dismiss_duplicate_group` by presence — the name is fixed.)*
- `dismiss_duplicate_group` — `POST /v1/duplicates/dismiss` `{kind, asset_ids}`: the ids must be
  exactly a current group (`409` otherwise — the group changed since it was shown)
- `restore_duplicate_group` — `POST /v1/duplicates/restore` `{kind, asset_ids}`: the undo
- `duplicate_groups` gains `dismissed`: `hide` (default) | `include` | `only`; each group carries
  `dismissed`. The nav badge and the stats count leave dismissed groups out, like the default list

- [x] Tests: dismiss hides, `only` lists, restore brings back, a third copy re-opens the group,
  a stale set is `409`, the counts follow
- [x] Docs: `DATA-MODEL.md` §5, §13; `ENGINE-API.md` §2, §3; the P7 API plan's item struck
- [x] Commit `feat(api): a duplicate group can be kept, and un-kept`

## Task 8a — What the web's Trash and frame work found (added 2026-11-20)

Six items the lead added after the web agent's Trash and frame work merged (`rewrite/v2` at
`0e9c838`, merged into this branch at a task boundary). Additions only; names stable. One commit
each, the first one first.

- [x] **Safety — the desktop seam under a profile override.** A process started `--serve` or
  `--background` under any `LODESTASH_*` profile override attaches **no** desktop seam:
  `pick_folder`, `pick_file`, `open_external`, `reveal_asset` and `open_asset` answer
  `503 unavailable`, as ENGINE-API says a shell-less app does. A gate run opened real folder
  dialogs on the owner's screen four times. Decide and write down whether plain `--serve` on the
  person's own profile keeps the seam. Test: the override case launches nothing
- [x] **`fixture-catalog` gains two or more assets with files of their own** — loose files in a
  library folder inside the fixture directory — so the app gate can drive Delete end to end into
  the folder bin. The 19 prototype assets stay the default view the contract measures; the plan's
  *As built* note says how
- [x] **Typed answers** for `import_to_project`, `import_staged` and `export_asset` (advisories,
  skip reasons, `job_id`)
- [x] **`UiPrefs` gains the pager's page size; `list_projects` rows gain staged and imported counts**
- [x] **An Identify job reports `total: 0` throughout and is labelled "Identify 1 assets"** — real
  totals, a correct plural
- [x] **Investigate:** with `watch_sources` on, a file dropped into a library folder was not indexed
  within about 25 s. Reproduce in a test with a declared time bound; fix it, or state the real
  latency contract in `INGESTION.md`

## Task 9 — Three small defects

- [x] **Mixed separators.** `abs_path` is composed by `PathBuf::join` of a root and a `/`-separated
  relative path, which on Windows reads `…\moved\sub/pine.png`. One composer joins by component.
  Test: a nested file's `asset_detail.abs_path` holds only the platform's separator, and Delete
  still accepts the path the detail showed
- [x] **`retarget_preview` reads a whole archive on the request thread.** The read moves to a worker;
  the request waits a bounded time and answers `busy` ("still reading — ask again") if it is not
  done; the finished read is kept (by path, size, mtime) so asking again answers. Shape unchanged.
  Test: with a zero wait the first answer is `503 busy`, a later one the count
- [x] **A `scan` job's cancel does not interrupt the walk.** The crawler takes a `keep_going` test and
  asks it at every directory. Test: a cancel raised when the walk enters the second directory
  leaves the later directories unvisited and the catalog unwritten

- [x] Docs: `INGESTION.md` §1; `ENGINE-API.md` §2 (retarget); the P7 API plan's notes corrected
- [x] Commit per defect

## Task 10 — Close-out

- [x] The v2 rewrite plan's P8 outline gets its *As built* note; `KANBAN.md` V2-P8; the spec's
  §4.6 and §12 say what landed; the P7 API plan's "Still open" section is struck through to what
  remains
- [x] `docs-conformance` pass over the branch's diff
- [x] Commit `docs: P8 engine half — as built`

## ~~Needs the owner~~ Decided — where the ONNX Runtime comes from

**Decided 2026-11-23: NuGet** (the first row below), built the same day — *As built*, "The ONNX
Runtime from NuGet". What follows is the write-up the decision was made on.

~~The download is off (Task 4): it refuses with the manual-install steps, and stays that way until
this is decided.~~ `install_runtime` (archive digest, then each DLL's digest, nothing renamed until
all pass) is written and tested, so any option below that has a digest is "fill in `ORT_ARCHIVE`
and `ORT_DLLS`". The runtime is loaded in-process, so whatever is chosen is code the app runs.

| Option | What it is | What it costs |
|---|---|---|
| **NuGet `Microsoft.ML.OnnxRuntime` 1.22.x** | The official package from `api.nuget.org`. Versions 1.22.0 and 1.22.1 exist; a version's bytes cannot be replaced once published, so the flat-container URL is immutable. 1.22.1 (published 2025-07-01) states `packageHashAlgorithm: SHA512` and `packageSize: 121496950` in its catalog entry; `runtimes/win-x64/native/onnxruntime.dll` is 12,416,032 bytes and `onnxruntime_providers_shared.dll` 22,048. (Read 2026-11-21 from the registry's catalog JSON through a summarising fetch — the digest must be copied from the registry again, verbatim, when this is built.) | A 121 MB download for a 12 MB DLL: the package carries every platform. SHA-512, not SHA-256 — `sha2` has it, no new dependency, but the pin type grows a second algorithm. A `.nupkg` is a zip, which `install_runtime` already reads. The package's metadata names no SPDX licence (a deprecated licence URL); the runtime is MIT, and the notice ships with the app either way. Microsoft and NuGet sign the package; verifying those signatures is more work than the digest and is not needed for the pin. |
| **A vendored copy** | The two DLLs (≈12.4 MB for win-x64) checked into the repository, or into the installer, with their SHA-256 in the source. | No download at all, and the digest is fixed at build time. The repository grows by every version kept (Git LFS, or an installer step, to avoid it); each platform needs its own copy; updating ORT becomes a commit; the MIT notice and third-party notices must ship beside it. Distributing Microsoft's binary is allowed by the licence — it is a packaging decision, not a legal blocker. |
| **Manual install only** | What ships now: the app explains where to put `onnxruntime.dll` and uses the file found there. | Nothing to build. Every person who wants local AI does a manual step, and the file is used **as found** — there is nothing to verify it against unless a digest for a known release is pinned anyway (which then needs one of the two sources above to take it from). |



## As built

### The ONNX Runtime from NuGet (2026-11-23, branch `v2/p8-ort-nuget`)

The owner chose NuGet; `download_ort` is on again, through the `install_runtime` path Task 4 built
and tested. **Pinned:** `Microsoft.ML.OnnxRuntime` **1.22.1** — `ort 2.0.0-rc.10` asks for API
22 (`ort_sys::ORT_API_VERSION`), and 1.22.1 is the newest 1.22 the registry lists — at its
flat-container address, 121,496,950 bytes, by the **SHA-512 the registry's catalog entry states**
(copied verbatim, base64, and kept beside its hex so a test holds the two together); then
`runtimes/win-x64/native/onnxruntime.dll` and `onnxruntime_providers_shared.dll` by SHA-256. The
package was downloaded once into a scratch folder outside the repository to compute the DLLs'
digests and confirm their paths, and deleted after. Values and where each came from:
[`AI-MODELS-BY-GPU.md`](../../AI-MODELS-BY-GPU.md), "ONNX Runtime — from NuGet".

- **`Pin` states its algorithm** (`Hash::Sha256` / `Hash::Sha512`; `sha2` has both, no new
  dependency), and a present file is checked in its pin's algorithm.
- **Members are matched by their whole path, not their file name.** Found by the test's
  package-shaped zip: the real package holds an `onnxruntime.dll` for win-arm64 and win-x86 too,
  and the old match by name would take whichever came first (win-arm64 does) and refuse the
  install. A member is also refused if it is longer than its pin, or held twice.
- **A runtime already there** is kept if it is the pinned one (nothing is downloaded; if only one
  DLL is missing, only it is extracted — nothing is renamed over a DLL that may be loaded) and
  otherwise reported and **left alone** (a hand-installed runtime is the person's).
- **Only the person's own profile on win-x64** installs it (`ort_target`): any `LODESTASH_*`
  profile override is refused in `download_ort` itself, not only in `download_model`. Other
  platforms stay refused with the manual steps — the package holds them, but the app builds and
  tests win-x64 only and its runtime path is Windows'; pinning one later is a row in `ORT_DLLS`
  plus the platform's file names.
- The Models row says what the download costs (121 MB, was 70). The web needed no change: no text
  said the download was off.

Tests (`models::tests`, all on loopback): the package pinned by SHA-512 and the DLLs by path and
SHA-256 against a `.nupkg`-shaped zip carrying decoy same-named DLLs for other architectures;
a wrong package not opened; a missing member; a present runtime kept, reported or completed; a
cancel leaving nothing; the shipped pin's shape (flat-container URL of `ORT_VERSION`, 128-hex
SHA-512 equal to the registry's base64, win-x64 members); the profile and platform rule.

**Still not done:** verifying the runtime each time it loads (it is checked when installed).

### Task 10 — close-out (2026-11-21)

The rewrite plan's P8 outline, `KANBAN.md` V2-P8, the spec's §4.6 and §12, and the P7 API plan's
"Still open" section now say what landed. The conformance pass read the branch's diff since
`e4edb45` against ENGINE-API §2–§4, DATA-MODEL §2/§5/§8.1/§13, AI-PIPELINE §2.2, INGESTION §1 and
ADR-0028: every operation added is in both the protocol catalog and ENGINE-API §2 (all `Ui`; the
agent surface, its allow-list and MCP ↔ REST are unchanged); every field added is optional in
the schema; M36 and M37 are in the ledger and backed up first; no doc claim is contradicted.
Gaps it found are below, not fixed here.

**What is left of P8:** the SQL-backed read model (*in progress 2026-11-22,
[its plan](2026-11-22-v2-p8-read-model.md) — `query_assets`, `library_counts`, the Identify
backlog counts and the byte routes are on SQL; its steps 5–8, the other screens' snapshot reads
and the snapshot's deletion, remain*), MCP streamable HTTP (*the transport built 2026-11-22,
[its plan](2026-11-22-v2-p8-mcp-http.md); the app's Settings toggle that runs it, the same day,
[its plan](2026-11-22-v2-p8-mcp-settings.md); the card's per-tool ALLOWED ACTIONS too,
[its plan](2026-11-22-v2-p8-mcp-allowed.md)*), ~~the prose rewrites
(`ARCHITECTURE.md`, `ENGINE-API.md` §1, `UI-SPEC.md` shell sections, `HANDOFF.md`)~~ *(done
2026-11-21, branch `v2/p8-prose`)*, ~~the ONNX
Runtime source (above)~~ *(NuGet, built 2026-11-23, above)*, and ~~two facets (`bones`, `color_space`)~~ *(built 2026-11-22, M39,
[its plan](2026-11-22-v2-p8-bones-colorspace.md))*. For the web: Keep both can send
`asset_ids` beside `{kind, key}` to have a stale group refused; `failed_stages` and the
`failed` filter are there for a card marker and a "failed" view; `throughput_per_min` and
`eta_seconds` are `null` until there is a basis.

### Task 9, third defect — a scan's cancel stops the walk (2026-11-21)

`crawler::crawl_while` asks a `keep_going` test at every directory as the walk enters it (the root
first) and stops at the first "no" — `walkdir` reads a directory only when it descends into it, so
no later directory is read. `scan::crawl_source_while` also asks before each file it hashes, which
is the slow half of a crawl. The scan job passes "not cancelled". Tests:
`crawler::tests::a_walk_told_to_stop_at_a_directory_reads_no_later_one` (three folders, "no" at
the second: one file found, the test asked exactly three times) and
`ops::tests::a_scan_cancelled_mid_walk_reads_no_later_folder_and_writes_nothing` (a real
`add_source` job, cancelled from the walk as it enters the second folder: three directories seen
of five, the job `cancelled`, no library written). As with the retarget defect, neither test could
run against the old code — the seam is what was missing; the old `crawl` then `is_cancelled` order
is in the removed lines.

### Task 9, second defect — `retarget_preview` off the request thread (2026-11-21)

The manifest read moved to a worker (`ops::bridge::ManifestReads`): one read per file, keyed by
path, size and mtime, the last eight kept; the request waits at most two seconds and answers
`busy` otherwise. **Done differently from the plan:** `busy` is `429`, not the `503` the plan's
test line said — `busy` is the engine's existing code for "not done, ask again", and ENGINE-API §4
maps it to 429 for every operation; a new code for one read was not worth it. **The test could not
be run against the old code:** the read was a direct `read_manifest` call with no seam to hold it
open, and a real archive slow enough to measure would be a test of the disk. The test
(`ops::tests::a_retarget_preview_does_not_hold_the_request_while_the_archive_is_read`) injects a
reader that waits for the test's word, so "still reading" is a fact: zero wait answers `busy` at
once, twice, and after the release the count — from one read.

### The card's failure marker, the failed filter, and "nothing to draw" (2026-11-21)

Added by the lead after Task 3. Wire: `AssetSummary.failed_stages` (the stages that failed with an
error, in stage order; absent when none) and `QueryAssetsArgs.failed` (only such assets) — both
optional; `query_assets` is a `Ui` read, so the agent surface is unchanged.

- **The defect behind "nothing to draw".** An FBX with no mesh — every animation clip — does not
  reach the "no geometry" check: the loader refuses it first ("no triangle meshes in file"), and
  the metrics, preview and visual-embed stages each recorded that as `unreadable`. The test
  (`tests_failures::a_model_with_nothing_to_draw_is_recorded_but_not_a_failure`) failed on exactly
  that before the fix. The loader's answer is now a named constant
  (`lodestash_ingest::mesh::NO_MESHES`); the metrics stage measures such a model (no triangles),
  and the drawing stages record a new kind, `nothing_to_draw`, which no count, list, marker,
  filter or retry-all includes. The asset's own `stage_failures` still shows it.
- **M37** rebuilds `asset_stage_failure` (SQLite cannot widen its `CHECK`) and moves the rows the
  old code wrote for such models, by their reasons; the metrics row for that load error is
  dropped so the asset is measured again. `tests_failures::m37_…` covers both spellings and a
  row that must not move.
- **Not changed:** such a model has no vector, so it is never `identified` and stays in
  `remaining`; the estimate leaves it out (`stopped_asset_count`). Whether an animation clip
  should be identifiable by its name and tags alone is a promotion-rule decision (DATA-MODEL §8),
  not taken here.
- Tests: `lodestash-core` `tests_failures::nothing_to_draw_is_recorded_and_counted_nowhere`;
  `lodestash-api/tests/failures.rs` `a_card_marks_its_failed_stages_and_the_library_filters_by_them`.

### Task 8 — Duplicates: *Keep both* (2026-11-21)

M36 (`duplicate_dismissal`, backed up first like every step since M32), two `Ui` writes and two
additive fields: `dismiss_duplicate_group` (`POST /v1/duplicates/dismiss`),
`restore_duplicate_group` (`POST /v1/duplicates/restore`), `DuplicatesArgs.dismissed`
(`hide`|`include`|`only`) and `DuplicateGroup.dismissed`.

- **The input is the web's `{kind, key}`, plus an optional `asset_ids`** — not the plan's
  `{kind, asset_ids}`. `{kind, key}` alone is sound for what it names: the engine finds the group
  as it is *now* by its key and records *that* member set, so the record is always a real group.
  What it cannot catch alone is a copy that joined between the read and the click — the person
  would keep a set that includes a copy they never saw. So `asset_ids` is accepted beside it: when
  sent it must equal the current members, else `409` with the current members in `detail`. The web
  can start sending it with no change here. A key that is no group any more is `409` too.
- **Undo is the app's own**: the dismissal is an `op_log` op (`dismiss_duplicate`), so the answer
  carries an `op_id` and `undo` / `redo` work on it like any other write; `restore_duplicate_group`
  is the explicit un-keep, itself undoable.
- **Counts:** `library_counts.duplicate_groups` and `library_stats.duplicate_groups` count exact
  groups that are not kept. The read model loads the dismissal set with every rebuild
  (`Library::is_dismissed`); a dismissal is a catalog write, so it rebuilds.
- **A member leaving re-opens a group** (it is another set), as the plan says: trashing one of three
  kept copies lists the remaining pair again. Written down in DATA-MODEL §5.
- **Tests:** `lodestash-core` `catalog::dismissals` (the member key, undo/redo/restore) and
  `tests_lifecycle::m36_…` (backup, rows kept); `lodestash-api/tests/stats.rs`
  `a_duplicate_group_can_be_kept_and_un_kept` (hide, `only`/`include`, the badge and Stats count,
  undo/redo, restore, a third copy re-opens, a stale set and an unknown key are `409`, bad
  `kind`/`dismissed` are `400`, a refusal changes nothing).

### Task 7 — Identify: pause, resume, throughput, estimate (2026-11-21)

Two `Ui` writes, `pause_identify` (`POST /v1/identify/pause`) and `resume_identify`
(`POST /v1/identify/resume`), each answering `IdentifyProgress`; `IdentifyProgress.paused`,
`.throughput_per_min` and `.eta_seconds`, optional in the schema and always sent (the last two
`null` = unknown).

- **One control object for a pass** (`appraise::PassCtl`: the job, and the engine's shared
  identify state — `throughput.rs` `IdentifyShared`, which replaced the bare `JobProgress` the
  Identify screen polled). Every model stage asks `stop()` before each unit and reports
  `unit_done` after it; a pass under a job takes **one asset per unit** (the visual stage took
  four, the tag stage sixteen — each unit seconds of inference, computed whole). So Stop and
  Pause land at the next asset, and the job's `done` moves per asset — the per-stage granularity
  Task 8a left is gone. The cloud tag drain answers to it too.
- **Stop is real:** every `identify` and `appraise` job is `cancellable: true`; a cancelled pass
  ends `cancelled` with what it stored kept (`writer::kick_under`).
- **409 for an agent's `identify_asset` too**, not only the person's backlog: the pause is "no
  model stage starts", and an agent pass is one. The agent surface's shape is unchanged.
- **The rate** counts assets leaving a job's pending set as each is stored, and, for the
  background lane (no job), what each idle turn promoted — not both, so nothing is counted twice.
  Pausing and resuming forget it: time paused is not time identification took. The estimate is
  `remaining − failed_assets` at that rate; failed assets wait for the person.
- **Resume restarts an interrupted backlog pass as a new job**, which queues behind the old one on
  the writer if that is still stopping — rather than answering the old job, which is ending.
- **Tests:** `throughput.rs` (the meter against a clock: no basis, a basis, stale, reset, paused);
  `tests_pause.rs` through the real writer (a paused idle turn measures and embeds nothing, and
  embeds once resumed; a kick while paused is refused and a restarted engine is not paused; Stop
  raised from inside the pass leaves one of three pictures embedded and no tags, the job
  `cancelled`; mid-pass the job already counts its two clips done; a pause cuts a backlog pass
  short and resume finishes it); `lodestash-api/tests/identify.rs` the same over HTTP, `409` for
  both kinds of pass.
- **Not built:** the rate before a pass under a job has stored three assets over ten seconds —
  that is "unknown" by design.

### Task 8a, first item — no desktop for a window-less process under an override (2026-11-20)

Done ahead of the other tasks, as asked. `boot::serve` attached the desktop seam in every mode;
it now asks `boot::acts_on_the_desktop(has_window, profile)`: a window, or the person's own
profile. **Decided:** plain `--serve` and `--background` on the person's own profile keep the
seam — the only caller of these `Ui` operations is the person's own session, in their browser on
this machine, where a folder dialog is what they asked for. A window under an override keeps it
too (a developer looking at a fixture catalog). ENGINE-API §1 "Who acts on the desktop".

Proven three ways, none of which opens anything: the decision as a function; an engine served
that way answers `unavailable` to `pick_folder`, `pick_file` and `open_external`; and the real
binary under `--serve` with the sandbox's overrides answers `503 unavailable` to the person's own
session (`crates/lodestash-desktop/tests/serve.rs`). The old behaviour was **not** reproduced by
running it — that is a dialog on the owner's screen; the unconditional `system::attach` in
`boot::serve` is the evidence.

### Task 6 — four more measured facets (2026-11-21)

M35, as planned: `material_count`, `sample_rate_hz`, `channels`, `pixel_format` and
`metrics_version` on `asset`; `AssetStats.materials`, `.sample_rate_hz`, `.channels`,
`.pixel_format` on the wire, each absent when not known.

- **Kept apart from `AssetMetrics`.** The four live in a new `AssetFacts`, read only by the
  per-asset summary (`asset_summaries`), not by the library snapshot: nothing filters or sorts on
  them yet, `AssetMetrics` stays `Copy`, and the five queries that read it by column position
  were not touched. When a filter wants one, it joins the snapshot then.
- **A model's materials without a second parse.** The geometry cache keeps triangles only, so
  the count is written beside it (`<key>.mats`) by the parse that fills the cache. A cache from
  before this costs one more parse of that model, once, in the idle lane.
- **Narrower than the plan in one place, on purpose:** the re-measure queue lists only files on
  this machine. An asset still inside its package is not pulled out of its archive to fill a stat
  (that is review B3's cost, once per asset over a whole library); it joins when the pack is
  extracted. On a library that is mostly in-pack, most assets therefore keep these four unknown
  until then — or until their bytes change, which measures everything.
- **`pixel_format` for a PSD is unknown** (the flattened composite is what is decoded), and for a
  DDS it is the container's format name rather than a channel layout.
- **The four are absent-or-a-value in the schema, never `null`.** The web's own asset model
  already declared them as optional numbers and a string; a nullable schema type (what an
  `Option` gives by default, as the older four have) failed `web:check` against it, so these
  carry `schemars(with = …)`. They were never going to be sent as `null` either way.
- ~~**`bones` and `color_space`: not built.**~~ *Built 2026-11-22 (M39,
  [its plan](2026-11-22-v2-p8-bones-colorspace.md)): glTF skins are read off the file's own JSON, so both
  formats answer; the colour space is Unity's `sRGBTexture` import setting.*

### Task 8a — the watch-latency investigation (2026-11-21)

Two tests with a declared bound (10 s; the watcher's 2 s quiet period and the writer's 1 s idle
tick are why they cannot fit the 5 s rule) in `crates/lodestash-engine/src/tests_watch.rs`.

- **A watching engine indexes a dropped file inside the bound** — about 3–4 s — every time it
  was run. The steady state was not the defect.
- **One defect was found and fixed:** `watch_sources` was read once, when the writer started.
  Switched on in Settings on a running app, nothing was watched until a restart or the next scan.
  The test failed first ("not indexed within 10s"). The writer now applies the setting on its
  idle tick, and arming it rescans the watched libraries once.
- **The reported 25 s is most likely not that defect but the gate's own environment**, and this
  is an inference from the code, not a reproduction of the web agent's run: the fixture catalog
  sets `LODESTASH_NO_PREVIEW_DRAIN=1`, which switches the watch off with the background lane, and
  its config has `watch_sources` off. Under that environment nothing is ever watched, whatever
  Settings says. Left as it is — the hatch is what keeps a hundred gate launches from doing
  background work — and written down: a gate that drops a file calls `rescan_source`.
- **The contract** is now in `INGESTION.md` ("Watching: what is promised, and when").
- **Not built:** the periodic full reconcile DATA-MODEL §6 mentions; a rescan at start-up.
- **A second defect, found a day later by the first test itself.** That test went green and
  then failed about one run in five under the full suite: "not indexed within 10s". It was not
  load. The writer answered a scan and *then* armed the watch, and the test dropped its file the
  moment the scan was answered — between the two, where neither the crawl nor the watcher saw it.
  A real file dropped into a library just as its scan finished had the same fate. The watch is
  now armed before the answer, and every arming is followed by one rescan of the watched
  libraries on the next idle tick. A new test drops the file at once, three times; the engine
  suite then ran green twenty times in a loop.

### Task 8a — the pager's page size, and a project's counts (2026-11-21)

`UiPrefs.page_size` / `UiPrefsPatch.page_size`: stored in the engine's config beside the other
view preferences, 100 until set, kept within 1–500 — the bounds of `query_assets`' `limit`, which
is what it is passed as (the web's own pager may offer a narrower range). `ProjectInfo.staged` and
`.imported` (`Catalog::project_counts`, one grouped query each): live assets in the project's own
tray, and live assets with an import record for it. All three are optional in the schema and
always sent, so shapes the web already builds still fit. `list_projects` is an agent read: its
rows grew by two fields, nothing else about it changed.

### Task 8a — typed answers for import and export (2026-11-21)

The three operations answered `Value`; they now declare `ImportAnswer` (`ImportStarted` — the job
plus `pipeline_mismatch` — or `ImportSkipped`: `job_id: null` and `imported_existing`) and
`ExportJob` (the job with a typed `result`: `ExportResult`, with the `in_pack` / `unreachable`
skip counts). **The bytes did not change**: the engine still builds each body with the one
builder it had (`ImportKickoff::to_json`, `Job::to_wire`) and reads it into the declared type, so
a body that would not fit is an `internal` error rather than a silently different answer. These
are `Agent` operations — the names, paths and the MCP tools' inputs are untouched, and MCP does
not publish output schemas. `get_job_status` still answers the general `JobStatus` (`result` is
any JSON); a client that knows the job is an export reads its `result` as `ExportResult`.

### Task 8a — the fixture catalog's loose files (2026-11-20)

`fixture-catalog <dir> --loose-files` adds a fifth library, `Loose files`, with `Pebble_Loose.png`
and `Chime_Loose.wav` as files of their own under `<dir>/libraries/Loose files/`. **How the 19
stay the default view: a flag.** Without it the fixture is byte-for-byte what it was — 19 assets,
four libraries, the same counts and first page — so every contract state the gate measures is
unchanged; a gate run that drives Delete passes the flag and gets 21. (A separate always-present
library would have changed `library_counts` and the sidebar under every measured state.) With the
flag the printed JSON carries `loose: [{id, name, path}]`; a deleted file lands in
`<dir>/config/recycle-bin`. The builder's test drives `delete_asset_files` on one of them end to
end and finds it in that bin. **For the web agent:** `web/e2e/lib/app.mjs` has to pass the flag
for the run that deletes; this branch does not edit `web/e2e`.

### The intermittent test — an import was answered before it was queued (2026-11-20)

`an_import_run_is_listed_and_undone` (`crates/lodestash-api/tests/bridge.rs`) failed one run in
many at "a queued request". **The cause was in the engine, not the test:** `Engine::set_going`
started a worker thread and returned, and the import's enqueue ran on that thread — so `POST
/v1/import` answered `202` (job `queued`) before the request was in the plugin's queue, and a
poll that followed at once found it empty. A new test asks 200 times and failed on round 0
(`ops::tests::an_import_that_was_answered_is_in_the_queue_when_the_plugin_polls`). The enqueue —
one read and a push — now runs before the answer; every approved job leaves `awaiting_approval`
before `approve_job` returns; the long work (export copy, tag batch) still goes to a worker.
Visible on the wire: the person's import kickoff says `state: "running"`, which is what it is.

The **second, unnamed failure** of the first report did not show again: after the fix the whole
suite ran green eight times in a row (two, then a loop of six). It stopped the run at the 37th
suite, which is where the API crate's suites begin, so it was most likely this same race; that is
an inference — its name was never captured.

### Task 8a — an Identify job counts its assets (2026-11-20)

A pass run under a job (`identify_asset`, `identify_backlog`, the per-card and "all" kicks) now
sets the job's `total` to the assets in its scope that have identification work when it starts
(`Catalog::identify_pending_within`: queued for an embedding or for tags by a stage that has not
failed on them) and brings `done` up to date after each model stage — how many of those have none
left. Labels go through `jobs::counted` ("Identify 1 asset", "Identify 2 assets").

~~**The granularity is a stage, not an asset:** `done` moves four times in a pass, not once per
asset.~~ *Per asset since Task 7.* Per-asset movement needs the stages to report into the job as they go; the Identify
screen's own per-asset counters (`identify_progress.done` / `.total`) are unchanged. With no
embedding model installed, a job ends `done` with `done < total`: those assets still wait for a
model, which is what is true. The test was written with the fix, not before it — the old label
and the never-set total are in the removed lines.

### Task 9, first defect — one separator in a path (2026-11-20)

`crates/lodestash-api/tests/paths.rs` failed first with
`…\lib\sub/deep/pine.png`. `paths::under(root, rel)` joins segment by segment; the read model's
path map and the writer's re-resolve (`current_path`) both use it, so the path the detail shows is
still the path Delete is confirmed with — the test deletes with it. A backslash splits only on
Windows. Not touched: the queue jobs' `disk_path`, composed in SQL with `/` — never shown, and
every reader of it takes either separator.

### Task 4 — pinned downloads (2026-11-20)

The demonstration came first: against the old `fetch_all`, a loopback server's arbitrary bytes
were installed as `m.onnx`. The six model files are now pinned — revision, length, SHA-256 — and
verified while they stream; `AI-MODELS-BY-GPU.md` has the table and where each digest came from.

**Done differently — the ONNX Runtime is not pinned; its download is switched off.** The plan
said the runtime would be pinned twice (archive and DLLs). On 2026-11-20 the archive's URL and
the project's repository both answered `404`, so there was no file to hash and no publisher digest
to copy, and the download was already dead for everyone. Rather than keep an unpinned download of
in-process code, `download_ort` refuses with the manual steps. The verify-and-extract path
(`install_runtime`: archive digest, then each DLL's own digest, nothing renamed until all pass)
is written and tested on a zip the test builds — the test found that a second DLL failing left
the first one's `.part` behind — so re-enabling is filling in `ORT_ARCHIVE` and `ORT_DLLS`.
**Needs a decision:** where the runtime comes from now. NuGet's `Microsoft.ML.OnnxRuntime` 1.22.0
package is a candidate with a publisher digest (the registry states a SHA-512 per package); it is
a different archive and was not examined.

**Not done:** verifying the runtime DLL each time it loads (no digest to verify against; a file
already in the person's profile is used as found), and marking already-installed model files as
verified — they are checked the next time a download is asked for, not at start-up (hashing
412 MB on every launch).

### Task 5 — the delete fence compares real paths (2026-11-20)

Done before Task 4 (which needs the publishers' digests fetched). The test built a junction under
a library folder to a folder outside it and `deletable` let the file through — by its spelling it
*is* under the library. `really_under_a_root` resolves the file and each folder and compares
again; the spelling test stays first. Also covered: a link that stays inside the library, and a
library that was itself added as a link, both still deletable. The test runs at the fence
(`deletable`), where the two existing fence tests are; nothing reaches a bin. The Unix arm
(symlink) compiles only there and was not run.

### Task 3 — the person can see a failure and retry it (2026-11-20)

Two `Ui` operations (`stage_failures`, `retry_failed_stages`), `AssetDetail.stage_failures`
(absent when empty), and `IdentifyProgress.failed_assets` / `.stage_failures`. The refusal is
`400 invalid_argument`, the code every other list operation here answers, not the `422` the plan
first wrote. `stage_failures` carries the totals beside its rows so one read draws a header and a
page. ~~**Not built:** a marker on `AssetSummary` (a card cannot show "failed" without a detail
read) and a `query_assets` filter for failed assets — both are additions a screen can ask for.~~
Built afterwards — see "The card's failure marker" above.

### Task 2 — a result is stored only against the content it was read from (2026-11-20)

Both tests failed first: the old bytes' vector was stored against the changed file and its tags
written. The tests drive read → compute → *rescan* → store on one catalog, which is the order the
idle lane produces across two threads, without a thread to race. A **fault** computed from old
bytes is dropped too — it says nothing about the new ones. A catalog that cannot answer the stamp
question counts as "changed": a second look, never stale work stored as done.

### Task 1 — a failed stage is recorded, not finished (2026-11-20)

All six engine tests failed on the old stage code with the review's symptoms — a 512-float zero
vector stored for a deleted picture, `[]` where a clip's tag and a material's edge had been, a
perceptual hash gone — and the `vector.rs` test ranked the zero vector first (`[1, 3, 2]`).

- **The seven queue queries are one** (`Catalog::stage_queue`, keyed by `StageKey`). They were
  seven copies that each learned scope separately; the failure exclusion would have been the
  eighth thing to keep in step.
- **`unreachable` is "not there", whatever is missing** — the library folder, the file, or the
  archive. The plan first put a missing *file* under `unreadable`; that left a file which came
  back with the same size and mtime failed for good, because nothing about it had changed. Under
  `unreachable` the next recorded scan clears it and the stage looks once more.
- **A zero vector from the embedder is a failure too** (`failed`, "the model produced no vector"):
  an inference error inside `lodestash-ai` degrades to zeros, and that used to be stored.
- **Metrics tells "could not read" from "nothing to measure"** through
  `lodestash_ingest::metrics::try_extract`: a model that fails to parse and a picture that fails
  to decode are failures; a model with no triangles is a measurement.
- **The tag stages:** a fault is "the bytes could not be reached or read". A file that is there
  but that no preview can be made of is still tagged from its name by a tagger that needs no
  picture; the cloud stage, which needs one, records it.
- **Found on the way:** the metrics stage produced a preview as a by-product and swallowed its
  failure, so the preview stage tried the same model again; it records the `preview` failure
  where it sees it.
- **Not built here:** the wire (Task 3) and the content stamp (Task 2). `Op::RetryStageFailures`
  exists on the writer; no operation calls it yet.
