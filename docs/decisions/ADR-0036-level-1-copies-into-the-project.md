# ADR-0036 — Level 1: with no plugin polling, the engine copies an import into the project

- **Status:** accepted (owner away; the recommended option, 2026-11-30), card **V2-B1** —
  [plan](../superpowers/plans/2026-11-30-v2-level1-bridge.md). **Point 4's "No `.meta` is
  written" is superseded by [ADR-0040](ADR-0040-level-1-carries-each-files-meta.md)** (card R2):
  each new file now brings its own `.meta` when its GUID is free in the project. **Points 3 and 4
  are amended by [ADR-0046](ADR-0046-undo-and-overwrite-keep-what-you-changed.md)** (card R20): a record also keeps what was
  written (M44), an overwrite replaces only a copy still as written, and undo sends only such a
  copy to the recycle bin.
- **Supersedes:** the rule "the engine writes no file into a Unity project itself — the plugin
  does" ([tray conflict plan](../superpowers/plans/2026-11-30-v2-tray-conflict.md) §1,
  [undo fence plan](../superpowers/plans/2026-11-30-v2-undo-fence.md) §1)
- **Relates to:** [`UI-SPEC.md`](../UI-SPEC.md) §16.3 (bridge levels), §17 (the wizard's Bridge
  row); [`ENGINE-API.md`](../ENGINE-API.md) §5.1–§5.6; [`DATA-MODEL.md`](../DATA-MODEL.md) §9;
  [`MCP-AND-ENGINES.md`](../MCP-AND-ENGINES.md) §3; the non-destructive invariant
  ([ADR-0027](ADR-0027-remove-and-delete.md))

## Context

UI-SPEC §16.3 has always drawn two bridge levels: **Level 1**, a plain file copy with no plugin
("Lodestash copies files into the project; Unity imports on next editor focus"), and **Level 2**,
the Unity plugin draining the import queue. Only Level 2's server half was built, and the plugin
does not exist — so every import into a project waited in a queue nothing drains, and the tray's
running state said "waiting for the editor". The engine's only write into a project was batch
undo's delete; every other file there was the plugin's to write.

The spec leaves open *when* Level 1 applies. Registration cannot tell: the Connect wizard and the
plugin both call `register_project`, and both stamp `last_seen_at`.

## Decision

1. **The plugin's heartbeat is its queue poll.** `GET /v1/import-queue?project_id=` records, in
   memory, when that project's plugin last polled. An import into a project whose plugin polled
   within the last **60 s** (a long-poll answers within ~25 s) is **queued** for it (Level 2). Any
   other import — no plugin, or one gone quiet — is **copied** into the project by the engine
   (Level 1). Not persisted: after a restart every project is Level 1 until its plugin polls.
2. **Decided once, when the import is set going** — at once for the person, at approval for an
   agent. A queued import stays queued if the plugin then goes quiet (Stop ends it; importing
   again copies). A copy already running is never in the queue, so a plugin that appears during it
   is handed nothing; the next import is the plugin's.
3. **The engine may now write into a Unity project**, under the fence every engine write or delete
   there already holds to: the destination folder is made one level at a time and judged where it
   resolves before anything is made in it — inside the project, outside every library source root
   and the Unity Asset Store cache (`sandbox::inside_any`); a new file never replaces anything (it
   takes the next free name, Unity's way); an overwrite writes only over the copies
   `Engine::standing` admits; each file goes through a temp file renamed into place. Roots that
   cannot be read, or a project inside a library root, refuse the run whole.
4. **What it wrote is recorded exactly as an ack is** — one `import_record` batch, `unity_guid`
   `null` (Unity assigns it on import; GUID capture is Level 2's) — so the dup-guard, Overwrite /
   Skip existing, the tray clearing and batch undo apply unchanged. **No `.meta` is written**:
   Unity generates one per new file, and an overwritten copy keeps its own. *(Superseded by
   [ADR-0040](ADR-0040-level-1-carries-each-files-meta.md): a new file brings its own `.meta`
   unless its GUID is already in the project; the carried GUID is the record's `unity_guid`.)*
5. **The answer says which.** `ImportStarted.bridge` (`copy` | `plugin`) on both planes, and the
   import job's result carries `bridge` too.

## Consequences

- An import lands with no plugin at all — the tray's running line is the drawing's *copying*, and
  the wizard's Bridge row its "imports on editor focus — no plugin".
- The engine is now a writer into the person's project. The fence and the atomic write are what
  keep that non-destructive; a regression there writes into someone's project, so it is tested on
  links, junctions, unreadable roots and Stop.
- Materials keep their texture references only by name, not GUID: Unity mints fresh GUIDs for the
  copied files (already ENGINE-API §5.5's "GUIDs are reassigned per import"). Writing the pack's
  own `.meta` files would preserve them but risks GUID collisions in the project; not done.
  *(Superseded by [ADR-0040](ADR-0040-level-1-carries-each-files-meta.md), which carries them
  and checks each GUID against the project first.)*
- A project whose plugin polls only every few minutes flips to Level 1 between polls; the window
  is a constant (`PLUGIN_LIVE`), to revisit when the plugin exists.
- Tested: `crates/lodestash-engine/src/ops/tests_level1.rs`,
  `tests_pack_import.rs` `add_to_project_without_a_plugin_copies_the_extracted_closure`, the MCP
  parity test, and the app gate's import-run behaviour on the fixture project.
