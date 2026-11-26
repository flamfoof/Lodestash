<script lang="ts">
  import type { PackageDetails, PackageRow, PackDirNode } from "../../api/generated";
  import { Button, Chip, Dialog, DialogHead, InsetRow, SectionHeading, SettingRow, SizeTier, Spinner, Stat, Switch, Text, TreeRow, TypeLine } from "../../ui";
  import type { AssetSummary, SizeThresholds } from "../asset/model";
  import { asSummary } from "../asset/model";
  import { contents, heavyRows, metaLine, packOffers, packTiles, tagChips, visibleFolders } from "./packages";

  /**
   * Pack stats (UI-SPEC §15), opened from a pack's **◉ Stats**: the meta line (publisher · licence
   * · how much of it is exported to the active project), the four tiles, CONTENTS by type, TAGS IN
   * THIS PACK (a chip searches that tag in the pack), HEAVIEST IN PACK (a row selects the asset in
   * the Library) — those three from `package_details` — the pack's folders (`package_tree`), and
   * the two marks a pack carries — **Add to Library** (`pinned`: its own entry under LIBRARIES)
   * and **Keep cached** (`keep_cached`: its extracted bytes survive a reclaim). A pack whose
   * archive has gone says so (its line in the list offers **Retarget…**, and a pack never unpacked
   * **Extract**). The footer browses it in the Library.
   *
   * Drawn in the prototype's Pack stats (contract state `packstats`, plan 2026-11-25-v2-conform-6
   * §1): the pack's mark before its name, the facts in mono, the small tiles, CONTENTS a mono line
   * per type, the folders 14 px a level, the two switch wells, and Browse across the foot.
   *
   * It holds only which folders are collapsed; every change is an intent, and the switches show
   * what the engine last said (the change feed brings the next answer).
   */
  let {
    pack,
    details = null,
    detailsError = null,
    thresholds = null,
    folders = null,
    foldersError = null,
    busy = false,
    onpin,
    onkeep,
    onbrowse,
    ontag,
    onasset,
    onclose,
  }: {
    /** The pack shown; null closes the modal. */
    pack: PackageRow | null;
    /** Its `package_details`, once read; null while being read. */
    details?: PackageDetails | null;
    detailsError?: string | null;
    /** The person's size tiers, for a heaviest asset's badge; null while not known. */
    thresholds?: SizeThresholds | null;
    /** Its folders, once read; null while being read. */
    folders?: readonly PackDirNode[] | null;
    foldersError?: string | null;
    /** A write for this pack is under way: its controls wait. */
    busy?: boolean;
    onpin?: (pack: PackageRow, on: boolean) => void;
    onkeep?: (pack: PackageRow, on: boolean) => void;
    onbrowse?: (pack: PackageRow) => void;
    /** A tag chip: search that tag, scoped to the pack. */
    ontag?: (pack: PackageRow, tag: string) => void;
    /** A heaviest row: that asset, selected in the Library. */
    onasset?: (pack: PackageRow, asset: AssetSummary) => void;
    onclose?: () => void;
  } = $props();

  let collapsed = $state<Set<string>>(new Set());
  const open = $derived(pack !== null);
  const offers = $derived(pack ? packOffers(pack) : { retarget: false, extract: false });
  const shown = $derived(folders ? visibleFolders(folders, collapsed) : []);
  const mine = $derived(details && pack && details.package_id === pack.id ? details : null);
  const heavy = $derived(mine && thresholds ? heavyRows(mine.heaviest.map(asSummary), thresholds) : null);
  /** The row the contract measures: the first folder inside the pack's own (where the indent shows). */
  const measured = $derived(shown.find((f) => f.depth > 1)?.path ?? null);

  function toggle(path: string) {
    const next = new Set(collapsed);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    collapsed = next;
  }
</script>

