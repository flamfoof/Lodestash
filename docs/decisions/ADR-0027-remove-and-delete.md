# ADR-0027 — Two ways out of the library: Remove and Delete

- **Status:** accepted (2026-11-19, owner decision); implementation in P3 Task 3.6 (engine, API)
  and the P7 Trash screen (UI) on branch `rewrite/v2`
- **Amends:** the *Non-destructive* invariant in [`CLAUDE.md`](../../CLAUDE.md);
  [`DATA-MODEL.md`](../DATA-MODEL.md) §9 ("Delete from disk is the one destructive exception");
  [`UI-SPEC.md`](../UI-SPEC.md) §7; [`DESIGN-GUIDELINES.md`](../DESIGN-GUIDELINES.md) "Trash & restore"
- **Relates to:** [ADR-0006](ADR-0006-redo-forward-payloads.md) (undo),
  [ADR-0021](ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md) (callers),
  [ADR-0025](ADR-0025-identity-follows-content.md) (identity)

## Context

Before this decision an asset could leave the library three ways, under four names: **Move to
Trash** (a soft delete, undoable), **Remove from library** (a soft delete plus a scan blacklist
entry, not undoable), and **Delete from disk** (`std::fs::remove_file` — permanent — then the row
retired). A deleted asset's row stayed in the Trash with a **Restore** that could only bring back
a row whose file no longer existed.

The owner's decision (2026-11-19): there are **two** actions, and the destructive one is
recoverable.

## Decision

| Verb in the UI | What it does | The file | How it comes back |
|---|---|---|---|
| **Remove** | The asset is no longer listed and no longer detected | untouched | **Restore**, on the Trash screen; or undo |
| **Delete** | The asset's file goes to the operating system's recycle bin | moved to the recycle bin | the OS recycle bin; the next scan finds it |

### Remove

- Catalog-only. The asset leaves search, counts, duplicate groups, collections and the staging
  tray, and appears on the **Trash** screen.
- **Not detected** means a scan of its source neither lists it again nor reports it: the removed
  row keeps its path, and a scan never creates a second row for that path. A removed file that is
  moved or renamed on disk is a new file to the library (the rule is by path; a rule by content
  would silently refuse a copy the person adds on purpose).
- Undoable, and restorable at any time: **Restore** returns the asset with its tags, favourite,
  rating and collection memberships.
- On the wire it is `trash_assets` / `restore_assets` (the asset goes to the Trash; the verb the
  person sees is Remove). The earlier non-undoable asset-level "Remove from library" is not offered
  as a third action.

### Delete

- Moves the file to the operating system's recycle bin (Windows Recycle Bin, macOS Trash, the
  freedesktop trash). **It never deletes permanently**: where the volume has no recycle bin, that
  file is refused with the reason, and nothing falls back to unlinking it.
- Every fence of DATA-MODEL §9 stays: a confirmation that names the count; only a path under one
  of the person's source roots; the path is resolved again in the turn that deletes and a moved
  file refuses the whole command; the row changes only after the file actually left.
- An asset that lives **inside a package or archive** has no file of its own and cannot be
  deleted — the answer says so and the UI offers Remove. The Unity Asset Store cache is therefore
  still never modified.
- A deleted asset is not in the library and **not in the Trash**: nothing in the app can bring it
  back, so the app does not offer to. Its row is kept, marked as file-deleted. When a scan finds
  the same content at the recorded path again (the file was put back from the recycle bin), the
  asset is live again with what it had; different content at that path is a new asset.
- Not undoable in the app, and undo is never a way around it (DATA-MODEL §9's `retire_assets`
  rule is unchanged).
- **Only the person can delete.** The operation's audience is `Ui`; there is no agent or MCP
  operation for it, and none may be added without a new decision.

### Where each is offered

Remove: the `Delete` key, the inspector, the bulk bar's overflow, the duplicate review. Delete:
the inspector's overflow and each row of the Trash screen ("Delete file…"), always through the
confirmation; `Shift+Delete` on a selection. The Trash screen's subtitle states both: removed
assets keep their files; deleting sends the file to the recycle bin.

## Consequences

- The invariant now reads: original files are never modified or moved **except** by the person's
  explicit Delete, which moves a file to the recycle bin.
- A new dependency, the `trash` crate (MIT), listed in `TECH-STACK.md` with this ADR as its reason.
- The engine reaches the recycle bin through a seam a test can replace: **no test may put a file
  in the real recycle bin.**
- Kept rows for deleted files cost a little space and keep a returning file's history. A catalog
  never forgets a deleted asset on its own; if that becomes a problem, a purge is a new decision.
- The old desktop's Settings danger flow uses the same engine operation until P5 deletes it, so
  it too stops deleting permanently.

## What this makes harder later

A permanent "shred" for sensitive files is now deliberately absent; adding one means a third verb
and a new ADR. Path-based "not detected" means a removed file that is reorganised on disk
reappears as new.
