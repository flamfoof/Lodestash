<script lang="ts">
  import { onMount } from "svelte";
  import type { CollectionCard } from "../api/generated";
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { ASSETS, COLLECTIONS, shellData } from "../fixtures/library";
  import CollectionsScreen from "../screens/CollectionsScreen.svelte";
  import { Toast } from "../ui";

  /*
   * Collections in the shell, on the prototype's data — what the gate measures against the
   * contract state `collections` (`gallery.html#collections`): "Dungeon tileset picks" (three
   * models) and "Forest ambience" (a model and a sound).
   *
   * The only owner of data on the page, standing in for the engine: create, rename and delete
   * change its copy, and it refuses a blank or taken name the way the engine does.
   */
  const card = (c: (typeof COLLECTIONS)[number]): CollectionCard => ({
    id: c.id,
    name: c.name,
    is_staging: false,
    asset_count: c.asset_ids.length,
    preview: c.asset_ids.slice(0, 5).flatMap((id) => {
      const a = ASSETS.find((x) => x.id === id);
      return a ? [{ id: a.id, name: a.name, media_type: a.media_type, preview_url: a.preview_url }] : [];
    }),
  });

  /** `ask`: the first collection's ✕ pressed as the page loads — the destructive confirm (contract state `collections+ask`). */
  /** `refused`: "forest ambience" typed in the head's field and + Create pressed — a taken name (`collections+refused`). */
  /** `rename`: the first card's name pressed — the field in its place (`collections+rename`). */
  let { ask = false, refused = false, rename: renaming = false }: { ask?: boolean; refused?: boolean; rename?: boolean } = $props();
  onMount(() => {
    if (renaming) document.querySelector<HTMLButtonElement>('[data-screen="collections"] button[title="Rename (F2)"]')?.click();
    if (ask) document.querySelector<HTMLButtonElement>('[data-screen="collections"] button[aria-label^="Delete "]')?.click();
    if (refused) {
      const field = document.querySelector<HTMLInputElement>('[data-anchor="collections.name"]');
      if (!field) return;
      field.value = "forest ambience";
      field.dispatchEvent(new Event("input", { bubbles: true }));
      field.form?.requestSubmit();
    }
  });

  let collections = $state<CollectionCard[]>(COLLECTIONS.map(card));
  let createError = $state<string | null>(null);
  let renameErrors = $state<Record<number, string>>({});
  let said = $state<string | null>(null);

  const shell: ShellData = { ...shellData(), route: "collections" };
  const holder = (name: string, but?: number) => collections.find((c) => c.id !== but && c.name.toLowerCase() === name.toLowerCase());
  const taken = (name: string, but?: number) => holder(name, but) !== undefined;

  function create(name: string): boolean {
    const there = holder(name);
    if (there) {
      // The prototype's words (the engine's are its own: CollectionsApp shows those).
      createError = `A collection named »${there.name}« exists — a name is used once.`;
      return false;
    }
    createError = null;
    collections = [...collections, { id: Math.max(0, ...collections.map((c) => c.id)) + 1, name, is_staging: false, asset_count: 0, preview: [] }];
    said = `⟡ Created collection "${name}"`;
    return true;
  }

  function rename(collection: CollectionCard, name: string) {
    if (taken(name, collection.id)) return void (renameErrors = { ...renameErrors, [collection.id]: `A collection named "${name}" already exists.` });
    const { [collection.id]: _cleared, ...rest } = renameErrors;
    renameErrors = rest;
    collections = collections.map((c) => (c.id === collection.id ? { ...c, name } : c));
  }
</script>

<Shell data={shell}>
  <CollectionsScreen
    {collections}
    {createError}
    {renameErrors}
    oncreate={create}
    onrename={rename}
    ondelete={(collection) => {
      collections = collections.filter((c) => c.id !== collection.id);
      said = `Deleted "${collection.name}" — assets untouched`;
    }}
    onbrowse={(collection) => (said = `Browse · ${collection.name}`)}
  />
</Shell>

{#if said}
  <div class="said">
    <Toast tone="gold" message={said} ondismiss={() => (said = null)} />
  </div>
{/if}

<style>
  /* The specimen's own feedback (UI-SPEC §18). */
  .said {
    position: fixed;
    right: var(--space-16);
    bottom: var(--space-16);
    z-index: var(--z-toast);
  }
</style>
