# R4 — the ONNX Runtime works right after its download; HDR and EXR preview

> 2026-12-01 · board card **R4** (Release lane, from `main` at `c2a1fd7`). The
> [release-readiness review](../../reviews/2026-11-30-release-readiness.md)'s Batch 4: **M10's fix**
> (§1.6's "ORT applied after an in-session download" row) and **S4**. S1's wiring was R1's. The
> owner was away and said to take the recommended option: each choice is recorded below.

## §1 The runtime after an in-app download (M10's fix)

**Governing docs:** [`AI-MODELS-BY-GPU.md`](../../AI-MODELS-BY-GPU.md) "ONNX Runtime — from NuGet,
pinned twice" (now with *Taken into use without a restart*);
[ADR-0030](../../decisions/ADR-0030-the-onnx-runtime-comes-from-nuget.md).

**The suspicion was real** — worse than the review guessed. Read from `ort 2.0.0-rc.10`
(`src/lib.rs`, `dylib_path` and `lib_handle`):

- `ort` reads `ORT_DYLIB_PATH` once, into a once-only cell, the first time anything asks it for the
  runtime; the library it opens goes into another. Neither is ever re-read.
- `apply_ort_dylib_env` set that variable only at start-up and only if the DLL was already there;
  the download job never set it. So after an in-session download, the first load found the
  variable unset and fell back to the bare `onnxruntime.dll` on the OS search path. The runtime
  folder is not on it, so AI search stayed off until a restart — in every order (runtime then
  models, or models then runtime).
- On this machine, as on current Windows 11, the bare name **does** resolve: to
  `C:\Windows\System32\onnxruntime.dll`, file version `1.17.…` (Windows' own). `ort` opens it, then
  refuses it as older than 1.22 (a panic the loaders catch), and keeps it open for the life of the
  process. So the in-session download could never take effect, and an unpinned OS runtime was
  being loaded into the process.

**Fix, as built** (`ort` binds once per process, so the answer is to bind it at the right time, not
to re-bind):

- `crates/lodestash-ai/src/runtime.rs` — `ready()`: `ort` may be asked only once a runtime is
  *chosen*: `ORT_DYLIB_PATH`, a runtime beside the executable (`ort`'s own first choice), or one
  bound by `bind()`. Each loader (`SiglipEmbedder`, `ClapEmbedder`, `OnnxTextEmbedder`) asks it
  first, so `ort` never reaches the search path. `bind(dll)` calls `ort::init_from` (sets `ort`'s
  path cell, no environment write — sound from any thread) when nothing has chosen one, and answers
  `ChosenElsewhere` for an override and `RestartNeeded` for a second, different runtime.
- `crates/lodestash-engine/src/models.rs` — `download_ort` ends with `use_runtime_in(dir)`: binds the
  verified DLL, or returns "restart Lodestash to use it" as the job's error (the tray shows it), so
  the restart case is said, not silent. It is unreachable today (one runtime path), kept as the
  stated fallback the review asked for. `models::installs()` counts installs finished in this
  process (the runtime, and SigLIP and CLAP downloads).
- `appraise/embedders.rs` — the query side's `EmbedderSlot` retries a remembered miss as soon as
  `installs()` moves, not after its 60 s.
- `writer/identify.rs` — the idle lane resolved its embedders once at writer start; it now resolves a
  space that has none once per install (`pick_up_installs`), so auto-identify starts too.
- Not touched: `crates/lodestash-desktop/src/lib.rs` (R3's file; the start-up `apply_ort_dylib_env`
  call stays as it was and is still correct) and `ops/system.rs` (Batch 3's; the download job's
  call into `download_ort` is unchanged). No UI change: the Settings row already flips to installed
  when the file lands, and it is now true.

**Choices.**

- *Bind after install, not "restart to use".* The review offered both; binding works because
  nothing asks `ort` before a runtime is chosen, so its path cell is still empty when the download
  finishes. Tradeoff: a runtime that is only on the OS search path (`PATH`, `System32`) is no longer
  used — the supported ways are the app's own folder, beside the exe, or `ORT_DYLIB_PATH`, which is
  what AI-MODELS-BY-GPU already documented.
- *`ort::init_from` over `set_var`.* Setting the variable after start-up races every other thread's
  environment reads; `init_from` writes only `ort`'s own once-only cell.

**Tests.** `crates/lodestash-engine/tests/runtime_after_install.rs` (a process of its own, since the
binding is once per process): a stand-in runtime in a temp folder; `ready()` refuses before, is
`Ok` after `use_runtime_in`, the bound path is the temp DLL, `installs()` moved; the same runtime
again is fine; a different one says restart. `appraise::embedders::tests::a_remembered_miss_is_tried_again_once_something_is_installed`,
`writer::tests::the_idle_lane_picks_up_what_was_installed_while_it_ran`, and `runtime::tests` for the
decision table. Nothing is downloaded and no runtime is loaded. The clean-VM run that proves it on
a real install is M10's, the owner's (R7).

## §2 HDR and EXR textures preview (S4)

**Governing docs:** [`INGESTION.md`](../../INGESTION.md) §4 (EXR / HDR row) and §5;
[`TECH-STACK.md`](../../TECH-STACK.md) §2 (Images row).

As built:

- Root `Cargo.toml`: `image` gains `hdr` (its own Radiance decoder, no new crate) and `exr`.
- `crates/lodestash-ingest/src/raster.rs` — every entry point (`decode`, `decode_bytes`,
  `decode_bytes_bounded`) passes a float result (`Rgb32F`, `Rgba32F`: HDR, EXR, a float TIFF)
  through `tone_map` to 8-bit sRGB RGBA, so thumbnails, Quick Look's preview, the perceptual hash and
  the SigLIP embedding all see a display picture. The bounded path's limits apply to the float
  decode as before; the 8-bit buffer the tone map adds is a quarter to a third of it.

**Choice: extended Reinhard, per channel** — `c·(1 + c/W²)/(1 + c)` with `W` the brightest finite
channel (never under 1), then the sRGB transfer function. No exposure parameter, monotonic, never
clips, and the identity when `W` = 1, so an EXR holding 0–1 data (a mask, a texture) previews as
itself. ACES (Narkowicz) needs an exposure chosen for it and bends in-range data too. Per channel
rather than on luminance: it never leaves the gamut, at the cost of highlights going toward white,
which reads as overexposure. NaN and negatives read 0, infinity the white point; alpha is clamped.

**Tests.** `raster::tests::an_hdr_previews_tone_mapped` (a 4×2 HDR written in the test: black 0,
brightest 255, order kept, 1.0 not clipped when 16.0 is the white; from disk, bytes and the bounded
path; the side and allocation bounds still refuse) and
`raster::tests::an_exr_previews_tone_mapped_and_in_range_values_are_kept` (a 4×4 RGBA EXR:
linear 0.5 → 188, alpha 0.5 → 128, NaN/∞/−1 → 0/255/0; bounds hold).

**New crates** (all through `image`'s `exr` feature; `cargo about` 0.9.3 with
`scripts/notices/about.toml --fail` passes, 454 crates): `exr` 1.74.3 and `lebe` 0.5.3
(BSD-3-Clause), `bit_field` 0.10.4, `multiversion` / `multiversion-macros` 0.8.1,
`target-features` 0.1.6 (MIT OR Apache-2.0), `zune-inflate` 0.2.54 (MIT OR Apache-2.0 OR Zlib).
`half`, `miniz_oxide`, `smallvec` were already in the tree. `image`'s `hdr` support is in `image`
itself (MIT OR Apache-2.0).

## Not done

- The clean-VM run (M10's evidence) — the owner's, R7.
- An exposure control in Quick Look (INGESTION §5) — the preview is one tone-mapped picture.
- The older P1 viewer card's "Remaining: HDR/EXR tone-map" line was left as it is: R4 touches only
  its own card.
