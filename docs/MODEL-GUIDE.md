# Model Guide — which AI model should I pick?

> Last reviewed: 2026-12-01 against Lodestash 1.0 (KANBAN R17,
> [plan](superpowers/plans/2026-12-01-r17-model-docs.md)): every claim in the box below was checked
> against the code. Below the box, anything not marked **1.0** is the design for later releases.
> KANBAN R18 ([plan](superpowers/plans/2026-12-01-r18-ai-bugs.md)) changed what a failed cloud
> request leaves and what **Test** is said to send; step 7–8 of the cloud set-up follow it.

> **In 1.0 — what you get, and what to do**
>
> - **There is nothing to pick.** 1.0 has one local model set and runs it on the **CPU**:
>   **SigLIP 2** for anything you can look at, **CLAP** for sounds, and the **ONNX Runtime** they
>   both run on. Download them once in **Settings → IDENTIFY PROFILE**, under *LOCAL MODELS*: click
>   **Download** on each row (about 412 MB, 163 MB and 121 MB; 12 MB of the runtime's download is
>   kept). The [user guide](USER-GUIDE.md#local-ai) walks through it.
> - **What each model does.** SigLIP finds pictures, textures, sprites, materials and 3D models by
>   meaning (a 3D model through four rendered views) and tags pictures, textures and sprites against
>   a fixed list of game-asset words plus your own **✦ teaching** traits. CLAP finds sounds and tags
>   them against a fixed list of sound words. Everything but sounds also gets tags from words in its
>   file name (unless cloud tagging tags it). 3D models and materials get no picture tags from SigLIP (a rendered view misleads
>   it), so their tags come from their names, or from cloud tagging if you turn it on.
> - **After a download** the model is used at once, with no restart, and Lodestash queues every
>   asset that model has to look at (with *Auto-identify new files* on; with it off, at your next ✦).
>   The row reads *re-indexing N assets for this model* until it is done. AI search keeps working
>   meanwhile.
> - **How long the first appraisal takes.** It runs in the background, gently while you use the
>   app and much faster when you leave it alone for half a minute. The work around the models was
>   measured at about 16 minutes for 100,000 assets left alone; the models' own CPU time comes on
>   top and has not been measured on a release build. The estimate is roughly 1–3 hours for
>   100,000 pictures and sounds on a fast desktop CPU, more with many 3D models (four views each),
>   and most of a day if you keep using the app the whole time
>   ([IDENTIFICATION-AND-SEARCH §9](IDENTIFICATION-AND-SEARCH.md#9-scale-budgets--the-100k-rehearsal)).
> - **Cloud tagging is optional and off.** **Settings → CLOUD TAGGING** sends pictures (and
>   pictures rendered from 3D models, materials and sprites) to an OpenAI-compatible vision endpoint
>   for tags. No OpenAI account is needed: the presets are a server on your own PC, Gemini's free
>   tier, Groq's free tier and OpenRouter. Sounds never go. What one request carries is listed under
>   [What cloud tagging sends](#what-cloud-tagging-sends-10). With cloud tagging on, the background
>   appraisal stops tagging everything but sounds, so nothing is billed while you are not looking:
>   those tags come when you click **✦ Identify all**, a library's **✦ Appraise**, or **Identify**
>   on an asset.
> - **Not in 1.0:** a GPU, a choice of models or sizes, a "download for my GPU" button, the WD
>   image taggers, PANNs or YAMNet sound tags, Whisper, and Ollama in Settings. They are the design
>   in the rest of this page and in [AI-MODELS-BY-GPU](AI-MODELS-BY-GPU.md).
> - **Where the files are:** the models in `%APPDATA%\Lodestash\models` (`siglip\`, `clap\`), the
>   runtime in `%APPDATA%\Lodestash\runtime`. **Remove models…** deletes the two model folders and
>   keeps the runtime.

---

## The design beyond 1.0

The rest of this page answers one question: **"I want good tags on my assets — what do I turn
on?"** Rows and sections marked **1.0** are what the app does; the rest is the design for later
releases. It is organised by the kind of asset (image, 3D, audio) and by whether you run
**locally (free, private)** or through a **cloud/API model (may cost money, often better, needs no
GPU)**. Model names and prices change: **verify current model IDs and free-tier limits** on the
provider's own page before relying on them.

There is also a per-VRAM design in [`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md), for when GPU tiers
exist.

---

## 🖼️ Images & textures

The most common asset, and the easiest to tag well.

| Goal | Local pick | Cloud pick |
|---|---|---|
| **1.0** | **SigLIP 2 base** zero-shot against a fixed vocabulary plus your teaching traits, and file-name words — nothing to choose | Any vision model at an OpenAI-compatible endpoint (**Settings → CLOUD TAGGING**) |
| **Most tags, no LLM** *(later)* | **WD-EVA02-Large (v3)** — a small ONNX tagger that emits hundreds of labels with scores; strong on stylized/anime art | — |
| **Free-form descriptions** *(later)* | An Ollama vision model (`moondream`, `qwen2.5vl`) captions the preview and a text model turns the caption into traits | A flash/mini-class vision model, e.g. on Gemini's free tier |

**Textures** tag the same way — the albedo/base-colour map is what gets described; normal/roughness
maps are detected by filename and merged, not tagged separately.

---

## 🧊 3D models

3D reuses the **image** models: Lodestash renders four views of the mesh, and merges file-derived
facts (poly count, material slots) it already knows.

| Goal | Pick |
|---|---|
| **1.0** | Search by meaning works (SigLIP on the four views). Tags come from the file name and the measurements; **cloud tagging** sends a rendered view and is the one way to get picture-based tags for a model in 1.0 |
| **Sharper results** *(later)* | A local vision model captioning the rendered views (`qwen2.5vl`), or a mid cloud model |

> You do **not** pick a separate "3D model". The only extra cost of 3D is rendering the views, which
> Lodestash caches.

---

## 🔊 Audio

Audio is **always local** — no audio, and nothing derived from it, is ever sent to a cloud endpoint.

| Piece | What it does | Status |
|---|---|---|
| **CLAP zero-shot** | Matches a clip against a sound vocabulary (explosion, footsteps, music, ambient, voice…) in a joint audio↔text space | **1.0** — comes with the CLAP download; nothing else to install |
| **PANNs / YAMNet** | Discrete sound-event tags (hundreds of AudioSet classes); PANNs (CNN14) the quality pick, YAMNet the tiny one; both ONNX, CPU | Later (specced, not built) |
| **Whisper** | Transcribes **spoken** audio → searchable text + a `voice` tag | Later (only for voice/dialogue clips) |

**In 1.0:** nothing extra. With CLAP downloaded, appraisal tags sounds by itself. The CLAP word list
is fixed; your teaching traits do not reach it.

---

## Local vs. cloud — how to choose

| You care most about… | Choose |
|---|---|
| **Privacy / zero cost / offline** | **Local** (1.0's models). Nothing leaves your PC. |
| **Tags for 3D models, better picture tags** | **Cloud**, starting with the **Gemini (free)** preset — often no bill for a hobby library. |
| **A big one-time run** | Cloud with a cheap flash/mini model, run one library at a time with **✦ Appraise**, and a per-run cap. |
| **Running your own server** | The **Local server** preset: your own LM Studio / vLLM / llama.cpp at `http://localhost:1234/v1` — free, private, and needs no permission for image bytes. |

**Cost control (cloud, 1.0):**
- **MOST ASSETS PER RUN** caps how many assets one run sends (500 by default; 0 is no cap). The rest
  stay queued for the next run.
- When the endpoint may bill (anything but the free presets or a server on your PC), a run started
  from the **Identify** screen asks first: *This run would send N assets to … for tagging, which may
  be billed.* **Identify** on assets you picked does not ask; it sends at most those assets.
- The background appraisal never calls the endpoint.
- **Check the provider's current pricing** before a large run.

---

## Setting up cloud tagging (1.0; no OpenAI account required)

"OpenAI-compatible" is only the *request format*. Every preset below speaks it, and none of them is
OpenAI unless you type OpenAI's address yourself.

1. **Settings → CLOUD TAGGING** → switch on **Cloud tagging**.
2. For an endpoint that is not on your PC, also switch on **Allow image bytes to leave this
   machine**. Without it nothing is sent there, and the run stops before it makes a single request.
3. **ENDPOINT** — click a preset to fill it, or type any OpenAI-compatible base URL:
   **Local server** · **Gemini (free)** (the default address) · **Groq (free)** · **OpenRouter**.
4. **MODEL** — a **vision-capable** model id at that endpoint. The field's hint says what kind;
   check the current name on the provider's site.
5. **API KEY** — paste it. It is kept in Windows Credential Manager, never in `config.json`, and
   never logged. Once saved, the field reads *stored — type to replace*; **Forget the key** deletes
   it. A local server usually accepts any non-empty key.
6. **MOST ASSETS PER RUN** — the cap above. Then **Save endpoint**.
7. **Test** sends one request with a generated 256 px sample picture (a red disc, never one of
   your assets) and the tagging instructions, and shows the model's reply or the exact error, so a
   wrong address, a model that cannot see pictures or a dead key shows up before a real run. The
   sample picture goes even with *Allow image bytes* off, because it is not yours.
8. Run it from the **Identify** screen (**✦ Identify all**, or **✦ Appraise** on one library), or
   pick assets and choose **Identify**. Each run is a job in the jobs dock, where **Stop** ends it
   at the next asset. **If the endpoint fails**, nothing is tagged in its place (never from the
   file name) and the asset stays waiting:
   - a hard error — a wrong key, a spent quota, a model that refuses pictures — **ends the run** at
     the asset it happened on, after one request. That asset shows *stage failed* with the
     endpoint's words (Identify screen, or the asset's APPRAISAL PROBLEMS); fix the setting, run
     again for the rest, and **Retry failed** (or **Re-identify** the asset) to send it again;
   - a throttle (*too many requests*) is waited out and retried four times; if it still will not
     answer, the run ends there and the next run starts with that asset.

### What cloud tagging sends (1.0)

For each asset, one `POST <endpoint>/chat/completions` request ([ADR-0020](decisions/ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md);
`crates/lodestash-ai/src/openai.rs`) carrying:

- **one picture**, a PNG at most 384 px: the image itself, or a view Lodestash rendered of a 3D
  model, material or sprite;
- **the file's name** (without its folder) and its kind ("texture", "3D model"…) — an asset still
  inside a `.unitypackage` is sent without a name;
- **your ✦ teaching traits** (their names and usage notes), so the model prefers your words;
- the model id you chose, and your key in the request's `Authorization` header.

Never sent: sounds or anything made from them, the asset's folder path, your other tags, your
catalog, or anything to an endpoint other than the one you saved (redirects are refused). The
**Test** sends the generated sample picture with the instructions, and nothing of yours but the key. Agents and the MCP server have their own, separate
permissions ([USER-GUIDE → Agents](USER-GUIDE.md#what-agents-may-do)).

---

## Teaching the identifier your words

Whatever model runs, the **Traits** screen lets you mark traits **✦ teaching**. In 1.0 those join
SigLIP's picture vocabulary and the cloud request, scoped to the kinds of asset each trait applies
to — so future appraisals tag with *your* vocabulary, not just the model's. Sounds' CLAP list is
fixed. See [`AI-PIPELINE.md`](AI-PIPELINE.md) §6.

---

## See also

- [`USER-GUIDE.md`](USER-GUIDE.md#local-ai) — downloading the models, and the rest of the app.
- [`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md) — the pinned downloads, and the per-VRAM tiers (later).
- [`AI-PIPELINE.md`](AI-PIPELINE.md) — how tagging and embedding work, per modality (the spec).
- [`SELF-HOSTED-PROVIDER.md`](SELF-HOSTED-PROVIDER.md) — a possible *hosted* Lodestash model service
  (a separate, future spec; the cloud card already works with any OpenAI-compatible host).
