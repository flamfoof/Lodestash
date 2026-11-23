<script lang="ts">
  import { Button, EmptyState, Spinner } from "../ui";
  import type { EngineView } from "./services.svelte";

  /**
   * What the window shows while the engine is not serving a library (spec §4.2, §8): starting,
   * migrating, failed, unreachable, or this window signed out — so a slow start or a failure is
   * something the person can read, not a white window. Every state says what is happening and,
   * where there is something to do, offers it. Composition only; the looks are the primitives'.
   */
  let { view, onretry }: { view: Exclude<EngineView, { kind: "ready" }>; onretry?: () => void } = $props();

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

<main class="engine" data-engine={view.kind} aria-busy={copy.working ?? false}>
  <EmptyState icon="logo" title={copy.title} line={copy.line}>
    {#snippet action()}
      {#if copy.working}<Spinner label={copy.title} />{/if}
      {#if copy.retry}<Button onclick={() => onretry?.()}>Try again</Button>{/if}
    {/snippet}
  </EmptyState>
</main>

<style>
  /* Placement only: the message, centred in the window. */
  .engine {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100vh;
    min-width: var(--window-min-w);
    min-height: var(--window-min-h);
  }
</style>
