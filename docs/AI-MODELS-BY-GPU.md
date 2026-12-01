# Local AI Models by GPU Tier — Setup Guide

> Last reviewed: 2026-12-01 against Lodestash 1.0 (KANBAN R17,
> [plan](superpowers/plans/2026-12-01-r17-model-docs.md)). The box and
> [What the app itself downloads](#what-the-app-itself-downloads--pinned) describe 1.0 and were
> checked against the code. Everything under [GPU tiers](#gpu-tiers--the-design-not-in-10) is the
> design for a later release ([ADR-0039](decisions/ADR-0039-release-1-0-scope.md) §7; the release
> review's L4).

> **In 1.0 — there are no GPU tiers yet**
>
> - **Everything runs on the CPU.** 1.0 configures no GPU execution provider, so a graphics card,
>   however large, is not used for AI. The top bar's pill reads `local · CPU`.
> - **One model set, for every machine:** **SigLIP 2 base** (pictures, textures, sprites,
>   materials and 3D models; search and picture tags), **CLAP** (sounds; search and tags) and the
>   **ONNX Runtime 1.22.1** they run on. Nothing is detected and nothing is chosen.
> - **Install them in Settings → IDENTIFY PROFILE**, a **Download** per row: about 412 MB, 163 MB
>   and 121 MB (the runtime package holds every platform; 12 MB of it is kept). The models come
>   from Hugging Face and the runtime from Microsoft's NuGet package, each pinned to exact bytes
>   and checked before it is installed ([below](#what-the-app-itself-downloads--pinned)). A
>   download is a job in the jobs dock; **Stop** cancels it.
> - **After a download** the runtime and models are used at once — no restart — and the library is
>   queued again for the new model in the background ([USER-GUIDE → Local AI](USER-GUIDE.md#local-ai)).
>   If a runtime download ever ends saying *restart Lodestash to use it*, do that.
> - **How long a first appraisal takes**, and what cloud tagging sends: see the box in
>   [MODEL-GUIDE](MODEL-GUIDE.md).
> - **Where:** `%APPDATA%\Lodestash\models\siglip\` and `…\models\clap\`, and the runtime in
>   `%APPDATA%\Lodestash\runtime\`. **Remove models…** deletes the two model folders and keeps the
>   runtime.
> - **Windows x64 only.** Elsewhere the runtime download refuses; install ONNX Runtime 1.22.x by
>   hand ([Other platforms](#other-platforms--refused-install-by-hand)).
>
> The `huggingface-cli` and `ollama` commands further down are for the tiers to come: 1.0 does not
> read any of the files they fetch.

---

## What the app itself downloads — pinned

*(v2 P8, review B14; `crates/lodestash-engine/src/models.rs`.)* The in-app download fetches six
model files, each from an **immutable** address — a repository *revision*, never `main` — and each
checked against a pinned length and SHA-256 while it streams. A file that is not the pinned bytes
is deleted and never installed. A file already in the models folder counts, for the download, as
installed only if it is the pinned one; one that is not is reported and left alone — **Remove
models** is how it goes. (Settings' row reads *installed* whenever a model's three files are there,
and the app loads what it finds.) A server that stops sending ends the download after 60 seconds,
as an error.

| Installed as | Source (repository @ revision, path) | Bytes | SHA-256 |
|---|---|---|---|
| `siglip/vision.onnx` | `onnx-community/siglip2-base-patch16-256-ONNX` @ `d1114256522a37ffa257a0a58017348ab0058db2`, `onnx/vision_model_uint8.onnx` | 94,737,653 | `f2eb8ccfa3dc0b3761d9ea9a39554fe0f2be71b247ad7f68a80720ec88895650` |
| `siglip/text.onnx` | same, `onnx/text_model_uint8.onnx` | 283,438,275 | `8c6d2827118d6d0e50db7392588d73133c7d2147997da522a1b2d144df535aed` |
| `siglip/tokenizer.json` | same, `tokenizer.json` | 34,363,039 | `cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322` |
| `clap/audio.onnx` | `Xenova/clap-htsat-unfused` @ `c28f2883575e590e04d3146ff0713c2448d691ba`, `onnx/audio_model_quantized.onnx` | 34,301,667 | `3fcff2c8824e7bcb83a983f2a49edab3b60cbcf4872ac70efee517355173bd1f` |
| `clap/text.onnx` | same, `onnx/text_model_quantized.onnx` | 126,603,263 | `1a3df8b197e249816e08415fd040434c44762b2eea7eb7bf8a48a0f0bf3c14e5` |
| `clap/tokenizer.json` | same, `tokenizer.json` | 2,108,774 | `dc239041d98de27ffc3975473a1a23e3db4c937b23c138c38bbc66588bd247e5` |

SigLIP's three files are 412,538,967 bytes and CLAP's 163,013,704 — the *about 412 MB* and *about
163 MB* Settings shows (`ops/system.rs`, `models_status`). Both models are Apache-2.0
(`google/siglip2-base-patch16-256`, `laion/clap-htsat-unfused`); the release's third-party notices
list them (`scripts/notices/downloads.txt`).

**Where the digests came from** (2026-11-20): the two revisions were the heads of `main` that day.
Five digests are the repositories' own Git-LFS object ids — an LFS oid *is* the file's SHA-256 —
read from `https://huggingface.co/api/models/<repo>/tree/<revision>` (and its `/onnx` folder), and
matching the `X-Linked-ETag` the file's own URL answers. `clap/tokenizer.json` is a plain Git file
with no LFS id, so its digest was computed from the file as served at that revision. To move to a
newer revision, read the same API for the new commit and change all three of a file's values
together; `models::tests::every_shipped_pin_names_an_immutable_address_and_a_digest` holds the
table's shape. A new revision is a model change: the library is re-queued for it by itself
([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md)).

### ONNX Runtime — from NuGet, pinned twice

It is the one file here that is loaded into the process as code, so it is pinned twice: the package
by the digest its registry states, and each DLL taken out of it by its own. The source is
Microsoft's **`Microsoft.ML.OnnxRuntime` 1.22.1** package on NuGet (owner decision 2026-11-23; the
GitHub release archive the app used to fetch answered `404` on 2026-11-20). `ort 2.0.0-rc.10`
binds ONNX Runtime **1.22.x** (`ort_sys::ORT_API_VERSION` = 22); 1.22.1 is the newest 1.22 the
registry lists. A NuGet version's bytes can never be replaced once published, so the
flat-container address is immutable. The package carries every platform — **121 MB downloaded for
the 12 MB that is installed**, the accepted cost. The app asks the runtime for no execution provider
but its default, so inference runs on the CPU. The download is a `download_model` job
(`ort`) with the same progress bar, cancel and 60-second read timeout as the models; the package
lands as a `.part` in the runtime folder, is checked, gives up its two DLLs as `.part`s, and is
deleted; the DLLs get their names only when both have passed.

| Installed as | Source | Bytes | Digest |
|---|---|---|---|
| (not kept) the package | `https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.22.1/microsoft.ml.onnxruntime.1.22.1.nupkg` | 121,496,950 | SHA-512 `79ac46790976666ac2cc05ee2297555400f7b8b6185fb7dbb2776b0d86fb0a08928531dda92a39e9efda2081568937c1fe6f5495bc45bba9529e0b470c92980e` |
| `runtime/onnxruntime.dll` | package member `runtimes/win-x64/native/onnxruntime.dll` | 12,416,032 | SHA-256 `7788f3f38e9a339003f7d7e1bf47f928287cf409bb5273273149e1282fbf503f` |
| `runtime/onnxruntime_providers_shared.dll` | package member `runtimes/win-x64/native/onnxruntime_providers_shared.dll` | 22,048 | SHA-256 `7a71dbee513692aeb0bd2346a50ae0edd28c8b34defc17254605a29e81c60569` |

**Where the digests came from** (2026-11-23). The package's: the registry's own catalog entry for
the version — reached from `https://api.nuget.org/v3/registration5-gz-semver2/microsoft.ml.onnxruntime/1.22.1.json`
(`catalogEntry`), which is
`https://api.nuget.org/v3/catalog0/data/2025.07.01.16.38.17/microsoft.ml.onnxruntime.1.22.1.json`
— states `packageHashAlgorithm: SHA512`, `packageSize: 121496950` and `packageHash:
eaxGeQl2ZmrCzAXuIpdVVAD3uLYYX7fbsndrDYb7CgiShTHdqSo56e/aIIFWiTfB/m9UlbxFu6lSngtHDJKYDg==` (base64;
the hex above is the same 64 bytes, and `models.rs` keeps the base64 verbatim so a test holds the
two together). The package was then downloaded once, into a scratch folder outside the repository,
and its SHA-512 and size matched those. The two DLL digests were computed from that package's
members; the catalog entry lists the same paths and lengths. Both DLLs carry a valid Microsoft
Authenticode signature, and the runtime's file version is `1.22.20250627.2.89746dc`. To move to
another 1.22.x, read the same two registry documents for it and change the address, size and
SHA-512 together, then the DLLs'; `models::tests::every_shipped_pin_names_an_immutable_address_and_a_digest`
holds the shape.

**What is checked, and when.** A DLL already in `<data>/Lodestash/runtime/` counts as installed only
if it is the pinned one — then nothing is downloaded; one that is not (a runtime put there by
hand) is reported and **left alone**: remove it to download the pinned one, or keep using it. A
runtime on disk is used as found when it loads (checked when it is installed, not each launch).
DLLs are matched by their whole path in the package, since it holds an `onnxruntime.dll` for
win-arm64 and win-x86 too. Only the person's own profile installs it; a process on a `LODESTASH_*`
override never writes into the person's runtime folder.

**Taken into use without a restart** (R4, [plan](superpowers/plans/2026-12-01-r4-runtime-hdr.md)).
`ort` reads its runtime's path once per process, the first time anything asks it, and keeps the
library it opens. With no `ORT_DYLIB_PATH` it falls back to the bare `onnxruntime.dll` on the OS
search path — which on Windows 11 finds Windows' own `System32\onnxruntime.dll` (1.17), refused as
too old and kept. So nothing asks `ort` for a runtime until one is **chosen**
(`lodestash_ai::runtime::ready`): `ORT_DYLIB_PATH` (pointed at an installed runtime at start-up),
a runtime beside the executable, or one bound after an install. When the download job has
installed and verified the DLLs it binds them (`models::use_runtime_in`), and the search's and the
idle lane's embedders try again at once (`models::installs`): AI search and auto-identify start in
the running app. A runtime only on the OS search path is not used. Were a different runtime
already bound in the process, the job would end in an error that says to restart, never in
silence.

### Other platforms — refused, install by hand

The same package holds Linux (x64, arm64), macOS (x64, arm64) and Windows arm64/x86 runtimes (e.g.
`runtimes/linux-x64/native/libonnxruntime.so`, `runtimes/osx-arm64/native/libonnxruntime.dylib`),
so pinning them later is a row each. They are not pinned now: the app is built and tested for
win-x64 only (ADR-0039), and its runtime path (`onnxruntime.dll`, `ORT_DYLIB_PATH`) is Windows'.
Elsewhere `download_model` for `ort` refuses and says so: install an **ONNX Runtime 1.22.x** shared
library by hand and point `ORT_DYLIB_PATH` at it.

---

## GPU tiers — the design, not in 1.0

> Everything from here down is the plan for a later release: GPU execution providers
> (DirectML / CUDA), a per-VRAM model set, and a **"Download recommended models for my GPU"**
> button that detects VRAM and picks the tier (release review L4; UI-SPEC §11.2 draws the tier
> cards and says they are not built). None of it exists in 1.0. The figures are planning numbers,
> not measurements of this app.

What the tiers would buy:

- **Semantic search ("Search with AI") needs only embeddings, which run fine even on CPU** — as 1.0
  shows. A weak GPU would not stop anyone.
- **More VRAM mostly buys better *free-form caption* tagging** (the optional vision-LLM step). The
  discrete taggers and embedders are light.
- The app would **detect VRAM and pick a profile**; any choice could be overridden.

### What the AI does (the four jobs)

| Job | Powers | Weight | In 1.0 |
|---|---|---|---|
| **Embeddings** (image / 3D-via-render / audio) | **Search with AI** (semantic) | Light | Yes: SigLIP 2 base, CLAP, on CPU |
| **Discrete taggers** (image WD, audio YAMNet/PANNs) | **Search by Tags** (auto tags) | Medium | No — 1.0 tags by SigLIP / CLAP zero-shot instead |
| **Vision-LLM captions** (optional) | Rich free-form descriptions | **Heavy — scales with VRAM** | No control in Settings (below) |
| **Speech (Whisper)** | Tagging spoken audio / voice clips | Light–Medium | No |

3D models reuse the **image** models on rendered views (four in 1.0), so 3D's VRAM need = the image
tier (plus render time). Embeddings are always kept **local** even if tagging goes to the cloud, so
search stays offline and consistent.

### Pick your tier

VRAM figures are **approximate**; vision-LLMs (VLMs) are quantized GGUF run through **Ollama**
(default `q4_K_M`). "Embed" = image/3D embedding model; "Tagger" = discrete image tagger; every tier
also runs the small audio stack (CLAP + YAMNet/PANNs), well under 1 GB.

| Tier (GPU example) | Embed (image/3D) | Image tagger | Optional VLM caption | Speech | Experience |
|---|---|---|---|---|---|
| **CPU only** (no/iGPU) | SigLIP 2 **Base** *(1.0's)* | WD **SwinV2** v3 | — (skip, or moondream2 slowly) | Whisper base/small | Works; run big batches overnight |
| **4 GB** (GTX 1650, 1050 Ti) | SigLIP 2 Base/**Large** | WD **ViT-Large** v3 | **moondream2** (~2–3 GB) | Whisper small | Smooth tags+search; light captions |
| **6 GB** (GTX 1660, RTX 2060) | SigLIP 2 **Large** / So400m | WD **EVA02-Large** v3 | moondream2 / LLaVA-7B (q4, tight) | Whisper medium | Good all-rounder |
| **8 GB** ⭐ (RTX 3060 Ti, 4060, 3070) | SigLIP 2 **So400m** | WD EVA02-Large v3 | **Qwen2.5-VL-7B** or LLaVA-7B (q4/q5) | Whisper large-v3 | **Recommended local sweet spot** |
| **12 GB** (RTX 3060-12G, 4070, 3080) | SigLIP 2 So400m (g optional) | WD EVA02-Large, big batches | Qwen2.5-VL-7B (q5/q8) or **Llama-3.2-Vision-11B** (q4) | large-v3 | Comfortable, fast batches |
| **16 GB** (RTX 4060 Ti-16G, 4080) | SigLIP 2 **g** (1B, top quality) | WD EVA02-Large | Llama-3.2-Vision-11B (q5/q8) | large-v3 | High quality + throughput |
| **24 GB+** (RTX 3090, 4090) | SigLIP 2 g (fp16) | WD EVA02-Large (fp16) | **Qwen2.5-VL-32B** (q4, ~20 GB) | large-v3 | Best local quality; can add OpenShape (native-3D) |

⭐ **8 GB is the intended target** for a fully-local experience once tiers exist.

A change of embedding model is a model change: the library is re-queued for it by itself, and AI
search ranks an asset by the new model once its vector lands
([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md)).

### Recommended defaults (once tiers exist)

- **Fully local, 8 GB:** **SigLIP 2 So400m** (embeddings) + **WD-EVA02-Large v3** (tags) +
  **Qwen2.5-VL-7B** (optional captions).
- **No discrete GPU:** **SigLIP 2 Base** + **WD-SwinV2** on CPU (1.0 already runs the Base model),
  and either skip captions or use the cloud for the occasional rich pass.
- **Best tag quality without buying hardware:** keep embeddings local and send the *tagging* step
  to the cloud (below) — available in 1.0.

### The models (reference)

**Embeddings (image / 3D-via-render) — joint text+image space, enables "search by description":**
| Model | Params | ~VRAM (fp16) | Runtime | License |
|---|---|---|---|---|
| SigLIP 2 **Base** *(1.0, uint8 ONNX)* | 86M | ~0.5 GB | ONNX | Apache-2.0 |
| SigLIP 2 **Large** | 303M | ~1.2 GB | ONNX / candle | Apache-2.0 |
| SigLIP 2 **So400m** | 400M | ~1.6 GB | ONNX / candle | Apache-2.0 |
| SigLIP 2 **g** | 1B | ~4 GB | ONNX / candle | Apache-2.0 |

**Image discrete taggers (scored tags, good for game/art assets):**
| Model | ~VRAM | Runtime |
|---|---|---|
| WD **SwinV2** v3 | ~0.5 GB | ONNX |
| WD **ViT-Large** v3 | ~1.5 GB | ONNX |
| WD **EVA02-Large** v3 | ~2.5 GB | ONNX |

**Audio (all light — fit together in <1 GB):** LAION-**CLAP** (Apache-2.0; embeddings + zero-shot
description, joint text↔audio — **1.0's**, quantized ONNX), **YAMNet**/**PANNs** (event tags:
explosion/footstep/wind…), **Whisper** for speech.

**Optional vision-LLM captions (via Ollama, quantized):**
| Model | ~VRAM (q4) | Notes |
|---|---|---|
| **moondream2** (1.9B) | ~2–3 GB | Tiny, low-VRAM captions |
| **LLaVA-7B** / **Qwen2.5-VL-7B** | ~5–6 GB | Strong general captions; Qwen good for text/icons in images |
| **Llama-3.2-Vision-11B** | ~7–8 GB | Best general 11B vision |
| **Qwen2.5-VL-32B** | ~20 GB | Top local free-form quality |

The engine already has an Ollama tagger (a vision model captions the preview, a text model writes
the tags; AI-PIPELINE §2), but 1.0's Settings has no control for it: it is off unless the
`tagger_model` / `tagger_vision_model` settings are written through `update_settings` or
`config.json` by hand. It is not part of what 1.0 offers a user.

**Native-3D similarity (optional, 24 GB+):** **OpenShape** gives CLIP-aligned 3D embeddings for
shape-similarity that survives texture/render differences (served via the Python sidecar).

### Cloud / API (no GPU needed)

Tagging can go to a cloud vision model instead — **in 1.0**, through the OpenAI-compatible request
format (no OpenAI account needed): Gemini's free tier is the default address, with presets for a
server on your own PC, Groq and OpenRouter. How to set it up, what it costs, and exactly what one
request sends: [MODEL-GUIDE](MODEL-GUIDE.md#setting-up-cloud-tagging-10-no-openai-account-required).

- **Privacy (1.0):** opt-in twice — **Cloud tagging** on, and **Allow image bytes to leave this
  machine** for a remote endpoint ([ADR-0020](decisions/ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md)).
  **Embeddings always run locally**, so search stays offline.
- **Audio (1.0):** nothing about a sound goes to the endpoint — no audio, no picture made from it,
  no text about it. Sounds are tagged by CLAP alone.
- **Cost (1.0):** a per-run cap (**MOST ASSETS PER RUN**, 500 by default), a question before an
  Identify-screen run on an endpoint that may bill, and a background appraisal that never calls the
  endpoint (AI-PIPELINE §5.1).
- **Later:** Claude's native Messages API as a second request shape, the Batches API (~50% off)
  and prompt caching of the shared instruction prefix. *Verify current model IDs and pricing
  against the provider's reference before running large jobs.*

### Setup for the tiers (manual, not read by 1.0)

These commands fetch the tier models for experiments and for building the tiers. 1.0 reads only the
six pinned files above, under their installed names; nothing below changes what it loads.

**Prerequisites**
```bash
pip install -U "huggingface_hub[cli]"      # the `huggingface-cli download` tool
# Ollama (only for vision-LLM captions): install from https://ollama.com/download
# ONNX Runtime: Settings downloads Microsoft's pinned NuGet package (ADR-0030), CPU only in 1.0
```

**Embedding model — image & 3D (one per tier)**
```bash
# 4 GB / CPU (1.0 ships this model's uint8 towers, pinned above)
huggingface-cli download onnx-community/siglip2-base-patch16-256-ONNX  --local-dir models/siglip2-base
# 6 GB
huggingface-cli download onnx-community/siglip2-large-patch16-384-ONNX --local-dir models/siglip2-large
# 8 GB+  (recommended)
huggingface-cli download onnx-community/siglip2-so400m-patch16-512-ONNX --local-dir models/siglip2-so400m
# 16 GB+ "g" (1B): no prebuilt ONNX — export from source:
#   optimum-cli export onnx -m google/siglip2-giant-opt-patch16-384 models/siglip2-giant
```

**Image tagger — discrete tags (one of)**
```bash
# light (4 GB / CPU)
huggingface-cli download SmilingWolf/wd-swinv2-tagger-v3    --local-dir models/wd-swinv2
# balanced
huggingface-cli download SmilingWolf/wd-vit-large-tagger-v3 --local-dir models/wd-vit-large
# best quality (8 GB+)
huggingface-cli download SmilingWolf/wd-eva02-large-tagger-v3 --local-dir models/wd-eva02-large
# (each repo ships model.onnx + selected_tags.csv label list)
```

**Audio**
```bash
# CLAP — audio embeddings + zero-shot description (1.0 ships its quantized towers, pinned above)
huggingface-cli download Xenova/clap-htsat-unfused --local-dir models/clap
#   or export the original yourself: optimum-cli export onnx -m laion/clap-htsat-unfused models/clap
# YAMNet / PANNs (sound-event tags): not built; an ONNX conversion would be pinned like the above.

# Whisper (only for speech/voice clips) — ggml weights for whisper.cpp:
huggingface-cli download ggerganov/whisper.cpp ggml-base.bin     --local-dir models/whisper   # small/fast
huggingface-cli download ggerganov/whisper.cpp ggml-large-v3.bin --local-dir models/whisper   # 8 GB+
```

**Optional vision-LLM captions (Ollama)**
```bash
ollama pull moondream         # 4 GB tier   (1.9B, ~2 GB)
ollama pull llava:7b          # 6 GB tier
ollama pull qwen2.5vl:7b      # 8 GB tier   (recommended)
ollama pull llama3.2-vision   # 12–16 GB    (11B, ~8 GB)
ollama pull qwen2.5vl:32b     # 24 GB+      (~20 GB, best local free-form)
```

#### Copy-paste bundles

**Minimal / CPU-only**
```bash
huggingface-cli download onnx-community/siglip2-base-patch16-256-ONNX --local-dir models/siglip2-base
huggingface-cli download SmilingWolf/wd-swinv2-tagger-v3 --local-dir models/wd-swinv2
huggingface-cli download Xenova/clap-htsat-unfused --local-dir models/clap
```

**8 GB recommended**
```bash
huggingface-cli download onnx-community/siglip2-so400m-patch16-512-ONNX --local-dir models/siglip2-so400m
huggingface-cli download SmilingWolf/wd-eva02-large-tagger-v3 --local-dir models/wd-eva02-large
huggingface-cli download Xenova/clap-htsat-unfused --local-dir models/clap
huggingface-cli download ggerganov/whisper.cpp ggml-large-v3.bin --local-dir models/whisper
ollama pull qwen2.5vl:7b
```

### Notes & tips (for the tiers)

- **Quantization:** Ollama defaults to `q4_K_M`. Higher quant (`q5`/`q8`) = better quality, more
  VRAM.
- **Batching:** larger VRAM → larger batches → faster whole-library processing. Decode/resize on CPU
  worker threads keeps the GPU fed.
- **Throughput ballpark (single consumer GPU, planning figure):** 10k images → minutes for
  embeddings, up to ~1 h with the heavy tagger + VLM captions. Audio is fast; 3D is gated by render
  time (cached). 1.0's CPU figures are in IDENTIFICATION-AND-SEARCH §9.
- **Execution providers:** the tiers would choose CUDA for NVIDIA and DirectML for AMD/Intel on
  Windows, with CPU as the fallback. 1.0 configures none and runs on the CPU.
- **One-time cost (true in 1.0):** an asset's vector and tags are kept until its bytes change or
  the model does; a model change re-queues the library once
  ([ADR-0045](decisions/ADR-0045-a-model-change-requeues-the-library.md)).
