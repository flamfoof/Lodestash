# Handoff — picking up Lodestash (v2)

> Last updated: **2026-11-23**, on `main` (merged from `rewrite/v2` 9d9488e). The state
> of play for a new session — not a design spec. Every fact below has one home elsewhere; this
> page points at it. The v1 handoff (the Tauri-command app, 2026-08) is archived whole in
> [`HANDOFF-V1.md`](HANDOFF-V1.md).

## 1. Read first

1. [`../CLAUDE.md`](../CLAUDE.md) — the rules: the docs win, divergence is written back in the
   same change, the board is tracked, the gates run.
2. The governing design: the
   [v2 architecture spec](superpowers/specs/2026-11-16-v2-architecture-design.md) and its
   decisions, [ADR-0021](decisions/ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md)
   through [ADR-0028](decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md).
3. [`ARCHITECTURE.md`](ARCHITECTURE.md) — the system as built: processes, crates, threads, flows.
4. The phase state: [the rewrite plan](superpowers/plans/2026-11-16-v2-rewrite.md) ("P5–P8 —
   outline", "Owner decisions") and the board's V2 lane in [`KANBAN.md`](KANBAN.md). Each phase
   plan's *As built* section is the record of what landed and what it left open.
5. The doc that owns your area (the map is in [`../README.md`](../README.md)). Wire shapes live
   only in [`ENGINE-API.md`](ENGINE-API.md) §2–§4; screen behaviour only in
   [`UI-SPEC.md`](UI-SPEC.md) and [`design/FEATURES.md`](design/FEATURES.md); pixels only in the
   prototype and its contract ([ADR-0023](decisions/ADR-0023-one-visual-authority-and-a-contract-gate.md)).

## 2. What exists

All of it is on `main`: `rewrite/v2` was merged on 2026-11-23 after an independent merge-readiness
review ("ready with conditions"); the tag `v1-final` marks the last v1 commit. Both were pushed
to `origin` on 2026-11-30 at the owner's word; pushes still happen only when the owner asks. Work
branches off `main` and merges back locally.

- **Two deliverables.** `lodestash-desktop` — the app: a thin Tauri 2 window onto the engine's own
  loopback server, or the same with no window — and `lodestash-mcp`, the MCP server (stdio, or
  Streamable HTTP on loopback with `--http`), a thin client of that server that launches the app
  when none answers. ARCHITECTURE §2–§3.
- **Phases P0–P6 are done**; so is **P7 for every navigation destination** (Library, Favorites,
  Identify, Collections, Packages, Unity Assets, Traits, Stats, Duplicates, Trash, Settings — all
  reading and writing through `/v1`, gated on the fixture catalog); and the **P8 engine half**
  (per-stage failure state, content stamps, pinned model downloads, the resolved delete fence —
  [P8 plan](superpowers/plans/2026-11-19-v2-p8-integrity.md)).
- **What the UI honestly cannot do yet** is one list: [`web/src/app/gaps.ts`](../web/src/app/gaps.ts)
  — each disabled control and why.

## 3. How to run it

- **The app's modes** — the window, `--serve` (prints the sign-in URL; ends when stdin closes),
  `--background` (what the MCP server launches; exits after 30 idle minutes), and the removed
  `--mcp` — and the `bun run` scripts:
  [`crates/lodestash-desktop/README.md`](../crates/lodestash-desktop/README.md). The wire side of
  the same (handshake, session, who acts on the desktop): [`ENGINE-API.md`](ENGINE-API.md) §1.
- **A release is one command: `bun run release`** — `web/`, then `lodestash-desktop` and
  `lodestash-mcp` side by side in `<target>/release`. A bare `cargo build --release` skips the UI
  and the window says "This build has no interface". The desktop README's "Running it".
- **Never on your real library.** The `LODESTASH_CATALOG`, `LODESTASH_CONFIG_DIR`,
  `LODESTASH_CACHE_DIR`, `LODESTASH_ENGINE_JSON`, `LODESTASH_WEB_DIST` and `LODESTASH_MODELS_DIR`
  overrides and what each changes: the desktop README's "Not your real library". Two more that
  are not the app's own: `LODESTASH_NO_PREVIEW_DRAIN=1` switches off the background lane and the
  source watch (`crates/lodestash-engine/src/writer/mod.rs:1312`; the fixture catalog sets it), and
  `LODESTASH_APP` names the binary `lodestash-mcp` launches
  ([`crates/lodestash-mcp/README.md`](../crates/lodestash-mcp/README.md), which also has the host
  registration commands).
- **A fixture catalog** — the prototype's 19 assets — for looking at the app or driving it:
  `cargo run -p lodestash-engine --bin fixture-catalog -- <empty dir>` prints the environment to run
  `--serve` with (`crates/lodestash-engine/fixture/fixture-catalog.rs`).
- **Rolling back to v1.** The first v2 open of a v1 catalog leaves `<catalog>.v31.bak` beside it,
  and that backup is never pruned. To go back to `main`'s v1 build: close the app, move the
  catalog and its `-wal`/`-shm` aside, and copy `<catalog>.v31.bak` to `<catalog>`. Do not just
  run v1 on the migrated file — it opens a newer catalog for writing without complaint.
  DATA-MODEL §13 "Lifecycle".
- **The AI parts** need ONNX Runtime 1.22.x: on win-x64 Settings downloads Microsoft's NuGet
  package (1.22.1, pinned by its SHA-512 and each DLL's SHA-256) into the person's runtime folder;
  elsewhere it is installed by hand ([`AI-MODELS-BY-GPU.md`](AI-MODELS-BY-GPU.md), "ONNX Runtime —
  from NuGet"). The traps around it are still [`HANDOFF-V1.md`](HANDOFF-V1.md) §4.

## 4. The gates

Green before a phase or a slice is called done (spec §1 item 7; CLAUDE.md):

| Gate | Command |
|---|---|
| Rust | `cargo test --workspace`; `cargo clippy --workspace --tests -- -D warnings`; `cargo fmt --all --check` |
| Web | `bun run web:check` (svelte-check, styles, imports, icons, generated API types); `bun run web:test`; `bun run scripts:test` |
| Design | `bun run design:tokens`; `bun run design:check` |
| Contract gate | `bun run web:gate -- --gallery` (specimens); `node web/e2e/gate.mjs --app` (the app on a fixture catalog) |
| Docs and board | `node scripts/check-docs.mjs` (0 dead); `node scripts/check-board.mjs` (0 stale) |

A run writes `test-reports/MM-DD-HH-MM.csv`; a check over 5 s without a declared budget is a
failure.

**CI** ([`.github/workflows/ci.yml`](../.github/workflows/ci.yml); runs on pushes and pull
requests to `main` only, so not on `rewrite/v2` until it merges) runs the Rust row on Windows,
Ubuntu (with Tauri 2's apt libraries) and macOS — **macOS is advisory** (`continue-on-error`):
v2 has never been built on a Mac — and the Web, Design, gallery and Docs rows on a Windows
runner, where the headless Edge the design contract was measured in is preinstalled. The app gate
runs on the Windows Rust leg (it reuses that leg's debug binaries) as an **advisory** step: its
per-check time budgets were set on a workstation and have not met a shared runner. None of the
workflow has run on GitHub yet. The environment traps that cost real time — one `CARGO_TARGET_DIR` per worktree, never
two — are in CLAUDE.md; the v1 traps that still bite (`git add -A`, `cargo fmt`, a running app
holding the binary) are [`HANDOFF-V1.md`](HANDOFF-V1.md) §6. Before starting from a board card,
confirm its claim against the code (CLAUDE.md rule 9).

## 5. What is pending

- **Drawn and built together, awaiting review: designs 4** — STORAGE as UI-SPEC §11.6's two
  cards, PREVIEW CACHE and EXTRACTED PACKS — WORKSPACE (owner decision 2026-11-29; layout only),
  [its plan](superpowers/plans/2026-11-29-v2-designs-4.md) (*Not done* there: Retarget… stays
  Packages').

- **Drawn and built together, awaiting merge: designs 3** — designs 2's combined slice, item by
  item with both gates at 0 failed: a list row's pick box (`library+list+picks`), Identify's
  backlog by library, STORAGE's preview-cache cap (built), a pack line's size / Retarget… /
  Extract, the active-filter bar, the MCP card as built, the config notices — branch `v2/designs-3`, [its plan](superpowers/plans/2026-11-26-v2-designs-3.md)
  (*What remains* there).

- **Built to the drawings, awaiting merge: conform 6** — the eight states conform 5 left
  `DEFERRED`: Pack stats (§17), Settings' cloud, storage, requests and history cards (§16), and
  the pager with its lower-bound count (§21, drawn only past one page now); and `similar+none` on
  real data (`fixture-catalog --lone-sound`) — branch `v2/conform-6`,
  [its plan](superpowers/plans/2026-11-25-v2-conform-6.md). `DEFERRED` in `web/e2e/gate.mjs` is
  empty; *What remains* there: the designs 2 combined slice and `library+paged`'s gallery-only
  lower bound.

- **Built to the drawings, awaiting merge: conform 5** — the rest of designs 2's *App must change*
  through §20 but §16–§17: the Folders narrow fold, a refused collection name, the jobs dock,
  Traits' Mapping tab, Identify's run row and failed stages, the size track, pack names → Pack
  stats, a collection renamed in place, the Tag Graph's label and Unity's cache card — branch
  `v2/conform-5`, [its plan](superpowers/plans/2026-11-25-v2-conform-5.md) (*Gallery-only states,
  and why*; *What remains*: `packstats`, Settings' four states and the pager's three — the eight
  `DEFERRED` still holds).

- **Built to the drawings, awaiting merge: conform 4** — designs 2's surfaces: the pack browser,
  onboarding, the local models and the drawn destructive confirm, the Library's and Find similar's
  empty states, the drop with nothing to add, missing files with Locate…, the Connect wizard's
  refusal, the quality tiles and Stats' pack line; and, of designs 2's third slice, the confirms on
  Collections' and Traits' ✕ and Trash's packed row — branch `v2/conform-4`,
  [its plan](superpowers/plans/2026-11-25-v2-conform-4.md) (*Gallery-only states, and why*; *What
  remains*: the size track, pack names → Pack stats on cards and rows, `collections+refused`, the
  Folders narrow fold and the jobs dock — the six states `DEFERRED` still holds).

- **Built to the drawings, awaiting merge: conform 3** — the Folders view, Edit tags…, Add to
  collection… (with their entry points in the inspector's headings and the bulk bar), Find similar
  and the unreachable file — the last of designs 1's surfaces; eleven states measured by both
  gates, three corrections to the prototype, and vitest's timing assertions made independent of
  the machine's load — branch `v2/conform-3`,
  [its plan](superpowers/plans/2026-11-25-v2-conform-3.md) (*Not done*). What is still deferred in
  the gallery gate is designs 2's (the pack browser, onboarding as built).

- **Drawn: designs 2** — the pack browser and first-run onboarding as built; the local models and
  the destructive confirm, the Library's and Find similar's remaining empty states, the drop with
  nothing to add, Settings' missing files with Locate…, the Connect wizard's refused destination
  (all merged, `79367df`; `v2/conform-4` is building the app to them); then, awaiting merge, the
  Folders narrow fold, the confirm on Collections' and Traits' ✕, a refused collection name,
  Trash's row with no file to delete and the jobs dock (merged, `62166bb`), then Traits' Mapping tab
  and Identify as built (merged, `6214ad4`), then Settings' cloud, storage, requests and history
  cards, Pack stats' folders and switches, Unity's cache card, the Tag Graph's label and a collection
  renamed in place, the pager and the lower-bound count — 101 states, 1102 anchors, 50 new
  states, of which conform 4 built 27 (the `onboarding` `h`, `y` exemption is retired); the rest
  are deferred in the gallery gate — branch `v2/designs-2`,
  [its plan](superpowers/plans/2026-11-25-v2-designs-2.md): *App must change* per surface, §9 for
  the rows where the app should move (quality tiles, the size track, Stats' Pack stats), and
  *What remains* — the DEVIATIONS rows that still say the prototype does not draw, with what each
  needs. It meets `v2/conform-4` in the
  prototype, `contract.json`, PROVENANCE, DEVIATIONS and `gate.mjs`: re-extract the contract after
  merging rather than resolving `contract.json` by hand.
- **Drawn, awaiting merge: designs 1** — the surfaces the prototype did not draw are drawn into it
  (the Duplicates queue, Compare and SIMILAR, the MCP card's vocabulary and byte consent; then the
  palette, drag-in, Folders, the tag and collection dialogs, Find similar, unreachable files),
  with contract states deferred in the gallery gate until the app conforms — branch
  `v2/designs-1`, [its plan](superpowers/plans/2026-11-23-v2-designs-1.md): per surface, what the
  app must change (the next slice), and which surfaces are still undrawn.
- **Built to the drawings, awaiting merge: conform 2** — the MCP card's AGENT VOCABULARY and FILE
  BYTES TO AGENTS (on ADR-0032's destinations; the master switch moved out of ENGINE BRIDGE; the
  drawing's v1 clear-on-change corrected in the prototype), the command palette and drag-in —
  measured by the gallery gate, and by the app gate except drag-in (no desktop under its profile) —
  branch `v2/conform-2`, [its plan](superpowers/plans/2026-11-23-v2-conform-2.md). Duplicates,
  Compare and SIMILAR are `v2/conform-1`'s; Folders, the tag and collection dialogs, Find similar and
  the unreachable file are still to conform.

- **Built, awaiting merge: conform 1** — the Duplicates review queue (UI-SPEC §5), Compare for
  two to four picks and SIMILAR IN YOUR HOARD (§13) built to the designs-1 drawings, measured by
  both gates; Keep both on one member of a larger group is the engine's (`dismiss_duplicate_group`
  `member_id`) — branch `v2/conform-1`, [its plan](superpowers/plans/2026-11-23-v2-conform-1.md)
  (*Not done*). The designs-1 surfaces still to conform: wave B (the MCP card, the palette and drag-in are conform 2's).

- **Built: agent byte consent per destination and modality** — `mcp_bytes_enabled` is now the
  master switch over Settings' agent destinations, each with visual and audio consent and a
  `remote` label of the person's; the engine cannot tell which destination asks, so the most
  restrictive consent applies; a new install releases nothing, a one-switch config carries over
  flagged for review — branch `v2/byte-consent`,
  [its plan](superpowers/plans/2026-11-23-v2-byte-consent.md) (*Not done*: a credential per
  destination),
  [ADR-0032](decisions/ADR-0032-agent-destination-consent.md) (accepted).

- **Built: three owner decisions** — the vocabulary policy decided once (an
  upgraded config keeps `open`, a new one `extend_with_approval`; `add_tag` held to it; Settings'
  **Agent vocabulary**), a normal launch waking an agent's `--background` instance into its window,
  and the hardening (an allow-listed environment for the app `lodestash-mcp` launches; Approve's
  clickjacking guard) — branch `v2/policy-handoff`, [its plan](superpowers/plans/2026-11-23-v2-policy-handoff.md) (*Not done*),
  [ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md),
  [ADR-0034](decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md).

- **Built: MCP asset analysis on v2** — `get_asset_evidence`, `get_vocabulary`,
  `review_tags`, `propose_vocabulary_changes`, the vocabulary-held `write_tags`, M42 — branch
  `v2/mcp-analysis-port`, [its plan](superpowers/plans/2026-11-23-v2-mcp-analysis-port.md) (which
  v1-branch work was ported, superseded or deferred; the Codex `enabled_tools` the owner would
  add). Registering a real host and the ten-model pilot stay the owner's
  ([MCP-ASSET-ANALYSIS](MCP-ASSET-ANALYSIS.md)).

- **Built:** **bug sweep 1** — `similar_page`'s failure inside a consistent read
  found (a nested `BEGIN`; reads with their own transaction now join it), a trait written in its
  own namespace from every tag input, why a relink is not undoable (DATA-MODEL §6.1), the arrows
  crossing a page boundary, and the Folders tree's narrow fold — branch `v2/bug-sweep-1`,
  [its plan](superpowers/plans/2026-11-23-v2-bug-sweep-1.md) (*Not done*).

- **Built:** first-run onboarding (UI-SPEC §1) and relinking one missing file
  (§11.1 "Missing files"; `missing_files`, `relink_asset_preview`, `relink_asset`) — branch
  `v2/onboarding-relink`, [its plan](superpowers/plans/2026-11-23-v2-onboarding-relink.md) (its
  *Not done* lists what stays open).

- **Built:** **unreachable files** in the Library and Quick Look (UI-SPEC §11.1:
  a missing file is listed again, drawn as the `file unavailable` plate, and Quick Look's panel
  locates it with the one-file relink; an unavailable library's assets get the same), the relink's
  hash as heavy work, a **pack sound played before extraction** (`package_entry_audio`), and
  Settings' typed library relink — branch `v2/unreachable-audio`,
  [its plan](superpowers/plans/2026-11-23-v2-unreachable-audio.md) (*What remains*).

- **P7:** compare (UI-SPEC §13) and the inspector's SIMILAR IN YOUR HOARD — drawn and built
  (conform 1, above). **Edit tags…, Add to collection… and Find similar** are built
  (UI-SPEC §2 items 4a, 4b, 8; the UI's `similar_assets`; `gaps.ts` is empty) — branch
  `v2/tags-collections-similar`,
  [its plan](superpowers/plans/2026-11-23-v2-tags-collections-similar.md); UI-SPEC
  §5's Duplicates queue (drawn and built, conform 1); the command palette and the
  drop overlay drawn in the prototype (both built — branch `v2/palette-dropin`,
  [its plan](superpowers/plans/2026-11-23-v2-palette-dropin.md), UI-SPEC §0.6 — and listed in
  `DEVIATIONS.md` until drawn). The Connect wizard and RECENT
  EXPORTS are built ([Screens D](superpowers/plans/2026-11-21-v2-p7-screens-d.md), on
  [P7 API gaps 2](superpowers/plans/2026-11-21-v2-p7-api-gaps-2.md)); the pack browser's folders,
  paging, type marks and picture preview, the typed sync result and Stats' Tag Graph are
  [Screens E](superpowers/plans/2026-11-22-v2-p7-screens-e.md), on
  [P7 API gaps 3](superpowers/plans/2026-11-22-v2-p7-api-gaps-3.md) (branch `v2/p7-screens-e`).
  What the engine still owes the screens: [P7 API gaps](superpowers/plans/2026-11-21-v2-p7-api-gaps.md)
  and each Screens plan's *API gaps*. Screens E's are closed engine-side — the SigLIP lookup under a
  profile override by `rewrite/v2` 494027b, the rest by
  [P7 API gaps 4](superpowers/plans/2026-11-22-v2-p7-api-gaps-4.md) (branch `v2/p7-api-gaps-4`:
  ⇢ Add to project with an entry's dependencies, a sound entry's waveform, entry sizes and lengths,
  the Tag Graph's asset nodes, job times to the millisecond), all of it drawn by
  [Screens F](superpowers/plans/2026-11-22-v2-p7-screens-f.md) (branch `v2/p7-screens-f`). What the
  engine still owes the pack browser and the Tag Graph is Screens F's *API gaps* (a prefab's
  hierarchy or a script's code inside the archive; sizes of entries no appraisal has measured — a
  sound entry's audio is closed, below). A **model** entry (FBX, OBJ, GLB) is drawn from the archive before
  extraction, a prefab or script says why it has no picture, and a picture entry carries its
  archived `.meta`'s colour space (M40) — branch `v2/p7-pack-previews`,
  [its plan](superpowers/plans/2026-11-23-v2-p7-pack-previews.md), which also fixes five review
  findings in the pack code (extraction header check, Sync's gone locators, per-entry minting, a
  cancelled walk, heavy-work slots). **The Library's Folders view** (the view toggle's third
  stop) and the **virtualised list** are built — branch `v2/folders-view`,
  [its plan](superpowers/plans/2026-11-23-v2-folders-view.md) (`library_folders`, `query_assets`
  `folder`; still open: a contract state, waiting on the prototype to draw the view). **The 3D orbit viewport** (v1's `Viewer3D`) is rebuilt in
  Quick Look — branch `v2/orbit-viewport`,
  [its plan](superpowers/plans/2026-11-23-v2-orbit-viewport.md); still open from it: a
  material's shader ball in the viewport (no operation names a material's albedo) and an
  in-archive model entry in the pack browser (no mesh route for an entry).
- **P8:** MCP streamable HTTP is built end to end — the transport (`lodestash-mcp --http`,
  [its plan](superpowers/plans/2026-11-22-v2-p8-mcp-http.md)) and the app's side, Settings → MCP's
  switch, port and token running it as the app's child (branch `v2/p8-mcp-settings`,
  [its plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md)) — and the card's per-tool
  ALLOWED ACTIONS, one switch per agent tool, refused `tool_disabled` on every transport (branch
  `v2/p8-mcp-allowed`, [its plan](superpowers/plans/2026-11-22-v2-p8-mcp-allowed.md)). The `bones`
  and `color_space` facets are measured, stored (M39), served in `AssetStats` and drawn in the stat
  block (branch `v2/p8-bones-colorspace`,
  [its plan](superpowers/plans/2026-11-22-v2-p8-bones-colorspace.md)); a catalog measured before M39 catches up
  in the idle lane, models and pictures only; an extracted or in-pack picture's colour space is
  its pack entry's (M40, above). Packages' figures are keyed by pack id (same merge). The read
  model is SQL and the snapshot is gone (merged into `rewrite/v2` at 8b2833f); its plan's
  step 8 is built on branch `v2/p8-read-model-3`: the name key stored (M41, backfilled by the
  writer in quiet seconds), a Library page ordered and cut in SQL — about its own size at 100k
  assets — and its total a lower bound past 10,000 (`total_is_lower_bound`;
  [read-model plan](superpowers/plans/2026-11-22-v2-p8-read-model.md), *As built, step 8*).
- **The contract gate's steps 2 and 3** — a screenshot baseline and a side-by-side report — are not
  built (spec §10.4 *As built*).
- **Out of scope for v2** (spec §14): the Unity UPM plugin, Godot and Unreal.

## 6. Open owner decisions

| Question | Where it is written up |
|---|---|
| An Identify tier setting and GPU model sets | P7 API gaps plan |
| MCP over HTTP: browser origins; when to claim MCP 2026-07-28 | MCP HTTP plan, *Open questions* |
| MCP HTTP: a credential store on Linux/macOS | MCP settings plan, *Open questions* |

**Decided by the owner (2026-11-23):**

- **Byte consent is per modality and per destination**, `/v1` only growing: a new install
  releases nothing; an existing `mcp_bytes_enabled: true` carries over as visual + audio for one
  unnamed destination, flagged "carried over — review"; "remote" is the person's label, not a
  security boundary, and a destination so marked never gets audio; enforced by the engine on every
  agent byte path, fail closed; agents can neither read nor change it. *Built 2026-11-23*
  ([ADR-0032](decisions/ADR-0032-agent-destination-consent.md); the destination a request comes
  from cannot be established, so the most restrictive consent applies; the card section's drawing
  is the designer's, DEVIATIONS until then). Before the pilot, the person adds a destination for
  the host with Pictures consent — the switch alone no longer releases anything.

- **`rewrite/v2` merged into `main`** (2026-11-23), after the readiness review and a second
  opinion on the decisions above. **Before the first launch of the v2 build on the real profile**
  (the owner's steps — agents never touch the real profile): close Lodestash; copy the catalog
  folder (`%APPDATA%/Lodestash`: the catalog with its `-wal`/`-shm`) and `config.json` somewhere
  outside the app's backup rotation; keep the current v1 release exe aside; build with
  `bun run release`; make the first launch the window, so the one-way upgrade (v31 → v42, its
  `.v31.bak` kept permanently — DATA-MODEL §13) happens in view. Any MCP host registered as
  `lodestash-desktop --mcp` must be re-registered as `lodestash-mcp`.
- **A normal launch takes over a `--background` instance** — the review's option (c): on the
  person's own profile `--background` holds the single-instance lock under a windowless event
  loop; a normal launch wakes it through the OS's single-instance channel (never the API, a token
  or an MCP tool), and it opens its window, signs it in with a code it mints itself and stops its
  idle exit. *Built 2026-11-23* ([ADR-0034](decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md),
  [plan](superpowers/plans/2026-11-23-v2-policy-handoff.md); the fallback — drain, exit and resubmit — was not needed).
- **The vocabulary policy is upgrade-safe**: a config that predates `mcp_vocabulary_policy` is
  `open`, a new one `extend_with_approval`, decided once and written down; `add_tag` is held to
  it; Settings reads and sets it. *Built 2026-11-23*
  ([ADR-0033](decisions/ADR-0033-the-vocabulary-policy-is-decided-once.md); the control's drawing
  is the designer's, DEVIATIONS until then).
- **Hardening**: the app `lodestash-mcp` launches gets a cleared environment and a short
  allow-list (no inherited `ORT_DYLIB_PATH`, proxy, certificate or `PATH`), and the web's Approve
  ignores activation for a second after the window gains focus or becomes visible. *Built
  2026-11-23* ([plan](superpowers/plans/2026-11-23-v2-policy-handoff.md)).

- **Approximate totals are fine.** A Library page past some size may answer an approximate total
  ("1–100 of 100,000+"), so read-model step 8 (a stored name key) can make a page cost its own
  size ([read-model plan](superpowers/plans/2026-11-22-v2-p8-read-model.md)). *Built
  2026-11-23:* past 10,000 matches a page's total is a lower bound, drawn `10000+`.
- **MCP over HTTP stays on this machine (loopback only) for now.** Listening on a LAN — for a home
  lab or a local server — may become an option later; it would need TLS and stronger auth and is
  a future decision, not a flag.
- **An animation-only clip stays open** (it still cannot count as Identified). Direction for later:
  play the clip on an existing low-poly proxy model in the preview frame, so the clip can be
  seen and identified like a model.
- **A switched-off agent tool stays listed** in `tools/list` and is refused at the call with
  `tool_disabled` (as built), so an agent can say why it can't do something.
- **The Tags / AI toggle stays** (as the prototype draws it), with ADR-0007's failure fixes: an
  empty Tags result offers "✦ Ask AI for »query«" as its main action, and switching modes keeps
  each mode's results. [ADR-0029](decisions/ADR-0029-the-tags-ai-toggle-stays-with-escalation.md)
  supersedes ADR-0007.
- **The ONNX Runtime comes from NuGet** ([ADR-0030](decisions/ADR-0030-the-onnx-runtime-comes-from-nuget.md)) — Microsoft's `Microsoft.ML.OnnxRuntime` 1.22.x package
  from `api.nuget.org`, pinned by the registry's SHA-512 and each DLL's own digest, then
  extracted by the existing verify-and-install path (P8 plan, Task 4). Cost accepted: a ~121 MB
  download for a ~12 MB DLL. *Built 2026-11-23* (1.22.1, win-x64; other platforms stay manual —
  P8 plan, *As built*, "The ONNX Runtime from NuGet").
- **The MCP token is kept until ↻ Regenerate** (as built). Revisit only if MCP over HTTP ever
  listens beyond this machine (a home lab or local server), where per-start or shorter-lived
  tokens would matter more.
- **A crashed MCP HTTP server restarts by itself**: a few tries with a growing wait, then it stays
  off and the card shows the error until the person changes a setting. *Built 2026-11-23*: waits
  of 1, 2, 4, 8 and 16 s, tries back after 60 s up, `restarting` over `/v1`
  ([MCP settings plan](superpowers/plans/2026-11-22-v2-p8-mcp-settings.md), *As built*,
  "Automatic restart").

