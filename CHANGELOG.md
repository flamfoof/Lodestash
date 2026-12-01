# Changelog

What each Lodestash release gives the person who installs it. The release page on
[GitHub Releases](https://github.com/flamfoof/Lodestash/releases) takes its notes from here; how to
use each part is in the [user guide](docs/USER-GUIDE.md).

## 1.0.0 — not published yet

The first release. Windows x64, MIT licence.

### What you get

- **An installer for your Windows user** (`Lodestash_1.0.0_x64-setup.exe`): no administrator prompt,
  a Start-menu entry and an uninstaller. The uninstaller keeps your data unless you tick *Delete the
  application data*.
- **A catalog of the assets you own**: folders of models, materials, textures, images, sprites,
  fonts and sounds, Unity `.unitypackage` files, and Unity's Asset Store download cache, which is
  found for you. Files are read where they are and never moved or changed. Watched folders are
  rescanned when they change. A library on a drive that is gone stays listed, is marked in the
  sidebar and over the Library, and can be relinked.
- **Packs without unpacking**: a `.unitypackage` is cataloged, previewed (pictures, models, sounds,
  prefab hierarchies, script text) and imported from straight out of its archive. Extraction is
  there when you want the files on disk. A moved archive is pointed at again with *Retarget…*.
- **Search two ways**: *Tags* filters by name, pack and tag as you type. *AI* finds assets by a
  plain-language description, with each result's match shown as a share of the best one. Filters
  by type, status, library, trait, triangle count and file size; favourites, collections, a folders
  view, Find similar, and a review queue for byte-identical and near-identical duplicates.
- **Previews**: an orbiting 3D view for models, playback with a waveform for sounds, and images in
  formats including DDS, PSD, HDR and EXR (HDR and EXR are tone-mapped for display).
- **Local AI, downloaded in Settings**: SigLIP 2 (pictures and models) and CLAP (sounds) on the ONNX
  Runtime, about 700 MB in all, pinned and checked. AI search and tagging start as soon as the
  downloads finish, with no restart. Appraisal runs in the background, on what the Library shows
  first. A new model version, or a model downloaded after the library was appraised without it,
  re-does the library in the background by itself (Settings says *re-indexing N assets*), and never
  touches your own or an agent's tags. You mark the assets whose tags you have checked *Confirmed*
  (undoable); no agent can. *Auto-identify new files* (on by default, also for a profile saved
  before the switch existed) takes effect as you switch it, with no restart.
  Cloud tagging through an
  OpenAI-compatible endpoint is available and off unless you turn it on. **Test** sends it one
  generated sample picture, never your files. If the endpoint fails, nothing is tagged in its
  place: a wrong key ends the run after one request and marks that asset *stage failed*, and the
  rest wait for the next run.
- **Into Unity, Level 1**: connect a project, stage assets, and *Import all*. Lodestash copies the
  picks and the files they need into `Assets/<your folder>/`. Each file brings its own `.meta`, so
  references between the files copied together still work in Unity. It never writes over a file it
  did not put there, asks before replacing its own earlier copies (*Overwrite / Skip existing*),
  says which references it could not keep, and can undo an import. Overwrite never replaces, and
  undo never removes, a copy you changed since Lodestash wrote it — a material you tweaked in Unity
  stays. What undo removes goes to the Recycle Bin. *Export to folder…* copies to any folder with no
  project needed, never writes over a file already there (a taken name gets `Name 1.ext`, and the
  message says how many), and its undo follows the same rules.
- **Remove and Delete**: *Remove* takes an asset out of the library and keeps it in the Trash, with
  the file untouched. *Delete file…* sends the file to the Windows Recycle Bin. Nothing is ever
  deleted for good, and agents can do neither.
- **An MCP server for AI agents** (`lodestash-mcp.exe`, installed beside the app): Claude Code,
  Codex and other MCP hosts can search and read the catalog. A switch per tool decides what they may
  call. Exports, imports and tag writes (one tag or many) wait for your approval, in a prompt that
  shows what each would write, tag by tag. The tags an agent writes are recorded under the *Agent
  producer* you name in Settings. An agent's *identify* uses the local models only: a cloud tagging
  run is always yours to start. By default an agent gets metadata only, and
  previews or files go only to the destinations you name. An optional Streamable HTTP endpoint
  serves on this PC only, behind an access token. *Read-only* switches off every tool that changes
  the library in one press, with Undo. A destination can have **its own access token**: the host
  holding it gets exactly that destination's consent, and loses its access when you revoke the
  token or remove the destination. The uninstaller's *Delete the application data* removes these
  tokens too.
- **Settings → ABOUT**: the version, the folders your data is in, the licences, and links to the
  user guide and these notes. Logs are kept for seven days (`%LOCALAPPDATA%\Lodestash\logs`), with no
  tokens or keys in them, and a crash is recorded there.

### Known limits

- **Windows only** (64-bit). macOS and Linux are a later release.
- **Not code-signed.** Windows SmartScreen warns on install: choose *More info → Run anyway*
  ([user guide](docs/USER-GUIDE.md#the-smartscreen-warning)).
- **No automatic updates.** Lodestash never checks online. Download the next installer from this
  page.
- **AI runs on the CPU**, with one model set. There are no GPU profiles yet.
- **Unity: Level 1 only.** Files are copied into the project and Unity imports them when the editor
  gets focus. The Unity editor plugin (Level 2) is planned for 1.1. Prefabs, scripts and animators
  are not imported themselves.
- No Unreal or Godot support.
