<script lang="ts">
  import { Button, ConfirmDialog, EmptyState, Spinner } from "../ui";
  import type { EngineView } from "./services.svelte";

  /**
   * What the window shows while the engine is not serving a library (spec §4.2, §8): starting,
   * migrating, failed, unreachable, or this window signed out — so a slow start or a failure is
   * something the person can read, not a white window. Every state says what is happening and,
   * where there is something to do, offers it. Composition only; the looks are the primitives'.
   *
   * A damaged catalog (`catalog_damaged`, DATA-MODEL §13, ADR-0041) offers the newest good backup:
   * **Restore this backup…** asks first (the destructive confirm — what changed since the backup
   * is not in it), and `onrestore` is the person's act. Drawn as the prototype's `damaged` and
   * `damaged+ask`.
   */
  let {
    view,
    onretry,
    onrestore,
  }: {
    view: Exclude<EngineView, { kind: "ready" }>;
    onretry?: () => void;
    /** Restore the backup named `file`; resolves to why it was refused, or `null`. */
    onrestore?: (file: string) => Promise<string | null>;
  } = $props();

  /** `1 Dec 2026, 09:30`, the person's own clock. */
  function backupTime(secs: number): string {
    return new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).format(new Date(secs * 1000));
  }

  /** `1 Dec 2026` */
  function backupDay(secs: number): string {
    return new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" }).format(new Date(secs * 1000));
  }

  const backup = $derived(view.kind === "failed" && view.code === "catalog_damaged" ? (view.backup ?? null) : null);
  const damaged = $derived(view.kind === "failed" && view.code === "catalog_damaged");
  let asking = $state(false);
  let restoring = $state(false);
  let refused = $state<string | null>(null);

  async function restore() {
    if (!backup || !onrestore) return;
    restoring = true;
    refused = null;
    refused = await onrestore(backup.file);
    restoring = false;
  }

  const copy = $derived.by((): { title: string; line: string; working?: boolean; retry?: boolean } => {
    switch (view.kind) {
      case "connecting":
        return { title: "Connecting to Lodestash…", line: "Waiting for the app to answer.", working: true };
      case "starting":
        return { title: "Lodestash is starting…", line: "Opening your library.", working: true };
      case "migrating":
        return {
          title: "Updating your library…",
          line: `Upgrading the catalog from version ${view.from} to ${view.to}. This runs once; keep the app open.`,
          working: true,
        };
      case "failed":
        if (damaged) {
          if (restoring) return { title: "Restoring your library…", line: "Moving the damaged catalog aside and bringing the backup in.", working: true };
          return {
            title: "Your library’s catalog is damaged",
            line: backup
              ? `It failed its integrity check, so Lodestash did not open it. The newest good backup is from ${backupTime(backup.taken_at)} — ${backup.file}. Restoring it moves the damaged file aside; nothing is deleted.${refused ? ` ${refused}` : ""}`
              : "It failed its integrity check, so Lodestash did not open it, and there is no good backup beside it. Close Lodestash and keep a copy of the catalog file before trying anything on it.",
          };
        }
        return { title: "The library could not be opened", line: `${view.message} (${view.code})`, retry: true };
      case "unreachable":
        return { title: "Lodestash is not answering", line: `The app may be closed or restarting. ${view.message}`, retry: true };
      case "signed-out":
        return {
          title: "This window is signed out",
          line: "Its session has ended. Open Lodestash again from the app — a new window signs in by itself.",
          retry: true,
        };
      case "refused":
        return { title: "Lodestash refused this window", line: `${view.message} (${view.code})`, retry: true };
    }
  });
</script>

<main class="engine" data-engine={view.kind} data-anchor={damaged ? "engine" : undefined} aria-busy={copy.working ?? false}>
  <EmptyState
    icon="logo"
    title={copy.title}
    line={copy.line}
    data-anchor={damaged ? "engine.empty" : undefined}
    markAttrs={{ "data-anchor": damaged ? "engine.mark" : undefined }}
    titleAttrs={{ "data-anchor": damaged ? "engine.title" : undefined }}
    lineAttrs={{ "data-anchor": damaged ? "engine.line" : undefined }}
  >
    {#snippet action()}
      {#if copy.working}<Spinner label={copy.title} />{/if}
      {#if copy.retry}<Button onclick={() => onretry?.()}>Try again</Button>{/if}
      {#if damaged && backup && !restoring}
        <Button variant="primary" size="state" onclick={() => (asking = true)} data-anchor="engine.restore">Restore this backup…</Button>
      {/if}
    {/snippet}
  </EmptyState>
</main>

{#if backup}
  <ConfirmDialog
    bind:open={asking}
    destructive
    title={`Restore the backup from ${backupDay(backup.taken_at)}?`}
    message={`The damaged catalog is moved aside, never deleted, and the backup is copied into its place. Tags, confirmations and collections from after ${backupTime(backup.taken_at)} are not in it.`}
    confirmLabel="Restore backup"
    onconfirm={() => void restore()}
  />
{/if}

<style>
  /* Placement only: the message, centred in the window. */
  .engine {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100vh;
    min-width: var(--window-min-w);
    min-height: var(--window-min-h);
    background: var(--ls-bg);
  }
</style>
