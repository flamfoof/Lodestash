# Prototype provenance

`Lodestash Prototype.dc.html` and `support.js` in this folder are the visual authority
([ADR-0023](../decisions/ADR-0023-one-visual-authority-and-a-contract-gate.md)). This file
records where they came from, so a re-import can be checked and repeated.

## Sources

| Role | Where | SHA-256 (first 16, LF line endings) |
|---|---|---|
| Common base | repo `1321611:docs/design/Lodestash Prototype.dc.html` (2026-07-14 import) | `f1ea81b4165c3a8a` |
| Branch A — Favorites | repo `cc79e64` (2026-07-23); the canvas page `design_handoff_settings_and_library/Lodestash Prototype.dc.html` has the same byte size (274,880) | `9017ccab65d9bf16` |
| Branch B — Unity Assets, Unity import, Add source | canvas root page `Lodestash Prototype.dc.html`, version `1794867901-ee57`, exported 2026-11-16 | `db510f34c8ad45f8` |
| Runtime | canvas root `support.js`, same version | `5de6a1b840537ef0` |

Canvas: <https://claude.ai/artifact/R3t8jcVqrSz14THqSA9tJF> (exported from Claude Design project
`f1fd4bce-f7bc-4b33-b099-d74b78f31998`).

## Merge

`git merge-file` of A and B over the base produced one conflict: the `navDefs` array in the
component script. It resolves to the union in `FEATURES.md` order — Library, Favorites, Identify,
Collections, Packages, Unity Assets, Traits, Stats, Duplicates, Trash, Settings — keeping branch B's
Unity glyph (`this.unityMark(…)`).

Result: `aa58c48ec649d282` (before the repo edits below). Checked by rendering it headless with the canvas runtime and visiting
every nav destination; all eleven render their screen.

## Edits made in the repo

Changes drawn directly into `Lodestash Prototype.dc.html` here, not in the canvas. Each is an
owner decision the contract has to measure (ADR-0023: a decision lands as a prototype update or a
`DEVIATIONS.md` row). **A re-import must carry them over** — re-apply them to the merged result,
or take them into the canvas first — and the hash below is the file with them applied.

| Date | Edit | Decided in |
|---|---|---|
| 2026-11-19 | **◇ Materials** category tab between Models and Sounds (`catDefs`, `catColors`: the model violet, as `--ls-type-material`) | v2 plan, "Owner decisions (2026-11-19)" → Task D.1 |
| 2026-11-19 | **"+ hero-prop", "+ Dungeon tileset picks"**: `white-space:pre` on the inspector's quick-add and collection chips. The template always wrote "+ name"; as flex items the mark lost its trailing space | same |
| 2026-11-19 | **The collapsed inspector's edge tab** (`data-screen-label="Inspector tab"`): 25px + the hairline, `INSPECTOR` written vertically in the section-heading type over a `‹`, on Library, Favorites and Identify while nothing is selected. Pressing it reopens the last asset inspected (`lastSelId`, `reopenSel`) | same; UI-SPEC §13 |
| 2026-11-19 | **The empty staging tray**: with nothing staged, a `⟡ Staging` tab in the tray's corner (`showTrayTab`) that opens the tray on DESIGN-GUIDELINES §7's line, with **hide** in place of `clear` (`showTrayEmpty`, state `trayOpen`). Contract state `staging+empty` | same; UI-SPEC §16.2 |
| 2026-11-19 | **Trash: "Delete file…"** on every row, after ↩ Restore, in the danger outline (`onDelete` takes the row out and toasts), and the subtitle *"Removed from the library — files stay on disk. Restore any time, or delete the file to the Recycle Bin."* (was *"Removed from the catalog only — files stay on disk. Restore any time."*). Contract states `trash` (one row, reached through the duplicate review) and `trash+empty` | [ADR-0027](../decisions/ADR-0027-remove-and-delete.md); UI-SPEC §7; plan [P7 Screens A](../superpowers/plans/2026-11-19-v2-p7-screens-a.md) item 1 |

Every value these draw was already in the prototype's vocabulary: no token was added for them.

Result: `fb114f9b81326448` (was `ad7a2659abe13ede` after the 2026-11-19 design decisions, `aa58c48ec649d282`
as merged). Checked by re-extracting the contract — 23 states, 206 anchors — and by looking at
the `library`, `library+inspector`, `staging`, `staging+empty`, `trash` and `trash+empty` states
rendered headless.

## Re-importing

When the canvas changes, read the changed page(s) from the canvas, repeat the merge against the
recorded base, re-apply the repo edits above, re-render, update the hashes, and re-run the contract extractor
(spec §10.2–§10.3). A change that only one branch makes merges cleanly; a conflict is a design
decision to take in the canvas.
