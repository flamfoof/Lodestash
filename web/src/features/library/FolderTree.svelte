<script lang="ts">
  import { tick } from "svelte";
  import { TreeRow } from "../../ui";
  import { FOLDER_PAGE, treeMove, type FolderPlace, type TreeRow as Row } from "./folders";

  /**
   * The Folders view's tree (UI-SPEC §2): the libraries, and under each one opened its folders,
   * under **All libraries** (the top is a place too: the tree's first row), with how many assets
   * are at or under each — an ARIA `tree` of `treeitem`s (the APG tree
   * pattern). Rows come in already flattened (`treeRows`); what the person does goes out.
   *
   * **One tab stop.** The item focus was last on, else the chosen folder, else the first, has
   * `tabindex="0"`; every other item `-1`. **Keys** (`treeMove`): ↑ ↓ by one visible row, Home /
   * End, → opens a closed folder or steps into an open one, ← closes an open one or steps out to
   * its parent, a letter jumps to the next name starting with it; Enter and Space choose the
   * folder. A level read in pages ends in a "Show N more…" item; choosing it reads the next page.
   * Each item states its own `aria-level`, `aria-setsize` (the level's whole size, read or not)
   * and `aria-posinset`, so the tree is told right however much of it is loaded.
   */
  let {
    rows,
    current,
    label = "Folders",
    anchored = false,
    onchoose,
    ontoggle,
    onmore,
  }: {
    rows: readonly Row[];
    /** The key of the folder the view is in (`placeKey`). */
    current: string;
    label?: string;
    /**
     * Mark the contract's anchors (`folders.node`, `folders.node.on`, `folders.node.count`); `"overlay"`
     * the folded tree's, opened over the folder (`folders.overlay.row.on`, `folders.overlay.row`).
     */
    anchored?: boolean | "overlay";
    onchoose?: (place: FolderPlace) => void;
    /** Open (`true`) or close a folder, by key. */
    ontoggle?: (key: string, open: boolean) => void;
    /** Read the next page of a level, by the level's key. */
    onmore?: (level: string) => void;
  } = $props();

  // The measured rows: the first library that is not the folder shown (the prototype's Synty), and its count.
  const nodeAt = $derived(rows.find((r) => r.kind === "folder" && r.place.libraryId !== null && r.place.path === "" && r.key !== current)?.key ?? null);
  const countAt = $derived(nodeAt);
  // Opened over the folder: the folder shown, and the first library after it (the prototype's Humble).
  const overlayAt = $derived.by(() => {
    const from = rows.findIndex((r) => r.key === current);
    return rows.slice(from + 1).find((r) => r.kind === "folder" && r.place.libraryId !== null && r.place.path === "")?.key ?? null;
  });
  const anchorOf = (key: string) =>
    anchored === "overlay"
      ? key === current
        ? "folders.overlay.row.on"
        : key === overlayAt
          ? "folders.overlay.row"
          : undefined
      : anchored
        ? key === current
          ? "folders.node.on"
          : key === nodeAt
            ? "folders.node"
            : undefined
        : undefined;

  let tree = $state<HTMLElement>();
  /** The item focus was last on. */
  let cursor = $state<string | null>(null);

  const has = (key: string | null) => key !== null && rows.some((r) => r.key === key);
  const tabStop = $derived(has(cursor) ? cursor : has(current) ? current : (rows[0]?.key ?? null));
  const itemOf = (key: string) => [...(tree?.querySelectorAll<HTMLElement>('[role="treeitem"]') ?? [])].find((el) => el.dataset.key === key) ?? null;

  function activate(row: Row) {
    if (row.kind === "folder") return onchoose?.(row.place);
    // The "more" item goes once the page is read: focus waits on the last folder before it.
    const before = rows[rows.indexOf(row) - 1];
    if (before && tree?.contains(document.activeElement)) {
      cursor = before.key;
      itemOf(before.key)?.focus();
    }
    onmore?.(row.parent ?? "top");
  }

  async function onkeydown(event: KeyboardEvent) {
    const item = (event.target as HTMLElement).closest<HTMLElement>('[role="treeitem"]');
    if (!item || !tree?.contains(item)) return;
    const index = rows.findIndex((r) => r.key === item.dataset.key);
    if (index < 0) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      activate(rows[index]);
      return;
    }
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const move = treeMove(rows, index, event.key);
    if (!move) return;
    event.preventDefault();
    event.stopPropagation();
    if ("focus" in move) {
      cursor = rows[move.focus].key;
      await tick();
      itemOf(cursor)?.focus();
    } else if ("expand" in move) ontoggle?.(move.expand, true);
    else ontoggle?.(move.collapse, false);
  }

  function onfocusin(event: FocusEvent) {
    const item = (event.target as HTMLElement).closest<HTMLElement>('[role="treeitem"]');
    if (item?.dataset.key) cursor = item.dataset.key;
  }
</script>

<div class="tree" role="tree" tabindex={-1} aria-label={label} bind:this={tree} {onkeydown} {onfocusin} data-folder-tree>
  {#each rows as row (row.key)}
    {#if row.kind === "folder"}
      <TreeRow
        treeitem
        variant="folders"
        countAnchor={anchored === true && row.key === countAt ? "folders.node.count" : undefined}
        data-anchor={anchorOf(row.key)}
        label={row.name}
        level={row.level - 1}
        expanded={row.expandable ? row.expanded : undefined}
        icon={row.key === current ? "folder-open" : "folder"}
        count={row.count}
        current={row.key === current}
        ontoggle={() => ontoggle?.(row.key, !row.expanded)}
        onclick={() => {
          cursor = row.key;
          onchoose?.(row.place);
        }}
        tabindex={tabStop === row.key ? 0 : -1}
        aria-level={row.level}
        aria-setsize={row.setsize}
        aria-posinset={row.posinset}
        aria-selected={row.key === current}
        aria-busy={row.loading || undefined}
        title={row.place.path || row.name}
        data-key={row.key}
      />
    {:else}
      <TreeRow
        treeitem
        variant="folders"
        label="Show {Math.min(row.remaining, FOLDER_PAGE)} more…"
        level={row.level - 1}
        onclick={() => activate(row)}
        tabindex={tabStop === row.key ? 0 : -1}
        aria-level={row.level}
        aria-setsize={row.setsize}
        aria-posinset={row.posinset}
        aria-selected={false}
        data-key={row.key}
        data-more
      />
    {/if}
  {/each}
</div>

<style>
  /* Layout only. */
  .tree {
    display: flex;
    flex-direction: column;
  }
</style>
