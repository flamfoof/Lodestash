<script lang="ts">
  import { tick, type ComponentProps } from "svelte";
  import type { AgentTool, ApiPreset, BridgeStatus, ExportBatch, ImportBatch, JobRow, McpServerStatus, ModelRow, ModelsStatus, PreviewQuality, Settings, SourceExcludeRow, SourceRow, StorageUsage, TaggerTest } from "../api/generated";
  import { deviceLabel, formatBytes } from "../features/asset/present";
  import { plural } from "../features/packages/packages";
  import { ago, endpointLocality, kbToMb, mbToKb, SIZE_DEFAULTS, vocabularyPolicy } from "../features/settings/settings";
  import { focusGuard } from "../features/settings/focusGuard";
  import McpCard from "../features/settings/McpCard.svelte";
  import SourcesCard from "../features/settings/SourcesCard.svelte";
  import { Button, ConfirmDialog, Input, ScreenHead, SectionCard, OptionTiles, SectionHeading, SettingRow, Spinner, Switch, Text } from "../ui";

  /**
   * Settings (UI-SPEC §11): one column of cards. WATCHED SOURCES (`SourcesCard`); IDENTIFY — the
   * device and the local models (download, remove) and auto-identify; ON-SCREEN QUALITY; FILE-SIZE
   * LABELS; MODEL CONTEXT PROTOCOL — the app's MCP server over HTTP (`McpCard`); CLOUD TAGGING —
   * the endpoint, its presets, a test, and the per-modality consent
   * (ADR-0020: image bytes leave only with their switch on, audio never, a loopback endpoint needs
   * none); STORAGE — the preview cache and the workspace; ENGINE BRIDGE — what agents can reach,
   * confirm before Remove, the first-run screen (bytes to agents are the MCP card's FILE BYTES TO
   * AGENTS since 2026-11-23); AGENT REQUESTS waiting for the
   * person; RECENT IMPORTS AND EXPORTS with their undo.
   *
   * It holds what is being typed and which question is open; every value is the engine's and every
   * change an intent. Removing models, reclaiming the workspace, undoing a run and regenerating the
   * MCP access token ask first.
   */
  let {
    sources = [],
    sourcesLoading = false,
    sourcesFailure = null,
    excludes = null,
    sourceBusy = [],
    models = null,
    settings = null,
    presets = [],
    storage = null,
    storageFailure = null,
    bridge = null,
    mcp = null,
    mcpToken = null,
    mcpTools = null,
    requests = [],
    imports = [],
    exports = [],
    tagger = null,
    busy = [],
    onaddsource,
    onwatch,
    onexcludes,
    onexclude,
    onunexclude,
    onrescan,
    onrelink,
    relinkTypingFor = null,
    onrelinkpath,
    missing = null,
    onmissing,
    missingActions = {},
    ondownload,
    onremovemodels,
    onsettings,
    ontest,
    onreclaim,
    onclearpreviews,
    onapprove,
    ondeny,
    onundoimport,
    onundoexport,
    onmcpreveal,
    onmcphide,
    onmcpcopy,
    onmcpcopytoken,
    onmcpregenerate,
    onmcptool,
    jump = null,
  }: {
    sources?: readonly SourceRow[];
    sourcesLoading?: boolean;
    sourcesFailure?: string | null;
    excludes?: { id: number; rows: readonly SourceExcludeRow[] | null } | null;
    sourceBusy?: readonly number[];
    models?: ModelsStatus | null;
    settings?: Settings | null;
    presets?: readonly ApiPreset[];
    storage?: StorageUsage | null;
    /** Why the storage could not be measured (the engine refuses rather than guesses). */
    storageFailure?: string | null;
    bridge?: BridgeStatus | null;
    /** The MCP server's state (`mcp_server_status`). */
    mcp?: McpServerStatus | null;
    /** The MCP access token, while the person has asked to see it. */
    mcpToken?: string | null;
    /** ALLOWED ACTIONS: every agent tool and its switch (`list_agent_tools`). */
    mcpTools?: AgentTool[] | null;
    /** Jobs waiting for the person's yes. */
    requests?: readonly JobRow[];
    imports?: readonly ImportBatch[];
    exports?: readonly ExportBatch[];
    /** The last test's answer. */
    tagger?: TaggerTest | null;
    /** What is under way, by name ("download:siglip", "reclaim", "test", "settings", …). */
    busy?: readonly string[];
    onaddsource?: () => void;
    onwatch?: (source: SourceRow, on: boolean) => void;
    onexcludes?: (source: SourceRow | null) => void;
    onexclude?: (source: SourceRow, kind: "folder" | "asset", value: string) => void;
    onunexclude?: (source: SourceRow, row: SourceExcludeRow) => void;
    onrescan?: (source: SourceRow) => void;
    onrelink?: (source: SourceRow) => void;
    /** A library relink's typed folder, where the app has no folder dialog (`SourcesCard`'s own). */
    relinkTypingFor?: ComponentProps<typeof SourcesCard>["relinkTypingFor"];
    onrelinkpath?: ComponentProps<typeof SourcesCard>["onrelinkpath"];
    /** WATCHED SOURCES' missing files (`SourcesCard`'s own props, passed through). */
    missing?: ComponentProps<typeof SourcesCard>["missing"];
    onmissing?: ComponentProps<typeof SourcesCard>["onmissing"];
    missingActions?: ComponentProps<typeof SourcesCard>["missingActions"];
    ondownload?: (model: ModelRow) => void;
    onremovemodels?: () => void;
    onsettings?: (patch: Partial<Settings>) => void;
    ontest?: () => void;
    onreclaim?: () => void;
    onclearpreviews?: () => void;
    onapprove?: (job: JobRow) => void;
    ondeny?: (job: JobRow) => void;
    onundoimport?: (batch: ImportBatch) => void;
    onundoexport?: (batch: ExportBatch) => void;
    onmcpreveal?: () => void;
    onmcphide?: () => void;
    onmcpcopy?: (text: string, what: string) => void;
    onmcpcopytoken?: () => void;
    onmcpregenerate?: () => void;
    /** Switch an agent tool on or off (`set_agent_tool`). */
    onmcptool?: (name: string, on: boolean) => void;
    /** Bring a card into view and move focus to it — `section` is its `data-settings`; `n` makes the same jump twice a new one. */
    jump?: { section: string; n: number } | null;
  } = $props();

  type Ask = { kind: "models" } | { kind: "reclaim" } | { kind: "import"; batch: ImportBatch } | { kind: "export"; batch: ExportBatch } | { kind: "mcp-token" };
  let asking = $state<Ask | null>(null);

  // A jump (the command palette's "Settings › …"): the card into view, focus on it. Some cards
  // are drawn only once the settings are read, so a jump waits for them, and is taken once.
  let jumped = 0;
  $effect(() => {
    const to = jump;
    void settings;
    if (!to || to.n === jumped) return;
    void tick().then(() => {
      const card = document.querySelector<HTMLElement>(`[data-screen="settings"] [data-settings="${to.section}"]`);
      if (!card || to.n === jumped) return;
      jumped = to.n;
      card.setAttribute("tabindex", "-1");
      card.scrollIntoView?.({ block: "start" });
      card.focus({ preventScroll: true });
    });
  });
  let endpoint = $state({ url: "", model: "", key: "", cap: "" });
  let sizes = $state({ m: "", l: "", xl: "", cap: "" });
  let seeded = $state(false);

  // The fields start from what is stored, once it is known; after that they are the person's.
  $effect(() => {
    if (!settings || seeded) return;
    endpoint = { url: settings.api_base_url ?? "", model: settings.api_model ?? "", key: "", cap: String(settings.api_max_per_run ?? 0) };
    sizes = { m: kbToMb(settings.m_kb), l: kbToMb(settings.l_kb), xl: kbToMb(settings.xl_kb), cap: kbToMb(settings.cap_kb) };
    seeded = true;
  });

  const isBusy = (key: string) => busy.includes(key);

  // Approve does nothing for a second after the window gains focus or becomes visible — a click
  // aimed at what was in front of it a moment ago is not the person's yes (`focusGuard`).
  const approval = focusGuard();
  $effect(() => () => approval.dispose());
  const approve = (job: JobRow) => {
    if (approval.ready()) onapprove?.(job);
  };
  const where = $derived(endpointLocality(endpoint.url));
  const installed = $derived((models?.models ?? []).some((m) => m.installed));

  function saveEndpoint(event: Event) {
    event.preventDefault();
    const cap = Number(endpoint.cap);
    onsettings?.({ api_base_url: endpoint.url.trim(), api_model: endpoint.model.trim() || null, api_max_per_run: Number.isFinite(cap) && cap >= 0 ? Math.round(cap) : undefined, ...(endpoint.key.trim() ? { api_key: endpoint.key.trim() } : {}) });
    endpoint = { ...endpoint, key: "" };
  }

  function saveSizes(event: Event) {
    event.preventDefault();
    const patch = { m_kb: mbToKb(sizes.m), l_kb: mbToKb(sizes.l), xl_kb: mbToKb(sizes.xl), cap_kb: mbToKb(sizes.cap) };
    if (Object.values(patch).some((v) => v === null)) return;
    onsettings?.(patch as Pick<Settings, "m_kb" | "l_kb" | "xl_kb" | "cap_kb">);
  }

  /** ON-SCREEN QUALITY's three tiles (UI-SPEC §11.3): each says what it costs. */
  const QUALITY: { value: PreviewQuality; label: string; detail: string }[] = [
    { value: "low", label: "Low", detail: "fast · pixelated grid" },
    { value: "medium", label: "Medium", detail: "balanced detail" },
    { value: "high", label: "High", detail: "sharp · heavier GPU" },
  ];

  const question = $derived.by(() => {
    if (!asking) return { title: "", message: "", confirm: "" };
    if (asking.kind === "models") return { title: "Remove the local models?", message: "Their files leave this machine's models folder. Identify cannot tag or search by meaning until they are downloaded again.", confirm: "Remove models" };
    if (asking.kind === "reclaim") return { title: "Reclaim the workspace?", message: `${formatBytes(storage?.reclaimable_bytes ?? 0)} in ${plural(storage?.reclaimable_folders ?? 0, "folder")} that no asset uses will be removed, and each is written to reclaimed.log. Nothing an asset opens from is touched.`, confirm: "Reclaim" };
    if (asking.kind === "mcp-token") return { title: "Regenerate the MCP access token?", message: "Every MCP host set up with the current token is refused from now on, until it is given the new one. A running server restarts on the new token.", confirm: "Regenerate" };
    if (asking.kind === "import") return { title: "Undo this import?", message: `The ${plural(asking.batch.file_count, "file")} it copied into ${asking.batch.project_name}${asking.batch.dest ? ` (${asking.batch.dest})` : ""} are removed from the project, and its records go. The library is untouched.`, confirm: "Undo import" };
    return { title: "Undo this export?", message: `The ${plural(asking.batch.files, "file")} it wrote into ${asking.batch.dest_path} are removed. The library is untouched.`, confirm: "Undo export" };
  });
