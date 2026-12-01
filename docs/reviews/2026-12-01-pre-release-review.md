# Pre-release review — what would hurt a first-day user

> 2026-12-01, on `main` at `8e5d50b`. A read-only review ahead of R7 (the owner's clean-VM run and
> the first launch on the real v31 profile). Code and docs were read. Nothing was built, run or
> opened on real data. Every finding below is confirmed in the code. A claim in a doc or a card
> was not taken as evidence. Not a design spec: a finding that is picked up gets a card in
> [`../KANBAN.md`](../KANBAN.md), and the owning doc changes in the same commit.

## Verdict

**No blocker found in the code.** The v31 → v43 upgrade, the integrity check and restore, the
config upgrade, Delete, Remove and the uninstaller are fenced as their ADRs say. Four things
should be fixed or decided before publishing. Three of them are places where the user guide and
the changelog promise more than the code does, and one is a step R7 has to add. R7 itself
remains the release gate.

---

## Blocker

None.

## Should fix

### S1 — Undo import and Overwrite permanently destroy a copy the person has edited

- **Claim (USER-GUIDE):** "**Overwrite** … only ever replaces copies Lodestash itself put into the
  project" (`docs/USER-GUIDE.md:327`). Undo "removes the files that import copied" (`:353`).
  "Nothing is ever deleted permanently" (`:425`).
- **Evidence:**
  - `import_record` stores the path and the GUID, but no size and no hash
    (`crates/lodestash-core/src/catalog/mod.rs:2526`).
  - Undo deletes whatever regular file is now at the recorded path, with `std::fs::remove_file`,
    and then removes its `.meta` too (`crates/lodestash-engine/src/writer/mod.rs:3299`).
  - Overwrite admits any regular file at the recorded path that is outside the originals
    (`ops/projects.rs:382`–`450`, `ops/file_copy.rs:321`) and renames the new copy over it
    (`crates/lodestash-engine/src/ops/file_copy.rs:188`).
  - Export undo does the same in any folder (`writer/mod.rs:3159`).
  - The confirmation says only that the files "are removed from the project"
    (`web/src/screens/SettingsScreen.svelte:243`).
- **Impact:** Unity rewrites a `.mat` whenever it is edited, and the URP upgrader rewrites
  materials too. If the person tweaks an imported material or prefab, or later puts their own
  file at a name Lodestash once used, then ↩ undo or **Overwrite** erases that work without a trip
  to the Recycle Bin. The `.meta` with their import settings goes as well.
- **Fix:** record each written file's size and SHA-256 (or size plus mtime) on its import and
  export record. Undo and Overwrite should treat a file that no longer matches as `kept` / `left`,
  as they already do for a file inside an original. Send undo's removals through the existing
  `RecycleBin` seam rather than `remove_file`. The minimum for 1.0 is the recycle bin plus honest
  wording in the dialog and the guide.

### S2 — `add_tag` lets an agent write tags with no approval and no producer

- **Claim:** "Exports, imports and tag writes wait for your approval" (`CHANGELOG.md:54`).
  Until the Agent producer is set, "an agent cannot write or review tags"
  (`docs/USER-GUIDE.md:463`).
- **Evidence:**
  - `add_tag` is an `Agent, Write` operation, not `Gated`
    (`crates/lodestash-protocol/src/ops.rs:364`).
  - Under the `open` policy it goes straight to `Op::TagBatch`, written as `ai:legacy-agent`,
    and needs no configured producer (`crates/lodestash-engine/src/ops/tags.rs:155`–`182`).
  - A config saved before the vocabulary policy existed loads as `open`
    (`crates/lodestash-engine/src/config.rs:599`, `:638`). That is the owner's v1 profile, and it
    is what the Codex pilot will run on.
- **Impact:** an agent can add any term to any asset immediately. The documents that tell the
  person what agents can do say it cannot.
- **Fix:** gate `add_tag` (route it through `request_tag_batch`, producer required). If that is
  not done, correct the changelog and the guide, and suggest switching `add_tag` off in
  ALLOWED ACTIONS for the pilot.

### S3 — An agent's `identify_asset` can start a paid cloud run with no approval

- **Claim:** "While cloud tagging is on … nothing is sent unless you click a ✦ or **Identify**"
  (`docs/USER-GUIDE.md:264`).
- **Evidence:**
  - `identify_asset` is `Agent, Job` (`crates/lodestash-protocol/src/ops.rs:399`). It builds `AppraisePlan::kick` with the
    agent as origin (`writer/mod.rs:2536`–`2560`, `ops/mod.rs:605`).
  - A kick's tag stage uses the cloud tagger whenever one is configured
    (`appraise/tag.rs:82`–`100`).
  - Only the idle lane opts out (`writer/identify.rs:786`–`793`).
  - The person's own runs get a cost confirmation (`cloud_run_estimate`,
    `ops/identify.rs:349`). An agent's run does not.
  - The egress consent still holds (`appraise/cloud.rs:50`): pictures leave only if the person
    has allowed it.
