<script lang="ts" generics="V extends { verdict: string; ok: boolean; message: string }">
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
   * `anchored` marks the parts the contract measures. A folder's **Locate folder…** draws the
   * same steps in its own words (`relinkLabel`, `placeholder`, `note`) under its own anchors
   * (`anchor`: `missing.folder`; contract states `settings+missing+folder`, `+verdict`).
   */
  let {
    name,
    typing = false,
    verdict = null,
    waiting = null,
    busy = false,
    anchored = false,
    anchor = "missing",
    relinkLabel = `Relink ${name}`,
    placeholder = "the file, or the folder it is in now…",
    note = "The file dialog is not available here — type the path of the file, or of the folder it is in.",
    folder = false,
    onpath,
    onretry,
    onrelink,
    oncancel,
  }: {
    /** The asset's name ("Relink Ember.png"). */
    name: string;
    /** The app has no file dialog: the path is typed here. */
    typing?: boolean;
    verdict?: V | null;
    /** Why the verdict is not here yet (the engine is still reading the file). */
    waiting?: string | null;
    busy?: boolean;
    anchored?: boolean;
    /** The anchors' stem: `missing` (a file) or `missing.folder`. */
    anchor?: string;
    relinkLabel?: string;
    placeholder?: string;
    note?: string;
    /** A folder's path is typed: the field is `data-missing-folder-path`. */
    folder?: boolean;
    onpath?: (path: string) => void;
    /** **Check again** on a verdict still being worked out. */
    onretry?: () => void;
    onrelink?: (verdict: V) => void;
    oncancel?: () => void;
  } = $props();

  let draft = $state("");
  const a = (part: string) => (anchored ? `${anchor}.${part}` : undefined);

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
    <Text variant={verdict.ok ? "explain" : "explain-warning"} data-anchor={a("verdict")}>{verdict.ok ? "◆ " : "✕ "}{verdict.message}</Text>
  </div>
  <div class="answers">
    {#if verdict.ok}
      <Button size="line" variant="quiet-gold" disabled={busy} onclick={() => onrelink?.(verdict)} data-anchor={a("relink")}>{relinkLabel}</Button>
    {/if}
    <Button size="line" disabled={busy} onclick={() => oncancel?.()} data-anchor={a("cancel")}>{verdict.ok ? "Cancel" : "Close"}</Button>
  </div>
{:else if waiting}
  <div class="answers" data-verdict="waiting">
    <Text variant="explain">◌ Still reading that file — {waiting}</Text>
    <Button size="line" disabled={busy} onclick={() => onretry?.()}>Check again</Button>
  </div>
{:else if typing}
  <div class="typed" use:focusField>
    <Input label="Where {name} is now" hideLabel size="path" mono fill {placeholder} bind:value={draft} onkeydown={(e) => e.key === "Enter" && submit()} data-missing-path={folder ? undefined : ""} data-missing-folder-path={folder ? "" : undefined} data-anchor={a("path")} />
    <Button size="field" disabled={busy || draft.trim() === ""} onclick={submit} data-anchor={a("check")}>Check</Button>
  </div>
  <Text variant="explain" data-anchor={a("path.note")}>{note}</Text>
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
