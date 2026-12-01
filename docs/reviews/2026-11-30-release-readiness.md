# Release readiness — what stands between `main` and a 1.0 people install

> 2026-11-30, on `main` at `9cde6e8`. A read-only review: code and docs read, nothing built or
> run against real data. It answers one question — what is missing before a person can install
> Lodestash and use it day to day — and orders the work into agent-sized batches. It is not a
> design spec. When an item is picked up it gets a card in [`../KANBAN.md`](../KANBAN.md), and
> the doc that owns the area changes in the same commit (CLAUDE.md rules 2 and 4).

Sizes: **S** ≤ half a day · **M** 1–2 days · **L** 3 days or more, for one agent including gates
and doc updates.

## 0. The short answer

**The product is mostly built; how it ships is not.** Every screen is on `main` and gated.
[`web/src/app/gaps.ts`](../../web/src/app/gaps.ts) lists no disabled action (`ACTION_GAPS = {}`,
line 20), and HANDOFF §5 lists only small leftovers. What is missing is everything after
`cargo build`:

- no installer;
- version `0.1.0` everywhere;
- no LICENSE file and no third-party notices;
- no log file: the release exe is a GUI-subsystem binary that logs to stderr, so nothing is kept;
- no About or Help;
- a user guide written for the 2026-08 v1 app.

**Two product gaps bear on first-day trust.**

- A Level 1 import breaks the references inside materials and prefabs, because no `.meta` is
  copied (§M6).
- AI search may not start after the in-app runtime download until the app restarts (§M10).

The Unity plugin is **not** needed for 1.0 (§3). The decisions in HANDOFF §6 block nothing.
Release-scope decisions that HANDOFF does not list do block work (§5).

---

## 1. Answers to the brief

### 1.1 What `bun run release` produces today

Two bare executables in `<target>/release`: `lodestash-desktop.exe` and `lodestash-mcp.exe`.

- The release script says so: "No Tauri CLI and no installer"
  ([`scripts/release.mjs:14`](../../scripts/release.mjs)).
- The web UI is embedded at compile time (`crates/lodestash-api/build.rs`).
- The shell page is embedded through `frontendDist: "shell"`.
- Nothing else is produced: no installer, no zip, no notices, no symbols (`strip = "symbols"`,
  `Cargo.toml:114`).

### 1.2 Installer

- `tauri.conf.json` has a bundle section (`"active": true`, `"targets": "all"`, one PNG icon —
  [`crates/lodestash-desktop/tauri.conf.json:15`](../../crates/lodestash-desktop/tauri.conf.json)).
  Nothing runs the bundler.
- [`TECH-STACK.md:90`](../TECH-STACK.md) still names cargo-dist / cargo-bundle / WiX.
- The only specs for packaging are ROADMAP P6's one line, "Packaging/installer; auto-update;
  first-run model download/management" ([`ROADMAP.md:144`](../ROADMAP.md)), and MILESTONES M6
  ([`MILESTONES.md:20`](../MILESTONES.md)).

Two constraints any installer must keep:

- **The app's file name.** `lodestash-mcp` finds the app only as `lodestash-desktop[.exe]` beside
  itself, or as a handshake `exe` of that name
  ([`crates/lodestash-mcp/src/launch.rs:183`](../../crates/lodestash-mcp/src/launch.rs) and
  `:244`). Tauri's bundler renames the main binary to the product name ("Lodestash.exe") unless
  `mainBinaryName` is set. That rename would break the MCP auto-launch.
- **Both binaries in one folder.** `lodestash-mcp` must be installed beside the app. With Tauri
  that means a sidecar (`bundle.externalBin`), staged under its target-triple name.

### 1.3 Icon, metadata, version

- **Icon.** A placeholder gold diamond: a 4.9 KB `icon.png` and a 4.9 KB, probably single-size,
  `icon.ico` from the v1 scaffold (`crates/lodestash-desktop/icons/`, commit `093e285`).
- **Version.** `0.1.0` in three places that nothing keeps in step:
  - `Cargo.toml:15`;
  - `tauri.conf.json:4`;
  - `web/package.json`.

  `get_server_info` and the MCP `serverInfo` report the Cargo version
  (`crates/lodestash-engine/src/ops/mod.rs:547`).
- **Metadata.** No publisher, copyright or description in the bundle config.

### 1.4 Code signing

- No spec asks for it. A search of `docs/` for signing, Authenticode and SmartScreen finds only
  the ONNX Runtime DLL's own Microsoft signature (AI-MODELS-BY-GPU, "ONNX Runtime — from NuGet").
