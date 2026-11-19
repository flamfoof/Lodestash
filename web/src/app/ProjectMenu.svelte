<script lang="ts">
  import { ApiError } from "../api/client";
  import type { ProjectInfo } from "../api/generated";
  import { frameMutations, frameResources } from "../data/frame";
  import { useResource } from "../data/query.svelte";
  import ProjectSwitcher from "../features/projects/ProjectSwitcher.svelte";
  import { CONNECT_PROJECT_GAP } from "./gaps";
  import type { Services } from "./services.svelte";

  /**
   * The project switcher on the engine (UI-SPEC §16.1): `list_projects`, read while the popover is
   * open, and a choice as `set_active_project`. The staging tray, the chip and every card's
   * "imported" mark follow from the catalog's change — nothing here tells them.
   */
  let { services, open = $bindable(false), anchor }: { services: Services; open?: boolean; anchor: HTMLElement | null } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = frameResources(client);
  const writes = frameMutations(client);

  const projects = useResource(cache, () => (open ? reads.projects() : null));

  async function pick(project: ProjectInfo) {
    open = false;
    if (project.is_active) return;
    try {
      await mutations.run(writes.activate, { project_id: project.id });
      toasts.show(`Now exporting to ${project.name} — its staging tray is showing`);
    } catch (e) {
      if (e instanceof ApiError && e.policy === "inline") toasts.error(e);
      else if (!(e instanceof ApiError)) throw e;
    }
  }
</script>

<ProjectSwitcher
  bind:open
  {anchor}
  projects={projects.data?.projects ?? []}
  loading={open && projects.data === undefined && projects.error === null}
  failure={projects.data === undefined ? (projects.error?.message ?? null) : null}
  connectBlocked={CONNECT_PROJECT_GAP}
  onpick={pick}
  onretry={() => void projects.refetch()}
/>
