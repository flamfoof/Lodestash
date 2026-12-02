# Tech Stack

The implementation-ready parts list. The *why* (language decision, alternatives) is in
[`ARCHITECTURE.md`](ARCHITECTURE.md); this doc is the concrete dependency selection that governs the
build. **New dependencies require updating this doc** (see `CLAUDE.md` rule).

**MCP analysis plan (2026-09-10):** [MCP-ASSET-ANALYSIS](MCP-ASSET-ANALYSIS.md) reuses rmcp,
axum, rusqlite, Tokio, the existing renderer/archive helpers and Node test tooling. No new runtime
dependency, browser transport, provider SDK or public server is planned for the interactive loop.

Recap: **Rust** single-binary core · optional bundled **Python sidecar** (UnityPy) · AI via **ONNX
Runtime + Ollama + opt-in cloud**. Targets: Windows 10+, macOS 11+, Ubuntu 20.04+. GPU optional
(CPU fallback).

---

## 1. Crate workspace → key dependencies

Crates mirror [`ARCHITECTURE.md`](ARCHITECTURE.md) §6. All deps are permissive (MIT/Apache/BSD) unless
flagged.

| Crate | Purpose | Key dependencies |
|---|---|---|
| `lodestash-core` | catalog, search, mapping, jobs, asset ops | `rusqlite` (bundled SQLite + FTS5 + loadable-ext), `blake3`, `serde`/`serde_json`, `uuid`, `thiserror`, `tracing`. (`sqlite-vec` is deferred, §2; `tokio`, `rayon` and `anyhow` were listed here and never in the manifest) |
| `lodestash-ingest` | crawl, detect, untar, normalize, thumbnail, **vector preview**, watch | `resvg` — **dev-dependency only since 2026-08-22** *(it rasterised a stored preview SVG for renderers with no SVG support: the egui grid. That shell is gone and the webview renders SVG natively, so nothing in the product called it — it was compiling into the binary to serve two tests. Kept behind `cfg(test)` rather than deleted, because one of those tests proves the generated preview survives a real SVG parser instead of merely looking like markup)*, `walkdir` 2 (MIT OR Unlicense — the crawl's directory walk and the Asset Store cache's), `notify` (source-root watch, DATA-MODEL §6), `flate2`+`tar` (.unitypackage), `zip` (zip packs/.kra/.aseprite), `serde_yaml` (.meta), `image`, `image_dds`, `psd`, `texture2ddecoder`, `gltf`/`easy-gltf`, `ufbx` (FBX; single C file via `cc`), `symphonia`, `ab_glyph`/`fontdue` (font specimens), `blake3` — perceptual hashing is a hand-rolled **64-bit dHash** over the shared `image` decode seam (no `img_hash` dep; the ingest crate's `metrics::perceptual_hash`, 2026-08-08) |
| `lodestash-ai` | Tagger/Embedder traits + impls | `ort` (ONNX Runtime; CUDA/DirectML/CPU EPs) — alt `candle`/`fastembed`, `tokenizers`, `ndarray`, `ureq` (Ollama over loopback + cloud HTTP), `whisper-rs` (speech), `image` (preprocess) |
| `lodestash-engine` | **the service that owns the catalog** (v2 spec §3, [ADR-0021](decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md)) — config, the model manager, the catalog scan/persist loop, appraisal (the plan and its stages) and the one job registry. *Absorbed `lodestash-app` in v2 plan Task 2.2 (2026-11-16); the egui view-models that crate still carried were deleted with it.* | `lodestash-core`, `lodestash-ingest`, `lodestash-ai`, `lodestash-protocol` (the operation catalog — the agent tool inventory the Settings allow-list narrows; it replaced the `lodestash-api` constant that made the orchestration crate depend on its own HTTP boundary), dev-only `tar`+`flate2` (a real `.unitypackage` fixture for the in-pack payload tests — the same crates ingest reads packs with), `ureq`+`zip` (model artifacts), `sha2` 0.10 (MIT/Apache; v2 P8, review B14 — every model download is checked against a pinned SHA-256, the digest publishers state: a Git-LFS object id is one; the ONNX Runtime's NuGet package against the SHA-512 its registry states, from the same crate. `blake3` is in the tree, but nobody publishes BLAKE3 for these files. Already in the lock file through other crates), `dirs`, `serde`, `uuid` (a job's public id — already in the tree for core and the API), `blake3` (P3 Task 3.1 — a `write_tags` receipt's digest and the library walk's filter signature, moved here with the operations; already in the tree through core), `keyring` (Windows only — the cloud API key at rest), `trash` 5 (MIT; P3 Task 3.6, [ADR-0027](decisions/ADR-0027-remove-and-delete.md) — Delete moves a file to the OS recycle bin and never unlinks it; reached through the `recycle` seam, so a test's engine uses a folder), `tokio` (**`sync` only** — the `broadcast` channel behind `Engine::subscribe`; no runtime runs in the engine), dev-only `rusqlite` (one test stamps a future schema version on a catalog file; the synthetic catalog of the read-model tests and benchmark, `tests/support/synthetic.rs`, sets in one pass what no catalog method sets in bulk). Since Task 2.3 it also holds the writer thread, the read model (since P8 partly SQL, `read_sql.rs`), storage maintenance, media generation and the export sandbox rule. **`rust-version = "1.89"`** (its own `clippy.toml` agrees), above the workspace's 1.80: the catalog lock is `std::fs::File::try_lock`. **Never a UI or HTTP-server dependency**: the shell and the API are adapters over it, so `cargo tree -p lodestash-engine` has no `lodestash-api`, `tauri` or `axum`. |
| `lodestash-ui` | ~~egui app + 3D/audio/image preview~~ — **retired & deleted at the B7 cutover (2026-08-07)**; the desktop shell covers the app surface | (crate removed from the workspace; history preserved in git) |
| `lodestash-desktop` | **Tauri 2 desktop shell — a window onto the engine's loopback server** (v2 plan P5, [ADR-0021](decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md)). It starts the engine, hands it to `lodestash-api`, and opens the window at the session URL; also `--serve` / `--background` with no window. **No `#[tauri::command]`, no custom scheme, no capability file** — the 108 commands, `lodestash://` and the old `ui/` were deleted in P5 | `tauri` 2 + `tauri-build` 2 (MIT/Apache-2.0; WebView2 on Windows — no bundled browser), `tauri-plugin-single-instance` 2 (MIT/Apache-2.0, P5 — a second launch focuses the first window and exits before an engine starts; since 2026-11-23 it also wakes a windowless `--background` instance into its window, ADR-0034), `zbus` 5 on Linux only (MIT; already in the tree through that plugin — the lock is a D-Bus name there, and the shell asks the session bus before taking it, so a session without a reachable bus runs without the lock instead of panicking in the plugin; V2-Q2), `tauri-plugin-window-state` 2 (window geometry persisted across launches and restored before show), `lodestash-engine` (start only), `lodestash-api` (the loopback server: the operations, the UI's files, the session), `rfd` 0.16 with `gtk3` + `common-controls-v6` (the UI's `pick_folder`, `--serve` included — the backends `tauri-plugin-dialog` selected before P5 removed that plugin), `tokio` (the headless modes' wait), `tracing`, `lodestash-log` (the log file and the panic record, below). `build.rs` also stamps the build with git's short hash for Settings' ABOUT (`LODESTASH_BUILD`; no dependency — it runs `git`). `tauri-plugin-dialog`, `serde`, `lodestash-core`, `-ingest` and `-ai` left the crate with the commands. |
| `lodestash-protocol` | **wire protocol (v2 plan Task 2.1)** — every `/v1` operation declared once: the catalog (`OPERATIONS`, the `Operations` trait, `dispatch`), request DTOs, the error envelope, the `engine.json` handshake — its shape and, since R25 (2026-12-01), where the file is (`handshake_file`), one statement for the app that writes it and the MCP server that reads it — and the input → HTTP request rule a generic forwarder uses. No I/O: it names that path and never opens it | `serde`/`serde_json`, `schemars` 1 (input/output JSON Schemas from the DTOs — the MCP tool schemas), `dirs` (the platform data directory `engine.json` is in; both binaries linked it already). Nothing else: a test fails if `rusqlite`, `lodestash-core`, `axum` or `tokio` enters its normal tree. `lodestash-mcp` is built on it (P4); `lodestash-api`'s router is derived from it (P3). Its `protocol-schema` binary writes `protocol.schema.json` — the export the web client's types are generated from (P3 Task 3.6) — with `serde_json` alone. |
| `lodestash-mcp` | **MCP server binary** (v2 plan P4, [ADR-0022](decisions/ADR-0022-mcp-is-a-standalone-thin-client.md)) — a thin client of the app's `/v1` API over stdio, or Streamable HTTP on loopback with `--http` (P8); tools are the catalog's `Agent` operations | `lodestash-protocol` (the operation catalog, schemas, handshake), `rmcp` **2.2** (official Rust MCP SDK; `ServerHandler` implemented by hand from the catalog — the workspace's `macros`/`schemars` features ride along unused), `ureq` (already a workspace dependency: blocking HTTP to the app on loopback, one fresh agent per call so nothing is retried), `tokio` (rmcp's runtime; calls run on its blocking pool), `serde_json`, `base64` (image blocks, resource blobs), `dirs` (the home directory, so a path shown to a model does not spell it out; where `engine.json` is comes from `lodestash-protocol`), `tracing` + `lodestash-log` (logs to stderr and its own daily file — never stdout). **`--http` (P8, 2026-11-22):** rmcp's `transport-streamable-http-server` feature (the MCP endpoint as a tower service; it brings `rand` 0.10 / `chacha20` 0.10 for session ids this server never issues — MIT/Apache), `hyper` 1 (`server`, `http1`; MIT) and `hyper-util` (`tokio`; MIT) for one accept loop, `http` / `http-body-util` / `bytes` (MIT/Apache) for the request and response types — all but the `rand` 0.10 family already in the lock file through axum and rmcp. **No** catalog, SQLite, engine or server crate — and no `axum`: rmcp's service is the only route, so a router would be the app's server stack for nothing; `tests/deps.rs` fails if one enters the normal tree. `lodestash-api`, `lodestash-core`, `axum` and `tempfile` are **dev**-dependencies only (the end-to-end tests serve today's router on a temp catalog). |
| `lodestash-log` | **The log files and the panic record** (release review M8, 2026-12-01). Where each binary keeps its daily file (`%LOCALAPPDATA%\Lodestash\logs`, or inside a `LODESTASH_*` override's profile, or none — `logs_dir_from`), the scrubber every line passes through (`redact`: tokens, API keys, the session cookie, the sign-in code), and a panic hook that writes the message, location and backtrace before the default hook runs. Linked by both binaries, so it carries no catalog, engine or server code | `tracing`, `tracing-subscriber`, **`tracing-appender` 0.2** (MIT; Tokio's — the daily `RollingFileAppender` with `max_log_files`, pruning at every start and each rollover; used **blocking**, each event written straight through, so nothing logged before a crash is lost in a buffer; its `crossbeam-channel` and `time` were already in the tree; the one new crate it brings is `symlink` 0.1, MIT/Apache), `dirs` |
| `lodestash-api` | loopback HTTP/JSON — **an adapter over the engine** (v2 plan Task 3.1): routes derived from the operation catalog, the two callers (bearer token, UI session cookie), the change feed | `axum`, `tokio`, `serde_json`, `uuid` (session token, UI sign-in codes and sessions), `lodestash-engine` (it implements every operation — the adapter depends on the service, v2 spec §3), `lodestash-protocol` (the catalog the router is generated from), `futures-util` (P3 Task 3.3 — `stream::unfold` turns the change feed's bounded queue into the SSE body, and since Task 3.4 a byte route's file into a streamed body; already in the tree through axum). **The app's UI is embedded without a dependency** (Task 3.5): `build.rs` walks `web/dist` and writes one `include_bytes!` per shipped file into a release build — the app, without the specimen gallery (`gallery.html`, `assets/gallery-*`) and the source maps (`*.map`), which are for building Lodestash and were 3.4 MB of the exe until R25 (`src/embed.rs` owns the rule; the release gate asks the exe for both and expects 404); a debug build reads `web/dist` (or `LODESTASH_WEB_DIST`) from disk, gallery and maps included. **No catalog crate and no SQLite of its own** (`tests/deps.rs`). Dev-only: `tower` (`oneshot` route tests), `lodestash-core`+`rusqlite` (seeding a fixture catalog before the engine opens it), `tracing-subscriber` + `lodestash-log` (one test captures every log line, and writes the real log file beside it, to prove no credential is in either), `tar`+`flate2` (Task 3.4 — a real `.unitypackage` for the in-pack byte route). |
| `lodestash-cli` *(planned)* | headless ops (scan/index/tag) | `clap`, `lodestash-core`. **Not a crate yet** — an empty skeleton was carrying seven unused dependencies, so it was removed until a real command exists. |
| **shared** | — | `serde`, `serde_json`, `thiserror`, `tracing`, `tokio`, `uuid`, `blake3` — each version stated once, in the root `Cargo.toml`'s `[workspace.dependencies]`, which holds only what a member crate uses (the egui shell's `eframe`, `egui`, `egui_extras`, `three-d` and `rfd` 0.15, and a never-used `rayon`, were removed from it in R25, 2026-12-01) |

