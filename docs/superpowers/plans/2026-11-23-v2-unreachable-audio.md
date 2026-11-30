# v2 — unreachable files in the Library and Quick Look, and a pack sound before extraction

> 2026-11-23, branch `v2/unreachable-audio` off `rewrite/v2` (136ad05; 4391b68 — tag editor,
> collection picker, Find similar — merged in before the gates). Behaviour is owned by
> [`UI-SPEC.md`](../../UI-SPEC.md) §11.1 (unreachable files, missing files, the library relink),
> §14 (Quick Look) and §4 (the pack browser); the look by
> [`DESIGN-GUIDELINES.md`](../../DESIGN-GUIDELINES.md) "Unreachable file"; the wire by
> [`ENGINE-API.md`](../../ENGINE-API.md) §2–§3; identity by
> [ADR-0025](../../decisions/ADR-0025-identity-follows-content.md). The prototype draws none of
> this, so there is no contract state: differences are in [`DEVIATIONS.md`](../../design/DEVIATIONS.md)
> and the app gate checks the behaviour on real data.

## Goal

1. **Unreachable files in the Library and Quick Look** (§11.1): the card's `file unavailable`
   plate, Quick Look's "This file isn't reachable" panel, **Locate…** reusing the one-file relink
   ([onboarding-relink](2026-11-23-v2-onboarding-relink.md)) — verdict before any write, a typed
   path where `pick_file` answers `503`. Gated with `fixture-catalog --missing-file`.
2. **The relink preview off the request thread**: the candidate's hash under `Engine::heavy`
   (slots, deadline, `busy`), cached by path + size + mtime.
3. **A pack's sound entry played before extraction**: a `Ui` audio route streaming the entry's
   verified bytes, with `Range`, through `heavy`; the pane's ▶. The archive is only read.
4. Settings' whole-library relink gets the typed-path fallback on the folder dialog's `503`.

## Decisions

- **A missing file is a library row again.** `listing::IN_LIBRARY` dropped `af.missing = 0` for
  loose files, so a missing one is listed, counted, searched and in the Folders view, as §11.1 asks
  of an unavailable library's assets ("the catalog stays fully browsable"). The reads that are about
  files that exist keep to `PRESENT` (`af.missing = 0`): exact and near duplicates, and a rescan's
  skip list. *Trade-off:* "the library's rows" now include rows whose file is gone, so any future
  read that needs the bytes must ask `PRESENT` (or the summary's `unreachable`) itself. A pack row
  flagged missing stays out, as before. No migration.
- **`AssetSummary.unreachable`** (`{why, path, library, since}`, absent when reachable) is the
  catalog's knowledge — the missing mark, the library's checked state (`import_source.state`,
  checked once per root, §11.1) — never a stat per asset. `library_unavailable` covers a loose file
  and an in-pack asset (its archive) of an unavailable library; a pack's extracted copy is in the
  workspace and stays reachable. `since` is the library's `last_seen_at`; a missing *file* has no
  last-seen time recorded (none is said — no migration for it). An unreachable asset answers no
  `preview_url`, so no surface asks for a picture the engine cannot draw.
- **The hash is heavy work, kept by the file's stamp** (`bridge::RelinkHashes`, the last 32 by
  path, length and mtime). A hash that overruns the deadline answers `deadline_exceeded`, runs on,
  and publishes, so the retry — and the `relink_asset` that judges again — reads nothing. The UI
  says "Still reading that file" with **Check again** on `busy` / `deadline_exceeded`.
- **The audio route serves a cached copy.** A gzip stream cannot seek, so `Range` over the archive
  itself would re-inflate per request. `package_entry_audio` reads the payload once — 32 MiB
  declared at most, refused before the archive is opened; its tar header verified; a heavy slot —
  into the preview cache under the archive's stamp, and the byte route serves that file with
  `Range`, `ETag` and its extension's `Content-Type` (`media::mime_for`, now with AIFF and Opus).
  Nothing is extracted, nothing minted, the catalog not written.
- **One Locate flow.** `features/relink/locate.svelte.ts` (`Locator`) and `LocateSteps.svelte` run
  and draw Locate… for both Settings' missing files and Quick Look's panel; `SettingsApp` moved onto
  it. **Relink library…** in Quick Look goes to Settings → WATCHED SOURCES (§11.1: one place commits
  a library relink).
- **The pane's ▶ is the Library's transport** (`AudioTransport`), on the app's one `Player`
  (handed to `UnityApp`): `Playback.id` is an asset id or an entry key (`entryKey`), so one sound
  plays at a time across the app. Showing another entry, or closing the pane or the pack, stops an
  entry's sound.
- **The inert actions** are v2's `whyNot` pattern (native `disabled` + reason title), not
  DESIGN-GUIDELINES' `aria-disabled` + strike-through — recorded there. Over several targets an
  action is inert only when none of them can be reached (the import already skips the ones that
  cannot, §16.2); unstaging is always allowed.

## As built

