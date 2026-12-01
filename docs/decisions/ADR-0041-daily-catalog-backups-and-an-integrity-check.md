# ADR-0041 — A daily catalog backup, an integrity check on open, and a restore the person asks for

- **Status:** accepted 2026-12-01 (owner away; the recommended option), card **R5** —
  [plan](../superpowers/plans/2026-12-01-r5-scale-safety.md)
- **Supersedes:** [`DATA-MODEL.md`](../DATA-MODEL.md) §13's policy that a catalog is copied only
  before a migration ("A new file and a current one are not backed up"); the start-up status codes
  in [`ENGINE-API.md`](../ENGINE-API.md) §1 gain `catalog_damaged`
- **Relates to:** [release-readiness review](../reviews/2026-11-30-release-readiness.md) S2 and §6
  ("Catalog corruption loses the person's hand work"); [ADR-0027](ADR-0027-remove-and-delete.md)
  (non-destructive: nothing is deleted for the person); [ADR-0024](ADR-0024-one-config-store.md)
  (a start-up problem is a status the person reads, not an empty library)

## Context

The catalog holds work no rescan recovers: tags, confirmations, collections, trait decisions. Its
only copies were the ones a migration takes, so a catalog that has been current for months had
none, and nothing ever asked SQLite whether the file was whole. A damaged file was opened,
migrated and written like a good one — the migration backup then copied the damage.

## Decision

1. **A daily copy.** At most once a day the engine's writer copies the catalog with `VACUUM INTO`
   to `<catalog>.daily-<YYYYMMDD-HHMMSS>.bak` (UTC) beside it, under DATA-MODEL §13's rules for
   migration backups: a private temporary name renamed into place (whole or absent), and pruning
   that is housekeeping (a failure is logged, never fatal). The **newest 3** are kept, ranked by
   the time in their name. The writer takes it only after a minute with no command, and looks at
   most every ten minutes; a failed copy is tried again at the next look.
2. **Migration backups are out of the daily rotation's reach.** It lists `<catalog>.daily-*`
   only, so it can never prune a `.v<N>.bak` — and the v1-era one (`LAST_V1_SCHEMA`, 31) stays
   permanent, as DATA-MODEL §13 has it.
3. **`PRAGMA quick_check` before the open.** The writer checks the file before anything migrates,
   backs up or writes it. Damage is what SQLite calls damage (rows other than `ok`, a corrupt or
   not-a-database error); a lock or a permission is not, and the open reports it as before.
4. **A damaged catalog is not opened.** The engine starts `failed` with the code
   **`catalog_damaged`**, and its status carries `catalog_damaged: { problems, backup }` — the
   newest backup beside the catalog, daily or migration, that passes the same check (or `null`).
   No read is served and no write is taken; the file is left exactly as found.
5. **The restore is the person's act**, a UI-only operation, `restore_catalog_backup { file }`,
   behind a destructive confirm on the engine screen: the backup (one of this catalog's, and
   checked again) is copied beside the catalog, the damaged file and its `-wal`/`-shm` are
   **moved aside** to `<catalog>.damaged-<stamp>` — never deleted — and the copy is renamed into
   place; a step that fails puts back what the earlier ones moved. The writer then opens the
   restored catalog (migrating it if the backup is older). It is refused while the catalog is not
   damaged. No agent operation can restore.
6. **The window shows it.** On `catalog_damaged` the desktop signs the window in to the UI (as for
   a ready engine) so the engine screen can offer the backup; the shell's own notice is the
   fallback when the UI cannot be served.

## Consequences

- Up to three copies of the catalog sit beside it (the 100k rehearsal's catalog is ~0.5 GB with
  ~95k vectors; a copy held the writer ~1.3 s — IDENTIFICATION-AND-SEARCH §9). A person who is
  short of disk space sees them in the data folder; the user guide's backup section names them.
- The integrity check adds a read of the whole file to every start: 0.2 s at 90 MB, 0.6–1.4 s at
  the rehearsal's 518 MB, while the window says *Lodestash is starting*.
- A restore loses whatever changed after the backup; the confirm says so, with the backup's time.
- The daily copy of a library that changes all day is at most a day old; a corruption found the
  morning after loses at most that day's hand work, not the library's.
- Copying a damaged file aside, rather than repairing it, leaves recovery of the lost day to a
  person with SQLite tools; Lodestash never attempts a repair.