- **Impact:** with cloud tagging on, an agent can bill the person's API key and send images on
  its own schedule. Each call is capped at `api_max_per_run`, but the calls can repeat.
  AI-PIPELINE:330 says agent kicks run every stage, so the code and that design agree; it is the
  guide that is wrong.
- **Fix:** give agent-origin kicks local taggers only. If cloud tagging for agents is wanted,
  gate it behind the approval prompt. Either way, make the guide say which.

### S4 — R7: a stale v1 launcher can write to the migrated catalog

- **Evidence:**
  - v1's `Catalog::open` has no newer-schema refusal (`git show v1-final:crates/lodestash-core/src/catalog/mod.rs`:
    no `SchemaTooNew`). v1's `--mcp` opens the catalog headless
    (`v1-final`, `lodestash-desktop` `lib.rs` line 2329).
  - HANDOFF §6 says to keep the v1 exe aside and to re-register hosts, but it does not say to
    remove the old registrations first.
- **Impact:** on the owner's machine, any MCP host still registered with `lodestash-desktop.exe
  --mcp`, or any shortcut to the v1 exe, will open the v43 catalog with v1 code and write to it
  (v1's drains and tag paths), alongside or after v2.
- **Fix (R7 pre-flight):** before the first v2 launch:
  1. Remove every host registration and shortcut that points at the v1 exe.
  2. Rename the kept-aside v1 exe, for example to `.exe.v1`, so nothing can launch it by accident.
  3. Add this to HANDOFF §6.

## Notes

- **N1 — Delete on a volume with no recycle bin is unproven on hardware.** The refusal depends
  on `trash` 5.4 skipping the item under `FOF_NO_UI | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING`
  (trash 5.4.0, `src/windows.rs` line 331) and being mapped to `NoBin` / `Failed`
  (`crates/lodestash-engine/src/recycle.rs:56`). In R7, delete a scratch file on a USB stick and
  on a network share, and check that it is still there afterwards.
- **N2 — Confirmed assets are re-tagged when a model changes.** The re-queue raises
  `tags_dirty` regardless of status (`crates/lodestash-core/src/catalog/requeue.rs:227`), and the
  tag queue does not skip `confirmed`. So a model update replaces the zero-shot tags the person
  checked, while the status still reads Confirmed. This does not happen on day one: v1 and v2
  record the same model ids (`appraise/embedders.rs:27`, `paths.rs:143`; v1 identical). It will
  happen at the first model update.
- **N3 — Disk use in Roaming AppData.** The catalog, the permanent `.v31.bak`, two v2-era
  migration backups and three daily copies all sit in `%APPDATA%` (`catalog/backup.rs:31`,
  `catalog/mod.rs:699`, `paths.rs:93`): up to about 7× the catalog, on a profile that may roam.
  The migration's `VACUUM INTO` needs free space equal to the catalog size. If it fails, the open
  is refused, which is safe (`catalog/mod.rs:825`).
- **N4 — Gemini-style keys are not redacted unless named.** `redact` recognises `sk-…` and keys
  that appear after a name (`crates/lodestash-log/src/lib.rs:216`). The default endpoint is
  Gemini (`openai.rs:20`), whose keys start with `AIza…`, and an endpoint's error body goes into
  `HTTP {code}: {snippet}` (`openai.rs:268`). Add the pattern, or scrub the configured key
  literally.
- **N5 — WebView2 install needs the network.** Tauri's default bootstrapper downloads it. On an
  offline machine without WebView2, the install fails. The guide's line at `USER-GUIDE.md:29`
  should say so.
- **N6 — The install folder is the data folder.** Both are `%LOCALAPPDATA%\Lodestash` (the
  guide's Install section; `paths.rs:28`). That is safe with Tauri's non-recursive `RMDir
  $INSTDIR` and the hook's tick-and-not-update guard (`nsis/hooks.nsh`, POSTUNINSTALL). R7 should
  confirm that an unticked uninstall, and an install over an existing one, both leave `thumbs\`,
  `workspace\` and `logs\` in place.
- **N7 — Deleting a collection is permanent.** It is not logged for undo
  (`catalog/collections.rs:163`). The dialog says "This cannot be undone"
  (`web/src/screens/CollectionsScreen.svelte:129`), which is honest. The changelog's "Nothing is ever deleted
  for good" refers to Remove and Delete only, and could say so.

---

## Checked and sound

- **The v31 → v43 path.**
  - Migrations 1–31 are byte-identical to `v1-final`'s, apart from one SQL comment in M17.
  - Steps 32–43 add columns, indexes and tables. The only rows they touch are zero vectors
    (M34), failure rows (M37) and `exact_tag` patterns (M38). No step touches tags,
    confirmations, collections, favourites or projects.
  - Each step runs in its own `BEGIN IMMEDIATE` transaction (`catalog/mod.rs:982`–`1024`).
- **Backups and the integrity check.**
  - `quick_check` runs before anything migrates or writes (`writer/mod.rs:1244`).
  - The `.v31.bak` is written whole or not at all (VACUUM INTO, then rename). Failing to write it
    fails the open (`catalog/mod.rs:825`–`877`).
  - The v1-era backup is never pruned (`:704`, `:724`), and the daily prune matches `.daily-`
    only (`backup.rs`, `prune_daily`).
  - A restore is the person's act, moves the damaged file aside, and puts back what it moved if
    a step fails (`backup.rs`, `restore_backup`; `writer/mod.rs:1345`).
- **The config upgrade.**
  - Compared with v1's `AppConfig`, v2 only adds fields, apart from the `WebPrefs` sort fields,
    which v2 ignores.
  - There is a struct-level `#[serde(default)]` (`config.rs:448`, `:199`), and
    `auto_identify` / `mcp_vocabulary_policy` / `agent_destinations` are each decided once.
  - The keychain service and user are the same as v1's (`secrets.rs:30`–`40`), so the API key
    carries over.
  - Data paths are the same as v1's.
