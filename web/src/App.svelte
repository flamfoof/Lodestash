<script lang="ts">
  import EngineScreen from "./app/EngineScreen.svelte";
  import LibraryApp from "./app/LibraryApp.svelte";
  import type { Services } from "./app/services.svelte";
  import ToastHost from "./app/ToastHost.svelte";

  /**
   * The app (spec §8–§9): the engine's status decides what the window shows. While the engine is
   * not `ready` — starting, migrating, failed, unreachable, or this window signed out — that is
   * the engine screen; once it is, the shell and its screens. A screen mounts only on a ready
   * engine, so it never has to draw "no engine", and unmounts when the engine goes away, so no
   * stale library is left on screen as if it were current.
   *
   * `services` is made by `main.ts` before this mounts: the change feed is already listening.
   */
  let { services }: { services: Services } = $props();

  const view = $derived(services.engine.view);
</script>

{#if view.kind === "ready"}
  <LibraryApp {services} />
{:else}
  <EngineScreen {view} onretry={() => void services.probe()} />
{/if}

<ToastHost toasts={services.toasts} />
