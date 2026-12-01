<script lang="ts">
  import ApprovalFlow from "./app/ApprovalFlow.svelte";
  import EngineScreen from "./app/EngineScreen.svelte";
  import JobFollower from "./app/JobFollower.svelte";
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
   * The jobs a screen asked to hear the end of are followed here, beside the screens rather than
   * in one (`JobFollower`): leaving a screen does not lose what its job did. So is the agent
   * approval prompt (`ApprovalFlow`, UI-SPEC §11.6b): a request opens it over whatever is shown.
   *
   * `services` is made by `main.ts` before this mounts: the change feed is already listening.
   */
  let { services }: { services: Services } = $props();

  const view = $derived(services.engine.view);
</script>

{#if view.kind === "ready"}
  <LibraryApp {services} />
  <JobFollower {services} />
  <ApprovalFlow {services} />
{:else}
  <EngineScreen {view} onretry={() => void services.probe()} onrestore={(file) => services.restoreBackup(file)} />
{/if}

<ToastHost toasts={services.toasts} />
