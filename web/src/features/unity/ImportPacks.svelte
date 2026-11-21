<script lang="ts">
  import type { DiscoveredPackage } from "../../api/generated";
  import { Button, Checkbox, Dialog, Text } from "../../ui";
  import { plural } from "../packages/packages";
  import { foundRows } from "./unity";

  /**
   * Add Unity packages (UI-SPEC §19, "Unity Assets: import packs"): what a discovery of one folder
   * found, a tick per pack — those already in the catalog left unticked and saying so — and **Add
   * N packages**, which makes each ticked pack its own library (`import_packages`). Nothing is
   * unpacked or copied: the archives are indexed where they are.
   *
   * It holds which packs are ticked; the list is the engine's, and adding is an intent.
   */
  let {
    folder = null,
    found = [],
    busy = false,
    onadd,
    onclose,
  }: {
    /** The folder searched; null closes the dialog. */
    folder: string | null;
    found?: readonly DiscoveredPackage[];
    busy?: boolean;
    onadd?: (packs: DiscoveredPackage[]) => void;
    onclose?: () => void;
  } = $props();

  let ticked = $state<Set<string>>(new Set());
  const rows = $derived(foundRows(found));
  // A new list starts from its own defaults.
  $effect(() => {
    ticked = new Set(foundRows(found).filter((r) => r.ticked).map((r) => r.found.abs_path));
  });
  const chosen = $derived(found.filter((p) => ticked.has(p.abs_path)));

  function tick(path: string, on: boolean) {
    const next = new Set(ticked);
    if (on) next.add(path);
    else next.delete(path);
    ticked = next;
  }
</script>

<Dialog open={folder !== null} title="Add Unity packages" description={folder ? `${plural(found.length, "package")} found in ${folder}` : undefined} size="md" panelAttrs={{ "data-import-packs": "" }} onclose={() => onclose?.()}>
  <ul class="rows" aria-label="Packages found">
    {#each rows as row (row.found.abs_path)}
      <li class="row" data-found={row.found.abs_path}>
        <Checkbox label={row.found.name} checked={ticked.has(row.found.abs_path)} disabled={busy} onchange={(on) => tick(row.found.abs_path, on)} />
        <Text variant="note">{row.line}</Text>
        {#if row.warning}<Text variant="warning">{row.warning}</Text>{/if}
      </li>
    {/each}
  </ul>
  <Text variant="note">Each package becomes its own library, indexed in place — nothing is unpacked or copied.</Text>
  {#snippet footer()}
    <Button onclick={() => onclose?.()}>Cancel</Button>
    <Button variant="success" disabled={busy || chosen.length === 0} onclick={() => onadd?.(chosen)}>Add {plural(chosen.length, "package")}</Button>
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    max-height: var(--pack-tree-max-h);
    margin: 0 0 var(--space-8);
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .row {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
</style>
