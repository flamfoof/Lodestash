<script lang="ts">
  import type { AssetRelinkVerdict, FolderRelinkVerdict, MissingFileRow, SourceExcludeRow, SourceRow } from "../../api/generated";
  import MissingFiles from "./MissingFiles.svelte";
  import { Button, Icon, Input, PillButton, SectionCard, SettingRow, Spinner, Switch, Text } from "../../ui";
  import { excludesChip, sourceDot, sourceMeta } from "./settings";

  /**
   * WATCHED SOURCES (UI-SPEC §11.1): a row per library source — its state dot, name, folder, what
   * it holds, its exclusions (a disclosure: the folders and files a scan skips, each removable, and
   * a field to add one) and the switch that pauses watching. **+ Add source** asks for a folder.
   * An unavailable source says so and offers **Relink…**; every source offers **Rescan**. A source
   * with files a scan could not find has an amber `N missing` chip opening them (`MissingFiles`).
   *
   * It holds which source's exclusions are open and what is typed there; every change is an intent.
   */
  let {
    sources,
    loading = false,
    failure = null,
    excludes = null,
    busy = [],
    onadd,
    onwatch,
    onopen,
    onexclude,
    onunexclude,
    onrescan,
    onrelink,
    relinkTypingFor = null,
    onrelinkpath,
    onretry,
    missing = null,
    onmissing,
    missingActions = {},
  }: {
    sources: readonly SourceRow[];
    loading?: boolean;
    failure?: string | null;
    /** The open source's exclusions: its id and the rows; null while none is open or read. */
    excludes?: { id: number; rows: readonly SourceExcludeRow[] | null } | null;
    busy?: readonly number[];
    onadd?: () => void;
    onwatch?: (source: SourceRow, on: boolean) => void;
    /** Open (or, with null, close) a source's exclusions. */
    onopen?: (source: SourceRow | null) => void;
    onexclude?: (source: SourceRow, kind: "folder" | "asset", value: string) => void;
    onunexclude?: (source: SourceRow, row: SourceExcludeRow) => void;
    onrescan?: (source: SourceRow) => void;
    onrelink?: (source: SourceRow) => void;
    /** The library whose new folder is being typed — the app has no folder dialog (`503`). */
    relinkTypingFor?: number | null;
    /** The folder typed for a library's relink: its count is asked for before anything moves. */
    onrelinkpath?: (source: SourceRow, path: string) => void;
    onretry?: () => void;
    /** The open source's missing files: its id, the rows, and a verdict waiting; null while none is open. */
    missing?: {
      id: number;
      rows: readonly MissingFileRow[] | null;
      total: number;
      judged: { asset_id: number; verdict: AssetRelinkVerdict } | null;
      typingFor: number | null;
      /** A verdict still being worked out (a large file being read). */
      waiting?: { asset_id: number; path: string; message: string } | null;
      /** Locate folder…'s flow (a folder of missing files, designs 12 §2). */
      folder?: {
        judged: { from: string; verdict: FolderRelinkVerdict } | null;
        typingFor: string | null;
        waiting: { from: string; path: string; message: string } | null;
      } | null;
      busy: boolean;
    } | null;
    /** Open (or, with null, close) a source's missing files. */
    onmissing?: (source: SourceRow | null) => void;
    missingActions?: {
      onlocate?: (row: MissingFileRow) => void;
      onpath?: (row: MissingFileRow, path: string) => void;
      onrelink?: (row: MissingFileRow, verdict: AssetRelinkVerdict) => void;
      oncancel?: () => void;
      onlocatefolder?: (from: string) => void;
      onfolderpath?: (from: string, path: string) => void;
      onrelinkfolder?: (from: string) => void;
      onfoldercancel?: () => void;
    };
  } = $props();

  let draft = $state("");
  /** The library relink's typed folder. */
  let moved = $state("");

  function relinkTo(source: SourceRow) {
    const path = moved.trim();
    if (path) onrelinkpath?.(source, path);
  }
  const second = $derived(sources[1]?.id ?? null);
  const firstMissing = $derived(sources.find((s) => (s.missing ?? 0) > 0)?.id ?? null);
</script>

