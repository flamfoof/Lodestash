<script lang="ts">
  import { tick, type ComponentProps } from "svelte";
  import type { AgentDestination, AgentTool, ApiPreset, AppInfo, AppPlace, BridgeStatus, ExportBatch, ImportBatch, JobRow, McpServerStatus, ModelRow, ModelsStatus, PreviewQuality, Settings, SourceExcludeRow, SourceRow, StorageUsage, TaggerTest, WorkspacePack } from "../api/generated";
  import { deviceLabel, formatBytes } from "../features/asset/present";
  import { plural } from "../features/packages/packages";
  import { ago, endpointLocality, previewCap, SIZE_DEFAULTS, taggerAnswer, testTitle, vocabularyPolicy, type DestinationTokenAction } from "../features/settings/settings";
  import { modelLine } from "../features/settings/models";
  import SizeTrack from "../features/settings/SizeTrack.svelte";
  import { focusGuard } from "../features/settings/focusGuard";
  import AboutCard from "../features/settings/AboutCard.svelte";
  import McpCard from "../features/settings/McpCard.svelte";
  import SourcesCard from "../features/settings/SourcesCard.svelte";
  import { Button, CapMeter, ConfirmDialog, Input, ScreenHead, SectionCard, OptionTiles, SectionHeading, SettingRow, Spinner, Switch, Text } from "../ui";

  /**
   * Settings (UI-SPEC §11): one column of cards. WATCHED SOURCES (`SourcesCard`); IDENTIFY — the
   * device and the local models (download, remove) and auto-identify; ON-SCREEN QUALITY; FILE-SIZE
   * LABELS; MODEL CONTEXT PROTOCOL — the app's MCP server over HTTP (`McpCard`); CLOUD TAGGING —
   * the endpoint, its presets, a test, and the per-modality consent
   * (ADR-0020: image bytes leave only with their switch on, audio never, a loopback endpoint needs
   * none); PREVIEW CACHE and EXTRACTED PACKS — WORKSPACE (UI-SPEC §11.6's two storage cards: the
   * cap, auto-purge and Clear; keep-cached, Reclaim… and the packs, a pack whose archive has gone
   * with Retarget…); ENGINE BRIDGE — what agents can reach,
   * confirm before Remove, the first-run screen (bytes to agents are the MCP card's FILE BYTES TO
   * AGENTS since 2026-11-23); AGENT REQUESTS waiting for the
   * person; RECENT IMPORTS AND EXPORTS with their undo; ABOUT — the build, the data folders, the
   * licence and help (`AboutCard`, UI-SPEC §11.8).
   *
   * The last four are drawn (designs 2 §16; contract states `settings+cloud`, `+cloud+tested`,
   * `+storage`, `+requests`): every row a well in the *Auto-identify* row's shape, the cloud
   * fields a 2 × 2 grid under caps labels, Save endpoint / Test as the line buttons with Test's
   * answer beside them, Approve the green outline (an approval is not the screen's main action).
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
    destinationTokens = {},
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
    onretarget,
    onapprove,
    ondeny,
    onreview,
    onundoimport,
    onundoexport,
    onmcpreveal,
    onmcphide,
    onmcpcopy,
    onmcpcopytoken,
    onmcpregenerate,
    onmcptool,
    onmcpreadonly,
    ondestinationtoken,
    about = null,
    aboutFailure = null,
    onopenplace,
    onlink,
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
    /** A cached pack whose archive has gone: **Retarget…** (UI-SPEC §11.6, §15). Busy as `retarget:<id>`. */
    onretarget?: (pack: WorkspacePack) => void;
    onapprove?: (job: JobRow) => void;
    ondeny?: (job: JobRow) => void;
    /** **Review…** on a waiting request: the approval prompt, with what it would write (R9). */
    onreview?: (job: JobRow) => void;
    onundoimport?: (batch: ImportBatch) => void;
    onundoexport?: (batch: ExportBatch) => void;
    onmcpreveal?: () => void;
    onmcphide?: () => void;
    onmcpcopy?: (text: string, what: string) => void;
    onmcpcopytoken?: () => void;
    onmcpregenerate?: () => void;
    /** Switch an agent tool on or off (`set_agent_tool`). */
    onmcptool?: (name: string, on: boolean) => void;
    /** ALLOWED ACTIONS' Read-only preset (R14). Busy as `tools`. */
    onmcpreadonly?: () => void;
    /** Agent destinations' own tokens the person asked to see, by destination id (ADR-0044). */
    destinationTokens?: Record<string, string>;
    /** Make, show, hide, copy, replace or take away a destination's own token — replacing and taking away are asked here first. Busy as `token:<id>`. */
    ondestinationtoken?: (destination: AgentDestination, action: DestinationTokenAction) => void;
    /** ABOUT's answer (`app_info`), and why it could not be read. */
    about?: AppInfo | null;
    aboutFailure?: string | null;
    /** Open one of the app's own places (`open_app_place`). Busy as `place:<place>`. */
    onopenplace?: (place: AppPlace) => void;
    /** Open a link in the person's browser (`open_external`). */
    onlink?: (url: string) => void;
    /** Bring a card into view and move focus to it — `section` is its `data-settings`; `n` makes the same jump twice a new one. */
    jump?: { section: string; n: number } | null;
  } = $props();

  type Ask = { kind: "models" } | { kind: "reclaim" } | { kind: "import"; batch: ImportBatch } | { kind: "export"; batch: ExportBatch } | { kind: "mcp-token" } | { kind: "destination-token"; destination: AgentDestination; action: "regenerate" | "revoke" };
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
  let seeded = $state(false);

  // The fields start from what is stored, once it is known; after that they are the person's.
  $effect(() => {
    if (!settings || seeded) return;
    endpoint = { url: settings.api_base_url ?? "", model: settings.api_model ?? "", key: "", cap: String(settings.api_max_per_run ?? 0) };
    seeded = true;
  });

  const isBusy = (key: string) => busy.includes(key);
  /** The first cached pack whose archive has gone: its Retarget… is the one measured (`storage.retarget`). */
  const firstMissing = $derived(storage?.packs.find((p) => !p.archive_present)?.id);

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
    if (asking.kind === "destination-token") {
      const who = asking.destination.name || "this destination";
      return asking.action === "regenerate"
        ? { title: `Regenerate ${who}'s token?`, message: "The host set up with its current token is refused until it is given the new one. Other hosts are not affected.", confirm: "Regenerate" }
        : { title: `Revoke ${who}'s token?`, message: "The host holding it is refused from now on, and the token leaves this computer's credential store. The destination and its consents stay.", confirm: "Revoke" };
    }
    if (asking.kind === "mcp-token") return { title: "Regenerate the MCP access token?", message: "Every MCP host set up with the current token is refused from now on, until it is given the new one. A running server restarts on the new token.", confirm: "Regenerate" };
    if (asking.kind === "import") return { title: "Undo this import?", message: `The ${plural(asking.batch.file_count, "file")} it copied into ${asking.batch.project_name}${asking.batch.dest ? ` (${asking.batch.dest})` : ""} go to the Recycle Bin, and their records go. Any you changed since stay where they are. The library is untouched.`, confirm: "Undo import" };
    return { title: "Undo this export?", message: `The ${plural(asking.batch.files, "file")} it wrote into ${asking.batch.dest_path} go to the Recycle Bin. Any you changed since stay where they are. The library is untouched.`, confirm: "Undo export" };
  });
