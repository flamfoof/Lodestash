<script lang="ts">
  import type { AssetRelinkVerdict } from "../../api/generated";
  import { Button, Input, Text } from "../../ui";

  /**
   * What follows **Locate…** for one asset (UI-SPEC §11.1 "Missing files"), wherever it is offered
   * — in a Settings well, in Quick Look's unreachable panel — as the prototype draws it (contract
   * states `settings+missing+locate`, `+verdict`, `+refused`): the path typed where the app has no
   * file dialog (the field takes the focus as it opens; **Check** waits while it is empty), with
   * the line saying why under it; then, **in the field's place**, the engine's verdict before
   * anything is written — and **Relink** only on the same bytes, **Close** alone otherwise. A
   * verdict still being worked out (a large file being read) says so with **Check again**.
   * `locate.svelte.ts` runs the flow; this draws it, and holds only the typed path.
   * `anchored` marks the parts the contract measures.
   */
  let {
    name,
    typing = false,
    verdict = null,
    waiting = null,
    busy = false,
    anchored = false,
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
    anchored?: boolean;
    onpath?: (path: string) => void;
    /** **Check again** on a verdict still being worked out. */
    onretry?: () => void;
    onrelink?: (verdict: AssetRelinkVerdict) => void;
    oncancel?: () => void;
  } = $props();

  let draft = $state("");
  const a = (name: string) => (anchored ? name : undefined);

  function submit() {
    const path = draft.trim();
    if (path) onpath?.(path);
  }

  /** The field takes the focus as it opens: Locate… was just pressed, and this is where it leads. */
  function focusField(node: HTMLElement) {
    node.querySelector("input")?.focus();
  }
</script>

{#if verdict}
  <div data-verdict={verdict.verdict}>
    <Text variant={verdict.ok ? "explain" : "explain-warning"} data-anchor={a("missing.verdict")}>{verdict.ok ? "◆ " : "✕ "}{verdict.message}</Text>
  </div>
  <div class="answers">
    {#if verdict.ok}
      <Button size="line" variant="quiet-gold" disabled={busy} onclick={() => onrelink?.(verdict)} data-anchor={a("missing.relink")}>Relink {name}</Button>
    {/if}
    <Button size="line" disabled={busy} onclick={() => oncancel?.()} data-anchor={a("missing.cancel")}>{verdict.ok ? "Cancel" : "Close"}</Button>
  </div>
{:else if waiting}
  <div class="answers" data-verdict="waiting">
    <Text variant="explain">◌ Still reading that file — {waiting}</Text>
    <Button size="line" disabled={busy} onclick={() => onretry?.()}>Check again</Button>
  </div>
{:else if typing}
  <div class="typed" use:focusField>
    <Input label="Where {name} is now" hideLabel size="path" mono fill placeholder="the file, or the folder it is in now…" bind:value={draft} onkeydown={(e) => e.key === "Enter" && submit()} data-missing-path="" data-anchor={a("missing.path")} />
    <Button size="field" disabled={busy || draft.trim() === ""} onclick={submit} data-anchor={a("missing.check")}>Check</Button>
  </div>
  <Text variant="explain" data-anchor={a("missing.path.note")}>The file dialog is not available here — type the path of the file, or of the folder it is in.</Text>
{/if}

<style>
  /* Layout only. */
  .typed {
    display: flex;
    align-items: center;
    gap: var(--space-6);
  }

  .answers {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }
</style>