<SectionCard heading="WATCHED SOURCES" roomy headingAttrs={{ "data-anchor": "settings.card.heading" }} data-anchor="settings.card" data-settings="sources">
  {#snippet actions()}
    <PillButton tone="arcane" size="action" onclick={() => onadd?.()} data-anchor="settings.add">+ Add source</PillButton>
  {/snippet}
  {#if failure}
    <Text variant="warning">{failure}</Text>
    {#if onretry}<Button size="sm" onclick={onretry}>Try again</Button>{/if}
  {:else if loading}
    <Spinner label="Loading sources" size="16" />
  {:else if sources.length === 0}
    <Text variant="empty">No source yet — add a folder that holds your assets.</Text>
  {:else}
    <div class="rows">
      {#each sources as source, i (source.id)}
        {@const first = i === 0}
        {@const open = excludes?.id === source.id}
        {@const waiting = busy.includes(source.id)}
        {@const chip = excludesChip(source)}
        {@const lost = missing?.id === source.id}
        <SettingRow
          title={source.name}
          line={source.root_path}
          mono
          dot={sourceDot(source)}
          titleId="source-{source.id}"
          attrs={first ? { row: "settings.source", main: "settings.source.main", dot: "settings.source.dot", title: "settings.source.name", line: "settings.source.path" } : {}}
        >
          {#snippet extra()}
            <span data-source-state={source.state}><Text variant="note" data-anchor={first ? "settings.source.meta" : undefined}>{sourceMeta(source)}</Text></span>
            {#if (source.missing ?? 0) > 0}
              <PillButton
                size="chip"
                tone="missing"
                pressed={lost}
                title="Files a scan could not find"
                aria-label="Missing files of {source.name}"
                onclick={() => onmissing?.(lost ? null : source)}
                data-anchor={source.id === firstMissing ? "missing.chip" : undefined}><span>{source.missing} missing</span><Icon name={lost ? "action-expand-open" : "action-expand-closed"} size="8" box="6" /></PillButton
              >
            {/if}
            <PillButton
              size="chip"
              tone={open ? "on" : chip.caution ? "caution" : "quiet"}
              pressed={open}
              title="Per-source blacklist"
              aria-label="Exclusions of {source.name}"
              onclick={() => onopen?.(open ? null : source)}
              data-anchor={source.id === second ? "settings.source.excludes" : undefined}><Icon name="action-exclude" size="16" box="15" bleed /><span>{chip.label}</span><Icon name={open ? "action-expand-open" : "action-expand-closed"} size="8" box="6" /></PillButton
            >
          {/snippet}
          {#snippet control()}
            <Switch checked={source.watch_enabled} labelledby="source-{source.id}" disabled={waiting} onchange={(on) => onwatch?.(source, on)} data-anchor={first ? "settings.source.switch" : undefined} />
          {/snippet}
          {#snippet below()}
            {#if source.state === "unavailable" || open}
              <div class="below">
                {#if source.state === "unavailable"}
                  <div class="line">
                    <Text variant="warning">This folder cannot be reached — its assets stay listed. Point the library at where it is now; nothing is re-scanned.</Text>
                    <Button size="sm" disabled={waiting} onclick={() => onrelink?.(source)}>Relink…</Button>
                  </div>
                  {#if relinkTypingFor === source.id}
                    <div class="line">
                      <Input label="Where {source.name} is now" hideLabel size="dense" mono fill placeholder="the library's folder, where it is now…" bind:value={moved} onkeydown={(e) => e.key === "Enter" && relinkTo(source)} data-relink-path={source.id} />
                      <Button size="sm" disabled={waiting || moved.trim() === ""} onclick={() => relinkTo(source)}>Count matches</Button>
                    </div>
                    <Text variant="note">The folder dialog is not available here — type the path of the folder the library is in now.</Text>
                  {/if}
                {/if}
                {#if open}
                  {#if excludes?.rows === null}
                    <Spinner label="Loading exclusions" size="12" />
                  {:else}
                    <div class="chips" aria-label="Excluded from {source.name}">
                      {#each excludes?.rows ?? [] as row (row.kind + row.value)}
                        <PillButton size="chip" tone="caution" aria-label="Stop excluding {row.value}" onclick={() => onunexclude?.(source, row)}>{row.kind === "folder" ? "▤" : "◆"} {row.value} ✕</PillButton>
                      {:else}
                        <Text variant="note">Nothing is excluded: every folder under it is scanned.</Text>
                      {/each}
                    </div>
                  {/if}
                  <div class="line">
                    <Input label="A folder or file to exclude" hideLabel size="dense" placeholder="a path under the source, or a file name…" bind:value={draft} />
                    <Button size="sm" disabled={draft.trim() === ""} onclick={() => { onexclude?.(source, "folder", draft.trim()); draft = ""; }}>⊘ folder</Button>
                    <Button size="sm" disabled={draft.trim() === ""} onclick={() => { onexclude?.(source, "asset", draft.trim()); draft = ""; }}>⊘ asset</Button>
                    <span class="grow"></span>
                    <Button size="sm" disabled={waiting} onclick={() => onrescan?.(source)}>Rescan</Button>
                  </div>
                {/if}
              </div>
            {/if}
            <!-- The missing files' panel is the row's own width, under whatever else is open. -->
            {#if lost && missing}
              <MissingFiles rows={missing.rows} total={missing.total} judged={missing.judged} typingFor={missing.typingFor} waiting={missing.waiting ?? null} folder={missing.folder ?? null} busy={missing.busy || waiting} {...missingActions} />
            {/if}
          {/snippet}
        </SettingRow>
      {/each}
    </div>
  {/if}
</SectionCard>

<style>
  /* Layout only. */
  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .below {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    padding: 0 var(--space-12) var(--space-9);
  }

  .line,
  .chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }

  .grow {
    flex: 1;
  }
</style>
