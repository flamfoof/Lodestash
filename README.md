# Lodestash — Local Game-Asset Identifier, Viewer & Retriever

> Last reviewed: 2026-12-01 (an Install section for users, card R6; docs map, stack table and run line reconciled with v2 on 2026-11-21).

> **Lodestash** = *lodestone* (it guides you to the right asset) + *stash* (the asset store you draw from).

A **local-first desktop application** that catalogs, previews, tags, and — most importantly —
**lets you and your AI tools find and pull the right asset into Unity fast.** (Unreal support is
planned but secondary — Unity is the primary target.)

It runs entirely on your PC. Nothing about your asset libraries has to leave the machine.

---

## Install

**Lodestash 1.0 is for 64-bit Windows.** Download `Lodestash_<version>_x64-setup.exe` from the
[GitHub Releases page](https://github.com/flamfoof/Lodestash/releases) and run it. It installs for
your Windows user only, with no administrator prompt.

1.0 is **not code-signed** yet, so Windows SmartScreen warns the first time: click **More info**,
then **Run anyway**. Lodestash never updates itself. Run the next release's installer over it, and
your library and settings are kept.

- **How to use it:** the [user guide](docs/USER-GUIDE.md) covers install and uninstall, first run,
  search, the local AI models, Unity imports, packs, agents (MCP), your data and troubleshooting.
- **What 1.0 does and does not do:** [`CHANGELOG.md`](CHANGELOG.md). The capabilities listed below
  are the design. Some of them come in later releases (the Unity editor plugin in 1.1; Unreal later).

The rest of this page is for contributors: the design, the stack, and how to build and run it.

---

## What it is (and its main purpose)

The headline job is **identification and retrieval**: you have thousands of bought/downloaded
Unity assets — 3D models, audio, and images/textures — scattered across asset packs and
folders, and you can never find the one you need. Lodestash indexes all of them, understands what they
*are* (via AI tagging + embeddings), and gives you fast keyword + semantic + tag-filtered search,
plus a one-click / one-tool-call path to bring a chosen asset **into your open Unity project**.

Tagging and AI identification exist **to serve search and retrieval** — that ordering drives every
design decision in this spec.

### Core capabilities
- **Ingest** large asset libraries — by folder, or from Unity packages (`.unitypackage`), and
  (best-effort) compiled Unity bundles. Unreal `.pak`/IoStore support is planned for a later phase.
- **Tap your Unity Asset Store library directly** — auto-discover Unity's download cache, browse
  everything you own by publisher/category, and unpack + ingest one or many packages on demand
  (no running Editor required).
- **Ignore the noise** — auto-detect non-content assets (scripts, DLLs, editor tools, shaders) and
  keep them out of your content searches.
- **View / play everything**: interactive 3D viewport for models, audio playback with waveform,
  image/texture viewing (incl. HDR/EXR and compressed GPU textures). Auto-generated icons/thumbnails
  for every asset.
- **Tag & identify automatically** with either **local AI** (offline, free, private) **or an online
  API** (e.g. Claude vision) — user's choice, per modality, swappable.
- **Two ways to search**, with a category filter (Models / Sounds / Images):
  - **Search by Tags** — exact tag/metadata lookup: fast, precise, deterministic.
  - **Search with AI** — describe it in plain language ("pickup sound for rocks", "something with
    wings", "a fruit model") and a local AI semantically sieves the whole library. Returns ranked
    matches — or nothing, when there's no good fit.
- **Sorted vs unsorted at a glance** — every asset has a status (**Unidentified → Identified →
  Confirmed**); an **Identify mode** lets you work through the freshly-imported backlog (batch AI
  tagging + hand-tagging) while the **Library** stays clean and searchable.
- **2D & more**: animated sprites (pixel-perfect), **material previews on a 3D sphere**, and **fonts** —
  plus Aseprite/Krita/PSD/Paint.NET, `.blend`, and MaterialX formats.
- **Find more like it**: one-click similar-asset search (or drag in a reference to find owned matches);
  collapse near-duplicate **variants** into one tile; **color** search and color-coded/nested tags.
- **Apply a "mapping library"**: a user-defined taxonomy that maps messy raw/AI tags onto a clean
  canonical project vocabulary (Environment / Props / Characters / SFX / Music / …).
- **MCP server** so Claude, Claude Code, Cursor, and other AI clients can search the catalog and
  retrieve assets directly — **including importing into your open Unity project** (`import_to_project`),
  not just exporting to a path.
- **Selective engine import**: a **Unity editor plugin** that browses the catalog and imports
  **only the asset(s) you pick — plus their dependencies — never the whole package**, pulling from
  many libraries at once. (An Unreal plugin is planned for a later phase.)
- **Stage, then import**: a shared **shortlist/staging tray** to collect candidates across the GUI,
  MCP, and the Unity panel and import the picks together.
- **Import provenance & dup-guard**: Lodestash remembers which asset went into which project (path +
  GUID), so it warns "already imported" instead of duplicating, and shows where an asset is used.
- **License & attribution** captured per pack/asset and surfaced on every import/export, so shipping
  with bought assets stays traceable.

---

## The decision: language & stack

**Core application: Rust.** A fast, self-contained native binary — best fit for a local-first
tool that must scan/hash/index 100k+ files and ship without a runtime. **The UI is a Svelte 5 web
client** of the app's own loopback API, shown in a Tauri 2 window (ADR-0001, ADR-0021).

**A Python sidecar is designed, not built**: an optional UnityPy process for the *one* area where
Python is clearly more mature — **deep Unity extraction** (compiled AssetBundles, `Texture2D`/
`Mesh`/`AudioClip` blobs). The common case (`.unitypackage` is just gzip+tar of raw FBX/PNG/WAV)
needs no Python at all, and is what ships.

**AI runs natively in Rust** via ONNX Runtime (`ort`) for the embedding/tagging models, Ollama over
HTTP for local vision-LLM captions, and HTTP for the optional cloud API — so the heavy ML stack does
**not** force a Python dependency.

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the full rationale and the considered
alternatives (egui, pure-Python/PySide6).

### Stack at a glance

| Concern | Choice |
|---|---|
| Language (core) | **Rust** (a UnityPy Python sidecar is designed, not built — ARCHITECTURE §1) |
| GUI | **Svelte 5** web client (`web/`) of the app's `/v1` API, in a **Tauri 2** window (WebView2) or a browser — ADR-0001, ADR-0021 |
| 3D previews | CPU-rasterised multiview renders (`lodestash-ingest`) for thumbnails; an orbit viewport in Quick Look |
| Audio | **rodio**/**symphonia** decode in the engine (waveforms, CLAP); playback in the web UI |
| Images | **image** + **image_dds** (BCn/DDS) + **psd** |
| Catalog DB | **SQLite** (WAL) — single file |
| Full-text search | **FTS5** (BM25) |
| Vector search | resident brute-force index per model (the `VectorIndex` seam → an ANN index past ~1M vectors); `sqlite-vec` deferred |
| AI inference | **ONNX Runtime (`ort`)** + **Ollama** (HTTP) + cloud API (HTTP) |
| Image/3D embeddings | **SigLIP 2** (multiview render for 3D) |
| Audio embeddings/tags | **CLAP** + **YAMNet/PANNs** + Whisper (speech) |
| Image tags | **WD v3** taggers (ONNX) |
| Dedup | **BLAKE3** (exact) + pHash/blockhash + Chromaprint (near-dup) |
| MCP server | **`lodestash-mcp`** — a standalone **rmcp** (Rust) binary answered by the app's `/v1` API (ADR-0022): stdio, or Streamable HTTP on loopback with `--http` |
| Engine API | loopback **HTTP/JSON** (127.0.0.1 + token); 1:1 with the MCP surface — see [`docs/ENGINE-API.md`](docs/ENGINE-API.md) |
| Unity round-trip | shared **import queue**: UI/Claude enqueue → plugin imports on Unity's main thread → acks provenance |
| Engine plugins | **Unity** (UPM C# `EditorWindow`) — primary; Godot + Unreal — planned (co-equal) |

---

## Running it

```sh
bun run setup   # once — installs the frontend deps into web/
bun run dev     # the debug app; it starts the Vite dev server of web/ (:5180) itself
```

`release` (the web UI, the app and `lodestash-mcp`, built together), `dev:release`, `build`,
`check` and `e2e` are the other root scripts. The sequencing, and the
manual two-process form, are in
[`crates/lodestash-desktop/README.md`](crates/lodestash-desktop/README.md).

---

## Documentation map

**For users** — written for a person running Lodestash 1.0, and checked against the app:

| Doc | Contents |
|---|---|
| [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md) | **Start here, as a user:** the 1.0 guide — install (and SmartScreen), uninstall, first run, search, local AI, Unity Level 1 imports, packs, Remove vs Delete, agents (MCP), your data, troubleshooting |
| [`docs/MODEL-GUIDE.md`](docs/MODEL-GUIDE.md) | Which AI models do what, and how to set up cloud tagging: its first box is 1.0 (one CPU model set, how long a first appraisal takes, what a cloud request sends); the rest is the design for later |
| [`docs/AI-MODELS-BY-GPU.md`](docs/AI-MODELS-BY-GPU.md) | The models and runtime the app downloads, pinned to exact bytes; its first box says what 1.0 runs (CPU only, no tiers). The per-VRAM tiers below it are the design for later — contributor material |
| [`CHANGELOG.md`](CHANGELOG.md) | What changed between versions, and 1.0's known limits |

**For contributors** — the design specs, decisions, boards and plans. They describe the design, which is more than 1.0 ships; where a spec and the code differ, the spec is the target and the difference is a bug or a card:

| Doc | Contents |
|---|---|
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | System architecture as built (v2): the two deliverables, crates, threads, data flow, the language decision & alternatives |
| [`docs/INGESTION.md`](docs/INGESTION.md) | Import pipeline, Unity formats (primary), Unreal formats (planned), viewers/players, thumbnailing |
| [`docs/AI-PIPELINE.md`](docs/AI-PIPELINE.md) | Tagging & embeddings per modality; local-vs-API abstraction |
| [`docs/SELF-HOSTED-PROVIDER.md`](docs/SELF-HOSTED-PROVIDER.md) | **Separate/future spec stub:** a hosted Lodestash inference subscription (the cloud card already works with any OpenAI-compatible host) |
| [`docs/DESIGN-GUIDELINES.md`](docs/DESIGN-GUIDELINES.md) | **Design system** for devs & designers — dark-mode JRPG theme, tokens, components, icons (+ live [`design/Lodestash Prototype.dc.html`](docs/design/Lodestash%20Prototype.dc.html), [`design/icons/`](docs/design/icons/)) |
| [`docs/UI-SPEC.md`](docs/UI-SPEC.md) | **UI functional spec** — every screen/overlay (shell, onboarding, Library, Identify, Packages, Unity Assets, Duplicates, Collections, Trash, Stats, Vocabulary (Traits + Mapping), Settings, inspector, Quick Look, staging/import), normalized from the design prototype with resolved inconsistencies |
| [`docs/design/FEATURES.md`](docs/design/FEATURES.md) | **Complete feature handoff** — exhaustive, feature-by-feature behavioural contract for the prototype (companion to UI-SPEC; the prototype is source of truth for interaction) |
| [`docs/design/PACK-DIRECTORY-NAV.md`](docs/design/PACK-DIRECTORY-NAV.md) | **Pack directory navigation design** — the Unity Assets *file view*: persistent directory tree, pack-rooted breadcrumb, folders-first contents, inspector (target layout for browsing inside a `.unitypackage`) |
| [`docs/DATA-MODEL.md`](docs/DATA-MODEL.md) | SQLite schema, hybrid search, the mapping library, dedup |
| [`docs/IDENTIFICATION-AND-SEARCH.md`](docs/IDENTIFICATION-AND-SEARCH.md) | The identification engine + the **three ways to search** (tags / plain language / AI-MCP), faceted schema, query understanding |
| [`docs/MCP-AND-ENGINES.md`](docs/MCP-AND-ENGINES.md) | MCP surface, the closed Unity import round-trip, Unity-side MCP-client topology, Unreal (planned) |
| [`docs/MCP-ASSET-ANALYSIS.md`](docs/MCP-ASSET-ANALYSIS.md) | **Proposed design:** library/search → single/list evidence and file access → LLM tags/description → verified writeback; links the implementation handoff |
| [`docs/ENGINE-API.md`](docs/ENGINE-API.md) | **The interface layer:** loopback HTTP/JSON contract — endpoints (1:1 with MCP), token handshake, project registration & import queue, staging |
| [`docs/ROADMAP.md`](docs/ROADMAP.md) | Phased build plan, milestones, risks |
| [`docs/TECH-STACK.md`](docs/TECH-STACK.md) | Implementation-ready stack — crates/libraries per module, AI runtime, sidecar, build/test/CI/packaging |
| [`docs/MILESTONES.md`](docs/MILESTONES.md) | Release milestones (M0–M6 core path to v1) + **Extra Wins** (incl. ★ Unity Account Sync) |
| [`docs/KANBAN.md`](docs/KANBAN.md) | Kanban board (Backlog → Ready → In Progress → Review → Done) tracking the build |
| [`docs/KANBAN-SVELTE.md`](docs/KANBAN-SVELTE.md) | The live Svelte re-write board — lanes per status, every card code-verified |
| [`docs/decisions/`](docs/decisions/) | **ADRs** — numbered records of pivotal cuts (egui→Tauri/Svelte, single-writer, zero-shot tagging, density default, in-pack cap scope, redo) with supersession links |
| [`docs/reviews/2026-11-16-architecture-review.md`](docs/reviews/2026-11-16-architecture-review.md) | **v2:** the structural review behind the rewrite — root causes, bugs, what to keep |
| [`docs/superpowers/specs/2026-11-16-v2-architecture-design.md`](docs/superpowers/specs/2026-11-16-v2-architecture-design.md) | **v2 governing design** — engine owns the catalog, one operation catalog, UI as a `/v1` web client, standalone MCP server, design-contract gate; wins where ARCHITECTURE, ENGINE-API §1 or MCP-AND-ENGINES §2 disagree with it |
| [`docs/superpowers/plans/2026-11-16-v2-rewrite.md`](docs/superpowers/plans/2026-11-16-v2-rewrite.md) | **v2 implementation plan** — phases P0–P8 on branch `rewrite/v2` |
| [`docs/design/PROVENANCE.md`](docs/design/PROVENANCE.md) · [`DEVIATIONS.md`](docs/design/DEVIATIONS.md) | Where the one visual authority came from; the only allowed differences from it |
| [`docs/HANDOFF.md`](docs/HANDOFF.md) | **Start of a working session** — v2 state of play: what exists, how to run it, the gates, what is pending, open owner decisions (not a design spec) |
| [`docs/HANDOFF-V1.md`](docs/HANDOFF-V1.md) | Archive: the v1 handoff (2026-08) — settled decisions, the verification standard, AI-runtime and environment traps; code comments cite its sections |
| [`docs/HANDOFF-PROMPT.md`](docs/HANDOFF-PROMPT.md) | The v1 session-start prompt (2026-08) — for v2, start at `docs/HANDOFF.md` |

> Working in this repo? Read [`CLAUDE.md`](CLAUDE.md) — the docs are the source of truth, and code must
> conform to them (update the doc in the same change if it diverges). After doc-touching work, run
> `node scripts/check-docs.mjs` — it verifies every `file:line` citation and cross-link resolves.

---

## Design principles

1. **Retrieval first.** Every feature is judged by whether it helps you find and pull the right asset faster.
2. **Local-first & private.** Fully functional offline; cloud AI is strictly opt-in.
3. **Non-destructive.** Original asset files are never modified or moved; the catalog only references them.
4. **Prefer source files.** Use the raw FBX/PNG/WAV inside packages directly; deep-parse only when there is no source.
5. **One core, many frontends.** GUI, MCP server, and engine REST API are thin presentations over one shared service layer — the MCP tools and REST endpoints are **1:1** ([`docs/ENGINE-API.md`](docs/ENGINE-API.md)), so the AI and the Unity plugin reach the *same* operations and meet at one shared import queue.
6. **Swappable intelligence.** Local model ↔ cloud API is a config switch behind a stable interface.
