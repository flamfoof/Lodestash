<script lang="ts">
  import type { PackageRow, PackDirNode, PackEntries, PackEntry, PackEntryDependencies, Waveform as WaveAnswer } from "../../api/generated";
  import type { Playback } from "../../state/playback";
  import { AudioTransport, Button, Checkbox, EmptyState, SectionHeading, Spinner, Text, TextLink, Thumb, TreeRow, TypeMark, Waveform } from "../../ui";
  import { formatBytes, formatClock } from "../asset/present";
  import { plural, visibleFolders } from "../packages/packages";
  import { entryKey } from "../../state/player.svelte";
  import { audible, dependencyCount, drawnModel, entryColorSpace, entryGroups, entryKind, entryPlace, entryThird, kindOf, noPreviewReason, packLine, pageLine, previewable, previousOffset, type EntryRead } from "./unity";

  /**
   * The pack browser behind a Unity card's **Open →** (UI-SPEC §0.2, "browse/preview one package,
   * surgical per-asset extraction"): the pack's head — **← Libraries**, its mark, name, line and
   * archive path, **↻ Sync** and **Browse in Library →** — over three panes:
   * - a rail of the archive's folders (`package_entries`' `folders`, counting entries), with
   *   **All entries** on top; a folder narrows the list to what is at or under it;
   * - the entries of that folder (`package_entries`, a page at a time — `offset` / `next_offset`),
   *   under their folders, each with a tick, its type's mark (`media_type`), whether its bytes are
   *   already in the workspace, its size, and its length or dimensions where the engine knows them
   *   (PACK-DIRECTORY-NAV's third column); **Extract selected (N)** pulls the ticked ones
   *   (`extract_package_entries`, a job; the archive is only read) — ticks carry across folders
   *   and pages;
   * - the entry picked by its name: its picture before extraction where the engine draws one
   *   (`package_entry_preview`: image and texture entries, and an FBX / OBJ / GLB model drawn as a
   *   still), a sound's waveform (`package_entry_waveform`) over its transport — ▶ plays it out of
   *   the archive (`package_entry_audio`), as an extracted sound plays — else a line saying why there is none
   *   (a prefab, a script — `noPreviewReason`); a picture's import colour space in its line
   *   (`PackEntry.color_space`); **▶ Extract this file**;
   *   and **⇢ Add to project** with the count of what it needs from the archive
   *   (`package_entry_dependencies`) — disabled, saying why, while no project is active.
   *
   * It holds the ticks, which folders are collapsed and which entry is shown; the lists are the
   * engine's and every press an intent.
   */
  let {
    pack,
    tree = null,
    entries = null,
    folder = null,
    offset = 0,
    error = null,
    busy = false,
    previewOf,
    project = null,
    dependencies = null,
    wave = null,
    adding = false,
    playback = null,
    onplay,
    onseek,
    onshow,
    onaddtoproject,
    onback,
    onsync,
    onlibrary,
    onextract,
    onretry,
    onfolder,
    onpage,
  }: {
    pack: PackageRow;
    /** The whole archive's folders and entry count (`package_entries`, first page, no folder); null while being read. */
    tree?: { total: number; folders: readonly PackDirNode[] } | null;
    /** The page shown: `package_entries` of `folder` from `offset`; null while being read. */
    entries?: PackEntries | null;
    /** The folder the list is narrowed to; null is every entry. */
    folder?: string | null;
    offset?: number;
    error?: string | null;
    /** An extraction is being asked for: Extract waits. */
    busy?: boolean;
    /** Where an entry's picture is before extraction; null when the engine draws none for it. */
    previewOf?: (entry: PackEntry) => string | null;
    /** The active Unity project's name — where ⇢ Add to project imports; null while none is active. */
    project?: string | null;
    /** What the shown entry needs from the archive (`package_entry_dependencies`). */
    dependencies?: EntryRead<PackEntryDependencies> | null;
    /** The shown sound entry's waveform (`package_entry_waveform`). */
    wave?: EntryRead<WaveAnswer> | null;
    /** An ⇢ Add to project is being asked for: the button waits. */
    adding?: boolean;
    /** What is playing — `entryKey`'d for a pack entry; only the shown sound's state is drawn. */
    playback?: Playback | null;
    /** ▶ / ⏸ on the shown sound entry. */
    onplay?: (entry: PackEntry) => void;
    /** Move the shown sound entry's playback to `seconds`. */
    onseek?: (entry: PackEntry, seconds: number) => void;
    /** The entry the preview pane shows changed (null: it was closed) — the reads above follow it. */
    onshow?: (entry: PackEntry | null) => void;
    onaddtoproject?: (pack: PackageRow, entry: PackEntry) => void;
    onback?: () => void;
    onsync?: (pack: PackageRow) => void;
    onlibrary?: (pack: PackageRow) => void;
    onextract?: (pack: PackageRow, guids: string[]) => void;
    onretry?: () => void;
    onfolder?: (folder: string | null) => void;
    onpage?: (offset: number) => void;
  } = $props();

  let ticked = $state<Set<string>>(new Set());
  let collapsed = $state<Set<string>>(new Set());
  let shownEntry = $state<PackEntry | null>(null);
  /** The picture asked for could not be drawn (refused, or not a picture after all). */
  let previewFailed = $state(false);

  const groups = $derived(entries ? entryGroups(entries.entries) : []);
  const kind = $derived(kindOf(pack));
  const folders = $derived(tree ? visibleFolders(tree.folders, collapsed) : []);
  const extracted = $derived(entries ? entries.entries.filter((e) => e.extracted).length : 0);
  const paged = $derived(!!entries && (offset > 0 || entries.next_offset != null));
  const whole = $derived(!!entries && folder === null && !paged);
  /** The bar: the archive's size, and how much of what is listed is in the workspace already. */
  const barLine = $derived(
    [
      tree ? `${plural(tree.total, "entry", "entries")} in the archive` : null,
      !entries || entries.entries.length === 0 ? null : whole ? `${extracted} surgically extracted` : `${extracted} of the ${entries.entries.length} listed surgically extracted`,
    ]
      .filter(Boolean)
      .join(" · "),
  );
  // The entry shown, as the latest read of the page has it (a sync or an extraction changes it).
  const current = $derived(shownEntry ? (entries?.entries.find((e) => e.guid === shownEntry!.guid) ?? shownEntry) : null);
  const picture = $derived(current && previewable(current) ? (previewOf?.(current) ?? null) : null);
  // The reads for the shown entry — only when they are its own (an answer for the entry before is not drawn).
  const deps = $derived(current && dependencies?.guid === current.guid ? dependencies : null);
  const sound = $derived(current && audible(current) && wave?.guid === current.guid ? wave : null);
  const counted = $derived(deps?.data ? dependencyCount(deps.data) : null);
  /** The shown sound's own playback: someone else's sound playing is not its state. */
  const mine = $derived(current && playback?.id === entryKey(pack.id, current.guid) ? playback : null);
  /** The shown sound's length in seconds: its waveform's, else what appraisal measured. */
  const length = $derived(sound?.data?.duration_s ?? (current?.duration_ms != null ? current.duration_ms / 1000 : 0));
  const noProject = "No Unity project is active — connect one from the project chip in the top bar to add files to it.";

  function tick(guid: string, on: boolean) {
    const next = new Set(ticked);
    if (on) next.add(guid);
    else next.delete(guid);
    ticked = next;
  }

  function toggle(path: string) {
    const next = new Set(collapsed);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    collapsed = next;
  }

  function show(entry: PackEntry) {
    shownEntry = shownEntry?.guid === entry.guid ? null : entry;
    previewFailed = false;
    onshow?.(shownEntry);
  }

  function extract(guids: string[]) {
    const left = new Set(ticked);
    for (const g of guids) left.delete(g);
    ticked = left;
    onextract?.(pack, guids);
  }

  /** What the panel says where there is no picture (or no waveform yet). */
  function noPicture(entry: PackEntry): string {
    if (previewable(entry)) return previewFailed ? `The app could not draw this ${drawnModel(entry) ? "model" : "picture"} from the archive.` : "Drawing it from the archive…";
    if (audible(entry)) return sound?.error ? "The app could not draw this sound from the archive." : "Drawing its waveform from the archive…";
    if (entry.extracted && entry.media_type) return "No preview here — it is extracted: Browse in Library shows it.";
    return noPreviewReason(entry) ?? "No preview before extraction for this kind of file — extract it to see it.";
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
    <Text variant="label">{barLine}</Text>
    <Button variant="success" size="sm" disabled={busy || ticked.size === 0} onclick={() => extract([...ticked])} data-extract-selected>▶ Extract selected ({ticked.size})</Button>
  </div>

  <div class="panes">
    <nav class="rail" aria-label="Folders in {pack.name}" data-entry-tree>
      <SectionHeading text="FOLDERS" />
      {#if tree === null}
        {#if !error}<Spinner label="Reading the pack's folders" size="16" />{/if}
      {:else}
        <TreeRow label="All entries" icon="unitypackage" count={tree.total} current={folder === null} onclick={() => onfolder?.(null)} data-folder="" />
        {#each folders as f (f.path)}
          <TreeRow
            label={f.name}
            level={f.depth}
            icon={folder === f.path ? "folder-open" : "folder"}
            count={f.recursive}
            current={folder === f.path}
            expanded={f.has_children ? !collapsed.has(f.path) : undefined}
            ontoggle={() => toggle(f.path)}
            onclick={() => onfolder?.(f.path)}
            data-folder={f.path}
          />
        {/each}
      {/if}
    </nav>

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
              <div class="entry" data-entry={item.entry.guid} data-media={item.entry.media_type ?? ""}>
                <Checkbox label="Pick {item.name}" hideLabel checked={ticked.has(item.entry.guid)} onchange={(on) => tick(item.entry.guid, on)} />
                {#if item.kind}<TypeMark tone={item.kind.tone} label={item.kind.label} />{:else}<span class="unmarked" aria-hidden="true"></span>{/if}
                <TextLink tone={current?.guid === item.entry.guid ? "inherit" : "muted"} aria-pressed={current?.guid === item.entry.guid} onclick={() => show(item.entry)}>{item.name}</TextLink>
                <span class="fill"></span>
                {#if item.entry.extracted}<Text variant="note">extracted</Text>{/if}
                <span class="size"><Text variant="count">{item.size}</Text></span>
                <span class="third" data-entry-third={item.third || undefined}><Text variant="count">{item.third}</Text></span>
              </div>
            {/each}
          </div>
        {/each}
        {#if paged}
          <div class="pager" data-entry-pager>
            <Button variant="secondary" size="sm" disabled={offset === 0} onclick={() => onpage?.(previousOffset(offset))}>← Prev</Button>
            <Text variant="count">{pageLine(offset, entries.entries.length, entries.total)}</Text>
            <Button variant="secondary" size="sm" disabled={entries.next_offset == null} onclick={() => entries?.next_offset != null && onpage?.(entries.next_offset)}>Next →</Button>
          </div>
        {/if}
      {/if}
    </div>

    {#if current}
      {@const place = entryPlace(current)}
      {@const mark = entryKind(current)}
      {@const third = entryThird(current) || (sound?.data ? entryThird({ duration_ms: sound.data.duration_s * 1000 }) : "")}
      <aside class="preview" aria-label="Preview of {place.name}" data-entry-preview={current.guid}>
        <Thumb size="preview" src={picture && !previewFailed ? picture : null} tone={mark?.tone} onerrorcapture={() => (previewFailed = true)} data-entry-picture={picture && !previewFailed ? "" : undefined}>
          {#if sound?.data}
            <Waveform peaks={sound.data.peaks} data-entry-wave={sound.data.peaks.length} />
          {:else if !picture || previewFailed}<Text variant="hint">{noPicture(current)}</Text>{/if}
        </Thumb>
        {#if audible(current)}
          <AudioTransport
            name={place.name}
            playing={mine?.playing ?? false}
            position={mine?.position ?? 0}
            duration={length}
            time={formatClock}
            ontoggle={() => onplay?.(current)}
            onseek={(seconds) => onseek?.(current, seconds)}
            data-entry-play={current.guid}
          />
        {/if}
        <SectionHeading text={place.name} />
        <Text variant="code">{place.folder}</Text>
        <Text variant="note">{[mark?.label ?? "not catalogued", current.size_bytes == null ? null : formatBytes(current.size_bytes), third || null, entryColorSpace(current), current.extracted ? "extracted" : "in the archive only"].filter(Boolean).join(" · ")}</Text>
        {#if !current.extracted}
          <Button variant="success-line" size="sm" disabled={busy} onclick={() => extract([current.guid])}>▶ Extract this file</Button>
        {/if}
        <Button
          variant="success"
          size="block-sm"
          disabled={!project || adding}
          title={project ? `Import this file and what it needs from the archive into ${project}` : noProject}
          onclick={() => onaddtoproject?.(pack, current)}
          data-entry-add
        >
          ⇢ Add to project
        </Button>
        <div class="deps" data-entry-deps={current.guid}>
          {#if deps?.error}
            <span>What it needs from the archive could not be read: {deps.error}</span>
          {:else if counted?.none}
            <span data-entry-deps-count="0">Adds this file into {project ?? "the active Unity project"} — it needs nothing else from the archive.</span>
            {#each counted.notes as note (note)}<span class="caveat">{note}</span>{/each}
          {:else if counted}
            <span data-entry-deps-count={deps?.data?.entries.length}>Adds this file plus its <strong>{counted.count}</strong> (materials, textures, referenced meshes) into {project ?? "the active Unity project"} — resolved from the package's own dependency graph, so the rest of the archive stays put.</span>
            {#each counted.notes as note (note)}<span class="caveat">{note}</span>{/each}
          {:else}
            <span>Reading what it needs from the archive…</span>
          {/if}
          {#if !project}<span class="caveat" data-entry-no-project>{noProject}</span>{/if}
        </div>
      </aside>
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

  .panes {
    display: flex;
    flex: 1;
    gap: var(--space-16);
    min-height: 0;
  }

  .rail {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-2);
    width: var(--pack-rail-w);
    overflow-y: auto;
  }

  .list {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-10);
    min-width: 0;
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

  .unmarked {
    flex: none;
    width: var(--space-8);
  }

  .fill {
    flex: 1;
  }

  /* PACK-DIRECTORY-NAV §6's Size and third columns: right-aligned, so the figures line up. */
  .size,
  .third {
    flex: none;
    text-align: right;
  }

  .size {
    width: var(--pack-size-w);
  }

  .third {
    width: var(--pack-third-w);
  }

  .pager {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-12);
  }

  .preview {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-8);
    width: var(--pack-preview-w);
    overflow-y: auto;
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-24);
  }

  /* The prototype's note under ⇢ Add to project: a recessed box, 11 px, the count in bright bold. */
  .deps {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    padding: var(--space-10) var(--space-13);
    background: var(--ls-pane);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .deps strong {
    color: var(--ls-text);
  }

  .caveat {
    color: var(--ls-warning);
  }
</style>