- An unsigned installer downloaded from the web shows SmartScreen's "Windows protected your PC".
- Files the installer writes carry no mark-of-the-web, so the installer is what needs the
  signature.

### 1.5 Updates

- Nothing is specified beyond the words "auto-update" in ROADMAP P6 and MILESTONES M6. There is
  no design and no code.
- Any update check is outbound network traffic, so the local-first invariant makes it opt-in.

### 1.6 First run on a clean machine

| Need | State | Evidence |
|---|---|---|
| WebView2 | Not handled; a bare exe on a machine without it fails at window creation (rare on Windows 11, possible on Windows 10 LTSC) | no installer |
| ONNX Runtime 1.22.1 | In-app download on win-x64 (ADR-0030), pinned. Manual elsewhere | `crates/lodestash-engine/src/models.rs:363` |
| Models | SigLIP 2 (~410 MB) and CLAP (~154 MB): in-app downloads, pinned to Hugging Face revisions; one CPU set only | `models.rs:6`, `:106`, `:223` |
| ORT applied after an in-session download | **Suspect.** `apply_ort_dylib_env` runs once, at start-up ([`crates/lodestash-desktop/src/lib.rs:41`](../../crates/lodestash-desktop/src/lib.rs)), and only if the DLL is already there. The download job does not call it ([`crates/lodestash-engine/src/ops/system.rs:122`](../../crates/lodestash-engine/src/ops/system.rs)). The embedder slot retries every 60 s (`crates/lodestash-engine/src/appraise/embedders.rs:117`), but `ort` may dlopen a bare `onnxruntime.dll` from the default search path, or fail. | needs a clean-VM run |
| Python / UnityPy | Not required: "designed, not built" ([`README.md`](../../README.md) stack table); `.unitypackage` needs no Python | TECH-STACK §3 |
| `fpcalc` / Ollama | Not required: no `fpcalc` in the code; Ollama is an optional tagger | `crates/lodestash-ai/src/ollama.rs` |

### 1.7 The upgrade from v1 data

This part is sound in code:

- the first v2 open takes `<catalog>.v31.bak` and never prunes it;
- newer schemas are refused;
- each step is transactional;
- DATA-MODEL §13 "Lifecycle" documents it, and `crates/lodestash-core/src/catalog/tests_lifecycle.rs:642`
  tests it.

**It has never run on a real v1 catalog.** HANDOFF §5 lists "the first launch on the real profile"
as the owner's step, and §6 gives the procedure. Its duration at real size is unmeasured. Users
other than the owner have no v1 data, so for them this path becomes the 1.0 → 1.x upgrade path,
which works the same way.

### 1.8 Licence notices

- Cargo declares `license = "MIT"` (`Cargo.toml:18`), but the repository has **no LICENSE file**.
- There is no third-party notice for the statically linked crates: MIT and Apache-2.0 both
  require the notice to travel with binaries.
- The fonts' OFL texts do ship, in `web/public/fonts/*-OFL.txt`, and are served.
- The ONNX Runtime package's licence is not kept: only the DLLs are extracted from the `.nupkg`.
- Model licences (SigLIP 2, CLAP) are not shown anywhere.

### 1.9 Uninstall

Nothing is specified. What a person accumulates:

