# R5 — a 100k library measured; the catalog protected day to day

> 2026-12-01 · board card **R5** (Release lane, from `main` at `a7a7541`). The
> [release-readiness review](../../reviews/2026-11-30-release-readiness.md)'s Batch 5: **M12**, **S9**
> and **S2**. The owner was away and said to take the recommended option: each choice is recorded
> below.

## §1 M12 — the scale rehearsal at 100,000 assets

**Governing doc:** [`IDENTIFICATION-AND-SEARCH.md`](../../IDENTIFICATION-AND-SEARCH.md) §9 (new: the
numbers, the machine, the budgets).

**As built:** `crates/lodestash-engine/tests/scale_rehearsal.rs`, one `#[ignore]`d test (CI never
runs it). It writes 100k synthetic files into one temp dir (`LODESTASH_BENCH_DIR` names its parent;
this run used `G:/GameDev/lodestash-r5-bench`, deleted after), and drives the engine through its
public operations — never a real profile, no real model. Phases: scan; one ✦ Identify kick; the
idle lane with auto-identify on for five minutes; every vector written but the newest 4,000; two
kicks with an AI search every 250 ms — rebuild bound off, then on; a steady AI search; first
thumbnails; the integrity check and the daily copy on the resulting catalog. `read_model_bench.rs`
(the Library's reads) is unchanged and was not re-run: its numbers stand in the read-model plan,
and nothing here touches the read path.

**Choices:**

- **Stand-in embedders, 768 and 512 wide.** The width is what makes the snapshot the review's size;
  their microsecond cost isolates everything around inference. A real model's per-asset time adds
  to the appraisal rows and does not change the search rows.
- **Pre-embedding instead of a full appraisal.** A full first appraisal at 100k takes ~19.5 h on
  the idle lane (measured rate, extrapolated); the churn question needs a ~100k-vector snapshot
  *while* vectors are written, so the rehearsal writes 95k vectors directly (one transaction, the
  same rows `upsert_embedding` writes) and lets real kicks write the rest.
- **Budgets set:** an AI search's median at 100k ≤ **300 ms**, at rest and while appraisal writes.
  The other paths are recorded without a budget.

**Found:** the review's hypothesis held (42–49 snapshot rebuilds a minute while a kick wrote,
median 368–496 ms); a steady search is ~0.25 s; the first appraisal is slow by the idle lane's
design and a kick's per-unit progress count (58 ms per unit at 100k) — recorded, not changed here
(no card was touched; see the report).

## §2 S9 — the snapshot churn, bounded

**Governing docs:** `crates/lodestash-core/src/catalog/snapshots.rs` (module doc);
IDENTIFICATION-AND-SEARCH §9.

**As built:** `Catalog::bound_snapshot_rebuilds(every)` (and on `CatalogReader`) sets, per catalog
file, how often a model's snapshot may be rebuilt while its generation moves; a resident snapshot
younger than the bound is served though the generation moved, and the first query after it
rebuilds. The engine's two reading connections take `SNAPSHOT_REBUILD_EVERY` (10 s) when they open
(`ops::bounded_reader`). Default (no bound) is unchanged, so core's callers and tests see every write.

**Choices:**

- **A time bound on the engine's readers, not a flag from the writer.** The idle lane's model
  slices store their vectors after the pass that raised the "pump" flag has lowered it, so "is
  appraisal running" is not a fact the readers can trust; "the generation moved less than 10 s
  after the last rebuild" is. Every embedding write is an appraisal's, so the bound applies exactly
  while appraisal writes; a quiet catalog has nothing stale.
- **Staleness is the vectors only.** Eligibility is still read per query — proved by
  `a_rebuild_bound_serves_the_last_snapshot_until_it_has_passed` (core), which also proves the
  rebuild after the bound and the unbounded default.

**Before → after (100k, while a kick writes):** median 368–496 → 250–260 ms; p95 720–984 → 581–828
ms; 42–49 → 6 snapshot builds a minute. The high-water (~500 MB, two snapshots during a rebuild) is
unchanged: S9 makes it rarer, not smaller.

