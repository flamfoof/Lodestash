# v2 — first-run onboarding, and relinking a missing file

> 2026-11-23, branch `v2/onboarding-relink` off `rewrite/v2` (f64e450; 90a04a0, the orbit
> viewport, merged in before the gates). Both were listed missing in v2 by
> [`HANDOFF.md`](../../HANDOFF.md) §5. Behaviour is owned by [`UI-SPEC.md`](../../UI-SPEC.md) §1
> (onboarding) and §11.1 (relink — the library's, and since this plan one file's); identity by
> [ADR-0025](../../decisions/ADR-0025-identity-follows-content.md) and
> [`DATA-MODEL.md`](../../DATA-MODEL.md) §6.1; the wire by [`ENGINE-API.md`](../../ENGINE-API.md)
> §2; pixels by the prototype's onboarding (its start screen), with differences in
> [`DEVIATIONS.md`](../../design/DEVIATIONS.md).

## Goal

1. **Onboarding** (UI-SPEC §1, the prototype's "Point it at your hoard"): on a first run — the
   engine's `skip_onboarding` false and no library in the catalog — add the first library (the
   folder dialog, or a typed path where the app has none: `pick_folder` answers `503` under any
   `LODESTASH_*` override), list the Unity Asset Store cache when it is detected, offer to connect
   a Unity project (the existing Connect wizard), say what appraisal runs locally and that the
   cloud is off (strictly opt-in, in Settings), and a way to skip. Never shown again once
   dismissed or once the catalog has a library; the state is the engine's Settings, not the
   browser's storage.
2. **Relink** where an asset's file is missing: point it at the file (or the folder it is in now)
   with the engine's verdict shown before anything is written — the same content hash is the
   same asset (ADR-0025); anything else is refused and said why. Nothing on disk moves.

## Decisions

- **Which flag.** `skip_onboarding` already exists in the engine's Settings (UI-SPEC §1, §11.7),
  so it is the state: dismissing writes `true`. The panel opens when it is `false` **and**
  `library_counts` lists no library, decided once per session when both have answered — a library
  added mid-flow does not close the panel, and one added in any earlier session keeps it shut.
  An answer that does not say `false` is not `false` (a scripted engine without the field opens
  nothing).
