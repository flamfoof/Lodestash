<script lang="ts">
  import type { CacheCandidate, DiscoveredPackage, PackageRow, PackDirNode, PackEntries, PackEntry, PackEntryDependencies, SourceRow, Waveform } from "../api/generated";
  import { plural } from "../features/packages/packages";
  import ImportPacks from "../features/unity/ImportPacks.svelte";
  import type { Playback } from "../state/playback";
  import PackBrowser from "../features/unity/PackBrowser.svelte";
  import { stateLine, unityCards, type EntryRead } from "../features/unity/unity";
  import { Button, EmptyState, ScreenHead, SectionCard, SettingRow, SourceCard, Spinner, Text } from "../ui";

  /**
   * Unity Assets (UI-SPEC §0.2, §19): `.unitypackage` archives that are each their own library,
   * indexed where they are. A card per pack added to the library (`pinned`) — its mark, name,
   * publisher · version, what it mostly holds, where its archive is, how many assets and bytes —
   * with **↻ Sync** and **Open →** (the pack's browser in this screen, `PackBrowser`: its entries
   * and surgical extraction, with **Browse in Library →**). **＋ Add Unity packages…** looks in a
   * folder for archives and lists what it found (`ImportPacks`).
   *
   * Under the cards: the Asset Store caches on this machine that are not a library yet (each can
   * become one), **↻ Sync cache**, and whether each cache library can be reached (**Check again**).
   *
   * It holds nothing: every list is the engine's and every press an intent. `syncBlocked` is why a
   * card's ↻ Sync waits (no operation re-reads one pack yet), said once under the cards.
   */
  let {
    packages,
    loading = false,
    failure = null,
    candidates = null,
    caches = [],
    syncBlocked,
    busy = { adding: false, syncing: false, checking: false, importing: false },
    discovered = null,
    browsing = null,
    onadd,
    onopen,
    onclosepack,
    onlibrary,
    onextract,
    onretryentries,
    onfolder,
    onpage,
    previewOf,
    onshowentry,
    onaddtoproject,
    onplayentry,
    onseekentry,
    onsync,
    onsynccache,
    onusecache,
    oncheck,
    onimport,
    oncloseimport,
    onretry,
  }: {
    packages: readonly PackageRow[];
    loading?: boolean;
    failure?: string | null;
    /** The caches found that are not a library yet; null while being looked for. */
    candidates?: readonly CacheCandidate[] | null;
    /** The libraries that are an Asset Store cache. */
    caches?: readonly SourceRow[];
    syncBlocked?: string;
    busy?: { adding: boolean; syncing: boolean; checking: boolean; importing: boolean };
    /** What a discovery found, for the dialog; null while there is nothing to choose from. */
    discovered?: { folder: string; found: readonly DiscoveredPackage[] } | null;
    /** The pack open in the browser (**Open →**) with its entries; null shows the cards. */
    browsing?: {
      pack: PackageRow;
      tree: { total: number; folders: readonly PackDirNode[] } | null;
      entries: PackEntries | null;
      folder: string | null;
      offset: number;
      error: string | null;
      busy: boolean;
      /** The active project's name (⇢ Add to project's destination); null while none is active. */
      project?: string | null;
      /** The shown entry's dependencies and, for a sound, its waveform — read by the app. */
      dependencies?: EntryRead<PackEntryDependencies> | null;
      wave?: EntryRead<Waveform> | null;
      /** An ⇢ Add to project is being asked for. */
      adding?: boolean;
      /** What is playing (a shown sound entry's ▶ plays it out of the archive). */
      playback?: Playback | null;
      /** A specimen's starting point: what is ticked and shown as the browser opens. */
      initial?: { ticked?: readonly string[]; shown?: PackEntry | null };
    } | null;
    /** ▶ / ⏸ on the browser's shown sound entry, and a move of its position. */
    onplayentry?: (entry: PackEntry) => void;
    onseekentry?: (entry: PackEntry, seconds: number) => void;
    onadd?: () => void;
    /** **Open →**: the pack's browser. */
    onopen?: (pack: PackageRow) => void;
    onclosepack?: () => void;
    /** The browser's **Browse in Library →**. */
    onlibrary?: (pack: PackageRow) => void;
    onextract?: (pack: PackageRow, guids: string[]) => void;
    onretryentries?: () => void;
    /** The browser's rail: narrow the list to a folder (null: every entry). */
    onfolder?: (folder: string | null) => void;
    /** The browser's page step: `package_entries` from this offset. */
    onpage?: (offset: number) => void;
    /** Where an entry's picture is before extraction (`package_entry_preview`); null where there is none. */
    previewOf?: (entry: PackEntry) => string | null;
    /** The browser's preview pane shows this entry now (null: closed). */
    onshowentry?: (entry: PackEntry | null) => void;
    /** The browser's **⇢ Add to project**: that entry, with what it needs from the archive. */
    onaddtoproject?: (pack: PackageRow, entry: PackEntry) => void;
    onsync?: (pack: PackageRow) => void;
    onsynccache?: () => void;
    onusecache?: (candidate: CacheCandidate) => void;
    oncheck?: () => void;
    onimport?: (folder: string, packs: DiscoveredPackage[]) => void;
    oncloseimport?: () => void;
    onretry?: () => void;
  } = $props();

  const cards = $derived(unityCards(packages));
</script>

