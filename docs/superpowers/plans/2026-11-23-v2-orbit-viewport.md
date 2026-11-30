# v2 P7 — Quick Look's orbit viewport

> 2026-11-23 — written, then built, on `v2/orbit-viewport` off `rewrite/v2` (68ccbd7). Web only.
> Not pushed. *As built* at the end is the record.

**Goal:** the 3D orbit viewport v1 had (`Viewer3D`, on `main`) and v2 lost with the old UI
([HANDOFF](../../HANDOFF.md) §5), where the spec puts it: Quick Look's left pane, for a model
(UI-SPEC §14 — "the real orbit viewport replaces" the pre-render; TECH-STACK §5.3 — "Quick Look
is the only live viewport"). The inspector's preview stays a 160 px picture with its ⤢ pill
(UI-SPEC §13.1); the prototype draws no viewport anywhere else in the Library.

**Owning docs:** behaviour — UI-SPEC §14; the renderer's design — TECH-STACK §5.3; the byte
routes — ENGINE-API §2 (`asset_mesh`, `asset_slot_texture`); pixels — the prototype's `quicklook`
state and `DEVIATIONS.md`.

## Decisions

- **No dependency.** TECH-STACK §5.3 decided against three.js (~150 KB gzipped for a scene graph,
  loaders and materials this does not use); the mesh arrives as flat `f32`/`u32` arrays. The
  viewer is v1's design, rebuilt: one Lambert program (render3d's light, so viewer and thumbnails
  agree), one albedo texture per material slot, nearest-neighbour (palette atlases), v1's camera
  constants and three-quarter home view.
- **Lazy.** `Viewer3D.svelte` and everything under it (`renderer.ts`, `camera.ts`, `lsm1.ts`,
  `why.ts`) is one chunk, imported by Quick Look the first time it shows a model. The Library's
  bundle carries only `source.ts` (the `MeshSource` seam and `engineMeshes`) and Quick Look's
  caption logic. *Tradeoff:* the first model looked at waits one local chunk fetch.
- **On demand, never a loop.** `Renderer.invalidate()` asks for one animation frame; any number of
  changes before it share it. A still model asks for nothing.
- **Freed on close.** The renderer tracks every buffer, vertex array, texture, shader and the
  program, deletes them on `dispose()` and gives the context back (`WEBGL_lose_context`) —
  browsers keep a handful of live contexts. One context per open Quick Look, reused while stepping
  between models.
- **The engine's answer is checked.** `parseLsm1` holds every count against what is left of the
  buffer before allocating, refuses an index past its mesh's vertices and indices that are not
  whole triangles, and refuses more than 300,000 triangles — `MESH_DECIMATE_ABOVE`, above which
  the engine itself decimates, so more is a broken answer. No client-side decimation: Quick Look
  always renders full detail (UI-SPEC §11.3 / §14); the engine's ceiling is the budget.
- **Keys through the keymap's two layers.** `F` (fit) is bound in Quick Look's dialog scope; the
  viewport's own keys (arrows orbit, Shift+arrows pan, `+`/`−` zoom) are a control's local keys,
  handled on the focused canvas and `preventDefault`ed so the dialog's `← →` step leaves them —
  the rule the scrubber already follows.
- **Fallback is the pre-render, said.** No WebGL2 (nothing is asked of the engine then), a mesh
  the engine has not (`not_found`), a file not on this machine (`not_local`), a refused mesh, a
  lost context or a chunk that did not load: the pre-render stays and the caption says which.
- **Identified models only.** The prototype gives an Unidentified model no viewport caption
  (`qlIsModel` is `!qlUnid`); it keeps its `?` picture. Materials keep their shader-ball
  thumbnail: v2's wire names no material albedo (v1 used `texture_asset_id`), and an untextured
  ball would be a worse picture than the one already drawn.
- **No wireframe or material toggles.** Neither UI-SPEC nor the prototype specifies one.

## Tasks

