<script lang="ts">
  import { ApiError } from "../api/client";
  import type { ImportBatch, ProjectInfo } from "../api/generated";
  import { frameMutations, frameResources } from "../data/frame";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { alreadyConnected, DESTINATIONS, nextDot, noCandidatesLine, type ProjectCandidate } from "../features/projects/connect";
  import ConnectWizard from "../features/projects/ConnectWizard.svelte";
  import { HISTORY_SHOWN, projectHistory, undoneLine, undoQuestion } from "../features/projects/projects";
  import ProjectSwitcher from "../features/projects/ProjectSwitcher.svelte";
  import { ConfirmDialog } from "../ui";
  import type { Services } from "./services.svelte";

  /**
   * The project switcher on the engine (UI-SPEC §16.1): `list_projects`, read while the popover or
   * the wizard is open, and a choice as `set_active_project`. The staging tray, the chip and every
   * card's "imported" mark follow from the catalog's change — nothing here tells them.
   *
   * RECENT EXPORTS is `recent_imports {project_id, limit: 4}` for the active project, and **↩ undo**
   * asks, then `undo_import`.
   *
   * **+ Connect Unity project…** is the wizard (UI-SPEC §17): step 1's rows are
   * `project_candidates` (an engine that did not look — not the person's own profile — says so);
   * ⌕ Browse is `pick_folder`, then `inspect_project_folder` for what the folder's files say (its
   * editor and pipeline for step 2; a folder that is not a Unity project is refused there).
   * **Connect project →** is one `register_project {project_path, dest_subfolder, color, …}` — the
   * engine makes it the active project, gives it its tray and sets its destination and, for a
   * project new to the catalog, its dot.
   */
  let {
    services,
    open = $bindable(false),
    wizard = $bindable(false),
    anchor,
  }: {
    services: Services;
    open?: boolean;
    /** The Connect wizard is open (the first-run panel steps aside while it is). */
    wizard?: boolean;
    anchor: HTMLElement | null;
  } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = frameResources(client);
  const writes = {
    ...frameMutations(client),
    register: opMutation(client, "register_project", ["catalog"]),
    undoImport: opMutation(client, "undo_import", ["catalog"]),
  };

  let picked = $state<ProjectCandidate | null>(null);
  let dest = $state<string>(DESTINATIONS[0]);
  let connecting = $state(false);
  let asking = $state<ImportBatch | null>(null);
  let undoing = $state<string[]>([]);

  const projects = useResource(cache, () => (open || wizard ? reads.projects() : null));
  const list = $derived(projects.data?.projects ?? []);
  const active = $derived(list.find((p) => p.is_active) ?? null);
  const activeId = $derived(active?.id ?? null);
  const batches = useResource(cache, () => (open && activeId !== null ? opResource(client, "recent_imports", { project_id: activeId, limit: HISTORY_SHOWN }, ["catalog"]) : null));
  const history = $derived(projectHistory(batches.data?.batches ?? [], activeId));
  // Step 1's rows: read while the wizard is open (a project connected elsewhere leaves the list).
  const candidates = useResource(cache, () => (wizard ? opResource(client, "project_candidates", {}, ["catalog", "config"]) : null));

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

  /** Open the Connect wizard from elsewhere (the first-run panel's **+ Connect a Unity project…**). */
  export function connectProject() {
    startConnect();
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
    const chosen = path;
    const known = alreadyConnected(list, chosen);
    // What the folder's own files say (`inspect_project_folder`); a folder that is not a Unity
    // project is said, and step 1 stays. If it cannot be read, what the catalog knows stands in.
    let read: ProjectCandidate | null = null;
    try {
      read = (await client.call("inspect_project_folder", { path: chosen }, { signal: new AbortController().signal })).data;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      services.report(e);
      return;
    }
    if (!read.unity) {
      toasts.show(`${read.name} has no ProjectSettings folder — it is not a Unity project`, { tone: "warning" });
      return;
    }
    picked = { ...read, name: known?.name ?? read.name, unity_version: read.unity_version ?? known?.unity_version ?? null, pipeline: read.pipeline ?? known?.pipeline ?? null };
    if (known?.dest_subfolder) dest = `Assets/${known.dest_subfolder}`;
  }

  function choose(candidate: ProjectCandidate) {
    const known = alreadyConnected(list, candidate.path);
    picked = candidate;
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
      // One write: the engine registers, activates and sets the destination and dot together — a
      // refused destination or colour leaves no project behind.
      const registered = await attempt(() =>
        mutations.run(writes.register, { project_path: chosen.path, unity_version: chosen.unity_version ?? null, pipeline: chosen.pipeline ?? null, dest_subfolder: subfolder, ...(dot ? { color: dot } : {}) }),
      );
      if (!registered) return;
      wizard = false;
      toasts.show(`✓ Connected ${chosen.name} — exports land in Assets/${subfolder}/`, { tone: "success" });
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
  candidates={candidates.data?.candidates ?? []}
  noCandidates={candidates.data ? noCandidatesLine(candidates.data.searched) : candidates.error ? candidates.error.message : "Looking for Unity projects…"}
  onpick={choose}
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
