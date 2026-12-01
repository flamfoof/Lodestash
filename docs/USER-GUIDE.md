# Lodestash — User Guide

> For **Lodestash 1.0.0** on Windows. Rewritten 2026-12-01 to match the app on `main`
> ([release-readiness review](reviews/2026-11-30-release-readiness.md) M11). What changed between
> versions is in [`CHANGELOG.md`](../CHANGELOG.md).

Lodestash keeps a catalog of the game assets you own — 3D models, materials, textures, images,
sprites, fonts and sounds, in folders and inside Unity `.unitypackage` files — so you can find the
one you need, look at it, and copy just that asset into a Unity project. It runs on your PC. Your
files are read where they are: Lodestash never moves or changes them.

**Contents:** [Install](#install) · [Uninstall](#uninstall) · [First run](#first-run) ·
[Finding things](#finding-things) · [Local AI](#local-ai) · [Unity](#unity) ·
[Packs](#packs-unitypackage-files) · [Remove and Delete](#remove-and-delete) ·
[Agents (MCP)](#agents-mcp) · [Your data](#your-data) · [Troubleshooting](#troubleshooting)

---

## Install

Lodestash 1.0 runs on **64-bit Windows**. It is published on the project's
[GitHub Releases page](https://github.com/flamfoof/Lodestash/releases).

1. Download `Lodestash_1.0.0_x64-setup.exe` from the release.
2. Run it. It installs for your Windows user only, so it does not ask for an administrator.
3. It shows the MIT licence first. Accept it and finish the installer. If your PC lacks Microsoft
   WebView2 (rare on Windows 11), the installer downloads it.
4. Start **Lodestash** from the Start menu.

The app and its MCP server (`lodestash-mcp.exe`, see [Agents](#agents-mcp)) are installed side by
side in `%LOCALAPPDATA%\Lodestash`, with `LICENSE.txt` and `THIRD-PARTY-NOTICES.txt`.

### The SmartScreen warning

Version 1.0 is **not code-signed** yet. Windows does not know who published an unsigned
installer, so the first time you run it, Microsoft Defender SmartScreen shows a blue window titled
**"Windows protected your PC"**. It says SmartScreen "prevented an unrecognized app from starting",
and it offers only **Don't run**.

To install anyway:

1. Click **More info** under the message. The window then names the file and says
   *Publisher: Unknown publisher*.
2. Click **Run anyway**.

Your browser may also warn while downloading that the file is not commonly downloaded. In
Microsoft Edge, open the download's **⋯** menu, choose **Keep**, then **Keep anyway**.

Only do this for a file you downloaded from the project's own release page.

### Updates

Lodestash never checks for updates by itself. To see what is new, open **Settings → ABOUT →
Release notes ↗**. To update, download the new installer and run it over the old one. Your
library and settings are kept.

---

## Uninstall

Open Windows **Settings → Apps → Installed apps** (on Windows 10, **Apps & features**), find
**Lodestash**, and choose **Uninstall**. Close Lodestash first. If an agent's MCP host is still
running `lodestash-mcp.exe`, the uninstaller offers to close it.

The uninstaller removes the program, its shortcuts and its entry in the apps list. Its
confirmation page has a box, **Delete the application data**, which starts **unticked**.

- **Unticked** (the default): your catalog, settings and downloaded models stay. Installing again
  picks them up where you left off.
- **Ticked**: everything below is removed.

| Where | What it holds |
|---|---|
| `%APPDATA%\Lodestash` | `catalog.db` and its backups (your tags, favourites, collections and import history), `config.json` (your settings), `models\` (the AI models, about 575 MB), `runtime\` (the ONNX Runtime) |
| `%LOCALAPPDATA%\Lodestash` | `thumbs\` (the preview cache), `workspace\` (files extracted from packs), `logs\`, `engine.json` |
| Windows Credential Manager | `api_key.Lodestash` (a cloud tagging key, if you saved one), `mcp_http_token.Lodestash` (the MCP access token) and one `mcp_destination_token.<id>.Lodestash` for each agent destination you gave its own token |
| `%APPDATA%\dev.flamfoof.lodestash` and `%LOCALAPPDATA%\dev.flamfoof.lodestash` | the window's remembered size and its WebView2 data |

Either way, **your asset files are never touched**, and neither is anything Lodestash copied into
your Unity projects. Those files belong to you and to those projects.

---

## First run

The window opens on *Lodestash is starting*, then on your library. When the library is empty, a
setup panel opens over it: **"Point it at your hoard."**

### Add your libraries

- **The Unity Asset Store cache** is found for you when it is on this PC (normally
  `%APPDATA%\Unity\Asset Store-5.x`, where Unity keeps the packs you downloaded). It is listed first,
  marked `auto-detected`, and the line under the buttons says *Unity cache auto-detected* or
  *No Unity cache found*.
- **+ Add another folder…** adds any folder of assets: an unzipped Humble Bundle or itch.io pack, a
  folder of `.unitypackage` files, your own art. Add a parent folder to take in everything under it.
  Nothing is copied or moved: Lodestash reads the files where they are.
- **⌕ Scan N new sources** scans what you listed. Each source scans as a job of its own, and a line
  per source says how many assets it found. Scripts, DLLs and editor tools are hidden from the
  catalog automatically.
- **Open library →** closes the panel. **Skip setup — add folders later in Settings** closes it
  too. Either way it does not open again. You can add folders later with **+ Add source…** at the
  bottom of the left sidebar, or **+ Add source** in **Settings → WATCHED SOURCES**.

Two more choices sit under the buttons:

- **Appraise new assets on this machine** (on by default) lets Lodestash appraise new assets in the
  background. The two lines under it say which local models are installed and that cloud tagging
  is off.
- **+ Connect a Unity project…** is optional. It tells Lodestash where imports should land. You can
  do it later from the project chip in the top bar ([Unity](#unity)).

### What appraisal does

Every new asset starts **Unidentified**. *Appraisal* is the work that makes it searchable: a
thumbnail, its measurements (size, triangles, length), duplicate checks and, with the
[local AI models](#local-ai) installed, tags and a search embedding. An asset becomes
**Identified** once it has both tags and an embedding.

Appraisal runs in the background after a scan. You do not have to wait for it: browse, search and
stage while it works. Search gets better as it goes, and what the Library shows is appraised first:
the cards on screen, then the rest of the page. It goes gently while you use Lodestash, and much
faster once nothing has been asked of it for half a minute — leave it open and it gets through a
large library quickly; touch it again and it eases off at once. The top bar's **Identified** meter shows how far it has got, and the **Identify** screen
("Appraise the Backlog") shows the backlog by library, with **⏸ Pause** / **▶ Resume** and
**✦ Appraise** for one library. If an appraisal step fails for some assets, the screen says how
many, and **Retry failed** tries them again.

Without the local models, appraisal still makes thumbnails and measurements. Assets then stay
Unidentified, and AI search cannot see them, until the models are installed.

### Confirmed: you checked it

**Confirmed** is the last status, and only you set it: it says you looked at an asset's tags and
they are right. Appraisal never sets it, and neither does an agent, even one whose tag writes you
approved. To confirm one asset, select it and click **◆ Confirm** at the end of its status line in
the inspector. To confirm several, pick them and click **◆ Confirm** in the bar above the grid.
When every pick is Confirmed already, the button reads **◇ Unconfirm**, and the inspector shows
**Unconfirm**. Unconfirming returns an asset to the status its appraisal earned. Both are undone
by **Undo** on their message, or `Ctrl+Z`. The sidebar's **Confirmed** filter lists what you have
confirmed.

---

## Finding things

### Tags and AI search

The search box in the top bar has two modes, switched by **Tags | AI** to its left:

- **Tags** filters as you type, over names, pack names and tags. It is exact and fast: good when
  you know a word that is in the name or the tags (`rock`, `pickup`).
- **AI** searches by meaning. Describe what you need, for example *"pickup sound for rocks"* or
  *"something with wings"*, then press **Enter**. AI search never runs on a keystroke.
  Only Identified assets can be found this way.

If a Tags search finds nothing, the empty result offers **✦ Ask AI for »your words«**, which
switches to AI and asks. Switching back and forth keeps each mode's last result. The box remembers
the mode you used last. Press `/` to jump to the box.

If AI mode says **AI search needs a model**, the local models or the ONNX Runtime are not
installed yet. **Open Settings** goes to where you download them ([Local AI](#local-ai)).

### What "NN% of the best match" means

An AI result reads `✦ N ranked matches for "your words"`, best first, and each card carries a
`✦ NN%` chip. The percentage is **relative to the best result in this search**: the best one is
always 100%, and 60% means "scored 60% as well as the best one". It is not a confidence that the
asset is what you asked for. Hovering the chip says so: *NN% of the best match*. An asset that
matched only by its name has no chip.

When nothing in your library is close to what you described, AI search says **Nothing close in
your hoard** rather than showing the least bad asset. While an AI result is shown, sorting is off:
switch to Tags to sort.

### Filters

- **Type tabs** under the top bar: **All · Models · Materials · Sounds · Images** (Images also
  holds textures, sprites and fonts).
- **The sidebar**: **STATUS** (All, Unidentified, Identified, Confirmed) and **LIBRARIES** (one row
  per library). Clicking **Library** at the top of the sidebar clears every filter. A library whose
  folder cannot be reached has a red **✕** before its name and is dimmed; it can still be chosen.
- **Favorites** in the toolbar shows only your starred assets. `F` stars or unstars the selection.
- **⚑ Filters** in the toolbar: **TRAIT**, **TRIANGLES** (models), **FILE SIZE** (the S / M / L / XL
  badges, whose thresholds you set in **Settings → FILE-SIZE LABELS**) and **APPRAISAL**
  (*! stage failed*).
- Everything active is listed as a chip in the bar under the toolbar; ✕ on a chip removes it and
  **Clear all** removes them all.

The toolbar also switches between grid, list and folders views. `Space` opens **Quick Look**: an
orbiting 3D view for models, playback for sounds, the full picture for images. `Ctrl+K` opens the
command palette.

### Find similar

For an Identified asset, right-click it and choose **Find similar**, or use **⌕ Find similar →**
under *SIMILAR IN YOUR HOARD* in the inspector on the right. The library is then ranked by
closeness to that asset, nearest first, with a `✦ NN%` closeness chip on each card.
**← Library** goes back. If the asset has not been encoded yet, the screen offers
**✦ Identify now**.

### Duplicates

The **Duplicates** screen lists groups of assets that are byte-identical or near-identical (they
look the same by a perceptual hash) across your libraries. One member of each group is marked
**★ keeper**. For each group choose:

- **Keep both**: they are not duplicates. The group is marked reviewed.
- **Merge tags**: copies the other member's tags onto the keeper.
- **Remove duplicate**: removes the member shown from the library. It goes to the Trash and its
  file stays on disk ([Remove and Delete](#remove-and-delete)).

Nothing is ever removed for you.

---

## Local AI

Tagging and AI search run on your PC with local models. You download them once, in
**Settings → IDENTIFY PROFILE**, under *LOCAL MODELS*:

| Row | What it does | Download |
|---|---|---|
| **SigLIP 2 — visual search + tagging** | finds pictures, textures, sprites, materials and 3D models (from rendered views); tags pictures, textures and sprites | about 412 MB |
| **CLAP — audio search + tagging** | finds and tags sounds | about 163 MB |
| **ONNX Runtime (native library)** | the engine both models run on | about 121 MB (about 12 MB of it is kept) |

Click **Download** on each row. A download is a job in the jobs dock at the bottom left of the
window, where **Stop** cancels it. You need the ONNX Runtime and at least one of the models. The
models come from Hugging Face and the runtime from Microsoft's NuGet package. Each download is pinned
to one exact version and checked before it is used: the exact files, sizes and digests are in
[AI-MODELS-BY-GPU](AI-MODELS-BY-GPU.md#what-the-app-itself-downloads--pinned).

**No restart is needed.** Once a download finishes, AI search and appraisal start using it, and the
backlog is appraised (with **Auto-identify new files** on, the same switch as the setup panel's
*Appraise new assets on this machine*). If a runtime download ever ends with *restart Lodestash to
use it*, do that. Switching **Auto-identify new files** takes effect within a few seconds, with no
restart: off, the background stops identifying (it still measures new files); on, it loads the
models and starts. The ✦ buttons work either way.

**A new model looks at the whole library again by itself.** When an update brings a new version
of SigLIP or CLAP, or you download one after your library was appraised without it (tagged by file
name only), Lodestash queues every asset that model has to look at: a new search vector, and new
tags from the model. It runs in the background like any appraisal: quickly while you are away,
gently while you use the app, and what is on screen goes first. While it lasts, the model's row
reads *installed · re-indexing N assets for this model*, and those assets show as Unidentified
until each is done. AI search keeps working: an asset not re-done yet is found by its name and
tags, and by AI search once it is. Your own tags and the tags an agent wrote are never changed.
With **Auto-identify new files** off, nothing is queued in the background; the next time you
identify anything (✦), the rest of the library joins the backlog for **✦ Identify all**.

**Remove models…** at the bottom of the list deletes the downloaded models after asking.

In 1.0 the models run on the **CPU** (the top bar's pill reads `local · CPU`). There is one model
set, so the identify profile has no GPU tiers yet. Appraising a large library takes a while, and it
is fine to leave it running: the [Model Guide](MODEL-GUIDE.md)'s first box says what each model
tags and roughly how long a first appraisal takes. The GPU tiers planned for later are in
[AI-MODELS-BY-GPU](AI-MODELS-BY-GPU.md).

**Cloud tagging is off unless you turn it on.** *Settings → CLOUD TAGGING* can send assets to an
OpenAI-compatible vision endpoint for tags. That needs two separate choices: **Cloud tagging** on,
and **Allow image bytes to leave this machine** for a remote endpoint. Audio never leaves. An
endpoint on your own PC needs no permission. AI search itself always stays local. While cloud
tagging is on, the background appraisal stops tagging everything but sounds, so nothing is sent
unless you click a ✦ or **Identify**. An agent that asks Lodestash to identify assets never starts
a cloud run either: it gets the local models only, and while cloud tagging is on the tags of those
assets wait for your own run. **Test** sends the endpoint one generated sample picture, never
one of your files. If the endpoint fails during a run, nothing is tagged in its place: a wrong key
or a spent quota ends the run and marks that one asset *stage failed*, and the rest stay waiting
for the next run. Setting it up, the cost controls, and exactly what one
request sends: [Model Guide → cloud tagging](MODEL-GUIDE.md#setting-up-cloud-tagging-10-no-openai-account-required).

---

## Unity

### Connect a project

Click the project chip at the right of the top bar. Before any project is connected, it reads
**Connect a Unity project…**. In the menu, choose **+ Connect Unity project…**.

1. Pick the project folder. Lodestash lists Unity projects it found nearby; **⌕ Browse
   elsewhere…** picks another folder. A Unity project is the folder that holds
   `ProjectSettings/ProjectVersion.txt`. Nothing is written yet.
2. Check what it read (the editor version, the render pipeline) and choose a **DESTINATION FOLDER**
   under `Assets/`: one of the presets, for example `Assets/Imported`, or your own. Then click
   **Connect project →**.

The project becomes the active one. You can connect several and switch between them in the same
menu. Each project has its own staging tray.

### Stage, then import

Collect candidates as you browse, then import the ones you keep together:

- **Stage** an asset with the **⟡** button on its card, **Stage** in its right-click menu, or
  **Stage all** for a ticked set. The **⟡ Staging** tray in the bottom-right corner lists them.
- The tray says what will be copied: `N picks → M files incl. materials & textures`. A pick brings
  the files it needs with it, such as a material's textures. You never import a whole pack.
- The `→ <project> /` field sets the subfolder under `Assets/` for this project.
- **Import all → <project>** copies them into the project. **Export to folder…** copies the same
  picks into any folder instead, with no project needed. It never writes over a file already in
  that folder: if the name is taken, or two picks share a name, the copy is saved as `Name 1.ext`,
  and the message when it is done says how many were saved under a new name. This holds for an
  export an agent asked for, too.

To import a single asset without staging it, right-click it and choose **Import into
<project>…**.

### What Level 1 does

In 1.0, Lodestash copies the files into your project's `Assets/<subfolder>/` itself. This is
**Level 1**. Switch to the Unity editor and Unity imports the new files.

- **Each file brings its own `.meta`.** A file's `.meta` holds its GUID, and the GUID is how Unity
  prefabs and materials point at each other. A file keeps its GUID if it had one, either beside it
  on disk or inside its `.unitypackage`. So a material and its textures, or a prefab's mesh,
  copied together still point at each other in Unity.
- Lodestash **never writes over a file it did not put there**. If you already have a file with the
  same name, the copy is saved as `Name 1.ext`.
- Nothing is ever written into your libraries or the Asset Store cache.

**The Unity editor plugin (Level 2) comes in 1.1.** It will let you browse Lodestash from inside
Unity. Until then, every import is a Level 1 copy.

### Overwrite or Skip existing

If some picks were imported into this project before, **Import all** asks first: *"N of these
already exist in <project> — importing again would replace those files."*

- **Skip existing** imports only what is not there yet. It is the safe answer and has the focus.
- **Overwrite** replaces those copies. It only ever replaces copies Lodestash itself put into the
  project and that are still exactly as it wrote them. A copy you changed since — a material you
  tweaked in Unity, say — or your own file now under that name is left as it is, and so is one of
  your originals. An overwritten copy keeps the `.meta` Unity already has, with your import
  settings.
- **✕** cancels: nothing is imported.

An import from the right-click menu or the inspector does not ask. It skips what is already there.

### When it is done

The tray shows each step, then a message such as **✓ 3 files → MyRPG / Assets/Imported/**. Anything
it could not do is added to the same message, as a warning:

- **N picks could not be read**: the file is missing, or the pack it came from has moved
  ([Troubleshooting](#troubleshooting)).
- **N copies left as they were**: during an Overwrite, copies Lodestash could no longer prove were
  its own, or that changed since it wrote them. They were left alone.
- **N references could not be kept — re-point in Unity**: something in what you copied points at
  a file Unity will not find. Either the reference points at a file you did not copy (say, a
  material's texture you did not import), or a copied file's GUID was already used by a different
  file in your project, so Unity gave the copy a new GUID. In Unity this looks like a pink material
  or a missing mesh. Fix it in Unity by dragging the right file into the empty slot, or import the
  missing file too.

### Undo an import

**↩ undo** under *RECENT EXPORTS* in the project menu, or **↩ Undo** in **Settings → RECENT
IMPORTS AND EXPORTS** asks first, then moves the files that import copied to the Recycle Bin,
`.meta` files included. Nothing is deleted for good: you can restore a file from the Recycle Bin.
Undoing an export works the same way: it removes the files the export wrote, under the names they
were saved as, and never the file of yours that already had the name. Your library is not changed.

Undo only removes a file that is still exactly as Lodestash wrote it. It keeps, and the message
says how many of each:

- **kept because they changed**: you edited the file since (in Unity, Unity's own upgrades
  included), or your own file now has that name;
- **kept — written before this version**: the import ran before Lodestash recorded what it wrote,
  so it can't tell whether you changed the file;
- **kept — no Recycle Bin on that drive**: undo never deletes a file for good;
- **kept (an original in a library)**: a file that turns out to be one of your originals.

A kept file stays with its `.meta`, and the import stays in the list. Delete a kept file yourself
in Unity if you no longer want it.

---

## Packs (`.unitypackage` files)

A `.unitypackage` is an archive. Lodestash catalogs what is inside it **without unpacking it**: its
assets are searchable, have thumbnails, and can be previewed and imported straight from the
archive. The archive is only ever read.

### Browse a pack

The **Unity Assets** screen lists the packs that are libraries of their own.
**＋ Add Unity packages…** looks in a folder you choose for `.unitypackage` files and adds the
packs you tick. Under the cards, **ASSET STORE CACHE** shows Unity's download cache and **↻ Sync
cache**.

**Open →** on a pack shows what is in its archive, by folder. Click an entry to preview it:
pictures, models (orbit them), sounds (play them), a prefab's hierarchy, a script's text. Nothing is
extracted to show you. **↻ Sync** re-reads a pack's archive, for example after the publisher updated
it.

The **Packages** screen is the other view: everything you own, grouped by publisher and pack, with
**◉ Stats** and **Browse →** (the library filtered to that pack).

### Extract

Some things need the files on disk, such as **Export to folder…** on an asset still inside a pack.
To extract:

- **Extract** on a pack's line in **Packages** extracts the whole pack.
- In a pack opened from **Unity Assets**, tick entries and use **▶ Extract selected (N)**, or
  **▶ Extract this file** for the entry shown.

Extracted files go to Lodestash's workspace (`%LOCALAPPDATA%\Lodestash\workspace`). The archive is
not changed. **Settings → EXTRACTED PACKS — WORKSPACE** shows what is there, and **Reclaim…** frees
what nothing uses any more.

**⇢ Add to project**, beside **▶ Extract this file**, imports that entry and what it needs from the
same pack into the active project. A prefab, a script or an animator is not imported itself; the
assets it uses are, and the entry is marked **not importable**.

### A pack's archive moved: Retarget…

If you move or rename a `.unitypackage` that Lodestash knows, its pack shows **archive missing**.
**Retarget…** (on the pack's line in **Packages**, its row in **Settings → EXTRACTED PACKS —
WORKSPACE**, or Quick Look on one of its assets) asks where the archive is now. Lodestash then says
how many of the pack's entries the file you chose holds and asks **Point the pack at this
archive?** **Retarget** keeps the pack's assets, tags and extracted files as they are.

A whole library folder that moved (an external drive, a renamed folder) is relinked from
**Settings → WATCHED SOURCES** with **Relink…**. A single missing file is found again with
**Locate…**. Lodestash shows how many files match before it changes anything.

---

## Remove and Delete

Two different actions, on purpose:

| | **Remove** | **Delete file…** |
|---|---|---|
| What it does | takes the asset out of the library | sends the asset's **file** to the Windows Recycle Bin |
| Your file | stays on disk, untouched | goes to the Recycle Bin |
| Where it goes | the **Trash** screen | out of the library and the Trash |
| How to undo | **Undo** in its message, or **↩ Restore** in the Trash | restore the file from the Recycle Bin. The next scan finds it again |
| How to do it | **Remove** in the right-click menu, the `Delete` key, or **Remove duplicate** | **Delete file…** in the Trash, or `Shift+Delete` |

Remove asks first while **Confirm before Remove** is on (**Settings → ENGINE BRIDGE**). **Delete
file…** always asks. Its window names how many files and shows their paths on **Show paths**.
Nothing is ever deleted permanently. An asset inside a pack has no file of its own, so it cannot be
deleted. An agent can never delete anything.

---

## Agents (MCP)

Lodestash includes an **MCP server** so that AI agents (Claude Code, Codex and other MCP hosts)
can search your catalog, read assets and, with your approval, tag them or import them.

### What `lodestash-mcp` is

`lodestash-mcp.exe` is installed beside the app. An MCP host starts it and talks to it over stdio.
It does not open your catalog itself. It asks the running Lodestash app. If the app is not running,
it starts it in the background without a window. Opening Lodestash normally while that happens
brings up that instance's window, so you can approve what the agent asks for. A background instance
with no window closes 30 minutes after its last request.

### Register it with a host

Lodestash registers nothing itself. Register `%LOCALAPPDATA%\Lodestash\lodestash-mcp.exe` with your
host. The commands for Claude Code, Codex and any other stdio host are in the
[`lodestash-mcp` README](../crates/lodestash-mcp/README.md#register-with-a-host).

**Settings → MODEL CONTEXT PROTOCOL → Enable MCP server** is only needed for hosts that connect
over HTTP instead of stdio. It runs the server on `127.0.0.1` (this PC only) behind an access token,
and then shows the endpoint, the token and a command to copy for each host.

### What agents may do

Everything is in **Settings → MODEL CONTEXT PROTOCOL**, whether or not the HTTP server is on:

- **ALLOWED ACTIONS** has one switch per agent tool, each saying what it does: *reads only*,
  *changes the library*, *starts a job* or *waits for your approval*. All are on in a new install.
  A tool you switch off still shows up for the agent, but refuses when called. **◇ Read-only**,
  beside the heading, switches off at once every tool that does anything but read; the tools that
  read stay as you set them. The message that follows has **Undo**, which puts every switch back.
- **AGENT VOCABULARY**: first **Agent producer**, the name the tags an agent writes are recorded
  under, as `ai:<name>` (for example `codex@this-pc`). Type it and press **Save**. Until it is set,
  an agent cannot write or review tags; a blank name clears it. Names Lodestash's own taggers use
  (`siglip-zeroshot`, `ollama@…` and so on) are refused. Then *Tags an agent may write*: **Open**,
  **Extend with approval** (the default) or **Controlled** (your traits only).
- **FILE BYTES TO AGENTS**: by default an agent gets **metadata only**: names, tags and sizes,
  never a preview or a file. To let it look at assets, turn on **Send file bytes to agents**, name
  a **Destination** (where the agent runs, for example "Codex on this PC"), mark it **◉ Local** or
  **☁ Remote**, and switch on **Images & 3D previews** and/or **Audio**. A destination marked
  remote is never sent audio. On its own, Lodestash cannot see which host is asking, so an agent
  gets only what every destination allows. The last line of the card says what that is right now.
- **Own access token**, under each destination you added: press **+ Own token** to give that
  destination a token of its own, then **Show** or **⧉ Copy** it and give it to that one host —
  as its bearer token over HTTP, or as `LODESTASH_DESTINATION_TOKEN` in its stdio setup (the
  [`lodestash-mcp` README](../crates/lodestash-mcp/README.md#register-with-a-host) shows both). A
  host using it is known to be that destination and gets exactly what you allowed it, even while
  another destination is marked remote. **↻ Regenerate** gives it a new one and **Revoke** takes
  it away; both ask first, and from then on the host holding the old token is refused. Removing
  the destination takes its token too. A host without a token of its own keeps using the server's
  access token, as before.

### Approvals

An agent's request to write files (an export or an import), to write or review tags (one tag or
many), or to add words to your vocabulary waits for you. When one arrives, a prompt opens over the window and shows
what it would do: for tags, each asset with the agent's tags it adds (**+**), removes (**−**, struck
through) and keeps, the description it writes, and how many tags from other sources it leaves alone;
for an export or import, where the files would go. **Approve** or **Deny** it there. **Later**
closes the prompt and leaves the request waiting: its row in the jobs dock says *waiting for your
approval* with **Review…**, and **Settings → AGENT REQUESTS** lists it with **Review…**, **Deny**
and **Approve**. If an asset changed since the agent looked at it, the prompt says so, and
approving would write nothing.

**Approve** ignores clicks for one second after the prompt opens or the window comes to the front,
so a click meant for something else cannot approve. Approving lets that write happen. It never
marks an asset as checked by you.

To let an agent write tags, set the **Agent producer** first (see above). If you rename it while a
request is waiting, that request fails when you approve it and writes nothing.

---

## Your data

### Where things are

**Settings → ABOUT** shows the version and each folder Lodestash keeps, with **Open folder**:

- **Catalog** and **Config**: `%APPDATA%\Lodestash`, which holds `catalog.db` (everything you made:
  tags, favourites, collections, import history) and `config.json` (your settings).
- **Models**: `%APPDATA%\Lodestash\models`.
- **Logs · the last 7 days**: `%LOCALAPPDATA%\Lodestash\logs`.

The preview cache and the extraction workspace are in `%LOCALAPPDATA%\Lodestash` and can all be
rebuilt. The cloud API key, the MCP access token and each destination's own token are kept in
Windows Credential Manager, not in these folders. The full list is under [Uninstall](#uninstall).

### Backups

Before an update changes the catalog's format, Lodestash saves a copy of it beside the catalog as
`catalog.db.v<N>.bak`.

Once a day, when Lodestash has been quiet for a minute, it also copies the catalog beside itself
as `catalog.db.daily-<date-time>.bak` and keeps the newest three. The format-update copies above
are kept separately and never pruned by the daily ones.

Every time Lodestash starts, it checks the catalog first. If the check finds damage, Lodestash does
not open it. Instead the window says **Your library’s catalog is damaged** and offers the newest
backup that passes the same check, with **Restore this backup…**. Restoring asks first, because
anything you changed since that backup is not in it. Then it moves the damaged file aside (it is
renamed `catalog.db.damaged-<date-time>`, never deleted) and brings the backup in. If there is no
good backup, close Lodestash and keep a copy of the damaged file before trying anything on it.

To make your own backup:

1. Close Lodestash. Quit any MCP host that uses it too, or wait 30 minutes for a background
   instance to close.
2. Copy `catalog.db`, plus its `catalog.db-wal` and `catalog.db-shm` files if they are there, and
   `config.json` from `%APPDATA%\Lodestash` to somewhere safe.

To restore, close Lodestash the same way and copy them back. The models do not need a backup
because they can be downloaded again.

---

## Troubleshooting

### Logs, and what to attach to a bug report

Report bugs on the project's [GitHub issues](https://github.com/flamfoof/Lodestash/issues).
Attach:

1. The version line from **Settings → ABOUT**: `Lodestash 1.0.0` and the line under it (build, API,
   catalog schema).
2. The log files from the days it happened: **Settings → ABOUT → Logs → Open folder**. The app
   writes `lodestash-app.<date>.log` and the MCP server writes `lodestash-mcp.<date>.log`. Seven
   days of each are kept. A crash is recorded there too. The date in the name and the times
   inside are UTC, not your clock: west of Greenwich, an evening's problem is in the file
   already dated the next day.
3. What you did and what you saw: a screenshot, and the code shown small on an error screen.

Logs never contain tokens, API keys or passwords. They do contain the names and paths of your
folders and files, so read them before you share them.

### Common problems

| You see | What to do |
|---|---|
| **Lodestash is already open** | Another Lodestash has your catalog. If no window is open, an agent started one in the background. It closes 30 minutes after its last request, or quit the agent's host. |
| **AI search needs a model** | Download the ONNX Runtime and a model in **Settings → IDENTIFY PROFILE** ([Local AI](#local-ai)). |
| AI search misses assets you know are there | They are still Unidentified. The **Identify** screen shows the backlog. |
| A red band: *<library> is unavailable — N assets are still listed, but their files cannot be reached* | The library's folder or drive is gone. Plug the drive back in, or click **Relink…** on the band: it opens **Settings → WATCHED SOURCES**, where **Relink…** moves the library to its new folder. The library's row in the sidebar has a red **✕** meanwhile, and its cards show *file unavailable*. Everything Lodestash knows about the assets still reads, and nothing is removed. **✕** at the band's end hides it until you restart. |
| Cards show *file unavailable* | Quick Look (`Space`) on the card says why. If one file moved, **Locate…** finds it again. If the whole library is gone, the band above says so (the row above). |
| A pack says **archive missing** | **Retarget…** ([Packs](#a-packs-archive-moved-retarget)). |
| An import did not show up in Unity | Switch to the Unity editor. Unity imports new files when it gets focus. |
| Pink materials or missing meshes after an import | See *references could not be kept* under [When it is done](#when-it-is-done). |
| An agent says a tool is disabled | Switch it on in **ALLOWED ACTIONS**. |
| An agent gets no previews | Set up **FILE BYTES TO AGENTS** ([Agents](#what-agents-may-do)). |
| *Your settings file could not be read and was set aside* | Lodestash kept the damaged file under the name it shows and runs on default settings. Set your settings again, or restore `config.json` from a backup. |

### Known limits of 1.0

- **Windows only**, 64-bit. macOS and Linux come later.
- **Not code-signed**, so SmartScreen warns on install ([Install](#the-smartscreen-warning)).
- **No automatic updates.** Check **Release notes ↗** in Settings → ABOUT.
- **AI runs on the CPU**, with one model set. There are no GPU profiles yet.
- **Unity: Level 1 only.** Lodestash copies files into the project. The editor plugin comes in 1.1.
  Prefabs, scripts and animators are not imported themselves.
- **No Unreal or Godot support** yet.
- **The MCP server over HTTP listens on this PC only.**
