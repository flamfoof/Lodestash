<script lang="ts">
  import type { AgentDestination, AgentTool, McpServerStatus } from "../../api/generated";
  import { Banner, Button, CopyField, Input, SectionCard, SectionHeading, SegmentedControl, SettingRow, SettingWell, StatePill, Switch, Text } from "../../ui";
  import { agentToolLine, agentToolsCount, bytesSummary, destinationAdded, destinationEdit, destinationTokenLine, mcpHostCommands, mcpLine, mcpPill, mcpPort, mcpTokenHome, NEW_DESTINATION, producerLine, producerProblem, readOnlyUnavailable, VOCABULARY_POLICIES, vocabularyLine, type DestinationTokenAction, type VocabularyPolicy } from "./settings";

  /**
   * MODEL CONTEXT PROTOCOL (UI-SPEC §11.5): the app's MCP server over HTTP. The pill and the line
   * say what it is doing (listening, starting, stopped and why, unavailable and why); **Enable MCP
   * server** starts and stops it; the port is the person's. Switched on, it shows the ENDPOINT, the
   * ACCESS TOKEN — hidden until **Show**, copied with **⧉ Copy**, replaced with **↻ Regenerate**
   * (asked first, by the screen) — and each host's registration command, which reads the token from
   * `LODESTASH_MCP_TOKEN` rather than carrying it. Nothing here registers anything: the commands are
   * for the person to run.
   *
   * **ALLOWED ACTIONS** is one switch per agent tool, as the engine lists them (`list_agent_tools`,
   * the operation catalog's order). It is shown whether or not the HTTP server is on: the switches
   * decide what every agent caller may call — this server, a host's own stdio server, the REST API.
   * Beside its heading, **◇ Read-only** (R14, ADR-0039 §7) switches off at once every tool whose
   * catalog effect is not a read, and leaves the reads as they are; it is inert (struck, its
   * reason its tooltip) once every such tool is off. The screen writes it and offers Undo.
   *
   * After them, as the prototype draws the card (UI-SPEC §11.5):
   *
   * **AGENT VOCABULARY** (ENGINE-API §8.5) is the person's `mcp_vocabulary_policy` — Open · Extend
   * with approval · Controlled, for every agent plane like the switches — with a line per stop.
   * Above it, **Agent producer** (R9; ENGINE-API §8.3): the name an agent's tag writes, reviews and
   * proposals are credited to, as `ai:<name>` — typed, checked as the engine checks it, and
   * **Save**d with the settings; blank clears it, and agents can then write no tags.
   *
   * **FILE BYTES TO AGENTS** (ADR-0032): **Send file bytes to agents** is the master switch
   * (`mcp_bytes_enabled`); off, everything under it is inert and agents get metadata only. Then
   * each destination the person names — **Destination**: a name and ◉ Local · ☁ Remote, a label
   * of theirs, not something Lodestash can check — with its **Images & 3D previews**
   * (`visual_bytes`) and **Audio** (`audio_bytes`) consents. Marked remote, a destination's audio
   * is withheld and locked off; nothing else changes. With none set up, one blank destination is
   * shown, and changing it creates it. The engine cannot tell which host is asking, so every agent
   * gets only what every destination allows: the summary line is the engine's own answer
   * (`agent_bytes_released`). A destination carried over from the one old switch shows a notice;
   * **Review →** puts the focus on its name, and the notice is answered by changing it — or by
   * leaving the name as it is (kept as it is) — or removing it. Several destinations are the
   * app's own (the drawing has one): each is drawn the same way, with **Remove**, and
   * **+ Add destination** after them (`docs/design/DEVIATIONS.md`). Under each stored destination,
   * **Own access token** (ADR-0044): none — its host uses the server's token — with **+ Own token**,
   * or dots until **Show** (the token is the screen's, asked for then), **⧉ Copy**, **↻ Regenerate**
   * and **Revoke** (the last two asked first, by the screen). These stay live while the master
   * switch is off: a host's access can be taken away whatever its bytes.
   *
   * It holds what is typed in the port field; the token it is handed is shown only while `token` is
   * set (the screen forgets it on Hide, a regenerate and leaving the screen).
   */
  let {
    enabled,
    status,
    token = null,
    busy = false,
    tools = null,
    toolsBusy = [],
    ontoggle,
    onport,
    onreveal,
    onhide,
    oncopy,
    oncopytoken,
    onregenerate,
    ontool,
    policy = null,
    onpolicy,
    producer = null,
    onproducer,
    destinations = null,
    released = [],
    bytesOn = false,
    onbytes,
    ondestinations,
    onreadonly,
    readonlyBusy = false,
    destinationTokens = {},
    tokenBusy = [],
    ondestinationtoken,
  }: {
    /** The toggle as stored. */
    enabled: boolean;
    status: McpServerStatus | null;
    /** The access token, while the person has asked to see it. */
    token?: string | null;
    busy?: boolean;
    /** ALLOWED ACTIONS: every agent tool and its switch; null while it is read. */
    tools?: AgentTool[] | null;
    /** Tools whose switch is being saved. */
    toolsBusy?: string[];
    ontoggle?: (on: boolean) => void;
    onport?: (port: number) => void;
    onreveal?: () => void;
    onhide?: () => void;
    /** Copy `text` (an endpoint, a command); `what` names it in the toast. */
    oncopy?: (text: string, what: string) => void;
    oncopytoken?: () => void;
    onregenerate?: () => void;
    /** Switch the agent tool `name` on or off. */
    ontool?: (name: string, on: boolean) => void;
    /** The vocabulary policy as stored; null while the settings are read. */
    policy?: VocabularyPolicy | null;
    onpolicy?: (policy: VocabularyPolicy) => void;
    /** The agent producer as stored (`""`: none); null while the settings are read. */
    producer?: string | null;
    /** Store this producer (`""` clears it). */
    onproducer?: (id: string) => void;
    /** The agent destinations as stored (ADR-0032); null while the settings are read. */
    destinations?: AgentDestination[] | null;
    /** What an agent receives now, as the engine answers it (`agent_bytes_released`). */
    released?: string[];
    /** The master switch, `mcp_bytes_enabled`. */
    bytesOn?: boolean;
    onbytes?: (on: boolean) => void;
    /** Store this destination list — the whole list, as the person left it. */
    ondestinations?: (list: AgentDestination[]) => void;
    /** ALLOWED ACTIONS' Read-only preset. */
    onreadonly?: () => void;
    /** The preset's write is being saved. */
    readonlyBusy?: boolean;
    /** Destinations' own tokens the person asked to see, by destination id. */
    destinationTokens?: Record<string, string>;
    /** Destinations whose token is being changed. */
    tokenBusy?: string[];
    ondestinationtoken?: (destination: AgentDestination, action: DestinationTokenAction) => void;
  } = $props();

  const uid = $props.id();
  /** What is drawn: the stored destinations, or one blank one to set up. */
  const shown = $derived(destinations && destinations.length > 0 ? destinations : [NEW_DESTINATION]);
  const stored = (i: number) => !!destinations && i < destinations.length;
  const carried = $derived(shown.findIndex((d) => d.carried_over));
  const summary = $derived(bytesSummary(released, bytesOn, destinations ?? []));
  const inert = $derived(busy || !bytesOn);
  const WHERE = [
    { value: "local", label: "◉ Local", title: "The agent runs on this machine" },
    { value: "remote", label: "☁ Remote", title: "The agent sends what it reads to another machine" },
  ] as const;
  /** The carried-over destination whose name Review → put the focus on. */
  let reviewing = $state<number | null>(null);

  const save = (list: AgentDestination[]) => ondestinations?.(list);
  /** Destination `i` changed — the blank one becomes the first stored. */
  function edit(i: number, patch: Partial<AgentDestination>) {
    save(stored(i) ? destinationEdit(destinations!, i, patch) : destinationEdit([NEW_DESTINATION], 0, patch));
  }
  function rename(i: number, event: Event) {
    const name = (event.currentTarget as HTMLInputElement).value.trim();
    if (name !== shown[i].name) edit(i, { name });
  }
  /** Leaving the name Review → focused, unchanged, keeps the destination as it is: answered. */
  function left(i: number, event: Event) {
    const name = (event.currentTarget as HTMLInputElement).value.trim();
    if (reviewing === i && name === shown[i].name && shown[i].carried_over) edit(i, {});
    reviewing = null;
  }
  function review() {
    reviewing = carried;
    document.getElementById(`${uid}-dest-${carried}`)?.focus();
  }

  /** What is typed in the producer field, seeded from what is stored. */
  let producerTyped = $state("");
  let producerSeeded = $state<string | null>(null);
  $effect(() => {
    if (producer === null || producer === producerSeeded) return;
    producerTyped = producer;
    producerSeeded = producer;
  });
  const producerRefusal = $derived(producerProblem(producerTyped));
  const producerChanged = $derived(producer !== null && producerTyped.trim() !== producer);
  function saveProducer(event: Event) {
    event.preventDefault();
    if (producerChanged && !producerRefusal) onproducer?.(producerTyped.trim());
  }

  let typed = $state("");
  let seeded = $state(false);
  $effect(() => {
    if (!status || seeded) return;
    typed = String(status.port);
    seeded = true;
  });

  const pill = $derived(mcpPill(status));
  const port = $derived(status?.port ?? 4319);
  const endpoint = $derived(status?.endpoint ?? `http://127.0.0.1:${port}/mcp`);
  const wanted = $derived(mcpPort(typed));
  const hosts = $derived(mcpHostCommands(endpoint));
  const count = $derived(tools ? agentToolsCount(tools) : "");

  function savePort(event: Event) {
    event.preventDefault();
    if (wanted !== null && wanted !== status?.port) onport?.(wanted);
  }
