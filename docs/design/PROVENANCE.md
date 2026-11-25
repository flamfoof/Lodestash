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
| 2026-11-23 | **Duplicate review as a queue** (screen `Duplicate review`, its list `Duplicate groups`): the head's `n / N groups reviewed` and gold bar; the 280 px group list (↑ ↓ by keyboard, the focus ring inside the active row, decided rows dimmed with their outcome); the keeper against one member in the compare pane with the differ-is-gold table and `‹ 2 of 3 ›`; **Keep both · Merge tags · Remove duplicate** (was "Move duplicate to Trash"). Four sample groups (`dupGroups`), copies outside the 19 in `dupExtras`; `dupQueueVals`, `dqDecide`. Contract states `duplicates`, `duplicates+three`, `duplicates+done`; `trash` now steps through **Remove duplicate** | UI-SPEC §5; plan [designs 1](../superpowers/plans/2026-11-23-v2-designs-1.md) §1 |
| 2026-11-23 | **Compare** (screen `Compare`) in the inspector's column for two picks, and three or four through the bulk bar's **⇔ Compare N** (`compareVals`, `cmpOpen`); **SIMILAR IN YOUR HOARD** ranked as by embedding — a match % per row, *by look*, **⌕ Find similar →**, and the not-encoded line for an Unidentified asset. Contract states `library+compare`, `library+compare+4` | UI-SPEC §13; plan designs 1 §2 |
| 2026-11-23 | **MODEL CONTEXT PROTOCOL's lower half**: AGENT VOCABULARY (`mcp_vocabulary_policy`'s three stops) and FILE BYTES TO AGENTS (the master switch, the named local/remote destination, `visual_bytes` / `audio_bytes`, the carried-over notice with **Review →**). The sample profile (`settings.mcp.bytes`) is an upgraded one. Contract states `settings+mcp+review`, `settings+mcp+remote`, `settings+mcp+nobytes` | [ADR-0032](../decisions/ADR-0032-agent-destination-consent.md); ENGINE-API §8.2, §8.5; UI-SPEC §11.5; plan designs 1 §3 |
| 2026-11-23 | **The command palette** (screen `Command palette`; Ctrl/Cmd-K, ↑ ↓ Enter Esc in `onKey`; `overlayVals`, `palRows`) | UI-SPEC §0.6; plan designs 1 §4 |
| 2026-11-23 | **Drag-in**: the overlay (`Drop overlay`) and the question (`Add to your library`), on the window's drag events (`onDragIn`, `onDropIn`) | UI-SPEC §0.6; plan designs 1 §5 |
| 2026-11-23 | **The Folders view**: the view toggle's third stop 🗀, the tree (`Folder tree`), the breadcrumb (`Breadcrumb`) and tiles over the folder's cards; Backspace up a level (`folderVals`, `fPath`) | UI-SPEC §2 "Folders view"; plan designs 1 §6 |
| 2026-11-23 | **Edit tags…** (`Edit tags`) and **Add to collection…** (`Add to collection`) dialogs, opened from the inspector's TRAITS and COLLECTIONS headings and the bulk bar; tags shown as `namespace:value` (`tagNs`) | UI-SPEC §2 items 4a, 4b; plan designs 1 §7–§8 |
| 2026-11-23 | **Find similar** (`Find similar`): the Library's head and ranking against one asset (`simRank`, `simOf`), its not-encoded empty state with ✦ Identify now | UI-SPEC §2 item 8; plan designs 1 §9 |
| 2026-11-23 | **An unreachable file**: ui_frame_gold's `missing`; the card's hatched plate, the row's ✕, inert struck-through actions, Quick Look's panel (`Unreachable file`) | UI-SPEC §11.1, §14; DESIGN-GUIDELINES "Unreachable file"; plan designs 1 §10 |
| 2026-11-23 | **FILE BYTES TO AGENTS corrected to ADR-0032 as accepted** (a drawing error: the section was drawn while the ADR was proposed, and followed v1's rule that any change to the destination clears both consents): marking it ☁ Remote now withholds only audio — images are kept — and naming it clears nothing; either still answers the carried-over notice (`moveTo`). The destination's line reads *…Marked remote, it is never sent audio.* (was *…Changing it clears both consents below.*). `settings+mcp+remote` now draws images on and *An unnamed remote host may receive images.* in arcane; its screenshot, and the line in `settings_mcp_review.png` / `settings_mcp_nobytes.png`, re-rendered | [ADR-0032](../decisions/ADR-0032-agent-destination-consent.md) "How this differs from v1's"; plan [conform 2](../superpowers/plans/2026-11-23-v2-conform-2.md) §1 |
| 2026-11-25 | **The pack browser** behind a Unity card's Open → (screen `Pack browser`; `Pack folders`, `Pack entries`, `Pack entry`): the head ending in **Browse in Library →** (was the *Add to Library* toggle); the bar with **▶ Extract selected (N)**; the rail of the archive's folders (was *SURGICALLY EXTRACTED · N files*, the extracted files only); the entries a page at a time with tick, type diamond, `✓ extracted`, size and third column; the 300 px pane — picture, still, sound on the Library's transport, or the reason — with **▶ Extract this file**, **⇢ Add to project** and its note; ↻ Sync's toast in the app's words. A seeded sample archive per pack (`packArchive`, `packVals`, `packLooks`; `uPreview`, the prefab hierarchy, the code listing and the floating mark are gone). Contract states `unity+pack`, `unity+pack+model`, `unity+pack+image`, `unity+pack+sound`, `unity+pack+nopreview`, `unity+pack+synced` | UI-SPEC §4; plan [designs 2](../superpowers/plans/2026-11-25-v2-designs-2.md) §1 |
| 2026-11-25 | **First-run onboarding as built**: step 1 is a first run — the second row a folder chosen here (`not scanned yet`, ✕), no existing-index line, no *Don't show this next time*; **⌕ Scan N new sources**; the typed path where there is no folder dialog (`obTyping`, `obAddTyped`); the appraisal switch and its two lines, **+ Connect a Unity project…** (the panel steps aside for the wizard), **Skip setup**. Step 2: a job per source (`runScan`: the bar is sources finished, a mono line each, the last taking 6 s so the running state can be measured), the summary line, the arcane callout (amber with appraisal off), **Open library →** / **Watch progress** (was the amber line with *✦ Run identification now* / *Skip to Library*). Contract states `onboarding` (redrawn), `onboarding+typed`, `onboarding+scan`, `onboarding+done`, `onboarding+done+off` | UI-SPEC §1 (owner rule 2026-11-23, ADR-0008); plan designs 2 §2 |
| 2026-11-25 | **IDENTIFY PROFILE's LOCAL MODELS** under the tier cards (`modelRows`: a well per model, *installed* / *not downloaded*, **Download**, **Remove models…**) and **the destructive confirm** (screen `Confirm`: 440 px, Cancel focused, the danger answer an outline; `ask`). The sample has both models installed. Contract states `settings+models`, `settings+models+ask`, `settings+models+none` | DESIGN-GUIDELINES §7 (destructive confirms); plan designs 2 §3 |
| 2026-11-25 | **The Library's empty states** (ADR-0029): the block's mark, line width (640 px, centred) and action colours are bound; an empty Tags result offers **✦ Ask AI for »…«**; AI mode waits for Enter (*Press Enter to ask AI* — an AI result belongs to the text it was asked for, `aiAsked`, and the grid no longer shows unfiltered under a typed AI query); AI with no search model says why, with **Open Settings** (`noSearchModel`). **Find similar**: *needs a model* and *Nothing close*, and the inspector's *Nothing close in your hoard.* line (ambience_cave_loop is `apart`). Contract states `library+nomatch`, `library+ai+waiting`, `library+ai+nomodel`, `similar+nomodel`, `similar+none` | ADR-0029; UI-SPEC §0.1.2–3, §2 items 6 and 8; plan designs 2 §4–§5 |
| 2026-11-25 | **The drop with nothing to add**: after **Add 1 folder**, the same drop is all refusals and **Close — nothing to add** alone (`dropAdded`). Contract state `drop+none` | UI-SPEC §0.6; plan designs 2 §6 |
| 2026-11-25 | **Missing files in Settings** (screen `Missing files`): the `N missing` chip on a source's line, the panel, **Locate…**, the typed path with **Check**, and the verdict before **Relink** (`missingVals`, `mf`). Contract states `settings+missing`, `settings+missing+locate`, `settings+missing+verdict`, `settings+missing+refused` | UI-SPEC §11.1 "Missing files", [ADR-0025](../decisions/ADR-0025-identity-follows-content.md); plan designs 2 §7 |
| 2026-11-25 | **The Connect wizard's refused destination**: a destination outside `Assets/` turns the field's edge red, says why under it and dims **Connect project →** (`wizDestWhy`). Contract state `connect+refused` | UI-SPEC §17; plan designs 2 §8 |
| 2026-11-25 | **Three corrections found building the app to the 2026-11-23 drawings** (drawing errors, not decisions): (1) the tag editor's writable namespaces gain `color` — the engine's `HUMAN_NAMESPACES` has eight, the drawing listed seven (`writable`; `tags+refused`'s line is now the dialog's width); (2) a missing file states no time — *"…not found where the library last saw it."*, in Quick Look's panel and the card's tooltip (`qlMissingWhy`, `missingTip`; the sample's `missing.since` is gone): a scan does not record when it last saw a file, `Unreachable.since` is `null` for one; (3) the bulk bar wraps (`flex-wrap`, 6 px between rows; ✕ Clear on one line) — with ✎ Edit tags… and ⟡ Collection… it was wider than the pane beside a Compare column and ✕ Clear spilled out from under the column, cut off (`library+compare`'s grid starts 12 px lower, `library+compare+4` is unchanged) | ENGINE-API / `lodestash-core` `HUMAN_NAMESPACES`; ENGINE-API `Unreachable`; ADR-0009 (nothing in the frame overflows); plan [conform 3](../superpowers/plans/2026-11-25-v2-conform-3.md) |
| 2026-11-25 | **The Folders view's narrow fold** (screen `Folder tree overlay`): under 900 px of the view's own width — at 1440 px, with Compare's column open — the tree folds behind **▤ Folders** at the head of the breadcrumb and opens over the folder (`fTreeOpen`; `folderVals`' `narrow`). The wide tree's markup is unchanged. Contract states `library+folders+narrow`, `library+folders+narrow+open` | DESIGN-GUIDELINES §4; UI-SPEC §2 "Folders view"; plan designs 2 §10 |
| 2026-11-25 | **The confirm on a collection's ✕ and a trait's ✕** (they acted at once; `askVals`, one confirm for three questions), **a refused collection name** under the head's field (`newCollWhy`), and **Trash's row for an asset inside a package** — no Delete file…, the reason in its place (`packed`). Contract states `collections+ask`, `collections+refused`, `traits+ask`, `trash+packed` | DESIGN-GUIDELINES §7; UI-SPEC §6, §7, §9.1; [ADR-0027](../decisions/ADR-0027-remove-and-delete.md); plan designs 2 §11–§12 |
| 2026-11-25 | **The jobs dock** (screen `Jobs`): an extraction from a pack is a job with a row, a bar and **Stop**, not a toast (`startJob`, `stopJob`, `jobVals`; `pbExtract` starts one and marks each entry as its turn ends). Contract states `jobs`, `jobs+done`, `jobs+stopped` | UI-SPEC §18; DESIGN-GUIDELINES §7 "Jobs / progress"; plan designs 2 §13 |
| 2026-11-25 | **Traits' Mapping tab** (screens `Traits tabs`, `Mapping`, `Mapping rules`): the two-stop tab control hung at the head's end (the head's own box unchanged), the library switcher, RAW TAGS, the CATEGORY TREE with a chosen category's RULES, **Apply** (`mappingVals`; state `mapTab`, `map` — two sample libraries; the confirm gains *Delete this mapping library?* and *Delete this category?*). Contract states `traits+mapping`, `traits+mapping+rules` | UI-SPEC §9.2; plan designs 2 §14 |
| 2026-11-25 | **Identify as built**: the run's row with **⏸ Pause** / **▶ Resume** and **Stop** (`identifyPause`, `identifyStop`; `identifyPaused`); **a failed stage** — untitled_scan_08's `failsAt` is recorded as `failed` when it is appraised — said in the band under Identify's head with **Retry failed**, in the inspector's APPRAISAL PROBLEMS (screen `Appraisal problems`), and filtered by ⚑ APPRAISAL's **! stage failed** chip (`fFailed`, `retryFailed`), which shows only while something has failed. Contract states `identify+paused`, `identify+failed`, `library+inspector+failed`, `library+filters+failed` | UI-SPEC §3, §2 item 3; ADR-0008; [ADR-0028](../decisions/ADR-0028-a-failed-stage-is-recorded-not-finished.md); plan designs 2 §15 |

The 2026-11-25 rows add no token and retire six whose only instance they removed and which no
component reads (`--ls-on-sound`, `--ls-success-a30`, `--ls-success-a50`, `--ls-success-a7`,
`--ls-well`, `--dur-4000`; plan designs 2, *How it was done*).

Every value the 2026-11-19 rows draw was already in the prototype's vocabulary: no token was added
for them. Nor for the 2026-11-23 rows above, with two exceptions: the focus ring they draw
(`0 0 0 2px #FFD98A`, inside a row `inset`) is `--ring-focus` / `--ring-inset-focus`, until then
app-only; and two gradients got tokens — `--grad-hatch` (the unreachable plate, new) and
`--grad-success-fade` (an Identified asset's status rule, drawn before but first rendered in a
contract state here).

Result: `44539285bc48fd37` (was `f0e764b211948681` before the Mapping tab and Identify as built, `1fb922850fa8a894` before designs 2's third commit, `7e85c1561ecd4044` before the three corrections of conform 3, `7a3cef907b72378b` with the pack browser and onboarding alone, `aff12186fa921b04` before the 2026-11-25 drawings, `70a2dead1a0dffcc` before the FILE BYTES TO AGENTS correction, `fb114f9b81326448` before the 2026-11-23 drawings,
`ad7a2659abe13ede` after the 2026-11-19 design decisions, `aa58c48ec649d282` as merged). Checked
by re-extracting the contract — 90 states, 1027 anchors — and by looking at every new state, and
`trash` and `library+inspector`, rendered headless (`scripts/design/render-states.mjs`; the
pictures are in `screenshots/2026-11-23/` and `screenshots/2026-11-25/`).

## Re-importing

When the canvas changes, read the changed page(s) from the canvas, repeat the merge against the
recorded base, re-apply the repo edits above, re-render, update the hashes, and re-run the contract extractor
(spec §10.2–§10.3). A change that only one branch makes merges cleanly; a conflict is a design
decision to take in the canvas.