</script>

<section class="screen" data-screen="settings" aria-label="Settings">
  <ScreenHead
    title="Settings"
    subtitle="Sources, the identify profile matched to your hardware, storage caps, and the live engine bridge."
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
  />
  <div class="scroll">
    <div class="column" data-anchor="settings.body">
      <SourcesCard
        {sources}
        loading={sourcesLoading}
        failure={sourcesFailure}
        {excludes}
        busy={sourceBusy}
        onadd={onaddsource}
        {onwatch}
        onopen={onexcludes}
        {onexclude}
        {onunexclude}
        {onrescan}
        {onrelink}
        {relinkTypingFor}
        {onrelinkpath}
        {missing}
        {onmissing}
        {missingActions}
      />

      <SectionCard heading="IDENTIFY PROFILE" description="What identifies your assets on this machine: the device it runs on and the local models it uses. Nothing here leaves the machine." data-anchor="settings.card.second" data-settings="identify">
        {#if !models}
          <Spinner label="Reading the models" size="16" />
        {:else}
          <div class="rows" data-settings-models>
            <SectionHeading
              size="sm"
              flush
              text="LOCAL MODELS"
              note="· inference runs on {deviceLabel(models.device)}{models.models_dir ? ` · kept in ${models.models_dir}` : ' · this profile has no models folder, so a download is refused'}"
              textAttrs={{ "data-anchor": "models.heading" }}
            />
            {#each models.models as model, i (model.id)}
              {@const first = i === 0}
              <SettingRow
                single
                title={model.label}
                line="{model.installed ? 'installed' : 'not downloaded'} · about {model.size_mb} MB"
                lineTone={model.installed ? "dim" : "warning"}
                attrs={first ? { row: "models.row", title: "models.row.name", line: "models.row.line" } : {}}
              >
                {#snippet control()}
                  {#if !model.installed}
                    <Button variant="quiet-gold" size="line" disabled={isBusy(`download:${model.id}`)} aria-label="Download {model.label}" onclick={() => ondownload?.(model)} data-anchor={first ? "models.download" : undefined}>Download</Button>
                  {/if}
                {/snippet}
              </SettingRow>
            {/each}
            {#if installed}<div class="end"><Button variant="danger" size="row" onclick={() => (asking = { kind: "models" })} data-anchor="models.remove">Remove models…</Button></div>{/if}
          </div>
        {/if}
        {#if settings}
          <div class="rows top">
            <SettingRow title="Auto-identify new files" titleId="set-auto" line="Run identify automatically when a watched source drops in a new asset.">
              {#snippet control()}<Switch checked={settings.auto_identify} labelledby="set-auto" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ auto_identify: on })} />{/snippet}
            </SettingRow>
          </div>
        {/if}
      </SectionCard>

      {#if settings}
        <SectionCard heading="ON-SCREEN QUALITY" description="How sharply models and textures render in the library grid — lower is lighter on the GPU. Full-size previews always render at full detail.">
          <OptionTiles label="On-screen quality" options={QUALITY} value={settings.preview_quality as PreviewQuality} disabled={isBusy("settings")} onchange={(v) => onsettings?.({ preview_quality: v })} data-settings="quality" />
        </SectionCard>

        <SectionCard heading="FILE-SIZE LABELS" description="The thresholds behind the S / M / L / XL badge on every thumbnail, in MB. Larger tiers keep a 128 KB gap, so what is stored can differ a little from what is typed." data-settings="sizes">
          {#snippet actions()}<Button size="sm" onclick={() => onsettings?.(SIZE_DEFAULTS)}>Reset defaults</Button>{/snippet}
          <form class="line" onsubmit={saveSizes}>
            <Input label="S → M, MB" size="dense" inputmode="decimal" bind:value={sizes.m} />
            <Input label="M → L, MB" size="dense" inputmode="decimal" bind:value={sizes.l} />
            <Input label="L → XL, MB" size="dense" inputmode="decimal" bind:value={sizes.xl} />
            <Input label="Cap, MB" size="dense" inputmode="decimal" bind:value={sizes.cap} />
            <Button size="sm" type="submit">Save</Button>
          </form>
        </SectionCard>

        <McpCard
          enabled={settings.mcp_http_enabled ?? false}
          status={mcp}
          token={mcpToken}
          busy={isBusy("settings") || isBusy("mcp")}
          ontoggle={(on) => onsettings?.({ mcp_http_enabled: on })}
          onport={(port) => onsettings?.({ mcp_http_port: port })}
          onreveal={onmcpreveal}
          onhide={onmcphide}
          oncopy={onmcpcopy}
          oncopytoken={onmcpcopytoken}
          onregenerate={() => (asking = { kind: "mcp-token" })}
          tools={mcpTools}
          toolsBusy={busy.filter((k) => k.startsWith("tool:")).map((k) => k.slice(5))}
          ontool={onmcptool}
          policy={vocabularyPolicy(settings.mcp_vocabulary_policy)}
          onpolicy={(p) => onsettings?.({ mcp_vocabulary_policy: p })}
          destinations={settings.agent_destinations ?? null}
          released={settings.agent_bytes_released ?? []}
          bytesOn={settings.mcp_bytes_enabled ?? false}
          onbytes={(on) => onsettings?.({ mcp_bytes_enabled: on })}
          ondestinations={(list) => onsettings?.({ agent_destinations: list })}
        />

        <SectionCard heading="CLOUD TAGGING" description="An OpenAI-compatible vision endpoint that tags what the local models cannot. Off unless you turn it on; each kind of content needs its own permission to leave this machine." data-settings="cloud">
          <div class="rows">
            <SettingRow title="Cloud tagging" titleId="set-cloud" line="Identify may ask the endpoint below for tags.">
              {#snippet control()}<Switch checked={settings.api_tagging_enabled ?? false} labelledby="set-cloud" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ api_tagging_enabled: on })} />{/snippet}
            </SettingRow>
            <SettingRow title="Allow image bytes to leave this machine" titleId="set-images" line="Images — and pictures rendered from models, materials and sprites — go to a remote endpoint only with this on. Audio never leaves. An endpoint on this machine needs no permission.">
              {#snippet control()}<Switch checked={settings.remote_image_bytes ?? false} labelledby="set-images" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ remote_image_bytes: on })} />{/snippet}
            </SettingRow>
            {#if presets.length}
              <div class="line" role="group" aria-label="Endpoint presets">
                <Text variant="note">presets</Text>
                {#each presets as preset (preset.label)}
                  <Button size="sm" onclick={() => (endpoint = { ...endpoint, url: preset.base_url })} title={preset.model_hint}>{preset.label}{preset.free ? " · free" : ""}</Button>
                {/each}
              </div>
            {/if}
            <form class="grid" onsubmit={saveEndpoint}>
              <Input label="Endpoint" size="dense" placeholder="https://… or http://localhost:…" bind:value={endpoint.url} />
              <Input label="Model" size="dense" placeholder={presets.find((p) => p.base_url === endpoint.url)?.model_hint ?? "the vision model's id"} bind:value={endpoint.model} />
              <Input label="API key" size="dense" type="password" autocomplete="off" placeholder={settings.api_key_configured ? "stored — type to replace" : "not set"} bind:value={endpoint.key} />
              <Input label="Most assets per run (0: no cap)" size="dense" inputmode="numeric" bind:value={endpoint.cap} />
              <div class="line">
                <Button size="sm" type="submit" disabled={isBusy("settings")}>Save endpoint</Button>
                {#if settings.api_key_configured}<Button size="sm" variant="quiet-danger" onclick={() => onsettings?.({ clear_api_key: true })}>Forget the key</Button>{/if}
                <span class="grow"></span>
                <Text variant="note" data-endpoint-where>{where ? (where.local ? `${where.host} — this machine: nothing leaves it` : `${where.host} — remote`) : "no endpoint"}</Text>
                <Button size="sm" disabled={isBusy("test")} onclick={() => ontest?.()} title={where && !where.local ? `Sends one short text request to ${where.host}` : undefined}>Test{where && !where.local ? " (sends a request)" : ""}</Button>
              </div>
            </form>
            {#if tagger}
              <div data-tagger={tagger.ok ? "ok" : "error"}><Text variant={tagger.ok ? "label" : "warning"}>{tagger.ok ? `Answered${tagger.endpoint ? ` from ${tagger.endpoint}` : ""}: ${tagger.reply ?? ""}` : (tagger.error ?? "No answer")}</Text></div>
            {/if}
          </div>
        </SectionCard>
      {/if}

      <SectionCard heading="STORAGE" description="The preview cache regenerates; the workspace holds what was pulled out of packs, and only what nothing uses is ever reclaimed." data-settings="storage">
        {#if storageFailure}
          <Text variant="warning">{storageFailure}</Text>
        {:else if !storage}
          <Spinner label="Measuring storage" size="16" />
        {:else}
          <div class="rows">
            <SettingRow title="Preview cache" line="{formatBytes(storage.preview_cache_bytes)} in {plural(storage.preview_cache_files, 'file')} — thumbnails and viewer scratch">
              {#snippet control()}<Button size="sm" disabled={isBusy("previews") || storage.preview_cache_files === 0} onclick={() => onclearpreviews?.()}>Clear preview cache</Button>{/snippet}
            </SettingRow>
            {#if settings}
              <SettingRow title="Auto-purge over cap" titleId="set-purge" line="Drop the oldest previews when the cache passes {settings.preview_cache_cap_gb} GB (checked at start-up).">
                {#snippet control()}<Switch checked={settings.auto_purge_preview_cache} labelledby="set-purge" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ auto_purge_preview_cache: on })} />{/snippet}
              </SettingRow>
              <SettingRow title="Keep every extracted pack cached" titleId="set-keep" line="Otherwise a pack's extracted files are reclaimed once nothing uses them; each pack also has its own mark (Packages ◉ Stats).">
                {#snippet control()}<Switch checked={settings.cache_extracted} labelledby="set-keep" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ cache_extracted: on })} />{/snippet}
              </SettingRow>
            {/if}
            <SettingRow title="Workspace" line={storage.reclaimable_bytes > 0 ? `${formatBytes(storage.reclaimable_bytes)} is not referenced by the catalog · ${plural(storage.reclaimable_folders, "folder")} left behind` : `nothing to reclaim · ${plural(storage.kept_folders, "folder")} in use`}>
              {#snippet control()}<Button size="sm" disabled={isBusy("reclaim") || storage.reclaimable_bytes === 0} onclick={() => (asking = { kind: "reclaim" })}>Reclaim…</Button>{/snippet}
            </SettingRow>
            {#each storage.packs as pack (pack.id)}
              <SettingRow title={pack.name} line="{plural(pack.files, 'file')} extracted · {pack.keep_cached ? 'kept' : 'evictable'}{pack.archive_present ? '' : ' · archive missing — never reclaimed (Retarget… in Packages)'}" />
            {/each}
          </div>
        {/if}
      </SectionCard>

      {#if settings}
        <SectionCard heading="ENGINE BRIDGE" description="What agents and the Unity plugin can reach, and how this window asks before it acts." data-settings="bridge">
          <div class="rows">
            <Text variant="label" data-bridge>{bridge ? (bridge.live ? `Listening on 127.0.0.1:${bridge.port ?? "?"} · API v1 · ${bridge.tools_enabled} of ${bridge.tools_total} agent tools on${bridge.agent_producer ? ` · agents tag as ${bridge.agent_producer}` : ""}` : "Not listening") : "…"}</Text>
            <SettingRow title="Confirm before Remove" titleId="set-confirm" line="Ask first when assets are removed from the library. Their files always stay on disk.">
              {#snippet control()}<Switch checked={settings.confirm_before_trash} labelledby="set-confirm" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ confirm_before_trash: on })} />{/snippet}
            </SettingRow>
            <SettingRow title="Show the first-run setup screen" titleId="set-onboarding" line="The welcome panel, at a launch while the catalog has no library. Dismissing it turns this off.">
              {#snippet control()}<Switch checked={!settings.skip_onboarding} labelledby="set-onboarding" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ skip_onboarding: !on })} />{/snippet}
            </SettingRow>
          </div>
        </SectionCard>
      {/if}

      <SectionCard heading="AGENT REQUESTS" description="An agent asking to write files or tags waits here for your yes. Approving never confirms an asset." data-settings="requests">
        <div class="rows">
          {#each requests as job (job.job_id)}
            <SettingRow title={job.label} line="asked by {job.origin}">
              {#snippet control()}
                <span class="line">
                  <Button size="sm" disabled={isBusy(`job:${job.job_id}`)} onclick={() => ondeny?.(job)}>Deny</Button>
                  <Button size="sm" variant="outline-success" disabled={isBusy(`job:${job.job_id}`)} onclick={() => approve(job)}>Approve</Button>
                </span>
              {/snippet}
            </SettingRow>
          {:else}
            <Text variant="note">No request is waiting.</Text>
          {/each}
        </div>
      </SectionCard>

      <SectionCard heading="RECENT IMPORTS AND EXPORTS" description="What was copied out of the library lately. Undo removes the files a run copied; the library is untouched." data-settings="history">
        <div class="rows">
          {#each imports as batch (batch.batch_id)}
            <SettingRow title="✓ {plural(batch.file_count, 'file')} → {batch.project_name}{batch.dest ? ` / ${batch.dest}` : ''}" line="imported {ago(batch.imported_at)}">
              {#snippet control()}<Button size="sm" disabled={isBusy(`undo:${batch.batch_id}`)} aria-label="Undo the import of {batch.file_count} files into {batch.project_name}" onclick={() => (asking = { kind: "import", batch })}>↩ Undo</Button>{/snippet}
            </SettingRow>
          {/each}
          {#each exports as batch (batch.batch_id)}
            <SettingRow title="⤓ {plural(batch.files, 'file')} → {batch.dest_path}" line="exported {ago(batch.exported_at)}" mono>
              {#snippet control()}<Button size="sm" disabled={isBusy(`undo:${batch.batch_id}`)} aria-label="Undo the export of {batch.files} files to {batch.dest_path}" onclick={() => (asking = { kind: "export", batch })}>↩ Undo</Button>{/snippet}
            </SettingRow>
          {/each}
          {#if imports.length === 0 && exports.length === 0}<Text variant="note">Nothing has been imported or exported yet.</Text>{/if}
        </div>
      </SectionCard>
    </div>
  </div>
</section>

<ConfirmDialog
  open={asking !== null}
  title={question.title}
  message={question.message}
  confirmLabel={question.confirm}
  destructive
  onconfirm={() => {
    const a = asking;
    asking = null;
    if (a?.kind === "models") onremovemodels?.();
    else if (a?.kind === "reclaim") onreclaim?.();
    else if (a?.kind === "import") onundoimport?.(a.batch);
    else if (a?.kind === "export") onundoexport?.(a.batch);
    else if (a?.kind === "mcp-token") onmcpregenerate?.();
  }}
  oncancel={() => (asking = null)}
/>

<style>
  /* Layout only. */
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  .column {
    display: flex;
    flex-direction: column;
    gap: var(--space-14);
    max-width: var(--settings-max-w);
    padding: var(--space-16) var(--space-20);
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .top {
    margin-top: var(--space-8);
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }

  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-8);
  }

  .grid .line {
    grid-column: 1 / -1;
  }

  .end {
    display: flex;
    justify-content: flex-end;
  }

  .grow {
    flex: 1;
  }
</style>
