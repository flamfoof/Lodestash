<script lang="ts">
  import { Button, Dialog, Spinner, Text } from "../../ui";
  import { deleteMessage, deleteTitle } from "./trash";

  /**
   * The danger modal every Delete goes through (UI-SPEC §7, ADR-0027; DESIGN-GUIDELINES §7
   * "Destructive confirms are modals with a danger accent"): how many files, that they go to the
   * Recycle Bin and how they come back, and — on demand — exactly which paths.
   *
   * **The paths shown are the paths sent.** `delete_asset_files` takes the paths the confirmation
   * showed and refuses the whole command if a file has moved since; so the paths are read once,
   * when the dialog opens (`paths` fills in), **Delete** is not offered until they are in, and
   * **Show paths** only reveals what is already going to be confirmed.
   *
   * Cancel has focus when it opens, so Enter does not delete by reflex. While the delete runs
   * (`busy`) nothing can be pressed twice and the dialog cannot be dismissed from under it.
   */
  let {
    open = $bindable(false),
    names,
    paths,
    failure = null,
    busy = false,
    result = [],
    onconfirm,
    oncancel,
  }: {
    open?: boolean;
    /** The assets whose files would go, by name. */
    names: readonly string[];
    /** Their paths, once read; undefined while that is on its way. */
    paths: readonly string[] | undefined;
    /** Why the paths could not be read. */
    failure?: string | null;
    busy?: boolean;
    /** After a delete in which some files stayed: one line each, shown until the dialog is closed. */
    result?: readonly string[];
    onconfirm: () => void;
    oncancel?: () => void;
  } = $props();

  let shown = $state(false);
  $effect(() => {
    if (!open) shown = false;
  });

  const done = $derived(result.length > 0);
</script>

<Dialog bind:open title={done ? "Some files were not deleted" : deleteTitle(names.length)} description={done ? undefined : deleteMessage(names)} dismissable={!busy} onclose={() => oncancel?.()} panelAttrs={{ "data-delete-dialog": "" }}>
  {#if done}
    <ul class="paths" aria-label="Files that were not deleted" data-delete-kept>
      {#each result as line (line)}<li><Text variant="warning">{line}</Text></li>{/each}
    </ul>
  {:else if failure}
    <Text variant="warning">The file's location could not be read, so nothing can be deleted: {failure}</Text>
  {:else if paths === undefined}
    <div class="reading"><Spinner label="Reading where the files are" size="12" /><Text variant="note">Reading where {names.length === 1 ? "the file is" : "the files are"}…</Text></div>
  {:else}
    <div class="reveal">
      <Button variant="ghost" size="xs" aria-expanded={shown} aria-controls="delete-paths" onclick={() => (shown = !shown)}>{shown ? "Hide paths" : "Show paths"}</Button>
    </div>
    {#if shown}
      <ul id="delete-paths" class="paths" aria-label="Files that go to the Recycle Bin" data-delete-paths>
        {#each paths as path (path)}<li><Text variant="count">{path}</Text></li>{/each}
      </ul>
    {/if}
  {/if}
  {#snippet footer()}
    {#if done}
      <Button variant="secondary" data-autofocus="" onclick={() => (open = false, oncancel?.())}>Close</Button>
    {:else}
      <Button variant="secondary" data-autofocus="" disabled={busy} onclick={() => (open = false, oncancel?.())}>Cancel</Button>
      <Button variant="danger" disabled={busy || paths === undefined || paths.length === 0 || failure !== null} onclick={onconfirm}>
        {busy ? "Deleting…" : `Delete ${names.length === 1 ? "file" : `${names.length} files`}`}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .reading,
  .reveal {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .paths {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    margin: var(--space-8) 0 0;
    padding: 0;
    max-height: 30vh;
    overflow-y: auto;
    list-style: none;
    overflow-wrap: anywhere;
  }
</style>
