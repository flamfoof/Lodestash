<script lang="ts">
  import type { AssetRelinkVerdict } from "../../api/generated";
  import { Button, Input, Text } from "../../ui";

  /**
   * What follows **Locate…** for one asset (UI-SPEC §11.1 "Missing files"), wherever it is offered
   * — under a Settings row, in Quick Look's unreachable panel: the path typed where the app has no
   * file dialog; a verdict still being worked out (a large file being read) with **Check again**;
   * the engine's verdict, and **Relink** only on the same bytes. `locate.svelte.ts` runs the flow;
   * this draws it, and holds only the typed path.
   */
  let {
    name,
    typing = false,
    verdict = null,
    waiting = null,
    busy = false,
    onpath,
    onretry,
    onrelink,
    oncancel,
  }: {
    /** The asset's name ("Relink Ember.png"). */
    name: string;
    /** The app has no file dialog: the path is typed here. */
    typing?: boolean;
    verdict?: AssetRelinkVerdict | null;
    /** Why the verdict is not here yet (the engine is still reading the file). */
    waiting?: string | null;
    busy?: boolean;
    onpath?: (path: string) => void;
    /** **Check again** on a verdict still being worked out. */
    onretry?: () => void;
    onrelink?: (verdict: AssetRelinkVerdict) => void;
    oncancel?: () => void;
  } = $props();

  let draft = $state("");

  function submit() {
    const path = draft.trim();
    if (path) onpath?.(path);
  }
</script>

{#if typing}
  <div class="line">
    <Input label="Where {name} is now" hideLabel size="dense" mono fill placeholder="the file, or the folder it is in now…" bind:value={draft} onkeydown={(e) => e.key === "Enter" && submit()} data-missing-path="" />
    <Button size="sm" disabled={busy || draft.trim() === ""} onclick={submit}>Check</Button>
  </div>
  <Text variant="note">The file dialog is not available here — type the path of the file, or of the folder it is in.</Text>
{/if}
{#if waiting}
  <div class="line" data-verdict="waiting">
    <Text variant="note">◌ Still reading that file — {waiting}</Text>
    <Button size="sm" disabled={busy} onclick={() => onretry?.()}>Check again</Button>
  </div>
{/if}
{#if verdict}
  <div class="line" data-verdict={verdict.verdict}>
    <Text variant={verdict.ok ? "note" : "warning"}>{verdict.ok ? "◆ " : "✕ "}{verdict.message}</Text>
  </div>
  <div class="line">
    {#if verdict.ok}
      <Button size="sm" variant="outline-gold" disabled={busy} onclick={() => onrelink?.(verdict)}>Relink {name}</Button>
    {/if}
    <Button size="sm" disabled={busy} onclick={() => oncancel?.()}>{verdict.ok ? "Cancel" : "Close"}</Button>
  </div>
{/if}

<style>
  /* Layout only. */
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }
</style>
