<script lang="ts">
  import { ApiError } from "../api/client";
  import type { ImportBatch, ProjectInfo } from "../api/generated";
  import { frameMutations, frameResources } from "../data/frame";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { alreadyConnected, DESTINATIONS, folderName, nextDot, type ProjectCandidate } from "../features/projects/connect";
  import ConnectWizard from "../features/projects/ConnectWizard.svelte";
  import { HISTORY_ASKED, projectHistory, undoneLine, undoQuestion } from "../features/projects/projects";
  import ProjectSwitcher from "../features/projects/ProjectSwitcher.svelte";
  import { ConfirmDialog } from "../ui";
  import { CONNECT_CANDIDATES_GAP } from "./gaps";
  import type { Services } from "./services.svelte";

  /**
   * The project switcher on the engine (UI-SPEC §16.1): `list_projects`, read while the popover or
   * the wizard is open, and a choice as `set_active_project`. The staging tray, the chip and every
   * card's "imported" mark follow from the catalog's change — nothing here tells them.
   *
   * RECENT EXPORTS is `recent_imports` (it has no project filter: the newest 50 are read and the
   * active project's kept), and **↩ undo** asks, then `undo_import`.
   *
   * **+ Connect Unity project…** is the wizard (UI-SPEC §17): ⌕ Browse is `pick_folder`; **Connect
   * project →** is `register_project` (the engine makes it the active project and gives it its
   * tray), then `update_project` for its destination and — for a project new to the catalog — its
   * dot. No operation lists candidate folders or reads a folder's `ProjectVersion.txt`, so step 1
   * offers none and says why (`gaps.ts`).
   */
  let { services, open = $bindable(false), anchor }: { services: Services; open?: boolean; anchor: HTMLElement | null } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = frameResources(client);
  const writes = {
    ...frameMutations(client),
    register: opMutation(client, "register_project", ["catalog"]),
    project: opMutation(client, "update_project", ["catalog"]),
    undoImport: opMutation(client, "undo_import", ["catalog"]),
  };

  let wizard = $state(false);
  let picked = $state<ProjectCandidate | null>(null);
  let dest = $state<string>(DESTINATIONS[0]);
  let connecting = $state(false);
  let asking = $state<ImportBatch | null>(null);
  let undoing = $state<string[]>([]);

  const projects = useResource(cache, () => (open || wizard ? reads.projects() : null));
  const batches = useResource(cache, () => (open ? opResource(client, "recent_imports", { limit: HISTORY_ASKED }, ["catalog"]) : null));
  const list = $derived(projects.data?.projects ?? []);
  const active = $derived(list.find((p) => p.is_active) ?? null);
  const history = $derived(projectHistory(batches.data?.batches ?? [], active?.id));

  /** Run a write; a refusal with nowhere else to be said is a toast. The answer, or null. */
  async function attempt<T>(work: () => Promise<T>): Promise<T | null> {
    try {
      return await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      return null;
    }
  }

  async function pick(project: ProjectInfo) {
    open = false;
    if (project.is_active) return;
    if (await attempt(() => mutations.run(writes.activate, { project_id: project.id }))) toasts.show(`Now exporting to ${project.name} — its staging tray is showing`);
  }

  function startConnect() {
    open = false; // the popover hands focus back to the chip; the wizard returns it there
    picked = null;
    dest = DESTINATIONS[0];
    wizard = true;
  }

  async function browse() {
    let path: string | null | undefined;
    try {
      path = (await client.call("pick_folder", { title: "Choose the Unity project's folder" }, { signal: new AbortController().signal })).data.path;
    } catch (e) {
      return services.report(e as ApiError);
    }
    if (!path) return; // cancelled
    const known = alreadyConnected(list, path);
    picked = { name: known?.name ?? folderName(path), path, unity: true, unity_version: known?.unity_version ?? null, pipeline: known?.pipeline ?? null };
    if (known?.dest_subfolder) dest = `Assets/${known.dest_subfolder}`;
  }

  async function connect(subfolder: string) {
    const chosen = picked;
    if (!chosen) return;
    const known = alreadyConnected(list, chosen.path);
    // Chosen before the registration: the list it is counted from is the one the person saw.
    const dot = known?.color ? null : nextDot(list);
    connecting = true;
    try {
      const registered = await attempt(() => mutations.run(writes.register, { project_path: chosen.path, unity_version: chosen.unity_version ?? null, pipeline: chosen.pipeline ?? null }));
      if (!registered) return;
      const id = (registered.data as { project_id?: unknown } | null)?.project_id;
      wizard = false;
      if (typeof id !== "number") {
        toasts.show(`Connected ${chosen.name} — its destination could not be set: the app did not say which project it registered`, { tone: "warning" });
        return;
      }
      const prefs = { project_id: id, dest_subfolder: subfolder, ...(dot ? { color: dot } : {}) };
      const saved = await attempt(() => mutations.run(writes.project, prefs));
      if (saved) toasts.show(`✓ Connected ${chosen.name} — exports land in Assets/${subfolder}/`, { tone: "success" });
      else toasts.show(`Connected ${chosen.name}, but its destination was not saved — set it in the staging tray`, { tone: "warning" });
    } finally {
      connecting = false;
    }
  }

  async function undo(batch: ImportBatch) {
    undoing = [...undoing, batch.batch_id];
    try {
      const done = await attempt(() => mutations.run(writes.undoImport, { batch_id: batch.batch_id }));
      if (done) toasts.show(undoneLine(done.data, batch.project_name), { tone: done.data.failed ? "warning" : "gold" });
    } finally {
      undoing = undoing.filter((id) => id !== batch.batch_id);
    }
  }

  const question = $derived(asking ? undoQuestion(asking) : null);
</script>

<ProjectSwitcher
  bind:open
  {anchor}
  projects={list}
  loading={open && projects.data === undefined && projects.error === null}
  failure={projects.data === undefined ? (projects.error?.message ?? null) : null}
  {history}
  historyFor={active?.name ?? null}
  {undoing}
  onpick={pick}
  onconnect={startConnect}
  onundo={(batch) => {
    open = false;
    asking = batch;
  }}
  onretry={() => void projects.refetch()}
/>

<ConnectWizard
  bind:open={wizard}
  bind:dest
  {picked}
  noCandidates={CONNECT_CANDIDATES_GAP}
  existing={picked ? alreadyConnected(list, picked.path) : undefined}
  busy={connecting}
  anchored
  onbrowse={() => void browse()}
  onback={() => (picked = null)}
  onconnect={(sub) => void connect(sub)}
/>

{#if question}
  <ConfirmDialog
    open={asking !== null}
    title={question.title}
    message={question.message}
    confirmLabel={question.confirm}
    destructive
    onconfirm={() => {
      const batch = asking;
      asking = null;
      if (batch) void undo(batch);
    }}
    oncancel={() => (asking = null)}
  />
{/if}
