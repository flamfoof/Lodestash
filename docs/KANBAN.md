# Lodestash — Kanban

<!-- check-board: historical -->

> **Cards finished before the B7 cutover (2026-08-07) cite the retired egui shell.**
> `crates/lodestash-ui` was deleted there, so symbols like `ScrollArea::show_rows`,
> `spawn_thumbnails`, `Sink::try_seek` and `fonts.rs` no longer resolve — they are a record of work
> that shipped in a crate that is gone, not a claim about code you can go and read. The live board
> for the Tauri/Svelte app is [`KANBAN-SVELTE.md`](KANBAN-SVELTE.md).
>
> `scripts/check-board.mjs` reads the marker above and reports this file's dead citations as
> warnings rather than failing on them. Deleting the cards would be tidier and would lose the
> history; leaving them unmarked made the checker cry wolf 14 times, which is how a checker stops
> being read.

The working board for building Lodestash. Cards are grouped Backlog → Ready → In Progress → Review →
Done; **move a card across columns as you work it** (per the `CLAUDE.md` rule). Each card names the
design doc that governs it — read that doc before implementing, and update it if the implementation
diverges.

Card tags: **[P0]**–**[P7]** = roadmap phase ([`ROADMAP.md`](ROADMAP.md)) · **[spike]** = decision to
resolve first · **[QoL]** = cross-cutting browser-UX lane (M1.5), layered on Phase 1 ·
**[fable]**/**[opus]** = recommended model tier for the implementing agent — **fable** where the
hard part is judgment (cross-crate architecture, concurrency, migrations/data integrity, thin or
absent spec), **opus** where the spec already made the decisions (build-to-spec). Borderline cards
start on opus and escalate if they stall.

> **Svelte re-write status board:** [`KANBAN-SVELTE.md`](KANBAN-SVELTE.md) — the verified state of
> the desktop shell (Done / Partial / Missing / Built-but-inert / Engine-project), compiled
> 2026-08-07 from a six-way docs-vs-code audit.

---

## ▶ Next up (as of 2026-07-22, after `ab4a063`)

Ordered by what unblocks the most. Each step names the seam it plugs into; the cards themselves
stay where they are below.

**1. P4 — tagging.** The biggest remaining hole: `AssetSummary.tags` is always `[]`, Traits is
blank, `asset_fts.tags_concat` writes `''`, the faceted sidebar has nothing to face on, `confirmed`
is unreachable, and `identified` still means "has an embedding" (DATA-MODEL §8 interim note).
  1. `Tagger` trait beside `Embedder` + a deterministic stub — proves the write path before any model.
  2. Core write path: `upsert_tags`, normalization, a `tags_dirty` drain flag (4th, same shape as M10)
     and the `asset_fts.tags_concat` trigger it finally lets fire.
  3. Local tagger via Ollama VLM (`moondream` / `qwen2.5vl:3b`). This box is AMD + CPU-only ORT —
     budget minutes per hundred assets.
  4. Faceted identification schema fill; tag normalization + confidence.
  5. UI: inspector TRAITS chips, tag filter chips, Traits screen, accept/reject → `confirmed`, and
     `promote_statuses` gains its `asset_tag` condition (retires the §8 divergence).
  6. API tagger (Claude vision, batch + prompt caching) behind the same trait — opt-in per modality.

**2. P5 — the Unity round-trip.** The retrieve half. Job engine + approval gate already carry it.
  1. `register_project` + real `project` rows behind the project switcher.
  2. `/v1/import` + import queue + `import_record` provenance + dup-guard `UNIQUE(asset_id, project_id)`.
  3. Staging tray on the per-project staging collections M5 already added.
  4. UPM C# plugin: handshake → register → browse → selective import with dependencies (the closure
     exists). **Needs a Unity install to verify** — nothing above it does.
  5. MCP per-tool allow-list (UI-SPEC §16) — built (engine 2026-07-27, the card's switches
     2026-11-22, V2-P8).

**3. P1 — viewers.** 3D viewport (spike resolved: three-d on eframe's Glow context) → material
sphere (pairs with the new Materials tab) → sprite/spritesheet playback + font sheet → HDR/EXR
tone-map and channel toggles.

**4. P2 leftovers.** Naming heuristic for non-Unity exports → packages/license harvest (unblocks
`Package.license`/`version` + credits export) → dedup + move/rename detection → Asset Store Library
source → render-pipeline harvest (cheap now that `.mat` files are parsed).

**5. Tests/perf.** Regression corpus, relationship-harvest tests incl. cross-source edges,
`criterion` perf gate.

---

## ✅ Done — Design & spec

- [x] **MCP vocabulary-review plan clarification (2026-09-10)** — [design](MCP-ASSET-ANALYSIS.md),
  ENGINE-API §8.5 and the implementation handoff now include the confirmed Codex host,
  tags/short-description output, existing-tag inspection, identification, vocabulary-guided
  accept/reject review and approved traits/categories. Reviewed as a documentation-only extension;
  checks pass with existing board warnings. Runtime implementation and live asset changes remain deferred.

- [x] **MCP asset-analysis design (2026-09-10)** — [design](MCP-ASSET-ANALYSIS.md), proposed
  ENGINE-API §8 contract, CLAUDE.md guidance and
  [implementation handoff](superpowers/plans/2026-09-10-mcp-asset-analysis.md) completed and
  reviewed for documentation conformance. This checkbox covers planning only. Runtime integration,
  host registration and the ten-model tag-writing pilot remain deferred; task checkboxes in the
  handoff are open. Documentation checks pass; the board checker retains older absence warnings.

- [x] Architecture + language decision ([`ARCHITECTURE.md`](ARCHITECTURE.md))
- [x] Ingestion / formats / viewers, Asset Store cache, archive memory model ([`INGESTION.md`](INGESTION.md))
- [x] AI tagging & embeddings, local↔API abstraction ([`AI-PIPELINE.md`](AI-PIPELINE.md))
- [x] Data model — schema, hybrid search, mapping library, variants/color, projects/imports ([`DATA-MODEL.md`](DATA-MODEL.md))
- [x] Identification & search — faceted schema + 3 search surfaces ([`IDENTIFICATION-AND-SEARCH.md`](IDENTIFICATION-AND-SEARCH.md))
- [x] MCP surface + Unity import round-trip ([`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md))
- [x] Engine API contract ([`ENGINE-API.md`](ENGINE-API.md))
- [x] Design system, icon sprite, living style guide ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md))
- [x] App-icon / favicon set (`design/branding/`)
- [x] AI-models-by-GPU guide ([`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md)) + user guide ([`USER-GUIDE.md`](USER-GUIDE.md))
- [x] Tech stack parts list ([`TECH-STACK.md`](TECH-STACK.md))
- [x] Private repo + design-conformance rule (`CLAUDE.md`)
- [x] **[P0][spike]** Stack choices resolved: `ort`, `axum`, `russimp`, `fpcalc` subprocess → [`TECH-STACK.md`](TECH-STACK.md) §7
- [x] **[P0]** Cargo workspace + crate skeletons (`lodestash-core/ingest/ai/mcp/api/ui/cli`) + `rust-toolchain.toml`, `rustfmt.toml`, `.clippy.toml`, CI workflow
- [x] **[P0]** SQLite (WAL) catalog: base schema + packages + projects/imports + mapping library tables + FTS5 (`asset_fts`) + migrations (M1–M3 via `user_version`) ([`DATA-MODEL.md`](DATA-MODEL.md))
- [x] **[P0]** Folder crawler + magic-byte detection + BLAKE3 hashing + `(size,mtime)` incremental diff ([`INGESTION.md`](INGESTION.md)) — hashing is streaming (constant memory on multi-GB files); `.anim` correctly left unclassified (Unity animation clip, not a sprite)
- [x] **[P0]** Image thumbnailing → on-disk cache (keyed `content_hash`+params, Lanczos3) — UI wired to it via an interim `(path,size,mtime)` key until the catalog provides `content_hash`
- [x] **[P0]** Spec/code review fixes (2026-07-01): background-thread crawl (no UI freeze on large trees, generation-guarded), window-based thumbnail texture eviction (bounded VRAM at 50k+), selection preserved by entry across filter/sort changes, M4 migration (`asset.rating`, `package.pipeline`, `project.pipeline` — [`DATA-MODEL.md`](DATA-MODEL.md) §12)
- [x] UI functional spec (2026-07-15): [`UI-SPEC.md`](UI-SPEC.md) — all screens/overlays specced from the design prototype and normalized against the owning docs; 11 prototype↔spec conflicts resolved (sidebar replaces nav rail, per-project staging, MCP permission groups, 7-type taxonomy, unresolved-dependency rows, trait columns on `tag`, import batches + undo) with deltas applied to DESIGN-GUIDELINES / DATA-MODEL / ENGINE-API / MCP-AND-ENGINES / AI-PIPELINE / README; plus the **Vocabulary screen** (Traits + Mapping tabs, UI-SPEC §9) and the **M5 migration ledger** ([`DATA-MODEL.md`](DATA-MODEL.md) §13 — exact DDL + data steps vs the shipped M1–M4 schema)
- [x] Design icon set imported + reconciled (2026-07-15): 35 SVGs + `icons.svg` sprite + Glyph Catalog in `docs/design/`; added missing `ls-type-sprite`/`ls-type-font`; [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §5 synced to reality (stroke 1.8, baked token hex, shipped/planned id split)
- [x] Spec review additions (2026-07-01): `find_similar`/`identify_asset`/`suggest_tags`/`cancel_job` on both planes ([`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2, [`ENGINE-API.md`](ENGINE-API.md) §2), `pipeline_mismatch` import advisory ([`ENGINE-API.md`](ENGINE-API.md) §5.4), sprite/material/font embedding rows ([`AI-PIPELINE.md`](AI-PIPELINE.md) §3), ratings + pipeline in the query grammar ([`IDENTIFICATION-AND-SEARCH.md`](IDENTIFICATION-AND-SEARCH.md) §6), SQLite single-writer rule ([`ARCHITECTURE.md`](ARCHITECTURE.md) §5)

---

## ▶ Ready — Phase 0: Foundations (walking skeleton)

- [x] **[P0]** egui/eframe shell (dark JRPG theme); responsive thumbnail grid with image textures + typed placeholders; name search ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md)). **Renderer: Glow (OpenGL)** — wgpu caused resize jitter from swap-chain reconfiguration on Windows ([`TECH-STACK.md`](TECH-STACK.md) §7)
- [x] **[P0]** Exit: point at a folder of images → searchable-by-name grid ✅ **M0 Walking Skeleton complete**
- [x] **[P0]** Media-type category tab bar (All / 3D Models / Audio / Images / Textures / Materials / Fonts / Sprites) — in-memory filter, precursor to P3 faceted sidebar. *Materials split out (2026-07-22)*: materials used to ride along inside the Models bucket; they became their own tab once the dependency graph made them something you reach **for** — a material is what carries an export's textures (DATA-MODEL §10). The buckets still partition the unchanged 7-value enum (unit-tested: every `media_type` lands in exactly one tab). Verified in the app: **149 materials**, every card badged with its outbound links. UI-SPEC §0.3 updated to five tabs
- [x] **[P0]** Async thumbnail loading — rayon + `std::sync::mpsc` channel; **demand-based** with **viewport-proportional windows**: thumbnails spawn for ~2x the visible grid (half a viewport of lookahead each side) and stay resident for 1.5x the viewport above/below; everything further shows the typed placeholder and evicts (bounded VRAM). UI fills textures as they arrive; main thread polls via `request_repaint_after` while pending (no repaint from worker threads — avoids resize double-frames)
- [x] **[P0]** Library persistence — `AppConfig` JSON at OS config dir; remembers last opened root and reopens it on startup; precursor to P2 full `import_source` catalog

---

## ▶ Ready — UI-SPEC shell alignment

> Bring the running app in line with [`UI-SPEC.md`](UI-SPEC.md) (the prototype-faithfulness gaps,
> highest impact first). Build to spec; divergences go back into the doc.

- [x] **[QoL]** Bundle Cinzel / Inter / JetBrains Mono into egui `FontDefinitions` (display / body / mono roles per [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §3; offline invariant — no runtime fetch). Biggest single fidelity win ([`UI-SPEC.md`](UI-SPEC.md) §0) — `fonts.rs`: Inter → Proportional, JetBrains Mono → Monospace, Cinzel → named `display` family (`fonts::display(size)` helper; wordmark uses it); OFL licenses bundled beside the TTFs
- [x] **[QoL]** Sidebar per [`UI-SPEC.md`](UI-SPEC.md) §0.2 — replaces the icon nav rail: 9 labeled destinations + warn badges, STATUS facet group, LIBRARIES facet group (absorbs the library pill tabs; §0.3 updated), dashed + Add source; Library row = reset-to-everything. Unbuilt destinations render the §12 stub screen. STATUS is a real single-select (`StatusFilter`); pre-catalog everything folds into Unidentified, so Identified/Confirmed match nothing until the catalog lands
- [x] **[QoL]** Top bar per [`UI-SPEC.md`](UI-SPEC.md) §0.1 — logo diamond + Cinzel wordmark, Tags/AI segmented search (Tags live with mode-colored focus border; AI stub until P4 — query doesn't live-filter, inline "arrives with P4" note), health meter (read 0-identified until the P3 status flow landed; live since), project chip (stub popover: engine projects register via the P5 bridge), AI-profile pill (`✦ local` → Settings); background radial gradients (§0, baked 128px radial sprites). Search moved out of the toolbar; File menu kept (functional, additive to spec)
- [x] **[P2]** M5 migration ([`DATA-MODEL.md`](DATA-MODEL.md) §13) — per-project staging trays + legacy-tray data step (reassign to active project, else delete), `import_record.batch_id` + `legacy-<project>-<time>` backfill, `tag` trait columns, `asset_relationship` (final form), `import_source.blacklist` + `Catalog::adopt_config_blacklists` (app-driven one-time config import). Migrations now each run in their own transaction; 5 new tests incl. a v4-fixture path exercising the data steps
- [x] **[QoL]** Library result-header row per [`UI-SPEC.md`](UI-SPEC.md) §2 — result label (`N assets · <library>`), sort select + direction, hint text (hidden < 1200px), ⚑ Filters / density / view toggle consolidated right; Unidentified nudge banner (session-dismissable, links to Identify). Pack/collection filter chips deferred to P2 packages / P3 collections (nothing can activate them pre-catalog; §2 annotated)
- [x] **[QoL]** **[opus]** **4-bucket type tab row** ([`UI-SPEC.md`](UI-SPEC.md) §0.3, FEATURES.md §0.2) — shipped (2026-07-20): `Category` collapsed to four buckets (All · Models · Sounds · Images) over the **unchanged 7-value `media_type` enum** (Models = model_3d+material, Sounds = audio, Images = image+texture+sprite+font, in `Category::matches`); rendered as the prototype's **bordered chips in the top bar** next to search (not a separate row), active = bucket-color border+text. Enum unchanged (data-model invariant)

---

## 📋 Backlog

### Phase 1 — View everything
> Batched as tracking issue [#29](https://github.com/flamfoof/Lodestash/issues/29) (build order: image → audio → 3D → 2D-extras → metadata; one PR per checkbox).

- [ ] **[P1]** **[fable]** 3D viewport + normalize→glTF cache (Assimp/FBX2glTF) — **spike resolved** ([`TECH-STACK.md`](TECH-STACK.md) §7): three-d 0.18 shares eframe's Glow context (`from_gl_context` + egui `PaintCallback`, glow-0.14 lockstep — upgrade the pair together). *Viewport slice shipped* (`viewport3d.rs`): Quick Look renders glTF/GLB/OBJ in an orbit viewport (left-drag orbit, right/middle-drag pan, scroll dolly, double-click reframe; auto-framed from mesh AABB; ambient + key + fill lights; background parse thread → UI-thread GPU upload, staleness-guarded, buffers freed on close; mirrors the image-viewer lifecycle). *FBX slice shipped* (`mesh.rs` via ufbx — see TECH-STACK §7): FBX flattens to world-space triangle soup feeding the same viewport, with **albedo textures** (embedded blobs, declared paths, or basename lookup against same-package extracted images; decoded through the shared `raster::decode` seam, ≤4k, bottom-up rows so raw FBX UVs sample correctly). *Parse-once mesh cache shipped (2026-07-26)* — the "normalize→glTF cache" from this card, built as a normalized **MeshData binary** (`mesh::load_cached` → `cache_dir/mesh/<key>.msh`, key = `(path,size,mtime)`), **not glTF**: internally only `MeshData` is consumed, so a direct binary skips a glTF-writer dependency **and** a parse-back round-trip; textures aren't cached (thumbnails/embeddings render untextured base-colour, and the textured Quick Look viewport keeps its own uncached `load_meshes` path). The win is cross-consumer: the metrics drain (every scan) parses each FBX for tri-count **through the cache**, so browse-time thumbnail generation reads it instead of re-parsing — which is what removes the browse CPU spike (parsing is the cost, not the raster; GPU wouldn't help — TECH-STACK §7). Manual binary format is bounds-checked (a corrupt/old entry silently re-parses); tested (encode/decode round-trip + cache-served-over-reparse, mutation-checked). *Embedding multiview wired (2026-07-26)* — `embed_model_multiview` loads through `load_cached` too, so identify reuses the geometry the scan/thumbnails already parsed. The **Quick Look viewport is deliberately left uncached**: it needs textures (the cache is geometry-only) and it opens one asset at a time on a user action, so it is not a spike — re-parsing one FBX for a deliberate open is fine, and reattaching textures to cached geometry would add complexity for no perf win. *Low-poly preview proxies shipped (2026-08-01)* — the parse-once cache made previews cheap to *load*; this makes them cheap to *render and store*. `lodestash_ingest::decimate` collapses `MeshData` onto a uniform voxel grid (binary-searching the grid resolution for the finest grid inside the budget, averaging each cell's members, dropping degenerate + duplicate triangles), and `mesh::load_preview_cached` caches the result as `cache_dir/mesh/<key>-<budget>.lod` on the same `(path,size,mtime)` key **plus a budget tag** — without the tag, raising on-screen quality would keep serving the coarse proxy for every cached model. It then deletes the staging `.msh`, which is where the disk win comes from (ceiling, `ponytail:`-noted: a re-scan re-parses the source). Budget is a **ratio clamped to a floor and ceiling** (`decimate::Budget`, wired to `PreviewQuality::proxy_budget()` — Low 2%/[300,1500], Medium 5%/[600,4000], High 12%/[1200,12000]) because a bare ratio leaves a 500k-tri hull heavy and erases a 400-tri prop, while a bare fixed count spends the same budget on both. Grid/list thumbnails (`thumb::render_model_thumb`) and the **multiview embedding** (`embed_model_multiview`) both render the proxy — SigLIP reads silhouette, which decimation preserves, and sharing the artifact keeps one cached mesh per file rather than two. **`metrics::triangle_count` deliberately stays on `load_cached`**: the `triangles` facet must be the source count, not the proxy's. Measured on a real 31,869-tri character: **1,026 tris, 3,361 KB → 38 KB of cache (88×)**, and the rendered proxy was eyeballed beside the full render — pose, silhouette, hair, skirt and weapon all intact. Verified: 7 unit tests (tri-count drop, AABB preserved within tolerance, no NaN/degenerate verts, index bounds, budget split across meshes, clamp at both ends), with **both** the target-count guard and the source clamp mutation-checked; `probe_proxy_render` is the ignored visual/footprint probe. *Remaining*: offscreen turntable pre-renders (next card)
- [x] **[P1]** **[opus]** Audio: `symphonia` decode + `rodio` playback + waveform — shipped (2026-07-19, `audio.rs`): Quick Look audio branch mirrors the image/3D viewer lifecycle — waveform decodes on a worker thread (`rodio` bundles symphonia; wav/flac/vorbis/mp3), playback via a `rodio` `Sink` on the UI thread. Peak waveform (256 bars, played portion in the sound token + gold playhead), **▶/⏸ transport**, `mm:ss / mm:ss` readout, **click-to-seek** (`Sink::try_seek`), and sample-rate/channels stat facets (DESIGN-GUIDELINES §7). `AudioPlayer::new()` returns None on headless (no device); buffers free on Quick Look close. Tests: `fmt_time`, synthetic-WAV waveform decode. *Deferred*: Chromaprint audio fingerprint (dedup card), offscreen waveform thumbnails ([fable] P1 card)
- [ ] **[P1]** **[opus]** Image/texture viewer: `image`+`image_dds`+`psd`; ~~HDR/EXR tone-map~~ (built 2026-12-01, R4: extended Reinhard in `raster.rs`); channel toggles; **pixel-perfect NN** — *first slice shipped*: Quick Look is a real viewer for image/texture/sprite (full-detail decode on a load thread with the grid thumb as stand-in, >8k sources downscaled to the GPU cap, pixels+texture freed on close); scroll-zoom around the cursor, drag-pan, double-click/Fit/1:1, **pixel-perfect NN toggle** (sampler re-upload), dimensions + zoom readout; Enter=open wired (§0.4). *DDS/PSD shipped*: one shared decode seam (`raster::decode` — `image` formats + TGA, BCn/DDS via `image_dds`, flattened PSD via `psd`) feeds both thumbnails and the viewer, so format support can't diverge. Remaining: HDR/EXR tone-map, channel toggles
- [~] **[P1]** **[opus]** Animated sprite/spritesheet playback; **material sphere** preview; **font** glyph-sheet — *material sphere shipped (2026-07-23)*: 207 materials stopped being flat `MAT` placeholders. `lodestash_ingest::material` builds a UV sphere and renders it through the **existing** CPU rasteriser (`render3d`), so there is no second renderer and no GPU context — the same reason model thumbnails work on worker threads. The texture comes from the **dependency graph**: `Catalog::material_albedo_paths` turns each material's resolved `uses_texture` edge into a file path, which is the first thing P2's graph pays for outside export. Lowest-id edge wins (a Unity `.mat` writes the albedo binding before normal/emissive, so insertion order beats a name heuristic); a material with no resolved texture still gets a neutral ball. UVs are longitude/latitude rather than the material's own mapping — a tiling texture has no correct projection onto a ball, and a shader ball is a preview, not a claim about mapping. The albedo is part of the cache key, so swapping it cannot serve the old ball. `generate_texture` now dispatches on a `ThumbKind` (raster / audio / material) instead of an `is_audio` bool, and a material whose texture resolves later drops its stale thumbnail on the next catalog sync. Verified by looking: the rendered PNGs were eyeballed (flat ball shaded, texture visibly wrapped, corners transparent) and then in the running app — `Textured_Walls_01` wears its stone, `Waterflow_01` its blue. Tests cover the sphere's geometry (every vertex on the radius, normals radial, indices in range), that a textured ball reads as its texture while an untextured one stays neutral, and that the ball is shaded rather than a flat disc. *Remaining*: sprite/spritesheet playback, font glyph-sheet (*the Quick Look material view shipped 2026-07-30*: a material opens as an **orbit-able shader ball** in the 3D viewport — `viewport3d::load_material` builds a `material::uv_sphere` wearing the dependency-graph albedo (`Catalog::material_albedo_paths`, decoded to an `AlbedoTex`) through the existing flattened-mesh upload path; falls back to the static thumbnail when no GL viewport. Render is eyeball-verified only)
- [~] **[P1]** **[fable]** Offscreen 3D thumbnails; audio waveform thumbnails; metadata extraction (technical facets) — *3D thumbnails shipped (2026-07-21)*: 3D assets show a real rendered preview in the grid instead of a typed placeholder. Cost almost nothing because `render3d` (built for P3 multiview embedding) is exactly the engine this card needed: `thumb::generate` dispatches on extension — `mesh::load_any` (FBX/OBJ/glTF/GLB) → one 3/4 hero view → same cache key, same PNG contract, so the UI call site is unchanged and `needs_thumbnail` just gained `Model3d`. Rendered on a **transparent** background (`render_views_on`) so the dark grid card shows through — the light studio backdrop that suits the encoder would be loud in the grid. CPU rasteriser ⇒ no GL context, so it runs on the existing thumbnail worker threads. Tested (geometry drawn, corners transparent, cache hit on regenerate) and eyeballed composited on the card colour. *Audio waveform thumbnails shipped (2026-07-21)*: audio cards show a peak waveform instead of the ♪ placeholder ([`INGESTION.md`](INGESTION.md) §6 "Audio → waveform PNG", §5 Audio). `thumb::generate_waveform` owns the cache key + drawing (`draw_waveform`: centre-mirrored 2 px bars, 1 px gaps, sound-token aqua on a **transparent** background so the card shows through; silence still draws a centre line), and takes the peaks as a closure so the decode only runs on a cache miss. The decode itself stays in `lodestash-ui::audio::load_waveform` — the same function the Quick Look player uses, so `lodestash-ingest` gains no audio dependency and the two can't diverge. `needs_thumbnail` gained `Audio`. Tested (amplitude shape, transparent corner, bar gaps, cache hit skips the decode) and the PNG was eyeballed composited on the card colour. *Metadata extraction shipped (2026-07-21)*: `asset` gained the technical facets (`tri_count`/`width_px`/`height_px`/`duration_ms`) behind a `metrics_dirty` queue flag — M9, [`DATA-MODEL.md`](DATA-MODEL.md) §14 — drained on the persist thread after every scan (`drain_metrics`), unconditionally, since a measurement must not depend on the AI stack being installed. Extractors: `lodestash_ingest::metrics` (triangles via the same `mesh::load_any` the renders use; dimensions header-only via `image_dimensions`, falling back to the shared decode seam for DDS/PSD/TGA) and `rodio`'s `total_duration` in the UI for audio. Facets ride through hydrate/read-back into `AssetEntry`, show as **Dimensions / Triangles / Duration** rows in the inspector (absent = unknown, never 0), and light up the ⚑ Filters **Triangles** chips, which were disabled placeholders until now. The parser reads the new facets too: *"under 5k tris"*, *"over 20k polys"*, *"under 2 seconds"*, *"under 500ms"* become `tris`/`duration_ms` ranges ([`IDENTIFICATION-AND-SEARCH.md`](IDENTIFICATION-AND-SEARCH.md) §6) — the unit word picks the range, which is what stops *"5k tris"* reading as 5 kilobytes. An asset with no measurement never satisfies a numeric range (unknown is not small).

### Phase 1.5 — Browser QoL (M1.5)
> Cross-cutting asset-browser UX layered on M1 — the plumbing that makes the viewer feel like a real
> tool. Cards marked *(design exists)* are already specced in
> [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7/§9 (build to spec); the rest were added to §7 in the
> same change as this lane.

- [x] **[QoL]** Grid virtualization — `ScrollArea::show_rows`, build only visible rows (fixes the non-virtualized M0 grid; required at 10k–100k) ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7) *(design exists)*
- [x] **[QoL]** Asset detail / inspector pane — preview + stat block + traits + provenance/license + actions ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7, [`DATA-MODEL.md`](DATA-MODEL.md) §9) *(design exists)* — scaffold: click-to-select, right-side panel (name/type/size/path/mtime), keyboard nav (arrows), Space=Quick Look overlay, Esc=dismiss; traits/provenance/actions wired in when catalog is connected
- [x] **[QoL]** Multi-select (click/Ctrl/Shift/marquee/Ctrl-A) + right-click context menu (Reveal, Open with, Copy path, Stage, Import, Tag, Trash) — the selection primitive P7 batch-ops needs ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7) — shipped: entry-stable `selected` set + lead + shift anchor; Ctrl toggles, Shift ranges, Ctrl-A selects the current filter, Esc clears, keyboard nav collapses to the lead; gold border + ✓ overlay on selected cards, "N selected" in the top bar; selection follows the filter (pruned on rebuild). Context menu: Quick Look / Reveal in Explorer (with `/select`) / Open with default app / Copy path (whole selection, newline-joined); Open + Stage/Import/collection/tags/re-identify/find-similar/Trash render disabled with tooltips until P1/P3–P5 backends exist. *Deferred*: marquee drag (needs a drag layer over the virtualized rows — revisit with the list view)
- [x] **[QoL]** View/sort toolbar — sort (name/date/size/type ±) · thumbnail-size zoom slider; persist in config ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7). Design-batch update (design/README.md §2–3): zoom slider → **Compact/Cozy/Large grid-size selector** (drives the same persisted `thumb_size`); added a **⚑ Filters** button + count badge opening a **content-filter popover** (Trait / Triangles / **File-size**), with an **S/M/L/XL size badge** on every card. Filter predicate + `size_tier_of` are pure & unit-tested. Trait chips shown disabled until P4 tagging; **Triangles chips are live** since the M9 metrics drain (card above); File-size fully works.
- [~] **[QoL]** **Split `app.rs`** (was ~15k lines) — *in progress 2026-07-26.* Established pattern: a child module `src/app/<name>.rs` declared `mod <name>;` in app.rs reaches app's private types/consts/sibling functions via `use super::*` (children see parents' privates), the moved free functions are `pub(super)`, and app.rs re-globs them (`use <name>::*`) so call sites stay unqualified — **no visibility churn on app's own items**. **Do the whole move (extract + delete + `mod` decl) in one atomic shell command**, because a second agent lane edits app.rs concurrently and a multi-step line-surgery races it (learned the hard way — mid-move edits corrupted the boundaries twice). **Atomic-move upgrade**: raw line numbers drift between shell calls under the concurrent lane, so each move is computed **by content** (find the block's start fn/enum + brace-match its end) inside one Python one-shot that also writes the module, deletes the block, and adds the `mod` decl — one filesystem transaction, no window for a racing edit. *Shipped (2026-07-26)*: `app::drains` (embedder loaders + metrics/deps/embedding/tag/promote drains + job-resolve helpers, 713), `app::persist` (crawl-record builders + scan/package catalog persistence, 364), `app::thumbs` (ThumbKind + generate_texture + needs_thumbnail + under_known_root + ensure_in_pack_scratch, 136), `app::grid` (name_key/type_key/sort_indices/folder_children/grid_columns/lookahead_window/keep_range/thumb_inflight_cap, 184). app.rs **15149 → 13776**. *Remaining clusters*: the UI free-fn widgets (`settings_card`/`sidebar_*`/`quick_look_content`/`thumbnail_grid`/`asset_list`/`empty_state`/onboarding — higher conflict, do when the tree is quiet; note `build_pack_dir_tree`/`ancestors_expanded`/`seed_expanded` are still in app.rs near the top and could join `app::grid`). The `impl LodestashApp` methods can split the same way (child-module `impl` blocks) but are the highest-churn, last.
- [x] **[QoL]** **Thumbnail-generation throttle** (2026-07-26) — the demand-based windowing (P0, line above) bounds *which* thumbnails generate but not *how many at once*, so a folder of 3D/material assets fired one heavy job per visible card onto the whole rayon pool and pegged every core, starving the UI (a real spike, user-reported browsing `Assets/Artificer/Demo/…/packing crate.fbx`). `spawn_thumbnails` now holds in-flight (`pending_thumbs`) below `thumb_inflight_cap()` = half the cores; the rest retry next frame (the visible window is recomputed each frame, so nothing is dropped). Serves INGESTION §6's "keeps large libraries responsive" intent, which had no concurrency cap. **Why CPU, not GPU:** the cost is the CPU-side **parse** (`mesh::load_any` via ufbx for FBX; `image` decode for textures/materials), which GPU can't accelerate — GPU only speeds rasterization, already cheap at 256 px. And the worker-thread render can't touch eframe's UI-thread-bound Glow context (TECH-STACK §7): a GPU path would need a headless context/`wgpu` device *and* still be parse-bound, so it buys little. The deeper win is the already-listed **normalize→glTF cache** (P1, "feeds thumbnails too") — parse once, reuse — not GPU. Thumbnails are also PNG-cached (`content_hash`), so generation is one-time per asset regardless.
- [x] **[QoL]** Grid pagination ([`UI-SPEC.md`](UI-SPEC.md) §2 "Pagination") — thumbnail views render one page of the filtered result at a time: bottom pager bar (`‹ Prev · Page x/y · Next ›`) + assets-per-page selector (50 default / 75 / 100 / Custom 10–1000, persisted `view.page_size`); only the current page spawns thumbnail decodes, page flips evict the old page's textures, keyboard nav follows the selection across pages. The future list view stays a single virtualized scroll (rows are cheap)
- [x] **[QoL]** Browse views — **Flat / Folders** toggle (persisted) · Folders = breadcrumb + folder tiles + direct-child assets, Backspace = up, subtree search · **Library filter** dropdown + inspector "Library" row when >1 source ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7 "Browse views") — pre-catalog scaffold over scan roots; re-points at `import_source` in P2
- [ ] **[QoL]** **[opus]** OS drag-out (asset → Unity/Explorer/DCC) + drag-in to ingest (drop overlay) ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7, [`INGESTION.md`](INGESTION.md) §1)
- [x] **[QoL]** Keyboard nav + **Quick Look** (arrows · Space=peek · Enter=open · Del=trash) ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §9) — scaffolded with inspector pane above; **Del=trash shipped** with the Trash card below; Enter=open still waits on the P1 viewers
- [x] **[QoL]** **[fable]** Activity / jobs panel — shipped (2026-07-19, `jobs.rs`): bottom **job tray** (gold progress bar, spinner when total unknown, ✕ cooperative cancel, brief ✓ flash) + **bottom-right toasts** (3px intent accent, ~3.2s) per [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7 / UI-SPEC §18. Wired: scans (cancel = generation bump, results discarded), full extractions (byte-accurate; cancel stops the reader via the progress callback's new `-> bool`), surgical extractions (indeterminate, not cancellable mid-payload), catalog-persist failures (danger toast). Workers share an `Arc<JobProgress>` (atomics only); rows start/finish on the UI thread in `receive_*` — no locking. *Deferred*: persist/hydrate job rows (sub-second ops), the aggregate header meter (single-digit job counts), arcane-tinted AI jobs until P4 — the real prioritised job engine arrives with identify runs
- [ ] **[QoL]** **[fable]** Undo/redo for catalog mutations (tag/collection/mapping/trash); ingest + imports excluded ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7)
- [x] **[QoL]** Trash & restore — surface `asset.deleted_at`; "remove from library" vs explicit "delete from disk" ([`DATA-MODEL.md`](DATA-MODEL.md) §8, [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7) — shipped: `Catalog::set_trashed` soft delete + read-back `trashed` flag on every entry; Del key and the context menu's now-enabled "Move to Trash" act on the selection (optimistic flip, writer thread, counts refresh); trashed entries leave the grid/folders/tabs everywhere; Trash screen de-stubbed (UI-SPEC §7 zebra rows: type diamond · name · library · size · ↩ Restore, ⊘ empty state); sidebar Trash badge shows the count. *Deferred*: confirm-before-Trash toggle (§11.6, needs the Settings backend), explicit delete-from-disk danger modal
- [ ] **[QoL]** **[opus]** Sources manager — add/remove/rescan/toggle-watch multiple `import_source` roots + recent libraries (extends M0 persistence) ([`DATA-MODEL.md`](DATA-MODEL.md) §1, [`INGESTION.md`](INGESTION.md) §2) *(`LibraryProject` + named-save persistence done; a "Sources" panel now lists each source's absolute path with Remove/Reveal-in-Explorer, `+ Add source`, and the app-data locations (config.json, thumbnail cache) with Reveal — opened by clicking the project detail label in the top bar. A top-bar **File** menu switches between saved projects (current one checkmarked) and shows the current project's location(s). Still missing: rescan, toggle-watch, per-source asset counts/last-scanned time, Asset Store cache add, a proper recent-libraries submenu, and its own Settings/Preferences screen — those need the catalog + job engine.)*
- [~] **[QoL]** **[opus]** Settings / Preferences — Library, Appearance (density §4), AI provider, Storage (caches + **archive-workspace size cap & retention days** + clear actions), Engine (export path/port) ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7). **In progress** (design/README.md §5): added a left **nav rail** (Library ⊞ / Settings ⚙; the Library glyph resets to All libraries + clears filters, design §4) and a scrollable **Settings screen**. *Functional*: **File-size labels** editor (editable boundaries + cap, preview track, reset; drives the badge/filter), **On-screen (grid) quality** (Low/Med/High → thumbnail render px; Quick Look stays full-detail), **First-run** toggle (`skip_onboarding`), and the **per-source blacklist** (§5.1): expandable folder/asset exclusion chips per source (⊘ folder = WARNING / ⊘ asset = DANGER, ✕ to remove), persisted (`LibraryProject.blacklist`, interim for `import_source.blacklist`) and **honoured by the crawler** (folder subtrees pruned, assets dropped; non-destructive) — shared `Exclude` type in `lodestash-core`, unit-tested (matching + crawl + config); docs updated ([`DATA-MODEL.md`](DATA-MODEL.md) §1, [`INGESTION.md`](INGESTION.md) §1). Plus the **first-run onboarding overlay** (§1): a centred "Point it at your hoard" modal over the dimmed library (gold dashed drop well + Open folder, quick-open of saved libraries/recents, "Don't show this next time" bound to the same `skip_onboarding` flag as the Settings toggle; suppressed on launch when set). *Scaffold cards (backends not built)*: **AI identify profile** ([`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md)), **MCP** enable/allow-list ([`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2, keep MCP↔REST 1:1), **Storage caps**, **Engine bridge**.
- [~] **[QoL]** **Favourites** — star on the card, `F` on the selection, ⚑ Filters ▸ FAVOURITES chip ([`DATA-MODEL.md`](DATA-MODEL.md) §12) — **M12** adds `asset.favorite` + a partial index. A pin, deliberately *not* a rating: "find this again" and "how good is it" are different questions, and folding them together would make every 5-star asset a favourite by accident. Catalog-only (the file is never touched) and the pin survives the Trash, so restoring an asset brings it back. Toggling is optimistic locally then written on the writer thread like every other mutation; an asset with no catalog row toasts instead of silently doing nothing. The set is read per catalog sync (`favorite_ids`) beside the tag and edge sets rather than living on `AssetEntry`, which also kept the diff out of the concurrently-edited grid plumbing. Unit-tested both sides: storage (independent of rating, hidden while trashed, restored intact) and the filter predicate. *Design landed after the first cut (2026-07-23, Claude Design bundle `design_handoff_settings_and_library`)* and the shipped UI diverges from it in four ways, all still **to do**: the marker is a **☆/★ star in `GOLD` top-right of the thumbnail** (left of the ⤢ affordance, on a `BG`-75% tile) — not a heart in `DANGER` top-left; the filter is a **★ Favorites toolbar toggle with a gold count pill** left of ⚑ Filters — not a section inside the Filters popover; toggling should toast *"★ Added to Favorites"* / *"Removed from Favorites"*; and there is a **Favorites screen, second in the nav**, with a starred count and a "Nothing starred yet → Browse Library" empty state. **Favorites screen shipped 2026-07-30** (`Screen::Favorites`, 2nd in `NAV`, star SVG, gold accent): reuses the library grid via `on_grid()` (grid keyboard nav / view toolbar / inspector / pager all key off it) with a hard favourites filter in `rebuild_cache`, plus the ☆ "Nothing starred yet → Browse Library" empty state (FEATURES §4.7). The star/gold/top-right marker and the ★ toolbar toggle already match the reconciled design. Storage (`asset.favorite`, M12) unaffected. Docs reconciled: FEATURES.md §0.1/§0.3/§1.1/§1.3/§1.4/§4.7, UI-SPEC, DATA-MODEL §12.
- [ ] **[QoL]** **[opus]** Tag manager — rename/merge/delete library-wide + color/nesting + autocomplete ([`DATA-MODEL.md`](DATA-MODEL.md) §2)
- [x] **[QoL]** Ratings — 1–5 stars on grid card + inspector (keys 1–5), rating filter chip + sort key ([`DATA-MODEL.md`](DATA-MODEL.md) §12); schema column shipped in M4 — shipped: `Catalog::set_rating` + rating carried through every read path (hydrate, read-back, scan carry-over); keys 1–5 rate the selection (same value toggles clear), inspector star row (click-to-set/clear), ★n gold badge on rated cards, RATING ★n+ min-chips in the ⚑ Filters popover, and a Rating sort key (unrated sorts as 0)
- [ ] **[QoL]** **[opus]** Duplicate-review queue — grouped keep/merge/trash, never auto-delete ([`DATA-MODEL.md`](DATA-MODEL.md) §5, [`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7)
- [ ] **[QoL]** **[opus]** Asset **list-row view** — the view toggle's table mode: 32px zebra rows, sortable columns, type icon + stats + status gem ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §7 "Asset list row") *(design exists; grid/folders shipped, list missing)*
- [x] **[P3]** **[opus]** **Library health meter** — "8,420 / 10,000 Identified" thin gold bar in the top bar; the backlog-as-quest affordance ([`DESIGN-GUIDELINES.md`](DESIGN-GUIDELINES.md) §6) — the widget shipped with the top bar and read 0/N until the status flow landed; with `promote_statuses` (below) it reads catalog truth. Verified on this machine's library: **2067 / 2274 Identified**, sidebar STATUS Unidentified 207 / Identified 2067 / Confirmed 0

### Phase 2 — Unity ingestion (primary input)
- [x] **[P2]** **Catalog write path (keystone)** — the UI persists every finished scan into the SQLite catalog ([`DATA-MODEL.md`](DATA-MODEL.md) §2, §6): `upsert_import_source` (find-or-create by `root_path`) + `record_crawl` (asset + asset_file rows, status `discovered`, incremental by `(size,mtime)` — unchanged rows untouched, changed rows marked `embedding_dirty`) + `status_counts_for_sources`; write-behind on a dedicated thread (the only writer — ARCHITECTURE §5 single-writer rule, `busy_timeout` added), generation-guarded, catalog at `<data dir>/Lodestash/catalog.db`. `Catalog::adopt_config_blacklists` now actually runs (M5 one-time config import). Health meter + sidebar STATUS counts read catalog truth once the persist lands. *Read path (first slice) shipped*: after every persist the UI reads back per-source `rel_path → (asset id, status)` maps and attaches them to the in-memory entries — entries now carry catalog identity, the STATUS facet is a real per-asset match (`StatusFilter::matches`, unit-tested), and the inspector shows a colored Status row. *Startup hydrate shipped*: on open the grid populates **instantly from the catalog** (`entries_for_source`, no disk walk — verified: 1.6k entries before the crawl lands) while the crawl reconciles in the background; ScanDone supersedes and carries catalog identity over so trashed/identified state never flashes; files gone from disk get `asset_file.missing=1` (`reconcile_missing` — metadata preserved, hidden from hydrate/grid, unflagged when they return). *Remaining*: in-session sort/search still in memory (full SQL grid when P3 FTS5 lands); crawler still reads the config blacklist; unclassified files **no longer stay grid-only** — a file whose extension maps to no `media_type` (`.url`, `.pdf`, `.txt`, `.prefab`, `.cs`) is dropped by the crawl instead of shown, since the catalog could never hold it and the grid-only ghost had no status, no facets, no embedding and was invisible to every agent operation; the grid total now matches the catalog (**1728**, was 3768 with the ghosts). Prefabs are still *read* for the dependency graph, just not listed. Cost: a genuine asset with an unrecognised extension is dropped too — widen `detect::by_extension` rather than re-admitting everything (INGESTION §3); cross-session rehydration of extracted-package entries needs the workspace path or content hash stored at extraction persist
- [x] **[P2]** `.unitypackage` untar (pure Rust) + `.meta` parse (GUID/type/**labels**); archive memory model (stream-once → manifest → LRU workspace **with retention**: size-cap-then-age eviction, keep-recent window default 7 days, persists across sessions — [`INGESTION.md`](INGESTION.md) §2) — `unitypackage.rs`: `read_manifest` (browse pass, `asset` payload size from the tar header only, never buffered) + `extract_to_workspace` (ingest pass, content-addressed by BLAKE3, idempotent by hash) + `parse_meta` (GUID/importer/labels); `workspace.rs`: pure `plan_eviction` (size-cap-then-age, retention window). UI now wires the crawl→manifest→extract path end to end: a `.unitypackage` found while crawling resolves its manifest on the background crawl thread and shows as a "Packages found" bar entry instead of an opaque file card; render-pipeline-variant wrappers (nested `.unitypackage` payloads, e.g. URP/Built-in) get a variant picker defaulting to URP (`nested_package_candidates`/`preferred_variant_index`); clicking Extract runs the (possibly two-level, for wrappers) extraction on a background thread and merges the results into the grid, namespaced under the package's display name so Folders view groups them by origin. Verified end to end against a real ~1GB wrapper package (551 extracted assets) plus a synthetic two-level regression test. *Deferred*: wiring into the job engine/catalog (no `package`/`asset` DB rows written yet — that's the "Packages model" card below), the persisted touch-log driving `plan_eviction`'s `last_touched` in a real run, and Settings UI for cap/retention days.
- [ ] **[P2]** **[opus]** **Asset Store Library** source: multi-root discovery (`ASSETSTORE_CACHE_PATH`→default→custom) + first-run validation; browse-without-unpack; batch unpack+ingest; watch — *lib layer shipped* (`asset_store.rs`: `candidate_roots` env-override→per-OS default, `is_asset_store_cache` cheap validation, `browse` publisher/category/name from the cache tree without unpacking; 4 tests). *Packages screen shipped* (UI-SPEC §4 de-stubbed): discovery + validation on open, custom cache roots persisted (`AppConfig.asset_store_roots`, validated on add with inline error), publisher→pack listing with counts/sizes, per-root "Use as library source" (pipes into the normal crawl→pending-package flow), per-pack Extract/extracting/✓ states reusing the existing extraction machinery. *Batch unpack shipped (2026-07-21)*: per-pack tick boxes + an all/none toggle per publisher, an **▶ Extract selected (N)** bar that queues them and unpacks **one at a time** (`extract_queue`, pumped each frame once nothing is extracting) — each pack still gets its own job-tray row and ✕, and the bar's Cancel queue drops only the not-yet-started packs. Packs whose cache root isn't a library source yet stay ticked and are reported rather than silently skipped (`split_extractable`, unit-tested). Sequential by choice: extraction is a gzip stream-through plus a catalog persist, so parallel runs mostly contend on disk. *Pack rows part-shipped (2026-07-21)*: an extracted pack's row now shows `N assets` + an amber `N unid` count and a **Browse →** that jumps to the Library filtered to that pack (`LibraryFilter::Package`, which already existed for the sidebar facet); the Unity Assets screen gained the same Browse →. Counts come off the in-memory entries (they carry their pack name), so no catalog round-trip and trashed rows are excluded — `package_asset_counts` is a free function and unit-tested. A pack extracted in an *earlier* session has no in-memory entries, so its row falls back to the `asset_count` the catalog recorded at extraction (`list_packages`, keyed by cache path) and reads `✓ N assets`; Browse → still needs entries, since that is what it filters. *Watch shipped (2026-07-21)*: `lodestash_ingest::watch` wraps `notify` with a 1 s debounce (a pack landing in a cache root is hundreds of events) and the app rescans on the signal — but only while the library is **idle** (no scan, persist or extraction running, nothing selected, Quick Look closed), because a rescan rebuilds the entry list, and never more often than once every 30 s so a chatty tree (a Unity project writing `Library/`) can't cause a rescan loop. Settings ▸ **Sources ▸ Watch sources for changes** toggles it (`AppConfig.watch_sources`, default on); a platform that can't start a watcher degrades to manual rescan rather than an error. Debounce is unit- and mutation-checked. *◉ Stats shipped (2026-07-21)*: the pack-stats modal ([`UI-SPEC.md`](UI-SPEC.md) §15) opens from either pack list — 4 tiles (assets / on disk / triangles / unidentified, amber when > 0), per-type CONTENTS rows heaviest-type-first, HEAVIEST IN PACK top 3, and a **Browse <pack> in Library →** footer; triangles read `—` when nothing in the pack is measured rather than 0, and TAGS shows the spec's empty state until P4 tagging exists. `pack_stats` is a pure function over the entries and is unit-tested. **This card is done apart from per-source watch pausing**, which belongs to the Sources-manager card
- [ ] **[P2]** **[fable]** Python sidecar (UnityPy) spawn-on-demand: compiled bundles / native blobs; texture/audio decode
- [~] **[P2]** **[fable]** Packages model + license/attribution harvest; dedup (BLAKE3 + pHash/Chromaprint) + move/rename detection — *metadata harvest shipped (2026-07-23)*: `unitypackage::read_package_meta` pulls the pack's own `.icon.png` (every Asset Store pack has one — 16-35 KB, verified across the real cache), any embedded UPM `package.json` (`version`/`displayName`/`license`), and any bundled licence file, identified by its **body** rather than its title since a file headed "License" says nothing. Targeted second pass with an early exit, run at extraction rather than browse: a 20 GB pack must not be re-inflated to fill in a version string nobody asked to see. `Catalog::set_package_metadata` only ever fills blanks (`COALESCE`), so a later browse that knows less cannot erase what an ingest found, and the Asset Store EULA is applied by **origin** — a pack under the store cache tree — only where the pack itself is silent. Icons land in the thumb cache keyed by package path, ready for the Unity Assets screen. `PackageListing` gained `version`/`license`. — *model slice shipped* (DATA-MODEL §7): browse-only `package` rows persisted whenever the Packages screen scans a cache (`asset_store_library` source + publisher/category/name/path, `asset_count`/`unpacked_at` NULL); extraction persists the package row, its extracted assets as catalog rows carrying `asset.package_id`, and the unpack stamp (`mark_package_unpacked`); project-wide status counts read back after each package sync. *M6 slice shipped (2026-07-17)*: `asset_file.workspace_rel` + `package_entry` (payload tar-offsets from the browse pass), surgical `extract_at_offsets` skip-scan extractor (tested byte-identical vs full extraction), extracted-pack **rehydration across sessions** behind the Storage "Keep extracted packs cached" toggle (default off), and extracted entries surviving rescans. *Surgical UI shipped (2026-07-18)*: locators captured at browse (`PendingPackage.entries`) and persisted as `package_entry` rows with every package persist; pending-packages bar gained **Browse** (manifest list + checkboxes) and **Extract selected** (skip-scan `extract_at_offsets`; card survives partial pulls). *Cross-session surgical extraction shipped (2026-07-24)*: `Catalog::list_package_entries` reads a pack's persisted manifest locators back (path-ordered), and the Unity Assets row's **Open →** rebuilds a browsable pending card from them — so a pack indexed in an earlier session can be picked-and-extracted without re-reading its archive or re-crawling its folder. *Extended (2026-07-24)*: the two cases that used to refuse now work. A pack the catalog knows only by name (a browse-only row from the Packages scan — 87 of the 88 rows here) reads its manifest **on demand**, off-thread with a job-tray row, and writes the locators back, so every later Open → is a catalog read. And a pack that lies outside every library source now opens too: browse and preview are read-only, so only *extraction* needs a source row to persist into, and it says so at that point (`NO_SOURCE`). Before this, Open → toasted "add its folder as a library source" for nearly every pack in the list. Verified on the real library: `Scene Switcher Pro`, which had no recorded locators, opened to a 6-entry tree and left 9 `package_entry` rows behind with real offsets. A rehydrated card offers pick-and-extract only — the render-pipeline-variant chooser needs the ingest-side manifest types, so a wrapper pack still wants a re-scan (`ponytail:` comment names it). Remaining: license/attribution harvest, `content_hash` + update detection, dedup + move/rename
- [~] **[P2]** **[fable]** **Unity Assets destination** (new 10th nav destination, FEATURES.md §5 / UI-SPEC §0.2) — `Screen::Unity` variant + nav row (unicode cube stand-in for `ls-unitypackage`), distinct from Packages (§4.1 aggregate view). *Shipped (2026-07-19)*: **M7 migration** (`package.pinned`, `Catalog::set_package_pinned` + `list_packages` → `PackageListing`, round-trip tested) and the screen's package **listing + Add-to-Library pin/unpin** (optimistic flip + detached single-row write; listing lazily reloads after each catalog sync). *Open → shipped (2026-07-24)*: the §5.3 landing row gained **Open →**, which rehydrates the pack's contents list from the catalog's `package_entry` locators (`Catalog::list_package_entries`) and drops it into the existing pick-and-extract bar — the first half of §5.4, and the thing that makes a pack's contents retrievable in a session that never crawled it. *File tree shipped (2026-07-24)*: the browse list is grouped by in-archive folder (`PendingPackage::folders`, mutation-checked) with a per-folder picked/total count and All/None, a type-coloured dot per row (`detect::by_extension` → `theme::media_type_color`; a *dot* because the bundled fonts render per-type glyphs as tofu — the §15 trap), and leaf filenames rather than repeated full paths. Groups default open only when a pack has ≤8 folders; this one has ~40, so it opens tidy. The bar grows to 360px while browsing and is drag-resizable — a tree in an 80px strip is not a tree. Verified on the real pack: 1135 pickable entries across its folders, opened from the catalog with no crawl. *Preview shipped (2026-07-24)*: clicking a filename in the contents tree pulls **that one payload** out of the archive (same `extract_at_offsets` skip-scan, one locator wide) into an OS-temp scratch dir and opens it in a **Preview** window — no catalog row, no grid entry, no workspace write, which is what §5.4 means by previewing in place. The window is `quick_look_content`, the same renderer the grid's Quick Look uses, so image pan/zoom/pixel-perfect, the 3D viewport and the audio transport all come for free; the viewers are keyed on a `PEEK_ENTRY_IDX` sentinel since no grid row backs a peek, and `ensure_viewer_loaded` yields the stack while a peek is open — without that it frees the texture on the next frame and the load lands stale (found by looking, not by reasoning: the panel rendered its IMG placeholder). Script/prefab/material peeks state their type; those viewers don't exist yet. Verified by looking: `TS_Noise_Texture_1A.png` peeked straight out of the pack renders its 1024×1024 noise. *Durable pin shipped (2026-07-24)*: startup hydration now rehydrates a package's extracted entries when the pack is **pinned**, not only when the global "cache extracted packs" toggle is on (`cache_extracted || r.pinned`) — the pin is the user calling it a library, and a library that disappears on restart isn't one. Unpinning pulls the pack's assets back out of the grid and resets the filter to All if that library was active (§5.5); the catalog rows stay, since this is membership, not deletion. **Found and fixed underneath it**: package persist paired the record list with the *file* list positionally to fill `asset_file.workspace_rel`, but `crawl_records` drops unclassified files — so every location after the first dropped file was mis-assigned. `crawl_records_in_workspace` resolves the location in the same pass that builds the record; unit-tested and mutation-checked against exactly that shift. **Not yet verified end to end on this machine**: the 546 already-extracted rows here have NULL `workspace_rel` (written before the fix), so a pinned rehydrate needs a fresh extraction to demonstrate. *Import dialog shipped (2026-07-24, §5.2)*: **+ Import packages…** picks a folder, scans it off-thread for `.unitypackage` files (`crawler::crawl` + the existing extension test — no new walk code), and lists them **grouped by the folder that holds them**, which in an Asset Store cache is the publisher/category tree. Ticking packs and pressing **Import as libraries (N)** writes an `import_source` for the picked folder plus one **pinned** `package` row per pack — nothing copied, nothing unpacked, and the contents are read on the first Open →. Publisher/category are read off those two path levels only where the layout actually has them (unit-tested: two levels, one level, flat, and a path outside the root). Verified by looking: the dialog over the real cache lists its publishers with per-group counts and the footer's disabled-until-selected import button. *Remaining on §5*: the **content-derived category badge + landing filter tabs shipped 2026-07-30** (§5.3: All/3D/Materials/Audio/2D from a pack's dominant catalogued media type — `dominant_category`/`package_categories`, mutation-checked; browse-only = Unknown; the design's Code/UI tabs aren't content-derivable, FEATURES §5.3 reconciled) — **still open:** the per-pack **override dropdown** (needs a stored category) and the **§5.2 import-dialog tabs** (unscanned candidates); the "N older versions · newest shown" disclosure; **§5.6's duplicate `⧉` flag shipped 2026-07-29** (import dialog flags a candidate whose normalized name matches an already-indexed pack — per-row note + non-blocking toast; `duplicate_pack_name` unit- + mutation-checked; name-only, content hashing is the future refinement) and pack rows carry **↻ Sync**; the sidebar facet's **`✕` remove affordance shipped 2026-07-29** (each LIBRARIES package facet row carries an ✕ that unpins via `set_package_pinned(false)` — evaluated before the row click; the browse-header **✓ In Libraries · remove** toggle remains the other path); and the import *write* path is unexercised in the running app (a folder pick can't be driven headlessly) though its catalog calls are covered by core tests. ([`DATA-MODEL.md`](DATA-MODEL.md) §7)
- [x] **[P2]** **[fable]** **In-pack assets — analyze without extracting** ([`DATA-MODEL.md`](DATA-MODEL.md) §7 "In-pack assets" / M14, [`INGESTION.md`](INGESTION.md) §2, FEATURES.md §5) — make a user-imported pack a **first-class library without unpacking it**, and identify its contents **in place**. *Steps 1–7 shipped 2026-07-25 (see HANDOFF §2). **Step 8 shipped 2026-07-25**: extraction demoted to materialize — `persist_package_to_catalog` records the pack's `package_entry` locators, then `Catalog::materialize_in_pack_assets` fills `workspace_rel` on the **already-minted** in-pack rows (matched by `package_entry.pathname`, recovered from the extracted record's `display_name/<pathname>` rel_path) instead of `record_crawl` inserting a parallel set — so a materialized file resolves *extracted* (fast on-disk) and no longer shadows itself. `record_crawl` now runs only for the leftover files with no in-pack row (a pack extracted without ever being analyzed — `extract_whole_pack`'s empty-`entries` large-pack path), preserving old behavior there. Core test `materialize_fills_workspace_rel_on_minted_rows_no_shadow` (mutation-checked); asserts the row flips in_pack→extracted, keeps its locator, and total rows are unchanged. **Not exercised in the running app** (a folder pick / Extract click can't be driven headlessly), and packs extracted under the old code keep their pre-existing parallel rows — a fresh extract of an analyzed pack demonstrates. **Step 4 (in-pack grid thumbnails) shipped 2026-07-25**: `ensure_in_pack_scratch` pulls the payload once to a stable `inpack/<key>.<ext>` cache file and thumbnails it (images/models/audio-waveform), reused across runs; gated on archive size (`IN_PACK_THUMB_MAX_BYTES` 256 MB) because a per-file gzip pull inflates to the payload offset — on the real 21.9 GB "Total Music Collection" that pegged the CPU (user-reported), so a big pack keeps the placeholder until extracted. ponytail: batch the page into one `extract_at_offsets` skip-scan to lift the cap. Unit test `in_pack_scratch_pulls_once_and_is_stable` (mutation-checked).* Design settled 2026-07-24 (this session); spec written. Scope, in build order: **(1) M14** — `asset_file.package_entry_id` (+ partial index) linking a file to its `package_entry` locator; bytes resolve *extracted* (`workspace_rel`) → *in-pack* (`package_entry_id`) → *on-disk* (`rel_path`); *materialized* is derived, never stored (no lifecycle fork). **(2) Mint-on-import** — importing a pack writes an `asset`/`asset_file` per manifest entry (locator set, `workspace_rel` NULL), queues `embedding_dirty`/`tags_dirty`/`deps_dirty`; dep edges harvest from the manifest `.meta` with **zero pulls**. **(3) Drain path #3** — the embedding + tag drains resolve an in-pack row through the ladder, **surgically pull one payload into memory** (`extract_at_offsets`, one locator), decode in RAM, embed **and** tag off the one buffer, drop the bytes; spill to the cache file only if a payload exceeds a size cap. Needs a **`decode_bytes` seam** beside the path-based decode (`image`/`ufbx`/`gltf` already take readers/slices) — the one real chunk of work. **(4) Thumbnails** for in-pack assets from that same pull (feeds grid cards). **(5) Left nav** — sidebar LIBRARIES lists a pinned pack from the `asset.package_id` join now that rows exist at import; `⊠` marks in-pack vs `⊞` on-disk. **(6) Preview provenance** — the preview right pane shows source `.unitypackage` path + in-pack path/GUID/size + cache path. **(7) Settings** — cache-dir **location** picker (default OS temp) + LRU cap (extends §6.6 Storage caps). **(8) Extraction demoted** — `extract_*` now just fills `workspace_rel` on existing rows (materialize); unpin/evict clears it + deletes the cached file, leaving the asset row + embedding + tags in `catalog.db`. **Invariants:** 7-value `media_type` untouched; single-writer (drains on persist thread); non-destructive (cache disposable, pack never modified); `identified` = tag **and** embedding still. **Verification:** in-pack embed+tag via surgical pull, mutation-checked (break the ladder / break the bytes-decode → tests fail); cache LRU eviction; and one real pack identified end-to-end **without a workspace extraction** on this box. **Scoped out for now:** count-model stays simple (import is user-picked per pack, so row growth is bounded); per-pack `.db` files rejected (central `catalog.db`, `package_id`-scoped); thumbnails stay the file cache, not DB BLOBs.
- [~] **[P2]** **[opus]** **Pack directory navigation — finish the three-pane file view** ([`design/PACK-DIRECTORY-NAV.md`](design/PACK-DIRECTORY-NAV.md), FEATURES.md §5.4) — the *Unity Assets file view* redesign: persistent left directory tree · pack-rooted breadcrumb · folders-first `Name/Size/Items` contents · global inspector. Design **stored 2026-07-28** from the published mockup (`artifact/357c39f4…`). *Left tree pane shipped 2026-07-25* (`SidePanel::left("pack_dir_tree_pane")`, `build_pack_dir_tree`, `direct (recursive)` counts, gold selection rail, click-to-nav via `current_dir`) — **layout/rail geometry needs a human eyeball** (Glow → blank PrintWindow, HANDOFF §6). *Remaining deltas vs the stored design*: **(a) DONE 2026-07-29** — for a pack the breadcrumb moved to a **full-width `TopBottomPanel::top("pack_breadcrumb")` above all three panes** (arrows + pack pill breadcrumb + grid⇄list toggle), shown on `ctx` before the inspector + central so the tree/inspector start beneath it; `folders_nav_ui` is gated out of the body when the bar is up, and the ordinary Folders view keeps its inline crumb. **Bar/segment pixel geometry needs a human eyeball** (Glow → blank PrintWindow, §6). **(b) DONE 2026-07-29** — center List mode now renders the folders-first `Name / Size / Items` list (`pack_contents_list`): folder rows first (`direct (recursive)`, e.g. `22 (41)`), then files with real size + a duration/dimensions third column + colour-coded type glyph, virtualized `[folders…, files…]` over one `show_rows` so a 1737-track pack stays windowed; file rows reuse `asset_list`'s click/context/marquee plumbing (cache-indexed), folder rows navigate `current_dir`. Pure derivation (`content_third_col`) unit- + mutation-checked; `format_bytes` reused (not reinvented). **Row/rail pixel geometry needs a human eyeball** (Glow → blank PrintWindow, §6). **(c)** inspector already reuses the global one (preview + `Path (in package)` + `Package` + 2×2 stats + ⇢ Add to project) — kept as-is.
- [x] **[B2c] — desktop wiring of the M14 surgical flow (2026-08-07).** The flow steps above sat **dead in `lodestash-app`** — nothing in the desktop shell called `mint`/`materialize`/`extract_at_offsets`, and the one live Extract path wrote rows nothing hydrates (`record_crawl` with `rel_path = "<Pack>/<path>"`, `workspace_rel` NULL, invisible to `entries_for_source` / `in_pack_entries_for_source`). Now wired end-to-end: **browse persistence** — a scan's `pending_packages` (manifest locators already captured at crawl time) are upserted as `package` + `package_entry` rows via `Op::PersistScan.packs`, so discovered packs appear on Unity Assets without re-reading archives; **per-pack Extract = the M14 flow** — a manifest worker (job-tray progress + cancel) if the locators are missing → the writer records locators + **mints the in-pack assets** (surgical indexing, `mint_in_pack_assets`) → an extract worker pulls only the wanted payloads with one gzip skip-scan (`extract_at_offsets_with_progress`) → the writer **materializes** (fills `workspace_rel` on the minted rows, `mark_package_unpacked`). Minted rows hydrate + render from the workspace cache; identify/preview pull in-pack payloads through the ladder. Remaining (noted, deferred): keep-extracted eviction wiring (`cache_extracted` + `plan_eviction`/`unmaterialize_package`), per-entry Extract-selected page-batching, full-res `lodestash://file` in-pack pulls, and the tag drains (no tagger resolver in the desktop yet — rows reach `indexed` and stay there until the AI slice).
- [x] **[P2]** **[opus]** **Render-pipeline harvest** — detect Built-in/URP/HDRP per pack → `package.pipeline`; feeds the import `pipeline_mismatch` advisory ([`DATA-MODEL.md`](DATA-MODEL.md) §12, [`INGESTION.md`](INGESTION.md) §2, [`ENGINE-API.md`](ENGINE-API.md) §5.4). *Shipped 2026-08-28* — `lodestash_ingest::pipeline` classifies from **names, not payloads**: the pack name, the `package_entry` pathnames the browse manifest already recorded, and `com.unity.render-pipelines.*` deps in any embedded UPM manifest. Whole-token matching (`URP_10+.unitypackage` names URP; `Burp.wav` does not); several named ⇒ `mixed`; none ⇒ NULL, so no mismatch is ever advised for a pack we could not classify. **Shader GUIDs were dropped** — a store pack's `.mat` points at its own shader asset, and the one recurring well-known GUID across 149 real `.mat` files is Unity's default-resources GUID, which every pipeline uses (rationale in INGESTION §2). Written by `harvest_pack_metadata` on both desktop import paths; the `pipeline_mismatch` advisory itself now fires on both planes (grouped per pack, silent when either side is unknown or the pack is `mixed`), surfaced in the app as a second toast beside the import outcome. `backfill_package_pipelines` runs once on writer start for packs indexed before the harvest existed (names only, no archive work) — on the reference library it classified 5 of 87: `Toon Effects Maker URP`/`Altos … URP` as `urp`, and `Amplify Impostors`/`Artificer`/`3D Characters Pro - Fantasy` as `mixed` from their per-pipeline `Upgrade/` sub-packages. The other 82 have no recorded manifest and stay NULL until one is browsed
- [ ] **[P2]** **[opus]** **Library Source label** — display `import_source.name` chip on asset cards and inspector whenever project has >1 source; "Library" filter facet in search; user-rename source in project settings *(interim shipped in M1.5 browse-views scaffold: inspector "Library" row + toolbar Library filter; card chip + rename remain)*
- [~] **[P2]** **[opus]** **Asset relationship graph** — GUID-ref pass after ingest (`.meta` → `asset_relationship` rows); heuristic name-prefix pass for raw exports; inspector "Related" tab (inbound/outbound edges with Library Source); grid link-chain badge; `has_dependents`/`has_dependencies` search filters ([`DATA-MODEL.md`](DATA-MODEL.md) §10) — *GUID pass + export closure shipped (2026-07-22)*: **M10** adds `asset.deps_dirty`, the third drain flag beside `metrics_dirty`/`embedding_dirty`, so dependency harvesting rides the existing persist-thread drain rather than the crawl (a `.meta` read per asset would double crawl I/O for data only the graph needs). `lodestash_ingest::deps` reads an asset's own GUID from its `.meta` sidecar and a material's `m_Texture` bindings — **textures only**, deliberately: the same YAML carries `m_Shader`/`m_Script` GUIDs pointing at things Lodestash never catalogues, and harvesting those would mint permanently-`missing` edges. Ordering is not guaranteed, so an unresolved ref is stored (`to_asset_id NULL`, `state='missing'`, `declared_path` = the GUID) and late-bound by `resolve_pending_relationships` in one statement after every drain — that is what lets a texture indexed *after* its material still connect. `Catalog::dependency_closure` (recursive `UNION`, cycle-safe) is the single definition of "with dependencies", used by **both** `AssetDetail.dependencies` and `export_asset`, so what a client previews is exactly what an export writes; the result reports `dependencies_included` + `dependencies_added`. **Measured on this library**: 1580 GUIDs harvested, 202 edges — 200 resolved, 2 honestly missing (referenced textures not in the library). Verified over live REST, not just asserted: `Generic_Triplanar_Grass_01` returns 5 deps (Dirt / Grass / Grass_Normals / HairMask / SkinMask) and each of those returns 0 — the control arm. Unit tests mutation-checked (break the late-bind, break the closure wiring; both fail). *Prefab pass shipped (2026-07-22)*: **mesh → material** now has a real source. A stock FBX embeds its materials, so the model declares nothing — the `.prefab` is where the binding is written down (`m_Mesh` + `m_Materials`), so prefabs are read as **evidence about** catalogued assets rather than becoming assets themselves (`prefab` isn't a `media_type`, and making it one would break the 7-value enum invariant). `deps::prefab_pairs_under` walks a source root and pairs mesh × material GUIDs per file; edges land as `source='unity_prefab'`, `confidence 0.9` — the GUIDs are exact, the *pairing* is whole-file co-occurrence, which is right for a store prefab (one model + its materials) and would over-connect a hand-built scene-like prefab (ponytail comment names the per-GameObject upgrade). The pass rebuilds its edges wholesale so an edited or deleted prefab is correct, and runs only when the dependency drain scanned something, so a steady-state library re-walks nothing. **Measured**: 1228 resolved mesh → material edges on this library, and the payoff is transitive — over live REST, `SM_Gen_Env_Ground_Grass_Large_01` (a model) returns 4 dependencies: `Generic_01_A` (material) + its 3 textures. Control arm: `Ch_01`, from the pack with no `.meta` files at all, returns 0. Mutation-checked. *UI surfaces shipped (2026-07-22)*: the graph is no longer invisible. **Inspector LINKED FILES** ([`UI-SPEC.md`](UI-SPEC.md) §13.6) lists both directions off one query — `→` this asset uses it, `←` it uses this asset — with a type glyph, click-to-select, and `✕ missing · <declared GUID>` plus the export-skip warning for unresolved refs; the direction arrow is what stops an inbound row reading as a dependency. **Grid link badge** marks cards with *outbound* edges only — being used by something costs an export nothing — and is **painted** (two interlocking rings) rather than typed, because the bundled fonts render U+26AD as tofu, the same trap that dropped ◉ from §15. **⚑ Filters ▸ LINKS** adds *uses others* / *used by others*, single-select since a material sits in the middle of a chain and satisfies either. Backed by two id sets reloaded per catalog sync (`assets_with_edges`) rather than a per-entry flag — grid entries outlive any single catalog read. Verified in the running app, all three surfaces: selecting `Textured_Walls_01` lists its 2 textures outbound and 8 meshes inbound; *uses others* cuts 1728 → 1281 and every remaining card carries the badge; clicking a linked row that the active filter hides toasts *"That linked asset is filtered out of the current view"* instead of doing nothing. *Remaining*: naming heuristic for raw exports **shipped 2026-07-29** (an edge-less model gains `uses_texture` to sibling textures whose stem name-matches it — `deps::texture_matches_model`, `source='inferred'` conf 0.7, run in the dep drain via `edgeless_models`×`inference_textures`→`insert_inferred_texture_edges`; matcher + catalog contract mutation-checked); prefabs inside an extracted package workspace; `uses_mesh`/`uses_audio`/`uses_script`; the §13.6 relink panel and `in pack` vs `in library` states (both need the §20 unresolved-reference delta)
- [ ] **[P2]** **[opus]** Broader formats: Aseprite/Krita/PSD/Paint.NET, `.blend`, fonts, MaterialX
- [x] **[P2]** Non-content classification (scripts/DLLs/editor tools/shaders → `is_content=0`) — `detect::is_content` (ext table + `Editor`/`Gizmos` folder check + `.meta` importer rules: Mono/Plugin/AssemblyDefinitionImporter always non-content, Default/ScriptedImporter only when unclassified). *Deferred*: wiring the result into `asset.is_content`/`content_kind` at ingest time (needs the ingest pipeline's persist step, not yet built) and the "tool-only package" whole-package flag.

### Phase 3 — Search & identification (core purpose)
- [~] **[P3]** **[fable]** FTS5 (BM25) + faceted filter sidebar; **Search by Tags** — *engine + grid wiring shipped (2026-07-19)*: `Catalog::search_assets(query, limit)` runs the M1 `asset_fts` index (bm25-ranked ids, soft-deleted excluded); `fts_match_query` prefix-quotes each term so FTS5 operators/quotes can't error or hijack the MATCH (typeahead prefix match), unit-tested (ranking, injection-safety, soft-delete). Grid Tags search now consults FTS for catalogued entries (union with path-substring so uncatalogued/mid-word still match); read-only WAL connection, lazily opened, recomputed only on query change. **Relevance sort shipped (2026-07-19)**: `search_ranks` (id→BM25 rank) drives both membership and a new `SortBy::Relevance` option (FTS-ranked entries first in match order, substring-only/unqueried entries after by name). *Remaining*: the **faceted filter sidebar** (one group per `tag.namespace` — needs P4 tags), denormalising tags into `asset_fts.tags_concat` — **fixed in M11** (2026-07-22), the trigger now computes it from `asset_tag`
- [~] **[P3]** **[fable]** Local embeddings via `ort` (SigLIP 2 image; multiview 3D; CLAP audio) → `vec_asset`; `VectorIndex` seam — *seam + storage shipped (2026-07-19)*: **M8** `asset_embedding` BLOB store (`upsert_embedding` clears `embedding_dirty` in-txn; `embeddings_for_knn` pre-filtered candidate load); `crate::vector` (`cosine_similarity`, `VectorIndex` trait, `BruteForceIndex` — brute force, LanceDB/sqlite-vec swap in behind the seam); `crate::fusion::rrf_fuse` (RRF, k≈60); `lodestash_ai::embedder::{Embedder, HashEmbedder}` deterministic stub so embed→store→KNN runs before models land. Distributed via Claudenator (T1 RRF ✅; T2 KNN flamed out on a concurrent-edit compile error → taken over). *`ort` foundation shipped (2026-07-20)*: `ort =2.0.0-rc.10` (load-dynamic) + `tokenizers` + `ndarray` added and **compiling on Windows/MSVC**; `lodestash_ai::onnx::OnnxTextEmbedder` implements `Embedder` — tokenize → `input_ids/attention_mask/token_type_ids` → session → mask-mean-pool `last_hidden_state` → L2-normalise; `load()` is panic-safe (catch_unwind → Err → stub fallback). **Runtime proven (2026-07-20)**: ORT **1.22.0** (win-x64 CPU) + all-MiniLM-L6-v2 (ONNX + tokenizer) run real inference on this box via `ORT_DYLIB_PATH` — `probe_real_model` gives `sim(rock,boulder)=0.877` vs `sim(rock,music)=0.206`, and the full seed→drain→`hybrid_search` path recalls a zero-shared-token semantic match (`hybrid_search_recalls_semantic_match`, both `#[ignore]`, env-gated). *SigLIP joint image↔text embedder shipped + wired (2026-07-20)*: `lodestash_ai::siglip::SiglipEmbedder` runs the spec's real vector space (IDENTIFICATION-AND-SEARCH §5.B / Tier 1) — two ONNX towers (`onnx-community/siglip2-base-patch16-256`, uint8: vision 90MB, text 270MB), probed for exact I/O, SigLIP-exact preprocessing (resize 256² bilinear, rescale+normalise → [-1,1], CHW) and fixed-64 text padding, both → `pooler_output[768]` L2-normalised into one joint space. **Validated on-box**: text query lands nearer the image it describes (`text_matches_image_in_joint_space`), and the full seed→**vision**-drain→`hybrid_search` path ranks a neutrally-named red image first for *"a red square"* — a name that matches nothing lexically, so only the vision KNN arm can rank it (`--test siglip_search`, both `#[ignore]` env-gated). `Embedder` seam gained `embed_image`/`supports_image`; the persist thread now runs `drain_image_embeddings` (image/texture/sprite, on-disk, decode→vision embed→store, undecodable→zero-vec to guarantee progress) on its own sole-writer connection. **This retires the interim MiniLM text↔text search from the previous commit** (the `ort::OnnxTextEmbedder` + `worker::embed_dirty` stay as tested lib code, unused by the app) and **reconciles the divergence** — the search path now matches AI-MODELS-BY-GPU's SigLIP model table. *In-app model + runtime download shipped (2026-07-20)*: **Settings ▸ AI · Search Model** has one Download button (`models.rs`) that fetches, as needed, the **ONNX Runtime 1.22.0** (official win-x64 zip → `zip`-extract `onnxruntime.dll` into `<data>/Lodestash/runtime/`, `ORT_DYLIB_PATH` pointed at it in `main`/post-download) **and** the SigLIP uint8 towers + tokenizer (into `<data>/Lodestash/models/siglip/`), all `ureq`-streamed with `.part`→rename, resume-aware, cancellable via the job tray (~480MB combined). Because a fresh install never touches `ort` at startup (no model → no load), the post-download load picks up the new runtime **live — no restart**; `ai_embedder` reloads and toasts. The card reflects loaded/downloading/present-but-runtime-missing/absent and shows an **offline-install** path hint (strict: ORT **1.22.x**). Each link validated independently (ureq TLS+redirect, zip extract of the 12MB dll, runtime-set `ORT_DYLIB_PATH`→load, SigLIP search). **A stock win-x64 user is now genuinely one-click, zero-setup.** *Extracted-package images embedded (2026-07-20)*: `image_assets_needing_embedding` now returns **both** on-disk source images (`disk_path`) and package-extracted ones (`workspace_rel`, resolved against the cache workspace by the drain); the drain runs after **both** the folder-scan and package-extraction persists (extracted files are guaranteed present in the workspace right after extraction) — so a package-heavy Unity library actually gets vectors, not just loose files. Undecodable/evicted → zero-vec keeps the drain advancing. Unit-tested (`image_embed_queue_covers_on_disk_and_extracted`). *3D multiview shipped (2026-07-20)*: `lodestash_ingest::render3d` is a **headless CPU rasteriser** (z-buffer, orthographic, Lambert shading on the material colour, neutral backdrop, 4 orbit views at 256²) — chosen over GPU offscreen because the drain runs on a worker thread while eframe's Glow context is UI-thread-bound; it needs no GL context and no new deps, and is the natural engine for the pending P1 offscreen-thumbnail card. The drain renders each `model_3d` (FBX/OBJ via the existing `mesh::load_meshes`/ufbx), embeds all four views with the SigLIP vision tower, **mean-pools + L2-normalises** into the same joint space, so text queries match models by shape. Queue generalised: `image_assets_needing_embedding` → `visual_assets_needing_embedding` (+`media_code`, now covering `model_3d`). **Validated end-to-end**: real `.obj` files on disk, neutrally named, and *"a long thin stick"* ranks the elongated mesh first (`--test siglip_multiview`); renderer has its own unit tests (a *cube* is legitimately identical across 90°-apart views — 4-fold symmetry — so orbit is proven with a stretched box). *3D coverage completed (2026-07-20)*: `mesh::load_any` dispatches **FBX/OBJ → ufbx** and **glTF/GLB → three-d-asset** into the same world-space `MeshData` (node transforms baked in; missing indices ⇒ sequential), so every common game-asset 3D format embeds. Renders are now **textured** — per-pixel barycentric UVs sample `AlbedoTex` (bottom-up rows, wrapping) tinted by the Lambert term, so the encoder sees material, not just silhouette ("rusty barrel" needs the rust). Tested: minimal self-contained glTF fixture loads + renders; a textured mesh provably renders albedo, not the flat colour. **Found + fixed while testing**: `three-d-asset` lacked the **`data-url`** feature, so self-contained `.gltf` files (base64-embedded buffers — very common) failed to load **in the 3D viewer too**, not just here. *KNN scaling measured — sqlite-vec deferred as YAGNI (2026-07-20)*: `perf_probe_knn_scaling` (`#[ignore]`, in `catalog.rs`) times the two halves of a vector query at 768-d, release build: **n=10k → LOAD 36ms / SCAN+SORT 7ms (43ms total)**; **n=50k → LOAD 180ms / SCAN+SORT 32ms (212ms total)**, i.e. linear, with the SQLite BLOB reload+decode dominating the cosine scan **~5.6×**. Two consequences: (a) an ANN index would replace the *cheap* half, so **sqlite-vec is not the fix** — and it would reintroduce a native loadable-extension to bundle, the very problem the ORT work just solved; (b) a vector query runs **once per Enter** (AI search is submit-driven, not per-keystroke), so ~212ms @50k / ~425ms @100k is acceptable UX. **Decision: no cache, no ANN index, no new dependency until there's evidence** (a real >100k library that feels slow); the probe stays as the harness that revisits it. *CLAP mel front end shipped (2026-07-21)*: `lodestash_ingest::melspec` — the risky half of audio embedding, built to the **authoritative** `ClapFeatureExtractor` + `audio_utils` reference rather than inferred, which resolved the ambiguity that made this look risky: this model's `truncation="rand_trunc"` ⇒ **Slaney** mel scale + Slaney norm (*not* HTK — HTK is the `"fusion"` path only). 48kHz / n_fft 1024 / hop 480 / 64 mels / 50–14000Hz, periodic Hann, `center=True` reflect padding, `power=2.0`, `10*log10(max(x,1e-10))` with no dB-range clip (`top_db: null`), `repeatpad` for short clips → fixed **1001×64** output. Hand-rolled radix-2 FFT (fixed size 1024, no new dependency). **Verified structurally, not just semantically**: FFT checked against a naive DFT; Slaney anchors (1000Hz≡15mel, 3f/200 linear region) + round-trip; filterbank triangles non-negative, non-empty, monotonically advancing; and the decisive one — **a pure tone peaks in the mel band that actually contains its frequency** (500/2000/8000Hz), which is what a wrong mel scale or frequency mapping would break; plus silence stays finite. *Audio search shipped end-to-end (2026-07-21)*: `lodestash_ai::clap::ClapEmbedder` runs both CLAP towers into a joint **512-d** space (`embed_audio` takes a precomputed log-mel so DSP stays in `ingest` and `ai` stays models-only, mirroring `embed_image`); neither tower exposes an attention mask, which is fine since we embed one text at a time (batch=1 ⇒ no padding). **Multi-space query routing**: `hybrid_search` now takes `spaces: &[(model_id, query_vec)]` — the modalities live in **separate, non-comparable spaces**, so each is searched independently and fused on *rank* by RRF (comparing raw scores across models is meaningless); empty `spaces` still degrades to pure structural. The app embeds a query into every loaded space, and `drain_audio_embeddings` decodes (rodio/symphonia — no new dep) → 48kHz mono (linear resample) → `melspec` → CLAP, on the same sole-writer connection as the visual drain. CLAP joins the one-click download (`fetch_all` now shared by both models; ~645MB with the runtime). **Validated with a similarity matrix**, not a single ordering: 3 synthetic timbres × 3 descriptions, diagonal wins 3/3 with 0.2–0.4 margins — which is also the empirical proof the melspec front end is right. *Also remaining*: non-win-x64 auto-runtime (manual for now); glTF material *textures* (geometry + base colour today)
- [~] **[P3]** **[fable]** Hybrid search (pre-filter → BM25 ⊕ KNN → RRF) + **query-understanding parser** (NL → `{semantic_text, filters}`); **Search with AI** ([`IDENTIFICATION-AND-SEARCH.md`](IDENTIFICATION-AND-SEARCH.md)) — *engine shipped (2026-07-19)*: `Catalog::hybrid_search(query, query_vec, model_id, media_type_id, limit)` runs BM25 (`search_assets`) ⊕ vector KNN (`BruteForceIndex` over `embeddings_for_knn`) and fuses with `rrf_fuse` (k≈60); `query_vec: None` degrades to pure structural (Search by Tags). Media-type pre-filter wired; caller supplies the query embedding (keeps core model-free). End-to-end test: a name+vector match beats a single-retriever hit, and a vector-only match still surfaces. *Search-with-AI UI shipped (2026-07-20)*: top-bar **AI** mode is Enter-to-run — the query is embedded locally (`ai_embedder` = SigLIP text tower, loaded once at startup from env or `<data>/Lodestash/models/siglip/`; absent → honest stub), fused via `hybrid_search` against stored **image** vectors (joint space), and the ranked ids drop into the **same `search_ranks` map Tags uses**, so the grid filter/sort needs no new path (AI results are the exact fused set; Relevance sort auto-selected). Falls back to the stub label when no model is loaded. *Query-understanding parser shipped (2026-07-21)*: `lodestash_core::query` splits a plain-language query into `{semantic_text, filters}` (§5.B step 1). *"low-poly stylized rock models under 5mb rated 4"* → embeds **"low-poly stylized rock"** with `media_type=model_3d, max_size=5MB, min_rating=4` — pulling the structural words out matters twice: they become exact filters **and** stop polluting the query vector (embedding "under 5 mb" as if it described appearance makes retrieval worse). The app applies the filters on top of the fused ranking and **shows them in the AI hint bar**, so a shrunken result set is never a mystery; a filters-only query ("audio under 1mb") skips the vector arms entirely. §6 specifies an LLM emits this JSON and that Lodestash then *"validates and clamps it against the known grammar so a hallucinated facet can never produce a wrong-but-confident filter"* — that clamp (`ParsedQuery::validate`: rating→1..=5, sizes≥0, inverted ranges dropped) is the model-free seam, so an LLM parser slots in later through the **same** validation. ponytail: the deterministic parser covers only the *already-filterable* surface — media type / size / rating / status, plus `tris`/`duration_ms` since the M9 technical facets landed; `colour`/`verts`/facets are in the §6 grammar but nothing stores them yet, and `bones` (stored since M39) has no query filter, so parsing them would build filters no query could apply. 11 unit tests. *Remaining*: the LLM parser itself (local/Haiku) for phrasing the rules miss, and the optional cross-encoder rerank
- [~] **[P3]** **[opus]** Variants (collapse), color search (`dominant_color`); Identified/Unidentified status flow — *status flow shipped (2026-07-22)*: `Catalog::promote_statuses` derives `status` from the ingest work already recorded rather than hand-setting it anywhere ([`DATA-MODEL.md`](DATA-MODEL.md) §8, new "How the status actually moves" table): `metrics_dirty=0` ⇒ `indexed`, an `asset_embedding` row with `embedding_dirty=0` ⇒ `identified`, and a re-dirtied embedding (the file's bytes changed) drops it back to `indexed`. `confirmed` stays human-set and is never touched. Deriving it means there is no state machine to keep in sync across the scan / package-extract / backlog-drain paths — all three now call one `drain_promote_resync` (drain facets → drain vectors → promote → re-read counts + identities), which also fixes the older lie that "a drain changes no counts": it does now, so the drain sends a second `CatalogSynced` and the meter, STATUS facet and per-card status all move without a restart. The Library nudge banner counts the real backlog instead of the whole library and hides itself at zero. Idempotent + mutation-checked unit test (`promote_statuses_walks_the_lifecycle`), and eyeballed in the running app: **2067 / 2274 Identified**. *Interim*: §8 defines `identified` as tagging **+** embeddings; with no P4 tagger, the embedding alone earns it today (divergence recorded in §8). ponytail: an undecodable file stores a zero vector for drain progress and still reads `identified`. *Remaining*: variants (collapse) and `dominant_color` colour search

### Phase 4 — Auto-tagging & mapping
- [~] **[P4]** **[fable]** `Tagger`/`Embedder` traits; local taggers (WD v3, YAMNet/PANNs+CLAP, Whisper, Ollama VLM); **faceted identification schema** fill — *seam + write path shipped (2026-07-22)*: `lodestash_ai::tagger` adds the `Tagger` trait (`model_id`/`supports`/`tag`) returning **proposals**, plus `validate` (drops the facets a model may not fill — `color`/`technical`/`audio` are derived, not guessed — and caps values per facet) and `FilenameTagger`, the model-free stand-in that reads the naming convention game libraries actually use (`SM_Chr_Ghost_01` → `usage=character`) so the whole path runs before any model is installed. Storage in core: **M11** adds `asset.tags_dirty` (fourth drain flag) and `Catalog::set_tags`/`tags_for_asset`/`assets_needing_tags`. Two things the write path had to fix rather than build: `tag.norm_name` is UNIQUE table-wide, so it is now namespaced (`material:metal` vs `mood:metal`, which would otherwise collapse onto one row); and the `asset_fts` triggers wrote a literal `''` into `tags_concat`, so a tag could never be searchable **and** a rename issued a `delete` under the wrong text — M11 replaces all three triggers with a real subquery, and `set_tags` re-indexes with the pre-write text so a retired tag stops matching. Tags are replaced **per source**, so re-running the tagger never wipes the user's own. Mutation-checked (skip the stale-token removal and the retired term keeps matching). *Ollama tagger shipped (2026-07-22)*: `lodestash_ai::ollama::OllamaTagger` calls a locally installed model over loopback (`ureq`, blocking — the tagger runs one call at a time on the persist thread, so pulling tokio in via `reqwest` would buy nothing; base64 for the `images` field is ~15 lines instead of a crate, RFC-4648-tested). **One model serves both shapes**: a vision model gets the asset's preview in `images`, a text-only model gets the asset's *name* — which in a game library is real signal — and the prompt, parse and validation are identical, so the difference is one JSON field and the confidence attached (0.7 from pixels, 0.4 from a name: a weaker claim must say so). The facet list is injected from `MODEL_FACETS`, so the prompt cannot drift from what `validate` accepts, and `format: json` constrains decoding (the commonest small-model failure is prose wrapped around the answer). **Verified live against `qwen3:8b` on this box** with a discrimination matrix — 4 names, each pulling its own term and *none of the others'*: `SM_Chr_Ghost_01` → `subject=ghost, mood=haunting/eerie`; `SM_Wep_Sword_Rusty_02` → `subject=sword, material=metal, usage=combat`; `Ambient_Forest_Loop` → `subject=forest/ambient, usage=background`; `UI_Button_Hover` → `subject=button/ui, usage=hover/interface`. The first run failed on a bad *fixture* (I expected "character" from `Chr`; the model said `ghost`, which is the better answer) — the code was right. **~4.7 s/asset on CPU**, so a 2274-asset library is ~3 h: the drain has to be opt-in and resumable, not a startup job. *Drain + Settings shipped (2026-07-23)*: **Settings ▸ AI · IDENTIFY** lists the models Ollama reports, picks the facet model and (optionally) a captioning model, and starts a pass that runs in the job tray with progress and cancel. Manual and resumable by design — `tags_dirty` is per asset, so cancelling just leaves the rest queued, and nothing burns hours of CPU unasked. **The two-stage shape came from a measurement, not a preference**: asked for facet JSON directly, `moondream` returned arrays of *numbers* (its JSON mode is trained for grounding boxes) — the drain ran, wrote nothing, and the honest read was that the model can't hold a schema. The same model captions the same preview accurately in prose, so the VLM now captions and a text model turns caption+filename into facets. The caption lands in `asset.description`, which FTS indexes. **Verified end to end on real files with real models** (`#[ignore]`, env-gated): two images with deliberately meaningless names (`asset_0001.png`, `asset_0002.png`) — the red square came back `subject=square, mood=vibrant, style=abstract`, the checkerboard `subject=checkered pattern, style=geometric`, and searching **"red"** returns the first, a word that appears nowhere in its filename. Preview comes from the thumbnail cache's own PNG, so the model sees exactly what the grid shows and no second render path can drift. *Grid + inspector wired (2026-07-23)*: tags reach the UI. **Inspector TRAITS** draws one chip per facet value, coloured by facet, with a drawn confidence underbar on AI tags and a `facet · NN% confident` hover; **⛑ Filters ▸ TRAIT** is no longer a disabled placeholder — it lists the vocabulary by usage count with a search box, and selecting a trait filters the grid (an untagged asset fails the filter rather than passing it, unit-tested). Both read two maps refreshed per catalog sync (`all_asset_tags`, `tag_usage`), the same pattern as the dependency edge sets, so a tagging pass updates the UI without rebuilding the grid. **Drain restructured after a measurement**: alternating the vision and text models per asset cost **~50 s/asset** because Ollama evicts and reloads multi-GB weights every call — the drain now captions a whole batch, then facet-passes that batch, and sends `keep_alive`; a facet call is **~7-8 s** with the model resident. On this library that is roughly 5 h for 2274 assets, which is why the pass is manual and resumable. 16 real assets tagged on this box while measuring (`subject=dungeon`, `material=stone`, `usage=environment`, `mood=dark` on the PolygonDungeon materials — name-derived, since a `.mat` has no preview to caption). *Accept/reject → `confirmed` shipped (2026-07-26)*: the last lifecycle state is reachable. Core adds `Catalog::remove_asset_tag` (reject one trait — deletes every `asset_tag` row for the (asset, tag) pair regardless of source, re-indexing FTS with the pre-write text so the term stops matching) and `set_confirmed(id, bool)` — `true` sets `status='confirmed'` (the one human-set status `promote_statuses` never touches); `false` recomputes the earned status inline with the reconcile's own predicate (embedding **and** a tag ⇒ `identified`; facets ⇒ `indexed`) so an un-confirm doesn't sit stale until the next drain. UI: each inspector TRAITS chip gets a `×` reject; a `✓ Confirm traits` / `◆ Confirmed — revise` toggle appears only when the asset has traits (confirming asserts a review, which is meaningless with nothing to review). Both writes go through an ephemeral catalog connection off-thread and re-sync via `resync_after_drain`, so the health meter's Confirmed count moves live. Tested (confirm sets/reverts status; reject removes the tag and drops it from FTS). *Traits screen + teaching shipped (2026-07-26)*: `Screen::Vocabulary` is a real screen (UI-SPEC §9.1), not a stub. Schema already carried the trait columns (MIGRATION_05), so no migration. Core: `list_vocabulary` (every tag + live usage/manual/ai counts + trait fields), `teaching_traits`, `upsert_trait` (NEW TRAIT + promote — an in-use tag keeps its assignments and gains trait status), `unpromote_trait` (drops trait status, **never** the tags — spec's "existing tags are kept"), `set_trait_teach`, `set_trait_style`. UI: NEW TRAIT card (name · facet · applies-to scope · usage note), **✦ PROMOTE EXISTING TAGS** chips (manual tags, or AI tags used ≥2×), and trait cards with a coloured chip (6-colour ✎ palette), scope + `N tagged`, italic usage quote, **✦ teaching / ⏸ paused** toggle, **⌕ find** (→ Library trait filter), **✕** un-promote. The teaching contract is wired end to end: `spawn_tagging` loads `teaching_traits` and `OllamaTagger::with_teaching` injects them into the facet prompt, **scoped per modality** (an audio-scoped trait never steers a 3D scan) with the `usage_note` as when-to-apply guidance (AI-PIPELINE §6). Trait writes are tiny single-row updates applied inline on a short-lived connection (no worker-thread reload race). Tested: promote/teach/pause/un-promote keeps assignments; scoped prompt injection. *Audio tagger shipped (2026-07-26)*: CLAP **zero-shot** (AI-PIPELINE §110 "CLAP zero-shot description") — no new model, no AudioSet file, it reuses the shipped CLAP embedder's joint audio↔text space. `lodestash_ai::clap_tags::AudioZeroShot` precomputes text embeddings for a compact game-audio label vocabulary (subject: explosion/footsteps/wind/sword clash…; usage: music/sfx/ambient/voice/UI; mood), scores a clip's audio embedding against them per facet with a temperature-scaled softmax (contrastive cosines are too flat to softmax raw — `LOGIT_SCALE`), and emits the top label per facet only when it clears `MIN_PROB` 0.55 (a facet split evenly = no match = silence). Its own `tags_dirty` queue (`audio_assets_needing_tags`) and drain (`drain_audio_tags`) run **before** the VLM drain (which refuses audio) so an audio-only re-tag pass produces real tags instead of empty; forward-progress preserved (an undecodable clip clears its flag). Zero audio vector ⇒ uniform softmax ⇒ nothing emitted, unit-tested. YAMNet/PANNs discrete event tags + Whisper speech remain the heavier, model-download path. *Remaining*: YAMNet/PANNs + Whisper; the **Mapping tab** (stubbed — that's card 170, the mapping library); the glyph/icon picker (colour palette shipped, icon deferred); custom trait colour on the **inspector** chips (Traits-screen cards honour it; the inspector still facet-colours); `+ trait` quick-add from the inspector; batch confirm-selected from the card context menu (the inspector Confirm button covers single-asset review); `promote_statuses` **requires tags** for `identified` (2026-07-23), retiring the DATA-MODEL §8 divergence. It was deferred one commit because it drops this library's meter from 2067 to the handful of tagged assets — then user testing found exactly the symptom that made deferring wrong: assets reading *Identified* with no traits on them. An embedding makes an asset findable; nothing has been said about it until it is tagged, and a meter that counts embeddings asserts work that never happened. Mutation-checked (drop the tag condition and the lifecycle test fails), WD label→facet routing, caption → `asset.description`, and the UI (TRAITS chips, tag chips, Traits screen, accept/reject → `confirmed`, `promote_statuses` gaining its `asset_tag` condition). Nothing writes tags to a real catalog yet — the drain lands with the model, so the stub never pollutes a user's library
- [~] **[P4]** **[opus]** API tagger — per-modality `local|api` — *OpenAI-compatible provider shipped (2026-07-26)*: after a cost review (Claude API is dear; a Pro/Max membership can't be used programmatically), the **first concrete provider is the OpenAI chat+vision shape, not Claude-native** — one impl (`base_url`+`key`+`model`) reaches OpenAI, **Gemini (free tier)**, Groq, OpenRouter, and local servers (LM Studio/vLLM), which is far more reach per line and covers the free options that make cloud tagging affordable. `lodestash_ai::openai::OpenAiTagger` sends the preview inline and asks for facet JSON in **one** call (a cloud VLM holds a schema, so no local caption pre-step), reusing the local prompt + teaching + `parse_facets`; confidence 0.85. `drain_api_tags` is a single pass keyed on `tags_dirty`, audio excluded (cleared, not skipped, so it can't spin). `spawn_tagging` routes to the API when *enabled + key + model* are set, else the local Ollama path; the guard now accepts either. Config `api_tagging_enabled/api_base_url/api_model/api_key` (key never logged); **Settings ▸ AI · IDENTIFY (CLOUD)** card (always shown — needs no local model) with endpoint/model/key + scoped Run buttons + a per-asset-cost warning. AI-PIPELINE §5 rewritten to make OpenAI-compatible the first provider and Claude-native a later drop-in. New user docs: [`MODEL-GUIDE.md`](MODEL-GUIDE.md) (friendly which-model-by-modality) and [`SELF-HOSTED-PROVIDER.md`](SELF-HOSTED-PROVIDER.md) (separate future spec — a hosted Lodestash endpoint is just another OpenAI-compatible URL). Tested: imageless short-circuit, audio unsupported. *Open*: Claude-native impl; Batches API (~50% cost); prompt-cache hints per provider; **reliability & cost controls now specced (AI-PIPELINE §5.1)** — see the new card below.
- [~] **[P4]** **[opus]** Tag normalization + confidence + accept/reject (→ confirmed); color-coded/nested tags — *accept/reject → `confirmed` shipped (2026-07-26)*: `remove_asset_tag` (per-trait reject) + `set_confirmed` (human-set status, reversible) wired to the inspector's `×` chip and Confirm toggle; see the P4 tagger card's Remaining note. *Open*: colour-coded/nested tags; batch confirm-selected
- [x] **[P4]** **[opus]** **Cloud tagging — reliability & cost controls** (AI-PIPELINE §5.1) — make the free-tier path actually usable and debuggable. *Backoff + resume + fallback shipped (2026-07-26)*: `OpenAiTagger` now classifies each call (`ApiError::Throttled{retry_after}` on `429`/`503` vs `Hard`) via `try_tag` (single attempt, no swallowed error); `drain_api_tags` owns the retry loop — honours `Retry-After` else exp backoff 2/4/8/16s (cap 30s) + jitter, `MAX_RETRIES=4`, cancel polled during the sleep. **The core bug is fixed**: a failed call no longer writes an empty tag set (which cleared the asset as "done, no tags") — a throttled/failed asset stays `tags_dirty` for the next run. Hard error → **local-VLM fallback** for that asset when a local Identify model is set (and latches `api_dead` so a dead endpoint isn't re-hit for the rest of the pass); no fallback → leave dirty + stop. Per-run **failure count** on `JobProgress` surfaces in the job tray. Unit-tested classifier (429/503→throttle, 401→hard). *Endpoint-preset picker shipped (2026-07-26)*: `openai::PRESETS` (Local server · Gemini free · Groq free · OpenRouter) + `preset_for`/`is_free_endpoint`; the CLOUD card's Endpoint is now a preset combo that fills `base_url` (Custom reveals the raw field), and the Model field shows the preset's hint — so "OpenAI-compatible" stops reading as "needs OpenAI". `is_free_endpoint` (loopback or free preset; unknown remote = paid) is the seam the budget guard will use. Unit-tested (round-trip, trailing slash, loopback=free). *Test action shipped (2026-07-26)*: the CLOUD card has a **Test connection** button that tags one in-code sample image (a red square) off-thread via `try_tag` and shows `✓ Connected — sample tagged: …` or the raw `✕ error` inline — catches wrong URL / non-vision model / dead key before any bulk run. Mirrors the `storage_size_rx` one-shot pattern (`api_test_rx`/`receive_api_test`). *Budget guard shipped (2026-07-26)*: config `api_max_per_run` (default 500, editable in the CLOUD card) — `drain_api_tags` stops after that many API calls and leaves the rest `tags_dirty` (0 = uncapped), so a mis-scoped Full Run can't run away; a **Run** against a non-free endpoint (`is_free_endpoint` false) opens a "may be paid — up to N assets, one call each" confirm before spawning (`pending_paid_run`), while free/local/Ollama paths spawn straight away. *Key-at-rest shipped (2026-07-26)*: `config::secret` stores `api_key` in **Windows Credential Manager** via `keyring` (Windows-only dep; other platforms no-op → plaintext-config fallback, so the app still works headless). `save()` writes the key to the keychain and blanks it in the on-disk JSON when that succeeds; `load()` recovers it when the on-disk value is empty; an empty key clears the stored secret. TECH-STACK updated. **Card done.**
- [~] **[P4]** **[fable]** **Local dense + zero-shot taggers first-class** (AI-PIPELINE §2.1/§3) — promote from noted to shipped, both reusing infra already in the box. *SigLIP zero-shot shipped (2026-07-26)*: `zeroshot::score_facets` extracted as the shared per-facet softmax core (CLAP audio + SigLIP image both use it now — `clap_tags` refactored onto it, its scoring tests moved there); `image_tags::ImageZeroShot` mirrors `clap_tags::AudioZeroShot` — precomputes a game-asset base vocabulary (subject/style/material/mood/usage) **plus the user's teaching traits** (a taught trait becomes a candidate label, AI-PIPELINE §6; audio-scoped traits skipped) against the loaded SigLIP text tower, then scores a decoded preview via `embed_image`. Wired as a **union** pass in **both** drains (`drain_tags` local + `drain_api_tags` cloud) over the same preview that already gets decoded — merged with the VLM/API tags before `validate`+`set_tags` (source `ai`, one write, dedupe/cap per facet), so no new dirty-flag/source and no ordering hazard. `None` when no image-capable model is loaded. Unit-tested (shared scorer; teaching trait becomes assignable; text-only embedder ⇒ no tagger). No new dependency. *3D multiview vote shipped (2026-07-26)*: `ImageZeroShot::tag_vector` scores a precomputed joint-space vector; the drains' `zeroshot_tags` helper feeds a `model_3d` asset its stored **multiview** embedding (four orbit views pooled by the embedding drain, read via `Catalog::embedding_of`, guarded on `base_model_id`) instead of the single rendered thumbnail — a better basis at no extra render cost; 2D and un-embedded 3D still score the decoded preview. Ordering holds because `spawn_tagging` runs the embedding drains before the tag drains. *Remaining*: **WD-EVA02-Large v3** (ONNX via `ort`) dense Booru-style multi-label — needs the model + `selected_tags.csv` download (ties into the model-manager card 173) and a Booru-label→facet routing.
- [~] **[P4]** **[opus]** Mapping library (taxonomy/category/alias/rule + apply engine + pinned overrides); starter taxonomy — *apply engine + authoring core shipped (2026-07-27)*: schema (`taxonomy`/`category`/`category_alias`/`mapping_rule`/`asset_category`) already existed; core adds `create_taxonomy`/`active_taxonomy`/`add_category`/`add_rule`/`assign_category_manual`/`remove_category_assignment`/`bump_taxonomy_version`/`categories_of` and the engine `apply_mapping(taxonomy_id)` (DATA-MODEL §4). Deterministic + non-destructive: drops non-pinned rule rows and regenerates, **pinned rows survive**; rules run `priority ASC, id` and the **first** match claims an asset via a `NOT EXISTS` guard, so the result never depends on rule insertion/iteration order; raw `asset_tag`s untouched. Match types `exact_tag`/`alias`/`media_type`/`glob_path` evaluated in one SQL statement each (SQLite `GLOB` for paths — no Rust matcher); `regex`/`embedding_knn` skipped with a warning (`MAPPING_MATCH_TYPES` lists all). Two determinism tests (priority lower-wins + order-independent; pinned-survives-reapply + match-type coverage). *Mapping tab UI shipped (2026-07-27)*: the Traits screen's **⇢ Mapping** tab is real (retires the stub) — create a library, add categories (materialized path), add rules (match-type combo `exact_tag`/`alias`/`media_type`/`glob_path` + pattern + target category + priority), a rules list with delete, and an **▶ Apply** button that runs `apply_mapping` and toasts the count. Core gained `taxonomy_meta`/`list_categories`/`list_rules`/`delete_rule`; edits apply inline on an ephemeral connection (same pattern as the Traits tab), then force a read-connection refresh. *Category facet shipped (2026-07-27)*: `Catalog::all_asset_categories(taxonomy_id)` feeds a per-sync `asset_categories` map + `category_usage` counts; the ⚑ Filters popover gains a **CATEGORY** section (chips per path, hidden until a taxonomy is applied) and `ContentFilter.categories` filters the grid as a hard structural pre-filter (an unmapped asset fails when the facet is on) — kept out of the `passes` predicate so its 20 tests are untouched. Unit-tested (facet map reflects assignments). *Starter taxonomy shipped (2026-07-27)*: `Catalog::create_starter_taxonomy` seeds a curated tree (Characters/Environment/Props/Weapons/Vehicles/UI/Audio·Music·SFX·Ambience/Materials·Textures) with rules matched to the vocabulary the shipped taggers emit — `alias` specifics at priority 100, `media_type` fallbacks at 200 (so a music clip lands in Audio/Music, not the coarse Audio); a **✦ Load starter library** button sits beside Create-empty in the Mapping tab's empty state. Unit-tested end to end (real assets → categories after Apply). *Remaining*: the `regex`/`embedding_knn` match types (optional — the four shipped types cover the vocabulary).
- [~] **[P4]** **[opus]** In-app model manager (download by GPU tier) ([`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md)) — *first slice shipped (2026-07-20)*: `models.rs` downloads the SigLIP 2 base search model **and the ONNX Runtime 1.22 dll** (Settings ▸ AI, `ureq` streaming + `zip` extract into `<data>/Lodestash/{models/siglip,runtime}/`, job-tray progress + cancel, live embedder reload, offline-install path hint). *Download hardening shipped (2026-07-27)*: every download now verifies the streamed byte count against `Content-Length` and rejects a **truncated** file (a dropped connection ends the read at EOF and would otherwise rename a short file that looks installed then fails at load) — applies to `fetch_all` (SigLIP/CLAP) and the ORT zip; and a **Remove models** control (`models::remove_models`) deletes the SigLIP+CLAP dirs and drops the live embedders so a corrupt or superseded install can be re-fetched (the runtime dll is kept). No new dependency (size check, not a hash — TLS already guards bit-integrity; truncation is the real failure). *Remaining*: **GPU-tier auto-detect + a real model registry** (SigLIP Large/So400m/g, WD taggers, Whisper per the doc table), non-win-x64 runtime auto-fetch, and the Ollama VLM pulls

### Phase 5 — MCP & Unity retrieval
- [~] **[P5]** Loopback HTTP/JSON API (`/v1/`, 127.0.0.1 + handshake token) over `lodestash-core` ([`ENGINE-API.md`](ENGINE-API.md)). **Read half shipped** (`lodestash-api`): axum router + the `guard` (bearer token, loopback `Host`/`Origin`; §4 error envelope), `engine.json` handshake writer/remover (§1), and `GET /v1/server-info` / `search` / `assets/{id}` / `assets/{id}/preview` / `assets/{id}/file` / `assets/{id}/similar` / `packages` over the agent-plane core queries. Guard is mutation-checked. The GUI binds an ephemeral loopback port at startup, writes `engine.json`, and shows the port + a token Copy button in Settings › Engine Bridge ([`UI-SPEC.md`](UI-SPEC.md) §11.7); verified live against the real library (server-info, search, detail, waveform + 3D previews, file bytes, 401 without a token, 403 off-origin). **Export + job engine shipped**: `POST /v1/export` (sandboxed `dest_path`, server-side approval gate), `GET /v1/jobs/{id}`, `POST /v1/jobs/{id}/cancel`; the desktop approval modal is UI-SPEC §11.6b. *Open*: `similar`, `tags`, `collections`, `packages`, and every mutating route (needs the job engine)
- [~] **[P5]** MCP server (`rmcp` 2.2, stdio): **read tools shipped** — `get_server_info`, `search_assets`, `get_asset`, `get_asset_preview`, `find_similar`, `list_packages`, `semantic_search`, `export_asset`, `get_job_status`, `cancel_job` (image block + `resource_link`, per the MCP-AND-ENGINES preview rule), served by `lodestash --mcp` (same binary, logs to stderr so stdout stays the protocol channel). Every tool calls the *same* `ServerState` operation the REST handler calls, and the **MCP↔REST 1:1 test** asserts tool set == `AGENT_OPERATIONS` (mutation-checked; *that constant is gone since 2026-11-17 — both planes and the allow-list gate read `lodestash_protocol::OPERATIONS`*). Driven end to end over real stdio: initialize → tools/list → search → preview PNG (looked at) → get_asset → unknown-id error. *Open*: tag/collection/import tools + `identify_asset`/`suggest_tags` (each lands with its REST route)
- [x] **[P5]** **[opus]** **MCP settings — literal per-tool allow-list** (UI-SPEC §16 / §11.5 / §0.1 note, FEATURES.md §6.5) — a disabled tool is gated on **both** planes (MCP↔REST 1:1); import/export stay per-call confirm. Supersedes the earlier "three permission groups" resolution ([`MCP-AND-ENGINES.md`](MCP-AND-ENGINES.md) §2). *Gating engine shipped (2026-07-27)*: the allow-list lives on `ServerState` (`set_allowed(enabled)` / `allow_all` / `allows(tool)`), default `None` = every tool live (a fresh install is unchanged). **Both planes route through it at one chokepoint** — REST checks it in a `gate` middleware that runs *after* the auth `guard` (mapping method+matched-path→tool, splitting `/v1/search` on `?mode=ai` so `search_assets`/`semantic_search` gate independently; a disabled tool → `403 tool_disabled`; the REST-only `…/file` route has no tool and stays ungated), MCP checks `self.gate(name)?` at the top of each tool. Persisted as `config.mcp_disabled_tools` (names switched **off**); `AppConfig::mcp_enabled_tools()` computes the enabled set (a bogus name can only narrow the real inventory), applied in `app::agent_state` — the single builder both the GUI REST server and `--mcp` stdio server use, which is what makes the gate 1:1 for free. Default = all-on (user opts out). Tests: REST 403 + mode-split + file-route-ungated, MCP gate refuses a disabled tool, config helper narrows/None; mutation-checked (break `allows` → both plane tests fail). Parity test still green. *Since*: the gate reads the catalog (`routes::operation_for`, V2-R1c) and the app's side of the Streamable-HTTP transport is built (V2-P8, 2026-11-22). *Done 2026-11-22 (V2-P8, [plan](superpowers/plans/2026-11-22-v2-p8-mcp-allowed.md))*: the per-tool toggle UI — the card's ALLOWED ACTIONS, one switch per tool from `list_agent_tools`, flipped by `set_agent_tool` (`Ui` only)
- [~] **[P5]** **[fable]** Project registration + import queue + `import_record` provenance + dup-guard; staging shortlist — *core round-trip shipped (2026-07-27, card #2)*: schema already carried `project` + `import_record UNIQUE(asset_id, project_id)` (M3/M5), so no migration. Core: `register_project` (upsert on `project_path`, single active editor via the partial index, creates the per-project staging tray), `list_projects`, `already_imported` (§5.4 advisory), `record_imports` (durable ack write; the dup-guard is `ON CONFLICT(asset_id,project_id) DO NOTHING` → `ImportOutcome::AlreadyImported`). Agent plane (**both**, 1:1, allow-list-gated): `register_project` (POST /v1/projects/register), `list_projects` (GET /v1/projects), `import_to_project` (POST /v1/import). `import_to_project` is the **first mutating op after export**, so it rides the **same approval gate** — `request_import` resolves target (given/active, else `409 project_not_registered`), applies the dup-guard, parks an `awaiting_approval` job; `approve_job`/`deny_job` generalized to run either export or import; on approve `run_import` resolves the dependency closure and writes `import_record` per asset. Tests: core register-upsert-activate + dup-guard + advisory; API register→park→approve→re-import-dup-guarded + `NoProject`; parity green; **mutation-checked** (drop `ON CONFLICT` → dup-guard test fails). *Import-queue + ack shipped (2026-07-28)*: approval now **enqueues** rather than recording — `enqueue_import` pushes a per-project `ImportQueueEntry` (resolved closure), the **REST-only** `GET /v1/import-queue?project_id` (`poll_import_queue`) hands the plugin the request with the assets' `file_url`s, and `POST /v1/import-queue/{req}/ack` (`ack_import`) writes the durable `import_record` with Unity's **real** `dest_path`/`guid` then flips the job `done`. These two are plugin transport (REST-only, excluded from parity, ungated by the allow-list like `…/file`). This **retires the "record on approve" interim divergence** — records now land on ack, per §5.3. The round-trip test rewired to a **simulated plugin** (register → park → approve → poll → ack → job done → re-import dup-guarded); `AckError::UnknownRequest` on a double-ack. *Interim* (ENGINE-API §5.6): queue poll returns immediately (not the ~25 s long-poll); `get_active_project` folded into `list_projects`. *Remaining*: `pipeline_mismatch` advisory (§5.4), staging endpoints (§6), and the real **UPM plugin** (the one unverifiable piece — needs a Unity install)
- [ ] **[P5]** **[fable]** **1.1, not 1.0** ([ADR-0039](decisions/ADR-0039-release-1-0-scope.md); 1.0 ships Level 1 with GUIDs kept, [ADR-0040](decisions/ADR-0040-level-1-carries-each-files-meta.md)) — Unity UPM plugin: handshake, register, browse, **selective import (asset + deps)**, license/“already imported” surfacing
- [ ] **[P5]** **[opus]** Exit: import into open Unity project from GUI **and** from Claude via MCP (export fallback when no editor)

### Phase 6 — More engines & polish
- [ ] **[P6]** **[fable]** Godot ingestion (`.tres/.tscn/.res` + resource graph) + EditorPlugin import
- [ ] **[P6]** **[fable]** Unreal ingestion (CUE4Parse sidecar) + Slate plugin
- [ ] **[P6]** **[opus]** Packaging/installer, auto-update, first-run setup; optional Slint/Tauri polish eval; LanceDB swap if >~1M vectors

### Phase 7 — Power features & insights (backlog)
- [ ] **[P7]** **[opus]** "More like this" / drag-in example search (cosine over `vec_asset`)
- [ ] **[P7]** **[fable]** Auto-collections (embedding clustering) + tag propagation
- [ ] **[P7]** **[opus]** Credits/attribution export (`CREDITS.md` from `import_record` + license)
- [ ] **[P7]** **[fable]** Project asset audit (reverse sync: used/unused/source/license/in-project dups)
- [ ] **[P7]** **[opus]** Batch ops; command palette (Ctrl-K); library insights dashboard; pack update diff; catalog snapshot
- [ ] **[fable]** **[P7] ★ Unity Account Sync (extra win)** — list owned (incl. not-downloaded) + **bulk download queue** (rate-limited) + update detection, via Unity login; opt-in, unofficial, keychain creds. Post-scaffolding bonus — see [`MILESTONES.md`](MILESTONES.md) ★ MX

### Cross-cutting — QA & testing ([`TECH-STACK.md`](TECH-STACK.md) §5.1)
- [x] **[P0]** Test scaffolding — `insta`/`proptest` wired with one real test each (`lodestash-ingest`: `insta` snapshot of the full extension→`MediaType` table; `lodestash-ui`: `proptest` on `keep_range`'s slice-bound invariant); `sort_indices` extracted from `rebuild_cache` and unit-tested (name/size/modified/type, asc+desc); `tests/corpus/` dir *(from the earlier review round)*. `criterion` deferred — `lodestash-ui` is bin-only (no lib target), so an external `benches/` harness can't reach the private pure fns (`sort_indices`, `folder_children`) it would bench; needs a lib+bin split first. Regression-corpus real samples (`.unitypackage`, `.fbx`, `.psd`, …) stay blocked on their P1/P2 parsers landing — nothing to snapshot yet.
- [ ] **[P2]** Regression corpus — commit small license-clean samples (`.unitypackage`, `.dds`, `.fbx`, `.wav`, `.psd`, material+textures) + `insta` parse snapshots; ingest detect/untar/`.meta` tests
- [ ] **[P2]** Relationship-harvest tests — GUID-pair resolution → expected edges; **cross-source edge** resolution; inbound/outbound traversal; dup-guard `UNIQUE(asset_id, project_id)`
- [~] **[P3]** Search/mapping determinism — RRF fusion order (`proptest` invariant under rank perturbation); pre-filter hard-boolean; mapping rule priority + **pinned-override survives re-apply** — *RRF half shipped (2026-07-20)*: `fusion::proptest_tests` asserts bounded / no-duplicates / sound / **deterministic total order** (HashMap iteration must not leak into results) / **rank-perturbation monotonicity** (promoting an id one place earlier never worsens its fused position). Mutation-checked: inverting the rank preference makes the monotonicity property fail while the order-independent ones still pass, so it isn't vacuous. Distributed via Claudenator T2 (isolated worktree), reviewed + trimmed on apply. *Mapping determinism shipped (2026-07-27)*: `apply_mapping` rule-priority resolution (lower wins, insertion-order-independent) and **pinned-override survives re-apply** are unit-tested in `catalog.rs` (card 172 apply engine). *Remaining*: pre-filter hard-boolean
- [~] **[P5]** **MCP↔REST 1:1 invariant test** — **shipped**, and structural since v2 P4: the MCP tools are `lodestash_protocol::OPERATIONS`' agent operations (`lodestash-mcp/tests/stdio.rs` lists them over real stdio) and every answer is the app's REST answer (`tests/e2e.rs`); handshake-token/off-origin rejection covered in `lodestash-api`. *Open*: request/response schema snapshots
- [ ] **[P6]** `criterion` perf gate (dev/nightly) — crawl throughput, `rebuild_cache` @100k rows, hybrid-search latency @100k vectors; tracks §3/§6 perf claims

---

## ▶ Ready — Phase B: Tauri + Svelte port

The egui build keeps drifting from the designs because the design source of truth is already web
tech (CSS tokens, an SVG icon set, a runnable HTML prototype), so every screen costs a lossy hand
translation. The port removes the translation; the egui build stayed buildable as the reference until the B7 cutover (2026-08-07) retired it.

### Done

- [x] **B2a — desktop scaffold + shell.** Tauri 2 + Svelte 5 / Vite / TS on Bun.
      `docs/design/tokens.css` as the single token source, bundled `@font-face` with no webfont
      link, the real `icons.svg` sprite, app frame, 11 nav destinations, 12 routes.
- [x] **Root task runner.** `bun run dev` from the repo root starts Vite and `cargo run` together
      (`scripts/dev.mjs`, which waits for :5173 because a debug build loads `devUrl`, and reaps
      Vite when the app exits); `setup`/`build`/`check`/`e2e`/`dev:release` delegate into `ui/`.
      Retires the two-terminal instructions in `crates/lodestash-desktop/README.md`.
- [x] **e2e harness.** `bun run e2e` drives the *real* binary over CDP with `playwright-core`
      (TECH-STACK §5.2). 22 checks, each named after the failure it prevents.
- [x] **`lodestash://` protocol — `preview`, `file`, `mesh`.** Range-capable, read-only by construction,
      503 `not_local` for in-pack. **B2b hard gate met and asserted**: a real 7.8 MB WAV decodes in
      `<audio>` and seeks.
- [x] **Library grid on real data.** 8,237 assets across three storage classes, category tabs,
      search, pager, sort, STATUS facet, density, list view, Inspector, Favorites.
- [x] **Quick Look.** Image + audio viewers; **3D model viewer** in hand-rolled WebGL2 with
      textures via the dependency graph — no new dependency (TECH-STACK §5.3).

### Next up — ordered by what a user actually sees

- [x] **T1 — `lodestash://thumb` raster thumbnails.** *Shipped 2026-08-03.* Images, audio waveforms and
      material shader balls now render through `thumb::generate` / `generate_waveform` /
      `generate_material`. **Reach is smaller than the headline suggested:** only **1,728 of 7,691
      assets are on disk** (image 191/2,288 · audio 84/1,841 · material 149/668 · model 1,304/3,439)
      — the rest are in-pack and answer 503 by design. Models are refused by the route: a raster
      model thumbnail costs a full mesh parse, so a grid page would trigger a hundred of them; they
      use the vector-preview pipeline instead.
- [x] **T1b — in-pack thumbnails.** *Shipped 2026-08-03, the decision T1 deferred.* Each in-pack row
      now carries its `InPackLocator` (pack path + offset + size + ext) from the hydrate, and
      `lodestash://thumb` pulls that one payload through `thumbs::ensure_in_pack_scratch` when the
      archive is under `IN_PACK_THUMB_MAX_BYTES` (256 MB), 503 `not_local` above it. Models are
      refused **before** the pull, so an in-pack model costs neither a gzip scan nor a mesh parse.
      This is the only route that writes, and only into our own thumbnail cache — see the
      `protocol.rs` module doc. **ponytail:** O(page) independent pulls under the cap; batching a
      page into one sorted `extract_at_offsets` skip-scan is what lifts the cap, and belongs with a
      `warm_thumbnails` command once the Svelte job tray exists.
- [x] **T2 — drain the vector-preview backlog.** *Shipped 2026-08-03.* `PREVIEW_BACKFILL_BUDGET`
      20s -> 90s. At 20s a 3,400-model library needed dozens of launches to converge, so in
      practice it never did. Still a fixed slice, not adaptive: if it ever competes with a scan,
      make it a Settings action rather than growing the constant.
- [x] **T3 — material shader balls.** *Shipped 2026-08-03.* `lodestash://mesh` returns a generated
      `material::uv_sphere` for a material — the same ball the grid thumbnail renders — and Quick
      Look routes materials to `Viewer3D` unchanged. Generated, not parsed, so an **in-pack
      material previews without pulling anything** (the only type that can). `AssetDetail`'s
      texture now branches on media type: a material is **one** hop from its albedo, a model two;
      sending a material down the two-hop join resolves nothing and renders a grey ball with no
      error, which is indistinguishable from a material that has no texture. Only ~130 of 668
      materials have a resolved edge and none sort near the front, so the e2e check walks the
      whole tab.
- [x] **T4 — real search.** *Shipped 2026-08-03.* `catalog::search_assets` (FTS5 + BM25 over name,
      description and denormalised tags) now backs the grid, **unioned** with the old substring
      pass because FTS matches whole tokens by prefix and a mid-word query would otherwise stop
      matching. Relevance is a real sort via the new `grid::relevance_key` (`Option`'s own order
      is backwards for it); typing switches to it, clearing restores Name. `query::parse_query`
      and `fusion::rrf_fuse` stay unused — RRF earns its place when vector search gives it genuinely
      separate spaces to fuse on rank, not for one lexical retriever.
- [x] **T5 — drop duplicated helpers.** *Shipped 2026-08-03.* `GridQuery` deserializes into
      `Category`/`StatusFilter`/`SortBy` instead of re-matching strings; `grid::media_key` and
      `grid::dir` own the type ordering and the sort direction. Two divergences fell out: Type
      sorted media_type strings alphabetically (`audio` before `model_3d`), and the order was not
      total, so descending was not the reverse of ascending for rows sharing a name and a size.
      `fmtDuration`/`typeToken` stay in TypeScript deliberately (an IPC round-trip to format
      `mm:ss` is not a deduplication) — `fmtDuration` did round where `fmt_time` truncates, and now
      matches.

### Then — bigger, each wants its own session

- [~] **B1 — finish the `lodestash-app` extraction.** *First slice 2026-08-04: the crawl.*
      `lodestash_app::scan` now owns walking the sources and classifying what turns up —
      `crawl_sources` / `crawl_source`, plus `is_browseable`, `is_unitypackage`,
      `package_display_name`, `resolve_pending_package`. Chosen as the first piece to move because
      it has no UI in it at all: paths in, data out, a background thread in both frontends. The
      egui shell had the same loop written out twice (full scan and partial rescan) and now calls
      the shared one. It is also what made **drag-in** possible in the Tauri shell — which is the
      point of the extraction, not a side effect of it.

      *Still ahead:* `config`, `drains`, `persist`, `thumbs`, `grid`, `paths`, `types` and `audio`
      had already moved, but **`app.rs` is 15,543 lines** and `Engine` itself has not been split
      from the egui `LodestashApp`. Splitting ~144 fields on *does a background thread write it?*
      is judgement per field, not a mechanical move.
- [~] **B2b remainder — `Engine` + pump.** `Arc<Mutex<Engine>>` and the 33 ms pump running the
      drain order **verbatim** from the egui-era `app.rs` (deleted at B7; that order encodes the `database is locked`
      fix). Blocked on B1. Until then the shell reads the catalog directly, which is sound because
      browsing is a read.
      **Ingest slices shipped 2026-08-07:** per-pack **Extract** (worker thread with byte progress
      + cooperative cancel, writer-thread reconcile — the writer's own serialization keeps packs
      unpacking **one at a time** per UI-SPEC §5), the **`+ Add source…`** native folder chooser
      (`tauri-plugin-dialog`), and the **job tray** (bottom-left: active jobs with progress +
      per-job ✕ cancel, session ring of finished jobs; UnityAssets gained tick boxes +
      "▶ Extract selected (N)" + Cancel queue). **Pump events shipped 2026-08-07:** the writer
      pushes `ls:changed` (`catalog` | `jobs`) through the AppHandle — the UI stopped polling
      status/tray; extract workers push throttled progress events. Still on B1: the 33 ms
      `Engine` pump itself.
- [~] **B5 — writes.** *First slice shipped 2026-08-03.* Favourite, Move to Trash / Restore,
      **Remove from library**, delete-from-disk with its confirm dialog, and a Trash view.
      **Rating is out of scope** (parked — [`DATA-MODEL.md`](DATA-MODEL.md) §12).

      **One writer thread** (`writer.rs`), fed by a channel, per [`ARCHITECTURE.md`](ARCHITECTURE.md)
      §5 — not a `Mutex<Connection>`: the spec names a thread/actor owning the connection, and
      Tauri runs every command on a pool thread, so two commands writing at once is exactly the
      `database is locked` shape. Commands block on the reply because the frontend cannot honestly
      redraw before it knows the outcome. Reads keep their own connection (WAL), so browsing never
      queues behind a write.

      **Three actions, deliberately unequal in the UI:**
      1. **Remove from library** — soft-delete **and** an `Exclude { kind: Asset }` on the source's
         blacklist, so a re-scan does not resurrect it. Written to the **app config**, which is what
         `crawler::crawl` is actually handed (egui-era `app.rs:812`) — `import_source.blacklist` is M5
         storage nothing reads yet, so writing only the column would look right and change nothing.
      2. **Trash** — soft-delete only, listed by the Trash view (`GridQuery::trashed_only`),
         restored by `set_trashed(false)`.
      3. **Delete from disk** — irreversible, fenced by `under_known_root`. The dialog names the
         absolute path, says *permanently*, focuses Cancel, and offers Remove inside itself.
         **Not offered at all for an in-pack asset**: its only file is the `.unitypackage` holding
         hundreds of others, and a button that can only fail reads as a broken app.

      *Remaining:* **Empty Trash** (needs a core purge — nothing hard-deletes a soft-deleted row
      today), multi-select (every action is single-asset), undo, and the toasts the egui build has.
      Both halves of Remove are covered since v2 Task 2.3/2.4: the engine's config is a
      `ConfigStore` over a path it is handed, so `remove_from_library_mirrors_into_the_open_projects_config`
      drives the exclude half against a temp config.
- [~] **B3 remainder — Folders view, facet filters, Ctrl-K palette, drag-in.** Note
      `build_pack_dir_tree`, `folder_children`, `ancestors_expanded` and `seed_expanded` are
      already written and tested in `lodestash-app` — that part is mostly wiring.

      **Facet filters shipped 2026-08-03.** The ⚑ popover (UI-SPEC §2.3): TRAIT cloud with search,
      TRIANGLES buckets, FILE SIZE tiers, gold count badge, Clear all. `ContentFilter` **is the
      wire type** — it gained serde and rides inside `GridQuery`, so `ContentFilter::passes` stays
      the one definition of what passing means and a facet cannot mean two things in two
      frontends. The chips come from a new `filter_facets` command rather than a TS list: their
      ids are the Rust enums' own serde names (`library::serde_id`), and the size labels carry the
      user's own §11.4 boundaries, which a TypeScript copy would get wrong for anyone who has
      edited them.

      *Not on this popover:* CATEGORY (needs the mapping library), the dependency-link chips
      (`filter.link` is always `None`, so `passes` gets `(false, false)` — wiring them is two more
      bulk queries at hydrate and belongs with the chips that use them), and rating (parked,
      [`DATA-MODEL.md`](DATA-MODEL.md) §12). **The trait cloud is nearly empty on a fresh library**
      — only 24 of 8,237 assets here carry a tag — so it says so rather than rendering a blank box.

      **Folders view shipped 2026-08-03.** Breadcrumb + folder tiles + the assets directly in the
      current folder, Backspace up a level, a third stop on the view toggle. The tiling rule moved
      to `grid::folder_level`, which takes `(index, path, media_type)` triples so both frontends
      share it; `grid::folder_children` is now that function scoped to one source. Tab, status,
      search and the ⚑ filter all reach it through `Library::keeps`, so the tile counts agree with
      the grid the toolbar produces.

      **In-pack assets browse under a synthetic `<pack>/` first segment** (`Row::browse_path`).
      Every `.unitypackage` lays its assets out under `Assets/…` and one source here holds 86
      packs, so browsing by `rel_path` alone collapses them into a single `Assets` folder of
      thousands of files from unrelated products — the anonymous pile the browse-views design
      exists to prevent. In-pack assets are 72% of this library, so excluding them was not an
      option. The e2e asserts the collapse cannot happen.

      **Ctrl-K palette shipped 2026-08-03.** One box over both planes: live asset search (BM25,
      top 8, debounced 120 ms) above the app's own navigation — screens, category tabs, the three
      browse views, inspector toggle, clear filters. Assets lead because "find the one asset I
      need" is what the product is for. Enter on an asset **reveals** it (library route + search +
      selection) rather than opening it, so the grid, Inspector and Quick Look are all one
      keystroke further on; the e2e asserts the Inspector ends up describing it, not merely that
      the palette closed. Commands match on substring — a fuzzy scorer is a nice-to-have when
      three letters already reach every one of them. This lands the palette half of P7's
      "batch ops; command palette (Ctrl-K)" card early, because the shell needed the keyboard path.

      **Drag-in shipped 2026-08-04**, on the back of the first B1 extraction. Drop a folder on the
      window to add it as a source and index it: full-window overlay, gold dashed border, spinner
      while it runs. Handled through Tauri's `onDragDropEvent`, **not** the DOM's — a WebView drop
      gives a `File` with no path, and the path is the whole point when the catalog references
      originals in place.

      The order is the single-writer rule made concrete: **crawl on the command's own thread**
      (a read), hand the finished records to the writer as `Op::PersistScan` (the write), reload.
      The crawl never runs on the writer — a disk walk of a real source takes minutes and
      favouriting would queue behind it. Synchronous, so the UI shows a spinner rather than a
      progress bar: real progress needs the job tray, which needs the pump (B2b), and a bar that
      jumps 0 → 100 is a worse lie than a spinner. Dropping a **file** is refused rather than
      silently widened to its parent folder.

      **Three limits, owner-reviewed 2026-08-04.** The crawl honours the source's `Exclude` list
      and `is_pack_only` from the app config — without it, re-dropping a folder resurrects every
      asset **Remove from library** was asked to keep out, which is the one promise that action
      makes. The drop overlay is modal only while dragging; indexing shows a **corner card**,
      because a full-window scrim over a minutes-long scan locks the user out of the library while
      claiming browsing still works (it does — reads use a separate connection). And a dropped
      source is **indexed, not enriched**: hashes, triangle counts, dimensions and vector previews
      all come from drains that live in the pump, so those assets stay out of Duplicates, are
      excluded by the triangle facet, and show a type icon for models until B2b lands. The card
      says so rather than leaving it to be inferred from a half-empty Inspector.

      Real progress and cancel were **deliberately deferred**: `crawler::crawl` returns a `Vec`
      with no callback, so both need a signature change through `lodestash-ingest`, and the job
      tray is where progress belongs. Building a one-off progress channel now means throwing it
      away at cutover.

      **B3 is complete.**
- [~] **B6 — remaining screens.** *Stats + Duplicates shipped 2026-08-03.*

      **Stats** (UI-SPEC §8.1) — tiles, size by type, disk weight by pack, heaviest assets,
      insight rows. **Derived entirely from the rows the shell already holds**: no stats query, no
      second set of `COUNT(*)`s over the same data, which is how a summary screen comes to
      disagree with the grid it summarises. The e2e asserts that agreement directly. The §8.2 Tag
      Graph is **not** built — a force-directed canvas over the identified library, and 24 of
      8,237 assets here carry a tag, so it would render an empty field and read as broken.

      **Duplicates** (UI-SPEC §5) — **exact** duplicates only. The sole similarity signal in the
      catalog today is the BLAKE3 hash; the spec's perceptual near-dup review arrives with the
      embeddings, and only the reason line changes when it does. A **missing** hash is never a
      group key — rows the hash drain has not reached would otherwise collect into one enormous
      "duplicate" group holding most of a fresh library. Keeper = highest status, ties to earliest
      indexed, because that copy carries the appraisal work. Groups lead with the most reclaimable
      bytes. The only catalog action is **Move to Trash** (soft, reversible); delete-from-disk is
      deliberately absent — six near-identical thumbnails is where a mis-click is most likely.

      **Packages** (UI-SPEC §4) — publisher → pack, with counts derived from the **indexed rows**
      rather than `package.asset_count`, which is populated for **1 of 87 packs** on this cache;
      trusting the column would print a wall of blanks beside packs that plainly contain things.
      The number shown is the number **Browse →** lands on, and the e2e asserts exactly that.
      Packs with nothing indexed are kept, showing `0` — most of a download cache is archives
      nobody has opened, and hiding them would claim the library holds six packs when it holds 87.
      Browse → sets `GridQuery::package`, shown as a clearable gold chip: a filter you cannot see
      is a library that has quietly gone missing. The sidebar's Library row is now the
      reset-to-everything affordance §0.2 describes (`view.goLibrary`), kept separate from
      `go("library")` so Browse → can land on Library and keep the filter it just set.

      *Not here:* per-pack **Extract** and the batch extract queue — they need the ingest path
      this shell does not have (B2b), so the screen browses and does not unpack.

      **Traits** (UI-SPEC §9) — the vocabulary by namespace, most-used first, with the manual/AI
      split and a click through to the library filtered to that trait (the ⚑ trait facet, not a
      text search). **Read-only**: authoring — create, rename, merge, teach — writes to `tag`, and
      the writer thread has no op for it; that is its own slice with its own undo story.

      Building it surfaced that a **tag name is not unique**: this catalog holds `free` twice, in
      the `free` and `mood` namespaces. The vocabulary lists one row per tag id, while the ⚑ cloud
      and `ContentFilter::passes` key on the name and merge them into one chip. That split is
      correct — the filter is what a user types, the vocabulary is what the taxonomy holds — but
      the two counts only reconcile once summed by name, which is what the e2e now asserts.

      *Remaining:* the Stats Tag Graph. Unity Assets, Collections, Identify and Onboarding
      shipped **2026-08-04** (this session — see ALIGNMENT-AUDIT.md's remediation log).

- [x] **B8 — design conformance.** *Shipped 2026-08-04 — all four sub-cards (B8a/b/c/d) done,
      audit + remediation recorded in `docs/design/ALIGNMENT-AUDIT.md`; e2e 48/48, Rust 150/150.*
      The shipped
      screens are structurally right but thin: several are read-only where the design is a working
      surface, and the two navigation chromes the design leans on — the sidebar facet groups and the
      pack directory tree — do not exist at all. Split into three cards below so they can land
      independently. **Nothing here needs `Engine`**; everything marked *reuse* is a thin command
      over a catalog function that already exists and is already tested.

  - [x] **B8a — Traits, from read-only to a working screen** (UI-SPEC §9, FEATURES §4.6). *Shipped
        2026-08-04 — see the shipped note at the end of this card.*
        `Library::vocabulary` maps `VocabTrait` → `VocabRow` and **drops `id`, `is_trait`, `scope`,
        `usage_note`, `color`, `icon`** — exactly the six fields every remaining feature needs, and
        `list_vocabulary` already selects all of them (`catalog/mod.rs`). Widen the row, then add
        four writer ops as passthroughs over functions that already exist:
        `upsert_trait`, `unpromote_trait`, `set_trait_teach` (all `catalog/mod.rs`),
        `set_trait_style` (`:3538`). That buys the NEW TRAIT card, the ✦ **promote existing tags**
        strip (`is_trait = false` rows are already in the result), the teaching toggle, per-trait
        colour/glyph, and the chip contract the ⚑ cloud shares. egui reference: `vocabulary_screen`
        (egui-era `app.rs:6331`), `apply_vocab_action` (`:6527`).
        **The Mapping tab is not in this card** — taxonomy/category/alias/rule authoring has no
        public catalog surface (only `list_rules` `:3087` and `apply_mapping` `:3133`), so it is a
        core slice first. egui: `mapping_tab` (`:6587`).
        **Shipped 2026-08-04**: `VocabRow` widened (id/is_trait/scope/usage_note/color/icon); four
        writer ops + commands (`upsert_trait`/`unpromote_trait`/`set_trait_teach`/
        `set_trait_style`) on the single writer thread; TraitsScreen is working — NEW TRAIT card,
        ✦ promote-existing-tags strip, teaching toggle, 6-swatch style palette, demote; per-trait
        chip colour flows to the card tag rows and the ⚑ trait cloud via the shared
        `traits.svelte.ts` `traitColor` store. The Mapping tab stays out (core slice, as scoped).

  - [x] **B8b — Unity Assets, and the pack surfaces Packages is missing** (UI-SPEC §4/§15,
        FEATURES §5). *Shipped 2026-08-04 — see the shipped note at the end of this card.*
        The `unity` route exists in `routes.ts` and the sidebar row renders, but
        `App.svelte` has **no branch for it**, so it falls through to the "not built yet" stub.
        Four thin commands unlock most of the card: a `unity_packages` listing (wrap
        `list_packages`, mirror `reload_unity_packages` (egui-era `app.rs:5328`), `set_package_pinned`
        (`catalog/mod.rs` — `PackageRow.pinned` already reaches the frontend and is **fetched and
        never rendered**), `list_package_entries` (`:2022`, browse a pack without unpacking), and a
        `pack_stats` command for the §15 modal (egui-era `app.rs:13500` is pure and unit-tested
        at `:14825`, but over the egui `AssetEntry` — port it over `library::Row`). Sort reuses
        `UnitySort` (`types.rs:164`).
        *Stays blocked on B2b:* per-pack Extract, the tick-box batch queue, the §5.2 import dialog
        and the §5.6 duplicate-pack check — all ride the `PendingPackage` extraction path and the
        job tray.
        **Shipped 2026-08-04**: the `unity` route renders a real screen — publisher → pack
        listing, ⬢ pin/unpin (`SetPackagePinned` writer op + command; the `pinned` flag was
        already fetched, now rendered), a pinned-only filter, and **Open →** into the three-pane
        pack browser (packageFilter + folders browse + list row style, rooted at the pack, see
        B8c). Browsing a pack walks the in-memory rows via the pack-rooted `folder_page` — the
        pack segment stripped from each `browse_path` — not `list_package_entries` (see B8c). The §15 pack-stats modal and per-pack Extract remain B2b/§15 slices.

  - [x] **B8c — browsing: the directory tree, history, and the facet sidebar.** *Shipped 2026-08-04 —
        the three-pane pack browser; see the shipped note at the end of this card.* The Folders view
        matches the *generic* spec but not PACK-DIRECTORY-NAV, which is a **three-pane** layout
        (244 · 1fr · 268) with a persistent left DIRECTORY tree, ← → ↑ history, a **pack-rooted**
        breadcrumb, and a folders-first list with a `Name · Size · Items` header.
        `build_pack_dir_tree`, `DirNode`, `seed_expanded` and `ancestors_expanded`
        (egui-era `lodestash-app/src/types.rs:122–269`, deleted in v2 Task 2.2) were written and unit-tested but **unreachable from
        the desktop crate** — they need one `pack_dir_tree` command. `content_third_col`
        (`grid.rs`, deleted with the snapshot in v2 P8) already computes the list's third column.
        ~~Two smaller conformance gaps ride along: the sidebar facet groups and the `counts`
        prop.~~ **Done 2026-08-04 — see B8d.** Still open here: the toolbar is missing the result
        label and the ★ Favorites toggle with its gold count pill.
        `view.viewMode` is one tri-state (`grid | list | folders`), which collapses two independent
        axes the design keeps apart: **browse view** (Flat · Folders) × **row style** (Grid · List).
        Splitting it is what lets Folders have a list mode at all. Neither axis is persisted.
        **Shipped 2026-08-04**: `pack_dir_tree` command (`PackDirNode`: path/depth/direct/recursive/
        has_children) over the in-memory rows; `folder_page` gained pack-rooted browsing
        (package-relative `dir`, only that pack's assets) + a per-item third column (duration/
        dimensions, `content_third_col`); FoldersView is three-pane under a pack filter — 244px
        DIRECTORY tree with gold-rail selection and `direct · recursive` counts, ← → ↑ history
        (`view.navDir/back/fwd`), the pack name as a gold pill in the breadcrumb, and a
        folders-first `Name · Size · Items` list in list mode. The viewMode split also shipped:
        **browse × row style** are separate state fields, both persisted via `WebPrefs`
        (`config.json`), and the toolbar carries the result label + ★ Favorites toggle + gold pill.
        The sidebar facet groups shipped with B8d. Still open: the *generic* (non-pack) Folders
        view stays tiles+grid (the three-pane is the pack target per PACK-DIRECTORY-NAV).

  - [x] **B8d — the card, and the facet rail.** *Shipped 2026-08-04.* The two things a user looks at
        first, taken from three elements to nine and from nav-only to a working rail.
        **Card** (UI-SPEC/FEATURES §1.1): trait chips with a `+N` overflow, the **S/M/L/XL size
        badge** over the artwork, the status corner (`✓`/`?`) beside the star — which moved to the
        **right**, per spec — a media-type diamond bullet, and a meta line that now **leads with the
        pack** rather than the size, because "which pack is this from" is the question a grid of 8k
        near-identical Synty props actually raises. `???` moved off the artwork into the tag row,
        where a reader looks for what an asset *is*. `GridItem` gained `traits` and `size_tier`,
        both filled by whole-library passes (`mark_traits`, `mark_tiers`) rather than per page —
        `folder_page`, `stats().heaviest` and the Inspector clone the same item.
        **Rail** (UI-SPEC §0.2): STATUS and LIBRARIES groups with live counts and a dashed
        `+ Add source…`, collapsing away from Library/Identify as the spec says rather than
        vanishing. `LibraryStatus` gained `unidentified` / `identified` / `confirmed` /
        `duplicate_groups`, folded through the **same `StatusFilter::matches` the grid uses** so a
        facet count can never disagree with the number of cards clicking it produces — that one
        object feeds both the rail badges and the facet numbers, so there is no second source to
        drift. `Sidebar` takes `status` and derives both; the never-passed `counts` prop is gone.
        `GridQuery` gained `source`, because without it the LIBRARIES facet was a button that
        set frontend state and changed nothing.
        *Not done:* per-trait chip colour (needs B8a's widened `VocabRow`), the multi-select box,
        `⤢` and `+ stage` on the card, and `+ Add source…` is a label, not the §7.4 chooser (B2b).
        43 Rust tests (2 new, both mutation-checked), 47/47 e2e.

- [x] **B9 — the remaining-gaps pass (2026-08-06).** *All seven sub-cards shipped 2026-08-06 —
      see each card's note. e2e 50/50, Rust 95 core, svelte-check 0/0.* The ALIGNMENT-AUDIT §Open-gaps list minus the
      engine-blocked set. One card per slice; backend first (catalog → commands), then the screens.
      Engine-blocked and NOT in this card: the Identify engine, the B2b ingest path (job tray,
      per-pack Extract, §5.2 import), the Connect wizard / project switcher, LINKS' dependency
      *graph* harvest, and the B1.5/B7 cutover — all ride the B7 engine build.
      **Connect wizard app half shipped 2026-08-07** (ENGINE-API §5.1): Settings → Unity Editors
      lists registered editors (active badge, pipeline/version, last-seen), "Set active" switches
      the single active row (`set_active_project` + writer op + test); the plugin-side
      registration/heartbeat remains the engine-project build.
  - [x] **B9a — Stats Tag Graph** (UI-SPEC §8.2). *Shipped 2026-08-06.* `tag_graph` (co-occurrence
        edges + weights + node counts) + `asset_edges`; StatsScreen renders a deterministic ring
        layout (gold nodes ∝ usage, edge opacity ∝ weight, tags·links·assets header, honest empty
        state + Unidentified footnote). Testids: `tag-graph`, `tag-graph-empty`, `tag-graph-counts`.
  - [x] **B9b — Mapping tab** (UI-SPEC §9.2). *Shipped 2026-08-06.* Taxonomy switcher
        (activate/delete), category tree CRUD (create/rename/delete with confirm, descendant
        paths rewritten in one tx), rules list, ⚙ Apply (changed count). Rules authoring stays
        read-only — the rule editor is a later slice over `list_rules`/`apply_mapping`.
  - [x] **B9c — per-source blacklist editor** (UI-SPEC §11.1). *Shipped 2026-08-06.* Source-scoped
        list/add/remove over `import_source.blacklist` **and** mirrored into the app config the
        crawler actually reads (`ConfigStore::update` since v2 Task 2.4) — the
        editor changes real behavior. Writes fail on a missing source instead of silently touching
        nothing.
  - [x] **B9d — LINKS filter + bulk-bar tag edits** (E5, D9). *Shipped 2026-08-06.* `GridQuery.links`
        narrows the grid to the one-hop edge neighbourhood (computed once per query from
        `asset_edges`); ⚑ LINKS chip enabled with a selection. Multi-select checkboxes + sticky
        bulk bar (Add/Remove tag, Clear) over `bulkTag` — which **appends** (`add_asset_tag`), so a
        bulk add never deletes the asset's other manual tags. The dependency *graph harvest*
        stays engine-blocked.
  - [x] **B9e — staging tray** (I6). *Shipped 2026-08-06 (collect side).* Stage/unstage/clear
        (in-memory, order-preserving) + card affordance + bottom tray with unstage/clear; the
        commit-to-project button exists and is disabled with an honest title — that half rides
        the engine build.
  - [x] **B9f — Inspector tag-editing slice** (G4–G9). *Shipped 2026-08-06.* TRAITS quick-add
        (append via bulkTag), LINKED FILES (relatedAssets, direction marked), COLLECTIONS toggle
        chips, SIMILAR. *Gap:* collection membership state is tracked locally — no
        membership-read command exists yet (next slice).
  - [x] **B9g — undo (L5).** *Shipped 2026-08-06 (tag/collection/trash).* `op_log` tail (capped
        200) + `recent_ops` + `undo`; reverts: set_tags (snapshot restore), set_trashed
        (direction flip), create_collection (delete), bulk_tag (exact inverse per asset — one
        row per batch, no-op adds never logged so undo can't yank a pre-existing tag). Toolbar
        ↶ button. Ingest and imports excluded per the card; mapping-rule and trait edits are
        not yet logged.

- [x] **B10 — small follow-ups pass (2026-08-06).** *All eleven sub-cards shipped 2026-08-06
      (commits `1ae9175`, `c26aa84`, `7d49aca`); e2e 51/51, svelte-check 0/0.* The audit's
      visual/keyboard follow-ups + the two B9 leftovers. Card uniformity was fixed in the parent
      pass (`6714000`, measured 229.25px uniform) and is pinned by the B10k e2e check.
  - [x] **B10a — B6 health meter** in the top bar (UI-SPEC §0.1.5) — identified/unidentified split bar + counts.
  - [x] **B10b — Space → Quick Look** (UI-SPEC §0.4) — Space joins Enter on the library's own key
        handler; never steals Space from a focused button/input/select.
  - [x] **B10c — toasts (I5)** — `toasts.svelte.ts` store + host; successful mutations toast
        (failures keep the action-error bar).
  - [x] **B10d — unidentified nudge banner (D8)** (Identify CTA + dismiss) + card status
        **left-border (F1)** (gold identified / grey unidentified).
  - [x] **B10e — pack stats modal (I7)** — ◉ per pack row, focused on open, Esc/✕/scrim close.
  - [x] **B10f — pinned libraries in the sidebar LIBRARIES facet (C6)**.
  - [x] **B10g — preview_quality render-path wiring** — thumb route honors `thumb_px()`
        (256/384/512 since 2026-09-04) + `proxy_budget()`; `?q=` cache-buster on Settings save.
  - [x] **B10h — model hover-spin (F5)** — subtle rotate+scale on card artwork hover.
  - [x] **B10i — Mapping rule authoring (B9b follow-up)** — add-rule row + per-rule delete with
        confirm (add_rule/delete_rule on the writer).
  - [x] **B10j — Inspector collection_members read (B9f follow-up)** — real membership, not local state.
  - [x] **B10k — card-uniformity e2e regression** — every card within 1px of its cell width.

- [ ] **B11 — Identify engine slice (2026-08-07).** The first desktop-side piece of the engine
      build: the appraise kick is real (not a stub).
  - [x] **B11a — ✦ Identify all kick.** One bounded appraise pass on the persist thread —
        `drain_promote_resync` (metrics → previews → deps → **embeddings** → promote) with the
        local SigLIP/CLAP embedders when the models exist, graceful otherwise; embedding drains
        gained a time budget (None = egui pump's unbounded behavior); IdentifyScreen's ✦ button
        runs it with an appraising state + honest outcome.
  - [x] **B11b — per-asset Identify now.** `mark_for_identify` (catalog dirty flags) +
        `Op::IdentifyOne` / `identify_asset`; the grid card gained a hover ✦ (top-right, spins
        while the pass runs) that flags + appraises the one asset and bumps the page.
  - [x] **B11c — auto-identify opt-in honored.** The writer's idle pass resolves the embedders
        once when `auto_identify` is on and appraises (bounded 1s slices) instead of only
        backfilling previews; no models → no startup model-load, previews as before.
  - [x] **B11d — pump progress surface.** `pump: Arc<AtomicBool>` on AppState, raised by the
        writer around appraise passes; `pump_active()` command; IdentifyScreen polls it while
        open and the ✦ header reflects an in-flight pass (e.g. auto-identify).
  - [x] **B11e — tagging half (2026-08-07).** `drain_tags` / `drain_audio_tags` were dead (zero
        call sites — no tagger resolver, rows stalled at `indexed`). `appraise_pass` now resolves
        the local zero-shot taggers (SigLIP → `ImageZeroShot`, CLAP → `AudioZeroShot`, taught
        traits as candidate labels) + `FilenameTagger` stub, bounded `max_assets` per pass
        (AI-PIPELINE §5.1; 64 visual / 48 audio) so a writer-thread kick never blocks writes.
        Ollama/cloud captioning endpoint still stubbed (no desktop config path).

- [ ] **B1.5 — `lodestash-cli`.** Headless `scan|index|tag|export`; gives the port a smoke test
      needing no window.
- [x] **B12 — file-explorer iconset + tree wiring (2026-08-07).** The pack browser's folder
      glyphs were the missing design asset: `ls-folder` / `ls-folder-open` (gold = current path) /
      `ls-file` added to `docs/design/icons/` + both sprites (56 symbols), the Glyph Catalog (§07)
      and DESIGN-GUIDELINES §5 table; FoldersView tree rows now render the sprite chevrons
      (`ls-action-expand-open/closed` — previously unused) + folder glyphs, and the folder list/tiles
      use `ls-folder` instead of the packages glyph (PACK-DIRECTORY-NAV §3). Verified: svelte-check
      0/0, e2e 52/52.
- [x] **B7 — cutover (2026-08-07).** `crates/lodestash-ui` (the egui app) is **deleted** — the
      desktop shell (`lodestash-desktop` + Svelte) covers the app surface, and the docs that
      named egui as the app are reconciled (ARCHITECTURE §3.4, TECH-STACK, HANDOFF,
      DESIGN-GUIDELINES/design README, IDENTIFICATION-AND-SEARCH, ALIGNMENT-AUDIT). The
      `--mcp` stdio branch and the engine-project work are unaffected (the MCP server is
      `lodestash-mcp`, its own crate); the `[[bin]] lodestash` rename stays parked — the
      desktop binary keeps its name until the engine-project build lands.

## 🔍 Findings — not bugs, but worth knowing

- **The design bundle and the repo copies were reconciled 2026-08-04** against the Claude Design
  project `f1fd4bce-f7bc-4b33-b099-d74b78f31998` ("LodeStash"). Verdict: **nothing to import.**
  `Lodestash Prototype.dc.html` and `support.js` are byte-identical to
  `design_handoff_settings_and_library/`; `FEATURES.md` and `README.md` are **ahead** of the remote
  bundle (Favorites, the Mapping tab, `package.pinned`, `asset.favorite`, the corrected MCP tool
  names), which is what the provenance blockquote at the top of `docs/design/README.md` already
  claims. Two caveats worth keeping: the prototype fetch **truncated at the 256 KiB cap**, so the
  last ~12.6k characters (the `psTop` / pack-stats helpers) were never compared; and the project
  also holds a **stale top-level revision** of the prototype and an older `support.js` runtime —
  that copy has `Unity Assets` / `Import Unity packages` / `Add a source` screens and no Favorites,
  and must not be mistaken for the newer one. **Corrected 2026-08-04:** an earlier note here claimed
  `docs/design/` was untracked in git. It is not — 62 files, committed in `093e285`, tree clean.
- **The design bundle is three generations that disagree with each other (2026-08-04).** Precedence,
  newest first — now written into `docs/design/README.md` so it does not have to be re-derived:
  1. **`FEATURES.md`** — the arbiter. Eleven nav rows *including* **Unity Assets**, dated revision
     notes (§5.3's content-derived categories, 2026-07-30).
  2. **`Lodestash Prototype.dc.html`** (Jul 23) — its `navItems` array holds **ten** rows and
     **no Unity row at all**: `grep` finds neither `Unity Assets` nor `Unity Libraries` in the file.
     Favorites is present. Building the Unity screen off the prototype would build the wrong thing.
  3. **`screenshots/`** — older still; every shot has a Unity row and no Favorites.

  The prefixes on the screenshots are **frame numbers inside a named sequence, not revisions**:
  `01-grid`, `01-pin`, `01-remove` and `01-rm` are byte-identical (same md5), because frame 1 of
  four different flows is the same untouched library screen. The *last* frame is the interesting
  one — `05-grid` shows the pack-scoped library with `Add all → N to project` and the §5.6
  duplicate-on-import toast.
- **Only 7 of ~64 screenshots were mirrored, on purpose.** `DesignSync.get_file` returns base64
  **inline** for anything under ~50 KB and only persists larger payloads to disk, so a bulk pull
  spends the reader's context on image bytes — three of ten in one batch came back inline. Pull
  them individually by name when a specific screen is being built. See
  `docs/design/screenshots/README.md`.
- **The e2e harness ran against a stale binary, and said nothing.** `harness.mjs` launches
  `target/debug/lodestash-desktop.exe` and never builds it, while Vite is rebuilt every run — so a
  Rust change reaches the frontend's *types* while the app still serves the old JSON. The symptom is
  vicious: the component reading the new field throws mid-render, the DOM freezes half-patched, and
  you get a **stale 100-card grid next to a correct result count of 2**, which reads like a caching
  bug anywhere but here. Cost three full suite runs to find. `launch()` now mtime-checks the binary
  against `crates/*/src/**.rs` and refuses to start, naming the file and the build command.

- **546 orphaned package rows (dev catalog, 2026-08-02).** Live assets carrying a `package_id`
  but *neither* `workspace_rel` nor `package_entry_id` — no locator of any kind. No hydrate query
  returns them, and that is **correct**: sampling 400 of them found **0 files present** at
  `source_root/rel_path`, so surfacing them would put unopenable entries in the grid (no
  thumbnail, `lodestash://file` 503, an inspector path that does not exist).
  Widening `entries_for_source` to select on "no pack locator" instead of `package_id IS NULL`
  was tried and reverted — it breaks `hydrate_and_missing_reconcile_round_trip`, which encodes
  the real invariant: *package assets stay out of the folder hydrate because their bytes are not
  under the source root.*
  So this is a **data** question, not a query one: rows recorded against a pack before a locator
  was written. Worth an ingest-side audit (are they re-derivable from the pack manifest, or
  should they be reaped?) — not a frontend concern.

## ▶ Release 1.0 ([review](reviews/2026-11-30-release-readiness.md), [ADR-0039](decisions/ADR-0039-release-1-0-scope.md))

Scope decided 2026-11-30 (ADR-0039): Windows x64, MIT, 1.0.0, GitHub Releases, unsigned until a
certificate exists, Level 1 ships and the plugin is 1.1. Batches are the review's §8; each batch's
agent ticks its own card, and no two batches in a wave share a file.

- [x] **R1** Batch 1 — installer and identity: a per-user NSIS installer from `bun run release`
  (M2), one version 1.0.0 and the bundle's metadata (M3), `LICENSE` and third-party notices (M4),
  uninstall and what it leaves (M5), the icon set (S3), an optional sign command from the
  environment (S1's wiring) *(built 2026-11-30, [plan](superpowers/plans/2026-11-30-r1-installer.md):
  `scripts/release.mjs` runs `tauri build` (CLI 2.12.5) to `Lodestash_1.0.0_x64-setup.exe` plus a
  portable zip, `lodestash-mcp` as `externalBin` in a release overlay; `THIRD-PARTY-NOTICES.txt`
  from `scripts/notices.mjs` (cargo-about allow-list); `nsis/hooks.nsh` removes the `Lodestash`
  folders and credentials only when the box is ticked (`scripts/nsis-hooks.test.mjs`);
  `icons/app-icon.svg`; `LODESTASH_SIGN_COMMAND`. Not run here: install and uninstall, R7's)*
- [x] **R2** Batch 2 — Unity import correctness: a Level 1 import keeps the references inside what
  it copies (M6), the tray's result names what it could not carry (S5), ROADMAP and MILESTONES say
  1.0 ships Level 1 (M7). *As built 2026-11-30 ([plan](superpowers/plans/2026-11-30-r2-level1-guids.md),
  [ADR-0040](decisions/ADR-0040-level-1-carries-each-files-meta.md)): each new file brings its own
  `.meta` (beside its source, or its pack's `asset.meta`) unless the project's scanned GUIDs or
  this run already hold it — `unity_meta.rs`, `file_copy.rs`; the result adds `guids_kept`,
  `guids_reassigned`, `outside`, and the toast says `left` and the references it could not keep
  (`importedLine`); `tests_level1_guids.rs` and the app gate's import run prove it.*
- [x] **R3** Batch 3 — diagnostics and About: a log file and a panic record (M8), About and Help
  (M9), the release-notes link (S10) *(built 2026-12-01, [plan](superpowers/plans/2026-12-01-r3-logs-about.md):
  `crates/lodestash-log` — `lodestash-app.<date>.log` / `lodestash-mcp.<date>.log` in
  `%LOCALAPPDATA%\Lodestash\logs` (inside a `LODESTASH_*` override's profile, or none), seven kept
  (`tracing-appender`), every line through `redact`, a panic's message, location and backtrace
  recorded (`install_panic_hook`); `no_secret_in_logs` checks the file too. Settings' ABOUT
  (UI-SPEC §11.8, contract state `settings+about`): `app_info` and `open_app_place` (`Ui`), the
  build from the desktop's `build.rs`, User guide ↗ and Release notes ↗ through `open_external`, no
  update check)*
- [x] **R4** Batch 4 — first run and media: the ONNX Runtime usable after its in-app download
  without a restart (M10's fix), HDR and EXR previews (S4). *As built 2026-12-01
  ([plan](superpowers/plans/2026-12-01-r4-runtime-hdr.md)): the suspicion was real — `ort` fixes its
  runtime path on first use, and with none chosen it took Windows' own `System32` 1.17 runtime and
  kept it. Now nothing asks `ort` until a runtime is chosen (`lodestash_ai::runtime::ready`); the
  download binds the verified DLL (`models::use_runtime_in`) and the embedders retry at once
  (`models::installs`, the query slot and the idle lane) — `tests/runtime_after_install.rs`. `image`
  gains `hdr` and `exr`; float pictures are tone-mapped at the decode seam (`raster::tone_map`,
  extended Reinhard) — `an_hdr_previews_tone_mapped`, `an_exr_previews_…`. The clean-VM proof is R7's.*
- [x] **R5** Batch 5 — scale and data safety: the 100k rehearsal (M12), snapshot churn bounded (S9),
  daily catalog backups and an integrity check (S2). *As built 2026-12-01
  ([plan](superpowers/plans/2026-12-01-r5-scale-safety.md)): `tests/scale_rehearsal.rs` (ignored)
  measures 100k synthetic files — numbers and budgets in IDENTIFICATION-AND-SEARCH §9. The churn was
  real (42–49 snapshot rebuilds a minute while a kick wrote vectors, median AI search 368–496 ms);
  the engine's readers now rebuild at most every 10 s (`bound_snapshot_rebuilds`; 6 a minute,
  median 250–260 ms). A daily `VACUUM INTO <catalog>.daily-<stamp>.bak` on a quiet writer, newest 3
  kept, migration backups out of reach; `quick_check` before the open, a damaged catalog starts
  `catalog_damaged` and the person restores the offered backup (`restore_catalog_backup`, the
  damaged file moved aside) —
  [ADR-0041](decisions/ADR-0041-daily-catalog-backups-and-an-integrity-check.md), drawn as
  `damaged` / `damaged+ask`.*
- [x] **R6** Batch 6 — words: the user guide and README's install section (M11), the changelog (S6)
  *(written 2026-12-01, [plan](superpowers/plans/2026-12-01-r6-words.md)): `docs/USER-GUIDE.md`
  rewritten for a person — eleven task sections, every quoted label grepped in `web/src`; the
  account-sync tip and the old bytes switch gone; Backups marked `<!-- R5 -->` until R5 lands.
  README's **Install** section; `CHANGELOG.md` with 1.0.0's contents and known limits; HANDOFF
  §3 and §5 point at them. Docs only.)*
- [x] **R8** Spec gaps found writing the guide (R6's report, 2026-12-01) — the app falls short of
  its own spec: (a) no way to mark an asset **Confirmed**, though the lifecycle ends there
  (DATA-MODEL §8) and the sidebar offers a Confirmed filter; (b) an unavailable library has no
  banner and no sidebar ✕ (UI-SPEC §11.1, §0.2); (c) appraisal does not follow the screen —
  `Engine::set_appraise_focus` has no caller outside tests (UI-SPEC §3). *As built 2026-12-01
  ([plan](superpowers/plans/2026-12-01-r8-spec-gaps.md)), each drawn first (state
  `library+unavailable`; anchors `inspector.confirm`, `bulk.confirm`): (a) the inspector's status
  line ends in **◆ Confirm** / **Unconfirm** and the bulk bar gains **◆ Confirm** / **◇ Unconfirm**,
  through the existing `Ui` `set_confirmed` — now logged (`Catalog::set_confirmed_logged`, op kind
  `set_confirmed`, only the assets it changed) so Undo and Ctrl-Z reverse it; no MCP tool. (b) a
  danger band per unavailable library over the Library (**Relink…** → Settings, ✕ for the
  session) and a red ✕ on its dimmed sidebar row, from `list_sources`' `state`. (c) new `Ui` read
  `set_appraise_focus` (`POST /v1/identify/focus`) feeds `Engine::set_appraise_focus`; the
  Library sends the cards in view, then the rest of the page, 400 ms after it settles
  (`features/library/focus.ts`).*
- [x] **R9** Agent approvals as specified (R6's report): the approval modal with a per-asset tag
  diff (UI-SPEC §11.6b) — today a waiting job is a line in the jobs dock and AGENT REQUESTS shows
  only its label; and a setting for `agent_producer_id` instead of editing `config.json`
  *(drawn and built 2026-12-01, [plan](superpowers/plans/2026-12-01-r9-approvals.md)): the
  approval prompt (`ApprovalDialog`, `ApprovalFlow`) opens by itself on a waiting request, oldest
  first, and from **Review…** in the jobs dock and AGENT REQUESTS; it shows the engine's new
  `approval_preview` (`Ui`, read-only: per asset the agent's tags added / removed / kept against
  what is stored now, the caption, other sources left, a stale revision) with Later, Deny and
  Approve; Approve keeps the one-second focus guard, armed again when the prompt opens. Settings →
  MCP → AGENT VOCABULARY's **Agent producer** writes `agent_producer_id` through `update_settings`
  (`agent_producer_problem`: never one of the app's taggers' names), re-checked when a waiting
  write is approved. States `approval`, `jobs+waiting`.)*
- [x] **R10** First appraisal at 100k takes about 19.5 h (R5's measurement, IDENTIFICATION-AND-SEARCH
  §9): the idle lane embeds about 1.5 vectors/s per space (8 assets every 4 s by design), and a kick
  spends 58 ms per unit re-counting the backlog for its progress bar. Raise the idle lane's pace
  while the machine is idle, count the backlog incrementally, and re-measure
  *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r10-appraisal-pace.md),
  [ADR-0042](decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md)): two paces
  (`crate::pace`) — ADR-0014's duty cycle while someone has asked the app anything in the last 30 s
  (`Engine::note_request`, called by the router; a refetch the web marks `x-lodestash-cause: feed`,
  the focus report and the plugin poll do not count), and while nobody has, a turn every 50 ms
  with slices of 32 that stop at their next asset when someone asks. A kick counts its job by each
  unit's assets (`Catalog::identify_pending_among`), a slice's vectors go in one transaction
  (`upsert_embeddings`), the picture zero-shot is kept between tag slices. 100k with the stand-ins:
  19.5 h → ~16 min while nobody uses the app (polite pace unchanged); kick vectors 2.6 → 181–209/s.*
- [x] **R11** Traits' Mapping tab can draw two raw-tag rows with one key (Svelte
  `each_key_duplicate`) when one word sits in two namespaces — R9 hit it with agent tags left in the
  gate's profile ([plan](superpowers/plans/2026-12-01-r9-approvals.md), *Not done*). A real catalog
  can hold that; key the rows by namespace and value, and test it. *Fixed 2026-12-01: `RawTagRow.key`
  (trait or tag, namespace, value) keys the list (`traits.ts`, `MappingTab.svelte`); a vitest case.*
- [x] **R12** A complete, current release build, proven as far as possible without installing it:
  `bun run release` from `main` with R2–R11 in, the artifacts kept with their hashes, and the app
  gate and an MCP session run on the release binaries *(as built 2026-12-01,
  [plan](superpowers/plans/2026-12-01-r12-release-smoke.md)): artifacts from `a946a71` in
  `G:\GameDev\lodestash-release-artifacts\1.0.0-a946a71\` (HANDOFF §3); the notices gained 9
  crates (R3's `tracing-appender`, `symlink`; R4's `exr` and its 6), the allow-list held. The app
  gate takes `LS_APP_BIN` (a release exe: its embedded UI, the `lodestash-mcp` beside it) and
  checks on either build ABOUT's version, build and notices, the log file in the profile, and a
  stdio MCP session; on a release, a windowed exe and the embedded UI. Found: the relink check
  raced its own file moves against the Library's thumbnails (fixed in the gate); log files are
  dated in UTC (documented, `the_files_date_is_utcs`). Install and uninstall remain R7's.*
- [x] **R13** Each picture goes through SigLIP twice (its vector, then the zero-shot tags on a
  384 px preview) and each clip through CLAP twice (R10, *Choices* 7) — with real models on a CPU,
  about half of a first appraisal. Score the zero-shot off the stored vector where it is the same
  embedding, keep staleness and model changes right, count the encoder calls, re-measure
  *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r13-one-encode.md),
  [ADR-0043](decisions/ADR-0043-zero-shot-tags-read-the-search-vector.md)): the zero-shot scores
  `Catalog::current_vectors` (its own model, `embedding_dirty` clear); while one runs the tag queues
  wait for a picture's or clip's vector (`Catalog::tag_queue_after_vectors`); an asset with none
  coming is encoded once by the tag stage, which keeps the vector (`FreshVector`); a vector that
  replaces a different one re-queues the tags (`EmbeddingRow::retags`); the 384 px preview is drawn
  only for a captioning tagger (`Tagger::captions`). Clip inputs were identical; a picture's are
  when it fits 384 px — the repo's 136 larger pictures differ by ~0.65/255 a channel at SigLIP's
  input. Encoder calls per picture and per clip vector: 2.00 → 1.00; real-model estimate halved
  (IDENTIFICATION-AND-SEARCH §9). No re-queue when a model id changes — older gap, left.*
- [x] **R15** A model change or a first model install re-does the library (R13's report): today a
  model id change re-embeds and re-tags an asset only when it is next asked about (re-identify, new
  bytes), and AI search looks vectors up by the query model's id — so after a model update, or
  installing SigLIP after a library was tagged by name, most of the library keeps its old vectors and
  tags. Re-queue every asset whose stored vector or tags are of another model (or none), at the
  polite/brisk pace (ADR-0042), and say so in Settings' model row
  *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r15-model-change.md),
  [ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md)): once per space and model
  (`catalog_meta` `requeued:<space>`), the writer walks the library 5,000 ids a transaction
  (`Catalog::requeue_window`) — the idle lane one window a working turn while it identifies, a kick
  the whole walk first — raising `embedding_dirty` where the space's vector is missing or another
  model's and `tags_dirty` where a picture or clip has no zero-shot tag of the current model; nothing
  else is written, so a person's and an agent's tags stand. A new vector replaces the old model's
  in its space (`upsert_embeddings`); AI search reads only its query model's. Settings' model row
  reads *re-indexing N assets for this model* (`ModelRow.reindexing`, `space_owed`) until the lane
  ends the mark. At 100k: the walk 398 ms in 20 windows (median 10.8 ms, max 78 ms); Settings' count
  76 ms (IDENTIFICATION-AND-SEARCH §9). With auto-identify off the next ✦ walks; a change of the
  person's own tagger re-queues nothing.*
- [x] **R14** Agent safety from the release review: ALLOWED ACTIONS' read-only preset (L11,
  ADR-0039 §7) and a credential per agent destination (L7) *(drawn and built 2026-12-01,
  [plan](superpowers/plans/2026-12-01-r14-agent-safety.md),
  [ADR-0044](decisions/ADR-0044-a-token-per-agent-destination.md)): **◇ Read-only** beside ALLOWED
  ACTIONS switches off, in one `update_settings` write, every tool whose catalog effect is not
  `read` (`readOnlyPreset`), never a read on, with the toast's Undo. Each destination can hold its
  own token (`lode-dst-…`; `regenerate_destination_token`, `reveal_destination_token`,
  `revoke_destination_token`, `Ui`): kept in Credential Manager as
  `mcp_destination_token.<id>.Lodestash` on the person's profile, handed to the `--http` child
  (`LODESTASH_MCP_DESTINATION_TOKENS`) or set by a stdio host (`LODESTASH_DESTINATION_TOKEN`),
  forwarded as `X-Lodestash-Destination-Token`; the app compares it in constant time and answers
  that destination's consent alone (`Caller::Destination`, `egress::agent_may_receive_as`), a token
  it no longer holds `401`; removing the destination deletes it; `redact` knows the prefix; the
  uninstall hook enumerates `mcp_destination_token.*` with `CredEnumerateW`
  (`nsis-hooks.test.mjs` builds and runs it on test credentials). States `settings+mcp+readonly`,
  `settings+mcp+token`.*
- [x] **R16** Engine tests that fail under load: `tests_integrity::a_restore_moves_the_damaged_file_aside_brings_the_backup_in_and_opens_it`
  (R15 saw 2 of 4 full runs, 1 of 12 alone, 1 of 30 with R15's path disabled), and R14 saw
  `tests_appraise::the_appraise_focus_puts_what_is_on_screen_first` and another engine test fail
  under load on `main` itself. Find each cause (a bound, a shared cache, a file handle still open
  on Windows) and fix it; CI is paused, so the local suite is the only check
  *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r16-load-flakes.md)): each reproduced
  under load, its cause shown, and measured again beside the same load. **Restore** — a product
  race, not a handle: the writer answered `restore_catalog_backup` before moving the status off
  `catalog_damaged`, so the operation's settle wait ended at once and answered "damaged" (or
  `starting`) for a restore that worked; `await_restore` now sets `Starting` first (A/B 13 in 400 →
  0 in 400). **The audio embed slice** — the log-mel multiplied a dense 64 × 513 filterbank, ~0.5 s
  of a clip's 0.62 s in a debug build; `melspec::mel_bands` sums each band over its own bins, the
  same `f32`s to the bit (0.14 s a clip; the focus test 4.5 → 1.6 s). **The lane hurries** (R10's
  test and R15's re-index twin) — told by a slice larger than a polite one and the next inside a
  time a polite lane cannot reach, not by "40 vectors in 4 s" (with the module: 8 in 20 → 0 in 20).
  **Snapshots** (core) — the process-wide 3-entry cache was evicted by parallel tests; a test that
  asserts identity takes `SnapshotCache::private()` through the same code (1 in 100 → 0 in 100).
  **The feed** (api) — `Skip` missed heartbeat ticks instead of bursting them, which dropped a
  reading client after a stall; its test on tokio's paused clock with a stall of its own; and
  `creating_a_taxonomy_is_announced` found on the way, its 600 ms "quiet" settle replaced by
  matching generations (4 in 120 → 0 in 120). `tests_level1::skip_and_overwrite…` not reproduced
  in 120 loaded runs; unchanged.)*
- [x] **R17** The model docs a 1.0 user reads match the app (R6, *Not done*): MODEL-GUIDE and
  AI-MODELS-BY-GPU checked against 1.0, each with an "In 1.0" box and the design marked as later;
  USER-GUIDE §5 links them; AI-PIPELINE §2's v1 "three scopes" rewritten; README's doc map says who
  each doc is for *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r17-model-docs.md);
  docs only): the boxes say one CPU set (`models_status`' `device`, no execution provider), the
  pinned sizes (412 / 163 / 121 MB), no restart after a download (`use_runtime_in`), the re-queue
  (ADR-0045), first-appraisal time as IDENTIFICATION-AND-SEARCH §9 measured and estimated it, which
  media SigLIP tags (`zero_shot_reads_vector`), and exactly what a cloud request carries
  (`build_prompt`, `drain_api_tags`); GPU tiers, WD, PANNs/YAMNet, Whisper and Ollama-in-Settings
  marked not in 1.0. AI-PIPELINE §2 now scopes v2's work by the kick (`identify_backlog`,
  `identify_asset`), the idle lane (`IdleLane::work`), the focus (`set_appraise_focus`) and the
  re-queue (`requeue_spaces`); `flag_identify_all` / `flag_identify_untagged` are named as having no
  caller. Also fixed: ENGINE-API's stale `download_model` row, §9's model name, models' size in
  *Uninstall*. Found, not fixed: the Auto-identify switch reaches the background only at the next
  start (`IdleLane::new`); a failed cloud asset is finished with file-name tags (`FilenameTagger` as
  the fallback), uncapped after a hard error; Test's tooltip says "text request".*
- [x] **R18** The three AI bugs R17 found: the Auto-identify switch reaches the background without a
  restart, and a profile saved before the key loads it on; a failed cloud asset is left queued, never
  tagged by its file name; Test's tooltip says it sends a picture *(as built 2026-12-01,
  [plan](superpowers/plans/2026-12-01-r18-ai-bugs.md)): the idle lane reads `auto_identify` at every
  working turn (`IdleLane::follow_settings`, replacing `pick_up_installs`) — off lets its embedders
  go, on resolves them once — tested both ways through the real writer
  (`tests_auto_identify.rs`); `auto_identify` is `#[serde(default = "default_true")]`, and a test
  walks every `bool` in `AppConfig` for a serde default that disagrees with `Default` (none other
  did). The cloud drain's fallback is the Ollama VLM only (`local_fallback`); with none, a hard
  error records a `tags` failure (ADR-0028, the key redacted) and ends the run after one request, a
  throttle that outlasts its retries records nothing and ends the run, and nothing is written in a
  failed asset's place — no file-name tags, no zero-shot alone (`appraise/tests_cloud.rs`, a
  loopback endpoint). Test's tooltip is `testTitle`, with a DEVIATIONS row. Docs: AI-PIPELINE §2,
  §5.1 (R17's recorded gap removed), DATA-MODEL §8.1, MODEL-GUIDE's cloud steps, USER-GUIDE §5,
  CHANGELOG.*
- [x] **R19** A current 1.0.0 release from `main` with R13–R18 in, re-proven the way R12 did it:
  `bun run release`, the artifacts kept with their hashes, the app gate on the portable zip's exe
  and the stdio MCP session on the release `lodestash-mcp` *(as built 2026-12-01,
  [plan](superpowers/plans/2026-12-01-r19-release-rebuild.md)): artifacts from `86184d2` in
  `G:\GameDev\lodestash-release-artifacts\1.0.0-86184d2\` (HANDOFF §3); the notices are
  byte-identical to R12's (448 crates; R16's `test-util` is a dev feature, `Cargo.lock`
  unchanged), the allow-list held. Release gate 1,429 checks, 0 failed (106 states, 1,238 of
  1,238 anchors); nothing to fix. R14's Read-only and own-token path ran on the release over
  `--http`; its stdio side and R18's lane following the switch are the Rust tests', not the
  release gate's.*
- [x] **R20** Import undo, export undo and Overwrite never destroy a file the person changed
  ([pre-release review](reviews/2026-12-01-pre-release-review.md) S1): records keep no size or hash,
  undo `remove_file`s whatever is at the recorded path and Overwrite replaces it — so an edited copy,
  or the person's own file now at that name, is lost outside the Recycle Bin *(as built 2026-12-01,
  [plan](superpowers/plans/2026-12-01-r20-undo-keeps-changes.md),
  [ADR-0046](decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md)): M44 records each
  written file's length and BLAKE3 (a Level 1 copy and its carried `.meta`, an export copy, an
  acked file where it landed); undo removes only a file that still matches, to Delete's recycle
  bin, its `.meta` with it, and keeps a changed one, one recorded before M44 and one on a drive
  with no bin — records and all — counted in `UndoneBatch.kept_changed` / `kept_unverified` /
  `kept_no_bin`; Overwrite replaces only a matching copy (judged at kick-off and again just
  before the rename, which stays a rename — recycling first would empty the name and let Unity
  drop the `.meta`'s GUID). Not done: an export still writes over a same-named file in its
  folder — a card of its own.*
- [x] **R21** Agent writes behave as the guide says (pre-release review S2, S3): `add_tag` is an
  ungated agent write under an upgraded profile's `open` vocabulary, and an agent's
  `identify_asset` can start a billed cloud tagging run with no approval *(as built 2026-12-01,
  [plan](superpowers/plans/2026-12-01-r21-agent-writes.md),
  [ADR-0047](decisions/ADR-0047-an-agents-writes-and-runs-wait-for-the-person.md)): `add_tag` is
  `Gated`; an agent's is a one-tag `write_tags` (`agent_add_tag` → `park_tag_batch`, job kind
  `add_tag`) — the producer required and credited, the policy held, the revision pinned, the R9
  prompt's preview, the allow-list re-checked at approval; the person's writes at once as before.
  An agent's `identify_asset` never calls the cloud tagger (`AppraisePlan::may_use_cloud`): with
  cloud tagging on its tag stage is left to the person's run, as the idle lane leaves it. MCP and
  REST give the same refusal and the same job (`lodestash-mcp/tests/e2e.rs`); a counting loopback
  endpoint sees no request from an agent's identify and one an asset from the person's
  (`ops/tests_agent_writes.rs`); the app gate parks, denies and approves an `add_tag` over the real
  `lodestash-mcp`.*
- [x] **R22** Export to folder never replaces a file already there (R20's report, ADR-0046's *Not
  done*): `copy_files` still overwrites a same-named file in the destination folder, a destructive
  write of the person's own file outside the Recycle Bin. Take the next free name instead, as Level 1
  does (`free_name`), and say so in the toast *(as built 2026-12-01,
  [plan](superpowers/plans/2026-12-01-r22-export-no-overwrite.md)): `copy_files` names each copy
  with Level 1's own `safe_name` and `free_name` (`Rock.png` → `Rock 1.png`; a file, folder, link
  or `.meta` of the name, or this run's other picks, without case) and writes it with
  `write_atomically` (temp file, then a hard link that refuses a taken name — the next free name is
  then tried); the history records the name used and the fingerprint of the bytes as written, so
  `undo_export` bins exactly that file. `ExportResult.renamed` (additive) and the toast
  (`exportLine`: *· 1 saved under a new name — its name was taken*, still green). The agent's
  approved export runs the same copy. Also: what was written before a failed write is now recorded.
  Not done: an exported copy no longer keeps its source's modification time (plan choice 3).*
- [x] **R23** The final 1.0.0 build from `main` with R20–R22 in, re-proven the way R19 did it,
  and the release exe proven to upgrade a v31 catalog — the owner's real one is schema 31
  *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r23-final-build.md)): artifacts from
  `64277d9` in `G:\GameDev\lodestash-release-artifacts\1.0.0-64277d9\` (HANDOFF §3); the notices
  byte-identical to R19's (448 crates, no `Cargo.lock` or manifest change), the allow-list held.
  Release gate 1,430 checks, 0 failed (106 states, 1,238 of 1,238 anchors); ABOUT reads catalog
  schema 44; the stdio MCP session on the release `lodestash-mcp` answered. A catalog written by
  `v1-final`'s own `lodestash-core` (tags, collections, favourites, a rating, a confirmation) in a
  temp dir, opened by the release `--serve` under every `LODESTASH_*` override: `ready` at schema
  44, `catalog.db.v31.bak` beside it with every table row-for-row the v1 file's, and tags,
  collections and favourites read back unchanged through `/v1`. Nothing to fix.*
- [x] **R24** Code quality, the engine side ([review](reviews/2026-12-01-code-quality-review.md),
  Agent A's batch): F3 — clearing the API key reports it gone when the credential store refused;
  the uncalled functions and test-only `Op` variants; stale symbol references and egui-era
  comments; lock handling in `changes.rs` / `snapshots.rs`; one test kit for the helpers copied
  across test files
  *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r24-quality-engine.md)): **F3** —
  `SecretStore::clear` answers whether the store let go, and a refused clear fails the whole save
  as `ConfigError::KeyNotRemoved` before anything is written: the key stays in use, Settings still
  says it is configured, and a restart agrees. **Deleted:** 26 uncalled functions across core,
  engine, ingest and ai, seven more that only they or their own tests called, and three writer
  commands only tests sent (the two test-only identify kicks and the withdrawn asset-level
  remove). **Left, with the reason, in the plan:** `Op::PersistScan` (`lodestash-api`'s tests
  send it), `Job::detail` (a documented `/v1` field an agent reads), `SecretVault::clear`'s
  signature (implemented in `lodestash-api`'s tests), most of the review's test-only list, and
  `flag_identify_assets` — the only code that does what ADR-0028 point 5 and DATA-MODEL §8.1 say
  `identify_asset` does to an asset's stage failures; the product's kick never calls it, so that
  rule is **not in the product** (plan, "Found, not fixed" — it wants a card). Stale references
  and egui-era comments rewritten; `changes.rs` and `snapshots.rs` read through a poisoned lock;
  `testkit` modules in `lodestash-engine` and `lodestash-core` in place of the copies of
  `SETTLE`, `engine_over` and `rec`, no assertion changed. Tests 1,218 → 1,215 (8 deleted with
  their code, 5 new); every gate in the plan.*
- [x] **R25** Code quality, the shell side (the review, Agent B's batch): F1 — the release exe
  embeds the gallery and 3.3 MB of source maps; F4, F5 — root strays and six unused workspace
  dependencies; manifests; the duplicated handshake path and struct; web dead code; TECH-STACK gaps
  *(as built 2026-12-01, [plan](superpowers/plans/2026-12-01-r25-quality-shell.md)): a release
  embeds the app only — `lodestash-api`'s `embed.rs` (`is_shipped`, the walk `build.rs` compiles
  in) leaves out `gallery.html`, `assets/gallery-*` and `*.map`: 14 files where there were 21,
  `lodestash-desktop.exe` 37,369,856 bytes where it was 40,814,592, and the release gate asks the
  exe for both and gets 404. `rayon`, `eframe`, `egui`, `rfd` 0.15, `three-d` and `egui_extras` are
  out of the root manifest; the lock file moved no package, and `cargo about --fail` passes on the
  same 448. `.gitignore`'s repeated block and a stray line of hook output are gone. One MSRV, 1.89
  (`[workspace.package]`; the engine's own number and its empty `clippy.toml` are gone, the root
  `.clippy.toml` sets nothing); `serde` out of `lodestash-ai`. Where `engine.json` is and what it
  holds live once, in `lodestash-protocol` (`handshake_file`, `platform_handshake_path`,
  `Handshake`), and `lodestash-mcp`'s tree is the same 149 packages (`tests/deps.rs` passes).
  `ReviewCard.svelte`, `isTopModal`, `kbToMb`, `mbToKb` and `jobTone` deleted. TECH-STACK names
  `walkdir`, `typescript`, the Svelte Vite plugin and `svelte-check`. Not done: nine one-line
  clippy changes the 1.89 floor asks of R24's files are allowed by a marked, temporary
  `[lints.clippy]` table in the core, ingest and AI manifests until they are made; the engine's
  uncalled `parse_range` (R24's) is still a second copy of the live parser in `routes.rs`.*
- [x] **R26** Identifying an asset again clears its stage failures, as ADR-0028 point 5 and
  DATA-MODEL §8.1 say (R24's report): `identify_asset` went through `Op::IdentifyIds` and
  `mark_for_identify`, which keeps the failure rows, so every stage queue still skipped the asset —
  a picture missing at first identify, restored, then identified again kept its failures and got
  no vector. A whole-library kick must still not clear failures
  *As built (2026-12-02, [plan](superpowers/plans/2026-12-01-r26-reidentify-clears-failures.md)):
  `Op::IdentifyIds` says who chose its ids — `IdentifySet::Named` or `IdentifySet::Backlog`, no
  default. Named (the person's Identify / Re-identify on one asset or the picks, and an agent's
  `identify_asset`) flags through `Catalog::flag_identify_assets`, now one transaction: the flags
  raised and the assets' failure rows deleted together, every kind. A library's ✦ Appraise sends
  `Backlog` and flags through `mark_for_identify` as before; ✦ Identify all was not touched; Retry
  failed clears as before. An agent's `identify_asset` clears too and still sends the cloud
  endpoint nothing. No wire change. Four tests (two were run red against the old flagging);
  DATA-MODEL §8.1 has the table of the three kicks. The app gate's
  jobs check now identifies `mesh_export_final2`, so the fixture's one failure stays for the later
  checks. **Open:** one question for the owner in the plan: a selection of thousands, re-identified,
  re-runs every broken file in it.*
- [x] **R27** `tests_level1::skip_and_overwrite_hold_to_what_is_there` failed once in a full
  workspace run (2026-12-02, 1 of 5; the overwrite job's state was not `done`)
  *As built (2026-12-02): Overwrite's rename was refused ("Access is denied.", os error 5) whenever
  another process held the project's copy open without sharing its deletion — proven by
  `an_overwrite_outwaits_a_reader`, red before the fix. `replace_unchanged` (`file_copy.rs`) tries
  again for about a second and judges the copy before every attempt (ADR-0046 point 5). That this
  is what failed that one run is inferred: its job's error was not kept.*
- [ ] **R28** (owner, 2026-12-04) The inspector is open by default: with nothing selected its 300 px
  panel stays open with a short "Select an asset" note and a **Hide** button; Hide folds it to the
  26 px edge tab, kept across restarts until the tab reopens it; selecting an asset opens it
  either way. Departs from UI-SPEC §13 ("never holds 300px open to print an instruction") — update
  §13 and add a DEVIATIONS row; the app gate measures the prototype's states with the preference
  set to hidden (the prototype draws the tab) and adds one check for the open default and Hide.
  *Done so far: the stored preference — `update_ui_prefs`' `inspector_hidden` (wire, config,
  schema, `generated.ts`, tests). Not done: the panel, the Hide button, the gate, the docs.*
- [ ] **R7** The owner's: the clean-VM run (M10), the real-profile rehearsal (M13), the Codex pilot
  (S8), then publishing

## In Progress

### v2 rewrite (branch `rewrite/v2`, 2026-11-16; merged into `main` 2026-11-23, pushed 2026-11-30)

Governing docs: [review](reviews/2026-11-16-architecture-review.md) ·
[spec](superpowers/specs/2026-11-16-v2-architecture-design.md) ·
[plan](superpowers/plans/2026-11-16-v2-rewrite.md) (the plan's checkboxes are the task-level
tracking; these cards track phases).

- [x] **V2-P0** Review, spec, ADR-0021/0022/0023, plan, one reconciled prototype
- [x] **V2-P1** Core hardening — typed errors, migration lifecycle, `CatalogReader`, lookup indexes, moves keep identity, atomic project registration, robust unitypackage reads *(2026-11-16; one carry-over: the desktop writer's `Op::SetTrashed` moves to `Catalog::set_trashed_recorded` with the writer in Task 2.3 — done)*
- [x] **V2-P2** `lodestash-protocol` operation catalog; `lodestash-engine` absorbs app + writer + read model; config store; one appraisal plan and job registry *(2.1 protocol, 2.2 `lodestash-app` → `lodestash-engine` and 2.3 `Engine` — writer, read model, storage, media; S1/S3/U9 fixed — done; 2.4 config store, typed `Settings`, S2/U8/B12 fixed — done; 2.5 — `AppraisePlan` and `appraise::run` order the stages, B3/B4/B5 fixed, one `JobRegistry` with the failure text, a scan's persist on the writer's connection — done on branch `v2/p2.5-appraise-plan`, 2026-11-19, awaiting merge; the phase closes when it lands)* *Merged into `rewrite/v2` (last part `72c89ae`); the note above predates the merge — checked 2026-11-21.*
- [x] **V2-P3** `lodestash-api` derived from the catalog; UI session, request checks, SSE, bytes, static UI *(in progress, [P3 plan](superpowers/plans/2026-11-18-v2-p3-api.md): 3.1 the engine implements `Operations` and the router is derived — `identify`/`unpack` are one job each; 3.2 the UI session (`/session?code=`, cookie) and the `Host`/`Origin`/CSRF checks; 3.3 `GET /v1/status`, the `/v1/events` feed, `X-Lodestash-Gen` — done on a branch off `rewrite/v2`, 2026-11-19, awaiting merge. Not yet: 3.4 bytes, 3.5 `--serve`/static UI, 3.6 the Library's operations, 3.7 review)* *Merged into `rewrite/v2` (last part `423fd28`); the note above predates the merge — checked 2026-11-21.*
- [x] **V2-P4** `lodestash-mcp` standalone thin client with auto-launch (also retired `--mcp` and `agent_bridge.rs`)
- [x] **V2-P5** Thin Tauri shell; retire Tauri commands, `lodestash://`, old `ui/` *(2026-11-19, branch `v2/p5-thin-shell`, merged; [P5 plan](superpowers/plans/2026-11-19-v2-p5-thin-shell.md). The window is a client of the app's own server: single instance (`tauri-plugin-single-instance`), the session URL (`session_url`), a navigation rule (`may_navigate`) and the shell's own page for a start that has no UI to show. The 108 commands, `lodestash://` (`protocol.rs`), the capability file and `crates/lodestash-desktop/ui` are deleted. What those commands did that no `/v1` operation does yet — 68 of them, by screen — is the plan's "Gaps" table; each is the P7 screen's to add. Open: a normal launch does not take over a `--background` instance's window — decided and built 2026-11-23, V2-PH)*
- [x] **V2-P6** Web foundation in `web/` — contract extractor, tokens, primitives, data layer, fixture catalog, gate *(in progress, [P6 plan](superpowers/plans/2026-11-16-v2-p6-web-foundation.md): 6.1–6.5 done; 6.6 the API client, change feed and generated types and 6.7 the resource cache and mutations — done on a branch off `rewrite/v2`, 2026-11-19, awaiting merge; `generated.ts` comes from a fixture until P3 Task 3.6 exports `protocol.schema.json`. Not yet: 6.8 the fixture catalog and the app gate)* *Merged into `rewrite/v2` (last part `520587f`); the note above predates the merge — checked 2026-11-21.*
- [ ] **V2-P7** Screens rebuilt against the contract, in spec order *(in progress: the **Library screen and Inspector** are built as a static composition on fixture props and pass contract states `library` and `library+inspector` with positions — `LibraryScreen.svelte`, `AssetGrid.svelte`, `Inspector.svelte`, one `actions.ts`; [plan](superpowers/plans/2026-11-17-v2-p7-library.md), 2026-11-18. Its **overlays** — the ⚑ popover and active-filter bar (`FilterPanel.svelte`, `ActiveFilterBar.svelte`), the bulk bar (`BulkBar.svelte`), list rows (`AssetRow.svelte`), Quick Look (`QuickLook.svelte`) and the staging tray (`StagingTray.svelte`) — pass seven more states with positions, nothing deferred; [plan](superpowers/plans/2026-11-18-v2-p7b-library-overlays.md), 2026-11-19. Not yet: ~~`/v1` wiring (P6b)~~ (P6 Task 6.8), ~~the pager and list virtualisation~~ (V2-FV, V2-C6), ~~the Folders view~~ (V2-FV, V2-C3), ~~the tray's conflict and running states~~ (V2-T1), ~~the orbit viewport~~ (built 2026-11-23: V2-OV, below) ~~and real playback~~ (`web/src/state/player.svelte.ts`), and ~~the inspector's edge tab~~ (rewrite plan Task D.1). **The operations the remaining screens call** are a plan of their own, [P7 API ops](superpowers/plans/2026-11-19-v2-p7-api-ops.md), landing a slice per commit on `v2/p7-api-ops`; its *As built* section lists what exists — first the frame: `list_jobs`, `set_active_project`, `unstage_assets`, `clear_stage`, `get_ui_prefs`, `update_ui_prefs`, `open_external`; then collections: `create_collection`, `rename_collection`, `delete_collection`; typed answers and the tag facet; then Identify: `identify_backlog`, `identify_progress`, `set_confirmed`, `cloud_run_estimate`; then `duplicate_groups`, `library_stats`, `tag_graph`. Then sources, the Unity cache and packages (`list_sources`, `add_source`, `discover_packages`, `import_packages`, `pick_file` and the rest — the plan's slice 5 table). Then traits and the mapping library (slice 6a). Then Settings' models, storage and cloud endpoint (slice 6b). Then approvals, the bridge, relink and retarget, import and export history (slice 6c) — the P5 gap table is closed; what is still open is listed at the end of the plan. **The screens on those operations** — the frame's catch-up, then Trash, Favorites, Collections, Identify, Duplicates, Stats — are [P7 Screens A](superpowers/plans/2026-11-19-v2-p7-screens-a.md) on `v2/p7-screens-a`, one commit per screen; its *As built* section says what each is (all six built and gated, 2026-11-20; open: ~~Stats' Tag Graph~~ (Screens E), ~~UI-SPEC §5's queue layout for Duplicates~~ (V2-C1), and what waits on the engine — the plan's *API gaps*). **The Connect wizard, the switcher's RECENT EXPORTS, the ⚑ failed filter and Export's skip counts** are [P7 Screens C](superpowers/plans/2026-11-21-v2-p7-screens-c.md) on `v2/p7-screens-c` (2026-11-21; contract states `connect`, `connect+confirm`); the engine side of its *API gaps* — `project_candidates`, `inspect_project_folder`, `register_project` with `dest_subfolder`/`color` and a typed answer, `recent_imports` `project_id`, a fixture failure the failed filter can rely on — is [P7 API gaps 2](superpowers/plans/2026-11-21-v2-p7-api-gaps-2.md) on `v2/p7-api-gaps-2` (2026-11-22; the web uses them since P7 Screens D). **The engine's API-gaps data on screen** — a Unity card's `publisher · v<version>`, §15's TAGS IN THIS PACK / HEAVIEST IN PACK / licence and exported line (`package_details`), a source's amber `N excluded`, Apply's typed counts, ↻ Sync's result toast, and the pack browser behind **Open →** (`package_entries`, surgical `extract_package_entries`) — are [P7 Screens D](superpowers/plans/2026-11-21-v2-p7-screens-d.md) on `v2/p7-screens-d` (2026-11-22; it also wires API gaps 2 — the wizard's candidates and folder reading, Connect as one `register_project`, RECENT EXPORTS by `project_id`). **The engine side of Screens D's *API gaps*** — `exact_tag` rules stored as the tag's namespaced name (bare ones normalised at write time and by migration M38), `sync_package`'s typed result (`PackSynced`, `OpResult`), `PackEntry.media_type`, `package_entries`' folder counts and offset paging, `package_entry_preview` (an image entry's thumbnail before extraction, bounded by the build), and a fixture pack never extracted (`Stone Cliffs`) — is [P7 API gaps 3](superpowers/plans/2026-11-22-v2-p7-api-gaps-3.md) on `v2/p7-api-gaps-3` (2026-11-22). **The web on API gaps 3, and what Screens D left open** — the pack browser's folder rail, `next_offset` paging, type marks and picture preview (`package_entry_preview`); a real first extraction of `Stone Cliffs` on the app gate; ↻ Sync's toast followed by the app (`services.follows`) with its typed `OpResult`; `gaps.ts`' inert `PENDING` gone; Stats' ◉ Tag Graph on `tag_graph` (Duplicates' §5 queue not built: the prototype draws stacked cards) — are [P7 Screens E](superpowers/plans/2026-11-22-v2-p7-screens-e.md) on `v2/p7-screens-e` (2026-11-22; it also found the gate's engine loading the person's SigLIP model — an engine bug in its *API gaps*). **The engine side of Screens E's *API gaps*** — an entry's dependencies off the archive's own Unity metadata (`package_entry_dependencies`), ⇢ Add to project from the pack browser (`import_package_entries`: extract the closure, then the ordinary import), a sound entry's waveform before extraction (`package_entry_waveform`), `PackEntry` width/height/duration from its asset, `tag_graph`'s asset nodes (`assets`, bounded), and job times to the millisecond (`finished_at_ms`, `started_at_ms`) — is [P7 API gaps 4](superpowers/plans/2026-11-22-v2-p7-api-gaps-4.md) on `v2/p7-api-gaps-4` (2026-11-22; no migration). **The web on API gaps 4** — the pack browser's ⇢ Add to project with its dependency count (`package_entry_dependencies`, `import_package_entries` followed by the app to its typed `EntriesImported` and the import's own job), a sound entry's waveform (`package_entry_waveform`), the entry list's third column (`width_px`/`height_px`/`duration_ms`), the Tag Graph's asset nodes and dashed dependency links (`TagGraph.assets`, `dependency_edges`), and the jobs tray's `unseen` to the millisecond (`finished_at_ms`) — are [P7 Screens F](superpowers/plans/2026-11-22-v2-p7-screens-f.md) on `v2/p7-screens-f` (2026-11-22; open: what its *API gaps* lists)* **Checked against the code 2026-11-30 — every screen is on `main` and `DEFERRED` is empty (V2-C6); still open:** (1) ~~the staging tray's conflict and running states~~ (built 2026-11-30: V2-T1, In Review); (2) Stats' "<model> alone is N% of all triangles" insight and a heaviest asset's description line~~ (built 2026-11-30: V2-D8, `LibraryStats.most_triangles`, `heaviest_descriptions`); (3) ~~inside a pack, a prefab's hierarchy and a script's code~~ (built 2026-11-30: V2-D9 — `package_entry_hierarchy`, `package_entry_text`); ~~sizes of entries no appraisal has measured, and `EntriesImported.not_importable` by pathname only~~ (built 2026-11-30: V2-D8 — M43 `package_entry` measures off the payload header in the manifest's pass, `not_importable_guids` and the row's *not importable*); (4) ~~UI-SPEC §16.3 Level 1, the file-copy bridge with no plugin~~ (built 2026-11-30: V2-B1); (5) the owner's: an Identify tier setting and GPU model sets (HANDOFF §6)
- [x] **V2-P8** Per-stage failure state, pinned downloads, delete fence, SQL read model, MCP over HTTP, doc reconciliation *(in progress, branch `v2/p8-integrity`, [P8 engine plan](superpowers/plans/2026-11-19-v2-p8-integrity.md), 2026-11-20: per-stage failure state — M34 `asset_stage_failure`, `Catalog::record_stage_failure`, one `stage_queue` for the seven queues, [ADR-0028](decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md); results stored only against the content they were read from (`Catalog::stamp_is_current`); `stage_failures` and `retry_failed_stages` over `/v1`; model downloads pinned by SHA-256 (the ONNX Runtime download is off: no verifiable source); the delete fence compares resolved paths (`really_under_a_root`); no desktop for a window-less process under a profile override (`acts_on_the_desktop`); one separator in a file's path (`paths::under`); an Identify job counts its assets (`identify_pending_within`). 2026-11-21: the four `AssetStats` facets (M35); Identify pause/resume, throughput and estimate, real Stop (`pause_identify`, `resume_identify`); Duplicates Keep both (M36, `dismiss_duplicate_group`); a card's failure marker and filter (`AssetSummary.failed_stages`, `query_assets` `failed`); an animation clip is not a failure (M37, `nothing_to_draw`); `retarget_preview` off the request thread; a scan's cancel heard per directory; Task 8a done. Not yet: ~~the ONNX Runtime source (owner decision)~~ (NuGet, built 2026-11-23, below), ~~`bones` / `color_space`~~ (built 2026-11-22, below), ~~the rest of the SQL read model~~ (built 2026-11-22/23, below), ~~MCP over HTTP~~ (built 2026-11-22/23, below). 2026-11-22, branch `v2/p8-read-model` ([read-model plan](superpowers/plans/2026-11-22-v2-p8-read-model.md)): `query_assets`, `library_counts`, the Identify backlog counts and the byte routes answered by SQL (`catalog::listing`, `read_sql`), byte-for-byte the snapshot's answers on the fixture and randomized catalogs (`tests_read_sql.rs`); at 100k assets a read after a write 87 ms instead of ~500 ms, a thumbnail 0.3 ms instead of 436 ms; no index measured to help, so no migration. 2026-11-22, branch `v2/p8-read-model-2`: steps 5–7 — every other screen's read on SQL (`asset_detail`, `staging_tray`, reveal/open, Delete's targets, the libraries, a rescan's known sizes, `list_collections`, `package_overview` / `package_tree` / `package_details`, `duplicate_groups` and Keep both, `library_stats`, `tag_graph`, `storage_usage`), each proven equal to the snapshot (`screens_agree`, 15 of 19 mutations caught, the rest shared or equivalent), the answers recorded (`tests/golden/read_model/`), then **the snapshot deleted** (`read_model.rs`, `Engine::read`, `ReadError::Rebuild`); at 100k assets a screen after a write 33–130 ms instead of 0.8–1.1 s, warm Stats 122 ms and Packages 36 ms against the snapshot's 41 and 9. Left: ~~step 8 (the stored name key, a migration after M39) — not built~~ (built 2026-11-23, `v2/p8-read-model-3`, below); measured, it would take an unfiltered 100k page from ~60 ms to about its exact count (~19 ms) plus one page, and to the cost of its page only if totals may be approximate (owner decision; plan, *As built, steps 5–8*). The prose rewrites — `ARCHITECTURE.md`, `ENGINE-API.md` §1, `UI-SPEC.md` §0, `HANDOFF.md` (the v1 handoff archived as `HANDOFF-V1.md`) — done 2026-11-21 on `v2/p8-prose`. 2026-11-22, branch `v2/p8-mcp-http` ([MCP HTTP plan](superpowers/plans/2026-11-22-v2-p8-mcp-http.md)): **MCP over HTTP, the transport** — `lodestash-mcp --http [port]` (`crates/lodestash-mcp/src/http.rs`), MCP 2025-11-25 Streamable HTTP via rmcp's `transport-streamable-http-server` (stateless, JSON answers, no session), `127.0.0.1` only, token from `LODESTASH_MCP_TOKEN` (no token, no server), `Host` 421 / `Origin` 403 / bearer 401 before rmcp reads a byte, 4 MiB body cap, 32 in flight; same tools as stdio, proven over the binary against the real `/v1` router (`tests/http.rs`). Also: Packages' figures keyed by pack id, not name (`two_packs_of_one_name_each_count_their_own`). 2026-11-22, branch `v2/p8-mcp-settings` ([MCP settings plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md)): **MCP over HTTP, the app's side** — the engine runs `lodestash-mcp --http <port>` as its child while Settings' `mcp_http_enabled` is on (`mcp_server.rs`; the desktop's `boot::mcp_launch` attaches the binary beside the app and this process's handshake, on the person's own or a fully private profile only), with the app's token (kept until ↻ Regenerate, `secrets::OsCredential::MCP_TOKEN` on the person's profile, memory elsewhere) in the child's environment only; `mcp_server_status` / `reveal_mcp_token` / `regenerate_mcp_token` (`Ui`); the MODEL CONTEXT PROTOCOL card (`McpCard.svelte`) and contract state `settings+mcp`; proven against the built binary (`tests/supervised.rs`) and in the app gate. 2026-11-22, branch `v2/p8-mcp-allowed` ([MCP allowed-actions plan](superpowers/plans/2026-11-22-v2-p8-mcp-allowed.md)): **ALLOWED ACTIONS** — one switch per agent tool in the MCP card (`list_agent_tools` / `set_agent_tool`, `Ui` only, refused to an agent by the adapter and the engine), saved to `mcp_disabled_tools`, announced on the feed; a switched-off tool stays in `tools/list` and is refused `tool_disabled` over stdio, HTTP and REST alike (`lodestash-mcp/tests/allowed.rs`, `lodestash-api/tests/allowed.rs`). 2026-11-22, branch `v2/p8-bones-colorspace` ([bones & colour space plan](superpowers/plans/2026-11-22-v2-p8-bones-colorspace.md)): **`bones` and `color_space`, end to end** — M39 `asset.bone_count` / `color_space`; bones are the nodes a model's skins bind (FBX clusters in the parse that counts its triangles, a glTF's `skins[*].joints` off its own JSON; `mesh::model_counts`, kept as `<key>.bones`); the colour space is the `.meta`'s import setting (`metrics::meta_color_space`: `sRGBTexture`, a normal map linear, `linearTexture` before Unity 5.5; 64 KiB bound; read, never written), unknown with no `.meta`; `METRICS_VERSION` 2 with per-version media types (`REMEASURE_MEDIA`), so the idle lane re-reads models and pictures, not sounds; `AssetStats.bones` / `color_space`; the stat block's Rig and Color space rows on real data (fixture values, a gate behaviour, three REAL_DATA exemptions gone). Left: ~~an in-pack or extracted texture's colour space (its `asset.meta` is in the archive)~~ (built 2026-11-23, M40, V2-P7-PP), and the owner questions in the three MCP plans. 2026-11-23, branch `v2/p8-read-model-3` (plan, *As built, step 8*): M41 `asset.name_key` + `idx_asset_name_key`, kept by the four writers of a primary file's path (`set_name_key`) and backfilled by the writer 5,000 per quiet second (`backfill_name_keys`; the Rust order answers until `name_keys_complete`); `query_assets`' filters, size tiers, triangle buckets, name search, order and page cut in SQL (`listing_page`), a page in name order read off the index; totals exact to 10,000 and a lower bound past it (`AssetPage.total_is_lower_bound`, owner decision 2026-11-23; the web's `10000+ assets`, `n+ of N shown`, `Page x / y+`); every page equal to the Rust path's on five synthetic catalogs (`the_sql_order_answers_as_the_rust_order_*`), the recordings unchanged, 14 of 14 mutations caught. 2026-11-23, branch `v2/p8-ort-nuget` ([P8 engine plan](superpowers/plans/2026-11-19-v2-p8-integrity.md), *As built*): **the ONNX Runtime downloads again, from NuGet** — `Microsoft.ML.OnnxRuntime` 1.22.1 pinned by the registry's SHA-512 (`models::ORT_ARCHIVE`, `Hash::Sha512`) and the two win-x64 DLLs by path and SHA-256 (`ORT_DLLS`), extracted by `install_runtime`; win-x64 and the person's own profile only (`ort_target`), other platforms manual. Same branch ([MCP settings plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md), *As built*): **a crashed MCP HTTP server restarts by itself** — `mcp_server::RESTART_WAITS` (1, 2, 4, 8, 16 s), tries back after `STEADY` (60 s up), then `failed` until a setting changes; never while switched off or leaving; `McpServerState::Restarting` and `McpServerStatus.restart` over `/v1`, `↻ restarting` on the card)* **Checked against the code 2026-11-30: every part is on `main`** (`Catalog::record_stage_failure`, `stamp_is_current`, `really_under_a_root`, `listing_page`, `backfill_name_keys`, `mcp_server::RESTART_WAITS`, `models::ORT_ARCHIVE`; `read_model.rs` gone). What is left is the owner's, not built work: MCP over HTTP's browser origins and when to claim MCP 2026-07-28 ([MCP HTTP plan](superpowers/plans/2026-11-22-v2-p8-mcp-http.md), *Open questions* 2 and 4), a credential store on Linux/macOS ([MCP settings plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md), *Open questions* 2), a bulk switch for ALLOWED ACTIONS ([allowed-actions plan](superpowers/plans/2026-11-22-v2-p8-mcp-allowed.md), *Open questions* 2) — HANDOFF §6
- [x] **V2-R1** Boundary review fixes (2026-11-17, [ADR-0024](decisions/ADR-0024-the-boundary-fails-closed.md)) — the protocol, MCP server, HTTP API and config store resolve absent, stale and ambiguous input in the closed direction. Three slices, below
- [x] **V2-R1a** MCP trust and launch — a handshake is an address only while its process is alive (`pid_alive`, checked before the version and before the token is sent; the desktop's `remove_handshake` on a clean exit), the handshake's `exe` is the last and a constrained candidate (`trusted_exe`), one launched app at a time (`Launcher`, the retryable `app_starting`), the server leaves within a second of stdin closing, and paths a model reads show the home directory as `~` *(2026-11-17)*
- [x] **V2-R1b** Settings and config store — a Settings write changes only what it says (an empty `api_key` keeps the key and `clear_api_key` removes it; `api_max_per_run` and `api_base_url` are kept when omitted, so a write can no longer uncap a run by leaving the cap out); a config that could not be read is never treated as corrupt or written over (`ConfigStore::unreadable`, `config_unreadable` in the engine report); a second instance that was refused the catalog reads the config and cannot write it (`open_read_only`); observers hear commits in commit order; a failed save restores the credential store (`restore_key`); the config file is `0600` on Unix *(2026-11-17)*
- [x] **V2-R1c** API gate and MCP↔REST defaults — the allow-list gate and the search handler ask one function which operation a request is (`operation_for`: the decoded, last `mode`), so an encoded `mode` no longer reaches a tool that is switched off; the gate reads the operation catalog (`agent_tool_names`) instead of a list of its own; a REST import without `with_dependencies` brings the dependency closure, as the MCP tool does; `get_asset_preview`'s description says what it returns; `tests/protocol_catalog.rs` counts a route as reached only when its handler answered *(2026-11-17)*

## In Review

- [x] **V2-D14** Designs 14 — designs 13's and 11's *Not done* *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-designs-14.md))*: **sort inert while an AI ranking is
  shown** (UI-SPEC §2 item 2), drawn first (`library+ai+results` measures `library.sort`) and built
  — `Select`'s `unavailable` (struck, 35 %, in the tab order, the reason its tooltip), the ⋯ menu's
  sort rows likewise, and the AI result asked in ranked order (`SORT_UNDER_AI`); **§5B's "or
  nothing"** ([ADR-0038](decisions/ADR-0038-an-ai-search-can-find-nothing-close.md)) — a floor on
  each space's raw cosine (`QuerySpace`, `SIGLIP_NEAR_FLOOR` 0.07 from `zeroshot.rs`'s
  measurement, none for CLAP), one mapping for `query_assets` and `semantic_search`
  (`floored_spaces`), nothing close answering *"Nothing close in your hoard"*; **a sealed pack's
  model orbited** — `package_entry_mesh` (`Ui`, REST only), bounded as `asset_mesh`'s in-pack path,
  untextured (`entrySource`), measured on the fixture's Stone Cliffs by the app gate. Open: the
  plan's *Not done*
- [x] **V2-Q2** Three robustness fixes, each cause found and measured *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-robustness.md))*: **the design check** — a bundled face
  `error`s only on a failed fetch or decode (an injected abort reproduces CI's message), so the
  faces are inline `data:` URLs and checked on each state's own screen (`assertFontsLoaded`); 13
  states were measured within 1.5 s of one of the prototype's own timers, so the page runs on
  Playwright's clock, stopped once booted and moved only by `settle` (`stopClock`); finite
  animations are finished in the measuring task itself (`snapshotInPage`), not disabled.
  **`--background` on Linux** asks the session bus before taking the lock
  (`background::session_bus_reachable`; the plugin unwraps the bus address), headless without
  one. **Three operation summaries** lost their line continuation; a catalog test bars the class.
  Open: the plan's *Not done*
- [x] **V2-D13** Designs 13 — AI results carry a match, and the AI result header (HANDOFF §5; V2-ST,
  ADR-0029) *(2026-11-30, [plan](superpowers/plans/2026-11-30-v2-designs-13.md))*: the match
  defined first, in IDENTIFICATION-AND-SEARCH §5B and
  [ADR-0037](decisions/ADR-0037-an-ai-match-is-a-share-of-the-best.md) — a result's fused RRF
  score as a share of the best result's (`fusion::relative_match`), the best 1; SigLIP's calibrated
  sigmoid weighed with its constants read from the checkpoint and set aside. Carried on
  `query_assets` (`AssetPage.matches`, `Ui`: REST only) and on the agents' `semantic_search`
  (`match` on each result, both MCP transports); the grid's AI mode now embeds through the
  engine's one query encoder (`Engine::embed_query`, `LibraryQuery::spaces`). Drawn first
  (`library+ai+results`; `runAI`'s sample measured against its best) and built: the head's
  `✦ N ranked matches for "q"` and each card's and row's `✦ NN%`, *"NN% of the best match"* in
  words (`search.ts` `aiMatches`, `rankedLabel`; `MatchPill` `relative`). The DEVIATIONS row
  retired. Open: the plan's *Not done*
- [x] **V2-D11** Designs 11 — the orbit viewport's two gaps (HANDOFF §5; the orbit viewport plan's
  *Left open*) *(2026-11-30, [plan](superpowers/plans/2026-11-30-v2-designs-11.md))*: **a material
  on its shader ball**, drawn first (`quicklook+material`, the prototype's `ls-material`) — Quick
  Look orbits the ball `asset_mesh` already answered, now wearing slot 0, which `asset_slot_texture`
  paints with the material's albedo (`material_albedo_texture`, on disk or pulled from its pack),
  and names every map over it from the new `Ui` read `asset_material_maps` (`Catalog::material_maps`
  off the `.mat` bindings: worn, *not drawn*, *not found*); **a model still inside its pack**,
  drawn first (`unity+pack+model`'s caption) — `asset_mesh` pulls its one payload by
  `pull_in_pack` under the heavy-work slots, bounded at 64 MiB (textures 32 MiB) before the
  archive is opened, parsed by `mesh::load_untrusted_slotted`; its slots painted from the graph,
  same-pack textures pulled the same way; orbited in Quick Look and in the pack browser's pane for
  an entry with an asset. No new dependency. Open: the plan's *Not done*
- [x] **V2-D12** Designs 12 — the last four items the merged slices left (HANDOFF §5) *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-designs-12.md))*: **a near group's percentage** as drawn —
  `DuplicateGroup.similarity`, the least alike member against the keeper by the perceptual-hash
  bits the group is found by, rounded down (`read_sql::near_similarity`; IDENTIFICATION-AND-SEARCH
  §8); **a folder of missing files relinked by hand**, drawn first (`settings+missing+folder`,
  `+verdict`) — Settings' **Locate folder…**, the verdict on every missing file under it before
  **Relink N files** in one step (`relink_folder_preview`, `relink_folder`, Ui-only;
  `Catalog::relink_assets` in one transaction); **the background wake driven at its seam**
  (`background::Shell`, `second_launch`); **the lock test on every platform** (Linux under a
  display and a session bus; CI's advisory `xvfb-run dbus-run-session` step). Open: the plan's
  *Not done*
- [x] **V2-D10** Designs 10 — four items the merged slices left (HANDOFF §5) *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-designs-10.md))*: **Compare on Favorites and Identify**,
  drawn first (their cards' pick box and the Library's bulk bar — Identify's without ⟡ Stage all,
  `BulkBar` `stageable`; contract states `favorites+compare`, `identify+compare`) and built by
  lifting the Library-only gate in `LibraryApp` (`family`, `compareOffer`), the pane unchanged;
  **the palette's tags as `namespace:value`** as drawn (`paletteTags` off `list_traits`, matched as
  stored, 24 listed for `color:`); **Retarget… from Quick Look**, drawn first
  (`quicklook+archive`) — `AssetSummary.unreachable.why` `archive_missing` for an in-pack asset
  whose `.unitypackage` is gone (`ops/library.rs` `unreachable_of`, one look per archive), the
  panel's ARCHIVE and **Retarget…** on `RetargetFlow` unchanged; **a missing file's last-seen time**
  closed on the owner's drawing (PROVENANCE 2026-11-25, correction 2). Open: the plan's *Not done*
- [x] **V2-Q1** Two flakes' causes found and fixed *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-flakes.md); merged)*: `tests_watch`'s
  engine still `Starting` after 5 s on Windows CI — a new engine's `Ready` waits only on its writer
  creating the catalog (~30 ms, 43 write transactions), stretched past 5 s on a loaded runner. A
  new catalog is now built in one transaction (`Catalog::create_fresh`: 108 log frames, not 229;
  one write lock, not 43; DATA-MODEL §13), and every test's start-up wait is the one declared
  `lodestash_engine::START_UP_BOUND` (15 s, its reason beside it). The app gate's later-reload
  failure after `staging+running`: any `page.clock` call installs Playwright's fake clock in the
  whole context for good, and `fresh()`'s `resume()` had put every page of the gate on it from the
  first state — `staging+running` now runs in a browser context of its own (`ownPage`) and nothing
  else touches the clock. Open: the plan's *Not done*
- [x] **V2-B1** UI-SPEC §16.3 Level 1 — the file-copy bridge, no plugin *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-level1-bridge.md),
  [ADR-0036](decisions/ADR-0036-level-1-copies-into-the-project.md); merged)*:
  a project whose plugin has not polled its queue in the last minute (`PLUGIN_LIVE`, the poll is
  the heartbeat — `Engine::bridge_for`) has its import copied in by the engine
  (`ops/file_copy.rs`, `copy_into_project`) instead of queued: the closure's bytes read as the
  file route reads them (`import_source`, an in-pack payload pulled), written into
  `Assets/<subfolder>/` through the originals fence (`fenced_dir`, `sandbox::inside_any`), never
  over a file it did not put there (`free_name`), atomically (`write_atomically`), no `.meta`; and
  recorded as an ack is (`record_landed`), so the dup-guard, Overwrite / Skip existing, the tray
  and batch undo work unchanged. Stop lands between files. `ImportStarted.bridge` (`copy` |
  `plugin`) on both planes; the tray's running line is the drawing's *copying*, its done line and
  pace the drawing's; the wizard's Bridge row the drawing's (two DEVIATIONS rows narrowed).
  ENGINE-API §5.1–§5.7, DATA-MODEL §9, MCP-AND-ENGINES §2–§3, UI-SPEC §16.2–§17 say so. Open: the
  plan's *Not done*
- [x] **V2-D9** Designs 9 — a prefab's hierarchy and a script's text inside a pack, and three
  small fixes *(2026-11-30, [plan](superpowers/plans/2026-11-30-v2-designs-9.md); merged)*: `package_entry_hierarchy` (a prefab's
  GameObjects, nesting and component types, read from its Unity YAML in the archive by
  `lodestash_ingest::entry_contents::prefab_tree` — a line scan, no new dependency; 16 MiB, 500
  nodes, 12 components a node) and `package_entry_text` (a script's, shader's or text file's text,
  only its first 256 KiB inflated — `read_entry_head`); both `Ui`-audience, listed in the pane's
  stage place (`EntryListing`), drawn first (contract states `unity+pack+prefab`,
  `unity+pack+script`; `unity+pack+nopreview` is now the readme PDF). Fixes: an export into the
  Asset Store cache is refused naming the cache (`SandboxError::InsideAssetStoreCache`);
  `UndoneBatch.changed` counts the files an import undo deleted, not the records it forgot; the
  design check waits for the prototype's first screen before a state's first step (`booted`)

- [x] **V2-D8** Designs 8 — four P7 gaps confirmed absent *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-designs-8.md); merged)*:
  Stats' "<model> alone is N% of all triangles" insight (`LibraryStats.most_triangles`, found in
  `library_type_tallies`' own scan — `TriangleLeader`; InsetRow tone `model`) and a heaviest
  asset's `library · pack — description` line (`heaviest_descriptions`); the pack browser's third
  column for an entry no appraisal measured (M43 `package_entry.width_px` / `height_px` /
  `duration_ms`, read off each payload's header as the manifest read streams past it —
  `lodestash_ingest::entry_measure`; `ENTRY_META_VERSION` 2, so the idle lane re-reads older
  packs); and `EntriesImported.not_importable_guids`, the row's amber *not importable*, drawn first
  (contract state `unity+pack+added`). The byte size the card asked about was already read from
  the tar headers (plan §3)

- [x] **V2-D7** Designs 7 — four small Library gaps *(2026-11-30,
  [plan](superpowers/plans/2026-11-30-v2-designs-7.md); merged)*: `/` focuses
  the search box (a global keymap binding — never from a text field, never behind an overlay);
  the search mode is remembered (`UiPrefs.search_mode`, `get_ui_prefs` / `update_ui_prefs`,
  `ViewPrefs.setSearchMode`); a ranked list row carries Find similar's match chip (`ItemRow`
  `match`, drawn first — contract state `similar+list`); a folder tile reads `N folders · M
  assets` (`FolderNode.folders`, counted in `library_folder_level`'s own scan). Closes V2-C3's
  *a tile's sub-folder count* and *the match chip on list rows*, and V2-ST's *remembering the last
  mode*. Not done: the match chip on AI results — `query_assets` answers no score (plan *Not done*)
- [x] **V2-T1** The staging tray's conflict and running states (UI-SPEC §16.2), end to end
  *(2026-11-30, [plan](superpowers/plans/2026-11-30-v2-tray-conflict.md); merged)*: the dup-guard's answer is no longer all-or-nothing — `import_to_project` and
  `import_staged` take `existing` (`skip` default · `overwrite` · `ask`, `ExistingChoice`) and
  answer which picks are in the project (`ImportConflict`, `ImportStarted.skipped_existing` /
  `overwriting`), on both planes from the one catalog entry; a record counts only while its copy
  is on disk; **overwrite** replaces only a copy Lodestash recorded, inside the project, outside
  every library root and the Asset Store cache (`Standing`, `project_file`), the queue naming the
  files the plugin may write over (`replace`) and the ack taking over the record
  (`record_imports_replacing`); a completed tray import takes what landed out of the tray; a
  stopped import leaves the queue (`drop_queued_import`). The tray's amber panel
  (`ChoicePanel`) and run log (`RunLog`) built to the drawing, contract states
  `staging+conflict` and `staging+running` measured by both gates. ENGINE-API §5.3–§5.4 and §6,
  DATA-MODEL §9, MCP-AND-ENGINES §2 and UI-SPEC §16.2 say so. Open: the plan's *Not done*
- [x] **V2-S1** Batch undo never deletes an original; an early refusal reads the body first
  *(2026-11-30, [plan](superpowers/plans/2026-11-30-v2-undo-fence.md); on its branch, not
  merged)*: `undo_import` and `undo_export` hold to the fence overwrite does — a recorded file that
  resolves inside a library source root or the Asset Store cache (`sandbox::inside_any`) is kept,
  with its `.meta` and its record, and counted in `UndoneBatch.kept`; unreadable roots refuse the
  undo whole. The app reads a request body (≤ 2 MiB) before the gate or the caller check answers
  (`read_body_first`), which ends the macOS `app_unavailable`-for-`tool_disabled` failure of
  `an_agent_cannot_switch_a_tool_over_either_transport` — proven on Windows by
  `tests/early_refusal.rs`, on macOS only by CI. ENGINE-API §2 and §5.4–§5.6, DATA-MODEL §9 and
  §9.1, UI-SPEC §16.1 say so. Open: the plan's *Not done*

## ✅ Done — v2, on `main`

Merged into `main` from 2026-11-23 (the v2 merge, `c91cdd1`) to 2026-11-29; `main` pushed to
`origin` on 2026-11-30. Each card keeps its record as written; what it left open is in its plan.

- [x] **V2-D1** Designs 1 — the surfaces the prototype did not draw, drawn into it *(2026-11-23,
  branch `v2/designs-1`, [plan](superpowers/plans/2026-11-23-v2-designs-1.md)): wave A — the
  Duplicates review queue (UI-SPEC §5), Compare for 2–4 picks and SIMILAR IN YOUR HOARD by
  embedding (§13), the MCP card's AGENT VOCABULARY and FILE BYTES TO AGENTS (ADR-0032, §11.5); wave
  B — the command palette, drag-in, the Folders view, Edit tags…, Add to collection…, Find similar,
  the unreachable-file plate and Quick Look's panel — each with contract states (51 states, 682
  anchors), their anchors deferred in the gallery gate until the app conforms, and screenshots in
  `docs/design/screenshots/2026-11-23/`. The app's conformance (the plan's *App must change* per
  surface): §1 and §2 by V2-C1, §3–§5 by V2-C2, §6–§10 by V2-C3, below; not drawn: the pack browser
  and the onboarding steps as built — drawn by V2-D2, below)*
- [x] **V2-D2** Designs 2 — what was built and never drawn, drawn into the prototype *(2026-11-25,
  branch `v2/designs-2`, [plan](superpowers/plans/2026-11-25-v2-designs-2.md))*: the pack browser
  behind Unity Assets → Open → (UI-SPEC §4: folder rail, paged entries, the preview pane's four
  forms, Extract, ⇢ Add to project, ↻ Sync's toast) and first-run onboarding as built (§1: step 1
  with the typed path, the appraisal and cloud lines, Connect; step 2 running and ended) — ten new
  contract states, `onboarding` redrawn; then IDENTIFY PROFILE's local models and the
  destructive confirm, the Library's empty states (✦ Ask AI, *Press Enter to ask AI*, *AI search
  needs a model* — ADR-0029), Find similar's *needs a model* and *Nothing close*, the drop with
  nothing to add, Settings' missing files with Locate… and the verdict before Relink (ADR-0025),
  the Connect wizard's refused destination — fourteen more; then, on `main` with conform 3, the
  Folders narrow fold, the confirm on Collections' and Traits' ✕ with a refused collection name,
  Trash's row with no file to delete, the jobs dock, Traits' Mapping tab and Identify as built (the
  run's row, a failed stage), Settings' cloud, storage, requests and history cards, Pack stats'
  folders and switches, Unity's cache card, the Tag Graph's label and a collection renamed in place —
  the Library's pager and lower-bound count on a virtual library — twenty-six more (101 states,
  1102 anchors), all
  45 deferred in the gallery gate, screenshots in `docs/design/screenshots/2026-11-25/`.
  DEVIATIONS argues, on their rows, that the app should move for ON-SCREEN QUALITY's tiles,
  FILE-SIZE LABELS' track and Stats' Pack stats modal. Open: the plan's *What remains* (the rows
  that still say the prototype does not draw) and the app's conformance (*App must change*,
  §1–§21; conform 4, below, built §1–§9 and part of §11–§12 — 27 states; 23 are still deferred —
  *since built by V2-C5 and V2-C6; `DEFERRED` empty*)
- [x] **V2-D3** Designs 3 — the combined slice, drawn and built together *(2026-11-26, branch
  `v2/designs-3`, [plan](superpowers/plans/2026-11-26-v2-designs-3.md); merged)*: a list
  row's pick box, full status and inside ring (new state `library+list+picks`); Identify's WHERE THE
  BACKLOG IS; STORAGE's preview-cache cap (`CapMeter`, built); a pack line's size, *archive
  missing* / Retarget… and Extract; then the active-filter bar with every axis' chip and `10000+ of N
  shown` (new states `library+constrained`, `library+pack`), the MCP card as built (status line,
  port, token Show / Copy, host commands, the per-tool list, several destinations — new state
  `settings+mcp+two`) and the config notices (`library+config` reached by the app gate on a
  `config.json` that does not parse) — each drawn, measured by both gates (or the gallery, with
  the reason), its DEVIATIONS rows retired. Open: the plan's *What remains*
- [x] **V2-D4** Designs 4 — STORAGE as UI-SPEC §11.6's two cards, drawn and built together
  *(2026-11-29, [plan](superpowers/plans/2026-11-29-v2-designs-4.md); merged, `5cb33cb`)*: STORAGE
  CAPS split into PREVIEW CACHE (the cap, auto-purge, the preview cache and Clear) and EXTRACTED
  PACKS — WORKSPACE (keep-cached, the workspace and Reclaim…, the cached packs) in the prototype
  and in `SettingsScreen`; `settings+storage` measures both heads and the second card's start.
  Layout only: no engine, config or stored value changed. Retarget… on the card came in V2-D6
- [x] **V2-D5** Designs 5 — Settings' subtitle, and the shell's main that scrolled *(2026-11-29,
  [plan](superpowers/plans/2026-11-29-v2-designs-5.md); merged, `af6e3b2`, `1865031`)*: the subtitle names *the
  preview cache and extracted packs* (was *storage caps*) in the prototype, `SettingsScreen` and
  UI-SPEC §11; the palette's *Settings ›* jump scrolled the shell's `main` by 85 px in the app (a
  visually hidden label positioned against `main` gave it a scroll range), fixed by making
  Settings' column the containing block (`position: relative`), checked by the app gate, and the
  gallery's and app gate's column-only workarounds dropped
- [x] **V2-D6** Designs 6 — a jump to EXTRACTED PACKS, its Retarget…, and the toolbar under Compare
  *(2026-11-30, [plan](superpowers/plans/2026-11-30-v2-designs-6.md); merged)*: the
  palette's *Settings › Extracted packs* (found by workspace / reclaim / extracted) in the app and
  the prototype, in the app gate's jump check; a cached pack whose archive has gone offers
  **Retarget…** on its EXTRACTED PACKS row — Packages' own flow (`RetargetFlow`), no new operation
  — closing V2-D4's open item; the library toolbar folds by the view's width (ADR-0009 amendment),
  so Compare for four no longer spills it 89 px under the column, checked in both gates
- [x] **V2-C6** Conform 6 — the last eight deferred states, built to their drawings *(2026-11-25,
  branch `v2/conform-6`, [plan](superpowers/plans/2026-11-25-v2-conform-6.md); merged)*:
  Pack stats at the drawn 620 px (`Dialog size="stats"`, `DialogHead icon`, `Stat size="sm"`,
  `TypeLine`, `TreeRow variant="stats"`); Settings' CLOUD TAGGING, STORAGE's rows, AGENT REQUESTS and
  RECENT IMPORTS AND EXPORTS as wells (the cloud fields' 2 × 2 grid, Test's answer, Approve the green
  outline); the pager strip (`SelectButton size="sm"`), drawn only past one page; `similar+none` on
  real data (`fixture-catalog --lone-sound`). `DEFERRED` is empty; every state but `library+paged`
  (a lower bound needs 10,000+ matches) is measured by both gates
- [x] **V2-C5** Conform 5 — designs 2's last drawings, built to them *(2026-11-25, branch
  `v2/conform-5`, [plan](superpowers/plans/2026-11-25-v2-conform-5.md); merged)*: the
  Folders narrow fold (`Button size="crumb"`), a refused collection name, the jobs dock (a well per
  job; Extract selected no longer toasts), Traits' Mapping tab (`ui/SelectButton`), Identify's run
  row and failed-stage band, APPRAISAL PROBLEMS as bands, ⚑'s **! stage failed**, FILE-SIZE
  LABELS' track (`SizeTrack`), a card's and a row's pack name → Pack stats, a collection renamed in
  place, the Tag Graph's label, Unity's ASSET STORE CACHE card — 21 states left `DEFERRED`
  (`jobs`, `jobs+stopped`, `identify+paused` measured in the gallery only). *Not done:* `packstats`,
  the four Settings states (§16) and the three pager states (§21) — done by V2-C6, above
- [x] **V2-C4** Conform 4 — what designs 2 drew, built to the drawings *(2026-11-25, branch
  `v2/conform-4`, [plan](superpowers/plans/2026-11-25-v2-conform-4.md); merged)*: the pack
  browser rebuilt in the drawn structure (`ArchiveHead`, `StripBar`, `EntryRow`, `PreviewStage`),
  onboarding with its `h`, `y` row retired, the local models and the drawn `ConfirmDialog`
  (`confirm.*`), the Library's and Find similar's empty states, the drop with nothing to add,
  missing files with Locate… (the verdict replaces the field), the wizard's refused destination,
  ON-SCREEN QUALITY as tiles, Stats' pack line opening Pack stats; from designs 2's third slice the
  confirms on Collections' and Traits' ✕ and Trash's packed row. 27 states left `DEFERRED`, measured
  by the gallery gate and, where a headless profile can hold them, the app gate (`LS_APP_ONLY` runs
  it in parts). *Not done:* FILE-SIZE LABELS' track; a card's and a row's pack name → Pack stats;
  `collections+refused`, the Folders narrow fold, the jobs dock (six states still deferred, beside the
  fourth slice's) — *all built since by V2-C5*
- [x] **V2-C3** Conform 3 — the Folders view, Edit tags…, Add to collection…, Find similar and the
  unreachable file built to the 2026-11-23 drawings *(2026-11-25, branch `v2/conform-3`,
  [plan](superpowers/plans/2026-11-25-v2-conform-3.md); merged)*: the tree from *All
  libraries* (`treeRows` `root`), `Breadcrumb`, the redrawn `FolderTile`; the two dialogs as the
  540 px `ask` dialog with `who`, opened from the inspector's TRAITS and COLLECTIONS headings and
  the bulk bar too; Find similar's count over SIMILAR, a `MatchPill` per card (`similar_assets`
  `scores`), ✦ Identify now; the plate on `--grad-hatch`, Quick Look's `StagePanel`, inert actions
  struck through (`Button` `unavailable`). Eleven states measured by both gates, none of designs
  1's deferred any more; three prototype corrections (`color` is writable; a missing file states no
  time; the bulk bar wraps — PROVENANCE); the `library+compare` DEVIATIONS row retired. The virtual
  list's and the tag graph's timing tests count work and compare with a calibration run instead of
  a wall-clock ceiling. *Not done:* a tile's sub-folder count; the match chip on list rows and AI
  results
- [x] **V2-C2** Conform 2 — the MCP card's lower half, the command palette and drag-in built to the
  2026-11-23 drawings *(2026-11-23, branch `v2/conform-2`,
  [plan](superpowers/plans/2026-11-23-v2-conform-2.md); merged)*: AGENT VOCABULARY after
  ALLOWED ACTIONS in the drawn order (`SettingWell`); FILE BYTES TO AGENTS on ADR-0032's
  `agent_destinations` — the master switch moved out of ENGINE BRIDGE, a destination's name and
  Local/Remote, its two consents, the carried-over notice with Review →, the engine's answer as the
  summary (`bytesSummary`); the drawing's clear-both-on-change (v1's rule) corrected in the
  prototype to ADR-0032's (remote clears audio only; PROVENANCE). The palette hung as drawn (`esc`
  cap, caps groups, struck-through refusals, the status and keys line; `NOTHING_SELECTED`); drag-in
  drawn by `DropView`. Nine states measured by the gallery gate, seven also by the app gate (drag-in
  has no desktop there); their DEVIATIONS rows retired. *Not done:* drag-in on real data; the
  palette's tags as `namespace:value`
- [x] **V2-C1** Conform 1 — the Duplicates review queue (UI-SPEC §5), Compare for 2–4 picks and
  SIMILAR IN YOUR HOARD (§13) built to the 2026-11-23 drawings *(2026-11-23, branch `v2/conform-1`,
  [plan](superpowers/plans/2026-11-23-v2-conform-1.md); merged)*: Keep both on one member
  of a larger group kept by the engine (`dismiss_duplicate_group` `member_id`, a pair), a score per
  neighbour (`similar_assets` `scores`), `fixture-catalog --duplicates`; contract states
  `duplicates`, `duplicates+three`, `duplicates+done`, `library+compare`, `library+compare+4` and
  the redrawn `library+inspector` measured by both gates, none deferred. *Not done:* a near
  group's percentage; Compare off the Library
- [x] **V2-BC** Agent byte consent per destination and modality *(2026-11-23, branch
  `v2/byte-consent`, [plan](superpowers/plans/2026-11-23-v2-byte-consent.md); merged)*:
  [ADR-0032](decisions/ADR-0032-agent-destination-consent.md) accepted as built —
  `mcp_bytes_enabled` is the master switch over Settings' `agent_destinations` (visual and audio
  consent each, a `remote` label), applied most restrictively because a request's destination
  cannot be established (`egress::agent_may_receive`); a new install releases nothing, a one-switch
  config carries over as one unnamed visual+audio destination flagged `carried_over`
  (`AppConfig::settle_agent_destinations`); a remote-labelled destination never gets audio; every
  agent byte path asks before and after its work (`Engine::agent_bytes_for`), refusing
  `bytes_not_released` with `detail.missing_consent`; Settings' AGENT DESTINATIONS in the MCP card
  (DEVIATIONS until drawn). Proven over REST (`lodestash-api/tests/consent.rs`) and the built
  `lodestash-mcp`, stdio and `--http` (`lodestash-mcp/tests/consent.rs`). *Not done:* a credential
  per destination (so destinations could be told apart); ~~the designer's drawing of the
  section~~ (drawn, and built to it — V2-C2)
- [x] **V2-PH** Policy and handoff — three owner decisions of 2026-11-23 *(branch
  `v2/policy-handoff`, [plan](superpowers/plans/2026-11-23-v2-policy-handoff.md); merged)*: the vocabulary policy
  decided once — a config without the key loads `open`, a new one is written `extend_with_approval`
  at first open (`Loaded::Missing`), `add_tag` checked under the strict policies
  (`Op::GuardedTagBatch`), Settings → MCP's **Agent vocabulary** (DEVIATIONS until drawn),
  [ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md); `--background` on the
  person's profile holds the single-instance lock under a windowless loop and a normal launch wakes
  it into its window, signed in by a code it mints itself (`background.rs`, `on_second_launch`,
  `Profile::from_with`), [ADR-0034](decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md);
  the launched app's environment cleared to an allow-list (`launch::inherited`); Approve's
  clickjacking guard (`focusGuard`). *Not done:* ~~a test that drives the wake itself (it opens a
  window), Linux/macOS runs of the lock test~~ — both since V2-D12 (the wake at its seam; the lock
  test on every platform, Linux under a display and a session bus)
- [x] **V2-MCP** MCP asset analysis on v2 — the v1 branch `mcp-asset-analysis`'s six commits
  re-implemented on the operation catalog *(2026-11-23, branch `v2/mcp-analysis-port`,
  [plan](superpowers/plans/2026-11-23-v2-mcp-analysis-port.md) — per-commit verdicts, *As built*;
  merged)*. Agent operations on REST and MCP together: `get_asset_evidence` (geometry-only
  model views from the model's own bytes, the preview, or a text file's text; `get_asset_preview`
  gained `kind`/`view`/`views`/`max_dimension`), `get_vocabulary` (one revision, the policy,
  `writable_namespaces`), `review_tags`, `propose_vocabulary_changes`; `write_tags` held to the
  vocabulary; M42 `tag_review` (with `EXPECTED_TABLES`); approval/dispatch/cancel by
  compare-and-swap; `lodestash-mcp` attaches an answer's `representations` images; the web tag
  editor, the bulk bar and the inspector's quick-add read the person's namespaces from `get_vocabulary`
  (`PERSON_NAMESPACES` deleted; `refusal`, `tagFor`, `quickAddTraits` take the list).
  [ADR-0031](decisions/ADR-0031-bounded-agent-evidence-and-global-vocabulary-revisions.md);
  destination consent deferred, [ADR-0032](decisions/ADR-0032-agent-destination-consent.md) (built 2026-11-23, V2-BC).
  Proven over the built binary, stdio and `--http` (`crates/lodestash-mcp/tests/analysis.rs`).
  *Not done:* Codex registration and the ten-model pilot (the owner's), ~~a Settings control for
  `mcp_vocabulary_policy`~~ (built 2026-11-23, V2-PH), textured evidence views


- [x] **V2-BS1** Bug sweep 1 — five leftovers of the 2026-11-23 slices *(2026-11-23, branch
  `v2/bug-sweep-1`, [plan](superpowers/plans/2026-11-23-v2-bug-sweep-1.md); merged)*:
  a read with its own transaction joins `consistent` (`Catalog::read_txn`; `similar_page` back on
  the library reader); a trait is written in its own namespace by `+ trait`, the bulk bar and the
  editor's field (`tagFor`); a relink stays not undoable, the reason written in DATA-MODEL §6.1;
  the arrows cross a page boundary (`leavesPage`); the Folders tree folds under 900 px of the
  view's width behind ▤ Folders.
- [x] **V2-TCS** Edit tags…, Add to collection… and Find similar — the three `gaps.ts` entries,
  HANDOFF §5's missing v2 tag editor, collection picker and similar *(2026-11-23, branch
  `v2/tags-collections-similar`, [plan](superpowers/plans/2026-11-23-v2-tags-collections-similar.md);
  merged)*. **Tag editor** (`features/tags/`, `app/TagEditFlow.svelte`): tags as stored
  (`namespace:value`) by who wrote them, add / ✓ keep / + all / ✕ as the person's
  `tag_assets` / `untag_assets`, each undoable, the vocabulary (`list_traits`, `list_tags`)
  offered; one asset or the identified assets of a set. **Collection picker**
  (`features/collections/CollectionPicker.svelte`, `app/CollectFlow.svelte`): membership chips,
  a set added in one write, create-and-add with the engine's refusal under the field. **Find
  similar** (`screens/SimilarScreen.svelte`): the Library ranked by the new UI operation
  `similar_assets` (`{assets, embedded}`, bounded 1–200), saying why when empty — no model, not
  encoded yet, nothing close. `ACTION_GAPS` is empty (UI-SPEC §2 items 4a, 4b, 8; ENGINE-API §2;
  DEVIATIONS rows). Not built: §13's compare pane and SIMILAR IN YOUR HOARD (to draw in the
  prototype first).
- [x] **V2-FV** The Library's Folders view and a virtualised list — HANDOFF §5's two P7 items
  *(2026-11-23, branch `v2/folders-view`, [plan](superpowers/plans/2026-11-23-v2-folders-view.md);
  merged)*. The view toggle's third stop 📁 (`UiLayout::Folders`, kept with its place in
  `UiPrefs.folder`): a tree of the libraries' folders (`FolderTree.svelte`, the APG tree pattern)
  beside the folder the view is in — breadcrumb, its folders as tiles, its own assets as cards;
  Backspace up; a search searches the subtree. Engine: `library_folders` (one level per answer,
  paged, counted under the Library's facets in one grouped SQL scan — 104 ms for the top of a
  100k-asset library) and `query_assets` `folder` / `subtree` (ENGINE-API §2). The list draws only
  the rows in view (`listWindow`) and keeps the keyboard's place; 24–33 rows drawn of a 10,000-row
  page in jsdom. Not drawn in the prototype (`DEVIATIONS.md`); held by the app gate's `folders:`
  and `list: virtualised` behaviours. Not built: a contract state, keeping what is open in the
  tree, the tree's narrow-window fallback.

- [x] **V2-UA** Unreachable files in the Library and Quick Look, a relink's hash off the request
  thread, a pack sound played before extraction *(2026-11-23, branch `v2/unreachable-audio`,
  [plan](superpowers/plans/2026-11-23-v2-unreachable-audio.md); merged)*. A missing loose
  file is a library row again (`listing::IN_LIBRARY`; duplicates and a rescan's skip list keep to
  `PRESENT`), and a summary says when its file cannot be reached (`AssetSummary.unreachable`:
  `missing` / `library_unavailable`, from the catalog's knowledge only). Cards and rows draw the
  `file unavailable` plate; the actions that need bytes are inert with the reason; Quick Look's
  "This file isn't reachable" panel offers **Locate…** (one flow with Settings',
  `features/relink/`) or **Relink library…**, and **Copy path**. `relink_asset_preview` hashes under
  `Engine::heavy`, kept by path + length + mtime. `package_entry_audio` (`Ui`) serves a sound
  entry's verified bytes with `Range`; the pack browser's pane gets the transport. Settings' library
  relink takes a typed folder on the dialog's `503`. Gates: engine tests, HTTP range test, Vitest,
  the app gate on `--missing-file` and Stone Cliffs.
- [x] **V2-OR** First-run onboarding and relinking a missing file — HANDOFF §5's missing v2
  Onboarding (UI-SPEC §1) and relink *(2026-11-23, branch `v2/onboarding-relink`,
  [plan](superpowers/plans/2026-11-23-v2-onboarding-relink.md); merged)*. **Onboarding**
  (`app/OnboardingFlow.svelte`, `features/onboarding/`): opens when the engine's `skip_onboarding`
  is false and the catalog has no library; any dismissal writes the flag, so it never opens again.
  Step 1 lists the detected Unity cache, the libraries and the folders chosen (a typed path where
  `pick_folder` answers `503`); nothing is written until ⌕ Scan (`add_source`, `sync_unity_cache`,
  followed to their end in step 2); the local appraisal switch, the cloud said off, + Connect a
  Unity project… (the wizard), Skip setup. Contract state `onboarding` measured in the gallery and
  the app (a third app on `fixture-catalog --empty`). **Relink one file** (`catalog/relink.rs`;
  `missing_files`, `relink_asset_preview`, `relink_asset`, `SourceRow.missing`; Settings' `N missing`
  chip): the verdict before any write, only the bytes it was catalogued with (ADR-0025), an
  untouched duplicate's path taken over as a scan's step 6, everything else refused with its
  reason; no file touched (HTTP test on real files; the app gate on `--missing-file`). Not built:
  a hand bulk relink of a sub-folder (a missing file in the Library itself: **V2-UA**).
- [x] **V2-OV** Quick Look's orbit viewport — HANDOFF §5's missing v2 `Viewer3D`
  *(2026-11-23, branch `v2/orbit-viewport`, web only,
  [plan](superpowers/plans/2026-11-23-v2-orbit-viewport.md); merged)*. An identified
  model in Quick Look is drawn live from `asset_mesh` and `asset_slot_texture`: drag orbits,
  right-/middle-/Shift-drag pans, the wheel zooms, double-click or `F` fits; the focused viewport
  keeps the arrows (orbit), Shift+arrows (pan) and `+`/`−`. Hand-rolled WebGL2, no dependency
  (TECH-STACK §5.3): `web/src/features/viewer3d` (`Viewer3D.svelte`, `renderer.ts`, `camera.ts`,
  `lsm1.ts`) is one lazily loaded chunk; frames on demand; every GPU object freed and the context
  given back on close (`Renderer.dispose`); an `LSM1` answer checked before upload, held to the
  engine's 300k-triangle ceiling. No WebGL2, no mesh or a refused one: the pre-render stays and the
  caption says why (UI-SPEC §14; `DEVIATIONS.md` `quicklook.caption`). Tested in vitest on a
  counting stand-in context (`LibraryScreen.orbit.svelte.test.ts`, `renderer.test.ts`) and on a
  real GPU by the app gate's two `quick look:` behaviours. Not built: a material's shader ball in
  the viewport, and the pack browser's in-archive model (no mesh route for an entry).
- [x] **V2-MH** Merge hardening — three findings of the merge-to-main readiness review
  *(2026-11-23, branch `v2/merge-hardening`; merged)*. **The way back to v1 survives:** a
  backup of a catalog at schema ≤ 31 (`LAST_V1_SCHEMA`) is never pruned and does not count toward
  the two rotated v2-era backups, so `<catalog>.v31.bak` outlives interrupted upgrades and later
  schema bumps (`the_v1_era_backup_survives_every_later_rotation`; DATA-MODEL §13, HANDOFF §3 say
  how to roll back). **One release command:** `bun run release` (`scripts/release.mjs`) builds
  `web/`, then `lodestash-desktop` and `lodestash-mcp` together, and refuses to build a binary with
  no UI; `dev:release` runs it first. **CI** runs the web, design and gallery gates on a Windows
  runner, `cargo fmt --check`, and installs Tauri 2's apt libraries on Ubuntu; macOS is advisory
  (never built); the app gate runs on the Windows leg, advisory. Not run on GitHub yet (HANDOFF §4).
  *First run 2026-11-30 (`5e147a6`, after the push): every job failed — HANDOFF §4 says where.*
- [x] **V2-PD** Ctrl-K command palette and drag-in import, back in v2 — found missing by the
  merge-readiness review *(2026-11-23, branch `v2/palette-dropin`,
  [plan](superpowers/plans/2026-11-23-v2-palette-dropin.md); merged)*. The palette
  (`features/palette/palette.ts`, `CommandPalette.svelte`): the engine's name search, tags, the
  selection's actions as `actions.ts` intents, the eleven screens, the Library's view and Settings'
  cards — a `Dialog`, so the keymap's overlay stack stops it behind a modal. Drag-in: the shell
  hands the window's own drop events to the engine (`Engine::take_drop`), the feed's `drop` event
  tells the UI session alone, `dropped_paths` gives each path a verdict and `answer_drop` adds the
  new folders through `add_source`'s scan — a question first, nothing copied or moved
  (UI-SPEC §0.6, ENGINE-API §2). The OS drag itself is tested at the engine/API level only.

- [x] **V2-ST** *(merged into `rewrite/v2`; checked 2026-11-23)* The Tags / AI search toggle stays, with escalation — owner decision 2026-11-23,
  [ADR-0029](decisions/ADR-0029-the-tags-ai-toggle-stays-with-escalation.md) (supersedes ADR-0007)
  *(2026-11-23, branch `v2/search-toggle`, web only; merged)*. An empty Tags result offers
  `✦ Ask AI for »query«` as its empty state's first action, and Enter there does the same; switching
  modes keeps each mode's result (what AI was asked for is kept beside the box's text, and the
  resource cache answers both again); AI runs on Enter only, with `✦ sieving…` in the box; AI with
  no search model asks the engine nothing and says why, with Open Settings — the engine's `mode=ai`
  would have ranked by name under the AI label. The model is `features/library/search.ts`
  (`searchView`, `entered`, `aiUnavailable`), tested in `search.test.ts` and `App.test.ts`, and on
  the real engine by the app gate's `search:` behaviour. UI-SPEC §0.1.2–3 and §2 item 6,
  DESIGN-GUIDELINES §7, IDENTIFICATION-AND-SEARCH §5 and a `DEVIATIONS.md` row follow it. Not
  built: the AI result header, `✦ NN%` badges and the sort disabled while AI ranks (no score on the
  wire), and remembering the last mode.
- [x] **V2-P7-PP** *(merged into `rewrite/v2`; checked 2026-11-23)* Pack previews — a model entry drawn from the archive, and each pack entry's
  colour space *(2026-11-23, branch `v2/p7-pack-previews`,
  [plan](superpowers/plans/2026-11-23-v2-p7-pack-previews.md); merged)*.
  `package_entry_preview` draws an FBX / OBJ / GLB entry before extraction
  (`mesh::load_untrusted`, `thumb::generate_model_from_untrusted_bytes`; 64 MiB declared, 512 MiB
  per `ufbx` allocator, 1M triangles, no other file opened, a heavy-work slot); a prefab or script
  says why it has none (`entry_drawn`). M40 keeps each picture entry's `.meta` colour space
  (`package_entry.color_space`, `package.entry_meta_version`), caught up for older packs by the idle
  lane (`IdleLane::catch_up_entry_meta`), served as `PackEntry.color_space` and as an extracted or
  in-pack asset's `stats.color_space`. With five review findings on the pack code: the extraction
  checks each payload's tar header (`header_confirms`), a Sync clears gone locators
  (`clear_entry_locators`), minting is guarded per entry, a cancelled walk is never cached, the
  pack browser's archive reads take a heavy-work slot, `referenced_guids` dedupes with a set.
- [x] **V2-R5** *(merged into `rewrite/v2`; checked 2026-11-23)* Review fixes 1 — six findings of an independent review of `rewrite/v2`, each with
  a test that failed first *(2026-11-22, branch `v2/review-fixes-1`,
  [plan](superpowers/plans/2026-11-23-v2-review-fixes-1.md); merged)*. A panic inside a
  consistent read no longer leaves the reader's transaction open (`ReadTxn`), and a duplicate group
  whose members vanished is no group (`dup_group` → `Option`); Keep both reads its group in one
  transaction; a catalog at v39 that never ran this build's M39 gets its columns back on open
  (`repair_missing_columns`, `SchemaIncomplete` for a reader); M38 rewrites `exact_tag` rules
  with `add_rule`'s own function (`exact_tag_pattern_in`, `DATA_STEPS`); a regenerate the
  credential store refuses still clears the revoked token; an agent gets `not_found` for a
  Removed asset's bytes (`byte_row`). Gates: see the plan.
- [x] **V2-R1** *(merged into `rewrite/v2`; checked 2026-11-23)* Data-integrity and concurrency review of engine / core / ingest — 13 findings,
  branch `fix/integrity-review` off `rewrite/v2`, each fix with a test that failed before it
  *(2026-11-17/18; merged)*. Destructive paths fail closed (workspace reclaim on the
  writer as `Op::ReclaimWorkspace`, import undo fenced by `is_plain_relative_path`, export undo,
  the delete-from-disk root fence); a withdrawn command never runs (`WriteError::StillRunning`
  for one that is running); undo never restores a retired asset (`Catalog::retire_assets`) and
  redo re-arms its op; a migration never prunes the backup it just wrote; a read is an error
  when the engine is not Ready or a rebuild failed (`ReadError`, `engine_status`); nothing a
  `.unitypackage` declares sizes a read (`for_each_member`, `read_capped`). *Left open, reported:*
  the Trash view can restore a row whose file was deleted from disk. (The other three residuals
  reported here — the shared workspace, the export sandbox's roots, delete-from-disk trusting
  its caller's path — are V2-R4.)
- [x] **V2-R4** *(merged into `rewrite/v2`; checked 2026-11-23)* Residuals the integrity review left open — five items, each with a test that
  failed first *(2026-11-18; v2 plan Task R.4; merged)*. A catalog that is not the
  default one extracts into its own workspace beside itself, so its Reclaim cannot delete
  another catalog's files (`workspace_for`, `EngineConfig::for_catalog`); an export refuses when
  the library's source roots cannot be read (`check_dest_against`, `SandboxError::RootsUnknown`);
  Delete from disk resolves each asset's path again on the writer and refuses the whole command
  as a conflict when one moved after it was confirmed (`confirm_unmoved`,
  `Catalog::file_location`, `WriteError::Conflict`); the REST plane answers a catalog error by
  its kind — an ack with a path outside the project is `422 invalid`, not 500 (`db_err`); the old
  shell shows `config_unreadable`.
- [x] **V2-R3** *(merged into `rewrite/v2`; checked 2026-11-23)* Identity follows content
  ([ADR-0025](decisions/ADR-0025-identity-follows-content.md), `DATA-MODEL.md` §6.1) — a scan
  matches each file to the row it *is* before recording the crawl *(2026-11-18; v2 plan Task
  R.3; merged)*. A swap, a rotation and a rename onto a held path move every row with its
  bytes; a copy-then-delete seen as two scans leaves the tagged row at the copy's path
  (`Catalog::reconcile_moves`, `Reconciled`); a file moved over another takes the path and the
  old row is superseded (`SUPERSEDED_DIR`); nothing is paired on sort order
  (`pair_by_evidence`); the watcher's rescan is `rescan_source`. Left open, stated in §6.1: two
  files of one size and mtime that exchange names, and moves between sources.