<Dialog {open} title={pack?.name ?? ""} description={pack ? metaLine(pack, mine) : undefined} size="stats" panelAttrs={{ "data-pack-stats": pack ? String(pack.id) : undefined, "data-anchor": "packstats" }} onclose={() => onclose?.()}>
  {#snippet head({ titleId, close })}
    <DialogHead title={pack?.name ?? ""} {titleId} icon="nav-packages" size="lg" onclose={close} titleAttrs={{ "data-anchor": "packstats.title" }} />
  {/snippet}
  {#if pack}
    <div class="tiles">
      {#each packTiles(pack) as tile (tile.label)}
        <Stat value={tile.value} label={tile.label} tone={tile.tone} size="sm" />
      {/each}
    </div>

    <section class="part" aria-label="Contents">
      <SectionHeading text="CONTENTS" textAttrs={{ "data-anchor": "packstats.heading" }} />
      <div class="lines">
        {#each contents(pack.by_type) as row (row.key)}
          <TypeLine tone={row.tone} label={row.label} line={row.line} data-content={row.key} />
        {:else}
          <Text variant="hint">Nothing of this pack is in the library.</Text>
        {/each}
      </div>
    </section>

    <section class="part" aria-label="Tags in this pack">
      <SectionHeading text="TAGS IN THIS PACK" />
      {#if detailsError}
        <Text variant="warning">{detailsError}</Text>
      {:else if !mine}
        <Spinner label="Reading the pack's tags" size="16" />
      {:else if mine.tags.length === 0}
        <Text variant="empty">no tags yet — assets in this pack are Unidentified</Text>
      {:else}
        <div class="chips" data-pack-tags>
          {#each tagChips(mine.tags) as chip (chip.tag)}
            <Chip label={chip.label} size="md" title="Search this tag in the pack" data-pack-tag={chip.tag} onclick={() => ontag?.(pack, chip.tag)} />
          {/each}
        </div>
      {/if}
    </section>

    <section class="part heaviest" aria-label="Heaviest in pack">
      <SectionHeading text="HEAVIEST IN PACK" />
      {#if detailsError}
        <Text variant="warning">{detailsError}</Text>
      {:else if !heavy}
        <Spinner label="Reading the pack's heaviest assets" size="16" />
      {:else if heavy.length === 0}
        <Text variant="hint">Nothing of this pack is in the library.</Text>
      {:else}
        <div class="heavy" data-pack-heaviest>
          {#each heavy as row (row.asset.id)}
            <InsetRow variant="pick" title={row.asset.name} value={row.stats} onclick={() => onasset?.(pack, row.asset)}>
              {#snippet lead()}<SizeTier tier={row.tier} size={row.size} variant="tag" compact />{/snippet}
            </InsetRow>
          {/each}
        </div>
      {/if}
    </section>

    <section class="part" aria-label="Folders">
      <SectionHeading text="FOLDERS" textAttrs={{ "data-anchor": "packstats.folders.heading" }} />
      {#if foldersError}
        <Text variant="warning">{foldersError}</Text>
      {:else if folders === null}
        <Spinner label="Reading the pack's folders" size="16" />
      {:else if folders.length === 0}
        <Text variant="hint">No folders: every asset sits at the pack's top.</Text>
      {:else}
        <div class="tree" data-pack-tree>
          {#each shown as folder (folder.path)}
            <TreeRow
              variant="stats"
              label={folder.name}
              level={folder.depth - 1}
              icon={folder.has_children && !collapsed.has(folder.path) ? "folder-open" : "folder"}
              count={folder.recursive}
              countAnchor={folder.path === measured ? "packstats.folder.count" : undefined}
              expanded={folder.has_children ? !collapsed.has(folder.path) : undefined}
              ontoggle={() => toggle(folder.path)}
              onclick={() => folder.has_children && toggle(folder.path)}
              data-folder={folder.path}
              data-anchor={folder.path === measured ? "packstats.folder" : undefined}
            />
          {/each}
        </div>
      {/if}
    </section>

    <div class="part switches">
      <SettingRow single title="Add to Library" titleId="pack-pin-{pack.id}" line="Its own entry under LIBRARIES, and a card in Unity Assets." attrs={{ row: "packstats.pin", title: "packstats.pin.title" }}>
        {#snippet control()}<Switch checked={pack.pinned} labelledby="pack-pin-{pack.id}" disabled={busy} onchange={(on) => onpin?.(pack, on)} />{/snippet}
      </SettingRow>
      <SettingRow single title="Keep cached" titleId="pack-keep-{pack.id}" line="Keep this pack's extracted files in the workspace even when nothing uses them." attrs={{ row: "packstats.keep" }}>
        {#snippet control()}<Switch checked={pack.keep_cached} labelledby="pack-keep-{pack.id}" disabled={busy} onchange={(on) => onkeep?.(pack, on)} />{/snippet}
      </SettingRow>
      {#if offers.retarget}
        <Text variant="warning">Its .unitypackage is not where it was: what is extracted still opens; nothing more can be pulled from it until the pack is retargeted (its line in the list).</Text>
      {/if}
    </div>

    <Button variant="primary" size="block-foot" data-anchor="packstats.browse" onclick={() => onbrowse?.(pack)}>Browse {pack.name} in Library →</Button>
  {/if}
</Dialog>

<style>
  /* Layout only: the prototype's rhythm — 14 px under each part, 16 under HEAVIEST IN PACK. */
  .tiles {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: var(--space-10);
    margin-bottom: var(--space-14);
  }

  .part {
    margin-bottom: var(--space-14);
  }

  .part.heaviest {
    margin-bottom: var(--space-16);
  }

  .lines {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }

  .heavy {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }

  .tree {
    display: flex;
    flex-direction: column;
    max-height: var(--pack-tree-max-h);
    overflow-y: auto;
  }

  .switches {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }
</style>
