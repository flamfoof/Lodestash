<script lang="ts">
  import { onMount, tick } from "svelte";
  import CollectionPicker from "../features/collections/CollectionPicker.svelte";
  import TagEditor from "../features/tags/TagEditor.svelte";
  import type { TagName, TagRow } from "../features/tags/tags";
  import { ASSETS, COLLECTIONS, OFFERED_TAGS, TRAITS, asStored, tagNamespace } from "../fixtures/library";
  import LibrarySpecimen from "./LibrarySpecimen.svelte";

  /*
   * Edit tags… and Add to collection… over the Library, on the prototype's data — contract states
   * `tags` (Beaver_LowPoly), `tags+set` (three picks), `tags+refused` (`colour:red` typed),
   * `collect` and `collect+refused` (a name that is taken). The dialogs are the app's own
   * (`TagEditor`, `CollectionPicker`); this page stands in for `app/TagEditFlow.svelte` and
   * `app/CollectFlow.svelte` on the engine: it keeps the assets and the collections, each tag in
   * the namespace the prototype stores it in (`asStored`), and answers a write by changing them.
   * What is typed goes through the field, as a person's would.
   */
  let {
    dialog,
    ids,
    text = "",
    refuse = false,
  }: {
    dialog: "tags" | "collect";
    /** The assets it is opened on: one (the inspector's link) or the picks (the bulk bar's). */
    ids: readonly number[];
    /** Typed into the dialog's field once it is open. */
    text?: string;
    /** `collect`: press + Create & add on what was typed — the name is taken, and refused. */
    refuse?: boolean;
  } = $props();

  // svelte-ignore state_referenced_locally
  const [first, many] = [ids[0], ids.length > 1];
  // The traits as stored: each in its own namespace (the prototype's `usage:hero-prop`).
  const traits = TRAITS.map((t) => ({ ...t, namespace: tagNamespace(t.name) }));
  // The engine's `writable_namespaces.person` (the catalog's HUMAN_NAMESPACES).
  const WRITABLE = ["subject", "style", "material", "color", "mood", "usage", "audio", "free"];

  let open = $state(true);
  let assets = $state(ASSETS.map(asStored));
  let collections = $state(COLLECTIONS.map((c) => ({ ...c, asset_count: c.asset_ids.length })));
  let error = $state<string | null>(null);
  // svelte-ignore state_referenced_locally
  const targets = $derived(ids.flatMap((id) => assets.filter((a) => a.id === id)));

  function addTag(tag: TagName, to: number[]) {
    assets = assets.map((a) => (to.includes(a.id) ? { ...a, tags: [...a.tags.filter((t) => !(t.namespace === tag.namespace && t.value === tag.value && t.source === "manual")), { ...tag, confidence: null, source: "manual" }] } : a));
  }
  function removeTag(row: TagRow) {
    assets = assets.map((a) => (row.on.includes(a.id) ? { ...a, tags: a.tags.filter((t) => !(t.namespace === row.namespace && t.value === row.value)) } : a));
  }
  function member(id: number, on: boolean) {
    collections = collections.map((c) => (c.id !== id ? c : { ...c, asset_ids: on ? [...new Set([...c.asset_ids, ...ids])] : c.asset_ids.filter((x) => !ids.includes(x)) }));
  }
  function create(name: string) {
    // The engine's refusal for a taken name (case ignored), in its words.
    if (collections.some((c) => c.name.toLowerCase() === name.toLowerCase())) return (error = `a collection is already called "${name}"`);
    error = null;
    collections = [...collections, { id: Date.now(), name, asset_ids: [...ids], asset_count: ids.length }];
  }

  onMount(async () => {
    await tick();
    const field = document.querySelector<HTMLInputElement>('[role="dialog"] input');
    if (!field || !text) return;
    field.value = text;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
    if (refuse) field.form?.requestSubmit();
  });
</script>

<LibrarySpecimen select={many ? null : first} picks={many ? ids : []} />
{#if dialog === "tags"}
  <TagEditor bind:open {targets} vocabulary={OFFERED_TAGS} {traits} namespaces={WRITABLE} onadd={addTag} onremove={removeTag} />
{:else}
  <CollectionPicker
    bind:open
    count={ids.length}
    name={many ? undefined : targets[0]?.name}
    {collections}
    memberOf={many ? undefined : collections.filter((c) => c.asset_ids.includes(first)).map((c) => c.id)}
    added={many ? collections.filter((c) => ids.every((id) => c.asset_ids.includes(id))).map((c) => c.id) : []}
    {error}
    onadd={(id) => member(id, true)}
    onremove={(id) => member(id, false)}
    oncreate={create}
  />
{/if}
