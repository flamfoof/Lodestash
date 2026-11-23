<script lang="ts">
  import type { AssetRelinkVerdict, MissingFileRow } from "../../api/generated";
  import { Button, Spinner, Text } from "../../ui";
  import LocateSteps from "../relink/LocateSteps.svelte";

  /**
   * A library's missing files (UI-SPEC §11.1 "Missing files"): the assets a scan could not find,
   * each with **Locate…**. Choosing a file — or the folder it is in now — is judged by the engine
   * before anything is written (`relink_asset_preview`): the verdict is said under the row, and
   * only the same bytes offer **Relink** (identity follows content, ADR-0025). Where the app has
   * no file dialog the path is typed under the row instead (`LocateSteps`, which Quick Look's
   * unreachable panel shares). Nothing on disk is moved or changed.
   *
   * It holds nothing; every choice is an intent.
   */
  let {
    rows,
    total,
    judged,
    typingFor,
    waiting = null,
    busy = false,
    onlocate,
    onpath,
    onrelink,
    oncancel,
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
    busy?: boolean;
    onlocate?: (row: MissingFileRow) => void;
    onpath?: (row: MissingFileRow, path: string) => void;
    onrelink?: (row: MissingFileRow, verdict: AssetRelinkVerdict) => void;
    oncancel?: () => void;
  } = $props();
</script>

<div class="missing" data-missing-files="">
  <Text variant="note">A scan could not find these files. Point each at where it is now — the same bytes keep the asset, its tags and its history; a different file is refused. A file moved inside the library is also found by Rescan.</Text>
  {#if rows === null}
    <Spinner label="Loading missing files" size="12" />
  {:else}
    <ul class="list" aria-label="Missing files">
      {#each rows as row (row.asset_id)}
        {@const still = waiting?.asset_id === row.asset_id ? waiting : null}
        <li class="item" data-missing={row.asset_id}>
          <div class="line">
            <Text variant="label">{row.name}</Text>
            <Text variant="code">{row.rel_path}</Text>
            <span class="grow"></span>
            <Button size="sm" disabled={busy} onclick={() => onlocate?.(row)}>Locate…</Button>
          </div>
          <LocateSteps
            name={row.name}
            typing={typingFor === row.asset_id}
            verdict={judged?.asset_id === row.asset_id ? judged.verdict : null}
            waiting={still?.message ?? null}
            {busy}
            onpath={(path) => onpath?.(row, path)}
            onretry={() => still && onpath?.(row, still.path)}
            onrelink={(verdict) => onrelink?.(row, verdict)}
            oncancel={() => oncancel?.()}
          />
        </li>
      {/each}
    </ul>
    {#if total > rows.length}<Text variant="note">{rows.length} of {total} shown — relink these, and the rest follow.</Text>{/if}
  {/if}
</div>

<style>
  /* Layout only. */
  .missing,
  .list,
  .item {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }

  .list {
    margin: 0;
    padding: 0;
    list-style: none;
    gap: var(--space-10);
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }

  .grow {
    flex: 1;
  }
</style>