- **Nothing is written until ⌕ Scan.** Choosing a folder only lists it (`not scanned yet`, with a
  ✕). Scan is `add_source` per folder and `sync_unity_cache` for a detected cache — the existing
  operations, each a job; step 2 follows them (`services.follows`) and its bar is jobs ended over
  jobs started (UI-SPEC §1's narrowing: sources, not files).
- **The cloud is not offered in onboarding.** The panel says cloud tagging is off (or on, if
  Settings has it) and offers the one local switch, `auto_identify`. Turning the cloud on takes an
  endpoint, a key and a per-modality consent (ADR-0020) — Settings' job.
- **Connect is the wizard, not a copy.** `ProjectMenu` exposes `connectProject()` and its wizard's
  open state; the panel steps aside while the wizard is open and comes back after.
- **The prototype's checkbox becomes Skip.** Dismissing is for good, so "Don't show this next
  time" has nothing left to choose; **Skip setup** sits where it was, in its type and colour.
- **One file's relink is new engine work.** The engine had only the library's relink
  (`relink_preview` / `relink_source`, a root moved) and no way to list or address a missing file:
  a missing row is not drawn anywhere (`listing::IN_LIBRARY`). Added, `Ui` audience only (the
  MCP ↔ REST invariant covers the agent surface; a relink is the person's): `missing_files`,
  `relink_asset_preview`, `relink_asset`, and `SourceRow.missing`.
- **The verdict.** The engine resolves the place (a folder → the asset's file name in it),
  requires it inside the asset's **own** library (moves between libraries are not matched, §6.1
  "Limits"), hashes it with the crawler's BLAKE3, then the catalog judges: the recorded hash must
  equal it; a path held by another row is taken only from an **untouched duplicate** of the same
  bytes (`moves::untouched` and `people_touched`, the same test as a scan's step 6), whose row is
  removed; any other holder is refused. `relink_asset` judges again, and the writer judges the
  catalog's half once more inside its own transaction. Trade-off accepted: the file is read on the
  request thread (a preview of a multi-GB file is slow); the person chose one file.
- **Where it lives in the UI.** Settings → WATCHED SOURCES, where the library relink already is
  (UI-SPEC §11.1 says one place commits relinks): an amber `N missing` chip on the source's line
  opens its missing files, each with **Locate…** (`pick_file`; a typed path where the app has no
  dialog). Quick Look and the inspector are not touched (another branch owns them).
- **Fixtures.** `fixture-catalog --empty` (a first run: no library, the panel on, a folder of two
  files beside it) and `--missing-file` (a fifth library, `Moved files`: `Ember.png` catalogued with
  its real BLAKE3 and flagged missing, its bytes in `Moved/`, other bytes in `Ember_edited.png`).
  Both opt-in: the 19 the contract measures are unchanged.
- **No new dependency.** `blake3` (already a workspace and TECH-STACK dependency) is added as a
  dev-dependency of `lodestash-api`, so an HTTP test's catalogued asset is its file.

## Steps

1. Core: `catalog/relink.rs` — `missing_files`, `missing_file_counts`, `relink_subject`,
   `relink_judgement`, `relink_asset` (the read methods on `CatalogReader`); `tests_relink.rs`.
2. Protocol: `MissingFilesArgs`, `MissingFileRow`, `MissingFiles`, `AssetRelinkArgs`,
   `AssetRelinkVerdict`, `SourceRow.missing`; the three operations; schema and `generated.ts`.
3. Engine: `ops/bridge.rs` (`judge_relink` and the three), `Op::RelinkAsset`, `list_sources`'
   counts; the fixture flags; `lodestash-api/tests/bridge.rs` on real files.
4. Web: `features/onboarding/` (model, panel), `app/OnboardingFlow.svelte`, `Dialog` size
   `frame`, `Wordmark` size `lg`, the `--dialog-w-frame` token; `features/settings/MissingFiles.svelte`
   in `SourcesCard`, wired in `SettingsApp`. Vitest: the model and the app on a scripted engine.
5. Contract: anchors for the `onboarding` state (its 16), the contract re-extracted, a specimen
   (`gallery.html#onboarding`); the app gate measures the state on a third app on
   `--empty`, drives the flow, and drives a relink on a fourth on `--missing-file`.
6. Docs: UI-SPEC §1 (rewritten; its duplicated v1 block removed), §11.1, §11.7, §19; ENGINE-API
   §2; DATA-MODEL §6.1; design README; DEVIATIONS; KANBAN; HANDOFF §5.

## As built

- **Engine** (`crates/lodestash-core/src/catalog/relink.rs`,
  `crates/lodestash-engine/src/ops/bridge.rs` `judge_relink`, `writer` `Op::RelinkAsset`). Tested:
  the catalog's judgement and write on scans that leave rows missing (`tests_relink.rs`: two
  byte-identical tiles renamed together — the starred one takes its new place over, the untouched
  duplicate's row goes; a free path; other bytes, an unhashed asset, a holder with a star, a
  trashed holder — each writes nothing); over HTTP on real files
  (`a_missing_file_is_judged_then_relinked_to_the_same_bytes_only`: `missing_files`, every refusal
  at the preview and as `409` at the write with the same sentence, `not_missing`, the folder it
  moved to, the same asset at the new path, **every file's bytes unchanged**, `404` / `422`); and on
  the fixture (`with_a_missing_file_…`, `empty_is_a_first_run_…`).
- **Web.** The panel and its flow as above; Settings' missing files. Vitest: `onboarding.test.ts`
  (when it opens, the rows' order, paths compared as the engine does, the cloud line, the log and
  summary) and `App.test.ts` — "first-run onboarding" (no panel on a returning library; a folder
  listed, nothing written until Scan, the job followed to "Scan complete.", Open library writes
  `skip_onboarding: true`; a `503` dialog gives the path field, Skip adds nothing; the switch
  writes `auto_identify` only) and "Settings → missing files" (a different file's verdict offers
  no Relink; the same bytes' does, and only then is `relink_asset` called).
- **Contract gate.** `onboarding` measured in the gallery (16 of 16) and, for the first time, in the
  app: a third app on `fixture-catalog --empty`, the folder typed after `pick_folder`'s `503`, then
  measured (16 of 16, panel height and centre exempt by DEVIATIONS); the flow behaviour — Scan
  indexes the two files, Open library shows them, `skip_onboarding` is stored and a reload shows no
  panel, the folder's files unchanged. The relink behaviour on a fourth app (`--missing-file`):
  Settings lists `Ember.png`, the edited file is refused with its sentence and offers no Relink,
  the folder it moved to is `same`, Relink keeps asset 20 and draws it again, no file touched; both
  `pick_file` and `pick_folder` refused `503` and expected.
- **Also:** the read model's recordings (`tests/golden/read_model/`) moved for `list_sources`
  alone — the new `missing` field — and were re-recorded; UI-SPEC §1's v1 "Shipped 2026-08-28"
  block, which was in the file twice, is kept once, folded into the rewrite.
- **Gates** (this branch with `rewrite/v2` 90a04a0 merged, its own `CARGO_TARGET_DIR`):
  `cargo test --workspace` 945 passed, 0 failed; `cargo clippy --workspace --tests -- -D warnings`
  and `cargo fmt --all --check` clean; `protocol-schema --check` and `gen-api-types --check` match;
  `bun run web:check` 0 errors, 0 findings; vitest 703 passed (65 files); `scripts:test` 33
  passed; `design:tokens` 0 problems; `design:check` 27 states, 454 anchors; `gate.mjs --gallery`
  563 checks, 0 failed; `gate.mjs --app` 521 checks, 0 failed; `check-docs` 0 dead,
  `check-board` 0 stale.

## Not done

- ~~**A folder moved inside a library is not bulk-relinked by hand.** The spec has the library's
  relink (a moved root, built) and a scan follows a moved sub-folder by content; a person-chosen
  bulk relink of one sub-folder is not specified and not built.~~ *Specified and built 2026-11-30,
  [designs 12](2026-11-30-v2-designs-12.md) §2* (`relink_folder_preview`, `relink_folder`;
  Settings' **Locate folder…**).
- ~~**The Library does not show missing files.**~~ *Built 2026-11-23* by
  [unreachable files and pack audio](2026-11-23-v2-unreachable-audio.md): a missing file is listed,
  drawn as the `file unavailable` plate, and Quick Look's "This file isn't reachable" panel offers
  **Locate…** (this plan's relink); an unavailable library's assets get the same plate and panel.
- ~~**The library relink in Settings has no typed-path fallback.**~~ *Built 2026-11-23* (the same
  plan): on the folder dialog's `503` a field under the library takes the folder's path.
- ~~The file is hashed on the request thread.~~ *Since the same plan* the hash is heavy work
  (`Engine::heavy`), kept by the file's stamp.
- **The existing-index banner** of the prototype is not drawn (the panel never opens with a
  library).
- A relink is not undoable (as the library relink).
