# v2 — the command palette and drag-in import

> 2026-11-23, branch `v2/palette-dropin` off `rewrite/v2` (540ff36). Found missing by the
> merge-readiness review ([`HANDOFF.md`](../../HANDOFF.md) §5): v1's Ctrl-K palette
> (`Palette.svelte`) and drag-in (`DropZone.svelte`) on `main` had no v2 counterpart. Behaviour is
> owned by [`UI-SPEC.md`](../../UI-SPEC.md) §0.4 and §0.6 and
> [`DESIGN-GUIDELINES.md`](../../DESIGN-GUIDELINES.md) §7 "Drag & drop"; the wire by
> [`ENGINE-API.md`](../../ENGINE-API.md) §1–§2. The prototype draws neither
> ([`DEVIATIONS.md`](../../design/DEVIATIONS.md) has a row for each).

## Goal

1. **Ctrl/Cmd-K command palette** — v1's feature set as far as the specs keep it: find an asset,
   go to a screen, change the Library's view; and what v2's architecture adds: the selection's
   asset actions through the one intent path (`features/asset/actions.ts`), tags, Settings' cards.
   Keyboard-first, accessible, closed by Escape, and inside the keymap's overlay stack.
2. **Drag-in import** — folders dropped on the window are added to the library per the specs:
   *"drop files/folders onto the window to add a source and ingest"* (DESIGN-GUIDELINES §7), with
   the full-window gold dashed overlay. Never moves, copies or modifies an original.

## Decisions

- **The palette is the app's, not a new architecture.** It talks only through what the app already
  has: `query_assets` through the resource cache for assets, the tag facet already read, each
  command's own owner. Asset actions are `actions.ts`'s `ACTIONS`, `whyNot` and `intentFor`; the
  palette never builds an intent. The keys are the app keymap's: `Mod+k` bound in the global scope
  `inInputs` (UI-SPEC §0.4 says the search box is where people press it), and the palette is a
  `Dialog`, so its blocking scope stops the global keys and a modal already open stops `Mod+k`.
- **How a dropped path reaches the engine.** The window is a browser of the engine's loopback
  server with no IPC (ADR-0021), and a DOM drop gives a page a `File` with no path. So the shell
  (`crates/lodestash-desktop/src/system.rs`, `hand_drops_to`) listens to the window's own
  `WindowEvent::DragDrop` and calls `Engine::drag_over` / `Engine::take_drop`. The engine keeps the
  paths (`ops/drops.rs`); the change feed tells **the UI session's stream only** a `drop` event,
  `{over, id}` — never a path, never to an agent. The UI reads the drop with `dropped_paths` and
  answers it with `answer_drop`. Both are `Ui` operations of the desktop seam: an engine with no
  shell attached answers `503` — so a window-less process under a `LODESTASH_*` override (the
  gate) has no drag-in, like it has no dialogs. Not agent-facing: the specs make drag-in a person's
  gesture, so no MCP tool (the 1:1 invariant is untouched).
