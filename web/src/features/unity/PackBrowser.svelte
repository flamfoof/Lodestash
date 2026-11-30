<script lang="ts">
  import type { PackageRow, PackDirNode, PackEntries, PackEntry, PackEntryDependencies, PackEntryHierarchy, PackEntryText, Waveform as WaveAnswer } from "../../api/generated";
  import type { Playback } from "../../state/playback";
  import { ArchiveHead, AudioTransport, Button, EmptyState, EntryListing, EntryRow, FileFacts, NoteBox, PathHeading, PreviewStage, RailHeading, Spinner, StripBar, Text, TreeRow, Waveform } from "../../ui";
  import { formatBytes } from "../asset/present";
  import { visibleFolders } from "../packages/packages";
  import { entryKey } from "../../state/player.svelte";
  import { entrySource, type MeshSource, type ViewerStatus } from "../viewer3d/source";
  import { audible, barLine as barLineOf, dependencyCount, drawnModel, entryClock, entryColorSpace, entryGroups, entryKind, entryPlace, entryThird, hasHierarchy, headFigures, hierarchyListing, kindOf, listed, listingWait, measuredFolder, noPreviewReason, orbitableEntry, orbitCaption, pageLine, previewable, previousOffset, readableText, textListing, type EntryRead } from "./unity";

  /**
   * The pack browser behind a Unity card's **Open →** (UI-SPEC §4 "The pack browser", "browse/preview
   * one package, surgical per-asset extraction"), as the prototype draws it (contract states
   * `unity+pack`, `+model`, `+image`, `+sound`, `+nopreview`, `+synced`): the pack's head strip —
   * **← Libraries**, its mark, name, kind and archive path, its figures, **↻ Sync** and **Browse in
   * Library →** — a bar saying what the archive holds with **▶ Extract selected (N)**, over three panes:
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
   *   still — and orbited live over it, its one payload read out of the archive by the engine, never
   *   extracted: as the asset's mesh where the catalog holds the model as an asset (designs 11), else
   *   as the entry's own, untextured (`package_entry_mesh`, designs 14 §3)), a sound's waveform (`package_entry_waveform`) over its transport — ▶ plays it out of
   *   the archive (`package_entry_audio`), as an extracted sound plays — a prefab's hierarchy
   *   (`package_entry_hierarchy`) or a script's, shader's or text file's text (`package_entry_text`)
   *   listed in the stage's place, read only (designs 9; a refusal is said on the stage in a plain
   *   line) — else a line saying why there is none (`noPreviewReason`); a picture's import colour space in its line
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
    meshes = null,
    project = null,
    dependencies = null,
    wave = null,
    hierarchy = null,
    text = null,
    adding = false,
    notImportable = [],
    playback = null,
    initial,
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
    /**
     * Where a model entry's mesh is read to orbit it before extraction (designs 11): its asset's
     * `asset_mesh` / `asset_slot_texture`, pulled out of the archive by the engine. Null draws the
     * still alone.
     */
    meshes?: MeshSource | null;
    /** The active Unity project's name — where ⇢ Add to project imports; null while none is active. */
    project?: string | null;
    /** What the shown entry needs from the archive (`package_entry_dependencies`). */
    dependencies?: EntryRead<PackEntryDependencies> | null;
    /** The shown sound entry's waveform (`package_entry_waveform`). */
    wave?: EntryRead<WaveAnswer> | null;
    /** The shown prefab entry's hierarchy (`package_entry_hierarchy`). */
    hierarchy?: EntryRead<PackEntryHierarchy> | null;
    /** The shown script, shader or text entry's text (`package_entry_text`). */
    text?: EntryRead<PackEntryText> | null;
    /** An ⇢ Add to project is being asked for: the button waits. */
    adding?: boolean;
    /** GUIDs an ⇢ Add to project could not carry (`EntriesImported.not_importable_guids`): each
     * row says so. */
    notImportable?: readonly string[];
    /** What is playing — `entryKey`'d for a pack entry; only the shown sound's state is drawn. */
    playback?: Playback | null;
    /** What is ticked and shown as it opens (a specimen's starting point; the app opens with neither). */
    initial?: { ticked?: readonly string[]; shown?: PackEntry | null };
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

  // svelte-ignore state_referenced_locally
  let ticked = $state<Set<string>>(new Set(initial?.ticked ?? []));
  let collapsed = $state<Set<string>>(new Set());
  // svelte-ignore state_referenced_locally
  let shownEntry = $state<PackEntry | null>(initial?.shown ?? null);
  /** The picture asked for could not be drawn (refused, or not a picture after all). */
  let previewFailed = $state(false);

  const groups = $derived(entries ? entryGroups(entries.entries) : []);
  const kind = $derived(kindOf(pack));
  const folders = $derived(tree ? visibleFolders(tree.folders, collapsed) : []);
  const extracted = $derived(entries ? entries.entries.filter((e) => e.extracted).length : 0);
  const paged = $derived(!!entries && (offset > 0 || entries.next_offset != null));
  const whole = $derived(!!entries && folder === null && !paged);
  /** The bar: the archive's size, and how much of what is listed is in the workspace already. */
  const barLine = $derived(barLineOf(tree?.total ?? null, entries ? { listed: entries.entries.length, extracted, whole } : null));
  /** The rows the contract gate measures: the folder shown, and the largest folder that is not. */
  const measured = $derived(measuredFolder(folders, folder));
  const firstExtracted = $derived(entries?.entries.find((e) => e.extracted)?.guid ?? null);
  const skipped = $derived(new Set(notImportable));
  const firstSkipped = $derived(entries?.entries.find((e) => skipped.has(e.guid))?.guid ?? null);
  // The entry shown, as the latest read of the page has it (a sync or an extraction changes it).
  const current = $derived(shownEntry ? (entries?.entries.find((e) => e.guid === shownEntry!.guid) ?? shownEntry) : null);
  const picture = $derived(current && previewable(current) ? (previewOf?.(current) ?? null) : null);
  // The reads for the shown entry — only when they are its own (an answer for the entry before is not drawn).
  const deps = $derived(current && dependencies?.guid === current.guid ? dependencies : null);
  const sound = $derived(current && audible(current) && wave?.guid === current.guid ? wave : null);
  /** What the shown prefab or text file says, once read — its own read only. */
  const said = $derived(
    !current ? null : hasHierarchy(current) ? (hierarchy?.guid === current.guid ? hierarchy : null) : readableText(current) ? (text?.guid === current.guid ? text : null) : null,
  );
  const listing = $derived(
    said?.data ? ("nodes" in said.data ? hierarchyListing(said.data as PackEntryHierarchy) : textListing(said.data as PackEntryText)) : null,
  );
  const counted = $derived(deps?.data ? dependencyCount(deps.data) : null);
  /** The shown sound's own playback: someone else's sound playing is not its state. */
  const mine = $derived(current && playback?.id === entryKey(pack.id, current.guid) ? playback : null);
  /** The shown sound's length in seconds: its waveform's, else what appraisal measured. */
  const length = $derived(sound?.data?.duration_s ?? (current?.duration_ms != null ? current.duration_ms / 1000 : 0));
  const noProject = "No Unity project is active — connect one from the project chip in the top bar to add files to it.";

  /**
   * A model entry, orbited in the stage's place before extraction: the still shows while its mesh is
   * read out of the archive and stays, captioned with why, when it cannot be. An asset's mesh is the
   * asset's (designs 11); a sealed pack's entry, no asset, is read as the entry (designs 14 §3) —
   * untextured. Keyed on the entry, so a refreshed listing does not read the mesh again. The
   * viewport is Quick Look's own chunk, fetched the first time one is shown.
   */
  const orbitKey = $derived(!!current && !!meshes && orbitableEntry(current) ? (current.asset_id != null ? `asset:${current.asset_id}` : `entry:${current.guid}`) : null);
  const orbit = $derived.by((): { id: number; source: MeshSource } | null => {
    const key = orbitKey;
    if (key === null || !meshes) return null;
    const at = key.indexOf(":");
    if (key.slice(0, at) === "asset") return { id: Number(key.slice(at + 1)), source: meshes };
    const source = entrySource(meshes, pack.id, key.slice(at + 1));
    return source && { id: 0, source };
  });
  const orbitable = $derived(orbit !== null);
  let Viewer3D = $state.raw<typeof import("../viewer3d/Viewer3D.svelte").default | null>(null);
  let fetching = false;
  let unloadable = $state(false);
  $effect(() => {
    if (!orbitable || Viewer3D || fetching) return;
    fetching = true;
    import("../viewer3d/Viewer3D.svelte").then(
      (m) => (Viewer3D = m.default),
      () => (unloadable = true),
    );
  });
  /** What the viewport last reported, and for which entry — a report about the last one is stale. */
  let reported = $state<{ guid: string; status: ViewerStatus } | null>(null);
  const view: ViewerStatus = $derived(
    unloadable ? { state: "failed", why: "the 3D view could not be loaded" } : reported && reported.guid === current?.guid ? reported.status : { state: "loading" },
  );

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
    // A prefab or a text file: what it says is being read — or the engine's plain refusal.
    if (listed(entry)) return listingWait(entry, said?.error ?? null);
    if (entry.extracted && entry.media_type) return "No preview here — it is extracted: Browse in Library shows it.";
    return noPreviewReason(entry) ?? "No preview before extraction for this kind of file — extract it to see it.";
  }