</script>

<SectionCard
  heading="MODEL CONTEXT PROTOCOL"
  description="Expose Lodestash to your own agents over MCP, so a client can identify assets and tag traits directly in your library. The server listens on this machine only, and only for a client holding its access token."
  data-settings="mcp"
  data-anchor="settings.mcp"
  headingAttrs={{ "data-anchor": "settings.mcp.heading" }}
>
  {#snippet actions()}<StatePill label={pill.label} tone={pill.tone} data-mcp-state={status?.state ?? "unknown"} data-anchor="settings.mcp.pill" />{/snippet}
  <div class="rows">
    <SettingRow title="Enable MCP server" titleId="set-mcp" line="Serves the Lodestash tools over a local MCP endpoint on port {port}." attrs={{ row: "settings.mcp.toggle", main: "settings.mcp.toggle.main", title: "settings.mcp.toggle.title", line: "settings.mcp.toggle.line" }}>
      {#snippet control()}<Switch checked={enabled} labelledby="set-mcp" disabled={busy} onchange={(on) => ontoggle?.(on)} data-anchor="settings.mcp.switch" />{/snippet}
    </SettingRow>
    <Text variant={status?.state === "failed" || status?.state === "restarting" ? "warning" : "label"} data-mcp-line data-anchor="settings.mcp.line">{mcpLine(status)}</Text>
    <form class="line" onsubmit={savePort}>
      <Input label="Port (1024–65535)" size="dense" inputmode="numeric" bind:value={typed} labelAttrs={{ "data-anchor": "settings.mcp.port.label" }} data-anchor="settings.mcp.port" />
      <Button size="sm" type="submit" disabled={busy || wanted === null || wanted === status?.port} data-anchor="settings.mcp.port.save">Save port</Button>
      {#if typed.trim() && wanted === null}<Text variant="warning">Choose a port from 1024 to 65535.</Text>{/if}
    </form>
    {#if enabled}
      <CopyField label="ENDPOINT" value={endpoint} attrs={{ label: "settings.mcp.endpoint.label", box: "settings.mcp.endpoint.box", value: "settings.mcp.endpoint.value" }}>
        {#snippet actions()}<Button size="sm" aria-label="Copy the MCP endpoint" onclick={() => oncopy?.(endpoint, "the MCP endpoint")}>⧉ Copy</Button>{/snippet}
      </CopyField>
      <CopyField label="ACCESS TOKEN" value={token ?? "•".repeat(24)} tone="gold" attrs={{ value: "settings.mcp.token.value" }}>
        {#snippet actions()}
          {#if token}<Button size="sm" onclick={() => onhide?.()}>Hide</Button>{:else}<Button size="sm" onclick={() => onreveal?.()} data-anchor="settings.mcp.token.show">Show</Button>{/if}
          <Button size="sm" aria-label="Copy the MCP access token" onclick={() => oncopytoken?.()} data-anchor="settings.mcp.token.copy">⧉ Copy</Button>
          <Button size="sm" disabled={busy} onclick={() => onregenerate?.()} data-anchor="settings.mcp.regenerate">↻ Regenerate</Button>
        {/snippet}
      </CopyField>
      <Text variant="note" data-anchor="settings.mcp.token.note">{status ? mcpTokenHome(status.token_kept) : ""} Anyone holding it can call every tool the app allows.</Text>
      {#each hosts as host, h (host.host)}
        <CopyField label="ADD TO {host.host.toUpperCase()}" value={host.command} tone="plain" wrap attrs={h === 0 ? { label: "settings.mcp.host.label", box: "settings.mcp.host.box" } : {}}>
          {#snippet actions()}<Button size="sm" aria-label="Copy the {host.host} command" onclick={() => oncopy?.(host.command, `the ${host.host} command`)} data-anchor={h === 0 ? "settings.mcp.host.copy" : undefined}>⧉ Copy</Button>{/snippet}
        </CopyField>
      {/each}
      <Text variant="note">Each command reads the token from LODESTASH_MCP_TOKEN — set it to the copied token first. Lodestash registers nothing itself.</Text>
    {/if}
    <div class="tools" data-mcp-tools>
      <div class="head">
        <SectionHeading text="ALLOWED ACTIONS" size="sm" note={count} flush textAttrs={{ "data-anchor": "settings.mcp.tools.label" }} noteAttrs={{ "data-anchor": "settings.mcp.tools.count" }} />
        {#if tools}<span class="end"><Button size="sm" unavailable={readOnlyUnavailable(tools)} disabled={readonlyBusy} title="Switch off every tool that changes the library, starts a job or waits for your approval" onclick={() => onreadonly?.()} data-mcp-readonly data-anchor="settings.mcp.tools.readonly">◇ Read-only</Button></span>{/if}
      </div>
      <Text variant="note">What any agent may call — through this server, a host's own stdio server or the app's API alike. A tool switched off answers that it is disabled.</Text>
      {#if tools === null}
        <Text variant="note">Reading the tools…</Text>
      {:else}
        {#each tools as tool, i (tool.name)}
          {@const first = i === 0}
          <SettingRow title={tool.name} line={agentToolLine(tool)} titleId="set-mcp-tool-{tool.name}" code attrs={first ? { row: "settings.mcp.tool", main: "settings.mcp.tool.main", title: "settings.mcp.tool.name", line: "settings.mcp.tool.line" } : {}}>
            {#snippet control()}<Switch checked={tool.enabled} labelledby="set-mcp-tool-{tool.name}" disabled={toolsBusy.includes(tool.name)} onchange={(on) => ontool?.(tool.name, on)} data-mcp-tool={tool.name} data-anchor={first ? "settings.mcp.tool.switch" : undefined} />{/snippet}
          </SettingRow>
        {/each}
      {/if}
    </div>
    {#if policy}
      <div class="tools" data-mcp-vocabulary>
        <SectionHeading text="AGENT VOCABULARY" size="sm" flush textAttrs={{ "data-anchor": "settings.mcp.vocab.label" }} />
        {#if producer !== null}
          <form onsubmit={saveProducer} data-mcp-producer>
            <SettingWell title="Agent producer" titleId="{uid}-producer" line={producerRefusal ?? producerLine(producer)} lineTone={producerRefusal ? "warning" : "dim"} attrs={{ well: "settings.mcp.producer", title: "settings.mcp.producer.title", line: "settings.mcp.producer.line" }}>
              {#snippet control()}
                <Input id="{uid}-producer-field" label="Agent producer" hideLabel size="row" fill placeholder="a name — e.g. codex@this-pc" bind:value={producerTyped} disabled={busy} autocomplete="off" aria-invalid={producerRefusal ? "true" : undefined} data-mcp-producer-field data-anchor="settings.mcp.producer.field" />
                <Button size="sm" type="submit" disabled={busy || !producerChanged || producerRefusal !== null} data-anchor="settings.mcp.producer.save">Save</Button>
              {/snippet}
            </SettingWell>
          </form>
        {/if}
        <SettingWell title="Tags an agent may write" titleId="{uid}-vocab" line={vocabularyLine(policy)} attrs={{ well: "settings.mcp.vocab", title: "settings.mcp.vocab.title", line: "settings.mcp.vocab.line" }}>
          {#snippet control()}<span class="end"><SegmentedControl size="xs" label="Tags an agent may write" options={VOCABULARY_POLICIES} value={policy} onchange={(v) => onpolicy?.(v)} anchors={{ on: "settings.mcp.vocab.on", off: "settings.mcp.vocab.off" }} /></span>{/snippet}
        </SettingWell>
      </div>
    {/if}
    {#if destinations}
      <div class="tools" data-mcp-destinations>
        <SectionHeading text="FILE BYTES TO AGENTS" size="sm" flush textAttrs={{ "data-anchor": "settings.mcp.bytes.label" }} />
        {#if carried >= 0}
          <Banner boxed mark="!" action={{ label: "Review →", onclick: review }} actionAttrs={{ "data-anchor": "settings.mcp.carried.action" }} data-anchor="settings.mcp.carried" data-mcp-carried>
            Carried over — this profile sent bytes to agents before destinations existed, so images and audio stay on for an unnamed host. Review: say where the agent runs.
          </Banner>
        {/if}
        <SettingRow single title="Send file bytes to agents" titleId="{uid}-bytes" line="Off: an agent gets metadata only — names, tags and sizes, never a preview or a file." attrs={{ row: "settings.mcp.bytes.master" }}>
          {#snippet control()}<Switch checked={bytesOn} labelledby="{uid}-bytes" disabled={busy} onchange={(on) => onbytes?.(on)} data-mcp-bytes data-anchor="settings.mcp.bytes.switch" />{/snippet}
        </SettingRow>
        <div class="tools" class:inert={!bytesOn} title={bytesOn ? undefined : "Switch on Send file bytes to agents first"}>
          {#each shown as d, i (d.id || `new-${i}`)}
            {@const first = i === 0}
            <div class="tools" data-mcp-destination={d.id}>
              <SettingWell title="Destination" titleId="{uid}-where-{i}" line="A label you set: Lodestash cannot see where a client runs, so this is not a security boundary. Marked remote, it is never sent audio." attrs={first ? { well: "settings.mcp.dest", line: "settings.mcp.dest.line" } : i === 1 ? { well: "settings.mcp.dest.second" } : {}}>
                {#snippet control()}
                  <Input id="{uid}-dest-{i}" label="Destination name" hideLabel size="row" fill placeholder="where the agent runs — e.g. Codex on this PC" value={d.name} disabled={inert} onchange={(e: Event) => rename(i, e)} onblur={(e: Event) => left(i, e)} data-anchor={first ? "settings.mcp.dest.field" : undefined} />
                  <SegmentedControl size="xs" label="Where the agent runs" options={[...WHERE]} value={d.remote ? "remote" : "local"} disabled={inert} onchange={(v) => edit(i, { remote: v === "remote" })} anchors={first ? { on: "settings.mcp.dest.where.on" } : {}} data-mcp-where />
                  {#if stored(i)}<Button size="sm" disabled={inert} aria-label="Remove the destination {d.name || 'unnamed'}" onclick={() => save(destinations!.filter((_, j) => j !== i))} data-anchor={first ? "settings.mcp.dest.remove" : undefined}>Remove</Button>{/if}
                {/snippet}
              </SettingWell>
              <SettingRow single title="Images & 3D previews" term="visual_bytes" titleId="{uid}-visual-{i}" line="Preview renders, textures and sprites — as MCP images, resource reads, REST previews and files." attrs={first ? { row: "settings.mcp.consent", term: "settings.mcp.consent.key" } : {}}>
                {#snippet control()}<Switch checked={d.visual_bytes ?? false} labelledby="{uid}-visual-{i}" disabled={inert} onchange={(on) => edit(i, { visual_bytes: on })} data-mcp-visual data-anchor={first ? "settings.mcp.consent.switch" : undefined} />{/snippet}
              </SettingRow>
              <SettingRow single title="Audio" term="audio_bytes" titleId="{uid}-audio-{i}" line={d.remote ? "⊘ Never sent to a destination you marked remote." : "Sound files and their waveforms."} lineTone={d.remote ? "muted" : "dim"} attrs={first && d.remote ? { line: "settings.mcp.consent.locked" } : {}}>
                {#snippet control()}<Switch checked={!d.remote && (d.audio_bytes ?? false)} labelledby="{uid}-audio-{i}" disabled={inert || d.remote} title={d.remote ? "Audio never goes to a remote destination" : undefined} onchange={(on) => edit(i, { audio_bytes: on })} data-mcp-audio />{/snippet}
              </SettingRow>
              {#if stored(i)}
                {@const own = d.own_token ?? false}
                {@const shownToken = destinationTokens[d.id ?? ""]}
                {@const tokenBusyHere = busy || tokenBusy.includes(d.id ?? "")}
                {@const who = d.name || "this destination"}
                <div data-mcp-destination-token={d.id}>
                  <SettingWell title="Own access token" titleId="{uid}-token-{i}" line={destinationTokenLine(own)} attrs={first ? { well: "settings.mcp.dest.token", title: "settings.mcp.dest.token.title", line: "settings.mcp.dest.token.line" } : {}}>
                    {#snippet control()}
                      <span class="fill"><Text variant={own ? "secret" : "secret-none"} data-anchor={first ? (own ? "settings.mcp.dest.token.value" : "settings.mcp.dest.token.none") : undefined}>{own ? (shownToken ?? "•".repeat(24)) : "none — uses the server's token"}</Text></span>
                      {#if own}
                        {#if shownToken}<Button size="sm" onclick={() => ondestinationtoken?.(d, "hide")}>Hide</Button>{:else}<Button size="sm" disabled={tokenBusyHere} onclick={() => ondestinationtoken?.(d, "reveal")}>Show</Button>{/if}
                        <Button size="sm" aria-label="Copy the access token of {who}" disabled={tokenBusyHere} onclick={() => ondestinationtoken?.(d, "copy")}>⧉ Copy</Button>
                        <Button size="sm" disabled={tokenBusyHere} onclick={() => ondestinationtoken?.(d, "regenerate")} data-anchor={first ? "settings.mcp.dest.token.regenerate" : undefined}>↻ Regenerate</Button>
                        <Button size="sm" disabled={tokenBusyHere} aria-label="Revoke the access token of {who}" onclick={() => ondestinationtoken?.(d, "revoke")}>Revoke</Button>
                      {:else}
                        <Button size="sm" disabled={tokenBusyHere} aria-label="Give {who} its own access token" onclick={() => ondestinationtoken?.(d, "create")} data-mcp-token-create data-anchor={first ? "settings.mcp.dest.token.create" : undefined}>+ Own token</Button>
                      {/if}
                    {/snippet}
                  </SettingWell>
                </div>
              {/if}
            </div>
          {/each}
          {#if destinations.length > 0}<span class="line"><Button size="sm" disabled={inert} onclick={() => save(destinationAdded(destinations))} data-mcp-add-destination data-anchor="settings.mcp.dest.add">+ Add destination</Button></span>{/if}
        </div>
        <span class="line" data-mcp-released><Text variant={summary.on ? "state-on" : "state"} aria-hidden="true">{summary.on ? "●" : "○"}</Text><Text variant={summary.on ? "state-on" : "state"} data-anchor="settings.mcp.bytes.summary">{summary.text}</Text></span>
      </div>
    {/if}
  </div>
</SectionCard>

<style>
  /* Layout only. */
  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-9);
  }

  .tools {
    display: flex;
    flex-direction: column;
    gap: var(--space-9);
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-8);
  }

  .end {
    margin-left: auto;
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .fill {
    flex: 1;
    min-width: 0;
  }

  .inert {
    opacity: var(--op-60);
  }
</style>