<section class="screen" data-screen="unity" aria-label="Unity Assets" aria-busy={loading}>
  {#if browsing}
      <PackBrowser
        pack={browsing.pack}
        tree={browsing.tree}
        entries={browsing.entries}
        folder={browsing.folder}
        offset={browsing.offset}
        {previewOf}
        error={browsing.error}
        busy={browsing.busy}
        project={browsing.project ?? null}
        dependencies={browsing.dependencies ?? null}
        wave={browsing.wave ?? null}
        adding={browsing.adding ?? false}
        playback={browsing.playback ?? null}
        initial={browsing.initial}
        onplay={(entry) => onplayentry?.(entry)}
        onseek={(entry, seconds) => onseekentry?.(entry, seconds)}
        onshow={(entry) => onshowentry?.(entry)}
        onaddtoproject={(pack, entry) => onaddtoproject?.(pack, entry)}
        onback={() => onclosepack?.()}
        onsync={(pack) => onsync?.(pack)}
        onlibrary={(pack) => onlibrary?.(pack)}
        onextract={(pack, guids) => onextract?.(pack, guids)}
        onretry={() => onretryentries?.()}
        onfolder={(f) => onfolder?.(f)}
        onpage={(o) => onpage?.(o)}
      />
  {:else}
  <ScreenHead
    title="Unity Assets"
    subtitle=".unitypackage archives, indexed in place — nothing is unpacked until you preview or pull a file. Each package is its own library."
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
  >
    {#snippet end()}
      <Button variant="success" size="cta" mark="＋" disabled={busy.adding} onclick={() => onadd?.()} data-anchor="unity.add">Add Unity packages…</Button>
    {/snippet}
  </ScreenHead>
  <div class="body">
    {#if failure}
      <EmptyState icon="unitypackage" title="The packages could not be listed" line={failure}>
        {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
      </EmptyState>
    {:else if loading}
      <div class="waiting"><Spinner label="Loading packages" size="24" /></div>
    {:else if cards.length === 0}
      <EmptyState icon="unitypackage" title="No Unity packages imported yet." line="Add a folder of .unitypackage files — the Asset Store's download cache, or anywhere you keep them. Each becomes its own library.">
        {#snippet action()}<Button variant="success-line" disabled={busy.adding} onclick={() => onadd?.()}>＋ Add Unity packages…</Button>{/snippet}
      </EmptyState>
    {:else}
      <div class="grid" data-anchor="unity.grid">
        {#each cards as card, i (card.pack.id)}
          {@const first = i === 0}
          <SourceCard
            title={card.title}
            sub={card.sub}
            path={card.path}
            figures={card.figures}
            icon="unitypackage"
            kind={card.kind}
            data-unity={card.pack.id}
            attrs={first
              ? { card: "unity.card", mark: "unity.card.mark", title: "unity.card.name", sub: "unity.card.meta", kind: "unity.card.kind", path: "unity.card.path", figures: "unity.card.stats" }
              : i === 1
                ? { card: "unity.card.second" }
                : {}}
          >
            {#snippet actions()}
              <Button variant="outline-arcane" size="tile" disabled={syncBlocked !== undefined} title={syncBlocked ?? `Re-read ${card.title}`} aria-label="Sync {card.title}" onclick={() => onsync?.(card.pack)} data-anchor={first ? "unity.sync" : undefined}>↻ Sync</Button>
              <Button variant="success-line" size="tile-wide" aria-label="Open {card.title}" onclick={() => onopen?.(card.pack)} data-anchor={first ? "unity.open" : undefined}>Open →</Button>
            {/snippet}
          </SourceCard>
        {/each}
      </div>
      {#if syncBlocked}<p class="note" data-sync-blocked><Text variant="note">↻ Sync on a card: {syncBlocked}</Text></p>{/if}
    {/if}

    <SectionCard heading="ASSET STORE CACHE" description="Where Unity keeps the packages you have downloaded. A cache that is not a library yet can become one; Sync cache re-reads the cache libraries for new and changed packages." data-unity-cache="">
      {#snippet actions()}
        <Button variant="outline-arcane" size="sm" disabled={busy.syncing} onclick={() => onsynccache?.()}>↻ Sync cache</Button>
      {/snippet}
      <div class="rows">
        {#if candidates === null}
          <Spinner label="Looking for the Asset Store cache" size="16" />
        {:else}
          {#each candidates as candidate (candidate.path)}
            <SettingRow title={candidate.path} line="{plural(candidate.packs, 'package')} · not a library yet">
              {#snippet control()}<Button size="sm" onclick={() => onusecache?.(candidate)}>Use as a library</Button>{/snippet}
            </SettingRow>
          {:else}
            <Text variant="note">No Asset Store cache was found on this machine that is not a library already.</Text>
          {/each}
        {/if}
        {#each caches as source (source.id)}
          <SettingRow title={source.name} line="{source.root_path} · {plural(source.asset_count, 'asset')}">
            {#snippet control()}<span data-cache-state={source.state}><Text variant={source.state === "unavailable" ? "warning" : "note"}>{stateLine(source)}</Text></span>{/snippet}
          </SettingRow>
        {/each}
        {#if caches.length > 0}
          <div class="check"><Button size="sm" disabled={busy.checking} onclick={() => oncheck?.()}>Check again</Button></div>
        {/if}
      </div>
    </SectionCard>
  </div>
  {/if}
</section>

<ImportPacks
  folder={discovered?.folder ?? null}
  found={discovered?.found ?? []}
  busy={busy.importing}
  onadd={(packs) => discovered && onimport?.(discovered.folder, packs)}
  onclose={() => oncloseimport?.()}
/>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-14);
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-16);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--source-card-min), 1fr));
    align-content: start;
    gap: var(--space-14);
  }

  .note {
    margin: 0;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .check {
    display: flex;
    justify-content: flex-end;
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-32);
  }
</style>
