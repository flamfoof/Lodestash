<script lang="ts">
  import type { ProjectInfo } from "../../api/generated";
  import { Badge, Button, Divider, OptionRow, Popover, SectionHeading, Spinner, Text } from "../../ui";
  import { editorLabel } from "./projects";

  /**
   * The project switcher (UI-SPEC §16.1): the popover the top bar's project chip opens. EXPORT
   * TARGETS is one row per registered project — its dot, its name and editor, where it is on disk,
   * and a ✓ on the active one; choosing a row asks for that project to become the active one
   * (`set_active_project`), and the staging tray follows it.
   *
   * Each row ends with the gold `N staged` badge (when its tray holds anything) and the dim
   * `N imported` count (`list_projects`' `staged` / `imported`).
   *
   * It holds nothing: the rows are `projects`, and a choice is an intent. RECENT EXPORTS with its
   * undo is not drawn yet; **+ Connect Unity project…** is there, disabled, saying why (plan P7
   * Screens A, "API gaps").
   */
  let {
    open = $bindable(false),
    anchor,
    projects,
    loading = false,
    failure = null,
    connectBlocked,
    onpick,
    onconnect,
    onretry,
  }: {
    open?: boolean;
    /** The chip that opened it: where it hangs, and where focus returns. */
    anchor: HTMLElement | null | undefined;
    projects: readonly ProjectInfo[];
    loading?: boolean;
    /** Why the list could not be read; with `onretry`, offered again. */
    failure?: string | null;
    /** Why a project cannot be connected from here now; undefined when it can. */
    connectBlocked?: string;
    onpick?: (project: ProjectInfo) => void;
    onconnect?: () => void;
    onretry?: () => void;
  } = $props();
</script>

<Popover bind:open {anchor} label="Projects" id="project-switcher" flush data-project-switcher="">
  <div class="switcher">
    <div class="heading"><SectionHeading text="EXPORT TARGETS" flush /></div>
    {#if loading}
      <div class="state"><Spinner label="Loading projects" size="12" /></div>
    {:else if failure}
      <div class="state">
        <Text variant="warning">{failure}</Text>
        {#if onretry}<Button size="xs" onclick={onretry}>Try again</Button>{/if}
      </div>
    {:else if projects.length === 0}
      <div class="state"><Text variant="empty">No project is connected yet.</Text></div>
    {:else}
      <ul class="rows" aria-label="Export targets">
        {#each projects as project (project.id)}
          <li>
            <OptionRow
              title={project.name}
              note={editorLabel(project)}
              detail={project.project_path}
              dot={project.color ?? undefined}
              current={project.is_active}
              data-project={project.id}
              onclick={() => onpick?.(project)}
            >
              {#snippet trailing()}
                {#if project.staged}<Badge tone="gold" label="{project.staged} staged" data-staged>{project.staged} staged</Badge>{/if}
                {#if project.imported !== undefined}<span data-imported><Text variant="note">{project.imported} imported</Text></span>{/if}
              {/snippet}
            </OptionRow>
          </li>
        {/each}
      </ul>
    {/if}
    <Divider inset={false} />
    <div class="connect">
      <Button variant="dashed" size="sm" disabled={connectBlocked !== undefined} title={connectBlocked} onclick={() => onconnect?.()}>
        {#snippet leading()}+{/snippet}
        Connect Unity project…
      </Button>
    </div>
    <div class="foot">
      {#if connectBlocked}<Text variant="note">{connectBlocked}</Text>{/if}
      <Text variant="note">staging trays are per-project — switching never mixes picks</Text>
    </div>
  </div>
</Popover>

<style>
  /* Layout only. 310 px is the popover's drawn width, less its 6 px padding each side. */
  .switcher {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: calc(var(--tray-w) - var(--space-2));
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .heading {
    padding: var(--space-6) var(--space-10) 0;
  }

  .state {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-7) var(--space-10);
  }

  .connect {
    padding: 0 var(--space-4);
  }

  .foot {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-10) var(--space-6);
  }
</style>
