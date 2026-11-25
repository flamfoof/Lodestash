<script lang="ts">
  import type { ProjectInfo } from "../../api/generated";
  import { Button, Dialog, DialogHead, FolderRow, Input, PillButton, SectionHeading, StatList, Text, TextLink } from "../../ui";
  import { candidateBadge, destSubfolder, DESTINATIONS, detailRows, type ProjectCandidate } from "./connect";

  /**
   * Connect a Unity project (UI-SPEC §17): a two-step modal from the switcher's **+ Connect Unity
   * project…**.
   *
   * 1. **Pick folder** — `candidates` (a Unity project can be picked; a folder that is not one is
   *    drawn disabled, saying so) and **⌕ Browse elsewhere…** (`onbrowse`: the app's folder
   *    dialog). Without candidates the step says why there are none and Browse is the way in.
   * 2. **Confirm** — the folder said back (`picked`), what is known of its editor and pipeline,
   *    DESTINATION FOLDER (three presets and a field under `Assets/`, checked as it is typed), and
   *    **← Back** · **Connect project →** (`onconnect` with the subfolder under `Assets/`).
   *
   * It holds only the destination as typed; which step is showing is `picked`, the caller's.
   * `existing` is the project already registered at that folder, if any: connecting it again
   * makes it the active project, and the step says so. `anchored` marks the parts the contract
   * gate measures.
   */
  let {
    open = $bindable(false),
    candidates = [],
    noCandidates,
    picked = null,
    existing,
    busy = false,
    anchored = false,
    dest = $bindable(DESTINATIONS[0]),
    onpick,
    onbrowse,
    onback,
    onconnect,
    onclose,
  }: {
    open?: boolean;
    candidates?: readonly ProjectCandidate[];
    /** Why there are no candidates, when the reason is that nothing can look for them. */
    noCandidates?: string;
    /** The folder chosen: step 2 while there is one. */
    picked?: ProjectCandidate | null;
    existing?: ProjectInfo;
    /** Connecting has been asked for and not yet answered. */
    busy?: boolean;
    anchored?: boolean;
    /** The destination as typed or chosen, with its `Assets/` prefix. */
    dest?: string;
    onpick?: (candidate: ProjectCandidate) => void;
    onbrowse?: () => void;
    onback?: () => void;
    onconnect?: (subfolder: string) => void;
    onclose?: () => void;
  } = $props();

  const a = (name: string) => (anchored ? name : undefined);
  const firstOn = $derived(candidates.findIndex((c) => c.unity));
  const firstOff = $derived(candidates.findIndex((c) => !c.unity));
  const checked = $derived(destSubfolder(dest));
  /** The first preset that is not the one chosen: the gate measures an unchosen pill on it. */
  const firstOther = $derived(DESTINATIONS.findIndex((d) => d !== dest));
</script>

<Dialog
  bind:open
  title="Connect a Unity project"
  size="wizard"
  scrimAttrs={{ "data-anchor": a("connect.scrim") }}
  panelAttrs={{ "data-anchor": a("connect"), "data-connect": picked ? "confirm" : "pick" }}
  {onclose}
