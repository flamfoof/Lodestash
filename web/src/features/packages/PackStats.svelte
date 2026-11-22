<script lang="ts">
  import type { PackageDetails, PackageRow, PackDirNode } from "../../api/generated";
  import { Button, Chip, Dialog, InsetRow, SectionHeading, SettingRow, SizeTier, Spinner, Stat, Switch, Text, TreeRow, TypeMark } from "../../ui";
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

  function toggle(path: string) {
    const next = new Set(collapsed);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    collapsed = next;
  }
</script>

<Dialog {open} title={pack?.name ?? ""} description={pack ? metaLine(pack, mine) : undefined} size="md" panelAttrs={{ "data-pack-stats": pack ? String(pack.id) : undefined }} onclose={() => onclose?.()}>
  {#if pack}
    <div class="body">
      <div class="tiles">
        {#each packTiles(pack) as tile (tile.label)}
          <Stat value={tile.value} label={tile.label} tone={tile.tone} />
        {/each}
      </div>

      <section aria-label="Contents">
        <SectionHeading text="CONTENTS" />
        {#each contents(pack.by_type) as row (row.key)}
          <div class="content-row" data-content={row.key}>
            <TypeMark tone={row.tone} label={row.label} />
            <span class="content-label">{row.label}</span>
            <Text variant="count">{row.line}</Text>
          </div>
        {:else}
          <Text variant="hint">Nothing of this pack is in the library.</Text>
        {/each}
      </section>

      <section aria-label="Tags in this pack">
        <SectionHeading text="TAGS IN THIS PACK" />
        {#if detailsError}
          <Text variant="warning">{detailsError}</Text>
        {:else if !mine}
          <Spinner label="Reading the pack's tags" size="16" />
        {:else if mine.tags.length === 0}
          <Text variant="hint">no tags yet — assets in this pack are Unidentified</Text>
        {:else}
          <div class="chips" data-pack-tags>
            {#each tagChips(mine.tags) as chip (chip.tag)}
              <Chip label={chip.label} size="md" title="Search this tag in the pack" data-pack-tag={chip.tag} onclick={() => ontag?.(pack, chip.tag)} />
            {/each}
          </div>
        {/if}
      </section>

      <section aria-label="Heaviest in pack">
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

      <section aria-label="Folders">
        <SectionHeading text="FOLDERS" />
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
                label={folder.name}
                level={folder.depth - 1}
                icon={folder.has_children && !collapsed.has(folder.path) ? "folder-open" : "folder"}
                count={folder.recursive}
                expanded={folder.has_children ? !collapsed.has(folder.path) : undefined}
                ontoggle={() => toggle(folder.path)}
                onclick={() => folder.has_children && toggle(folder.path)}
                data-folder={folder.path}
              />
            {/each}
          </div>
        {/if}
      </section>

      <div class="settings">
        <SettingRow title="Add to Library" titleId="pack-pin-{pack.id}" line={pack.pinned ? "Its own entry under LIBRARIES, and a card in Unity Assets." : "Listed with its publisher only."}>
          {#snippet control()}<Switch checked={pack.pinned} labelledby="pack-pin-{pack.id}" disabled={busy} onchange={(on) => onpin?.(pack, on)} />{/snippet}
        </SettingRow>
        <SettingRow title="Keep cached" titleId="pack-keep-{pack.id}" line={pack.keep_cached ? "Kept — its assets open from disk." : "Evictable — its extracted files are reclaimed once nothing uses them."}>
          {#snippet control()}<Switch checked={pack.keep_cached} labelledby="pack-keep-{pack.id}" disabled={busy} onchange={(on) => onkeep?.(pack, on)} />{/snippet}
        </SettingRow>
        {#if offers.retarget}
          <Text variant="warning">Its .unitypackage is not where it was: what is extracted still opens; nothing more can be pulled from it until the pack is retargeted (its line in the list).</Text>
        {/if}
      </div>
    </div>
  {/if}
  {#snippet footer()}
    {#if pack}<Button variant="primary" onclick={() => onbrowse?.(pack)}>Browse {pack.name} in Library →</Button>{/if}
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-14);
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: var(--space-8);
  }

  .content-row {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-4) 0;
  }

  .content-label {
    flex: 1;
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

  .settings {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }
</style>