- **Engine** — `crates/lodestash-core/src/catalog/listing.rs` (`IN_LIBRARY`, `PRESENT`,
  `LibraryRowFacts.{missing, source_state, source_last_seen_at}`);
  `crates/lodestash-engine/src/ops/library.rs` (`unreachable_of`); `ops/bridge.rs`
  (`RelinkHashes`, `relink_hash`); `ops/entries.rs` (`package_entry_audio`); protocol
  `Unreachable`, `AssetSummary.unreachable`, the `package_entry_audio` operation; schema and
  `generated.ts` regenerated; the read model's recordings re-recorded (the synthetic catalogs'
  missing files are now listed; nothing else moved).
- **Tests** — `ops/tests_unreachable.rs`: a missing file and an unavailable library's asset are
  listed and say why, counted, no `preview_url`; the relink hash past a 300 ms deadline answers
  `deadline_exceeded` while the Library and Settings answer at once (< 2 s), `busy` with both slots
  taken, the retry and the relink hash nothing again, a rewritten file is hashed afresh.
  `tests_pack_import.rs` `a_sound_entry_is_played_from_the_archive_within_bounds` (`busy`, the
  payload exactly, from the cache, 5 GiB declared `413`, a picture `404`, the archive unchanged,
  nothing extracted, a replaced archive `409`). `lodestash-api/tests/bytes.rs`: the route over HTTP —
  `audio/wav`, `Accept-Ranges`, `Range: bytes=-16` → `206`, a bearer `403`. The `--missing-file`
  fixture test now expects 20 assets with Ember unreachable, reachable after the relink.
- **Web** — `ui/Thumb` `unavailable` (the hatched plate), `AssetCard` / `AssetRow`, `actions.ts`
  (`unreachableLine`; play, reveal, open, stage, import, export, delete), `quicklook/Unreachable.svelte`,
  `QuickLook` (no picture, waveform or viewport for an unreachable asset; a typed path keeps the
  arrows), `LibraryScreen`'s `unreachable` prop, `LibraryApp` (the `Locator`, `toSettings`),
  `relink/`, `MissingFiles`, `SourcesCard` / `SettingsApp` (typed library folder → **Count
  matches** → the existing confirm), `PackBrowser` / `UnityScreen` / `UnityApp` (the transport),
  `state/player`, `api/media.entryAudio`. Vitest: `actions.test.ts` (the rules), `App.test.ts` — a
  missing file's plate, ⟡'s reason, Quick Look's Locate… with the `503`, a different file refused,
  Relink only on the same bytes, the plate gone after; an unavailable library's panel ("last there
  2 days ago") going to Settings; the typed library relink (count, then Relink); the pack sound's
  ▶ playing `/v1/packages/1/entries/g6/audio`.
- **App gate** — the `--missing-file` behaviour: listed with `unreachable` on the wire; Settings
  refuses the edited file and judges the folder `same` (cancelled, nothing written); the Library
  card's plate (no picture), ⟡ disabled with "the import would skip it"; ⤢ → the panel with the
  declared path; Locate… → `pick_file` `503` → typed edited file refused → folder `same` → Relink;
  the plate gone, the same count, `missing` 0, no file touched. Stone Cliffs' pane: ▶ answers
  `audio/*`, a `Range` of it `206` starting `RIFF`, Pause shown, the entry still not extracted.

### Checks

This branch with `rewrite/v2` 4391b68 merged, its own `CARGO_TARGET_DIR`:

`cargo test --workspace` 959 passed, 0 failed; `cargo clippy --workspace --tests -- -D warnings`
and `cargo fmt --all --check` clean; `protocol-schema --check` and `gen-api-types --check` match;
`bun run web:check` 0 errors, 0 findings; Vitest 751 passed (70 files); `scripts:test` 33 passed;
`design:tokens` 335 tokens, 0 problems; `design:check` 27 states, 454 anchors;
`gate.mjs --gallery` 563 checks, 0 failed; `gate.mjs --app` 525 checks, 0 failed; `check-docs` 0 dead,
`check-board` 0 stale.

## What remains

- **A last-seen time for a missing file.** Quick Look says when an unavailable library was last
  there; a scan does not record when it last saw one file (it would be a column — a migration).
  *(Closed 2026-11-30, [designs 10](2026-11-30-v2-designs-10.md) §4: the drawing states no time for a missing file — PROVENANCE
  2026-11-25, correction 2.)*
- **Inert actions as DESIGN-GUIDELINES draws them** (`aria-disabled`, focusable, struck through)
  — v2-wide, not only here.
- **The prototype drawing the plate and the panel**, so a contract state can measure them (two
  DEVIATIONS rows until then).
- **An in-pack asset of an unavailable library** gets the plate and **Relink library…**, but its
  archive may sit outside the library's folder (a pack is retargeted, not relinked) — Quick Look
  does not yet offer Retarget… there. *(2026-11-30, [designs 10](2026-11-30-v2-designs-10.md) §3:
  an in-pack asset whose archive is gone is `archive_missing` and Quick Look offers Retarget…; one
  of an unavailable library still says so first — once the library is back, an archive that lived
  elsewhere and is still missing reads as `archive_missing`.)*
- From before: ~~a hand bulk relink of one moved sub-folder~~ (built 2026-11-30,
  [designs 12](2026-11-30-v2-designs-12.md) §2); a relink is not undoable.
