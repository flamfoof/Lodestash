<script lang="ts">
  import { onMount } from "svelte";
  import type { AgentDestination, AgentTool, McpServerStatus, Settings, SourceRow } from "../api/generated";
  import Shell from "../app/Shell.svelte";
  import type { ShellData } from "../app/shell";
  import { shellData } from "../fixtures/library";
  import SettingsScreen from "../screens/SettingsScreen.svelte";

  /*
   * Settings in the shell, on the prototype's three sources — what the gate measures against the
   * contract state `settings` (`gallery.html#settings`), at the top of its scroll. The cards below
   * WATCHED SOURCES are drawn from made-up answers; the contract measures only where the second
   * one starts. With `mcp` (`gallery.html#settings-mcp`, contract state `settings+mcp`) the MODEL
   * CONTEXT PROTOCOL card is switched on and listening on the prototype's port. ALLOWED ACTIONS
   * lists the catalog's first agent tools (with their real summaries) and one switched off.
   *
   * The profile is the prototype's sample, an upgraded one: the one old byte switch was on, so its
   * destination is carried over (ADR-0032) — unnamed, local, images and audio, under the notice.
   * `bytes` starts the card's lower half in one of its drawn states (contract states
   * `settings+mcp+review`, `+remote`, `+nobytes`): **Review →** pressed (the focus on the name), the
   * destination marked ☁ Remote, or the master switch off. What agents receive is worked out here
   * as the engine does it (`egress::agent_may_receive`: every destination's consent, no audio
   * while one is remote).
   *
   * `local` is IDENTIFY PROFILE's LOCAL MODELS on the prototype's two (contract states
   * `settings+models`, `+ask`, `+none`): both installed; Remove models… pressed — the destructive
   * confirm; neither downloaded.
   *
   * `lost` opens the Humble source's missing files (contract states `settings+missing`, `+locate`,
   * `+verdict`, `+refused`): ui_frame_gold as a scan lost it; Locate… pressed where there is no file
   * dialog; the engine's verdict on the folder it moved to (the same bytes), and on another file.
   */
  let { mcp = false, bytes, local, lost }: { mcp?: boolean; bytes?: "review" | "remote" | "nobytes"; local?: "installed" | "ask" | "none"; lost?: "open" | "locate" | "verdict" | "refused" } = $props();

  const shell: ShellData = { ...shellData(), route: "settings" };
  let sources = $state<SourceRow[]>([
    { id: 1, name: "Unity Asset Store cache", kind: "asset_store_cache", state: "available", root_path: "C:/Users/you/AppData/Roaming/Unity/Asset Store-5.x", asset_count: 3, watch_enabled: true, excludes: 1 },
    { id: 2, name: "Asset library folder", kind: "folder", state: "available", root_path: "G:/GameDev/AssetLibrary", asset_count: 4, watch_enabled: true },
    { id: 3, name: "Humble Bundle downloads", kind: "folder", state: "paused", root_path: "D:/Downloads/HumbleBundle", asset_count: 6, watch_enabled: false, missing: 1 },
  ]);
  const GOLD = { asset_id: 15, name: "ui_frame_gold", rel_path: "FantasyUIKit/Frames/ui_frame_gold.png", media_type: "image" };
  const SAME = { ok: true, verdict: "same", message: "Same bytes as ui_frame_gold was catalogued with — it will point at FantasyUIKit/Frames_v2/ui_frame_gold.png, keeping its tags, favourite, collections and history. Nothing on disk moves." };
  const OTHER = { ok: false, verdict: "different", message: "That file's content is not ui_frame_gold's — a different file is a different asset (identity follows content). A rescan lists it as an asset of its own." };
  // svelte-ignore state_referenced_locally
  let missingOpen = $state(lost !== undefined);
  // svelte-ignore state_referenced_locally
  let step = $state<"open" | "locate" | "verdict" | "refused">(lost ?? "open");
  const missing = $derived(
    missingOpen ? { id: 3, rows: [GOLD], total: 1, judged: step === "verdict" ? { asset_id: 15, verdict: SAME } : step === "refused" ? { asset_id: 15, verdict: OTHER } : null, typingFor: step === "locate" ? 15 : null, busy: false } : null,
  );
  // svelte-ignore state_referenced_locally
  const CARRIED: AgentDestination = { id: "carried-over", name: "", remote: false, visual_bytes: true, audio_bytes: true, carried_over: true };
  // svelte-ignore state_referenced_locally
  const destinations: AgentDestination[] = bytes === "remote" ? [{ ...CARRIED, remote: true, audio_bytes: false, carried_over: false }] : [CARRIED];
  // svelte-ignore state_referenced_locally
  let settings = $state<Settings>({ auto_identify: true, auto_purge_preview_cache: true, cache_extracted: false, cap_kb: 10240, confirm_before_trash: true, l_kb: 4096, m_kb: 1024, xl_kb: 8192, mcp_disabled_tools: [], preview_cache_cap_gb: 6, preview_quality: "medium", skip_onboarding: true, watch_sources: true, api_base_url: "", api_key_configured: false, api_max_per_run: 0, api_tagging_enabled: false, remote_image_bytes: false, mcp_bytes_enabled: bytes !== "nobytes", mcp_http_enabled: mcp, mcp_http_port: 4319, mcp_vocabulary_policy: "extend_with_approval", agent_destinations: destinations });
  /** The engine's answer, `agent_bytes_released`. */
  const released = $derived.by(() => {
    const list = settings.agent_destinations ?? [];
    if (!settings.mcp_bytes_enabled || list.length === 0) return [];
    return [list.every((d) => d.visual_bytes) ? "visual" : null, list.every((d) => d.audio_bytes && !d.remote) ? "audio" : null].filter((m): m is string => m !== null);
  });
  // Review → pressed, as the person does it.
  onMount(() => {
    if (local === "ask") [...document.querySelectorAll<HTMLButtonElement>("[data-settings-models] button")].find((b) => b.textContent?.trim() === "Remove models…")?.click();
    if (bytes === "review") [...document.querySelectorAll<HTMLButtonElement>("[data-mcp-carried] button")].find((b) => b.textContent?.trim() === "Review →")?.click();
  });
  // svelte-ignore state_referenced_locally
  const have = local !== "none";
  const models = { device: "cpu", models_dir: "C:/Users/you/AppData/Local/Lodestash/models", models: [{ id: "siglip", label: "SigLIP 2 — visual search + tagging", installed: have, size_mb: 412 }, { id: "clap", label: "CLAP — audio search + tagging", installed: have, size_mb: 412 }] };
  const storage = { kept_folders: 12, packs: [], preview_cache_bytes: 3_221_225_472, preview_cache_files: 1904, reclaimable_bytes: 0, reclaimable_files: 0, reclaimable_folders: 0 };
  let tools = $state<AgentTool[]>([
    { name: "get_server_info", summary: "App, schema and API versions.", effect: "read", enabled: true },
    { name: "search_assets", summary: "Search the asset catalog by text; returns asset summaries.", effect: "read", enabled: true },
    { name: "add_tag", summary: "Add a tag to an asset. Mutating — the catalog write goes through the app's single writer.", effect: "write", enabled: true },
    { name: "identify_asset", summary: "Flag and appraise specific assets (embeddings, tags, promote). Long-running: returns a job id to poll with get_job_status.", effect: "job", enabled: true },
    { name: "export_asset", summary: "Copy assets to a folder outside the library. Returns a job that stays in state 'awaiting_approval' until the desktop app's owner approves it — poll get_job_status.", effect: "gated", enabled: false },
  ]);
  const status = $derived<McpServerStatus>({ enabled: settings.mcp_http_enabled ?? false, port: 4319, state: settings.mcp_http_enabled ? "listening" : "off", endpoint: "http://127.0.0.1:4319/mcp", error: null, token_kept: true });
</script>

<Shell data={shell}>
  <SettingsScreen
    {sources}
    {models}
    {missing}
    onmissing={(source) => ((missingOpen = source !== null), (step = "open"))}
    missingActions={{ onlocate: () => (step = "locate"), onpath: (_row, path) => (step = path.endsWith(".png") ? "refused" : "verdict"), onrelink: () => (missingOpen = false), oncancel: () => (step = "open") }}
    settings={{ ...settings, agent_bytes_released: released }}
    {storage}
    mcp={status}
    mcpTools={tools}
    onmcptool={(name, on) => (tools = tools.map((t) => (t.name === name ? { ...t, enabled: on } : t)))}
    bridge={{ live: true, port: 51234, token_set: true, tools_enabled: 24, tools_total: 24, bytes_released: false }}
    onwatch={(s, on) => (sources = sources.map((x) => (x.id === s.id ? { ...x, watch_enabled: on, state: on ? "available" : "paused" } : x)))}
    onsettings={(patch) => (settings = { ...settings, ...patch })}
  />
</Shell>
