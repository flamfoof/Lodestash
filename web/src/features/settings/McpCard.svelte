<script lang="ts">
  import type { AgentTool, McpServerStatus } from "../../api/generated";
  import { Button, CopyField, Input, SectionCard, SectionHeading, SegmentedControl, SettingRow, StatePill, Switch, Text } from "../../ui";
  import { agentToolLine, agentToolsCount, mcpHostCommands, mcpLine, mcpPill, mcpPort, mcpTokenHome, VOCABULARY_POLICIES, vocabularyLine, type VocabularyPolicy } from "./settings";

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
   *
   * **Agent vocabulary** (ENGINE-API §8.5) is the person's `mcp_vocabulary_policy`: open, controlled
   * or extend with approval — for every agent plane, like the switches. Not yet drawn in the
   * prototype (`docs/design/DEVIATIONS.md`): a `SegmentedControl` in a `SettingRow` until it is.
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
  } = $props();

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
    <Text variant={status?.state === "failed" || status?.state === "restarting" ? "warning" : "label"} data-mcp-line>{mcpLine(status)}</Text>
    <form class="line" onsubmit={savePort}>
      <Input label="Port (1024–65535)" size="dense" inputmode="numeric" bind:value={typed} />
      <Button size="sm" type="submit" disabled={busy || wanted === null || wanted === status?.port}>Save port</Button>
      {#if typed.trim() && wanted === null}<Text variant="warning">Choose a port from 1024 to 65535.</Text>{/if}
    </form>
    {#if enabled}
      <CopyField label="ENDPOINT" value={endpoint} attrs={{ label: "settings.mcp.endpoint.label", box: "settings.mcp.endpoint.box", value: "settings.mcp.endpoint.value" }}>
        {#snippet actions()}<Button size="sm" aria-label="Copy the MCP endpoint" onclick={() => oncopy?.(endpoint, "the MCP endpoint")}>⧉ Copy</Button>{/snippet}
      </CopyField>
      <CopyField label="ACCESS TOKEN" value={token ?? "•".repeat(24)} tone="gold" attrs={{ value: "settings.mcp.token.value" }}>
        {#snippet actions()}
          {#if token}<Button size="sm" onclick={() => onhide?.()}>Hide</Button>{:else}<Button size="sm" onclick={() => onreveal?.()}>Show</Button>{/if}
          <Button size="sm" aria-label="Copy the MCP access token" onclick={() => oncopytoken?.()}>⧉ Copy</Button>
          <Button size="sm" disabled={busy} onclick={() => onregenerate?.()} data-anchor="settings.mcp.regenerate">↻ Regenerate</Button>
        {/snippet}
      </CopyField>
      <Text variant="note">{status ? mcpTokenHome(status.token_kept) : ""} Anyone holding it can call every tool the app allows.</Text>
      {#each hosts as host (host.host)}
        <CopyField label="ADD TO {host.host.toUpperCase()}" value={host.command} tone="plain" wrap>
          {#snippet actions()}<Button size="sm" aria-label="Copy the {host.host} command" onclick={() => oncopy?.(host.command, `the ${host.host} command`)}>⧉ Copy</Button>{/snippet}
        </CopyField>
      {/each}
      <Text variant="note">Each command reads the token from LODESTASH_MCP_TOKEN — set it to the copied token first. Lodestash registers nothing itself.</Text>
    {/if}
    {#if policy}
      <SettingRow title="Agent vocabulary" titleId="set-mcp-vocabulary" line={vocabularyLine(policy)}>
        {#snippet control()}<SegmentedControl size="sm" label="Agent vocabulary" options={VOCABULARY_POLICIES} value={policy} onchange={(v) => onpolicy?.(v)} data-mcp-vocabulary />{/snippet}
      </SettingRow>
    {/if}
    <div class="tools" data-mcp-tools>
      <SectionHeading text="ALLOWED ACTIONS" size="sm" note={count} flush textAttrs={{ "data-anchor": "settings.mcp.tools.label" }} />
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
</style>
