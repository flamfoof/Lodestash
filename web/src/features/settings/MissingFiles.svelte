<script lang="ts">
  import type { AssetRelinkVerdict, FolderRelinkVerdict, MissingFileRow } from "../../api/generated";
  import { Button, FileWell, Spinner, SubPanel, Text } from "../../ui";
  import LocateSteps from "../relink/LocateSteps.svelte";
  import { missingGroups, type MissingFolder } from "./missing";

  /**
   * A library's missing files (UI-SPEC §11.1 "Missing files"): the assets a scan could not find,
   * each with **Locate…**. Choosing a file — or the folder it is in now — is judged by the engine
   * before anything is written (`relink_asset_preview`): the verdict is said under the row, and
   * only the same bytes offer **Relink** (identity follows content, ADR-0025). Where the app has
   * no file dialog the path is typed under the row instead (`LocateSteps`, which Quick Look's
   * unreachable panel shares). Nothing on disk is moved or changed.
   *
   * A folder holding two or more of them has a well of its own before its first file (designs 12
   * §2, `missingGroups`): **Locate folder…** — where that folder is now — then the engine's
   * verdict on every missing file under it (`relink_folder_preview`) and **Relink N files** in one
   * step (`relink_folder`), the rest left missing.
   *
   * Drawn as the prototype draws it (contract states `settings+missing`, `+locate`, `+verdict`,
   * `+refused`, `+folder`, `+folder+verdict`): a panel under the source's line, a well per file.
   *
   * It holds nothing; every choice is an intent.
   */
  let {
    rows,
    total,
    judged,
    typingFor,
    waiting = null,
    folder = null,
    busy = false,
    onlocate,
    onpath,
    onrelink,
    oncancel,
    onlocatefolder,
    onfolderpath,
    onrelinkfolder,
    onfoldercancel,
  }: {
    /** null while they are read. */
    rows: readonly MissingFileRow[] | null;
    total: number;
    /** The verdict on the file chosen for one row; null when none is waiting. */
    judged: { asset_id: number; verdict: AssetRelinkVerdict } | null;
    /** The row whose path is being typed (the app has no file dialog). */
    typingFor: number | null;
    /** A verdict still being worked out for one row (a large file being read). */
    waiting?: { asset_id: number; path: string; message: string } | null;
    /** Locate folder…'s flow: the verdict on a folder, the folder being typed, one still being read. */
    folder?: {
      judged: { from: string; verdict: FolderRelinkVerdict } | null;
      typingFor: string | null;
      waiting: { from: string; path: string; message: string } | null;
    } | null;
    busy?: boolean;
    onlocate?: (row: MissingFileRow) => void;
    onpath?: (row: MissingFileRow, path: string) => void;
    onrelink?: (row: MissingFileRow, verdict: AssetRelinkVerdict) => void;
    oncancel?: () => void;
    onlocatefolder?: (from: string) => void;
    onfolderpath?: (from: string, path: string) => void;
    onrelinkfolder?: (from: string) => void;
    onfoldercancel?: () => void;
  } = $props();

  const groups = $derived(rows === null ? [] : missingGroups(rows));
  const firstRow = $derived(rows?.[0]?.asset_id ?? null);
  const firstFolder = $derived(groups.find((g) => g.folder !== null)?.folder?.from ?? null);
  const files = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;
  const folderVerdict = (f: MissingFolder) => (folder?.judged?.from === f.from ? folder.judged.verdict : null);
  const folderWaiting = (f: MissingFolder) => (folder?.waiting?.from === f.from ? folder.waiting : null);
</script>

<SubPanel
  heading="MISSING FILES"
  note="· a scan could not find these"
  line="Point each at where it is now — the same bytes keep the asset, its tags and its history; a different file is refused. A file moved inside the library is also found by Rescan."
  headingAttrs={{ "data-anchor": "missing.heading" }}
  lineAttrs={{ "data-anchor": "missing.note" }}
  data-missing-files=""
  data-anchor="missing.panel"
>
  {#if rows === null}
    <Spinner label="Loading missing files" size="12" />
  {:else}
    <ul class="list" aria-label="Missing files">
      {#each groups as group (group.folder?.from ?? group.rows[0].asset_id)}
        {#if group.folder}
          {@const f = group.folder}
          {@const anchored = f.from === firstFolder}
          {@const verdict = folderVerdict(f)}
          {@const still = folderWaiting(f)}
          <FileWell
            name="{f.name}/"
            path="{f.from} · {f.count} missing files"
            attrs={anchored ? { name: "missing.folder.name", path: "missing.folder.line" } : {}}
            data-missing-folder={f.from}
            data-anchor={anchored ? "missing.folder" : undefined}
          >
            {#snippet action()}
              <Button size="line" disabled={busy} onclick={() => onlocatefolder?.(f.from)} data-anchor={anchored ? "missing.folder.locate" : undefined}>Locate folder…</Button>
            {/snippet}
            <LocateSteps
              name={f.name}
              folder
              anchor="missing.folder"
              {anchored}
              relinkLabel="Relink {files(verdict?.matched ?? 0)}"
              placeholder="the folder it is in now…"
              note="The folder dialog is not available here — type the path of the folder {f.name} is in now."
              typing={folder?.typingFor === f.from}
              {verdict}
              waiting={still?.message ?? null}
              {busy}
              onpath={(path) => onfolderpath?.(f.from, path)}
              onretry={() => still && onfolderpath?.(f.from, still.path)}
              onrelink={() => onrelinkfolder?.(f.from)}
              oncancel={() => onfoldercancel?.()}
            />
          </FileWell>
        {/if}
        {#each group.rows as row (row.asset_id)}
          {@const still = waiting?.asset_id === row.asset_id ? waiting : null}
          {@const first = row.asset_id === firstRow}
          <FileWell name={row.name} path={row.rel_path} attrs={first ? { name: "missing.file.name", path: "missing.file.path" } : {}} data-missing={row.asset_id} data-anchor={first ? "missing.file" : undefined}>
            {#snippet action()}
              <Button size="line" disabled={busy} onclick={() => onlocate?.(row)} data-anchor={first ? "missing.locate" : undefined}>Locate…</Button>
            {/snippet}
            <LocateSteps
              name={row.name}
              typing={typingFor === row.asset_id}
              verdict={judged?.asset_id === row.asset_id ? judged.verdict : null}
              waiting={still?.message ?? null}
              {busy}
              anchored={first}
              onpath={(path) => onpath?.(row, path)}
              onretry={() => still && onpath?.(row, still.path)}
              onrelink={(verdict) => onrelink?.(row, verdict)}
              oncancel={() => oncancel?.()}
            />
          </FileWell>
        {/each}
      {/each}
    </ul>
    {#if total > rows.length}<div class="more"><Text variant="explain">{rows.length} of {total} shown — relink these, and the rest follow.</Text></div>{/if}
  {/if}
</SubPanel>

<style>
  /* Layout only. */
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin: 0;
    padding: 0;
  }

  .more {
    margin-top: var(--space-6);
  }
</style>