---

## 2. Subsystem choices

> **Vectors live in memory, once.** The brute-force index (`crate::vector`) is built per
> `(database, embedding model)` and held for the life of the process, keyed by a durable generation
> the catalog carries (M30). On the reference library that is 18.7 MiB and a 172 ms load, reused in
> 66 µs; an ANN index or a DB vector extension is still the answer when the *scan* becomes the cost
> rather than the load (v1 plan S09).

| Concern | Choice | Notes |
|---|---|---|
| **DB / search** | SQLite (WAL) via `rusqlite` (bundled) + **FTS5**; vectors are BLOBs scanned by `BruteForceIndex` behind the `VectorIndex` trait | one file. **`sqlite-vec` is deferred, not shipped** — measured 2026-07-20 (`perf_probe_knn_scaling`): at 50k×768-d a query is 212ms, of which the BLOB reload+decode is ~5.6× the cosine scan, so an ANN index would optimise the cheap half *and* reintroduce a native loadable-extension to bundle. AI search is submit-driven (once per Enter), so this is fine to ~100k. Swap in `sqlite-vec` (or LanceDB past ~500k–1M) behind the trait when a real library shows it's needed |
| **3D render** | **hand-rolled WebGL2** in the webview — `web/src/features/viewer3d`, **no dependency** (§5.3) | FBX flattens in-process via `ufbx`; glTF/GLB/OBJ load via `three-d-asset` (the loader crate only — the `three-d` *renderer* and eframe's shared Glow context went with the egui shell at the B7 cutover, and three.js was rejected at ~150 KB gzipped against a 62 KB bundle). Card/grid previews are CPU-rasterised (`render3d`) or traced to SVG, never live GL — Quick Look is the only live viewport |
| **Audio** | `symphonia` + `rodio` — **decode only**; playback is the browser's own `<audio>` over `GET /v1/assets/{id}/file` | `rodio` survives the egui shell as the decoder behind `audio::load_waveform` (peaks for the thumbnail waveform, `GET /v1/assets/{id}/thumb`), **not** as a player — its sink was `!Send` and belonged to the retired UI crate. One `<audio>` element for the whole app, which is what makes UI-SPEC §13.2's "one asset plays at a time" true by construction |
| **Images** | `image` 0.25 (`png`, `jpeg`, `bmp`, `tiff`, `webp`, `gif`, `tga`, **`hdr`**, **`exr`**) + `image_dds` (BCn/DDS) + `psd` | dominant color via `color-thief`/k-means → `dominant_color`. **HDR/EXR (R4, 2026-12-01):** `hdr` is `image`'s own Radiance decoder (MIT/Apache-2.0, no new crate); `exr` brings `exr` 1.74 and `lebe` (BSD-3-Clause), `bit_field`, `multiversion`(+`-macros`), `target-features` (MIT/Apache-2.0) and `zune-inflate` (MIT/Apache-2.0/Zlib) — skyboxes in Unity packs are often HDR or EXR, and the README promised them. A float picture is tone-mapped to 8-bit sRGB at the one decode seam (`raster::tone_map`: extended Reinhard per channel, white = the brightest channel), so every thumbnail, preview, hash and embedding sees a display picture ([R4 plan](superpowers/plans/2026-12-01-r4-runtime-hdr.md) §2) |
| **2D-authoring** | `.aseprite`/`.kra` = zip → embedded composite + frames; `.pdn` via parser; `.blend` embedded thumbnail / Blender headless | see [`INGESTION.md`](INGESTION.md) §4 |
| **AI runtime** | `ort` (ONNX) for SigLIP 2 / WD v3 / CLAP / YAMNet-PANNs; **Ollama** (HTTP `:11434`) for VLM tagging; `whisper-rs` for speech; cloud via `ureq` | model files per [`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md) |
| **Hashing/dedup** | `blake3` (exact) + `img_hash` pHash (image) + Chromaprint via `fpcalc`/binding (audio) | |
| **FS watch** | `notify` + periodic reconcile | |
| **Concurrency** | plain threads in the engine; `tokio` in the adapters | The engine runs no async runtime: its writer and its drains are threads, and of `tokio` it uses `sync` alone (the change feed's broadcast channel). `lodestash-api`, `lodestash-mcp` and the shell's headless modes run on `tokio`. No `rayon` — planned for CPU batches, never used |

---

## 3. Python sidecar (optional, bundled)

- **Runtime:** Python 3.11. **Deps:** `UnityPy` (MIT), `texture2ddecoder`, `python-fsb5`, `Pillow`,
  optional `decrunch`/`astc`/`etcpak`.
- **Transport:** JSON over stdio/pipe; spawned on demand only for compiled bundles / native
  `Texture2D`/`Mesh`/`AudioClip` blobs.
- **Packaging:** ship a frozen venv or PyInstaller bundle alongside the app; degrade gracefully if absent.
- **Later:** a separate **CUE4Parse** (.NET, Apache-2.0) sidecar for Unreal (Phase 6).

---

## 4. Engine plugins

| Engine | Plugin tech | Talks to |
|---|---|---|
| **Unity** (primary) | UPM C# package, `Editor/` assembly, `EditorWindow`, `HttpClient`/`UnityWebRequest` | loopback REST ([`ENGINE-API.md`](ENGINE-API.md)); imports via `AssetDatabase` |
| **Godot** (planned) | EditorPlugin dock (GDScript/C#), HTTP client | REST; FileSystem import + resource-graph deps |
| **Unreal** (planned) | C++/Python editor module (Slate), + CUE4Parse sidecar | REST; `/Content` import |

---

## 5. Build, test, packaging

| Area | Choice |
|---|---|
| **Toolchain** | Rust stable, Cargo workspace; pinned to an exact release in `rust-toolchain.toml` (1.96.0 since 2026-11-30, when a floating `stable` broke CI with newer lints) — bump it deliberately, and CI's `dtolnay/rust-toolchain@<version>` with it. **The pin is what is built and tested; `rust-version` is the floor**, one number for every crate (`[workspace.package] rust-version = "1.89"`, R25): the catalog lock is `std::fs::File::try_lock`, stable since 1.89, and no dependency in `Cargo.lock` asks for more than 1.88. The workspace said 1.80 until then while the engine said 1.89, and `image` alone needed 1.88. It is clippy's `msrv` too: the root `.clippy.toml` sets nothing (it exists so a nested worktree is not linted by an outer checkout's file), and the engine's own empty `clippy.toml`, which shadowed the old 1.80, is gone. Nothing builds on 1.89 in CI: it is a statement of what the code uses, kept honest by clippy's `incompatible_msrv` |
| **Lint/format** | `rustfmt` + `clippy` (CI: `-D warnings`) |
| **Tests** | `cargo test` + `insta` (snapshots) + `proptest` (properties) + `criterion` (benches); a **regression corpus** of small real asset samples — full layer matrix in **§5.1** |
| **Frontend build** | `bun` + Vite, in `web/` (the old `crates/lodestash-desktop/ui/` was deleted in v2 plan P5). `bun run build` gates on `svelte-check`, so a type error fails the build; a release build of the app embeds `web/dist` (`crates/lodestash-api/build.rs`) less the gallery and the source maps. **The UI ships no runtime dependency beyond Svelte** — a web app is where a dependency tree metastasises, and every added package is another thing to audit for a runtime network fetch against the offline invariant. `web/bun.lock` is committed and installs are offline-reproducible; there is no npm lockfile. The root `package.json` is a task runner only (`setup`, `dev`, `build`, `check`, `e2e` all point at `web/`). |
| **CI** | GitHub Actions: `fmt` + `clippy` (`-D warnings`) + build + test on Windows/macOS/Linux; sccache; artifact upload |
| **Packaging** | **Tauri 2's bundler**, through `@tauri-apps/cli` 2.12.5 (Apache-2.0 OR MIT; a dev tool, pinned exactly in the root `package.json` — the one root dev dependency — and never shipped). `bun run release` (`scripts/release.mjs`) builds, for Windows x64 only (ADR-0039), a **per-user NSIS installer** (`bundle.targets: ["nsis"]`, `installMode: currentUser`: no admin rights; Tauri's WebView2 download bootstrapper when the machine has none) and a **portable zip** of the same files. Both hold `lodestash-desktop.exe` (`mainBinaryName` keeps the name `lodestash-mcp` launches), `lodestash-mcp.exe` beside it (`bundle.externalBin`, staged by the script under its target-triple name), `LICENSE.txt` and `THIRD-PARTY-NOTICES.txt` (§6). The staged files are a release-time overlay of `tauri.conf.json`, not the committed config, because `tauri-build` checks them on every compile. Uninstall hooks: `crates/lodestash-desktop/nsis/hooks.nsh`. **Signing:** none until a certificate exists (ADR-0039); `LODESTASH_SIGN_COMMAND`, when set, becomes Tauri's `signCommand` for both exes, the installer's plugin DLLs, the uninstaller and the installer. cargo-dist, cargo-bundle and WiX were the v1 plan and are not used. The models and the ONNX Runtime stay first-run downloads (AI-MODELS-BY-GPU). How to run it: the desktop README, "Running it" |
| **Versioning** | semver for the app; the engine **REST/MCP surface is `/v1/`** and independently versioned. **One app version**, `[workspace.package] version` in `Cargo.toml` (1.0.0): every crate inherits it, `tauri.conf.json` names none so Tauri reads Cargo's, and `web/package.json` repeats it — `bun run release` refuses to build when they disagree |
| **Errors/logging** | `thiserror` (libs) + `anyhow` (boundaries) + `tracing` (structured logs) |

**Test dev-dependencies** (workspace `[dev-dependencies]`, not shipped): `insta` (snapshot
assertions), `proptest` (property-based), `criterion` (benchmarks). `tempfile` is a **runtime**
dependency (test fixture dirs, plus the OS-temp scratch file the in-pack identify drains pull a
payload into — DATA-MODEL §7 / M14). Real-model AI inference is **not** run in CI (non-deterministic, weight-dependent,
slow) — gate those behind `--features model-tests` for local/nightly runs; CI uses mock
`Tagger`/`Embedder` impls.

**Web UI dev-dependencies** (`web/package.json`, v2 plan P6; never bundled, exact versions pinned):
- `vitest` 5.0.5 (MIT) — unit tests for the primitives and app plumbing (keymap scopes, dialog focus trap, menu placement); runs on the Vite already in the tree.
- `jsdom` 30.1.3 (MIT) — the DOM those tests run in. It has no layout, so tests stub geometry; real layout is the contract gate's job (`web/e2e/gate.mjs`, `playwright-core`) — `--gallery` measures the specimens on fixtures, `--app` runs `lodestash-desktop --serve` on a fixture catalog (`cargo run -p lodestash-engine --bin fixture-catalog -- <empty dir>`) and measures and drives the real app (v2 plan P6 Task 6.8). Both write `test-reports/*.csv`.
- `typescript` 5.9.3 (Apache-2.0) — the compiler `svelte-check` checks types with. Vite strips the types; none of it is bundled.
- `@sveltejs/vite-plugin-svelte` 5.1.1 (MIT) — compiles `.svelte` files for Vite and for vitest.
- `svelte-check` 4.7.4 (MIT) — the type gate `bun run build` and `bun run web:check` run.
- `vite` 6.4.3 (MIT) and `playwright-core` 1.62.1 (Apache-2.0) — the bundler and the gate's browser driver (§5.2).
- `svelte` 5.56.8 (MIT) is listed with them and is the exception: its runtime is the one package the bundle carries (the Frontend build row, and the notices, §6).
- No Svelte testing library: tests use Svelte's own `mount` / `flushSync`.

### 5.1 QA matrix — what each layer tests

The rule: **logic lives in pure, testable functions; the render loop and I/O stay thin.** Anything
non-trivial (a branch, a parser, a ranking, a money/security/provenance path) leaves a test behind.

| Layer | What gets tested | Tooling |
|---|---|---|
| `lodestash-core` — catalog | schema migrations apply clean on an empty DB; asset/file CRUD round-trips; soft-delete + move/rename (vanished path + same `content_hash` ⇒ `rel_path` updated, `asset_id`/tags/embeddings preserved) | `cargo test` on in-memory SQLite |
| `lodestash-core` — search | **RRF fusion is deterministic** given fixed BM25 + KNN rank lists; pre-filter is a hard boolean (tag/category/source never leak past it); `k≈60` weighting | unit + `proptest` (fused order invariant under rank perturbation) |
| `lodestash-core` — mapping | rule priority resolution (lower wins); **pinned overrides survive re-apply**; re-map on `taxonomy.version` bump regenerates only non-pinned rows | unit |
| `lodestash-core` — relationships | GUID-pair resolution → expected `asset_relationship` edges; **cross-source edges** resolve (texture in source A ← material in source B); inbound/outbound traversal; dup-guard `UNIQUE(asset_id, project_id)` | unit + corpus |
| `lodestash-ingest` | format detect by magic bytes (table-driven); `.unitypackage` untar → GUID→pathname map; `.meta` `labels:` + GUID-ref parse; content/non-content classification; **existing**: crawl, BLAKE3, dedup | unit + `insta` (parse snapshots) + corpus |
| `lodestash-ai` | tag normalization + confidence thresholding; per-modality `local\|api` routing; trait contracts via **mock** impls | unit (mocks) |
| `lodestash-mcp` + `lodestash-api` | **the MCP↔REST 1:1 invariant is structural** (v2): both planes derive from `lodestash_protocol::OPERATIONS` — the router is held to it by `lodestash-api/tests`, the MCP server's `tools/list` (over real stdio) by `lodestash-mcp/tests/stdio.rs`, and its answers are the app's own (`tests/e2e.rs` against a real `/v1` server); handshake-token rejection | stdio JSON-RPC + HTTP end-to-end tests |
| `lodestash-ui` *(retired at B7)* | ~~pure helpers only: `rebuild_cache` sort/filter order, `thumbnail_grid` column math~~ — migrated into the desktop shell; the egui crate is gone | (history preserved in git) |
| `lodestash-cli` *(planned)* | scan a fixture dir → assert JSON output shape | unit (calls core lib directly) |

**Regression corpus** (`tests/corpus/`, committed): tiny real samples — a few-KB `.unitypackage`
(GUID folders + `.meta` with `labels:` and GUID refs), a BCn `.dds`, an `.fbx`, a `.wav`, a `.psd`,
a material + its textures (to exercise the relationship harvest). Each pairs with an `insta`
snapshot of its parsed output, so a parser regression shows as a reviewable diff. **Keep samples
small and license-clean** (self-authored or CC0) — they ship in the repo.

**Performance gate** (`criterion`, dev/nightly — not a hard CI fail; shared runners are noisy):
crawl throughput, `rebuild_cache` on 100k synthetic rows, hybrid-search latency at 100k vectors.
Tracks the §6/§3 perf claims (FTS5 sub-10 ms, KNN tens-of-ms) so a regression is visible before
release.

---

### 5.2 End-to-end checks (`bun run e2e`)

The UI is a web client of the app's server, so it is tested **in a browser against the real
binary**: `web/e2e/gate.mjs` drives Chromium (`playwright-core`, dev-only, never bundled) against
the design contract — and, for the app itself, against `lodestash-desktop --serve` on a fixture
catalog with every `LODESTASH_*` override set, so no run reads the person's catalog or config
(v2 spec §10.4). The old suite, which attached to the Tauri window over CDP
(`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port`) and drove the person's real app
and catalog, was deleted with the old UI in v2 plan P5; no debugging port is opened anywhere now.

**The window itself** is tested in Rust (`crates/lodestash-desktop`): URL construction, the
navigation rule, the notices and profiles as unit tests; `--serve` / `--background` through the
real binary on temp dirs; and three tests that open a real window on a temp profile and read what
the shell logs about it (`tests/window.rs`, ignored by default — a headless CI has no display).

**Scope rule: the browser suite covers what fails *silently*** — behaviour invisible to
`cargo test` because it lives in the browser, and invisible in a screenshot because a failure looks
like an empty state (a byte route answering 404 is a broken `<img>`, indistinguishable from a
placeholder). Anything assertable in Rust stays in Rust.

**A hang is a failure, not a slow pass.** Every step waits at most 5 s and every check gets a 5 s
budget; a check whose work is genuinely longer declares it at the call site with a comment saying
why. **Each run writes `test-reports/<month>-<day>-<hour>-<minute>.csv`** (local 24-hour time,
git-ignored): one row per check with its result, seconds and origin.

### 5.3 Quick Look 3D viewer — hand-rolled WebGL2, no dependency

> **State (2026-11-23):** rebuilt in `web/src/features/viewer3d` — Quick Look's orbit viewport
> ([plan](superpowers/plans/2026-11-23-v2-orbit-viewport.md)). Still no dependency: the viewer
> (`Viewer3D.svelte` with `renderer.ts`, `camera.ts`, `lsm1.ts`) is one lazily loaded chunk of
> ~14 KB (~6 KB gzipped), fetched the first time Quick Look shows a model. The server half is
> unchanged: `GET /v1/assets/{id}/mesh` and `/slottex/{slot}` (ENGINE-API §2). Added in the
> rebuild: frames are drawn on demand (one animation frame per change, never a loop); every GPU
> object is freed and the context given back (`WEBGL_lose_context`) when the viewport closes; the
> `LSM1` answer is checked before it is uploaded (counts against the buffer, indices against the
> vertices, at most `MESH_DECIMATE_ABOVE` triangles); shading is two-sided rather than culled, and
> the canvas is transparent over the stage's own colour. The v1 viewer (deleted with the old
> `crates/lodestash-desktop/ui/` in v2 plan P5) is the behaviour it was rebuilt from.
>
> **2026-11-30 ([designs 11](superpowers/plans/2026-11-30-v2-designs-11.md)), still no dependency:**
> a material is drawn on the shader ball (`asset_mesh` answers the ball wearing slot 0, its
> albedo — the same single texture the grid ball wears; other maps are named, not drawn), and a
> model still inside its pack is orbited from its one payload, parsed by `mesh::load_untrusted_slotted`
> (the pack browser's bounded, no-other-file read, split by slot) — the same viewer, the same
> program, both in Quick Look and in the pack browser's entry pane.

One Lambert program, an orbit camera and one optional albedo texture. **three.js was evaluated and
rejected** — it would have added ~150 KB gzipped and another runtime package, to supply a scene
graph, loaders and a material system none of which this needs. `LSM1` already hands the frontend
flat `f32`/`u32` arrays, so vertex data goes straight into GPU buffers. It binds **one texture per
material slot** (v1 plan S08): `mesh::load_textured` splits an FBX mesh by material part and reads
glTF/GLB base-colour textures (embedded, data URI or external), the mesh response carries a slot
trailer, and each slot's texture arrives from the slot-texture route — the same resolution the CPU
thumbnail renders from. A slot nothing paints keeps its flat material colour.

Camera constants mirror the retired egui `viewport3d.rs`, and shading mirrors `render3d` so the
viewer and the thumbnails agree.

**Geometry is served undecimated.** `decimate` averages UVs across each vertex cluster, which is
correct for its real consumers (silhouette previews, untextured multiview embeddings) but wrong for
a textured viewer: these are palette atlases of flat colour blocks, so an averaged UV samples
*between* two cells and the model renders speckled. Only meshes above `MESH_DECIMATE_ABOVE`
(300k tris) are cut down, accepting banded textures over a stalled viewer.

## 6. Licensing watch-list

- **Permissive only** in the shipped binary. `russimp`/Assimp = BSD ✅; `FBX2glTF` precompiled embeds
  the proprietary Autodesk FBX SDK — prefer Assimp, or treat FBX2glTF as an optional external tool.
- **AssetRipper is GPL-3.0** — only ever invoke as a *separate CLI subprocess*, never link.
- `UnityPy` MIT ✅; `CUE4Parse` Apache-2.0 ✅ (Unreal, later).
- **Lodestash itself is MIT** (`LICENSE`, ADR-0039).
- **Notices travel with the binaries.** `bun run release` writes `THIRD-PARTY-NOTICES.txt` and the
  installer puts it beside `lodestash-desktop.exe` (`scripts/notices.mjs`): every Rust crate
  compiled in for x86_64-pc-windows-msvc (normal dependencies; build and dev ones are not shipped),
  the web runtime Vite bundles (Svelte, Vite's preload helper), the fonts' OFL texts, and the
  ONNX Runtime and models the app downloads on request (`scripts/notices/downloads.txt`, its
  revisions held to `models.rs` by a test).
- **The crate allow-list is enforced**, by `cargo-about` 0.9.3 (MIT OR Apache-2.0; a dev tool, never
  shipped; `cargo install cargo-about --locked --version 0.9.3 --features cli`) with
  `scripts/notices/about.toml`: MIT, Apache-2.0 (also WITH LLVM-exception), BSD-2/3-Clause, ISC,
  Zlib, Unicode-3.0, MPL-2.0 (file-level copyleft; shipped unmodified: symphonia, cssparser,
  selectors, option-ext), CC0-1.0, CDLA-Permissive-2.0 (webpki-roots' data), BSL-1.0. A crate under
  anything else fails the release; widening the list is a licensing decision recorded here.

---

## 7. Phase-0 spike decisions (resolved)

| Spike | Decision | Rationale |
|---|---|---|
| `ort` vs `candle` | **`ort`** (ONNX Runtime) | Broadest model coverage (SigLIP 2, WD v3, CLAP, YAMNet); pre-built DirectML/CUDA/CPU EPs on Windows; no need to retrain or convert to candle format. |
| `ort` linking (P3, shipped) | **`ort =2.0.0-rc.10` + `load-dynamic`** | Compiles with **no native binary at build** (dlopens `onnxruntime.dll` at runtime), so CI/dev machines don't need the ~200MB runtime. **rc.10 requires ORT 1.22.x** — the app must **bundle the matching `onnxruntime.dll`** (or set `ORT_DYLIB_PATH`); a mismatched/missing runtime makes ort *panic*, so `OnnxTextEmbedder::load` wraps init in `catch_unwind` → clean `Err` → falls back to the stub embedder. **Validated 2026-07-20** against ORT **1.22.0** (win-x64 CPU) via `ORT_DYLIB_PATH`. The shipped **Search-with-AI** embedder is **SigLIP 2 base** (`onnx-community/siglip2-base-patch16-256`, uint8 towers — `lodestash_ai::siglip::SiglipEmbedder`, joint image↔text 768-d): query text → text tower, asset image → vision tower, cosine in one space (`--test siglip_search`, `#[ignore]`). **Zero-setup runtime (shipped 2026-07-20; source changed 2026-11-23)**: rather than wait on packaging, the in-app model manager downloads the official ORT win-x64 runtime, `zip`-extracts `onnxruntime.dll` (and `onnxruntime_providers_shared.dll`) into `<data>/Lodestash/runtime/`, and sets `ORT_DYLIB_PATH` there at startup (a runtime installed while the app runs is bound to `ort` before anything asks it for one — R4, AI-MODELS-BY-GPU "Taken into use without a restart") — a stock win-x64 user needs neither a system runtime nor an installer bundle. The GitHub release archive it first used answered 404 on 2026-11-20; since 2026-11-23 the source is Microsoft's **`Microsoft.ML.OnnxRuntime` 1.22.1** NuGet package, pinned by the registry's SHA-512 and each DLL's SHA-256 ([`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md), "ONNX Runtime — from NuGet"). (Packaging can still ship it beside the exe later; non-win-x64 uses the manual path.) Model files per [`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md), fetched by the P4 model manager into `<data>/Lodestash/models/siglip/` (where the app already looks; `SIGLIP_{VISION,TEXT,TOKENIZER}` env override for dev). *(The MiniLM `OnnxTextEmbedder` from the first `ort` slice remains as tested lib code but is no longer the search path — SigLIP's joint space is the spec.)* `tokenizers` (onig via `cc`) + `ndarray` for token/tensor prep. |
| 3D multiview render for embeddings (P3, shipped) | **CPU rasteriser** (`lodestash_ingest::render3d`, no new deps) | The embed drain runs on a worker thread, but eframe's Glow context is UI-thread-bound — GPU offscreen rendering would need a headless context plus cross-thread coordination. A small z-buffered rasteriser (orthographic, Lambert, 4 orbit views) is thread-safe, dependency-free, and ample at encoder resolution (~256px). **Tradeoff: photoreal/textured output is harder later** — it renders silhouette + material colour only (`MeshData` already carries uvs/albedo if quality demands it). Also the natural engine for the P1 offscreen-thumbnail card. **The real cost is the CPU parse** (`mesh::load_any` via ufbx), not the raster, so GPU offscreen would help little **and** couldn't use eframe's UI-thread Glow context from a worker thread anyway. The fix is a **parse-once cache** (`mesh::load_cached`, 2026-07-26): normalized world-space `MeshData` serialized to a bounds-checked binary keyed by `(path,size,mtime)`; the metrics drain warms it on scan so browse-time thumbnails skip the parse. Chose a MeshData binary over the KANBAN's "normalize→glTF" because only MeshData is consumed internally (glTF would add a writer dep + a parse-back); textures are not cached (thumbnails render untextured). **Low-poly preview proxies (2026-08-01, `decimate.rs`)**: previews no longer render the full mesh — `mesh::load_preview_cached` decimates once by **vertex-cluster (grid-quantization) collapse**, caches the proxy as `<key>-<budget>.lod`, and drops the staging `.msh`. Chosen over quadric-error-metric because QEM needs a half-edge structure + an error heap, while at 128–256 px the silhouette is the entire signal (drop-in replaceable if a proxy ever feeds something that reads surface detail). Budget is a **ratio clamped to a floor and ceiling** per `PreviewQuality`, since a bare ratio leaves a 500k-tri hull heavy and erases a 400-tri prop. Measured on a 31.9k-tri character: 1,026 tris and **3,361 KB → 38 KB** of cache, silhouette intact. The `triangles` facet still comes from `load_cached` — it must report the source count, not the proxy's. No new dependency. |
| Ollama tagging (P4, shipped) | **`ureq`** (blocking, `json` feature) | The tagger runs one call at a time on the persist thread, so a blocking client is the right shape and `reqwest` would drag tokio into `lodestash-ai` for nothing. Loopback only — asset previews must not leave the machine. Base64 for the `images` field is ~15 lines rather than a crate. |
| model download (P4, shipped) | **`ureq`** (blocking, rustls) + **`zip`** (deflate) | The in-app model manager streams SigLIP from HuggingFace + the ORT NuGet package from `api.nuget.org` on a worker thread — a blocking client with TLS + redirects is the right shape; `ureq` is tiny (no tokio/async) vs `reqwest`. `zip` (deflate only) extracts `onnxruntime.dll` from the ORT package (a `.nupkg` is a zip). The only outbound HTTP in the app; the local-first invariant is intact (cloud AI stays opt-in, embeddings stay local). |
| `axum` vs `hyper` | **`axum`** | Tower middleware ecosystem (rate-limit, tracing, auth); ergonomic routing; axum is the standard for production Rust HTTP servers. |
| Assimp vs FBX2glTF vs ufbx | **`ufbx`** (P1, shipped) | Single-file C FBX importer building with `cc` alone — russimp/Assimp needs cmake **and** libclang on the build machine for ~zero extra value (FBX is the dominant Unity mesh format; glTF/GLB/OBJ load via `three-d-asset`). Assimp stays the fallback if long-tail formats (DAE/3DS/LWO…) ever matter; FBX2glTF optional subprocess for Autodesk-SDK edge cases. |
| Chromaprint vs `fpcalc` | **`fpcalc` subprocess** (P2) | Avoids C++ build complexity at P0/P1; shell to system `fpcalc` binary; binding optional later if cross-platform `fpcalc` bundling proves easier. |
| wgpu vs Glow (egui renderer) — **superseded at the B7 cutover (2026-08-07)**; the shell is WebView2 now and renders neither | **`egui_glow`** (OpenGL/WGL) | wgpu requires explicit `surface.configure()` on every resize; the brief gap between reconfiguration and the first presented frame lets the Windows DWM compositor fill with a scaled old frame, producing visible "revert" jitter. OpenGL/WGL buffer swaps are synchronous with the window system and don't have this gap. **Do not switch to wgpu without re-validating resize smoothness on Windows.** |
| three-d on Glow: shared context vs offscreen handoff — **superseded at the B7 cutover**; Quick Look is hand-rolled WebGL2 (§5.3) and no GL context is shared with anything | **shared context** — `three_d::Context::from_gl_context(frame gl)` + egui `PaintCallback` | three-d is glow-based, so it renders straight into egui's frame (`RenderTarget::screen` + scissor to the widget rect): no second context, no readback. Constraint: **eframe and three-d must agree on one `glow` version** (eframe 0.29 ↔ three-d 0.18 ↔ glow 0.14) — upgrade the pair together. egui_glow re-arms its own GL state after each callback, so three-d's state doesn't leak. |