</script>

<section class="screen" data-screen="settings" aria-label="Settings">
  <ScreenHead
    title="Settings"
    subtitle="Sources, the identify profile matched to your hardware, the preview cache and extracted packs, and the live engine bridge."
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
                line={modelLine(model)}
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

        <SectionCard heading="FILE-SIZE LABELS" description="Set the byte thresholds behind the S / M / L / XL badge shown on every thumbnail. Drag a handle to redraw the boundaries — larger tiers always keep a 128 KB gap, so ranges never overlap." data-settings="sizes">
          {#snippet actions()}<Button size="sm" onclick={() => onsettings?.(SIZE_DEFAULTS)}>Reset defaults</Button>{/snippet}
          <SizeTrack
            tiers={{ m: settings.m_kb, l: settings.l_kb, xl: settings.xl_kb, cap: settings.cap_kb }}
            disabled={isBusy("settings")}
            onchange={(t) => onsettings?.({ m_kb: t.m, l_kb: t.l, xl_kb: t.xl, cap_kb: t.cap })}
          />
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
          producer={settings.agent_producer_id ?? ""}
          onproducer={(id) => onsettings?.({ agent_producer_id: id })}
          destinations={settings.agent_destinations ?? null}
          released={settings.agent_bytes_released ?? []}
          bytesOn={settings.mcp_bytes_enabled ?? false}
          onbytes={(on) => onsettings?.({ mcp_bytes_enabled: on })}
          ondestinations={(list) => onsettings?.({ agent_destinations: list })}
          onreadonly={onmcpreadonly}
          readonlyBusy={isBusy("tools")}
          {destinationTokens}
          tokenBusy={busy.filter((k) => k.startsWith("token:")).map((k) => k.slice(6))}
          ondestinationtoken={(d, action) => (action === "regenerate" || action === "revoke" ? (asking = { kind: "destination-token", destination: d, action }) : ondestinationtoken?.(d, action))}
        />

        <SectionCard heading="CLOUD TAGGING" description="An OpenAI-compatible vision endpoint that tags what the local models cannot. Off unless you turn it on; each kind of content needs its own permission to leave this machine." data-settings="cloud" data-anchor="cloud" headingAttrs={{ "data-anchor": "cloud.heading" }}>
          <div class="rows">
            <SettingRow single title="Cloud tagging" titleId="set-cloud" line="Identify may ask the endpoint below for tags." attrs={{ row: "cloud.row", title: "cloud.row.title", line: "cloud.row.line" }}>
              {#snippet control()}<Switch checked={settings.api_tagging_enabled ?? false} labelledby="set-cloud" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ api_tagging_enabled: on })} data-anchor="cloud.switch" />{/snippet}
            </SettingRow>
            <SettingRow single title="Allow image bytes to leave this machine" titleId="set-images" line="Images — and pictures rendered from models, materials and sprites — go to a remote endpoint only with this on. Audio never leaves. An endpoint on this machine needs no permission.">
              {#snippet control()}<Switch checked={settings.remote_image_bytes ?? false} labelledby="set-images" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ remote_image_bytes: on })} />{/snippet}
            </SettingRow>
          </div>
          {#if presets.length}
            <div class="line spaced" role="group" aria-label="Endpoint presets">
              <Text variant="note">presets</Text>
              {#each presets as preset (preset.label)}
                <Button size="sm" onclick={() => (endpoint = { ...endpoint, url: preset.base_url })} title={preset.model_hint}>{preset.label}{preset.free ? " · free" : ""}</Button>
              {/each}
            </div>
          {/if}
          <form class="fields" onsubmit={saveEndpoint}>
            <div class="grid">
              <Input label="ENDPOINT" size="path" recessed mono fill placeholder="https://… or http://localhost:…" bind:value={endpoint.url} labelAttrs={{ "data-anchor": "cloud.label" }} data-anchor="cloud.field" />
              <Input label="MODEL" size="path" recessed mono fill placeholder={presets.find((p) => p.base_url === endpoint.url)?.model_hint ?? "the vision model's id"} bind:value={endpoint.model} />
              <Input label="API KEY" size="path" recessed mono fill type="password" autocomplete="off" placeholder={settings.api_key_configured ? "stored — type to replace" : "not set"} bind:value={endpoint.key} />
              <Input label="MOST ASSETS PER RUN" note="· 0: no cap" size="path" recessed mono fill inputmode="numeric" bind:value={endpoint.cap} />
            </div>
            <div class="line spaced">
              <Button size="line" type="submit" disabled={isBusy("settings")} data-anchor="cloud.save">Save endpoint</Button>
              <Button size="line" disabled={isBusy("test")} onclick={() => ontest?.()} title={where && !where.local ? testTitle(where.host) : undefined} data-anchor="cloud.test">Test{where && !where.local ? " (sends a request)" : ""}</Button>
              {#if tagger}
                <span data-tagger={tagger.ok ? "ok" : "error"}><Text variant={tagger.ok ? "explain" : "explain-warning"} data-anchor="cloud.answer">{taggerAnswer(tagger)}</Text></span>
              {/if}
              <span class="grow"></span>
              {#if settings.api_key_configured}<Button size="line" variant="quiet-danger" onclick={() => onsettings?.({ clear_api_key: true })}>Forget the key</Button>{/if}
              {#if !tagger}<Text variant="note" data-endpoint-where>{where ? (where.local ? `${where.host} — this machine: nothing leaves it` : `${where.host} — remote`) : "no endpoint"}</Text>{/if}
            </div>
          </form>
        </SectionCard>
      {/if}

      <!-- STORAGE is two cards (UI-SPEC §11.6): what regenerates and is capped, then what was
           pulled out of packs and is kept or reclaimed by choice. -->
      <SectionCard heading="PREVIEW CACHE" description="Thumbnails and viewer scratch, all rebuilt from the source asset — so it is capped, and safe to clear." data-settings="storage" data-anchor="storage.cache" headingAttrs={{ "data-anchor": "storage.cache.heading" }} descriptionAttrs={{ "data-anchor": "storage.cache.intro" }}>
        {#if storageFailure}
          <Text variant="warning">{storageFailure}</Text>
        {:else if !storage}
          <Spinner label="Measuring storage" size="16" />
        {:else}
          {#if settings}
            {@const cap = previewCap(settings.preview_cache_cap_gb, storage.preview_cache_bytes)}
            <div class="cap">
              <CapMeter
                label="Preview cache limit"
                value={settings.preview_cache_cap_gb}
                min={1}
                max={16}
                unit="GB"
                used="{formatBytes(storage.preview_cache_bytes)} used"
                free={cap.free}
                share={cap.share}
                tone={cap.tone}
                disabled={isBusy("settings")}
                oncommit={(gb) => gb !== settings?.preview_cache_cap_gb && onsettings?.({ preview_cache_cap_gb: gb })}
                attrs={{ label: "storage.cap.label", value: "storage.cap.value", slider: "storage.cap.slider", bar: "storage.cap.bar", used: "storage.cap.used", free: "storage.cap.free" }}
              />
            </div>
            <SettingRow single title="Auto-purge over cap" titleId="set-purge" line="Drop the oldest previews when the cache passes {settings.preview_cache_cap_gb} GB (checked at start-up).">
              {#snippet control()}<Switch checked={settings.auto_purge_preview_cache} labelledby="set-purge" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ auto_purge_preview_cache: on })} />{/snippet}
            </SettingRow>
          {/if}
          <div class="rows" class:top={!!settings}>
            <SettingRow single title="Preview cache" line="{formatBytes(storage.preview_cache_bytes)} in {plural(storage.preview_cache_files, 'file')} — thumbnails and viewer scratch" attrs={{ row: "storage.row", title: "storage.row.title", line: "storage.row.line" }}>
              {#snippet control()}<Button size="line" disabled={isBusy("previews") || storage.preview_cache_files === 0} onclick={() => onclearpreviews?.()} data-anchor="storage.clear">Clear preview cache</Button>{/snippet}
            </SettingRow>
          </div>
        {/if}
      </SectionCard>

      <SectionCard heading="EXTRACTED PACKS — WORKSPACE" description="What was pulled out of packs. A pack not kept stays searchable, read from its archive; only what nothing uses is reclaimed." data-settings="workspace" data-anchor="storage.workspace" headingAttrs={{ "data-anchor": "storage.workspace.heading" }} descriptionAttrs={{ "data-anchor": "storage.workspace.intro" }}>
        {#if storageFailure}
          <Text variant="warning">{storageFailure}</Text>
        {:else if !storage}
          <Spinner label="Measuring the workspace" size="16" />
        {:else}
          <div class="rows" data-anchor="storage.rows">
            {#if settings}
              <SettingRow single title="Keep every extracted pack cached" titleId="set-keep" line="Otherwise a pack's extracted files are reclaimed once nothing uses them; each pack also has its own mark (Packages ◉ Stats)." attrs={{ row: "storage.keep" }}>
                {#snippet control()}<Switch checked={settings.cache_extracted} labelledby="set-keep" disabled={isBusy("settings")} onchange={(on) => onsettings?.({ cache_extracted: on })} />{/snippet}
              </SettingRow>
            {/if}
            <SettingRow single title="Workspace" line={storage.reclaimable_bytes > 0 ? `${formatBytes(storage.reclaimable_bytes)} is not referenced by the catalog · ${plural(storage.reclaimable_folders, "folder")} left behind` : `nothing to reclaim · ${plural(storage.kept_folders, "folder")} in use`} attrs={{ line: "storage.workspace.line" }}>
              {#snippet control()}<Button size="line" disabled={isBusy("reclaim") || storage.reclaimable_bytes === 0} onclick={() => (asking = { kind: "reclaim" })} data-anchor="storage.reclaim">Reclaim…</Button>{/snippet}
            </SettingRow>
            {#each storage.packs as pack, i (pack.id)}
              <SettingRow single title={pack.name} line="{plural(pack.files, 'file')} extracted · {pack.keep_cached ? 'kept' : 'evictable'}{pack.archive_present ? '' : ' · archive missing — never reclaimed'}" attrs={i === 0 ? { row: "storage.pack" } : {}}>
                <!-- Its extracted copy is the only one: Retarget… points it at where the archive is now (Packages' own flow). -->
                {#snippet control()}
                  {#if !pack.archive_present}<Button size="line" disabled={isBusy(`retarget:${pack.id}`)} aria-label="Retarget {pack.name}" onclick={() => onretarget?.(pack)} data-anchor={pack.id === firstMissing ? "storage.retarget" : undefined}>Retarget…</Button>{/if}
                {/snippet}
              </SettingRow>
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

      <SectionCard heading="AGENT REQUESTS" description="An agent asking to write files or tags waits here for your yes. Approving never confirms an asset." data-settings="requests" data-anchor="requests" headingAttrs={{ "data-anchor": "requests.heading" }}>
        <div class="rows">
          {#each requests as job, i (job.job_id)}
            {@const first = i === 0}
            <SettingRow single title={job.label} line="asked by {job.origin}" attrs={first ? { row: "requests.row", line: "requests.row.line" } : {}}>
              {#snippet control()}
                {#if onreview}<Button size="line" aria-label="Review {job.label}" onclick={() => onreview(job)} data-requests-review data-anchor={first ? "requests.review" : undefined}>Review…</Button>{/if}
                <Button size="line" disabled={isBusy(`job:${job.job_id}`)} onclick={() => ondeny?.(job)} data-anchor={first ? "requests.deny" : undefined}>Deny</Button>
                <Button size="row" variant="outline-success" disabled={isBusy(`job:${job.job_id}`)} onclick={() => approve(job)} data-anchor={first ? "requests.approve" : undefined}>Approve</Button>
              {/snippet}
            </SettingRow>
          {:else}
            <Text variant="explain">No request is waiting.</Text>
          {/each}
        </div>
      </SectionCard>

      <SectionCard heading="RECENT IMPORTS AND EXPORTS" description="What was copied out of the library lately. Undo removes the files a run copied; the library is untouched." data-settings="history" data-anchor="runs" headingAttrs={{ "data-anchor": "runs.heading" }}>
        <div class="rows">
          {#each imports as batch, i (batch.batch_id)}
            <SettingRow single title="✓ {plural(batch.file_count, 'file')} → {batch.project_name}{batch.dest ? ` / ${batch.dest}` : ''}" line="imported {ago(batch.imported_at)}" attrs={i === 0 ? { title: "runs.import" } : {}}>
              {#snippet control()}<Button size="line" disabled={isBusy(`undo:${batch.batch_id}`)} aria-label="Undo the import of {batch.file_count} files into {batch.project_name}" onclick={() => (asking = { kind: "import", batch })} data-anchor={i === 0 ? "runs.undo" : undefined}>↩ Undo</Button>{/snippet}
            </SettingRow>
          {/each}
          {#each exports as batch, i (batch.batch_id)}
            <SettingRow single path title="⤓ {plural(batch.files, 'file')} → {batch.dest_path}" line="exported {ago(batch.exported_at)}" attrs={i === 0 ? { title: "runs.export" } : {}}>
              {#snippet control()}<Button size="line" disabled={isBusy(`undo:${batch.batch_id}`)} aria-label="Undo the export of {batch.files} files to {batch.dest_path}" onclick={() => (asking = { kind: "export", batch })} data-anchor={i === 0 && imports.length === 0 ? "runs.undo" : undefined}>↩ Undo</Button>{/snippet}
            </SettingRow>
          {/each}
          {#if imports.length === 0 && exports.length === 0}<Text variant="explain">Nothing has been imported or exported yet.</Text>{/if}
        </div>
      </SectionCard>

      <AboutCard info={about} failure={aboutFailure} {busy} onopen={onopenplace} {onlink} />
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
    else if (a?.kind === "destination-token") ondestinationtoken?.(a.destination, a.action);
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

  /* The containing block of what is positioned in the column (a visually hidden label is
     `position: absolute`), so the column clips it. Positioned against the shell's main instead,
     it gave main a scroll range, and a jump's scrollIntoView scrolled main under the screen head
     (designs 5 §2). */
  .scroll {
    position: relative;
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

  /* PREVIEW CACHE's cap, 11 px over Auto-purge's well, as drawn. */
  .cap {
    margin-bottom: var(--space-11);
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
  }

  /* CLOUD TAGGING's fields: two columns, 10 px apart; the parts 11 px under what is above them. */
  .fields {
    display: contents;
  }

  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-10);
    margin-top: var(--space-11);
  }

  .spaced {
    margin-top: var(--space-11);
  }

  .end {
    display: flex;
    justify-content: flex-end;
  }

  .grow {
    flex: 1;
  }
</style>