1. `features/viewer3d`: `lsm1.ts` (parser, bounds), `camera.ts` (orbit camera, matrices),
   `renderer.ts` (GL), `why.ts` (fallback words), `Viewer3D.svelte` (canvas, pointer, wheel, keys,
   load/abort per asset), `source.ts` (`MeshSource`, `engineMeshes`).
2. Quick Look: lazy viewport for an identified model, caption and status suffix by its state,
   `F`; `meshes` plumbed through `LibraryScreen` from `LibraryApp` (the engine) and the gallery
   (`fixtures/mesh.ts`, a faceted figure — no network on the specimen page).
3. Tests — vitest on a counting stand-in context (`features/viewer3d/test/fakeGl.ts`): parser
   refusals, camera framing and limits, frame coalescing, disposal across 100 renderers and 50
   Quick Look opens, abort on step, keys, fallbacks. The app gate: the engine's own answer (a
   stand-in model, 404, fallback) and the GPU path on real Edge.
4. Docs: UI-SPEC §14, TECH-STACK §5.3, DEVIATIONS, KANBAN, HANDOFF §5.

## As built

Commits on `v2/orbit-viewport`: the viewer and Quick Look (`feat(web)`), then the gates and docs.

**Bundle.** The viewer chunk is 14.0 KB (6.1 KB gzipped). The shared app chunk grew 2.5 KB
(1.3 KB gzipped) and the entry 0.3 KB, for Quick Look's lazy mount and caption, the prop through
`LibraryScreen` and `engineMeshes` (measured against `rewrite/v2` 68ccbd7 with `vite build`).

**Headless Edge has WebGL2 here** (ANGLE on the workstation's GPU), so the app gate draws on a
real context. A runner without a GPU may have none: the GPU behaviour then checks the fallback
only and says so in its result. The GPU behaviour serves an `LSM1` cube for the mesh route
(`page.route`) — the fixture's models are stand-in text the engine cannot parse — and reads the
canvas back (`preserveDrawingBuffer`, one copy per drawn frame): pixels drawn, a drag, `→` on the
focused viewport and the wheel each change the frame, `F` returns to the home frame exactly, no
animation frame is asked for in 500 ms of stillness, and 25 opens make 25 contexts of which none
is live after the last close. A forced no-WebGL2 page (`getContext` answering null) shows the
fallback and asks the engine nothing. The other behaviour asks the engine for a stand-in model's
mesh (404) and checks the pre-render and its caption.

**Gates** (2026-11-23, this worktree, engine built with its own `CARGO_TARGET_DIR`): `bun run
web:check` clean; vitest 675 passed (62 files; 37 new: `lsm1`, `camera`, `renderer`,
`LibraryScreen.orbit`); `bun run scripts:test` 33 passed; `design:tokens` 332 tokens, 0
problems; `design:check` 27 states, 438 anchors; the gallery gate 545 checks, 0 failed; the app
gate 499 checks, 0 failed (the two `quick look:` behaviours 1.5 s and 9.2 s); `check-docs` 0
dead; `check-board` 0 stale. No crate changed.

**Deviations.** `DEVIATIONS.md`: `quicklook.caption` `w` (the caption says what the stage shows),
and the stage's picture (content, not measured). The status suffix ("Model — 3D view") does not
move the status line's box.

**Left open.**

- ~~A material's shader ball in the viewport — needs the material's albedo on the wire.~~ Built
  2026-11-30, [designs 11](2026-11-30-v2-designs-11.md) §1 (`asset_slot_texture` slot 0,
  `asset_material_maps`).
- ~~An in-archive model entry in the pack browser (FEATURES, "Preview a file") — needs a mesh
  route for a `.unitypackage` entry; today the pane draws `package_entry_preview`'s still.~~ Built
  2026-11-30 for an entry the catalog holds as an asset, [designs 11](2026-11-30-v2-designs-11.md)
  §2 (`asset_mesh` through the verified pull); a sealed pack's entry, no asset yet, keeps its still.
- An animation-only clip on a proxy model (HANDOFF §6, owner direction for later).
- WebGL context restore: a lost context falls back to the pre-render until Quick Look is reopened.