>
  {#snippet head({ titleId, close })}
    <DialogHead
      title="Connect a Unity project"
      {titleId}
      note={picked ? "step 2 / 2 · confirm" : "step 1 / 2 · pick folder"}
      onclose={close}
      markAttrs={{ "data-anchor": a("connect.mark") }}
      titleAttrs={{ "data-anchor": a("connect.title") }}
      noteAttrs={{ "data-anchor": a("connect.step") }}
      closeAttrs={{ "data-anchor": a("connect.close") }}
    />
  {/snippet}

  {#if !picked}
    <p class="lead">
      <Text variant="lead" data-anchor={a("connect.caption")}>
        Pick the project folder — the one with <Text variant="code" data-anchor={a("connect.caption.file")}>ProjectSettings/ProjectVersion.txt</Text>, which names its editor. Nothing is written until you export.
      </Text>
    </p>
    {#if candidates.length > 0}
      <ul class="candidates" aria-label="Folders found">
        {#each candidates as c, i (c.path)}
          {@const said = candidateBadge(c)}
          <li>
            <FolderRow
              name={c.name}
              path={c.path}
              badge={said.badge}
              meta={said.meta}
              kind={c.unity ? "choice" : "off"}
              title={c.unity ? undefined : `${c.name} has no ProjectSettings folder — it is not a Unity project`}
              data-anchor={i === firstOn ? a("connect.candidate") : i === firstOff ? a("connect.candidate.off") : undefined}
              markAttrs={{ "data-anchor": i === firstOn ? a("connect.candidate.mark") : undefined }}
              nameAttrs={{ "data-anchor": i === firstOn ? a("connect.candidate.name") : i === firstOff ? a("connect.candidate.off.name") : undefined }}
              pathAttrs={{ "data-anchor": i === firstOn ? a("connect.candidate.path") : undefined }}
              badgeAttrs={{ "data-anchor": i === firstOn ? a("connect.candidate.badge") : i === firstOff ? a("connect.candidate.off.badge") : undefined }}
              metaAttrs={{ "data-anchor": i === firstOn ? a("connect.candidate.meta") : undefined }}
              onclick={() => c.unity && onpick?.(c)}
            />
          </li>
        {/each}
      </ul>
    {:else}
      <p class="none" data-connect-none>
        <Text variant="empty">{noCandidates ?? "No Unity project was found nearby — browse to the project's folder."}</Text>
      </p>
    {/if}
    <div class="browse">
      <TextLink tone="dim" hover="arcane" size="11" onclick={() => onbrowse?.()} data-anchor={a("connect.browse")}>⌕ Browse elsewhere…</TextLink>
    </div>
  {:else}
    <p class="lead tight">
      <Text variant="lead" data-anchor={a("connect.lead")}>
        {picked.unity_version || picked.pipeline ? "Project detected — confirm where exports land." : "Folder chosen — confirm where exports land."}
      </Text>
    </p>
    <div class="found">
      <FolderRow
        kind="found"
        name={picked.name}
        path={picked.path}
        data-anchor={a("connect.found")}
        markAttrs={{ "data-anchor": a("connect.found.mark") }}
        nameAttrs={{ "data-anchor": a("connect.found.name") }}
        pathAttrs={{ "data-anchor": a("connect.found.path") }}
      />
    </div>
    {#if existing}
      <p class="note" data-connect-existing>
        <Text variant="note">Already connected as {existing.name}{existing.is_active ? " — it is the active project" : " — connecting makes it the active project again"}.</Text>
      </p>
    {/if}
    <div class="details">
      <StatList size="sm" rows={detailRows(picked)} anchors={{ row: a("connect.detail"), key: a("connect.detail.key"), value: a("connect.detail.value") }} />
    </div>
    <SectionHeading text="DESTINATION FOLDER" textAttrs={{ "data-anchor": a("connect.dest.heading") }} />
    <div class="presets" role="group" aria-label="Destination presets">
      {#each DESTINATIONS as preset, i (preset)}
        <PillButton
          size="path"
          tone={dest === preset ? "on" : "off"}
          pressed={dest === preset}
          onclick={() => (dest = preset)}
          data-anchor={dest === preset ? a("connect.dest.on") : i === firstOther ? a("connect.dest") : undefined}
        >
          {preset}
        </PillButton>
      {/each}
    </div>
    <div class="field">
      <Text variant="prefix" data-anchor={a("connect.dest.prefix")}>{picked.name} /</Text>
      <Input label="Destination folder" hideLabel size="form" mono fill bind:value={dest} aria-invalid={!checked.ok} data-anchor={a("connect.dest.field")} />
    </div>
    {#if !checked.ok}
      <!-- Refused as drawn (contract state `connect+refused`): the field's edge red, why under it, Connect waiting. -->
      <p class="problem" role="alert"><Text variant="refusal" data-anchor={a("connect.dest.why")}>{checked.why}</Text></p>
    {/if}
    <div class="actions">
      <Button variant="secondary" size="step" onclick={() => onback?.()} data-anchor={a("connect.back")}>← Back</Button>
      <span class="go">
        <Button variant="primary" size="block" disabled={busy || !checked.ok} onclick={() => checked.ok && onconnect?.(checked.value)} data-anchor={a(checked.ok ? "connect.go" : "connect.connect")}>
          {busy ? "Connecting…" : "Connect project →"}
        </Button>
      </span>
    </div>
  {/if}
</Dialog>

<style>
  /* Layout only: the prototype's rhythm between the parts of each step. */
  .lead {
    margin: 0 0 var(--space-14);
  }

  .lead.tight {
    margin-bottom: var(--space-12);
  }

  .candidates {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .none {
    margin: 0;
  }

  .browse {
    display: flex;
    margin-top: var(--space-12);
  }

  .found {
    margin-bottom: var(--space-12);
  }

  .note {
    margin: calc(-1 * var(--space-6)) 0 var(--space-10);
  }

  .details {
    margin-bottom: var(--space-14);
  }

  .presets {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-6);
    margin-bottom: var(--space-8);
  }

  .field {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-bottom: var(--space-16);
  }

  .problem {
    margin: calc(-1 * var(--space-10)) 0 var(--space-16);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .go {
    display: flex;
    flex: 1;
    min-width: 0;
  }
</style>