## §3 S2 — routine backups and the integrity check

**Governing docs:** [`DATA-MODEL.md`](../../DATA-MODEL.md) §13 "Routine backups and the integrity
check"; [ADR-0041](../../decisions/ADR-0041-daily-catalog-backups-and-an-integrity-check.md);
[`ENGINE-API.md`](../../ENGINE-API.md) §1, §2; [`UI-SPEC.md`](../../UI-SPEC.md) §0.0.

**As built:**

- `crates/lodestash-core/src/catalog/backup.rs`: `check_integrity` (`PRAGMA quick_check(10)`),
  `Catalog::take_daily_backup(now)` (`VACUUM INTO` a private partial, renamed to
  `<catalog>.daily-<UTC stamp>.bak`, newest 3 kept), `list_backups`, `newest_good_backup`,
  `restore_backup` (copy in, move the damaged file and its `-wal`/`-shm` aside, rename; each step
  undone if a later one fails).
- The writer (`writer/mod.rs`): the integrity check before `open_catalog` migrates anything; on
  damage, `Failed { code: "catalog_damaged" }` with `EngineReport.catalog_damaged` and a loop that
  refuses every command but `Op::RestoreCatalogBackup`, then reopens. The daily copy runs on the idle
  tick once the writer has had no command for 60 s, looking at most every 10 minutes
  (`DailyBackups`). The 100k rehearsal saw the engine take its own copy during the idle window.
- `restore_catalog_backup` — UI audience, `POST /v1/status/restore-catalog-backup`, answers the
  status; schema and `web/src/api/generated.ts` regenerated.
- The desktop window signs in to the UI on `catalog_damaged` (`window.rs`); the shell notice keeps a
  title for it as the fallback (`landing.rs`).
- The UI: `EngineScreen` offers the backup and asks with the destructive `ConfirmDialog`
  (`services.restoreBackup`).

**Drawn first:** the prototype gains the `Catalog damaged` screen and the restore confirm, stepped in
by the window event `ls-damaged` (PROVENANCE row 2026-12-01); contract states `damaged`,
`damaged+ask`; gallery specimens `#damaged`, `#damaged-ask`; screenshots in
`docs/design/screenshots/2026-12-01/`.

**Choices:**

- **Failed, not ready-with-a-notice.** A damaged file is not written: serving a library from it
  would let every write make the damage worse, and the migration backup would copy it. The cost is
  that the library is unavailable until the person restores (or closes the app to copy the file).
- **The newest good backup of either kind** is offered — a daily copy or a migration backup — each
  checked with the same `quick_check` before it is offered and again before it is restored.
- **Names carry the time** (`daily-YYYYMMDD-HHMMSS`, UTC) and rank the rotation, so a test can drive
  it with an injected clock and a copied file's modification time cannot reorder it.
- **The restore needs a writer with no catalog open**, so it is handled by the damaged loop before
  any connection opens; a restore asked of a healthy catalog is refused.

**Tests (temp dirs):** core `tests_backup.rs` — once a day at most, the newest three kept, v31 and
the other migration backups never pruned, a corrupted copy fails the check (and not-a-database),
the offer skips a damaged backup, the restore moves aside and brings in byte for byte, a bad name or
a damaged backup moves nothing; engine `tests_integrity.rs` — a corrupted catalog starts
`catalog_damaged` with the offer and is not written, the restore op opens the backup, a healthy
catalog is left alone and refuses a restore, no backup offers none.

## Not done

- The Asset Store cache's first sync and the thumbnail cache at its 2 GB cap (M12's other two rows)
  were not measured.
- The first appraisal's rate (idle lane ~1.5 vectors/s per space; a kick's per-unit backlog count)
  is recorded, not changed — it is outside S9 and no budget names it yet.
- The app gate (`--app`) does not drive a damaged catalog end to end; the gallery specimens measure
  the screen and its confirm, and the engine tests drive the restore.