- **The person's hand work.**
  - `promote_statuses` never touches `confirmed` (`catalog/mod.rs:2066`).
  - Tag writes replace only their own source (`catalog/tagbatch.rs:106`).
  - The re-queue raises flags only (`catalog/requeue.rs:197`).
  - A moved row absorbs only an `untouched` duplicate (`catalog/moves.rs:427`).
- **Delete.**
  - It is `Ui`-only (`crates/lodestash-protocol/src/ops.rs:508`) and goes to the recycle bin, never `remove_file`
    (`recycle.rs`).
  - Each path is re-resolved before the delete, must be under a known root, and an in-pack asset
    is refused (`writer/mod.rs:3797`).
  - The row is retired only after the file has actually gone.
- **Agents cannot do anything destructive.** No `Agent` operation deletes, removes, undoes,
  reclaims or approves (`crates/lodestash-protocol/src/ops.rs:323`–`438`). The `engine.json` bearer is always `Caller::Agent`;
  `Ui` needs the session cookie plus an `Origin` (`lodestash-api/src/auth.rs:100`–`145`).
- **Level 1.** Writes are fenced to resolve inside the project and outside originals, a new file
  never replaces an existing one, and each file is written to a temp name and renamed
  (`ops/file_copy.rs:6`–`18`). Undo keeps files inside library roots or the cache
  (`writer/mod.rs:3240`).
- **Reclaim** runs on the writer, refuses unless the engine is Ready or while an extraction runs,
  and logs what it removes (`storage.rs:300`).
- **The uninstaller.** It removes data only when the box is ticked and this is not an update,
  covers every credential including `CredEnumerateW` for the per-destination tokens
  (`nsis/hooks.nsh`), and checks that `lodestash-mcp` is not running before replacing or
  removing it. `mainBinaryName` keeps the MCP auto-launch name.
- **Privacy.**
  - Cloud egress is per modality, a loopback endpoint needs no consent, and audio never leaves
    (`egress.rs:167`).
  - Agent byte consent fails closed, uses the most restrictive consent when the destination is
    unknown, and a destination's own token gets that destination's consent alone (`egress.rs:198`).
  - Tokens are compared in constant time (`lodestash-mcp/src/http.rs:358`).
  - The MCP HTTP server binds `127.0.0.1` (`lodestash-mcp/src/http.rs:194`) and checks `Host`, then `Origin`, then
    the token (`:323`). The engine API binds loopback (`lodestash-api/src/lib.rs:190`) with the
    same checks.
  - The background lane never calls the cloud (`writer/identify.rs:786`).
  - Outbound HTTP is limited to model downloads and the configured taggers.
- **First run.** Every download is pinned: Hugging Face revisions plus SHA-256, and NuGet 1.22.1
  plus SHA-512 and each DLL's SHA-256 (`models.rs:23`, `:299`, `:338`, `:457`, `:556`). Nothing
  downloads unasked. With no Unity installed, there is simply no cache to find.
- **The guide's labels.** Every quoted label checked exists in `web/src`: 28 of 28.