- **What a drop means** — where the spec is silent, the conservative non-destructive choice:
  - *A question first.* The spec says "add a source and ingest"; it does not say without asking.
    A stray drop of a drive root would index it, so the drop is listed and **Add** is pressed.
  - *Only a folder that overlaps no library is added*, through `add_source`'s own scan (a job
    each, incremental, honouring exclusions; nothing copied). A folder that is a library, sits
    inside one or holds one is said and left alone — adding it would list assets twice. A file is
    not added and its folder is not guessed (v1's rule); a `.unitypackage` comes in through Unity
    Assets. The verdict is judged again when the person answers, not trusted from the listing.
  - A later drop replaces one not answered; an answer naming a replaced drop is `409` and adds
    nothing. At most 64 paths are kept; the rest are counted and never added.
- **No new dependency.** `tokio::sync::watch` (already in the engine's `tokio`) carries the drop
  signal to the feed; the Tauri event is the existing `tauri` crate's.

## Steps

1. Protocol: `DropVerdict`, `DroppedItem`, `DroppedSet`, `DropState`, `AnswerDropArgs`,
   `DropAnswer`; `dropped_paths` (GET, `Ui`, read) and `answer_drop` (POST, `Ui`, job); schema and
   `generated.ts` regenerated; the catalog test's lists.
2. Engine: `ops/drops.rs` — the drop state, `verdict` (path components, case-folded on Windows),
   the two operations behind `self.desktop()?`. Unit tests on real temp folders.
3. API: the feed's `drop` event for `Caller::Ui` (`events.rs`), first on connect when set.
4. Shell: `system::attach` hooks the window's drag-and-drop events when it has a window.
5. Web: the feed's `drop` handler → `services.drops`; `app/DropFlow.svelte` (overlay, question,
   follow each scan job); `features/palette/` (model, component); `LibraryApp` wiring, the
   sidebar's **Add source…** on the same folder-dialog path, Settings' card jumps.
6. Tests and gates; docs (UI-SPEC §0.6, §0.4, §19; ENGINE-API §1, §2, the feed; DESIGN-GUIDELINES §7;
   DEVIATIONS; KANBAN; HANDOFF §5).

## As built

- **Engine / API** (`crates/lodestash-engine/src/ops/drops.rs`, `crates/lodestash-api/src/events.rs`,
  `crates/lodestash-desktop/src/system.rs`). `dropped_paths` → `{over, drop: {id, items, more}}`;
  `answer_drop {id, add}` → `{jobs}`. Tested in `crates/lodestash-api/tests/drops.rs` on temp
  folders through HTTP as the person: no shell → `503` for both and a shell-less `take_drop` is
  ignored; every verdict (`add`, `library`, `inside`, `file`, `missing`, and an empty folder that
  is `add` but whose scan ends `error`); Add starts one scan per new folder and the libraries are
  exactly the new one plus the old; a second answer is `409`; **the dropped tree is byte-for-byte
  unchanged**; decline adds nothing; a replaced drop's id is refused; 70 paths keep 64 and count 6;
  an agent's bearer is refused both; the UI stream hears `{over, id}`, an agent's stream nothing, a
  late UI stream the pending drop first. `verdict` itself (`contains`, a `SyntyExtra` sibling that
  is not inside `Synty`, case on Windows) is unit-tested in `drops.rs`. `crates/lodestash-desktop/tests/serve.rs`
  checks `GET /v1/system/drop` is `503` from a window-less app under overrides.
- **Web.** `features/palette/palette.ts` (`buildCommands`, `listFor`, `score`, `bestIndex`,
  `assetCommand`), `CommandPalette.svelte`, `features/drops/drops.ts`, `app/DropFlow.svelte`,
  `services.drops` (`DropWatch`), the feed's `drop` listener. Vitest: the model
  (`palette.test.ts`, `drops.test.ts`) and the app on a scripted engine (`App.test.ts`, "the
  command palette", "drag-in") — Ctrl+K from the search box and focus back on Escape; "tras" →
  Trash; an asset found by the engine's search revealed and its detail read; a disabled action
  says why and runs nothing; Add to Favorites through the intent; blocked behind Remove's dialog;
  a tag filters the Library; a Settings jump focuses its card; drag-in asks nothing before a drop
  is announced, draws the overlay, lists verdicts, Add answers with `add: true`, Escape with
  `add: false`.
- **App gate** (`web/e2e/lib/app.mjs`): two palette behaviours on the real engine (open/close and
  focus, a screen by typing, stopped behind a dialog; an asset found by the engine's name search
  shown selected in the inspector and Add to Favorites stored), and a drag-in check: the gate's
  window-less app answers `dropped_paths` `503` and no page request reached the drop routes. **The
  gate cannot drag OS files** onto a window (it has none — `--serve`); the drop itself is covered at
  the engine/API level above.
- **Also:** the sidebar's **+ Add source…** did nothing in v2 (`LibraryApp` passed no handler); it
  now asks for a folder and adds it — the palette's "Add a folder to the library…" path.
- **Gates** (this branch, its own `CARGO_TARGET_DIR`): `cargo test --workspace` 937 passed, 0
  failed (930 before: + 5 API, + 2 engine); `cargo clippy --workspace --tests -- -D warnings` and
  `cargo fmt --check` clean; `protocol-schema --check` and `gen-api-types --check` match;
  `bun run web:check` 0 errors, 0 warnings; vitest 656 passed (60 files); `design:check` 27 states,
  `design:tokens` 0 problems; `gate.mjs --gallery` 545 checks, 0 failed; `gate.mjs --app` 500
  checks, 0 failed; `check-docs` 0 dead, `check-board` 0 stale.

## Not done

- Neither surface is drawn in the prototype; both are tokens-only builds listed in `DEVIATIONS.md`
  until the designer draws them.
- The palette does not search by meaning (AI) — the engine's name search only, as v1's did; the
  Library's AI mode is a command away.
- A dropped `.unitypackage` is not imported; a dropped file is not added via its folder. Both are
  said in the drop question.
- `/` (UI-SPEC §0.4: focus the search box) is still unbound in v2 — the palette offers it as a
  command; the key is a separate gap. *(Bound 2026-11-30, [designs 7](2026-11-30-v2-designs-7.md).)*
