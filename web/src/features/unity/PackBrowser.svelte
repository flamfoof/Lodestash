<script lang="ts">
  import type { PackageRow, PackEntries } from "../../api/generated";
  import { Button, Checkbox, EmptyState, SectionHeading, Spinner, Text, TypeMark } from "../../ui";
  import { plural } from "../packages/packages";
  import { entryGroups, kindOf, packLine } from "./unity";

  /**
   * The pack browser behind a Unity card's **Open →** (UI-SPEC §0.2, "browse/preview one package,
   * surgical per-asset extraction"): the pack's head — **← Libraries**, its mark, name, line and
   * archive path, **↻ Sync** and **Browse in Library →** — over its archive's entries
   * (`package_entries`) under their folders, a tick per entry, and **Extract selected (N)**, which
   * pulls only those into the workspace (`extract_package_entries`, a job; the archive is only
   * read). An entry whose bytes are already in the workspace says so.
   *
   * It holds which entries are ticked; the list is the engine's and every press an intent.
   */
  let {
    pack,
    entries = null,
    error = null,
    busy = false,
    onback,
    onsync,
    onlibrary,
    onextract,
    onretry,
  }: {
    pack: PackageRow;
    /** `package_entries`' answer; null while being read. */
    entries?: PackEntries | null;
    error?: string | null;
    /** An extraction is being asked for: Extract waits. */
    busy?: boolean;
    onback?: () => void;
    onsync?: (pack: PackageRow) => void;
    onlibrary?: (pack: PackageRow) => void;
    onextract?: (pack: PackageRow, guids: string[]) => void;
    onretry?: () => void;
  } = $props();

  let ticked = $state<Set<string>>(new Set());
  const groups = $derived(entries ? entryGroups(entries.entries) : []);
  const kind = $derived(kindOf(pack));
  const extracted = $derived(entries ? entries.entries.filter((e) => e.extracted).length : 0);

  function tick(guid: string, on: boolean) {
    const next = new Set(ticked);
    if (on) next.add(guid);
    else next.delete(guid);
    ticked = next;
  }

  function extract() {
    const guids = [...ticked];
    ticked = new Set();
    onextract?.(pack, guids);
  }
</script>

<section class="browser" data-pack-browser={pack.id} aria-label="{pack.name} — its archive">
  <header class="head">
    <Button variant="secondary" size="sm" onclick={() => onback?.()}>← Libraries</Button>
    {#if kind}<TypeMark tone={kind.tone} label={kind.label} />{/if}
    <div class="who">
      <SectionHeading text={pack.name} />
      <Text variant="note">{packLine(pack)} · {pack.package_path}</Text>
    </div>
    <div class="end">
      <Text variant="count">{plural(pack.count, "asset")} · indexed in place</Text>
      <Button variant="outline-arcane" size="sm" aria-label="Sync {pack.name}" onclick={() => onsync?.(pack)}>↻ Sync</Button>
      <Button variant="gold-line" size="sm" onclick={() => onlibrary?.(pack)}>Browse in Library →</Button>
    </div>
  </header>

  <div class="bar">
    <Text variant="label">
      {#if entries}{plural(entries.total, "entry", "entries")} in the archive · {extracted} surgically extracted{#if entries.total > entries.entries.length} · the first {entries.entries.length} listed{/if}{/if}
    </Text>
    <Button variant="success" size="sm" disabled={busy || ticked.size === 0} onclick={extract} data-extract-selected>▶ Extract selected ({ticked.size})</Button>
  </div>

  <div class="list">
    {#if error}
      <EmptyState icon="unitypackage" title="The pack's entries could not be read" line={error}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    {:else if entries === null}
      <div class="waiting"><Spinner label="Reading the pack's entries" size="24" /></div>
    {:else if entries.entries.length === 0}
      <EmptyState icon="unitypackage" title="No entries recorded for this pack yet." line="↻ Sync reads its archive and records what it holds — read only; nothing in it is changed." />
    {:else}
      {#each groups as group (group.folder)}
        <div class="group" data-entry-folder={group.folder}>
          <Text variant="code">{group.folder}</Text>
          {#each group.items as item (item.entry.guid)}
            <div class="entry" data-entry={item.entry.guid}>
              <Checkbox label={item.name} checked={ticked.has(item.entry.guid)} onchange={(on) => tick(item.entry.guid, on)} />
              <span class="fill"></span>
              {#if item.entry.extracted}<Text variant="note">extracted</Text>{/if}
              <Text variant="count">{item.size}</Text>
            </div>
          {/each}
        </div>
      {/each}
    {/if}
  </div>
</section>

<style>
  /* Layout only. */
  .browser {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-12);
    min-height: 0;
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-12);
  }

  .who {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }

  .end {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-left: auto;
  }

  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-12);
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space-10);
    overflow-y: auto;
  }

  .group {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .entry {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding-left: var(--space-12);
  }

  .fill {
    flex: 1;
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-24);
  }
</style>