- `%APPDATA%\Lodestash`:
  - `catalog.db` and its backups (`crates/lodestash-engine/src/paths.rs:93`);
  - `config.json` (`crates/lodestash-engine/src/config.rs:886`);
  - `models\`, about 560 MB;
  - `runtime\` (`models.rs:345`).
- `%LOCALAPPDATA%\Lodestash`: `thumbs\`, `workspace\` (extracted packs) and `engine.json`
  (`paths.rs:28`).
- The `Lodestash` entries in Windows Credential Manager (`crates/lodestash-engine/src/secrets.rs:5`).
- The WebView2 profile under the bundle identifier `dev.flamfoof.lodestash`.

Tauri's NSIS "delete app data" checkbox removes only the identifier-named folders, so on its own
it would leave every Lodestash folder behind. Files copied into Unity projects are the person's,
and uninstall must leave them.

### 1.10 User-facing docs, Help, About

- [`USER-GUIDE.md`](../USER-GUIDE.md) is v1-era and now wrong in several places:
  - its status note (line 7) says the Unity bridge is not runnable, but Level 1 works;
  - it tells the person to run identification first, but ADR-0008 made appraisal a background job;
  - it promises "account sync" (line 191), which does not exist;
  - it describes a "Let agents read asset bytes" switch (line 198) that ADR-0032 replaced.
- [`README.md:92`](../../README.md) says the orbit viewport "is not rebuilt yet"; it has been,
  since V2-OV.
- The README has no install section for users.
- The app has no About, version display, Help link or licences view, and UI-SPEC specifies none.
  The only external links are per-asset licence URLs (UI-SPEC §0.0, `open_external`).

---

## 2. Must for release

### M1 — Release-scope decisions (owner)

- **What:** the decisions in §5 that the work below needs: licence, platform, version, channel,
  signing.
- **Evidence:** none is written anywhere. Cargo says MIT with no LICENSE file; MILESTONES says
  "v1 ships at M5" with the plugin ([`MILESTONES.md:22`](../MILESTONES.md)).
- **Approach:** the owner answers §5. The lead records the cut as an ADR, "1.0 release scope",
  which supersedes MILESTONES' "v1 ships at M5" sentence and ROADMAP P5's plugin exit.
- **Size:** S. **Depends on:** nothing; it blocks Batches 1 and 2.

### M2 — A Windows installer from `bun run release`

- **What:** one command produces a per-user NSIS installer plus a portable zip, holding both
  binaries side by side.
- **Evidence:** §1.1, §1.2.
- **Approach:**
  - Use the Tauri 2 bundler (Tauri 2.11 is in `Cargo.lock`). Set `bundle.targets` to `["nsis"]`:
    no WiX, no admin rights, and the WebView2 download bootstrapper is built in.
  - Set `mainBinaryName: "lodestash-desktop"`.
  - Add `lodestash-mcp` as `bundle.externalBin`, staged by `release.mjs` as
    `lodestash-mcp-<triple>.exe`.
  - `release.mjs` runs `tauri build` after the web build. Keep its own checks: the UI is present
    and both binaries exist.
  - Pin `@tauri-apps/cli` in the root `package.json`.
  - Replace TECH-STACK §5's "Packaging" row.
  - Proof: a test of `releaseSteps()` (the existing pure function), plus an install, launch and
    uninstall on a clean VM (M10).
- **Size:** M. **Depends on:** M1 (platform, version).

### M3 — One version, and the bundle's metadata

- **What:** the version comes from one place and is set to the release number. The installer
  names the publisher.
- **Evidence:** §1.3: `0.1.0` in `Cargo.toml:15`, `tauri.conf.json:4` and `web/package.json`.
- **Approach:**
  - Drop `version` from `tauri.conf.json`; Tauri then uses Cargo's.
  - A `release.mjs` check fails when `web/package.json` disagrees with Cargo.
  - Add `publisher`, `copyright`, `shortDescription` and `homepage`.
  - `/v1` stays `v1`: the app version and the API version are independent (TECH-STACK
    "Versioning").
- **Size:** S. **Depends on:** M1.

### M4 — LICENSE and third-party notices shipped

- **What:** a LICENSE file at the root, plus a generated notices file installed with the app and
  readable from inside it.
- **Evidence:** §1.8.
- **Approach:**
  - `cargo about generate` (or an equivalent script over `cargo metadata`), run inside
    `bun run release` and failing on any licence outside an allow-list (MIT, Apache-2.0, BSD,
    ISC, Zlib, Unicode, OFL, MPL-2.0 file-level).
  - Append the web dependencies (Svelte only, at runtime), the font OFLs, the ONNX Runtime's MIT
    licence, and the models' licences with their Hugging Face revisions.
  - Ship the file as a bundle resource.
  - TECH-STACK §6 gains the tool and the rule.
- **Size:** S–M. **Depends on:** M1 (the project's own licence).

### M5 — Uninstall and the data it leaves

- **What:** the uninstaller removes the program and offers to remove the data. Either way, the
  user guide says where every piece lives.
- **Evidence:** §1.9.
- **Approach:**
  - An NSIS uninstall hook (`bundle.windows.nsis.installerHooks`). When the "delete app data" box
    is ticked it removes `%APPDATA%\Lodestash` and `%LOCALAPPDATA%\Lodestash`, and deletes the
    `Lodestash` Credential Manager entries (`cmdkey /delete`).
  - Default: keep the data. The catalog holds the person's hand work.
  - Close a running `--background` instance before files are replaced. The installer's
    running-app check covers the desktop exe. A host-spawned `lodestash-mcp` holding its exe is
    named in the guide.
- **Size:** S. **Depends on:** M2.

### M6 — A Level 1 import keeps references inside what it copies

- **What:** a prefab or material copied into a project still points at the mesh and textures
  copied with it.
- **Evidence:**
  - [`crates/lodestash-engine/src/ops/file_copy.rs:20`](../../crates/lodestash-engine/src/ops/file_copy.rs):
    "No `.meta` is written".
  - ADR-0036 Consequences: "Materials keep their texture references only by name, not GUID".
  - The Level 1 plan's *Not done*
    (`docs/superpowers/plans/2026-11-30-v2-level1-bridge.md:145`).
  - Without the original `.meta`, Unity mints new GUIDs, so every GUID reference inside a copied
    `.mat`, `.prefab` or `.controller` breaks: pink materials and prefabs with missing meshes.
    That is the headline job, failing on the most common Asset Store content.
- **Approach:**
  - Copy each file's own `.meta` with it, from the pack's tar entry or the sibling `.meta` in a
    folder library, **when its GUID is not already used in the project**. Unity's own package
    import does the same.
  - Check collisions with one scan of the project's `Assets/**/*.meta` `guid:` lines, done once per
    run.
  - On a collision, leave out that `.meta`, count the file in the answer, and have the toast say
    that its references may need re-pointing.
  - Record the carried GUID in `import_record.unity_guid`. The dup-guard then gets GUIDs at
    Level 1 too.
  - Prove it with `tests_level1.rs` cases: a closure keeps GUIDs; a collision leaves the meta out;
    an overwrite keeps the existing meta.
  - The design changes and needs its own ADR: it supersedes ADR-0036 point 4 and ENGINE-API
    §5.5's "GUIDs are reassigned per import" for files copied together.
- **Size:** M–L. **Depends on:** nothing.

### M7 — State the release's Unity scope in the docs

- **What:** ROADMAP's v1 definition of done and MILESTONES agree with what 1.0 ships: Level 1, no
  plugin.
- **Evidence:**
  - [`ROADMAP.md:216`](../ROADMAP.md): the definition of done says imports land "via the import
    queue".
  - The P5 exit criteria require the Unity editor window.
  - [`MILESTONES.md:22`](../MILESTONES.md): "v1 ships at M5".
  - Against those: v2 spec §14 puts the plugin out of scope, and ADR-0036 makes Level 1 the
    working path.
- **Approach:** fold into M1's ADR. Edit ROADMAP's definition of done and P5 exit, MILESTONES M5,
  and the KANBAN UPM card ([`KANBAN.md:212`](../KANBAN.md)), which becomes "1.1".
- **Size:** S. **Depends on:** M1.

### M8 — A log file and a panic record

- **What:** a release build keeps what went wrong.
- **Evidence:**
  - [`crates/lodestash-desktop/src/main.rs:2`](../../crates/lodestash-desktop/src/main.rs): the
    release exe is GUI-subsystem.
  - `crates/lodestash-desktop/src/lib.rs:23`: tracing writes to stderr, which a GUI exe throws
    away.
  - No `panic::set_hook` anywhere.
  - Spec §1 item 5 ("No silent failure") is met on screen, but no record is kept for support.
- **Approach:**
  - `tracing_subscriber`'s `with_writer` to `%LOCALAPPDATA%\Lodestash\logs\lodestash-<date>.log`.
    No new crate: a small daily file writer that keeps 7 files.
  - Keep stderr in debug builds and under `--serve`.
  - A panic hook writes the message and location before the default hook runs.
  - The existing "no credential in a log line" test in `lodestash-api` extends to the file.
- **Size:** S. **Depends on:** nothing.

### M9 — About and Help in the app

- **What:** the person can see:
  - the version, the API version and the schema version;
  - where their data is, with Reveal;
  - the licences (M4);
  - the user guide;
  - the logs folder.
- **Evidence:** §1.10. UI-SPEC has no such surface.
- **Approach:**
  - A small ABOUT card at the end of Settings. It reuses the `SectionCard` well shape, so it
    needs one prototype drawing and one contract state, per ADR-0023.
  - A `Ui`-only `app_info` read with version, schema, data paths and the notices' path. The guide
    and the release page open through `open_external`.
  - UI-SPEC §11 gains a subsection.
  - Smallest acceptable form: a DEVIATIONS row until the designer draws it.
- **Size:** M. **Depends on:** M4 (notices path), M8 (logs path).

### M10 — First run on a clean machine, proven

- **What:** a Windows 10 and a Windows 11 VM, with no dev tools and no ONNX Runtime: install →
  onboarding → scan → download the runtime and models → AI search works **without a restart**
  → Delete → uninstall.
- **Evidence:** §1.6, the "ORT applied after an in-session download" row.
- **Approach:**
  - Have `download_ort` call `apply_ort_dylib_env` after a verified install, and only when no
    embedder has been resolved yet.
  - If `ort`'s one-time dylib load has already happened, the Settings well says "restart to use"
    — a stated fallback, not silence.
  - Write the run up as a checklist in the release notes (M11); it is the release gate humans run.
- **Size:** S (fix) + M (VM run). **Depends on:** M2.

### M11 — A user guide that matches the app

- **What:** rewrite USER-GUIDE as v2's getting-started page. Give the README a "Download and
  install" section ahead of the developer one.
- **Evidence:** §1.10.
- **Approach:** one page, in the order a person meets things:
  1. install, including the SmartScreen note if unsigned;
  2. first run and onboarding;
  3. local AI: what downloads and how big;
  4. search: Tags / AI (ADR-0029);
  5. staging and Connect a Unity project (Level 1: what lands and what does not);
  6. MCP hosts (`lodestash-mcp`, the Settings card's commands, per-destination byte consent);
  7. Remove vs Delete (ADR-0027);
  8. where data lives, backup and restore;
  9. uninstall;
  10. troubleshooting: logs, `catalog_locked`, the runtime.

  Link to the owning docs instead of restating them. Delete the account-sync tip. Add a short
  CHANGELOG for 1.0.
- **Size:** M. **Depends on:** M2, M5, M6, M8, M9, M10 (it describes them).

### M12 — A scale rehearsal at 100k assets

- **What:** measure before promising. What has been measured, and what has not:

  | Path | Measured at 100k? |
  |---|---|
  | Library reads (~60–90 ms a page) | yes |
  | first scan and appraisal throughput | no |
  | AI-search latency and memory **while appraisal is writing embeddings** | no |
  | the Asset Store cache's first sync | no |
  | thumbnail-cache churn at the 2 GB cap | no |

- **Evidence:**
  - [`crates/lodestash-engine/tests/read_model_bench.rs:1`](../../crates/lodestash-engine/tests/read_model_bench.rs)
    measures reads only.
  - The criterion card ([`KANBAN.md:234`](../KANBAN.md)) is open.
  - The vector index is a resident `Vec<f32>` per model, rebuilt per embedding generation
    (`crates/lodestash-core/src/catalog/snapshots.rs:1`, `crates/lodestash-core/src/vector.rs:50`).
    100k × 768 floats is about 300 MB. While appraisal moves the generation, every AI search can
    rebuild it, and a query holding the old snapshot doubles the memory for a moment.
  - The first sync gunzips every pack's tar to list it, so a 100 GB cache streams 100 GB.
- **Approach:**
  - Extend `read_model_bench`'s synthetic catalog with 100k embeddings. Time `query_assets` in AI
    mode at a steady state and with generation churn.
  - Run a real-file scan rehearsal on a copy, or a synthetic tree, of 10k and 100k files with
    models installed.
  - Record the numbers in the read-model plan's style, and state budgets in
    IDENTIFICATION-AND-SEARCH.
  - Fix only what misses a budget. The likely fix for churn is rebuilding the snapshot no more
    than once every N seconds while a pass runs (Should S9).
- **Size:** M. **Depends on:** nothing. It runs on synthetic data, never the owner's library.

### M13 — The owner's release rehearsal

- **What:**
  - the v31 → v43 upgrade on the real profile, by HANDOFF §6's procedure, timed;
  - one real MCP host (Claude Code or Codex) running search → `import_to_project` into a scratch
    Unity project at Level 1, after M6;
  - the installer path end to end.
- **Evidence:**
  - HANDOFF §5: "The owner's" items.
  - ROADMAP's definition of done names the MCP import.
  - CLAUDE.md: "prove the real host can call it".
- **Approach:** the owner's steps. Agents never touch the real profile.
- **Size:** S. **Depends on:** M2, M6, M10.

---

## 3. The Unity side: is the UPM plugin (Level 2) required?

**No. Level 1 is enough for 1.0. Ship the plugin as 1.1.**

- **The current design excludes it.** v2 spec §14 ("Out of scope … the Unity UPM plugin itself
  (its `/v1` contract is preserved)") governs over ROADMAP's v1-era definition of done.
- **ADR-0036 already makes Level 1 the import path.** It applies the dup-guard, Overwrite/Skip
  existing, batch undo and provenance to a copy exactly as to an ack. The definition of done's
  user-visible outcomes are all met at Level 1:
  - an asset pulled into the open project from the UI and from MCP;
  - provenance recorded;
  - re-imports dup-guarded;
  - the licence surfaced in the inspector and pack stats.

  The one missing piece is "via the import queue", which is mechanism, not outcome.
- **What Level 1 lacks, and what to do about each:**
  - **Captured GUIDs and intact references** — fixed by M6, without a plugin.
  - **Browse and stage from inside the Unity editor** — a convenience. Users have the app window
    beside the editor.
  - **Import on the main thread with `AssetDatabase`** — Unity imports the copied files on the
    next focus, which ADR-0036 accepts.
- **The plugin is a separate product.** It is C#, needs a UPM package, Unity-version testing and
  its own release channel: L-size and more. Holding 1.0 for it puts a large item on the critical
  path to buy something Level 1 already delivers.

Do M7 so the docs stop saying otherwise.

---

## 4. Should

| # | What | Evidence | Approach | Size | Depends on |
|---|---|---|---|---|---|
| S1 | **Sign the installer** | §1.4; SmartScreen blocks unsigned downloads | Azure Trusted Signing (cheapest for an individual where eligible), or an OV certificate, through Tauri's `bundle.windows.signCommand`; sign `lodestash-mcp.exe` too. Unsigned is acceptable only for a release to the owner and friends, with M11's SmartScreen note | S, plus the owner's account | M1, M2 |
| S2 | **Routine catalog backups and an integrity check** | Backups exist only before a migration (DATA-MODEL §13); no `quick_check` anywhere. The catalog holds hand tags, confirmations and collections that no rescan can recover | At most once a day, on a quiet writer, `VACUUM INTO <catalog>.daily-<n>.bak`, keeping 3. `PRAGMA quick_check` on open, and a typed `catalog_damaged` start-up notice that offers the newest backup. DATA-MODEL §13 owns it | M | — |
| S3 | **A real icon set** | §1.3: placeholder art, likely one ICO size | `tauri icon` from a 1024 px master of the brand diamond: a multi-size ICO (16–256) and the PNG set; NSIS header and sidebar art optional | S (plus the art) | M2 |
| S4 | **HDR and EXR textures preview** | `image` is built without `hdr`/`exr` ([`Cargo.toml:57`](../../Cargo.toml)), yet both are catalogued as images (`crates/lodestash-ingest/src/detect.rs:20`) and README promises them. Skyboxes in Unity packs are often HDR/EXR | Enable both features (the `exr` crate is BSD-3); tone-map to 8-bit for the thumbnail (Reinhard); add a test per format; TECH-STACK row | S | — |
| S5 | **Level 1's leftover honesty** | The Level 1 plan's *Not done*: the toast does not report `left`; cross-pack GUID references are not flagged in the tray | The tray's result toast names `left` and `outside` (the closure's references that the copy could not carry) | S | M6 |
| S6 | **Release notes and a changelog** | none exist | `CHANGELOG.md` with 1.0's contents and known limits (Windows-only, CPU models, Level 1); the release page body is taken from it | S | M11 |
| S7 | **Record HANDOFF §6's open questions as decided** | HANDOFF §6 | The recommended answers in §5 below, written into each plan's *Open questions* and HANDOFF §6 | S | — |
| S8 | **The Codex pilot** (MCP asset analysis, ten models) | HANDOFF §5 "The owner's"; MCP-ASSET-ANALYSIS | The owner runs it. It is the only real-host proof of the agent write path (tags, description) | S (owner) | M13 |
| S9 | **Snapshot churn bounded** | M12's hypothesis | Rebuild a model's snapshot at most every 10 s while appraisal is writing, serving the last one (it is immutable). Its staleness is the same class as the eligibility rule in `snapshots.rs` | S | M12's numbers |
| S10 | **An opt-in "check for updates" link** | §1.5 | About's "Release notes ↗" opens the release page (`open_external`). No background check: local-first. A real updater is L3 | S | M9 |

---

## 5. Owner decisions

### New, and blocking (M1)

| Question | Recommended answer | Why |
|---|---|---|
| The project's licence | **Decide between MIT (as Cargo says) and proprietary / source-available**, then add the file | The binary's notices and the installer's licence page both depend on it. MIT is the zero-friction default if the repository is or will be public |
| Platforms for 1.0 | **Windows x64 only** | The runtime auto-download is win-x64 only (`models.rs:363`), the DLL path is Windows-shaped (`models.rs:349`), the MCP token store is Windows-only (`crates/lodestash-engine/Cargo.toml:64`), and v2 has never been built on a Mac (HANDOFF §4) |
| Version | **1.0.0**, or 0.9.0 if the first release goes to a handful of testers | MILESTONES calls this v1 |
| Channel | **GitHub Releases** on the existing repository (`Cargo.toml` `repository`) | The cheapest option, and one the S10 link can point at |
| Signing | **Sign** if anyone but the owner installs it (S1) | First-day trust |

### HANDOFF §6, the open four

None of the four blocks release.

| Question | Recommended answer |
|---|---|
| An Identify tier setting and GPU model sets | **Ship 1.0 with the one CPU set**, as built and as UI-SPEC §11.2 already says ("the tier cards are drawn and not built"). Tiers come with DirectML/CUDA execution providers (L4) |
| MCP over HTTP: browser origins; claiming 2026-07-28 | **No origin allow-list** (refuse every browser origin; nothing asks for one). **Claim 2026-07-28 when `rmcp` validates its headers**, not before: hand-rolling validation the library will own is churn |
| MCP HTTP: a credential store on Linux/macOS | **Moot for a Windows-only 1.0.** Later: `keyring` with `apple-native` and `linux-native-sync-persistent`, falling back to a 0600 file (a dependency decision, TECH-STACK) |
| ALLOWED ACTIONS: a bulk switch | **Yes, later:** a single "Read-only" preset beside the rows (L11). Not needed for 1.0 |

---

## 6. Risks

| Risk | Severity | State | Mitigation |
|---|---|---|---|
| A Level 1 import makes broken prefabs and materials | **High (trust)** | real, by design (§M6) | M6 |
| Catalog corruption loses the person's hand work | High (data) | no routine backup, no integrity check | S2; the guide's backup section (M11) |
| Delete on a volume with no recycle bin | High if wrong | **Handled.** `trash` 5.4 uses `FOF_WANTNUKEWARNING` with `FOF_NO_UI` and reports a refused item; the engine refuses rather than unlinks ([`crates/lodestash-engine/src/recycle.rs:15`](../../crates/lodestash-engine/src/recycle.rs)) | A manual check on a USB stick and a network share in M10 |
| The first upgrade of a large real catalog is slow or fails | Medium | tested at unit level; never on real data | M13 (its `.v31.bak` is kept permanently, and the shell shows "migrating") |
| AI search silently off after a fresh runtime download | Medium (trust) | suspected (§1.6) | M10 |
| AI search memory and latency during the first appraisal at 100k | Medium | unmeasured | M12, S9 |
| First sync of a large Asset Store cache takes a long time | Medium (perception) | unmeasured; streams every archive | M12; the onboarding step-2 copy already says appraisal continues in the background |
| No diagnostics after a crash in the field | Medium | real | M8 |
| SmartScreen or antivirus distrust of an unsigned exe that runs a loopback server and spawns processes | Medium | real | S1 |
| Models and catalog in Roaming AppData (`dirs::data_dir`) | Low | ~560 MB of models plus the catalog roam on domain profiles | L10 |
| The engine writing into a Unity project (ADR-0036) | Low | fenced, atomic, tested on links, junctions and Stop | keep the tests; M6 must keep the fence |

---

## 7. Later

| # | What | Evidence | Size |
|---|---|---|---|
| L1 | The Unity UPM plugin (Level 2): browse, stage and import in the editor, with GUID capture by ack | v2 spec §14; [`KANBAN.md:212`](../KANBAN.md) | L |
| L2 | macOS and Linux releases: runtime download per platform (the NuGet package holds them), `libonnxruntime` naming, credential stores, a first macOS build | `models.rs:363`, HANDOFF §4 | L |
| L3 | A real updater (the Tauri updater plugin, its signing key, opt-in) | ROADMAP P6 | M |
| L4 | GPU tiers: DirectML/CUDA execution providers and per-tier model sets (UI-SPEC §11.2) | AI-MODELS-BY-GPU | L |
| L5 | The UnityPy sidecar for compiled bundles | TECH-STACK §3, README | L |
| L6 | Long-tail previews: KTX2/ASTC/PVR/CRN, `.kra`/`.pdn`/`.aseprite`, `.blend`, MaterialX (catalogued by `detect.rs`, not drawn) | `crates/lodestash-ingest/src/raster.rs` | M each |
| L7 | ~~A credential per agent destination~~ (built 2026-12-01, R14, [ADR-0044](../decisions/ADR-0044-a-token-per-agent-destination.md)); textured evidence views | HANDOFF §5 "Left by the merged slices" | M |
| L8 | The contract gate's steps 2 and 3 (screenshot baseline, side-by-side report) | spec §10.4 | M |
| L9 | Credits/attribution export; Unity account sync (★ MX) | ROADMAP P7, MILESTONES | M / L |
| L10 | Models and caches in Local, not Roaming, AppData (with a one-time move) | `models.rs:345`, `paths.rs:93` | S |
| L11 | MCP HTTP beyond loopback (TLS, OAuth); ~~ALLOWED ACTIONS' read-only preset~~ (built 2026-12-01, R14) | MCP HTTP plan | L / S |
| L12 | Housekeeping: the untracked stray `$null` file at the repository root | `git status` | S |

---

## 8. Batches and order

Two agents at a time (the rewrite plan's rule). The lead adds every release card to
[`../KANBAN.md`](../KANBAN.md) in one commit before wave 1, so agents tick their own lines and
never add cards in parallel. Each batch ends with the HANDOFF §4 gates and the owning doc updated
(CLAUDE.md rules 2, 5 and 6).

| Wave | Agent A | Agent B |
|---|---|---|
| 0 | **The owner:** M1, and the §5 answers (the lead writes M1's ADR and S7) | — |
| 1 | **Batch 1 — Installer and identity:** M2, M3, M4, M5, S3 | **Batch 2 — Unity import correctness:** M6, S5, M7 |
| 2 | **Batch 3 — Diagnostics and About:** M8, M9, S10 | **Batch 4 — First run and media:** M10's fix, S4, S1's wiring (if signing is decided) |
| 3 | **Batch 5 — Scale and data safety:** M12, S9, S2 | **Batch 6 — Words:** M11, S6 |
| 4 | **The owner:** M10's VM run, M13, S8, then publish | — |

What each batch touches, so a pair never shares a file:

- **Batch 1:**
  - `crates/lodestash-desktop/tauri.conf.json`, `crates/lodestash-desktop/icons/`;
  - a new NSIS hooks file in the desktop crate;
  - `scripts/release.mjs` and its test, the root `package.json`;
  - `Cargo.toml` (`[workspace.package]` only), `web/package.json`;
  - LICENSE, the notices script and its config;
  - TECH-STACK §5–§6, `crates/lodestash-desktop/README.md` ("Running it").
- **Batch 2:**
  - `crates/lodestash-engine/src/ops/file_copy.rs`, `ops/tests_level1.rs`, `ops/tests_pack_import.rs`;
  - the tray's toast (`web/src/features/staging/`);
  - ENGINE-API §5.5 and §5.7, MCP-AND-ENGINES §3;
  - a new ADR superseding ADR-0036 point 4;
  - ROADMAP's definition of done and P5, MILESTONES M5.
- **Batch 3:**
  - `crates/lodestash-desktop/src/lib.rs`;
  - `crates/lodestash-protocol/src/ops.rs` (`app_info`), `crates/lodestash-engine/src/ops/system.rs`;
  - `web/src/screens/SettingsScreen.svelte` and a new About card, `web/src/api/generated.ts`;
  - the prototype, `docs/design/contract.json` and `vocabulary.json`;
  - UI-SPEC §11.
  - It needs Batch 1's notices path, which is why it is in wave 2.
- **Batch 4:**
  - `crates/lodestash-engine/src/models.rs`;
  - `crates/lodestash-ingest/src/raster.rs` and its tests;
  - the root `Cargo.toml` `image` features (wave 1 has finished with that file);
  - TECH-STACK §2 (image row), AI-MODELS-BY-GPU's runtime section.
  - It does not touch `ops/system.rs`, which is Batch 3's: the post-install call lives in
    `models.rs`.
- **Batch 5:**
  - `crates/lodestash-core/src/catalog/mod.rs` (`quick_check`, daily backup);
  - the writer's idle scheduling (`crates/lodestash-engine/src/writer/`);
  - `crates/lodestash-core/src/catalog/snapshots.rs`;
  - `crates/lodestash-engine/tests/read_model_bench.rs` or a sibling bench;
  - DATA-MODEL §13, IDENTIFICATION-AND-SEARCH (the budgets).
- **Batch 6:**
  - `docs/USER-GUIDE.md`, `README.md`, a new CHANGELOG, HANDOFF §3 and §5.
  - Last, because it describes what Batches 1–5 made.

**The critical path is M1 → Batch 1 → Batch 3 → Batch 6 → the owner's rehearsal.** That is about
2–3 agent-days after the decisions. M6 (Batch 2) is the largest single item and runs alongside.