</script>

<section class="browser" data-pack-browser={pack.id} aria-label="{pack.name} — its archive">
  <ArchiveHead
    title={pack.name}
    path={pack.package_path}
    figures={headFigures(pack)}
    icon="unitypackage"
    {kind}
    attrs={{ mark: "pack.mark", title: "pack.name", kind: "pack.kind", path: "pack.path", figures: "pack.stats" }}
    data-anchor="pack.head"
  >
    {#snippet start()}
      <Button variant="secondary" size="strip" onclick={() => onback?.()} data-anchor="pack.back">← Libraries</Button>
    {/snippet}
    {#snippet end()}
      <Button variant="outline-arcane" size="strip-sm" aria-label="Sync {pack.name}" onclick={() => onsync?.(pack)} data-anchor="pack.sync">↻ Sync</Button>
      <Button variant="gold-line" size="strip-wide" title="The Library on this pack" onclick={() => onlibrary?.(pack)} data-anchor="pack.library">Browse in Library →</Button>
    {/snippet}
  </ArchiveHead>

  <StripBar line={barLine} lineAttrs={{ "data-anchor": "pack.bar.line" }} data-anchor="pack.bar">
    {#snippet end()}
      <Button
        variant="success"
        size="strip-cta"
        disabled={busy || ticked.size === 0}
        title={ticked.size ? "Pull the ticked entries out of the archive — it is only read" : "Tick entries to extract them"}
        onclick={() => extract([...ticked])}
        data-extract-selected
        data-anchor="pack.extract">▶ Extract selected ({ticked.size})</Button
      >
    {/snippet}
  </StripBar>

  <div class="panes">
    <nav class="rail" aria-label="Folders in {pack.name}" data-entry-tree data-anchor="pack.folders">
      <RailHeading text="FOLDERS" inset="pack" data-anchor="pack.folders.heading" />
      {#if tree === null}
        {#if !error}<div class="waiting"><Spinner label="Reading the pack's folders" size="16" /></div>{/if}
      {:else}
        <TreeRow
          variant="pack"
          label="All entries"
          icon="unitypackage"
          count={tree.total.toLocaleString("en-US")}
          current={folder === null}
          onclick={() => onfolder?.(null)}
          data-folder=""
          data-anchor={folder === null ? "pack.folder.on" : undefined}
        />
        {#each folders as f (f.path)}
          <TreeRow
            variant="pack"
            label={f.name}
            level={Math.max(0, f.depth - 1)}
            icon={folder === f.path ? "folder-open" : "folder"}
            count={f.recursive.toLocaleString("en-US")}
            current={folder === f.path}
            expanded={f.has_children ? !collapsed.has(f.path) : undefined}
            ontoggle={() => toggle(f.path)}
            onclick={() => onfolder?.(f.path)}
            data-folder={f.path}
            data-anchor={folder === f.path ? "pack.folder.on" : measured === f.path ? "pack.folder" : undefined}
            countAnchor={measured === f.path ? "pack.folder.count" : undefined}
          />
        {/each}
      {/if}
    </nav>

    <div class="list" data-anchor="pack.entries">
      {#if error}
        <EmptyState icon="unitypackage" title="The pack's entries could not be read" line={error}>
          {#snippet action()}{#if onretry}<Button onclick={onretry}>Try again</Button>{/if}{/snippet}
        </EmptyState>
      {:else if entries === null}
        <div class="waiting"><Spinner label="Reading the pack's entries" size="24" /></div>
      {:else if entries.entries.length === 0}
        <EmptyState icon="unitypackage" title="No entries recorded for this pack yet." line="↻ Sync reads its archive and records what it holds — read only; nothing in it is changed." />
      {:else}
        {#each groups as group, g (group.folder)}
          <div data-entry-folder={group.folder}>
            <PathHeading path={group.folder} data-anchor={g === 0 ? "pack.group" : undefined} />
            {#each group.items as item, i (item.entry.guid)}
              {@const first = g === 0 && i === 0}
              {@const shown = current?.guid === item.entry.guid}
              <EntryRow
                name={item.name}
                kind={item.kind}
                ticked={ticked.has(item.entry.guid)}
                {shown}
                extracted={item.entry.extracted}
                notImportable={skipped.has(item.entry.guid)}
                size={item.size}
                third={item.third}
                ontick={(on) => tick(item.entry.guid, on)}
                onshow={() => show(item.entry)}
                attrs={{
                  ...(first ? { tick: "pack.entry.tick", type: "pack.entry.type", name: "pack.entry.name", size: "pack.entry.size", third: "pack.entry.third" } : {}),
                  ...(firstExtracted === item.entry.guid ? { extracted: "pack.entry.extracted" } : {}),
                  ...(firstSkipped === item.entry.guid ? { skipped: "pack.entry.skipped" } : {}),
                }}
                data-entry={item.entry.guid}
                data-media={item.entry.media_type ?? ""}
                data-anchor={first ? "pack.entry" : shown ? "pack.entry.on" : undefined}
              />
            {/each}
          </div>
        {/each}
        {#if paged}
          <div class="pager" data-entry-pager>
            <Button variant="secondary" size="pager" disabled={offset === 0} onclick={() => onpage?.(previousOffset(offset))} data-anchor="pack.pager.prev">← Prev</Button>
            <Text variant="count" data-anchor="pack.pager.line">{pageLine(offset, entries.entries.length, entries.total)}</Text>
            <Button variant="secondary" size="pager" disabled={entries.next_offset == null} onclick={() => entries?.next_offset != null && onpage?.(entries.next_offset)} data-anchor="pack.pager.next">Next →</Button>
          </div>
        {/if}
      {/if}
    </div>

    {#if current}
      {@const place = entryPlace(current)}
      {@const mark = entryKind(current)}
      {@const third = entryThird(current) || (sound?.data ? entryThird({ duration_ms: sound.data.duration_s * 1000 }) : "")}
      {@const drawn = picture && !previewFailed && !(orbitable && view.state === "ready") ? picture : null}
      <aside class="preview" aria-label="Preview of {place.name}" data-entry-preview={current.guid} data-anchor="pack.pane">
        {#if listing}
          <EntryListing
            head={listing.head}
            rows={listing.rows}
            code={listing.code}
            more={listing.more}
            anchors={{ head: "pack.pane.listing.head", row: "pack.pane.tree.row", lead: "pack.pane.tree.lead", name: "pack.pane.tree.name", parts: "pack.pane.tree.parts", gutter: "pack.pane.code.gutter", text: "pack.pane.code.text" }}
            aria-label={listing.rows ? `Hierarchy of ${place.name}` : `Text of ${place.name}`}
            data-entry-listing={listing.rows ? "hierarchy" : "text"}
            data-anchor="pack.pane.listing"
          />
        {:else}
          <PreviewStage
            src={drawn}
            fit={drawnModel(current) ? "cover" : "contain"}
            reason={drawn || sound?.data || (orbitable && view.state === "ready") ? null : noPicture(current)}
            reasonAttrs={{ "data-anchor": "pack.pane.reason" }}
            onerrorcapture={() => (previewFailed = true)}
            data-entry-picture={drawn ? "" : undefined}
            data-anchor="pack.pane.stage"
          >
            {#if sound?.data}
              <Waveform
                size="pane"
                peaks={sound.data.peaks}
                played={mine && length > 0 ? mine.position / length : undefined}
                barAttrs={{ first: { "data-anchor": "pack.pane.wave.bar" } }}
                data-entry-wave={sound.data.peaks.length}
              />
            {/if}
            {#if orbit}
              {@const guid = current.guid}
              {#if Viewer3D}
                <Viewer3D assetId={orbit.id} source={orbit.source} label={place.name} onstatus={(status) => (reported = { guid, status })} data-entry-orbit={guid} />
              {/if}
              <span class="caption"><Text variant="caption" data-anchor="pack.pane.caption">{orbitCaption(view)}</Text></span>
            {/if}
          </PreviewStage>
        {/if}
        {#if audible(current)}
          <AudioTransport
            size="pane"
            name={place.name}
            playing={mine?.playing ?? false}
            position={mine?.position ?? 0}
            duration={length}
            time={entryClock}
            anchors={{ play: "pack.pane.play", scrub: "pack.pane.scrub", time: "pack.pane.time" }}
            ontoggle={() => onplay?.(current)}
            onseek={(seconds) => onseek?.(current, seconds)}
            data-entry-play={current.guid}
          />
        {/if}
        <FileFacts
          name={place.name}
          folder={place.folder}
          line={[mark?.label.toLowerCase() ?? "not catalogued", current.size_bytes == null ? null : formatBytes(current.size_bytes), third || null, entryColorSpace(current), current.extracted ? "extracted" : "in the archive only"]
            .filter(Boolean)
            .join(" · ")}
          attrs={{ name: "pack.pane.name", folder: "pack.pane.folder", line: "pack.pane.line" }}
        />
        {#if !current.extracted}
          <div class="one"><Button variant="success-line" size="strip-wide" disabled={busy} onclick={() => extract([current.guid])} data-anchor="pack.pane.extract">▶ Extract this file</Button></div>
        {/if}
        <Button
          variant="success"
          size="block-lg"
          disabled={!project || adding}
          title={project ? `Import this file and what it needs from the archive into ${project}` : noProject}
          onclick={() => onaddtoproject?.(pack, current)}
          data-entry-add
          data-anchor="pack.pane.add"
        >
          ⇢ Add to project
        </Button>
        <NoteBox
          caveats={[...(counted?.notes ?? []), ...(project ? [] : [noProject])]}
          caveatAttrs={{ "data-anchor": "pack.pane.note.caveat" }}
          data-entry-deps={current.guid}
          data-entry-no-project={project ? undefined : ""}
          data-anchor="pack.pane.note"
        >
          {#if deps?.error}
            <span>What it needs from the archive could not be read: {deps.error}</span>
          {:else if counted?.none}
            <span data-entry-deps-count="0">Adds this file into {project ?? "the active Unity project"} — it needs nothing else from the archive.</span>
          {:else if counted}
            <span data-entry-deps-count={deps?.data?.entries.length}
              >Adds this file plus its <strong data-anchor="pack.pane.note.count">{counted.count}</strong> (materials, textures, referenced meshes) into {project ?? "the active Unity project"} — resolved from the package's
              own dependency graph, so the rest of the archive stays put.</span
            >
          {:else}
            <span>Reading what it needs from the archive…</span>
          {/if}
        </NoteBox>
      </aside>
    {/if}
  </div>
</section>

<style>
  /* Layout only: the head, the bar, then the three panes edge to edge under them. */
  .browser {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .panes {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .rail {
    flex: none;
    width: var(--pack-rail-w);
    padding: var(--space-8) 0;
    overflow-y: auto;
    background: var(--ls-pane);
    border-right: 1px solid var(--ls-border);
  }

  .list {
    flex: 1;
    min-width: 0;
    padding: var(--space-4) 0 var(--space-14);
    overflow-y: auto;
  }

  .pager {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-12);
    padding: var(--space-14) var(--space-20) 0;
  }

  .preview {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-10);
    width: var(--pack-preview-w);
    padding: var(--space-14);
    overflow-y: auto;
    border-left: 1px solid var(--ls-border);
  }

  /* An orbitable model's caption, bottom left over the stage (as Quick Look's). */
  .caption {
    position: absolute;
    pointer-events: none;
    left: var(--space-12);
    bottom: var(--space-10);
    display: flex;
  }

  /* ▶ Extract this file keeps its own width in the pane's column. */
  .one {
    display: flex;
  }

  .waiting {
    display: flex;
    justify-content: center;
    padding: var(--space-24);
  }
</style>
